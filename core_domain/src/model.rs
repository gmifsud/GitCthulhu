use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};

use crate::{ListMove, SidebarSettings};

/// Represents a Git commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    pub id: String,
    pub parent_ids: Vec<String>,
    pub author: String,
    pub message: String,
    pub timestamp: i64,
}

/// What decides which commits [`crate::GitRepository::log`] reads. While these stay the same, the
/// log does too, however much else in the repository changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryRoots {
    /// The commits local branches and `HEAD` point at, sorted, each once.
    pub tips: Vec<String>,
    /// The commit checked out. `None` before the first commit.
    pub head: Option<String>,
    /// Where a shallow clone's history stops, sorted. Empty in a full clone.
    pub shallow: Vec<String>,
}

/// Represents a node in the visual commit DAG.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DagNode {
    pub commit_id: String,
    pub lane: usize,
    /// One `(parent_id, lane the edge runs down)` per parent.
    pub connections: Vec<(String, usize)>,
}

/// What was fetched and is in no local branch yet.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FetchedAhead {
    /// Ids of the commits, newest first, at most 1000.
    pub commits: Vec<String>,
    /// `(local branch's short name, id of its upstream's tip)` for every local branch whose
    /// upstream is a remote branch that still exists.
    pub upstream_tips: Vec<(String, String)>,
}

/// A tag that peels to a commit. Tags that point at a tree or a blob are left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub commit_id: String,
}

/// One entry from `git stash list`, addressed as `stash@{index}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    pub index: usize,
    pub message: String,
    /// The stash commit. Its first parent is the HEAD it was taken on, so its first-parent
    /// diff is what `git stash show -p` prints for tracked files.
    pub commit_id: String,
}

/// A stash commit that no longer has a `stash@{n}` entry: dropped, or cleared. Git keeps the
/// commit until it garbage-collects it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LostStash {
    pub commit_id: String,
    pub message: String,
    /// Committer time, seconds since the epoch.
    pub timestamp: i64,
}

/// Represents a Git branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub is_remote: bool,
    pub is_head: bool,
    /// Peeled commit id this branch currently points at (full hex).
    pub tip: String,
    /// Commits on this branch not on its upstream. `0` when unknown or no upstream.
    pub ahead: usize,
    /// Commits on the upstream not on this branch. `0` when unknown or no upstream.
    pub behind: usize,
}

/// The branch on a remote that a branch stands for, as last fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranch {
    /// The branch's own name on the remote, such as `feature/x`.
    pub name: String,
    /// The remote it is on, such as `origin`.
    pub remote: String,
    /// The remote's fetch address as git uses it. It may carry a user name or a token, so it is
    /// not for the screen or the clipboard as it stands.
    pub address: String,
}

/// How Cthulhu Resolve's merge window is to draw. `git mergetool` starts it with no line back to
/// GitCthulhu, so it is told once, as arguments on its command line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MergeToolLook {
    /// The size of everything that is not code. 0: the window's own.
    pub ui_size: u8,
    /// An installed font for everything that is not code. Empty: the window's own.
    pub ui_font: String,
    /// The size of code. 0: the window's own.
    pub code_size: u8,
    /// An installed font for the code. Empty: the window's own.
    pub code_font: String,
    /// Long lines of code wrap.
    pub wrap: bool,
}

impl MergeToolLook {
    /// The words after `cthulhu-resolve merge` that say this look, as its command line reads
    /// them (`resolver/src/Resolve.Core/Cli/CommandLine.cs`). What is the window's own is not said.
    pub fn arguments(&self) -> Vec<String> {
        let mut words = Vec::new();
        for (name, size) in [("--ui-size", self.ui_size), ("--code-size", self.code_size)] {
            if size > 0 {
                words.extend([name.to_string(), size.to_string()]);
            }
        }
        for (name, font) in [("--ui-font", &self.ui_font), ("--code-font", &self.code_font)] {
            if !font.trim().is_empty() {
                // With `=`, so a font whose name starts with a dash is still a value.
                words.push(format!("{name}={}", font.trim()));
            }
        }
        if self.wrap {
            words.push("--wrap".to_string());
        }
        words
    }
}

/// What merging a branch or commit into the current branch would do, worked out without
/// touching the index, the working tree or any ref.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MergePreview {
    /// Commits the merge would bring in. Zero: already up to date.
    pub commits: usize,
    /// The current branch has nothing of its own: it would simply move forward.
    pub fast_forward: bool,
    /// Files the merge would change.
    pub files: Vec<String>,
    /// Files that would conflict.
    pub conflicts: Vec<String>,
}

/// A clone to make: from `url`, into the folder `name` under `parent`, optionally checking out
/// `branch` instead of the remote's default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneRequest {
    pub url: String,
    pub parent: String,
    pub name: String,
    pub branch: Option<String>,
}

/// One entry from `git worktree list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: String,
    pub branch: String,
    pub is_main: bool,
    /// The reason it was locked with, which may be empty. `None` when it is not locked.
    pub locked: Option<String>,
}

/// What removing a worktree deletes that git cannot bring back. Paths are from the worktree's
/// own folder; a folder ends in `/`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorktreeLosses {
    /// Changed, staged and untracked files.
    pub uncommitted: Vec<String>,
    /// Files git ignores, such as `.env`. A wholly ignored folder is one entry.
    pub ignored: Vec<String>,
    /// Submodules: what was committed in them and not pushed goes too.
    pub submodules: Vec<String>,
    /// Commits that no branch or tag holds, newest first.
    pub commits: Vec<LooseCommit>,
}

/// A commit no branch or tag holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LooseCommit {
    pub id: String,
    pub subject: String,
}

/// How a worktree's removal ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorktreeRemoval {
    /// Git's record and the folder are both gone.
    Done,
    /// Git no longer lists it, but its folder is still on disk: a program holds a file in it open.
    FolderLeft,
}

/// How the current branch compares with its upstream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackingStatus {
    /// Short upstream name, such as `origin/main`.
    pub upstream: String,
    pub ahead: usize,
    pub behind: usize,
    /// The upstream tip is in the branch's own reflog: the branch once held it and was then
    /// rewritten here (amend, rebase), the case `--force-if-includes` is built for. A diverged
    /// branch offers Force push only then. False when unknown.
    pub rewritten_locally: bool,
}

/// What kept a force push from overwriting work it had not seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForceGuard {
    /// `--force-with-lease --force-if-includes`: the remote must still be where the last fetch
    /// left it, and that tip must have been on the local branch at some point.
    LeaseAndIncludes,
    /// `--force-with-lease` alone: git is older than 2.30, or the branch has no reflog.
    LeaseOnly,
}

/// Where a changed path sits, which decides the diff and the discard command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileDisposition {
    Staged,
    Unstaged,
    Untracked,
}

/// One line of a unified diff, without the leading `+`, `-`, or space. `text` is what to show;
/// `end` and `raw` are kept apart from it, so that a patch made from the line has the file's own
/// bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub text: String,
    pub end: LineEnd,
    /// The line's bytes where they are not UTF-8; `text` then has U+FFFD for what it cannot show.
    pub raw: Option<Vec<u8>>,
}

impl DiffLine {
    /// A line that LF ends.
    pub fn new(kind: DiffLineKind, text: impl Into<String>) -> Self {
        Self { kind, text: text.into(), end: LineEnd::Lf, raw: None }
    }

    /// The line as it is in its file, without its end.
    pub fn bytes(&self) -> &[u8] {
        self.raw.as_deref().unwrap_or(self.text.as_bytes())
    }
}

/// What ends a line in its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineEnd {
    #[default]
    Lf,
    CrLf,
    /// The file's last line, with no newline after it.
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
}

/// One `@@` block of a unified diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

/// The text diff of one path. `binary` is set when git reports a binary file. `kind` comes
/// from the patch's `new file mode`, `deleted file mode` and `rename from` headers
/// ([`ChangeKind::Modified`] when it has none), and `old_path` is where a renamed file was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patch {
    pub path: String,
    pub hunks: Vec<Hunk>,
    pub binary: bool,
    pub kind: ChangeKind,
    pub old_path: Option<String>,
}

/// The line ranges in a hunk header: `@@ -old_start,old_lines +new_start,new_lines @@`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HunkRanges {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
}

impl HunkRanges {
    /// The first old line the hunk covers. A range of no lines names the line before it.
    pub fn first_old(&self) -> u32 {
        self.old_start + u32::from(self.old_lines == 0)
    }

    /// The first new line the hunk covers, or would.
    pub fn first_new(&self) -> u32 {
        self.new_start + u32::from(self.new_lines == 0)
    }
}

impl Hunk {
    /// The ranges the header names; a missing count means 1. `None` when the header is not a
    /// unified-diff `@@` header.
    pub fn ranges(&self) -> Option<HunkRanges> {
        fn range(part: &str, sign: char) -> Option<(u32, u32)> {
            let body = part.strip_prefix(sign)?;
            match body.split_once(',') {
                Some((start, lines)) => Some((start.parse().ok()?, lines.parse().ok()?)),
                None => Some((body.parse().ok()?, 1)),
            }
        }
        let mut parts = self.header.strip_prefix("@@ ")?.split(' ');
        let (old_start, old_lines) = range(parts.next()?, '-')?;
        let (new_start, new_lines) = range(parts.next()?, '+')?;
        Some(HunkRanges { old_start, old_lines, new_start, new_lines })
    }
}

/// Which two versions of one file a diff window compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffSource {
    /// A changed file: staged (`HEAD` | index), unstaged (index | working tree) or untracked.
    File { path: String, place: FileDisposition },
    /// A file in a commit (also a stash or tag target): its first parent | the commit.
    Commit { id: String, path: String },
}

/// The two texts of a [`DiffSource`], or why there are none to show. A side is `None` when
/// that version does not exist (the left of an added file, the right of a deleted one), which
/// is not the same as an empty file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffTexts {
    Text { left: Option<String>, right: Option<String> },
    Binary,
    /// Either side is over 4 MiB.
    TooLarge,
}

/// How far `git reset` moves the current branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetMode {
    /// Move `HEAD` and leave the index and the worktree.
    Soft,
    /// Move `HEAD`, clear the index, and leave the worktree.
    Mixed,
    /// Move `HEAD` and replace the index and the worktree.
    Hard,
}

/// How a changed path differs, as `git status` reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Conflicted,
    Untracked,
}

/// The kind of each staged and unstaged path in a [`RepoStatus`].
///
/// A staged or unstaged path with no entry reads as [`ChangeKind::Modified`], so an adapter
/// that does not classify changes still reports something true. Untracked paths need no entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeKinds {
    pub staged: BTreeMap<String, ChangeKind>,
    pub unstaged: BTreeMap<String, ChangeKind>,
}

impl ChangeKinds {
    pub fn of(&self, place: FileDisposition, path: &str) -> ChangeKind {
        let kinds = match place {
            FileDisposition::Staged => &self.staged,
            FileDisposition::Unstaged => &self.unstaged,
            FileDisposition::Untracked => return ChangeKind::Untracked,
        };
        kinds.get(path).copied().unwrap_or(ChangeKind::Modified)
    }
}

/// Added and removed line counts per changed path, for each place a file can be listed.
/// `None` is a file with no line count: binary, or too large to read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineCounts {
    pub staged: BTreeMap<String, Option<(u32, u32)>>,
    pub unstaged: BTreeMap<String, Option<(u32, u32)>>,
    pub untracked: BTreeMap<String, Option<(u32, u32)>>,
}

impl LineCounts {
    /// `(added, removed)` for `path`, or `None` when it has no count.
    pub fn of(&self, place: FileDisposition, path: &str) -> Option<(u32, u32)> {
        let counts = match place {
            FileDisposition::Staged => &self.staged,
            FileDisposition::Unstaged => &self.unstaged,
            FileDisposition::Untracked => &self.untracked,
        };
        counts.get(path).copied().flatten()
    }
}

/// A git operation stopped half-way, waiting for the user (usually on conflicts).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoOperation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

impl RepoOperation {
    /// Whether it goes commit by commit, so that one can be left out. A merge is all or nothing.
    pub fn can_skip(self) -> bool {
        self != Self::Merge
    }

    /// "merge", "rebase"… for messages.
    pub fn noun(self) -> &'static str {
        match self {
            RepoOperation::Merge => "merge",
            RepoOperation::Rebase => "rebase",
            RepoOperation::CherryPick => "cherry-pick",
            RepoOperation::Revert => "revert",
        }
    }
}

/// Which side of a conflict to keep for a whole file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictSide {
    /// The branch you are on (`--ours`); in a rebase, the branch rebased onto.
    Yours,
    /// The branch being merged in, or the commit being replayed (`--theirs`); in a rebase, your own.
    Theirs,
}

/// Represents the status of the working directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoStatus {
    pub staged_files: Vec<String>,
    pub unstaged_files: Vec<String>,
    pub untracked_files: Vec<String>,
    /// `None` when the current branch has no upstream, or `HEAD` is detached or unborn.
    pub tracking: Option<TrackingStatus>,
    /// Peeled `HEAD` commit id when born; `None` when unborn. Used for focus-current when detached.
    pub head_commit_id: Option<String>,
    /// Added, modified, deleted… for each staged and unstaged path.
    pub kinds: ChangeKinds,
    /// The merge, rebase, cherry-pick or revert in progress, if any.
    pub operation: Option<RepoOperation>,
    /// Paths with unresolved conflicts. They are in no other list.
    pub conflicted_files: Vec<String>,
    /// What a rebase in progress replays, and onto what. `None` when there is none.
    pub rebase: Option<RebaseSides>,
}

/// The two sides of a conflict in a rebase, by name. Git calls the branch rebased onto "ours" and
/// the user's own commit "theirs", the other way round from a merge, so the names are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebaseSides {
    /// The branch rebased onto, or a short commit id when no branch is there.
    pub onto: String,
    /// The branch being rebased, or a short commit id when HEAD was detached.
    pub branch: String,
    /// How far it is: the step it is stopped at, and how many there are.
    pub step: Option<(usize, usize)>,
}

impl RebaseSides {
    pub fn name(&self, side: ConflictSide) -> &str {
        match side {
            ConflictSide::Yours => &self.onto,
            ConflictSide::Theirs => &self.branch,
        }
    }
}

/// Stop tracking was asked for files of which git tracks none.
pub const NOTHING_TRACKED: &str = "Git does not track anything there, so there is nothing to stop tracking.";

/// Domain errors that can occur during Git operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomainError {
    RepositoryNotFound,
    AccessDenied,
    AuthenticationFailed,
    /// An operation prepared against one HEAD found another: nothing was changed.
    /// `actual` is empty when HEAD is unborn.
    HeadMoved { expected: String, actual: String },
    /// The switch was made, but the post-checkout hook then failed, with these words.
    SwitchedWithWarning(String),
    /// `branch` follows `upstream`, a branch of `remote` with another name, so git will not guess
    /// which of the two a push is for. Nothing was sent.
    UpstreamHasAnotherName { branch: String, remote: String, upstream: String },
    /// GitHub refused the push over a workflow file: the sign-in lacks `workflow` access.
    /// Nothing was sent.
    WorkflowRefused(crate::push_refusal::WorkflowRefusal),
    Unknown(String),
}

/// What a worktree tab keeps when the user switches away from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeTabRetention {
    /// Keep the commit message, file marks, and selection. The default: returning to a tab
    /// finds it as it was left.
    #[default]
    Full,
    /// Keep the commit message and file marks; clear the selection.
    Partial,
    /// Clear the commit message, file marks, and selection.
    PathOnly,
}

/// How the app name is drawn at the left of the header. Chosen under Appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeaderMark {
    /// "Git" muted, "Cthulhu" in the accent colour.
    #[default]
    TwoTone,
    /// An accent badge with a tentacle-ish "G", then the name.
    Badge,
    /// Spaced small capitals in a muted colour.
    SmallCaps,
    /// A shell prompt: `❯ gitcthulhu`.
    Prompt,
    /// The badge alone, no name.
    BadgeOnly,
}

impl HeaderMark {
    pub const ALL: [HeaderMark; 5] = [
        HeaderMark::TwoTone,
        HeaderMark::Badge,
        HeaderMark::SmallCaps,
        HeaderMark::Prompt,
        HeaderMark::BadgeOnly,
    ];
}

/// What Pull does when the branch is behind its upstream. Chosen under Settings → Git.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullMode {
    /// `git pull --no-rebase --ff-only`: move only by fast-forward; a diverged branch is
    /// refused and nothing starts. The default, and what Pull always did before.
    #[default]
    FastForwardOnly,
    /// `git pull --no-rebase --ff --no-edit`: fast-forward when possible, otherwise record a
    /// merge commit with git's own message.
    Merge,
    /// `git pull --rebase`: replay the branch's own commits onto the upstream.
    Rebase,
}

impl PullMode {
    pub const ALL: [PullMode; 3] = [PullMode::FastForwardOnly, PullMode::Merge, PullMode::Rebase];
}

/// What one repository can have of its own in git's configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepositoryKey {
    Name,
    Email,
    SignCommits,
    SigningKey,
    LineEndings,
}

impl RepositoryKey {
    pub const ALL: [RepositoryKey; 5] = [
        RepositoryKey::Name,
        RepositoryKey::Email,
        RepositoryKey::SignCommits,
        RepositoryKey::SigningKey,
        RepositoryKey::LineEndings,
    ];

    /// Its name in git's configuration, in the lower case `git config --list` writes.
    pub fn name(self) -> &'static str {
        match self {
            RepositoryKey::Name => "user.name",
            RepositoryKey::Email => "user.email",
            RepositoryKey::SignCommits => "commit.gpgsign",
            RepositoryKey::SigningKey => "user.signingkey",
            RepositoryKey::LineEndings => "core.autocrlf",
        }
    }
}

/// One entry of git's configuration as a repository sees it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfigValue {
    /// What the repository's own file says.
    pub own: Option<String>,
    /// What holds without that: the user's configuration, else the computer's.
    pub elsewhere: Option<String>,
}

/// The value of each [`RepositoryKey`] in one repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepositoryConfig([ConfigValue; RepositoryKey::ALL.len()]);

impl std::ops::Index<RepositoryKey> for RepositoryConfig {
    type Output = ConfigValue;
    fn index(&self, key: RepositoryKey) -> &ConfigValue {
        &self.0[key as usize]
    }
}

impl std::ops::IndexMut<RepositoryKey> for RepositoryConfig {
    fn index_mut(&mut self, key: RepositoryKey) -> &mut ConfigValue {
        &mut self.0[key as usize]
    }
}

/// How the app runs git's branch, network and merge commands. A choice missing from the settings
/// file has its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitBehaviour {
    pub pull_mode: PullMode,
    /// The Merge dialog opens with "Always create a merge commit (--no-ff)" ticked.
    pub merge_no_ff: bool,
    /// Fetch (and auto-fetch) pass `--prune`, dropping remote branches deleted on the remote.
    pub fetch_prune: bool,
    /// Minutes between automatic fetches of the tab in front. 0 is off.
    pub auto_fetch_minutes: u16,
    /// Force push with lease without the confirm, but only in the one case the Push button
    /// already offers it: the branch diverged because it was rewritten here (amend, rebase).
    /// Never a plain force push, and never over commits the branch did not hold.
    pub push_rewritten_without_asking: bool,
    /// A new branch from a remote one is offered that one's name, and follows it under that name.
    pub branch_from_remote_follows: bool,
    /// Switching branch with uncommitted changes stashes them first, without asking.
    pub stash_on_switch: bool,
}

impl Default for GitBehaviour {
    fn default() -> Self {
        Self {
            pull_mode: PullMode::default(),
            merge_no_ff: false,
            fetch_prune: false,
            auto_fetch_minutes: 0,
            push_rewritten_without_asking: false,
            branch_from_remote_follows: true,
            stash_on_switch: false,
        }
    }
}

impl GitBehaviour {
    /// The auto-fetch choices offered, in minutes; 0 is off.
    pub const AUTO_FETCH_CHOICES: [u16; 6] = [0, 1, 5, 10, 15, 30];
}

/// What one repository does its own way. `None` is as everywhere.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RepositoryChoices {
    /// The repository's folder.
    pub repository: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_mode: Option<PullMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetch_prune: Option<bool>,
}

/// The clock dates are read by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneChoice {
    /// This computer's, with its summer time.
    #[default]
    Computer,
    Utc,
}

impl ZoneChoice {
    pub const ALL: [ZoneChoice; 2] = [ZoneChoice::Computer, ZoneChoice::Utc];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockChoice {
    #[default]
    Hours24,
    AmPm,
}

impl ClockChoice {
    pub const ALL: [ClockChoice; 2] = [ClockChoice::Hours24, ClockChoice::AmPm];
}

/// Which sections of the changes list are folded. Every `false` is the starting state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChangeFolds {
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
}

impl ChangeFolds {
    /// Whether the section for `place` is folded.
    pub fn folded(&self, place: FileDisposition) -> bool {
        match place {
            FileDisposition::Staged => self.staged,
            FileDisposition::Unstaged => self.unstaged,
            FileDisposition::Untracked => self.untracked,
        }
    }

    /// Fold the section for `place`, or unfold it.
    pub fn toggle(&mut self, place: FileDisposition) {
        let fold = match place {
            FileDisposition::Staged => &mut self.staged,
            FileDisposition::Unstaged => &mut self.unstaged,
            FileDisposition::Untracked => &mut self.untracked,
        };
        *fold = !*fold;
    }

    /// The folded sections.
    pub fn places(&self) -> impl Iterator<Item = FileDisposition> + '_ {
        [FileDisposition::Staged, FileDisposition::Unstaged, FileDisposition::Untracked]
            .into_iter()
            .filter(|place| self.folded(*place))
    }
}

/// Where Fetch, Pull, Push and Stash are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockPlace {
    /// In the header, between the branch and the window's commands.
    #[default]
    Bar,
    /// On a dock that floats over the bottom of the window, with the terminal's switch.
    Floating,
    /// Nowhere: a button in the header brings the dock back.
    Hidden,
}

impl DockPlace {
    pub const ALL: [DockPlace; 3] = [DockPlace::Bar, DockPlace::Floating, DockPlace::Hidden];
}

/// What the graph's date column says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphDates {
    #[default]
    DateAndTime,
    /// "3 hours ago".
    HowLongAgo,
}

impl GraphDates {
    pub const ALL: [GraphDates; 2] = [GraphDates::DateAndTime, GraphDates::HowLongAgo];
}

/// How dates read, under Settings → Appearance. A choice missing from the settings file has its
/// default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DateChoices {
    pub zone: ZoneChoice,
    pub clock: ClockChoice,
    pub graph: GraphDates,
}

/// Whether a diff shows a line whose line end alone changed (CRLF or LF).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEnds {
    #[default]
    Show,
    /// Its hunks no longer say what is in the files, so they cannot be staged or discarded.
    Ignore,
}

/// How diffs are drawn. A choice missing from the settings file has its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiffChoices {
    /// Columns between tab stops. Read it through [`Self::tab`].
    pub tab_width: u8,
    pub line_ends: LineEnds,
}

impl Default for DiffChoices {
    fn default() -> Self {
        Self { tab_width: 4, line_ends: LineEnds::Show }
    }
}

impl DiffChoices {
    pub const TAB_WIDTHS: [u8; 3] = [2, 4, 8];
    const WIDEST_TAB: usize = 16;

    /// Columns between tab stops, at least one whatever a hand-edited settings file says.
    pub fn tab(self) -> usize {
        usize::from(self.tab_width).clamp(1, Self::WIDEST_TAB)
    }
}

/// The worktree tabs a repository had open, so the next launch can put them back.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkspaceTabs {
    /// The folder the repository was opened from.
    pub repository: String,
    /// Every tab's folder, in tab order.
    pub tabs: Vec<String>,
    /// The folder of the tab that was in front. Empty when unknown.
    #[serde(default)]
    pub active: String,
}

/// Where a window is, in the desktop's own pixels: the rectangle it has when not maximised, and
/// whether it is maximised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    #[serde(default)]
    pub maximised: bool,
}

/// Where a panel floating over the window has its top left corner, in the window's pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelPlace {
    pub x: u16,
    pub y: u16,
}

/// Where the floating dock is, in ten-thousandths of the room it can move in: 0 is the left or
/// the top, [`DockSpot::WHOLE`] the right or the bottom. A share rather than pixels, so the dock
/// is inside a window of any size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockSpot {
    pub across: u16,
    pub down: u16,
}

impl DockSpot {
    pub const WHOLE: u16 = 10_000;
}

/// How the window's panes are arranged and sized, as the user left them. Sizes are whole
/// numbers, so saving one and reading it back gives the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowLayout {
    /// The arrangement's name. Empty or unknown is the standard one.
    pub preset: String,
    /// The Explorer is open (true) or folded to its rail.
    pub explorer_open: bool,
    /// Explorer width in px. `None` is the standard width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explorer_px: Option<u16>,
    /// Width in px of the left column of repositories and worktrees. `None` is the standard width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar_px: Option<u16>,
    /// Terminal height in px. `None` is the standard height.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_px: Option<u16>,
    /// The splits of each arrangement the user has sized; the others are standard.
    pub splits: Vec<PaneSplits>,
    /// The diff is shown in its own window (Cthulhu Resolve) instead of the Diff pane, and
    /// that window starts with the app.
    pub diff_window: bool,
    /// Where the user dragged Settings to. `None` is its standard place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings_panel: Option<PanelPlace>,
    /// Where the user dragged the dock to. `None` is its standard place, at the bottom.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dock: Option<DockSpot>,
}

impl Default for WindowLayout {
    fn default() -> Self {
        Self {
            preset: String::new(),
            explorer_open: true,
            explorer_px: None,
            sidebar_px: None,
            terminal_px: None,
            splits: Vec::new(),
            diff_window: false,
            settings_panel: None,
            dock: None,
        }
    }
}

/// Where one arrangement's splitters are, in thousandths of the space each divides. `None` is
/// the standard place.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PaneSplits {
    pub preset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub middle: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<u16>,
}

/// History column widths the user dragged to, in px. `None` is automatic: Refs and Graph fit the
/// rows in view, Description fills what is left, and the rest have a standard width. A
/// double-click on a column's edge goes back to that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryColumnWidths {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refs: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<u16>,
}

/// User-defined settings for the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSettings {
    pub theme: String,
    pub repository_shortcuts: Vec<String>,
    /// Last folder opened, when one has been remembered.
    pub last_repo_path: Option<String>,
    /// The installed font for menus, lists and messages, by its family name. One that is not
    /// installed is kept and drawn as [`Self::DEFAULT_UI_FONT`].
    pub ui_font: String,
    /// The installed font for hashes, paths and branch names. Empty is the system's monospace.
    pub text_font: String,
    /// The installed font for diffs. Empty is the text font.
    pub code_font: String,
    /// The installed font for everything in the commit graph's table. Empty leaves its words in
    /// the UI font and its hashes and branch names in the text font.
    pub graph_font: String,
    /// The installed font for the terminal. Empty is the text font.
    pub terminal_font: String,
    /// Point size chosen under Appearance, clamped to [`Self::MIN_UI_SIZE`]..=[`Self::MAX_UI_SIZE`].
    pub ui_size: u8,
    /// The text font's own point size, like the three under it. `None` follows [`Self::ui_size`].
    pub text_size: Option<u8>,
    pub code_size: Option<u8>,
    pub graph_size: Option<u8>,
    /// `None` is a step under [`Self::ui_size`].
    pub terminal_size: Option<u8>,
    /// Kilo gateway token. Empty until the user saves one under Agents and Models.
    pub agent_token: String,
    /// Model id sent to the Kilo gateway, such as `kilo-auto/free`.
    pub agent_model: String,
    /// What a worktree tab keeps when the user switches to another tab.
    pub worktree_tab_retention: WorktreeTabRetention,
    /// Repositories opened with Open… or from the command line, in the order the user keeps
    /// them: a new one joins at the end, opening one never moves it, and only a drag in the
    /// Repositories column reorders them. Linked worktree tabs are never added.
    pub recent_repositories: Vec<String>,
    /// How the header draws the app name.
    pub header_mark: HeaderMark,
    /// The Repositories column stays open beside the Explorer (true) or folds to a rail.
    pub repositories_pinned: bool,
    /// The tabs each repository had open when it was last on screen, one entry per repository.
    pub workspace_tabs: Vec<WorkspaceTabs>,
    /// The changes list shows Unversioned Files (true), or leaves them out and says how many
    /// it left out. Under Settings → Changes, and on the changes toolbar.
    pub show_untracked: bool,
    /// Each row of the changes list starts with a box to mark it (true), or has none and is
    /// marked with Ctrl-click and Shift-click alone. Under Settings → Changes.
    pub change_checkboxes: bool,
    /// The history is drawn as cards, a commit's facts as chips under its summary (true), or as
    /// the table (false, and the first choice: more commits fit).
    pub history_cards: bool,
    /// The history also shows what was fetched and is in no local branch yet, marked as
    /// incoming (true, and the first choice), or local branches alone.
    pub history_incoming: bool,
    /// Where Fetch, Pull, Push and Stash are: in the header, on the floating dock, or hidden.
    pub sync_dock: DockPlace,
    /// The folded sections of the changes list, the same in every tab.
    pub change_folds: ChangeFolds,
    /// Where the window was when it was last closed. `None` opens it at its standard size.
    pub window_placement: Option<WindowPlacement>,
    /// How the window's panes are arranged and sized.
    pub window_layout: WindowLayout,
    /// The Inspector is open (true) or folded to a rail at the window's edge.
    pub inspector_open: bool,
    /// A commit's details in the Inspector are folded to their one-line header (true), or open.
    pub details_folded: bool,
    /// Widths of the history columns the user dragged.
    pub history_columns: HistoryColumnWidths,
    /// Pull mode, merge, fetch and push choices under Settings → Git.
    pub git: GitBehaviour,
    pub dates: DateChoices,
    pub look: crate::LookChoices,
    pub diffs: DiffChoices,
    /// Characters a commit's summary should stay within; the commit box counts them. 0 is off.
    pub summary_guide: u16,
    /// The size the Diff and Outgoing windows had of their own, before they took the code size
    /// (`code_size`). Nothing reads it any more; it is kept so that the settings file still
    /// holds what the user chose.
    pub diff_window_font_size: u8,
    /// What Jump to Source runs, with `{file}` and `{line}` in it (see
    /// [`crate::editor_invocation`]). Empty: the system's default program, for plain text and
    /// source files only. Under Settings → Git.
    pub editor_command: String,
    /// The program the terminal starts, with its arguments (see [`crate::program_and_arguments`]).
    /// Empty: PowerShell 7 or Windows PowerShell, or `$SHELL` elsewhere.
    pub terminal_command: String,
    /// The folder the Clone window always starts with. Empty: where the last clone went.
    pub clone_folder: String,
    /// The git to run; empty is the first on PATH.
    pub git_program: String,
    /// The sidebar's own order, pins and hidden worktrees, and which of its parts are folded.
    pub sidebar: SidebarSettings,
    /// The repositories that pull or fetch their own way. Change it with
    /// [`Self::set_repository_choices`].
    pub repository_choices: Vec<RepositoryChoices>,
    /// The commands saved under Custom actions on the dock, in the order they were added. The
    /// user's own, the same in every repository; never read from a file in a repository.
    pub custom_actions: Vec<crate::CustomAction>,
    /// The keys the user gave an action, by the action's name: `stage_marked` to "Ctrl+Shift+S".
    /// Only what differs from the defaults is here, and "" means the action has no keys. An
    /// entry is kept as it was read, even a name or keys this build does not understand, so an
    /// older build does not eat a newer one's settings. The window reads it (`KeyMap`).
    pub keys: BTreeMap<String, String>,
}

impl AppSettings {
    /// What `repository` does its own way.
    pub fn choices_of(&self, repository: &str) -> RepositoryChoices {
        let own = self.repository_choices.iter().find(|choices| same_repository_path(&choices.repository, repository));
        own.cloned().unwrap_or_else(|| RepositoryChoices { repository: repository.to_string(), ..Default::default() })
    }

    /// Nothing is kept for a repository that does all as everywhere.
    pub fn set_repository_choices(&mut self, choices: RepositoryChoices) {
        self.repository_choices.retain(|other| !same_repository_path(&other.repository, &choices.repository));
        if choices.pull_mode.is_some() || choices.fetch_prune.is_some() {
            self.repository_choices.push(choices);
        }
    }

    /// How git is run in `repository`: its own choices, and the rest as everywhere.
    pub fn git_in(&self, repository: &str) -> GitBehaviour {
        let own = self.choices_of(repository);
        GitBehaviour {
            pull_mode: own.pull_mode.unwrap_or(self.git.pull_mode),
            fetch_prune: own.fetch_prune.unwrap_or(self.git.fetch_prune),
            ..self.git
        }
    }

    pub const DEFAULT_UI_FONT: &'static str = "Segoe UI";
    pub const DEFAULT_UI_SIZE: u8 = 14;
    pub const MIN_UI_SIZE: u8 = 6;
    pub const MAX_UI_SIZE: u8 = 18;
    pub const DEFAULT_DIFF_WINDOW_FONT_SIZE: u8 = 12;
    pub const MIN_DIFF_WINDOW_FONT_SIZE: u8 = 6;
    pub const MAX_DIFF_WINDOW_FONT_SIZE: u8 = 24;
    pub const DEFAULT_SUMMARY_GUIDE: u16 = 72;
    /// The lengths offered; 0 is off.
    pub const SUMMARY_GUIDES: [u16; 4] = [0, 50, 72, 100];
    pub const DEFAULT_AGENT_MODEL: &'static str = "kilo-auto/free";

    /// Add `path` to the end of [`Self::recent_repositories`] unless the folder is already
    /// there. A folder already listed keeps its place; only its spelling is refreshed.
    /// Blank paths are ignored. Returns true when the list changed.
    ///
    /// There is no cap and nothing is dropped: the list is the user's, kept in their order,
    /// and shortened only by Forget.
    pub fn remember_recent(&mut self, path: &str) -> bool {
        let path = path.trim();
        if path.is_empty() {
            return false;
        }
        match self
            .recent_repositories
            .iter_mut()
            .find(|known| same_repository_path(known, path))
        {
            Some(known) if known == path => false,
            Some(known) => {
                *known = path.to_string();
                true
            }
            None => {
                self.recent_repositories.push(path.to_string());
                true
            }
        }
    }

    /// Put the repository at `from` where `onto` is now, shifting the rest: dropped on a row
    /// above, it lands before that row; on a row below, after it. Returns true when the order
    /// changed. Unknown or equal folders change nothing.
    pub fn move_repository(&mut self, from: &str, onto: &str) -> bool {
        let position = |path: &str| {
            self.recent_repositories
                .iter()
                .position(|known| same_repository_path(known, path))
        };
        let (Some(source), Some(target)) = (position(from), position(onto)) else {
            return false;
        };
        if source == target {
            return false;
        }
        let moving = self.recent_repositories.remove(source);
        self.recent_repositories.insert(target, moving);
        true
    }

    /// Move the repository at `path` one step up or down, or to the top, without a drag.
    /// Returns true when the order changed; an unknown folder, or one already as far as it
    /// goes, changes nothing.
    pub fn move_repository_to(&mut self, path: &str, to: ListMove) -> bool {
        let Some(index) = self
            .recent_repositories
            .iter()
            .position(|known| same_repository_path(known, path))
        else {
            return false;
        };
        let last = self.recent_repositories.len() - 1;
        match to {
            ListMove::Up if index > 0 => self.recent_repositories.swap(index, index - 1),
            ListMove::Down if index < last => self.recent_repositories.swap(index, index + 1),
            ListMove::Top if index > 0 => {
                let moving = self.recent_repositories.remove(index);
                self.recent_repositories.insert(0, moving);
            }
            _ => return false,
        }
        true
    }

    /// Drop `path` from [`Self::recent_repositories`], and the tabs and sidebar arrangement
    /// remembered for it. Returns true when it was listed.
    pub fn forget_recent(&mut self, path: &str) -> bool {
        let before = self.recent_repositories.len();
        self.recent_repositories
            .retain(|known| !same_repository_path(known, path));
        self.workspace_tabs
            .retain(|known| !same_repository_path(&known.repository, path));
        self.sidebar.forget(path);
        before != self.recent_repositories.len()
    }

    /// The tabs remembered for the repository opened from `repository`, if any.
    pub fn tabs_of(&self, repository: &str) -> Option<&WorkspaceTabs> {
        self.workspace_tabs
            .iter()
            .find(|known| same_repository_path(&known.repository, repository))
    }

    /// Remember which tabs the repository opened from `repository` has open, and which is in
    /// front. Its entry keeps its place; a new repository joins at the end. Returns true when
    /// anything changed, so an unchanged window never writes the settings file.
    pub fn remember_tabs(&mut self, repository: &str, tabs: &[String], active: &str) -> bool {
        let repository = repository.trim();
        if repository.is_empty() {
            return false;
        }
        match self
            .workspace_tabs
            .iter_mut()
            .find(|known| same_repository_path(&known.repository, repository))
        {
            // The same folder spelt another way is the same repository: nothing to write.
            Some(known) if known.tabs == tabs && known.active == active => false,
            Some(known) => {
                known.tabs = tabs.to_vec();
                known.active = active.to_string();
                true
            }
            None => {
                self.workspace_tabs.push(WorkspaceTabs {
                    repository: repository.to_string(),
                    tabs: tabs.to_vec(),
                    active: active.to_string(),
                });
                true
            }
        }
    }
}

/// True when two remembered paths name the same folder. Separators and a trailing
/// separator are ignored; case is ignored on Windows only, matching its filesystem.
pub fn same_repository_path(left: &str, right: &str) -> bool {
    repository_key(left) == repository_key(right)
}

/// One spelling per folder: forward slashes, no trailing slash, lower case on Windows.
/// Two paths with the same key are the same repository.
pub fn repository_key(path: &str) -> String {
    let unified = path.trim().replace('\\', "/");
    let trimmed = unified.trim_end_matches('/');
    let kept = if trimmed.is_empty() { unified.as_str() } else { trimmed };
    if cfg!(windows) {
        kept.to_lowercase()
    } else {
        kept.to_string()
    }
}

/// How a recorded action ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state", content = "message")]
pub enum ActivityOutcome {
    Succeeded,
    /// Git's (or the shell's) own message.
    Failed(String),
    /// The user stopped it.
    Stopped,
}

/// One finished action in a repository's activity log: a push, a stash, a terminal command…
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityRecord {
    /// When it started, in Unix seconds (UTC).
    pub started: i64,
    pub duration_ms: u64,
    /// What happened, in a word or two: "Push", "Stash pop".
    pub title: String,
    /// What it acted on: a branch, a file count, a stash message. May be empty.
    #[serde(default)]
    pub detail: String,
    /// The git command (or terminal line) it amounts to. May be empty.
    #[serde(default)]
    pub command: String,
    /// The worktree folder it ran in. Empty when it is the repository's own folder.
    #[serde(default)]
    pub worktree: String,
    pub outcome: ActivityOutcome,
    /// The last part of what it printed, for an action that prints: a custom action. Empty
    /// for the rest, and absent in logs written before there were any.
    #[serde(default)]
    pub output: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "DeepFocus".to_string(),
            repository_shortcuts: vec![],
            last_repo_path: None,
            ui_font: Self::DEFAULT_UI_FONT.to_string(),
            text_font: String::new(),
            code_font: String::new(),
            graph_font: String::new(),
            terminal_font: String::new(),
            ui_size: Self::DEFAULT_UI_SIZE,
            text_size: None,
            code_size: None,
            graph_size: None,
            terminal_size: None,
            agent_token: String::new(),
            agent_model: Self::DEFAULT_AGENT_MODEL.to_string(),
            recent_repositories: Vec::new(),
            worktree_tab_retention: WorktreeTabRetention::default(),
            header_mark: HeaderMark::default(),
            repositories_pinned: true,
            workspace_tabs: Vec::new(),
            show_untracked: true,
            change_checkboxes: true,
            history_cards: false,
            history_incoming: true,
            sync_dock: DockPlace::Bar,
            change_folds: ChangeFolds::default(),
            window_placement: None,
            window_layout: WindowLayout::default(),
            inspector_open: true,
            details_folded: false,
            history_columns: HistoryColumnWidths::default(),
            git: GitBehaviour::default(),
            dates: DateChoices::default(),
            look: crate::LookChoices::default(),
            diffs: DiffChoices::default(),
            summary_guide: Self::DEFAULT_SUMMARY_GUIDE,
            diff_window_font_size: Self::DEFAULT_DIFF_WINDOW_FONT_SIZE,
            editor_command: String::new(),
            terminal_command: String::new(),
            clone_folder: String::new(),
            git_program: String::new(),
            sidebar: SidebarSettings::default(),
            repository_choices: Vec::new(),
            custom_actions: Vec::new(),
            keys: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remember_recent_adds_new_folders_at_the_end_and_never_moves_a_known_one() {
        let mut settings = AppSettings::default();
        assert!(settings.remember_recent("/r/a"));
        assert!(settings.remember_recent("/r/b"));
        assert!(settings.remember_recent("/r/c"));
        // Opening a listed folder again leaves the order alone.
        assert!(!settings.remember_recent("/r/b"));
        assert_eq!(settings.recent_repositories, vec!["/r/a", "/r/b", "/r/c"]);
        // A new spelling of a listed folder is kept, in the same place.
        assert!(settings.remember_recent("/r/b/"));
        assert_eq!(settings.recent_repositories, vec!["/r/a", "/r/b/", "/r/c"]);
    }

    #[test]
    fn remember_recent_ignores_blank_paths() {
        let mut settings = AppSettings::default();
        assert!(!settings.remember_recent("  "));
        assert!(settings.recent_repositories.is_empty());
    }

    #[test]
    fn remember_recent_drops_nothing_however_long_the_list() {
        let mut settings = AppSettings::default();
        for index in 0..40 {
            settings.remember_recent(&format!("/r/{index}"));
        }
        assert_eq!(settings.recent_repositories.len(), 40);
        assert_eq!(settings.recent_repositories[0], "/r/0");
    }

    #[test]
    fn move_repository_takes_the_place_of_the_row_it_is_dropped_on() {
        let mut settings = AppSettings::default();
        for path in ["/r/a", "/r/b", "/r/c", "/r/d"] {
            settings.remember_recent(path);
        }
        // Down: lands after the row dropped on.
        assert!(settings.move_repository("/r/a", "/r/c"));
        assert_eq!(settings.recent_repositories, vec!["/r/b", "/r/c", "/r/a", "/r/d"]);
        // Up: lands before it. Spelling does not matter.
        assert!(settings.move_repository("/r/d/", "/r/b"));
        assert_eq!(settings.recent_repositories, vec!["/r/d", "/r/b", "/r/c", "/r/a"]);
        // Onto itself, or an unknown folder: nothing changes.
        assert!(!settings.move_repository("/r/b", "/r/b"));
        assert!(!settings.move_repository("/r/b", "/r/zzz"));
        assert_eq!(settings.recent_repositories, vec!["/r/d", "/r/b", "/r/c", "/r/a"]);
    }

    #[test]
    fn forget_recent_drops_the_folder_whatever_its_spelling() {
        let mut settings = AppSettings::default();
        settings.remember_recent("/r/a");
        settings.remember_recent("/r/b");
        assert!(settings.forget_recent("/r/a/"));
        assert_eq!(settings.recent_repositories, vec!["/r/b"]);
        assert!(!settings.forget_recent("/r/a"));
    }

    #[test]
    fn separators_do_not_make_a_different_folder() {
        assert!(same_repository_path(r"D:\Repos\ISL", "D:/Repos/ISL/"));
        assert!(!same_repository_path("/r/a", "/r/ab"));
    }

    #[test]
    fn a_repository_remembers_its_tabs_and_keeps_its_place() {
        let mut settings = AppSettings::default();
        let tabs = vec!["/r/a".to_string(), "/r/wt/x".to_string()];
        assert!(settings.remember_tabs("/r/a", &tabs, "/r/wt/x"));
        assert!(settings.remember_tabs("/r/b", &["/r/b".to_string()], "/r/b"));
        assert!(!settings.remember_tabs("/r/a/", &tabs, "/r/wt/x"), "nothing changed: no write");

        assert!(settings.remember_tabs("/r/a", &tabs[..1], "/r/a"));
        assert_eq!(settings.workspace_tabs.len(), 2);
        assert_eq!(settings.workspace_tabs[0].tabs, vec!["/r/a"]);
        assert_eq!(settings.tabs_of("/r/a/").map(|known| known.active.as_str()), Some("/r/a"));
        assert!(settings.tabs_of("/r/elsewhere").is_none());
    }

    #[test]
    fn forgetting_a_repository_forgets_its_tabs() {
        let mut settings = AppSettings::default();
        settings.remember_recent("/r/a");
        settings.remember_tabs("/r/a", &["/r/a".to_string(), "/r/wt/x".to_string()], "/r/a");
        assert!(settings.forget_recent("/r/a"));
        assert!(settings.tabs_of("/r/a").is_none());
    }

    #[test]
    fn forget_recent_forgets_the_arrangement() {
        let mut settings = AppSettings::default();
        settings.remember_recent("/r/a");
        settings.remember_recent("/r/b");
        settings.sidebar.hide("/r/a", "/r/wt/x");
        settings.sidebar.pin("/r/a", "/r/wt/y");
        settings.sidebar.pin("/r/b", "/r/wt/z");

        assert!(settings.forget_recent("/r/a/"));

        assert_eq!(settings.sidebar.arranged_summary("/r/a"), None);
        assert!(!settings.sidebar.is_pinned("/r/wt/y"));
        assert!(settings.sidebar.is_pinned("/r/wt/z"), "another repository's pin stays");
    }

    #[test]
    fn move_repository_to_top_up_and_down() {
        let mut settings = AppSettings::default();
        for path in ["/r/a", "/r/b", "/r/c"] {
            settings.remember_recent(path);
        }
        assert!(settings.move_repository_to("/r/c", ListMove::Top));
        assert_eq!(settings.recent_repositories, vec!["/r/c", "/r/a", "/r/b"]);
        assert!(settings.move_repository_to("/r/a/", ListMove::Down));
        assert_eq!(settings.recent_repositories, vec!["/r/c", "/r/b", "/r/a"]);
        assert!(settings.move_repository_to("/r/b", ListMove::Up));
        assert_eq!(settings.recent_repositories, vec!["/r/b", "/r/c", "/r/a"]);
        assert!(!settings.move_repository_to("/r/b", ListMove::Up), "already first");
        assert!(!settings.move_repository_to("/r/a", ListMove::Down), "already last");
        assert!(!settings.move_repository_to("/r/zzz", ListMove::Top));
    }

    #[test]
    fn line_counts_are_read_per_place_and_binary_files_have_none() {
        let mut counts = LineCounts::default();
        counts.staged.insert("a".into(), Some((2, 1)));
        counts.unstaged.insert("a".into(), Some((5, 0)));
        counts.untracked.insert("img.png".into(), None);
        assert_eq!(counts.of(FileDisposition::Staged, "a"), Some((2, 1)));
        assert_eq!(counts.of(FileDisposition::Unstaged, "a"), Some((5, 0)));
        assert_eq!(counts.of(FileDisposition::Untracked, "img.png"), None);
        assert_eq!(counts.of(FileDisposition::Untracked, "missing"), None);
    }
}

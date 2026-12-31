//! Implements the `GitRepository` port using `gix` (gitoxide).
//! Porcelain that gix cannot do safely goes through [`command`].

mod blame;
mod branch_removal;
mod bisect;
mod cleanup;
mod command;
mod commit_span;
mod diff;
mod diff_window;
mod disk;
mod file_history;
mod folder_links;
mod git_programs;
mod gitflow;
mod lfs;
mod glance;
mod operation;
mod outgoing;
mod outgoing_window;
mod reflog;
mod remote;
mod remote_admin;
mod repository_config;
mod stash;
mod status;
mod tidy;
mod worktree;
mod worktree_creation;
mod worktree_removal;

#[cfg(test)]
mod tests;

use std::fmt::Display;

use command::{run_git, run_git_patch, run_git_paths, run_git_stdin, run_git_stdout, BLANK_COMMIT_MESSAGE, LITERAL};
use core_domain::{
    Blame, Branch, BranchDeletion, BranchRemoval, CloneRequest, Commit, ConflictSide, DiffSource, DiffTexts, DomainError, FileDisposition, ForceGuard, GitRepository, Hunk, HunkBase, LineCounts, LineEnds, LogCursor, LostStash, MergePreview,
    Patch, PullMode, RemoteBranch, RemoteBranchDeletion, RemoteInfo, RepoOperation, RepositoryConfig, RepositoryKey, RepoStatus, ResetMode, Stash, Tag, Worktree,
    MissingWorktree, NewWorktree, WorktreeChoices, WorktreeFault, WorktreeLosses, WorktreeRemoval,
};
use diff::{parse_patches, patch_from_worktree, render_hunk, single_patch, FileChange};
use disk::{Found, OnDisk, WorkingTree};
use folder_links::index_without_linked;
use gix::bstr::BString;
use gix::refs::TargetRef;
use gix::traverse::commit::simple::CommitTimeOrder;
use status::{record_change, staged_changes, tracking_status, unborn_worktree_changes};
use remote::{Stopped, Stopper};
use worktree::{WorktreeRecord, require_worktree_path};

/// Why the root commit cannot be undone.
pub(crate) const FIRST_COMMIT_CANNOT_BE_UNDONE: &str =
    "The first commit can't be undone; there is nothing before it.";
/// Why a merge commit is not undone: its changes would come back staged as one change.
pub(crate) const MERGE_COMMIT_CANNOT_BE_UNDONE: &str =
    "HEAD is a merge commit: undo it from the terminal";
/// Why a detached HEAD is not published or force pushed: there is no branch to send.
pub(crate) const DETACHED_HEAD_CANNOT_BE_PUSHED: &str = "HEAD is not on a branch: check out a branch to push it.";
/// Why a force push stops when the branch no longer tracks the upstream the user confirmed.
pub(crate) const UPSTREAM_CHANGED: &str = "The branch's upstream changed while this was open, so nothing was pushed.";
/// Why undo waits while the index has unmerged entries.
pub(crate) const RESOLVE_CONFLICTS_FIRST: &str = "Resolve the conflicts first.";

pub(crate) fn unknown(error: impl Display) -> DomainError {
    DomainError::Unknown(error.to_string())
}

/// An adapter error with every cause behind it. gix's top-level messages ("Could not create
/// index from tree at …") say what failed, not why; the why is in the sources.
pub(crate) fn unknown_with_causes(error: impl std::error::Error) -> DomainError {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !message.contains(&cause_text) {
            message.push_str(": ");
            message.push_str(&cause_text);
        }
        source = cause.source();
    }
    DomainError::Unknown(message)
}

/// The most fetched commits that are marked in the history, as with unpushed ones.
const INCOMING_LIMIT: &str = "--max-count=1000";

pub struct GitoxideAdapter {
    repo_path: String,
    /// Stops the command that is talking to a server.
    stopper: Stopper,
    /// The history also starts from the upstreams of the local branches: see
    /// `GitRepository::include_upstreams_in_history`. An `AtomicBool` because the port's
    /// methods take `&self`, and reads run on other threads than the one that sets it.
    upstreams_in_history: std::sync::atomic::AtomicBool,
}

impl GitoxideAdapter {
    pub fn new(repo_path: &str) -> Self {
        Self {
            repo_path: repo_path.to_string(),
            stopper: Stopper::default(),
            upstreams_in_history: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn upstreams_in_history(&self) -> bool {
        self.upstreams_in_history.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// `Ok` when `repo_path` can be opened as a Git repository.
    pub fn discover(repo_path: &str) -> Result<Self, DomainError> {
        let adapter = Self::new(repo_path);
        adapter.open_repo()?;
        Ok(adapter)
    }

    /// `git init` in an existing folder that is not already a repository.
    pub fn init(path: &str) -> Result<(), DomainError> {
        validate_directory(path)?;
        if Self::discover(path).is_ok() {
            return Err(DomainError::Unknown(
                "Already a Git repository.".to_string(),
            ));
        }
        run_git(path, &["init"])
    }

    /// `git clone` of `url` into a new directory under `parent`. Returns that directory.
    ///
    /// The name comes from the URL. No hosting provider is contacted except by git itself.
    pub fn clone_repository(url: &str, parent: &str) -> Result<String, DomainError> {
        let request = CloneRequest {
            url: url.to_string(),
            parent: parent.to_string(),
            name: repository_name(url)?,
            branch: None,
        };
        Self::clone_with_progress(&request, &mut |_| {}, &std::sync::atomic::AtomicBool::new(false))
    }

    /// `git clone --progress`, handing each progress line to `progress` as git prints it, and
    /// stopping when `cancel` is set. The new folder is removed if the clone does not finish:
    /// it did not exist before (that is checked first), so nothing of the user's is touched.
    ///
    /// Sign-in is left to git's credential helper (Git Credential Manager opens its own window
    /// for GitHub and Azure DevOps); git never waits on a terminal, which this window has not.
    pub fn clone_with_progress(
        request: &CloneRequest,
        progress: &mut dyn FnMut(&str),
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<String, DomainError> {
        use std::io::Read;
        use std::sync::atomic::Ordering;
        validate_clone_url(&request.url)?;
        validate_directory(&request.parent)?;
        validate_folder_name(&request.name)?;
        if let Some(branch) = &request.branch {
            require_branch_name(branch)?;
        }
        let destination = std::path::Path::new(&request.parent).join(&request.name);
        if destination.exists() {
            return Err(DomainError::Unknown(format!("{} already exists in {}", request.name, request.parent)));
        }
        let mut args = vec!["clone", "--progress"];
        if let Some(branch) = &request.branch {
            args.extend(["--branch", branch.as_str()]);
        }
        args.extend(["--", request.url.trim(), request.name.as_str()]);
        let mut child = command::git_program(&request.parent, &args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|error| DomainError::Unknown(format!("could not run git: {error}")))?;
        // git rewrites its progress line in place with \r: read raw and split on both.
        let mut stderr = child.stderr.take().expect("stderr is piped");
        let (lines, received) = std::sync::mpsc::channel::<String>();
        let reader = std::thread::spawn(move || {
            let mut pending = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(read) = stderr.read(&mut chunk) {
                if read == 0 {
                    break;
                }
                for &byte in &chunk[..read] {
                    if byte == b'\r' || byte == b'\n' {
                        if !pending.is_empty() {
                            let _ = lines.send(String::from_utf8_lossy(&pending).into_owned());
                            pending.clear();
                        }
                    } else {
                        pending.push(byte);
                    }
                }
            }
            if !pending.is_empty() {
                let _ = lines.send(String::from_utf8_lossy(&pending).into_owned());
            }
        });
        let mut last = std::collections::VecDeque::with_capacity(CLONE_ERROR_LINES);
        let mut cancelled = false;
        loop {
            if cancel.load(Ordering::Relaxed) && !cancelled {
                cancelled = true;
                let _ = child.kill();
            }
            match received.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok(line) => {
                    progress(&line);
                    if last.len() == CLONE_ERROR_LINES {
                        last.pop_front();
                    }
                    last.push_back(line);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let _ = reader.join();
        let status = child.wait().map_err(|error| DomainError::Unknown(format!("git clone did not finish: {error}")))?;
        if cancelled || !status.success() {
            let leftover = remove_partial_clone(&destination);
            let reason = if cancelled {
                "Clone cancelled.".to_string()
            } else {
                // Only git's own messages, not its progress counters.
                let said: Vec<&str> = last
                    .iter()
                    .map(String::as_str)
                    .filter(|line| !line.contains('%') && !line.starts_with("Cloning into"))
                    .collect();
                if said.is_empty() { "git clone failed.".to_string() } else { said.join("\n") }
            };
            return Err(DomainError::Unknown(match leftover {
                Some(error) => format!("{reason}\nThe partly cloned folder {} could not be removed: {error}", destination.display()),
                None => reason,
            }));
        }
        Ok(destination.to_string_lossy().into_owned())
    }

    fn open_repo(&self) -> Result<gix::Repository, DomainError> {
        gix::open(&self.repo_path).map_err(open_error)
    }
}

fn walk_commits(
    repo: &gix::Repository,
    tips: Vec<gix::ObjectId>,
    limit: usize,
) -> Result<Vec<Commit>, DomainError> {
    if tips.is_empty() || limit == 0 {
        return Ok(vec![]);
    }
    let walk = repo
        .rev_walk(tips)
        .sorting(gix::revision::walk::Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
        .all()
        .map_err(unknown)?;

    walk.take(limit)
        .map(|info| commit_from_info(info.map_err(unknown)?))
        .collect()
}

/// The merge tool to run: `chosen` (`merge.tool`) when set, else the only tool named in
/// `defined` (`mergetool.<name>.cmd` keys, one per line), else none. Names are as git keeps
/// them; a name git could read as an option is refused.
/// The name the built-in resolver runs under. It needs nothing in the user's git config: its
/// command is handed to `git mergetool` for that one run.
pub(crate) const BUILTIN_MERGE_TOOL: &str = "cthulhu-resolve";

/// `word` as one word of a POSIX shell command: in single quotes, where nothing is special, with
/// each single quote of its own closed over (`'\''`).
pub(crate) fn shell_word(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// Cthulhu Resolve, when it is installed beside the app or built in this checkout.
/// `GITCTHULHU_RESOLVER` names it outright. Tests see only that variable, so what they find
/// never depends on what happens to be built on the machine.
pub(crate) fn bundled_resolver() -> Option<std::path::PathBuf> {
    if let Some(named) = std::env::var_os("GITCTHULHU_RESOLVER") {
        let named = std::path::PathBuf::from(named);
        return named.is_file().then_some(named);
    }
    if cfg!(test) {
        return None;
    }
    let file = if cfg!(windows) { "cthulhu-resolve.exe" } else { "cthulhu-resolve" };
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).take(4).find_map(|dir| {
        [
            dir.join(file),
            dir.join("resolver").join(file),
            dir.join("resolver/src/Resolve.App/bin/Release/net10.0").join(file),
        ]
        .into_iter()
        .find(|candidate| candidate.is_file())
    })
}

/// Starts the diff window: Cthulhu Resolve in `diff-window` mode, found as `bundled_resolver` does.
pub fn diff_window_launcher() -> impl core_domain::DiffWindowLauncher {
    diff_window::launcher_for(bundled_resolver())
}

/// Starts the Outgoing window: Cthulhu Resolve in `outgoing-window` mode, found the same way.
pub fn outgoing_window_launcher() -> impl core_domain::OutgoingWindowLauncher {
    outgoing_window::launcher_for(bundled_resolver())
}

pub use git_programs::{use_git_at_start, ChosenGit};

/// Reads the branch and linked worktrees of repositories that are not open, from files alone.
pub fn repository_glancer() -> impl core_domain::RepositoryGlancer {
    glance::FileGlancer
}

/// Opens the Outgoing window's reads for the worktree it is asked for.
pub fn outgoing_opener() -> impl core_domain::OutgoingOpener {
    outgoing::Opener
}

/// The same, for the resolver at `path`; tests use it so they never depend on what is built.
pub fn diff_window_launcher_at(path: std::path::PathBuf) -> impl core_domain::DiffWindowLauncher {
    diff_window::launcher_for(Some(path))
}

/// The tool to run: the one the user chose in `merge.tool`; otherwise the built-in resolver
/// when it is there; otherwise the only tool with a command. A tool merely defined (a
/// `mergetool.<name>.cmd` left by another program) never outranks the built-in one.
fn pick_merge_tool(chosen: &str, defined: &str, builtin: bool) -> Option<String> {
    let usable = |name: &str| !name.is_empty() && !name.starts_with('-') && !name.contains(char::is_whitespace);
    if usable(chosen) {
        return Some(chosen.to_string());
    }
    if builtin {
        return Some(BUILTIN_MERGE_TOOL.to_string());
    }
    let mut names: Vec<&str> = defined
        .lines()
        .filter_map(|key| key.trim().strip_prefix("mergetool.")?.strip_suffix(".cmd"))
        .filter(|name| usable(name))
        .collect();
    names.sort_unstable();
    names.dedup();
    match names.as_slice() {
        [only] => Some((*only).to_string()),
        _ => None,
    }
}

/// The [`Commit`] a walk step points at.
fn commit_from_info(info: gix::revision::walk::Info<'_>) -> Result<Commit, DomainError> {
    let commit = info.object().map_err(unknown)?;
    let author = commit.author().map_err(unknown)?;
    Ok(Commit {
        id: info.id.to_string(),
        parent_ids: info.parent_ids.iter().map(|id| id.to_string()).collect(),
        author: author.name.to_string(),
        message: commit.message().map_err(unknown)?.summary().to_string(),
        timestamp: commit.time().map_err(unknown)?.seconds,
    })
}

/// A [`LogCursor`] whose walk lives on its own thread, which owns the repository handle and
/// the walk (the walk borrows the handle, so they cannot be kept across calls otherwise).
/// A page is asked for over `asks` and comes back over `pages`; dropping the cursor ends the
/// thread at its next ask.
struct WalkCursor {
    asks: std::sync::mpsc::Sender<usize>,
    pages: std::sync::mpsc::Receiver<Result<Vec<Commit>, DomainError>>,
    ended: bool,
}

impl LogCursor for WalkCursor {
    fn next_page(&mut self, count: usize) -> Result<Vec<Commit>, DomainError> {
        if self.ended || count == 0 {
            return Ok(vec![]);
        }
        if self.asks.send(count).is_err() {
            // The walk thread is gone: it may have left why.
            self.ended = true;
            return match self.pages.try_recv() {
                Ok(Err(error)) => Err(error),
                _ => Ok(vec![]),
            };
        }
        let page = self
            .pages
            .recv()
            .unwrap_or_else(|_| Err(unknown("the history walk stopped unexpectedly")));
        if page.as_ref().map_or(true, |page| page.len() < count) {
            self.ended = true;
        }
        page
    }
}

/// The walk thread: answers each ask with the next `count` commits not in `already_loaded`,
/// and ends after an error, a short page, or the cursor going away.
fn walk_pages(
    path: &str,
    upstreams: bool,
    already_loaded: Vec<String>,
    asks: &std::sync::mpsc::Receiver<usize>,
    pages: &std::sync::mpsc::SyncSender<Result<Vec<Commit>, DomainError>>,
) {
    let loaded: std::collections::HashSet<gix::ObjectId> = already_loaded
        .iter()
        .filter_map(|id| gix::ObjectId::from_hex(id.as_bytes()).ok())
        .collect();
    let repo = match gix::open(path) {
        Ok(repo) => repo,
        Err(error) => {
            let _ = pages.send(Err(unknown(error)));
            return;
        }
    };
    let tips = match history_tips(&repo, path, upstreams) {
        Ok(tips) => tips,
        Err(error) => {
            let _ = pages.send(Err(error));
            return;
        }
    };
    if tips.is_empty() {
        if asks.recv().is_ok() {
            let _ = pages.send(Ok(vec![]));
        }
        return;
    }
    let mut walk = match repo
        .rev_walk(tips)
        .sorting(gix::revision::walk::Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
        .all()
    {
        Ok(walk) => walk,
        Err(error) => {
            let _ = pages.send(Err(unknown(error)));
            return;
        }
    };
    while let Ok(count) = asks.recv() {
        let mut page = Vec::with_capacity(count);
        let mut outcome = Ok(());
        while page.len() < count {
            match walk.next() {
                None => break,
                Some(Err(error)) => {
                    outcome = Err(unknown(error));
                    break;
                }
                Some(Ok(info)) => {
                    if loaded.contains(&info.id) {
                        continue;
                    }
                    match commit_from_info(info) {
                        Ok(commit) => page.push(commit),
                        Err(error) => {
                            outcome = Err(error);
                            break;
                        }
                    }
                }
            }
        }
        let stop = outcome.is_err() || page.len() < count;
        if pages.send(outcome.map(|()| page)).is_err() || stop {
            return;
        }
    }
}

/// Where the history starts from: the local branches and `HEAD`, and with `upstreams` what
/// each local branch follows, so that what was fetched and is in no local branch is there too.
fn history_tips(repo: &gix::Repository, path: &str, upstreams: bool) -> Result<Vec<gix::ObjectId>, DomainError> {
    let mut tips = local_history_tips(repo)?;
    if upstreams {
        tips.extend(upstream_tips(path)?.into_iter().map(|(_, id)| id));
    }
    Ok(tips)
}

/// The full name and the commit of the upstream of every local branch that has one, each
/// once. An upstream that is gone, or that cannot be worked out, is passed over: this adds
/// to the history and must not be why it cannot be read.
///
/// Opens the repository at `path` itself, with [`whoever_owns_it`]: which remote-tracking
/// branch a branch follows is worked out from `remote.*`, which `gix` otherwise leaves out
/// of a folder the user does not own, and every branch would then seem to follow nothing.
fn upstream_tips(path: &str) -> Result<Vec<(String, gix::ObjectId)>, DomainError> {
    let mut tips: Vec<(String, gix::ObjectId)> = Vec::new();
    for (_, name, id) in branch_upstreams(path)? {
        if tips.iter().all(|(known, _)| *known != name) {
            tips.push((name, id));
        }
    }
    Ok(tips)
}

/// `(local branch's short name, its upstream's full name, that upstream's tip)` for every
/// local branch whose upstream is a remote branch that still exists.
fn branch_upstreams(path: &str) -> Result<Vec<(String, String, gix::ObjectId)>, DomainError> {
    let repo = &gix::open_opts(path, whoever_owns_it()).map_err(open_error)?;
    let mut tips: Vec<(String, String, gix::ObjectId)> = Vec::new();
    for reference in repo.references().map_err(unknown)?.local_branches().map_err(unknown)? {
        let reference = reference.map_err(unknown)?;
        // `Some(Ok(name))` only: no upstream is `None`, a fault in the configuration is `Err`.
        let Some(Ok(name)) = reference.remote_tracking_ref_name(gix::remote::Direction::Fetch) else {
            continue;
        };
        let name = name.as_bstr().to_string();
        // A branch that follows another local branch has nothing fetched to show.
        if !name.starts_with("refs/remotes/") {
            continue;
        }
        let Ok(Some(mut upstream)) = repo.try_find_reference(name.as_str()) else {
            continue;
        };
        if let Ok(commit) = upstream.peel_to_commit() {
            tips.push((reference.name().shorten().to_string(), name, commit.id));
        }
    }
    Ok(tips)
}

/// Tips of every local branch, plus `HEAD` when it points at a commit.
///
/// A detached `HEAD` is not a branch tip, and the commit on screen should still appear.
/// Symbolic branch names are skipped; their target is already a tip when it is local.
fn local_history_tips(repo: &gix::Repository) -> Result<Vec<gix::ObjectId>, DomainError> {
    let mut tips = Vec::new();
    if let Some(head) = repo.head().map_err(unknown)?.id() {
        tips.push(head.detach());
    }
    for reference in repo
        .references()
        .map_err(unknown)?
        .local_branches()
        .map_err(unknown)?
    {
        let reference = reference.map_err(unknown)?;
        if let Some(id) = reference.try_id() {
            tips.push(id.detach());
        }
    }
    Ok(tips)
}

impl GitoxideAdapter {
    /// The status `status` reports. Tracking takes two to four `git` processes, so a caller
    /// that never shows ahead/behind leaves it out.
    fn read_status(&self, with_tracking: bool) -> Result<RepoStatus, DomainError> {
        let repo = self.open_repo()?;
        let head_is_unborn = repo.head().map_err(unknown)?.is_unborn();
        let head_commit_id = if head_is_unborn {
            None
        } else {
            repo.head()
                .ok()
                .and_then(|head| head.id().map(|id| id.to_string()))
        };
        let (staged, conflicted_files) = staged_changes(&repo, head_is_unborn)?;
        let operation = operation_of(repo.state());
        let mut status = RepoStatus {
            rebase: (operation == Some(RepoOperation::Rebase)).then(|| self.rebase_sides(repo.git_dir())).flatten(),
            operation,
            conflicted_files,
            staged_files: staged.keys().cloned().collect(),
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: if with_tracking { tracking_status(&repo, &self.repo_path)? } else { None },
            head_commit_id,
            kinds: core_domain::ChangeKinds {
                staged,
                ..Default::default()
            },
        };

        // Index ↔ worktree: modified/removed tracked files and untracked files, one path each.
        let (index, behind_links) = index_without_linked(&repo, &self.repo_path)?;
        for (summary, path) in behind_links {
            record_change(&mut status, summary, path);
        }
        if head_is_unborn {
            for (summary, path) in unborn_worktree_changes(&repo, &index)? {
                record_change(&mut status, summary, path);
            }
        } else {
            let changes = repo
                .status(gix::progress::Discard)
                .map_err(unknown_with_causes)?
                .index(index)
                .untracked_files(gix::status::UntrackedFiles::Files)
                .into_index_worktree_iter(Vec::<BString>::new())
                .map_err(unknown_with_causes)?;
            for change in changes {
                let change = change.map_err(unknown_with_causes)?;
                // `None` is a stat-only refresh of an unchanged entry.
                if let Some(summary) = change.summary() {
                    record_change(&mut status, summary, change.rela_path().to_string());
                }
            }
        }

        // The worktree is walked in parallel, so impose a stable order.
        status.unstaged_files.sort();
        status.untracked_files.sort();
        Ok(status)
    }
}

/// What tells `git diff` and `git show` to leave out a line whose line end alone changed.
fn line_ends_option(line_ends: LineEnds) -> Option<&'static str> {
    match line_ends {
        LineEnds::Show => None,
        LineEnds::Ignore => Some("--ignore-cr-at-eol"),
    }
}

impl GitRepository for GitoxideAdapter {
    fn status(&self) -> Result<RepoStatus, DomainError> {
        self.read_status(true)
    }

    fn status_without_tracking(&self) -> Result<RepoStatus, DomainError> {
        self.read_status(false)
    }

    fn log(&self, max_count: Option<usize>) -> Result<Vec<Commit>, DomainError> {
        let repo = self.open_repo()?;
        let tips = history_tips(&repo, &self.repo_path, self.upstreams_in_history())?;
        if tips.is_empty() {
            return Ok(vec![]);
        }
        let limit = max_count.unwrap_or(usize::MAX);
        let head_id = repo
            .head()
            .ok()
            .and_then(|head| head.id().map(|id| id.detach()));

        let mut commits = walk_commits(&repo, tips, limit)?;

        // Other local branches can fill a multi-commit page with newer tips and
        // push HEAD off it — then Focus / the current checkout looks empty.
        // For page-sized loads, keep the checkout tip (and its ancestors) present.
        if limit > 1 {
            if let Some(head) = head_id {
                let head_key = head.to_string();
                if !commits.iter().any(|commit| commit.id == head_key) {
                    let mut from_head = walk_commits(&repo, vec![head], limit)?;
                    let mut seen: std::collections::HashSet<String> =
                        from_head.iter().map(|c| c.id.clone()).collect();
                    for commit in commits {
                        if seen.insert(commit.id.clone()) {
                            from_head.push(commit);
                        }
                    }
                    from_head.truncate(limit);
                    commits = from_head;
                }
            }
        }

        Ok(commits)
    }

    fn history_roots(&self) -> Result<Option<core_domain::HistoryRoots>, DomainError> {
        let repo = self.open_repo()?;
        let in_order = |ids: Vec<gix::ObjectId>| {
            let mut ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
            ids.sort();
            ids.dedup();
            ids
        };
        let shallow = repo.shallow_commits().map_err(unknown)?;
        let head = repo.head().map_err(unknown)?.id().map(|id| id.to_string());
        Ok(Some(core_domain::HistoryRoots {
            tips: in_order(history_tips(&repo, &self.repo_path, self.upstreams_in_history())?),
            head,
            shallow: shallow.map(|commits| in_order(commits.iter().copied().collect())).unwrap_or_default(),
        }))
    }

    fn log_cursor(&self, already_loaded: Vec<String>) -> Result<Box<dyn LogCursor>, DomainError> {
        // A repository that cannot be opened fails here, on the caller's thread.
        self.open_repo()?;
        let path = self.repo_path.clone();
        let upstreams = self.upstreams_in_history();
        let (asks, ask_receiver) = std::sync::mpsc::channel::<usize>();
        let (page_sender, pages) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("history-walk".to_string())
            .spawn(move || walk_pages(&path, upstreams, already_loaded, &ask_receiver, &page_sender))
            .map_err(unknown)?;
        Ok(Box::new(WalkCursor { asks, pages, ended: false }))
    }

    fn reflog(&self, branch: Option<&str>, skip: usize, count: usize) -> Result<Vec<core_domain::ReflogEntry>, DomainError> {
        self.open_repo()?;
        self.read_reflog(branch, skip, count)
    }

    fn file_history(&self, path: &str, from: Option<&str>) -> Result<Box<dyn core_domain::FileHistoryCursor>, DomainError> {
        self.open_repo()?;
        require_safe_path(path)?;
        if let Some(from) = from {
            require_hex_commit(from)?;
        }
        Ok(match file_history::open(&self.repo_path, path, from)? {
            Some(reader) => Box::new(reader),
            None => Box::new(file_history::NoHistory),
        })
    }

    fn blame(&self, path: &str, at: Option<&str>) -> Result<Blame, DomainError> {
        self.open_repo()?;
        require_safe_path(path)?;
        if let Some(at) = at {
            require_hex_commit(at)?;
        }
        let text = match at {
            Some(at) => self.committed_text(path, at)?,
            None => match self.on_disk(path, MAX_DIFF_SIDE as u64)? {
                OnDisk::File(bytes) => bytes,
                OnDisk::Link(_) => return Err(no_lines(path, "is a link")),
                OnDisk::TooLarge => return Err(no_lines(path, OVER_THE_LIMIT)),
                OnDisk::Missing | OnDisk::Outside => return Err(no_lines(path, "is not there")),
            },
        };
        if text.contains(&0) {
            return Err(no_lines(path, "is a binary file"));
        }
        // git blames no file HEAD does not have: all of it is still to be committed.
        let in_head = |path: &str| {
            command::git_output(&self.repo_path, &["cat-file", "-e", &format!("HEAD:{path}")]).map(|output| output.status.success())
        };
        if at.is_none() && !in_head(path)? {
            return Ok(blame::uncommitted(&text));
        }
        blame::read(&self.repo_path, path, at)
    }

    fn branches(&self) -> Result<Vec<Branch>, DomainError> {
        let repo = self.open_repo()?;
        let head_name = repo.head_name().map_err(unknown)?;
        let references = repo.references().map_err(unknown)?;

        let local = references
            .local_branches()
            .map_err(unknown)?
            .map(|reference| (reference, false));
        let remote = references
            .remote_branches()
            .map_err(unknown)?
            .map(|reference| (reference, true));

        let mut branches = Vec::new();
        for (reference, is_remote) in local.chain(remote) {
            let mut reference = reference.map_err(unknown)?;
            if matches!(reference.target(), TargetRef::Symbolic(_)) {
                continue;
            }
            let name = reference.name().shorten().to_string();
            let is_head = head_name
                .as_ref()
                .is_some_and(|head| head.as_ref() == reference.name());
            let Ok(commit) = reference.peel_to_commit() else {
                continue;
            };
            branches.push(Branch {
                name,
                is_remote,
                is_head,
                tip: commit.id().to_string(),
                ahead: 0,
                behind: 0,
            });
        }
        if let Ok(tracking) = status::local_branch_tracking(&self.repo_path) {
            for branch in &mut branches {
                if branch.is_remote {
                    continue;
                }
                if let Some(&(ahead, behind)) = tracking.get(&branch.name) {
                    branch.ahead = ahead;
                    branch.behind = behind;
                }
            }
        }
        Ok(branches)
    }

    fn tags(&self) -> Result<Vec<Tag>, DomainError> {
        let repo = self.open_repo()?;
        let mut tags = Vec::new();
        for reference in repo
            .references()
            .map_err(unknown)?
            .tags()
            .map_err(unknown)?
        {
            let mut reference = reference.map_err(unknown)?;
            let name = reference.name().shorten().to_string();
            let Ok(commit) = reference.peel_to_commit() else {
                continue;
            };
            tags.push(Tag {
                name,
                commit_id: commit.id().to_string(),
            });
        }
        tags.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(tags)
    }

    fn worktrees(&self) -> Result<Vec<Worktree>, DomainError> {
        self.open_repo()?;
        let records = worktree_creation::records(&self.repo_path)?;
        Ok(records.into_iter().filter(|record| !record.is_missing()).map(WorktreeRecord::into_worktree).collect())
    }

    fn missing_worktrees(&self) -> Result<Vec<MissingWorktree>, DomainError> {
        self.open_repo()?;
        let records = worktree_creation::records(&self.repo_path)?;
        Ok(records.into_iter().filter(WorktreeRecord::is_missing).map(WorktreeRecord::into_missing).collect())
    }

    fn worktree_choices(&self) -> Result<WorktreeChoices, DomainError> {
        let (missing, present): (Vec<_>, Vec<_>) =
            worktree_creation::records(&self.repo_path)?.into_iter().partition(WorktreeRecord::is_missing);
        Ok(WorktreeChoices {
            branches: self.branches()?,
            worktrees: present.into_iter().map(WorktreeRecord::into_worktree).collect(),
            missing: missing.into_iter().map(WorktreeRecord::into_missing).collect(),
            default_start: worktree_creation::default_start(&self.repo_path),
        })
    }

    fn check_worktree(&self, wanted: &NewWorktree) -> Result<Vec<WorktreeFault>, DomainError> {
        self.open_repo()?;
        worktree_creation::check(&self.repo_path, wanted)
    }

    fn add_worktree(&self, wanted: &NewWorktree) -> Result<Option<String>, DomainError> {
        self.open_repo()?;
        worktree_creation::add(&self.repo_path, wanted)
    }

    fn restore_worktree(&self, path: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        worktree_creation::restore(&self.repo_path, path)
    }

    fn clear_worktree_record(&self, path: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        worktree_creation::clear(&self.repo_path, path)
    }

    fn unlock_worktree(&self, path: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_worktree_path(path)?;
        run_git(&self.repo_path, &["worktree", "unlock", "--", path])
    }

    fn worktree_losses(&self, path: &str) -> Result<WorktreeLosses, DomainError> {
        worktree_removal::losses(path)
    }

    fn remove_worktree(&self, path: &str, force: bool) -> Result<WorktreeRemoval, DomainError> {
        self.open_repo()?;
        worktree_removal::remove(&self.repo_path, path, force)
    }

    fn remove_worktree_folder(&self, path: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        worktree_removal::remove_leftover(&self.repo_path, path)
    }

    /// Switch to a local branch with `git switch`.
    ///
    /// Left to git, which applies filters, attributes and line endings and refuses to
    /// overwrite uncommitted changes. `--no-guess` stops a remote branch name from
    /// silently creating a new local tracking branch.
    fn checkout_branch(&self, branch_name: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        if branch_name.is_empty() || branch_name.starts_with('-') {
            return Err(DomainError::Unknown(format!(
                "invalid branch name: {branch_name:?}"
            )));
        }
        let on = || self.current_branch().ok();
        let before = on();
        let Err(error) = run_git(&self.repo_path, &["switch", "--no-guess", branch_name]) else {
            return Ok(());
        };
        // A post-checkout hook runs once the switch is made, and its failure is the command's.
        match error {
            DomainError::Unknown(text) if before.as_deref() != Some(branch_name) && on().as_deref() == Some(branch_name) => {
                let said: Vec<&str> = text.lines().filter(|line| !line.starts_with("Switched to ")).collect();
                Err(DomainError::SwitchedWithWarning(said.join("\n")))
            }
            error => Err(error),
        }
    }

    fn checkout_detached(&self, commit_id: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        if commit_id.is_empty() || commit_id.starts_with('-') {
            return Err(DomainError::Unknown(format!(
                "invalid commit id: {commit_id:?}"
            )));
        }
        run_git(&self.repo_path, &["checkout", "--detach", commit_id])
    }

    fn create_branch(&self, name: &str, start_point: &str, follow: bool) -> Result<(), DomainError> {
        self.open_repo()?;
        require_branch_name(name)?;
        require_branch_name(start_point)?;
        // Following a branch of another name makes Pull bring that one in, and git refuse to push.
        let of_its_own_name = self.remotes()?.iter().any(|remote| start_point == format!("{remote}/{name}"));
        let is_remote = run_git(
            &self.repo_path,
            &["show-ref", "--verify", "--quiet", &format!("refs/remotes/{start_point}")],
        )
        .is_ok();
        if is_remote {
            // Said outright: `branch.autoSetupMerge` decides when it is not.
            let track = if follow && of_its_own_name { "--track" } else { "--no-track" };
            return run_git(&self.repo_path, &["branch", track, "--", name, start_point]);
        }
        run_git(&self.repo_path, &["branch", "--", name, start_point])
    }

    fn rename_branch(&self, from: &str, to: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_branch_name(from)?;
        require_branch_name(to)?;
        run_git(&self.repo_path, &["branch", "-m", "--", from, to])
    }

    fn delete_branch(&self, name: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_branch_name(name)?;
        run_git(&self.repo_path, &["branch", "-d", "--", name])
    }

    fn branch_deletion(&self, name: &str) -> Result<BranchDeletion, DomainError> {
        self.open_repo()?;
        self.read_branch_deletion(name)
    }

    fn remove_branch(&self, name: &str, expected_tip: &str) -> Result<BranchRemoval, DomainError> {
        self.open_repo()?;
        self.remove_branch_at(name, expected_tip)
    }

    fn commits_to_tidy(&self, from: &str) -> Result<core_domain::TidyRange, DomainError> {
        self.open_repo()?;
        self.read_tidy_range(from)
    }

    fn tidy_commits(&self, plan: &core_domain::TidyPlan) -> Result<core_domain::TidyOutcome, DomainError> {
        self.carry_out(plan)
    }

    fn undo_tidy(&self, commit_id: &str, expected_head: &str) -> Result<(), DomainError> {
        self.back_to(commit_id, expected_head)
    }

    fn create_tag(&self, name: &str, commit_id: &str, message: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_ref_name(name)?;
        require_hex_commit(commit_id)?;
        let message = message.trim();
        if message.is_empty() {
            // `tag.gpgSign` would make it an annotated one, and open an editor for its message.
            return run_git(&self.repo_path, &["tag", "--no-sign", "--", name, commit_id]);
        }
        // Without the cleanup git drops a line that starts with `#`.
        run_git(
            &self.repo_path,
            &["tag", "--annotate", "--cleanup=whitespace", &format!("--message={message}"), "--", name, commit_id],
        )
    }

    fn delete_tag(&self, name: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_ref_name(name)?;
        run_git(&self.repo_path, &["tag", "--delete", "--", name])
    }

    fn push_tag(&self, remote: &str, name: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_remote_name(remote)?;
        require_ref_name(name)?;
        self.stopper.push(&self.repo_path, &["push", "--", remote, &format!("refs/tags/{name}:refs/tags/{name}")])
    }

    fn delete_remote_tag(&self, remote: &str, name: &str) -> Result<bool, DomainError> {
        self.open_repo()?;
        require_remote_name(remote)?;
        require_ref_name(name)?;
        let full = format!("refs/tags/{name}");
        let listed = self
            .stopper
            .output(&self.repo_path, &["ls-remote", "--exit-code", "--refs", "--", remote, &full], None)?
            .map_err(|_| unknown("Cancelled. Nothing was deleted."))?;
        if listed.status.code() == Some(LS_REMOTE_NO_MATCH) {
            return Ok(false);
        }
        if !listed.status.success() {
            return Err(DomainError::Unknown(command::git_failure_text(&listed)));
        }
        self.stopper.push(&self.repo_path, &["push", "--", remote, &format!(":{full}")])?;
        Ok(true)
    }

    fn cherry_pick(&self, commit_id: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_hex_commit(commit_id)?;
        run_git(&self.repo_path, &["cherry-pick", "--", commit_id])
    }

    fn revert(&self, commit_id: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_hex_commit(commit_id)?;
        // No editor: git's prepared `Revert "…"` message is kept.
        run_git(&self.repo_path, &["revert", "--no-edit", "--", commit_id])
    }

    fn reset(&self, commit_id: &str, mode: ResetMode) -> Result<(), DomainError> {
        self.open_repo()?;
        require_hex_commit(commit_id)?;
        let flag = match mode {
            ResetMode::Soft => "--soft",
            ResetMode::Mixed => "--mixed",
            ResetMode::Hard => "--hard",
        };
        // A hex id cannot be an option. `--` would make git treat it as a path.
        run_git(&self.repo_path, &["reset", flag, commit_id])
    }

    fn merge_branch(&self, name: &str, no_ff: bool) -> Result<(), DomainError> {
        self.open_repo()?;
        require_branch_name(name)?;
        let mut args = vec!["merge"];
        if no_ff {
            args.push("--no-ff");
        }
        // No editor: git's prepared "Merge branch …" message is kept.
        args.extend(["--no-edit", "--", name]);
        run_git(&self.repo_path, &args)
    }

    fn rebase_onto(&self, name: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_branch_name(name)?;
        run_git(&self.repo_path, &["rebase", "--", name])
    }

    fn stage_paths(&self, paths: &[String]) -> Result<(), DomainError> {
        self.open_repo()?;
        run_git_paths(&self.repo_path, &["add"], paths)
    }

    fn unstage_paths(&self, paths: &[String]) -> Result<(), DomainError> {
        let repo = self.open_repo()?;
        let unborn = repo.head_id().is_err();
        operation::unstage(&self.repo_path, unborn, paths)
    }

    fn untrack_paths(&self, paths: &[String]) -> Result<(), DomainError> {
        self.open_repo()?;
        for path in paths {
            require_safe_path(path)?;
        }
        if !paths.is_empty() && !operation::tracks_any(&self.repo_path, paths)? {
            return Err(DomainError::Unknown(core_domain::NOTHING_TRACKED.to_string()));
        }
        // No --force: git keeps a staged version that differs from both HEAD and the disk.
        run_git_paths(&self.repo_path, &["rm", "--cached", "-r", "--quiet", "--ignore-unmatch"], paths)
    }

    /// Commit the index with `git commit -m`.
    ///
    /// Identity, hooks, and `commit.gpgsign` stay the user's git config.
    fn commit(&self, message: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        if message.trim().is_empty() {
            return Err(DomainError::Unknown(BLANK_COMMIT_MESSAGE.to_string()));
        }
        run_git(&self.repo_path, &["commit", "-m", message])
    }

    /// `git commit --amend -m`, once HEAD is the commit the caller saw.
    fn amend(&self, message: &str, expected_head: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        // Not atomic: a commit landing between this check and `git commit --amend` (a few
        // milliseconds) is amended instead. `commit --amend` has no expected-old-value option.
        self.require_head(expected_head)?;
        if message.trim().is_empty() {
            return Err(DomainError::Unknown(BLANK_COMMIT_MESSAGE.to_string()));
        }
        run_git(&self.repo_path, &["commit", "--amend", "-m", message])
    }

    /// Move the branch back to the parent with `git update-ref HEAD <parent> <expected_head>`:
    /// a compare-and-swap, so it moves only if HEAD is still `expected_head` at that moment.
    /// The index and the worktree are untouched, so the undone changes stay staged.
    /// `update-ref` has none of `reset --soft`'s own checks, so they are made here first.
    fn undo_commit(&self, expected_head: &str) -> Result<String, DomainError> {
        let repo = self.open_repo()?;
        // Checked up front too, so the usual refusal is clean and nothing is read first.
        self.require_head(expected_head)?;
        // Moving the branch under a merge or a stopped rebase would corrupt what --continue does.
        if let Some(operation) = operation_of(repo.state()) {
            return Err(DomainError::Unknown(format!("Finish or abort the {} first.", operation.noun())));
        }
        if !run_git_stdout(&self.repo_path, &["ls-files", "--unmerged"])?.is_empty() {
            return Err(DomainError::Unknown(RESOLVE_CONFLICTS_FIRST.to_string()));
        }
        let parent = command::git_output(
            &self.repo_path,
            &["rev-parse", "--verify", "--quiet", &format!("{expected_head}~1")],
        )?;
        if !parent.status.success() {
            return Err(DomainError::Unknown(FIRST_COMMIT_CANNOT_BE_UNDONE.to_string()));
        }
        // A soft reset to the first parent would stage everything the merge brought in.
        let second_parent = command::git_output(
            &self.repo_path,
            &["rev-parse", "--verify", "--quiet", &format!("{expected_head}^2")],
        )?;
        if second_parent.status.success() {
            return Err(DomainError::Unknown(MERGE_COMMIT_CANNOT_BE_UNDONE.to_string()));
        }
        let parent = String::from_utf8_lossy(&parent.stdout).trim().to_string();
        let message = self.commit_message(expected_head)?;
        // Through a symbolic HEAD this moves the branch HEAD points at; git refuses when the
        // ref is no longer `expected_head`.
        if let Err(error) = run_git(
            &self.repo_path,
            &["update-ref", "-m", "undo commit", "HEAD", &parent, expected_head],
        ) {
            self.require_head(expected_head)?;
            return Err(error);
        }
        Ok(message)
    }

    /// `git log -1 --format=%B <id> --`. The `--` keeps a hex id that is also a file name a revision.
    fn commit_message(&self, commit_id: &str) -> Result<String, DomainError> {
        self.open_repo()?;
        require_hex_commit(commit_id)?;
        run_git_stdout(&self.repo_path, &["log", "-1", "--format=%B", commit_id, "--"])
    }

    /// Fetch the default remote with `git fetch [--prune]`.
    ///
    /// Credential helpers, SSH config, and the agent stay the user's. A prompt is refused
    /// (`GIT_TERMINAL_PROMPT=0` in `run_git`) and git's own message is returned.
    ///
    /// git reports each ref it updates or prunes on stderr (`From <url>`, then one line per
    /// ref) and prints nothing when there was nothing new. So an empty stderr is "nothing
    /// changed"; anything else, a warning included, counts as changed, which at worst costs
    /// one reload.
    fn fetch(&self, prune: bool, limit: Option<std::time::Duration>) -> Result<bool, DomainError> {
        self.open_repo()?;
        let args: &[&str] = if prune { &["fetch", "--prune"] } else { &["fetch"] };
        let output = self.stopper.output(&self.repo_path, args, limit)?.map_err(|stopped| {
            unknown(match stopped {
                Stopped::Cancelled => "Fetch cancelled.".to_string(),
                Stopped::OutOfTime(limit) => {
                    format!("Fetch stopped: the server did not finish in {} s.", limit.as_secs())
                }
            })
        })?;
        if !output.status.success() {
            return Err(DomainError::Unknown(command::git_failure_text(&output)));
        }
        Ok(!String::from_utf8_lossy(&output.stderr).trim().is_empty())
    }

    fn cancel_remote(&self) {
        self.stopper.stop();
    }

    /// Push the current branch with `git push` and no refspec.
    ///
    /// Git applies the branch's upstream. Credential helpers and SSH config stay the user's.
    fn push(&self) -> Result<(), DomainError> {
        self.open_repo()?;
        let Err(error) = self.stopper.push(&self.repo_path, &["push"]) else {
            return Ok(());
        };
        // git refuses before it reaches the server, and only when `push.default` leaves it to it.
        let left_to_git = self.config("push.default").is_none_or(|choice| choice == "simple");
        if let (true, Ok(branch)) = (left_to_git, self.current_branch()) {
            if let Some(followed) = self.followed(&branch) {
                if followed.merge != format!("refs/heads/{branch}") {
                    let Followed { remote, upstream, .. } = followed;
                    return Err(DomainError::UpstreamHasAnotherName { branch, remote, upstream });
                }
            }
        }
        Err(error)
    }

    fn push_to_upstream(&self, expected_upstream: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        let Followed { remote, merge, .. } = self.require_followed(&self.current_branch()?, expected_upstream)?;
        self.stopper.push(&self.repo_path, &["push", "--", &remote, &format!("HEAD:{merge}")])
    }

    /// The remotes `git remote` lists, in its order, read through `gix` with no git process.
    fn remotes(&self) -> Result<Vec<String>, DomainError> {
        let repo = gix::open_opts(&self.repo_path, whoever_owns_it()).map_err(open_error)?;
        Ok(repo.remote_names().iter().map(ToString::to_string).collect())
    }

    /// The newest `FETCH_HEAD` of the repository: git writes one in the worktree a fetch or pull
    /// was run from, also when nothing new came. No git process: files' times only.
    fn last_fetch(&self) -> Result<Option<i64>, DomainError> {
        let repo = gix::open_opts(&self.repo_path, whoever_owns_it()).map_err(open_error)?;
        let common = repo.common_dir();
        let mut places = vec![repo.git_dir().join(FETCH_HEAD), common.join(FETCH_HEAD)];
        if let Ok(linked) = std::fs::read_dir(common.join(LINKED_WORKTREES)) {
            places.extend(linked.flatten().map(|worktree| worktree.path().join(FETCH_HEAD)));
        }
        let written = |place: &std::path::PathBuf| {
            let at = std::fs::metadata(place).ok()?.modified().ok()?;
            Some(at.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
        };
        Ok(places.iter().filter_map(written).max())
    }

    /// Read through `gix`, with no git process: someone is waiting on a menu. As elsewhere here,
    /// a remote's branches are looked for under `refs/remotes/<remote>/`.
    fn remote_branch(&self, branch: &str, is_remote: bool) -> Result<Option<RemoteBranch>, DomainError> {
        let repo = gix::open_opts(&self.repo_path, whoever_owns_it()).map_err(open_error)?;
        remote_branch_in(&repo, branch, is_remote)
    }

    fn remote_branch_deletion(&self, name: &str) -> Result<RemoteBranchDeletion, DomainError> {
        self.open_repo()?;
        self.read_remote_branch_deletion(name)
    }

    fn delete_remote_branch(&self, remote: &str, branch: &str, expected_tip: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        self.delete_branch_on(remote, branch, expected_tip)
    }

    fn remote_info(&self, name: &str) -> Result<RemoteInfo, DomainError> {
        self.open_repo()?;
        self.read_remote_info(name)
    }

    fn add_remote(&self, name: &str, address: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        self.add_remote_at(name, address)
    }

    fn edit_remote(&self, name: &str, new_name: &str, address: Option<&str>) -> Result<(), DomainError> {
        self.open_repo()?;
        self.change_remote(name, new_name, address)
    }

    fn remove_remote(&self, name: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_remote_name(name)?;
        run_git(&self.repo_path, &["remote", "remove", "--", name])
    }

    fn repository_config(&self) -> Result<RepositoryConfig, DomainError> {
        repository_config::read(&self.repo_path)
    }

    fn set_repository_config(&self, key: RepositoryKey, value: Option<&str>) -> Result<(), DomainError> {
        repository_config::set(&self.repo_path, key, value)
    }

    fn fetch_remote(&self, name: &str, prune: bool) -> Result<(), DomainError> {
        self.open_repo()?;
        self.fetch_from(name, prune)
    }

    fn fetch_all(&self, prune: bool) -> Result<(), DomainError> {
        self.open_repo()?;
        self.fetch_every_remote(prune)
    }

    fn fetch_branch(&self, branch: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        self.fetch_followed(branch)
    }

    fn pull_branch(&self, branch: &str) -> Result<usize, DomainError> {
        self.open_repo()?;
        self.pull_followed(branch)
    }

    fn clean_up_found(&self) -> Result<core_domain::CleanUpFound, DomainError> {
        self.open_repo()?;
        self.read_clean_up()
    }

    fn collect_garbage(&self) -> Result<core_domain::StoreSize, DomainError> {
        self.open_repo()?;
        self.gc()
    }

    fn drop_stale_branches(&self, stale: &[core_domain::StaleBranch]) -> Result<(), DomainError> {
        self.open_repo()?;
        self.drop_stale(stale)
    }

    fn flow_setup(&self) -> Result<Option<core_domain::FlowSetup>, DomainError> {
        self.open_repo()?;
        Ok(self.read_flow_setup())
    }

    fn set_up_flow(&self, setup: &core_domain::FlowSetup) -> Result<(), DomainError> {
        self.open_repo()?;
        self.write_flow_setup(setup)
    }

    fn lfs_found(&self) -> Result<core_domain::LfsFound, DomainError> {
        self.open_repo()?;
        self.read_lfs()
    }

    fn lfs_set_up(&self) -> Result<(), DomainError> {
        self.open_repo()?;
        self.lfs_install_here()
    }

    fn lfs_track(&self, pattern: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        self.lfs_track_pattern(pattern)
    }

    fn lfs_untrack(&self, pattern: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        self.lfs_untrack_pattern(pattern)
    }

    fn lfs_download(&self) -> Result<(), DomainError> {
        self.open_repo()?;
        self.lfs_pull()
    }

    fn bisect_state(&self) -> Result<Option<core_domain::BisectRun>, DomainError> {
        self.open_repo()?;
        self.read_bisect()
    }

    fn bisect_start(&self, bad: &str, good: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        self.start_bisect(bad, good)
    }

    fn bisect_mark(&self, mark: core_domain::BisectMark) -> Result<(), DomainError> {
        self.open_repo()?;
        self.mark_bisect(mark)
    }

    fn bisect_stop(&self) -> Result<String, DomainError> {
        self.open_repo()?;
        self.stop_bisect()
    }

    /// `git push --set-upstream -- <remote> HEAD`. The `--` keeps the remote a remote.
    fn publish(&self, remote: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_remote_name(remote)?;
        self.current_branch()?;
        self.stopper.push(&self.repo_path, &["push", "--set-upstream", "--", remote, "HEAD"])
    }

    fn publish_as(&self, branch: &str, remote: &str, name: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_remote_name(remote)?;
        require_ref_name(branch)?;
        require_ref_name(name)?;
        // Both sides spelled out in full, so neither can be read as a tag or an option.
        let refspec = format!("refs/heads/{branch}:refs/heads/{name}");
        self.stopper.push(&self.repo_path, &["push", "--set-upstream", "--", remote, &refspec])
    }

    fn unset_upstream(&self, branch: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_ref_name(branch)?;
        run_git(&self.repo_path, &["branch", "--unset-upstream", "--", branch])
    }

    fn set_upstream(&self, branch: &str, upstream: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_ref_name(branch)?;
        require_ref_name(upstream)?;
        run_git(&self.repo_path, &["branch", &format!("--set-upstream-to={upstream}"), "--", branch])
    }

    /// `git push --force-with-lease [--force-if-includes] -- <remote> HEAD:<merge>`, with the
    /// remote and branch read from the branch's own upstream config. Naming both keeps
    /// `push.default`, `remote.*.push` and `pushRemote` from widening or moving the push.
    /// `--force-if-includes` joins with git 2.30 or later when the branch has a reflog. The
    /// lease refuses when the upstream is no longer where the last fetch left it; the includes
    /// check also refuses when that tip was fetched but never on the local branch (a
    /// background fetch would otherwise defeat the lease).
    fn force_push(&self, expected_upstream: &str) -> Result<ForceGuard, DomainError> {
        self.open_repo()?;
        let version = run_git_stdout(&self.repo_path, &["version"]).ok().and_then(|text| parse_git_version(&text));
        let branch = self.current_branch()?;
        let Followed { remote, merge, .. } = self.require_followed(&branch, expected_upstream)?;
        let has_reflog = command::git_output(&self.repo_path, &["reflog", "exists", &format!("refs/heads/{branch}")])?
            .status
            .success();
        let guard = force_guard(version, has_reflog);
        let refspec = format!("HEAD:{merge}");
        let mut args = vec!["push", "--force-with-lease"];
        if guard == ForceGuard::LeaseAndIncludes {
            args.push("--force-if-includes");
        }
        args.extend(["--", remote.as_str(), refspec.as_str()]);
        self.stopper.push(&self.repo_path, &args)?;
        Ok(guard)
    }

    /// Pull as `mode` says, in git's own two steps: fetch, then merge or rebase. Only the first
    /// waits on a server, and only it can be cancelled, so files are never left half changed.
    ///
    /// Every mode names its own flags, so `merge.ff` in the user's config never changes what the
    /// chosen mode does. `--no-edit` keeps git's message, since stdin is closed and an editor
    /// would wait for ever. git refuses a dirty worktree itself.
    fn pull(&self, mode: PullMode) -> Result<(), DomainError> {
        let repo = self.open_repo()?;
        let branch = self.current_branch()?;
        let followed = self
            .followed(&branch)
            .ok_or_else(|| unknown(format!("{branch} does not follow a remote branch, so there is nothing to pull.")))?;
        let fetched = self
            .stopper
            .output(&self.repo_path, &["fetch"], None)?
            .map_err(|_| unknown("Pull cancelled. Nothing was changed."))?;
        if !fetched.status.success() {
            return Err(DomainError::Unknown(command::git_failure_text(&fetched)));
        }
        // git marks what this branch does not follow. With nothing else the branch is gone, and its
        // last known commit is still here to be merged by mistake.
        let heads = std::fs::read_to_string(repo.git_dir().join("FETCH_HEAD")).unwrap_or_default();
        if !heads.lines().any(|line| !line.contains("\tnot-for-merge\t")) {
            return Err(unknown(format!(
                "{} no longer has the branch {branch} follows, so there is nothing to pull.",
                followed.remote
            )));
        }
        // Only `git pull` moves submodules along; its own fetch then finds nothing new.
        if self.config("submodule.recurse").is_some_and(|value| value == "true") {
            return run_git(&self.repo_path, pull_args(mode));
        }
        // No commit yet: there is nothing to rebase, and the branch simply starts there.
        let unborn = repo.head_id().is_err();
        run_git(&self.repo_path, match mode {
            _ if unborn => &["merge", "--ff-only", "FETCH_HEAD"],
            PullMode::FastForwardOnly => &["merge", "--ff-only", "FETCH_HEAD"],
            PullMode::Merge => &["merge", "--ff", "--no-edit", "FETCH_HEAD"],
            PullMode::Rebase => &["rebase"],
        })
    }

    fn commit_patch_as(&self, commit_id: &str, line_ends: LineEnds) -> Result<Vec<Patch>, DomainError> {
        self.open_repo()?;
        if !is_hex_revision(commit_id) {
            return Err(DomainError::Unknown(format!(
                "invalid commit: {commit_id:?}"
            )));
        }
        // -m --first-parent: a merge (and a stash, which is a merge commit) diffs against
        // its first parent. Without it `git show` prints a combined diff, usually empty.
        let mut args = vec!["show", "--format=", "--unified=3", "-m", "--first-parent"];
        args.extend(line_ends_option(line_ends));
        args.push(commit_id);
        let text = run_git_patch(&self.repo_path, &args)?;
        Ok(parse_patches(&text))
    }

    fn file_patch_as(&self, path: &str, place: FileDisposition, line_ends: LineEnds) -> Result<Patch, DomainError> {
        let empty_tree = empty_tree(&self.open_repo()?);
        require_safe_path(path)?;
        if place == FileDisposition::Untracked {
            return match self.on_disk(path, u64::MAX)? {
                OnDisk::File(bytes) if !bytes.contains(&0) => self.untracked_patch(path),
                OnDisk::File(bytes) | OnDisk::Link(bytes) => Ok(patch_from_worktree(path, &bytes)),
                OnDisk::Outside => Err(leaves_the_tree(path)),
                OnDisk::Missing | OnDisk::TooLarge => {
                    Err(DomainError::Unknown(format!("could not read {path}: it is not there")))
                }
            };
        }
        let mut args = vec![LITERAL, "diff", "--unified=3"];
        args.extend(line_ends_option(line_ends));
        if place == FileDisposition::Staged {
            args.push("--cached");
        } else if self.find_on_disk(path)? == Found::Outside {
            // git reads through a junction, wherever it leads. Behind a link out of the tree there
            // is no file of this repository, so this is the index's one deleted, the disk not read.
            args.extend(["--cached", "-R", "--src-prefix=b/", "--dst-prefix=a/", &empty_tree]);
        }
        args.push("--");
        args.push(path);
        let text = run_git_patch(&self.repo_path, &args)?;
        Ok(single_patch(parse_patches(&text)).unwrap_or(Patch {
            path: path.to_string(),
            hunks: Vec::new(),
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        }))
    }

    fn diff_texts(&self, source: &DiffSource) -> Result<DiffTexts, DomainError> {
        self.open_repo()?;
        let (left, right) = match source {
            DiffSource::Commit { id, path } => {
                require_diff_commit_id(id)?;
                require_safe_path(path)?;
                let (id, parent) = self.commit_and_parent(id)?;
                if let Some(parent) = parent {
                    at_once(
                        || self.side(Some(&parent), &self.path_before(&parent, &id, path)?),
                        || self.side(Some(&id), path),
                    )?
                } else {
                    (Side::Absent, self.side(Some(&id), path)?)
                }
            }
            DiffSource::File { path, place } => {
                require_safe_path(path)?;
                match place {
                    FileDisposition::Untracked => (Side::Absent, self.disk_side(path, *place)?),
                    FileDisposition::Unstaged => {
                        (self.side(None, path)?, self.disk_side(path, *place)?)
                    }
                    FileDisposition::Staged => {
                        // `file_patch` limits `diff --cached` to `path`, which never pairs a
                        // rename: its hunks are against `HEAD:<path>` (empty for a new name).
                        let unborn = self.open_repo()?.head().map_err(unknown_with_causes)?.is_unborn();
                        at_once(
                            || if unborn { Ok(Side::Absent) } else { self.side(Some("HEAD"), path) },
                            || self.side(None, path),
                        )?
                    }
                }
            }
        };
        if left == Side::TooLarge || right == Side::TooLarge {
            return Ok(DiffTexts::TooLarge);
        }
        let (left, right) = (left.read(), right.read());
        let too_large = |bytes: &Option<Vec<u8>>| bytes.as_ref().is_some_and(|bytes| bytes.len() > MAX_DIFF_SIDE);
        if too_large(&left) || too_large(&right) {
            return Ok(DiffTexts::TooLarge);
        }
        let binary =
            |bytes: &Option<Vec<u8>>| bytes.iter().flatten().take(BINARY_SNIFF).any(|byte| *byte == 0);
        if binary(&left) || binary(&right) {
            return Ok(DiffTexts::Binary);
        }
        let text = |bytes: Option<Vec<u8>>| bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        Ok(DiffTexts::Text { left: text(left), right: text(right) })
    }

    fn discard_path(&self, path: &str, place: FileDisposition) -> Result<(), DomainError> {
        self.open_repo()?;
        require_safe_path(path)?;
        if place == FileDisposition::Untracked {
            let full = std::path::Path::new(&self.repo_path).join(path);
            return std::fs::remove_file(full).map_err(|error| {
                DomainError::Unknown(format!("could not discard {path}: {error}"))
            });
        }
        let command: &[&str] = if place == FileDisposition::Unstaged && self.staged_text_exists(path)? {
            // From the index, so what is staged stays, in the index and on disk.
            &["restore", "--worktree"]
        } else if tracked_at_head(&self.repo_path, path)? {
            &["restore", "--source=HEAD", "--staged", "--worktree"]
        } else {
            &["rm", "--quiet", "-f"]
        };
        run_git_paths(&self.repo_path, command, &[path.to_string()])
    }

    fn stage_hunk(&self, path: &str, hunk: &Hunk) -> Result<(), DomainError> {
        self.open_repo()?;
        require_safe_path(path)?;
        let change = self.require_hunks_apply(path, FileDisposition::Unstaged)?;
        let patch = render_hunk(path, &hunk.clone().placed_on(HunkBase::Old), &change)?;
        run_git_stdin(
            &self.repo_path,
            &["apply", "--cached", "--recount", "--whitespace=nowarn"],
            &patch,
        )
    }

    fn discard_hunk(
        &self,
        path: &str,
        hunk: &Hunk,
        place: FileDisposition,
    ) -> Result<(), DomainError> {
        self.open_repo()?;
        require_safe_path(path)?;
        let change = self.require_hunks_apply(path, place)?;
        let patch = render_hunk(path, &hunk.clone().placed_on(HunkBase::New), &change)?;
        let args: &[&str] = if place == FileDisposition::Staged {
            &[
                "apply",
                "--cached",
                "--reverse",
                "--recount",
                "--whitespace=nowarn",
            ]
        } else {
            &["apply", "--reverse", "--recount", "--whitespace=nowarn"]
        };
        run_git_stdin(&self.repo_path, args, &patch)
    }

    fn stashes(&self) -> Result<Vec<Stash>, DomainError> {
        self.open_repo()?;
        let text = run_git_stdout(&self.repo_path, &stash::LIST_ARGS)?;
        stash::parse_stash_list(&text)
    }

    fn unpushed_commits(&self) -> Result<Vec<String>, DomainError> {
        let repo = gix::open_opts(&self.repo_path, whoever_owns_it()).map_err(open_error)?;
        // An unborn HEAD has no commits to be unpushed.
        if repo.remote_names().is_empty() || repo.head().map_err(unknown)?.id().is_none() {
            return Ok(vec![]);
        }
        let text = run_git_stdout(
            &self.repo_path,
            &["rev-list", "--max-count=1000", "HEAD", "--not", "--remotes"],
        )?;
        Ok(text.lines().map(str::to_string).collect())
    }

    fn include_upstreams_in_history(&self, include: bool) {
        self.upstreams_in_history.store(include, std::sync::atomic::Ordering::Relaxed);
    }

    fn incoming_commits(&self) -> Result<core_domain::FetchedAhead, DomainError> {
        // They are marked in the history, so there are none to mark when it leaves them out.
        if !self.upstreams_in_history() {
            return Ok(Default::default());
        }
        let repo = self.open_repo()?;
        let followed = branch_upstreams(&self.repo_path)?;
        if followed.is_empty() {
            return Ok(Default::default());
        }
        let upstream_tips = followed.iter().map(|(branch, _, id)| (branch.clone(), id.to_string())).collect();
        let mut upstreams: Vec<(&String, &gix::ObjectId)> = Vec::new();
        for (_, name, id) in &followed {
            if upstreams.iter().all(|(known, _)| *known != name) {
                upstreams.push((name, id));
            }
        }
        // Ids, not names: a ref is never read as an option, and one that moves meanwhile
        // changes nothing. `--branches HEAD` is every local branch and a detached checkout.
        let ids: Vec<String> = upstreams.iter().map(|(_, id)| id.to_string()).collect();
        let mut args = vec!["rev-list", INCOMING_LIMIT];
        args.extend(ids.iter().map(String::as_str));
        args.push("--not");
        args.push("--branches");
        if repo.head().map_err(unknown)?.id().is_some() {
            args.push("HEAD");
        }
        let text = run_git_stdout(&self.repo_path, &args)?;
        Ok(core_domain::FetchedAhead { commits: text.lines().map(str::to_string).collect(), upstream_tips })
    }

    fn line_counts(&self, untracked: &[String]) -> Result<LineCounts, DomainError> {
        let repo = self.open_repo()?;
        let workdir = repo.workdir().ok_or_else(|| unknown("a bare repository has no working tree"))?;
        let staged_base = if repo.head_id().is_ok() { "HEAD".to_string() } else { empty_tree(&repo) };
        Ok(LineCounts {
            staged: status::staged_line_counts(&self.repo_path, &staged_base),
            unstaged: status::unstaged_line_counts(&self.repo_path),
            untracked: status::untracked_line_counts(workdir, untracked),
        })
    }

    fn stash_push(&self, message: &str, include_untracked: bool) -> Result<(), DomainError> {
        self.stash(message, &[], include_untracked)
    }

    fn stash_push_paths(&self, message: &str, paths: &[String]) -> Result<(), DomainError> {
        if paths.is_empty() {
            return self.stash(message, &[], false);
        }
        let status = self.read_status(false)?;
        let chosen: std::collections::HashSet<&str> = paths.iter().map(String::as_str).collect();
        let covers = |files: &[String]| files.iter().all(|file| chosen.contains(file.as_str()));
        // Every change is a plain stash, which has no list to be too long.
        if covers(&status.staged_files) && covers(&status.unstaged_files) && covers(&status.untracked_files) {
            return self.stash(message, &[], true);
        }
        // git hands the names on to commands of its own, on their command lines. Too many and it
        // stops half way, with a stash made and every change still in place.
        let length: usize = paths.iter().map(|path| path.encode_utf16().count() + 3).sum();
        if length > STASH_NAMES_LIMIT {
            return Err(DomainError::Unknown(format!(
                "{} are too many files to stash by name. Nothing was changed. Stash every change, or choose fewer files.",
                paths.len()
            )));
        }
        // git refuses the whole list over one untracked file, unless told to take those too. Only
        // when one was chosen: a folder's name would otherwise take every untracked file in it.
        let untracked = status.untracked_files.iter().any(|file| chosen.contains(file.as_str()));
        self.stash(message, paths, untracked)
    }

    fn abort_operation(&self, operation: RepoOperation) -> Result<(), DomainError> {
        self.open_repo()?;
        run_git(&self.repo_path, &[operation_command(operation), "--abort"])
    }

    fn continue_operation(&self, operation: RepoOperation) -> Result<(), DomainError> {
        operation::finish(&self.repo_path, self.open_repo()?.git_dir(), operation)
    }

    fn skip_operation(&self, operation: RepoOperation) -> Result<(), DomainError> {
        operation::skip(&self.repo_path, self.open_repo()?.git_dir(), operation)
    }

    fn resolve_conflict(&self, path: &str, side: ConflictSide) -> Result<(), DomainError> {
        self.open_repo()?;
        operation::take_side(&self.repo_path, path, side)
    }

    fn merge_tool(&self) -> Result<Option<String>, DomainError> {
        self.open_repo()?;
        // `git config` exits 1 when a key is unset: that is an answer, not a failure.
        let read = |args: &[&str]| -> Result<String, DomainError> {
            let output = command::git_output(&self.repo_path, args)?;
            match output.status.code() {
                Some(0) | Some(1) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
                _ => Err(unknown(String::from_utf8_lossy(&output.stderr).trim())),
            }
        };
        let chosen = read(&["config", "--get", "merge.tool"])?;
        let defined = read(&["config", "--name-only", "--get-regexp", r"^mergetool\..+\.cmd$"])?;
        Ok(pick_merge_tool(chosen.trim(), &defined, bundled_resolver().is_some()))
    }

    fn merge_preview(&self, name: &str) -> Result<MergePreview, DomainError> {
        self.open_repo()?;
        require_branch_name(name)?;
        // `-z`: names as they are. Without it git quotes one with an accent in it.
        let names = |listing: &[u8]| -> Vec<String> {
            listing
                .split(|byte| *byte == 0)
                .filter(|name| !name.is_empty())
                .map(|name| String::from_utf8_lossy(name).into_owned())
                .collect()
        };
        let count = command::run_git_stdout(&self.repo_path, &["rev-list", "--count", &format!("HEAD..{name}")])?;
        let commits = count.trim().parse::<usize>().map_err(unknown)?;
        if commits == 0 {
            return Ok(MergePreview::default());
        }
        // Exit 1 is "not an ancestor": an answer, not a failure.
        let ancestor = command::git_output(&self.repo_path, &["merge-base", "--is-ancestor", "HEAD", name])?;
        let fast_forward = ancestor.status.code() == Some(0);
        let changed = command::git_output(
            &self.repo_path,
            &["diff", "-z", "--name-only", &format!("HEAD...{name}")],
        )?;
        require_listing(&changed, "diff")?;
        let files = names(&changed.stdout);
        // `merge-tree --write-tree` merges in memory: it writes objects, never the index, the
        // working tree or a ref. Exit 0 is a clean merge, 1 a merge with conflicts.
        let merged = command::git_output(
            &self.repo_path,
            &["merge-tree", "--write-tree", "-z", "--name-only", "--no-messages", "HEAD", name],
        )?;
        let conflicts = match merged.status.code() {
            Some(0) => Vec::new(),
            // The first field is the merged tree; the conflicted paths follow.
            Some(1) => names(&merged.stdout).into_iter().skip(1).collect(),
            _ => return Err(unknown(String::from_utf8_lossy(&merged.stderr).trim())),
        };
        Ok(MergePreview { commits, fast_forward, files, conflicts })
    }

    fn run_merge_tool(&self, path: &str, tool: &str, look: &core_domain::MergeToolLook) -> Result<(), DomainError> {
        self.open_repo()?;
        require_safe_path(path)?;
        if tool.is_empty() || tool.starts_with('-') || tool.contains(char::is_whitespace) {
            return Err(unknown(format!("not a merge tool name: {tool:?}")));
        }
        operation::require_both_sides(&self.repo_path, path)?;
        if tool == BUILTIN_MERGE_TOOL {
            let resolver = bundled_resolver()
                .ok_or_else(|| unknown("Cthulhu Resolve is not built or installed beside the app"))?;
            // git's shell expands $BASE and the rest; the path is quoted for it. The look's words
            // are quoted so that the shell reads each as it is, whatever a font is called.
            let look: String = look.arguments().iter().map(|word| format!(" {}", shell_word(word))).collect();
            let command = format!(
                r#"mergetool.{tool}.cmd="{}" merge --base "$BASE" --local "$LOCAL" --remote "$REMOTE" --merged "$MERGED"{look}"#,
                resolver.to_string_lossy().replace('\\', "/"),
            );
            let trust = format!("mergetool.{tool}.trustExitCode=true");
            // The resolver keeps its own backup before the first save.
            return run_git(
                &self.repo_path,
                &[LITERAL, "-c", &command, "-c", &trust, "-c", "mergetool.keepBackup=false", "mergetool", "--no-prompt", "--tool", tool, "--", path],
            );
        }
        run_git(&self.repo_path, &[LITERAL, "mergetool", "--no-prompt", "--tool", tool, "--", path])
    }

    fn compare_file_as(&self, path: &str, left: &str, right: Option<&str>, line_ends: LineEnds) -> Result<Patch, DomainError> {
        self.open_repo()?;
        require_safe_path(path)?;
        let left_bytes = self.version_bytes(path, Some(left))?;
        let right_bytes = self.version_bytes(path, right)?;
        let scratch = CompareScratch::new()?;
        let left_file = scratch.write("left", &left_bytes)?;
        let right_file = scratch.write("right", &right_bytes)?;
        let mut args = vec!["diff", "--no-index", "--no-color", "--no-ext-diff", "--unified=3"];
        args.extend(line_ends_option(line_ends));
        args.extend(["--", &left_file, &right_file]);
        let output = command::git_output(&self.repo_path, &args)?;
        // 0: same, 1: different. Anything else is git refusing.
        if !matches!(output.status.code(), Some(0) | Some(1)) {
            return Err(DomainError::Unknown(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
        let mut patch = parse_patches(&output.stdout).into_iter().next().unwrap_or(Patch {
            path: path.to_string(),
            hunks: Vec::new(),
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        });
        patch.path = path.to_string();
        Ok(patch)
    }

    fn compared_text(&self, path: &str, right: Option<&str>) -> Result<String, DomainError> {
        self.open_repo()?;
        require_safe_path(path)?;
        let bytes = self.version_bytes(path, right)?;
        if bytes.len() > MAX_DIFF_SIDE {
            return Err(DomainError::Unknown(format!("{path} is too large to show whole")));
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn append_gitignore(&self, patterns: &[String]) -> Result<(), DomainError> {
        self.open_repo()?;
        if patterns.is_empty() {
            return Err(DomainError::Unknown(
                "gitignore patterns must not be empty".to_string(),
            ));
        }
        for pattern in patterns {
            require_gitignore_pattern(pattern)?;
        }
        // Following a link would write outside the repository. No git this adapter runs reads a
        // `.gitignore` that is one, but git for Windows in a terminal does (see `git_program`).
        if matches!(self.find_on_disk(".gitignore")?, Found::Link(_) | Found::Outside) {
            return Err(DomainError::Unknown(".gitignore is a link, which GitCthulhu does not follow".to_string()));
        }
        let path = std::path::Path::new(&self.repo_path).join(".gitignore");
        let mut body = if path.exists() {
            std::fs::read_to_string(&path).map_err(unknown)?
        } else {
            String::new()
        };
        if !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        for pattern in patterns {
            if body.lines().any(|line| line.trim() == pattern.trim()) {
                continue;
            }
            body.push_str(pattern.trim());
            body.push('\n');
        }
        std::fs::write(&path, body).map_err(unknown)
    }

    fn stash_apply(&self, commit_id: &str) -> Result<(), DomainError> {
        let stash_ref = self.listed_stash(commit_id)?;
        run_git(&self.repo_path, &["stash", "apply", &stash_ref])
    }

    fn stash_pop(&self, commit_id: &str) -> Result<(), DomainError> {
        let stash_ref = self.listed_stash(commit_id)?;
        run_git(&self.repo_path, &["stash", "pop", &stash_ref])
    }

    fn stash_drop(&self, commit_id: &str) -> Result<(), DomainError> {
        let stash_ref = self.listed_stash(commit_id)?;
        run_git(&self.repo_path, &["stash", "drop", &stash_ref])
    }

    fn lost_stashes(&self) -> Result<Vec<LostStash>, DomainError> {
        self.open_repo()?;
        let listed: std::collections::HashSet<String> = run_git_stdout(
            &self.repo_path,
            &["stash", "list", "--format=%H"],
        )?
        .lines()
        .map(|line| line.trim().to_string())
        .collect();
        let fsck = run_git_stdout(&self.repo_path, &stash::FSCK_ARGS)?;
        let mut ids = String::new();
        for id in stash::unreachable_commit_ids(&fsck).into_iter().filter(|id| !listed.contains(*id)) {
            ids.push_str(id);
            ids.push('\n');
        }
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        // One git call for every candidate: a repository with years of rebases has thousands.
        let log = command::run_git_stdin_stdout(&self.repo_path, &stash::CANDIDATE_ARGS, ids.into_bytes())?;
        Ok(stash::parse_candidates(&log))
    }

    fn apply_stash_commit(&self, commit_id: &str) -> Result<(), DomainError> {
        self.open_repo()?;
        require_hex_commit(commit_id)?;
        run_git(&self.repo_path, &["stash", "apply", commit_id])
    }
}

/// gix's message for a failed open says what failed ("Failed to load the git configuration"); the
/// why is in its causes, so they are kept.
fn open_error(error: gix::Error) -> DomainError {
    if gix::error::classify(&error).is_not_found() {
        DomainError::RepositoryNotFound
    } else {
        unknown_with_causes(error)
    }
}

/// Opens a repository so that its own settings are read whoever owns its folder. By default `gix`
/// leaves out, without a word, the `remote.*` settings of a folder the user does not own, such as
/// one that belongs to Administrators, which git for Windows accepts. Only for a read that takes
/// the settings as text: they are not to choose a program to run. The folder is trusted no more
/// than before.
fn whoever_owns_it() -> gix::open::Options {
    gix::open::Options::default().filter_config_section(|_| true)
}

/// [`GitRepository::remote_branch`] in an open repository.
fn remote_branch_in(repo: &gix::Repository, branch: &str, is_remote: bool) -> Result<Option<RemoteBranch>, DomainError> {
    let remotes: Vec<String> = repo.remote_names().iter().map(ToString::to_string).collect();
    let has = |remote: &str, name: &str| {
        repo.try_find_reference(&format!("refs/remotes/{remote}/{name}")).is_ok_and(|found| found.is_some())
    };
    let found = if is_remote {
        // A remote's name may hold a slash: the longest that fits is the one.
        remotes
            .iter()
            .filter_map(|remote| Some((remote.as_str(), branch.strip_prefix(remote.as_str())?.strip_prefix('/')?)))
            .max_by_key(|(remote, _)| remote.len())
            .filter(|(remote, name)| *name != "HEAD" && has(remote, name))
            .map(|(remote, name)| (remote.to_string(), name.to_string()))
    } else {
        counterpart_of(repo, branch, &remotes, &has)
    };
    let Some((remote, name)) = found else {
        return Ok(None);
    };
    let address = repo
        .find_remote(remote.as_str())
        .map_err(unknown)?
        .url(gix::remote::Direction::Fetch)
        .map(|url| url.to_bstring().to_string());
    Ok(address.map(|address| RemoteBranch { name, remote, address }))
}

/// The remote and the branch on it that the local `branch` stands for, as
/// [`GitRepository::remote_branch`] orders them. `has` says whether a remote has a branch.
fn counterpart_of(
    repo: &gix::Repository,
    branch: &str,
    remotes: &[String],
    has: &dyn Fn(&str, &str) -> bool,
) -> Option<(String, String)> {
    let full = gix::refs::FullName::try_from(format!("refs/heads/{branch}")).ok()?;
    // "." (a branch that tracks a local one) and a bare URL are no remote's name.
    let tracked_remote = repo
        .branch_remote_name(full.as_ref().shorten(), gix::remote::Direction::Fetch)
        .and_then(|name| name.as_symbol().map(str::to_string))
        .filter(|name| remotes.contains(name));
    let same_name: Vec<&String> = remotes.iter().filter(|remote| has(remote, branch)).collect();
    let pick = |wanted: &str| same_name.iter().find(|remote| remote.as_str() == wanted).copied();
    let remote = tracked_remote.as_deref().and_then(pick).or_else(|| pick("origin")).or(match same_name.as_slice() {
        [only] => Some(*only),
        _ => None,
    });
    if let Some(remote) = remote {
        return Some((remote.clone(), branch.to_string()));
    }
    let remote = tracked_remote?;
    let merge = repo.branch_remote_ref_name(full.as_ref(), gix::remote::Direction::Fetch)?.ok()?;
    let name = merge.as_bstr().to_string().strip_prefix("refs/heads/")?.to_string();
    has(&remote, &name).then_some((remote, name))
}

fn stash_ref(index: usize) -> String {
    format!("stash@{{{index}}}")
}

fn validate_directory(path: &str) -> Result<(), DomainError> {
    if path.trim().is_empty() || path.contains('\0') || path.starts_with('-') {
        Err(DomainError::Unknown(format!("invalid path: {path:?}")))
    } else {
        Ok(())
    }
}

fn validate_clone_url(url: &str) -> Result<(), DomainError> {
    let url = url.trim();
    if url.is_empty() || url.contains(['\0', '\n', '\r']) || url.starts_with('-') {
        Err(DomainError::Unknown(format!("invalid clone URL: {url:?}")))
    } else {
        Ok(())
    }
}

/// The file git writes what a fetch brought into, in the git folder of the worktree it ran from.
const FETCH_HEAD: &str = "FETCH_HEAD";
/// The folder, in the repository's own git folder, that holds each linked worktree's git folder.
const LINKED_WORKTREES: &str = "worktrees";
/// git's last lines kept to explain a failed clone.
const CLONE_ERROR_LINES: usize = 12;

/// Remove the folder a clone that did not finish left behind. git may still be releasing its
/// files for a moment after it is stopped, so a few tries are made. `None` when it is gone.
fn remove_partial_clone(destination: &std::path::Path) -> Option<std::io::Error> {
    let mut last = None;
    for attempt in 0..10 {
        if !destination.exists() {
            return None;
        }
        match std::fs::remove_dir_all(destination) {
            Ok(()) => return None,
            Err(error) => last = Some(error),
        }
        std::thread::sleep(std::time::Duration::from_millis(100 * (attempt + 1)));
    }
    last
}

/// A folder name to clone into: one plain name, never a path or something git reads as an option.
fn validate_folder_name(name: &str) -> Result<(), DomainError> {
    let bad = name.trim().is_empty()
        || name != name.trim()
        || name == "."
        || name == ".."
        || name.starts_with('-')
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|', '\0', '\n', '\r']);
    if bad {
        Err(DomainError::Unknown(format!("not a folder name: {name:?}")))
    } else {
        Ok(())
    }
}

/// The last path segment of a clone URL, without a trailing `.git`.
fn repository_name(url: &str) -> Result<String, DomainError> {
    let trimmed = url.trim().trim_end_matches(['/', '\\']);
    let segment = trimmed.rsplit(['/', '\\', ':']).next().unwrap_or("").trim();
    let name = segment.strip_suffix(".git").unwrap_or(segment);
    if name.is_empty() || name == "." || name == ".." {
        Err(DomainError::Unknown(
            "Clone URL has no repository name.".to_string(),
        ))
    } else {
        Ok(name.to_string())
    }
}

impl GitoxideAdapter {
    /// One side of a compare in working-tree form: the file on disk when `revision` is `None`,
    /// else `<revision>:<path>` through the checkout filters (so CRLF matches the disk).
    /// A revision that exists but lacks the file, or a missing file on disk, reads as empty.
    fn version_bytes(&self, path: &str, revision: Option<&str>) -> Result<Vec<u8>, DomainError> {
        let Some(revision) = revision else {
            return Ok(match self.on_disk(path, u64::MAX)? {
                OnDisk::File(bytes) | OnDisk::Link(bytes) => bytes,
                OnDisk::Missing | OnDisk::Outside | OnDisk::TooLarge => Vec::new(),
            });
        };
        require_compare_revision(revision)?;
        // `HEAD:a.txt`, or `:2:a.txt` for an index stage.
        let spec = format!("{revision}:{path}");
        let output = command::git_output(&self.repo_path, &["cat-file", "--filters", &spec])?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        // Tell "no such file at that revision" (empty side) from "no such revision" (error).
        let known = revision.starts_with(':')
            || command::git_output(
                &self.repo_path,
                &["rev-parse", "--verify", "--quiet", &format!("{revision}^{{commit}}")],
            )?
            .status
            .success();
        if known {
            Ok(Vec::new())
        } else {
            Err(DomainError::Unknown(format!("unknown revision: {revision}")))
        }
    }
}

/// One side of a diff window, as read.
#[derive(Debug, PartialEq, Eq)]
enum Side {
    /// That version of the file does not exist.
    Absent,
    /// Over [`MAX_DIFF_SIDE`], and not read.
    TooLarge,
    Read(Vec<u8>),
}

impl Side {
    /// The bytes read, if any.
    fn read(self) -> Option<Vec<u8>> {
        match self {
            Self::Read(bytes) => Some(bytes),
            Self::Absent | Self::TooLarge => None,
        }
    }
}

/// Where one side of a diff is, as far as can be told without starting git.
enum LookUp {
    Absent,
    /// A file, and its size.
    Blob(u64),
    Unsure,
}

/// Reads both sides of a diff at the same time: each may wait for a git of its own.
fn at_once(
    left: impl FnOnce() -> Result<Side, DomainError> + Send,
    right: impl FnOnce() -> Result<Side, DomainError>,
) -> Result<(Side, Side), DomainError> {
    // A scoped thread may borrow from this function's caller: it is joined before `scope` returns.
    let (left, right) = std::thread::scope(|scope| {
        let left = scope.spawn(left);
        let right = right();
        (left.join(), right)
    });
    let left = left.map_err(|_| unknown("reading the left side stopped"))?;
    Ok((left?, right?))
}

/// The most bytes of one side a diff window will take.
const MAX_DIFF_SIDE: usize = 4 * 1024 * 1024;
/// [`MAX_DIFF_SIDE`], as it is told.
const OVER_THE_LIMIT: &str = "is over 4 MB";

/// Why a file cannot be blamed.
fn no_lines(path: &str, why: &str) -> DomainError {
    DomainError::Unknown(format!("Blame cannot show {path}: it {why}."))
}
/// A NUL within this many leading bytes marks a side as binary.
const BINARY_SNIFF: usize = 8_000;

impl GitoxideAdapter {
    /// One side of a diff through the checkout filters: `<revision>:<path>`, or the index
    /// (`None`). A path that is not there is absent; anything else that stops git reading it
    /// (an unmerged index entry, a bad object, a failing filter) is an error.
    ///
    /// Starting git is slow (about 0.1 s on Windows), so it is started for the filters alone when
    /// the path can be looked up without it.
    fn side(&self, revision: Option<&str>, path: &str) -> Result<Side, DomainError> {
        // Its size first: a blob over the limit is never read into memory. The filters can still
        // grow a smaller one past it, which `diff_texts` checks once read.
        let size = match self.look_up(revision, path) {
            LookUp::Blob(size) => size,
            LookUp::Absent => return Ok(Side::Absent),
            LookUp::Unsure => match self.size_git_gives(revision, path)? {
                Some(size) => size,
                None => return Ok(Side::Absent),
            },
        };
        if size > MAX_DIFF_SIDE as u64 {
            return Ok(Side::TooLarge);
        }
        let spec = format!("{}:{path}", revision.unwrap_or(""));
        let output = command::git_output(&self.repo_path, &["cat-file", "--filters", &spec])?;
        require_listing(&output, "cat-file")?;
        Ok(Side::Read(output.stdout))
    }

    /// Finds `path` in a commit or the index (`None`) without starting git. Unsure is for git to
    /// say: what is no plain blob, what this clone lacks (git fetches it), what cannot be read,
    /// and a path not in the index, which may be unmerged there.
    fn look_up(&self, revision: Option<&str>, path: &str) -> LookUp {
        let Ok(repo) = self.open_repo() else {
            return LookUp::Unsure;
        };
        let id = match revision {
            Some(revision) => {
                let tree = repo.rev_parse_single(format!("{revision}^{{tree}}").as_str());
                let Some(tree) = tree.ok().and_then(|id| id.object().ok()).and_then(|object| object.try_into_tree().ok()) else {
                    return LookUp::Unsure;
                };
                match tree.lookup_entry(path.split('/')) {
                    Ok(Some(entry)) if entry.mode().is_blob_or_symlink() => entry.object_id(),
                    Ok(None) => return LookUp::Absent,
                    _ => return LookUp::Unsure,
                }
            }
            None => {
                let index = repo.index_or_empty();
                let entry = index.as_ref().ok().and_then(|index| index.entry_by_path(path.into()).map(|entry| (entry.id, entry.mode)));
                match entry {
                    Some((id, mode)) if mode != gix::index::entry::Mode::COMMIT => id,
                    _ => return LookUp::Unsure,
                }
            }
        };
        match repo.try_find_header(id) {
            Ok(Some(header)) if header.kind() == gix::object::Kind::Blob => LookUp::Blob(header.size()),
            _ => LookUp::Unsure,
        }
    }

    /// The size of `<revision>:<path>` as git gives it, or `None` when the path is not there.
    fn size_git_gives(&self, revision: Option<&str>, path: &str) -> Result<Option<u64>, DomainError> {
        let present = match revision {
            Some(revision) => {
                let output = command::git_output(
                    &self.repo_path,
                    &["--literal-pathspecs", "ls-tree", "-z", "--name-only", revision, "--", path],
                )?;
                require_listing(&output, "ls-tree")?;
                output.stdout.split(|byte| *byte == 0).any(|name| name == path.as_bytes())
            }
            None => {
                let output = command::git_output(
                    &self.repo_path,
                    &["--literal-pathspecs", "ls-files", "-s", "-z", "--", path],
                )?;
                require_listing(&output, "ls-files")?;
                let mut entries = output.stdout.split(|byte| *byte == 0).filter(|entry| !entry.is_empty()).peekable();
                if entries.peek().is_none() {
                    false
                } else if entries.any(|entry| entry.split(|byte| *byte == b'\t').next().is_some_and(|head| head.ends_with(b" 0"))) {
                    true
                } else {
                    return Err(DomainError::Unknown(format!("{path} is unmerged in the index")));
                }
            }
        };
        if !present {
            return Ok(None);
        }
        let spec = format!("{}:{path}", revision.unwrap_or(""));
        let size = command::git_output(&self.repo_path, &["cat-file", "-s", &spec])?;
        require_listing(&size, "cat-file -s")?;
        String::from_utf8_lossy(&size.stdout)
            .trim()
            .parse()
            .map(Some)
            .map_err(|_| DomainError::Unknown(format!("git cat-file -s gave no size for {spec}")))
    }

    /// The commit `id` names, and the parent it is shown against: its first, unless it has none or
    /// a shallow clone ends there.
    fn commit_and_parent(&self, id: &str) -> Result<(String, Option<String>), DomainError> {
        let repo = self.open_repo()?;
        let commit = repo
            .rev_parse_single(format!("{id}^{{commit}}").as_str())
            .ok()
            .and_then(|found| found.object().ok())
            .and_then(|object| object.try_into_commit().ok())
            .ok_or_else(|| DomainError::Unknown(format!("unknown commit: {id}")))?;
        let shallow = repo.shallow_commits().map_err(unknown_with_causes)?;
        let cut_here = shallow.is_some_and(|ends| ends.iter().any(|end| *end == commit.id));
        let parent = commit.parent_ids().next().filter(|_| !cut_here).map(|parent| parent.to_string());
        Ok((commit.id.to_string(), parent))
    }

    /// The name `path` of the commit `id` has in its `parent`: another one when `id` renamed it.
    fn path_before(&self, parent: &str, id: &str, path: &str) -> Result<String, DomainError> {
        // Git pairs only new files with old ones, so a file already there was not renamed.
        if let LookUp::Blob(_) = self.look_up(Some(parent), path) {
            return Ok(path.to_string());
        }
        // The rename pairing `commit_patch`'s `git show` makes: porcelain `diff` follows
        // `diff.renames` as `show` does (plumbing `diff-tree` ignores it), so the left side is
        // the file the patch's hunks were taken against.
        let listing = command::git_output(&self.repo_path, &["diff", "-z", "--name-status", parent, id])?;
        require_listing(&listing, "diff")?;
        let old = old_path_in(&listing.stdout, path);
        require_safe_path(&old)?;
        Ok(old)
    }

    /// The bytes `path` has in the commit `at`, refused when it is no file there or too large.
    fn committed_text(&self, path: &str, at: &str) -> Result<Vec<u8>, DomainError> {
        // `<mode> <type> <id> <size>`, a tab, the name.
        let listing = command::git_output(&self.repo_path, &[command::LITERAL, "ls-tree", "-l", "-z", at, "--", path])?;
        require_listing(&listing, "ls-tree")?;
        let listing = String::from_utf8_lossy(&listing.stdout).into_owned();
        let facts: Vec<&str> = listing.split('\t').next().unwrap_or_default().split_whitespace().collect();
        let [mode, "blob", id, size] = facts[..] else {
            return Err(no_lines(path, "is not there"));
        };
        if mode == LINK_MODE {
            return Err(no_lines(path, "is a link"));
        }
        if size.parse::<u64>().map_or(true, |size| size > MAX_DIFF_SIDE as u64) {
            return Err(no_lines(path, OVER_THE_LIMIT));
        }
        let output = command::git_output(&self.repo_path, &["cat-file", "blob", id])?;
        require_listing(&output, "cat-file")?;
        Ok(output.stdout)
    }

    /// The file on disk, a link as its text. A missing file is absent, and so is a tracked one
    /// behind a link that leaves the working tree, as git has it behind any symbolic link.
    fn disk_side(&self, path: &str, place: FileDisposition) -> Result<Side, DomainError> {
        match self.on_disk(path, MAX_DIFF_SIDE as u64)? {
            OnDisk::File(bytes) | OnDisk::Link(bytes) => Ok(Side::Read(bytes)),
            OnDisk::TooLarge => Ok(Side::TooLarge),
            OnDisk::Outside if place == FileDisposition::Untracked => Err(leaves_the_tree(path)),
            OnDisk::Missing | OnDisk::Outside => Ok(Side::Absent),
        }
    }
}

impl GitoxideAdapter {
    /// `path` in the working tree, following no link out of it.
    fn find_on_disk(&self, path: &str) -> Result<Found, DomainError> {
        WorkingTree::open(self.repo_path.as_ref())
            .and_then(|tree| tree.find(path))
            .map_err(|error| could_not_read(path, &error))
    }

    /// What `path` in the working tree holds, up to `limit` bytes of it.
    fn on_disk(&self, path: &str, limit: u64) -> Result<OnDisk, DomainError> {
        WorkingTree::open(self.repo_path.as_ref())
            .and_then(|tree| tree.read(path, limit))
            .map_err(|error| could_not_read(path, &error))
    }

    /// The patch that adds the untracked file `path`, which is no link, as git would store it:
    /// its line ends as `core.autocrlf` and the attributes have them, since `git apply --cached`
    /// puts a hunk's lines in the index as they are.
    fn untracked_patch(&self, path: &str) -> Result<Patch, DomainError> {
        let output = command::git_output(
            &self.repo_path,
            &[
                "diff",
                "--no-index",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--unified=3",
                "--",
                "/dev/null",
                path,
            ],
        )?;
        // 1: they differ, as a file and no file always do. Anything else is git refusing.
        if output.status.code() != Some(1) {
            return Err(DomainError::Unknown(command::git_failure_text(&output)));
        }
        let patch = parse_patches(&output.stdout).into_iter().next();
        let (hunks, binary) = patch.map(|patch| (patch.hunks, patch.binary)).unwrap_or_default();
        Ok(Patch {
            path: path.to_string(),
            hunks,
            binary,
            kind: core_domain::ChangeKind::Untracked,
            old_path: None,
        })
    }

    /// Refuse to apply a hunk of `path` when either side of its diff is a link. A hunk does
    /// not carry a link's file mode, so git would refuse it or, where a file and a link changed
    /// places, stage an ordinary file holding the wrong text.
    ///
    /// Gives what the diff does to the file: whether each side has it, which its hunk cannot say.
    fn require_hunks_apply(&self, path: &str, place: FileDisposition) -> Result<FileChange, DomainError> {
        let listed_mode = |args: &[&str]| -> Result<Option<String>, DomainError> {
            let mut all = vec!["--literal-pathspecs"];
            all.extend(args);
            all.extend(["--", path]);
            // A failure is an unborn `HEAD`, which holds nothing.
            let output = command::git_output(&self.repo_path, &all)?;
            if !output.status.success() {
                return Ok(None);
            }
            // `<mode> … <tab><name>`. Where a folder has the name, `ls-tree` lists that folder and
            // `ls-files` the files in it: the file itself is not there.
            let listing = String::from_utf8_lossy(&output.stdout);
            let first = listing.split('\0').next().and_then(|entry| entry.split_once('\t'));
            Ok(first
                .filter(|(_, name)| *name == path)
                .and_then(|(entry, _)| entry.split(' ').next())
                .filter(|mode| *mode != FOLDER_MODE)
                .map(str::to_string))
        };
        let index = listed_mode(&["ls-files", "-s", "-z"])?;
        let (old, new) = if place == FileDisposition::Staged {
            (listed_mode(&["ls-tree", "-z", "HEAD"])?, index)
        } else {
            let disk = match self.find_on_disk(path)? {
                Found::Outside => return Err(leaves_the_tree(path)),
                Found::Link(_) => Some(LINK_MODE.to_string()),
                Found::Missing => None,
                Found::There(full) => self.disk_mode(path, &full, index.as_deref())?,
            };
            (index, disk)
        };
        if [&old, &new].into_iter().flatten().any(|mode| mode == LINK_MODE) {
            return Err(DomainError::Unknown(format!(
                "{path} is or was a link: stage, unstage or discard the whole file"
            )));
        }
        Ok(match (old, new) {
            (None, Some(mode)) => FileChange::Added(mode),
            (Some(mode), None) => FileChange::Deleted(mode),
            (Some(_), Some(_)) | (None, None) => FileChange::Modified,
        })
    }

    /// The mode git would give what is at `full`, or nothing where a folder took the file's place.
    /// A repository inside this one is a folder that the index does list.
    fn disk_mode(
        &self,
        path: &str,
        full: &std::path::Path,
        index: Option<&str>,
    ) -> Result<Option<String>, DomainError> {
        let found = full.symlink_metadata().map_err(|error| could_not_read(path, &error))?;
        if found.is_dir() {
            return Ok(index.filter(|mode| *mode == REPOSITORY_MODE).map(str::to_string));
        }
        let mode = if is_executable(&found) && self.reads_executable_bits()? { EXECUTABLE_MODE } else { FILE_MODE };
        Ok(Some(mode.to_string()))
    }

    /// Whether git takes the disk's executable bits, as `core.fileMode` says.
    fn reads_executable_bits(&self) -> Result<bool, DomainError> {
        Ok(self.open_repo()?.config_snapshot().boolean("core.fileMode").unwrap_or(true))
    }
}

/// File modes as `ls-files -s`, `ls-tree` and a patch's headers write them.
const FILE_MODE: &str = "100644";
const EXECUTABLE_MODE: &str = "100755";
const LINK_MODE: &str = "120000";
const FOLDER_MODE: &str = "040000";
const REPOSITORY_MODE: &str = "160000";

#[cfg(unix)]
fn is_executable(found: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    found.permissions().mode() & 0o100 != 0
}

/// Windows keeps no executable bit.
#[cfg(not(unix))]
fn is_executable(_found: &std::fs::Metadata) -> bool {
    false
}

fn could_not_read(path: &str, error: &std::io::Error) -> DomainError {
    DomainError::Unknown(format!("could not read {path}: {error}"))
}

fn leaves_the_tree(path: &str) -> DomainError {
    DomainError::Unknown(format!("{path} is behind a link that leaves the repository"))
}

/// Where `path` was before a rename or copy, from `--name-status -z` output; `path` itself
/// when the listing does not rename it.
fn old_path_in(listing: &[u8], path: &str) -> String {
    let mut fields = listing.split(|byte| *byte == 0).map(|field| String::from_utf8_lossy(field).into_owned());
    while let Some(status) = fields.next() {
        if status.is_empty() {
            break;
        }
        if status.starts_with('R') || status.starts_with('C') {
            let (Some(old), Some(new)) = (fields.next(), fields.next()) else {
                break;
            };
            if new == path {
                return old;
            }
        } else if fields.next().is_none() {
            break;
        }
    }
    path.to_string()
}

/// Git's own words when a listing or read failed, as an error.
fn require_listing(output: &std::process::Output, what: &str) -> Result<(), DomainError> {
    if output.status.success() {
        Ok(())
    } else {
        Err(DomainError::Unknown(format!(
            "git {what} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// A revision name safe to hand to git: not empty, never option-like, never a range, never with
/// whitespace or control characters.
fn is_plain_revision_name(revision: &str) -> bool {
    !(revision.is_empty()
        || revision.starts_with('-')
        || revision.contains("..")
        || revision.chars().any(|c| c.is_control() || c == ' '))
}

/// A commit id for the diff window: a plain revision name without a colon.
fn require_diff_commit_id(id: &str) -> Result<(), DomainError> {
    if is_plain_revision_name(id) && !id.contains(':') {
        Ok(())
    } else {
        Err(DomainError::Unknown(format!("invalid commit: {id:?}")))
    }
}

/// A revision to compare against: a ref, a commit, or an index stage (`:1`, `:2`, `:3`).
fn require_compare_revision(revision: &str) -> Result<(), DomainError> {
    let stage = matches!(revision, ":1" | ":2" | ":3");
    let bad = !is_plain_revision_name(revision) || (revision.contains(':') && !stage);
    if bad {
        Err(DomainError::Unknown(format!("invalid revision: {revision:?}")))
    } else {
        Ok(())
    }
}

/// Two temporary files for `git diff --no-index`, removed when dropped.
struct CompareScratch {
    folder: std::path::PathBuf,
}

impl CompareScratch {
    fn new() -> Result<Self, DomainError> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let folder = std::env::temp_dir().join(format!(
            "gitcthulhu-compare-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&folder).map_err(unknown)?;
        Ok(Self { folder })
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<String, DomainError> {
        let file = self.folder.join(name);
        std::fs::write(&file, bytes).map_err(unknown)?;
        Ok(file.to_string_lossy().into_owned())
    }
}

impl Drop for CompareScratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// The id of the empty tree, which depends on how the repository names its objects.
fn empty_tree(repo: &gix::Repository) -> String {
    gix::ObjectId::empty_tree(repo.object_hash()).to_string()
}

fn is_hex_revision(commit_id: &str) -> bool {
    let length = commit_id.len();
    // Up to a whole SHA-256 id.
    (4..=64).contains(&length) && commit_id.chars().all(|c| c.is_ascii_hexdigit())
}

/// How `git ls-remote --exit-code` says that the remote has no such ref.
const LS_REMOTE_NO_MATCH: i32 = 2;

fn require_hex_commit(commit_id: &str) -> Result<(), DomainError> {
    if is_hex_revision(commit_id) {
        Ok(())
    } else {
        Err(DomainError::Unknown(format!(
            "invalid commit: {commit_id:?}"
        )))
    }
}

fn require_branch_name(name: &str) -> Result<(), DomainError> {
    let component_bad = name
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == ".." || part.ends_with(".lock"));
    let bad = name.is_empty()
        || name.starts_with('-')
        || name.starts_with('/')
        || name.ends_with('/')
        || component_bad
        || name.contains([
            '\0', '\n', '\r', ' ', '\t', '~', '^', ':', '?', '*', '[', '\\',
        ])
        || name.contains("..")
        || name.contains("@{");
    if bad {
        Err(DomainError::Unknown(format!(
            "invalid branch name: {name:?}"
        )))
    } else {
        Ok(())
    }
}

fn require_safe_path(path: &str) -> Result<(), DomainError> {
    let candidate = std::path::Path::new(path);
    let escapes = path.is_empty()
        || path.contains('\0')
        || path.starts_with('-')
        || candidate.is_absolute()
        || candidate
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir));
    if escapes {
        Err(DomainError::Unknown(format!("invalid path: {path:?}")))
    } else {
        Ok(())
    }
}

fn require_gitignore_pattern(pattern: &str) -> Result<(), DomainError> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains(['\n', '\r']) {
        return Err(DomainError::Unknown(format!(
            "invalid gitignore pattern: {pattern:?}"
        )));
    }
    // Strip a trailing slash for the path check; folder patterns keep it when written.
    let for_path = trimmed.trim_end_matches('/');
    require_safe_path(for_path)
}

/// Characters of file names, with a space and quotes each, that git can pass to a command of its own.
/// Windows allows 32,767 for the whole line; elsewhere the limit is about a million.
const STASH_NAMES_LIMIT: usize = if cfg!(windows) { 30_000 } else { 900_000 };

fn tracked_at_head(repo_path: &str, path: &str) -> Result<bool, DomainError> {
    match run_git_stdout(repo_path, &[LITERAL, "ls-tree", "--name-only", "HEAD", "--", path]) {
        Ok(names) => Ok(!names.is_empty()),
        Err(DomainError::Unknown(message))
            if message.to_ascii_lowercase().contains("not a valid object")
                || message.to_ascii_lowercase().contains("bad revision")
                || message.to_ascii_lowercase().contains("ambiguous argument") =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// The git subcommand that owns `operation`'s `--abort` and `--continue`.
fn operation_command(operation: RepoOperation) -> &'static str {
    match operation {
        RepoOperation::Merge => "merge",
        RepoOperation::Rebase => "rebase",
        RepoOperation::CherryPick => "cherry-pick",
        RepoOperation::Revert => "revert",
    }
}

/// The operation `state` records as in progress, in the port's terms.
fn operation_of(state: Option<gix::state::InProgress>) -> Option<RepoOperation> {
    use gix::state::InProgress;
    match state? {
        InProgress::Merge => Some(RepoOperation::Merge),
        InProgress::Rebase | InProgress::RebaseInteractive | InProgress::ApplyMailboxRebase => {
            Some(RepoOperation::Rebase)
        }
        InProgress::CherryPick | InProgress::CherryPickSequence => Some(RepoOperation::CherryPick),
        InProgress::Revert | InProgress::RevertSequence => Some(RepoOperation::Revert),
        InProgress::ApplyMailbox | InProgress::Bisect => None,
    }
}

/// The branch a local one follows, from its own configuration.
struct Followed {
    remote: String,
    /// Its full name there, such as `refs/heads/main`.
    merge: String,
    /// Its short name here, such as `origin/main`.
    upstream: String,
}

impl GitoxideAdapter {
    fn config(&self, key: &str) -> Option<String> {
        run_git_stdout(&self.repo_path, &["config", "--get", key]).ok().filter(|value| !value.is_empty())
    }

    fn followed(&self, branch: &str) -> Option<Followed> {
        let remote = self.config(&format!("branch.{branch}.remote"))?;
        let merge = self.config(&format!("branch.{branch}.merge"))?;
        let upstream = format!("{remote}/{}", merge.strip_prefix("refs/heads/").unwrap_or(&merge));
        Some(Followed { remote, merge, upstream })
    }

    /// The branch `branch` follows, once it is the one the user was shown.
    fn require_followed(&self, branch: &str, expected_upstream: &str) -> Result<Followed, DomainError> {
        let followed = self
            .followed(branch)
            .filter(|followed| followed.upstream == expected_upstream)
            .ok_or_else(|| DomainError::Unknown(UPSTREAM_CHANGED.to_string()))?;
        require_remote_name(&followed.remote)?;
        Ok(followed)
    }

    /// `git stash push [-u] [-m <message>] [-- <paths>…]`.
    fn stash(&self, message: &str, paths: &[String], include_untracked: bool) -> Result<(), DomainError> {
        self.open_repo()?;
        if message.contains('\0') {
            return Err(DomainError::Unknown(
                "stash message contains a null byte".to_string(),
            ));
        }
        let message = message.trim();
        let mut args: Vec<&str> = vec!["stash", "push"];
        if include_untracked {
            args.push("--include-untracked");
        }
        if !message.is_empty() {
            args.push("-m");
            args.push(message);
        }
        if paths.is_empty() {
            run_git(&self.repo_path, &args)
        } else {
            run_git_paths(&self.repo_path, &args, paths)
        }
    }

    /// The names of a rebase's two sides, from the files git keeps while it is stopped.
    fn rebase_sides(&self, git_dir: &std::path::Path) -> Option<core_domain::RebaseSides> {
        let read = |name: &str| {
            ["rebase-merge", "rebase-apply"]
                .iter()
                .find_map(|folder| std::fs::read_to_string(git_dir.join(folder).join(name)).ok())
                .map(|text| text.trim().to_string())
        };
        let short = |id: &str| id.chars().take(8).collect::<String>();
        let onto_id = read("onto")?;
        // The reflog has the name the rebase was given; several branches can be at that commit.
        let given = std::fs::read_to_string(git_dir.join("logs").join("HEAD")).ok().and_then(|log| {
            let (_, name) = log.lines().rev().find_map(|line| line.split_once(" (start): checkout "))?;
            // `git rebase` without a name writes the whole of the one it follows.
            (!is_hex_revision(name)).then(|| name.strip_prefix("refs/remotes/").unwrap_or(name).to_string())
        });
        let onto = given.or_else(|| self.branch_at(&onto_id)).unwrap_or_else(|| short(&onto_id));
        // `head-name` is "detached HEAD" when no branch is being rebased.
        let branch = read("head-name")
            .and_then(|name| name.strip_prefix("refs/heads/").map(str::to_string))
            .or_else(|| read("orig-head").map(|id| short(&id)))?;
        let number = |names: [&str; 2]| names.iter().find_map(|name| read(name)?.parse().ok());
        let step = number(["msgnum", "next"]).zip(number(["end", "last"]));
        Some(core_domain::RebaseSides { onto, branch, step })
    }

    /// A branch whose tip is `commit_id`, a remote one first: a pull rebases onto those.
    fn branch_at(&self, commit_id: &str) -> Option<String> {
        let points_at = format!("--points-at={commit_id}");
        ["refs/remotes", "refs/heads"].iter().find_map(|refs| {
            let names = run_git_stdout(&self.repo_path, &["for-each-ref", "--format=%(refname:short)%00%(symref)", &points_at, refs]).ok()?;
            // `origin/HEAD` only stands for another branch.
            let name = names.lines().find_map(|line| line.trim_end().strip_suffix('\0'))?;
            (!name.is_empty()).then(|| name.to_string())
        })
    }

    /// Where the stash whose commit is `commit_id` is in the list now. Pop and drop take only a
    /// position, and another worktree's stash moves them all.
    fn listed_stash(&self, commit_id: &str) -> Result<String, DomainError> {
        let found = self.stashes()?.into_iter().find(|stash| stash.commit_id == commit_id);
        found.map(|stash| stash_ref(stash.index)).ok_or_else(|| {
            DomainError::Unknown("That stash is no longer in the list. Nothing was changed.".to_string())
        })
    }

    /// Whether the index holds a version of `path` to go back to. `git add -N` lists a file
    /// without one, which `diff-files` calls added.
    fn staged_text_exists(&self, path: &str) -> Result<bool, DomainError> {
        let added = run_git_stdout(
            &self.repo_path,
            &[LITERAL, "diff-files", "--name-only", "--diff-filter=A", "--", path],
        )?;
        Ok(added.is_empty())
    }

    /// The short name of the branch HEAD is on. A detached HEAD has none to push.
    fn current_branch(&self) -> Result<String, DomainError> {
        run_git_stdout(&self.repo_path, &["symbolic-ref", "--quiet", "--short", "HEAD"])
            .map_err(|_| DomainError::Unknown(DETACHED_HEAD_CANNOT_BE_PUSHED.to_string()))
    }

    /// `Ok` when `git rev-parse HEAD` is `expected`; otherwise [`DomainError::HeadMoved`],
    /// with an empty `actual` when HEAD is unborn. A history rewrite checks this first, so an
    /// operation prepared against one HEAD never runs against another.
    fn require_head(&self, expected: &str) -> Result<(), DomainError> {
        let head = command::git_output(&self.repo_path, &["rev-parse", "--verify", "--quiet", "HEAD"])?;
        let actual = if head.status.success() {
            String::from_utf8_lossy(&head.stdout).trim().to_string()
        } else {
            String::new()
        };
        if actual == expected {
            Ok(())
        } else {
            Err(DomainError::HeadMoved {
                expected: expected.to_string(),
                actual,
            })
        }
    }
}

/// Major and minor from `git version`: "git version 2.47.1.windows.2",
/// "git version 2.39.3 (Apple Git-146)". `None` when the text is not in that form.
fn parse_git_version(text: &str) -> Option<(u32, u32)> {
    let number = text.trim().strip_prefix("git version ")?.split_whitespace().next()?;
    let mut parts = number.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((major, minor))
}

/// `--force-if-includes` arrived in git 2.30 and reads the branch's reflog. Without either,
/// or when the version could not be read, the lease guards alone.
fn force_guard(version: Option<(u32, u32)>, has_reflog: bool) -> ForceGuard {
    match version {
        Some(version) if version >= (2, 30) && has_reflog => ForceGuard::LeaseAndIncludes,
        _ => ForceGuard::LeaseOnly,
    }
}

/// The `git pull` arguments for each [`PullMode`]. `--no-rebase` and `--rebase` win over
/// `pull.rebase`, and `--ff` over `pull.ff`.
fn pull_args(mode: PullMode) -> &'static [&'static str] {
    match mode {
        PullMode::FastForwardOnly => &["pull", "--no-rebase", "--ff-only"],
        PullMode::Merge => &["pull", "--no-rebase", "--ff", "--no-edit"],
        PullMode::Rebase => &["pull", "--rebase"],
    }
}

/// A remote name that git cannot read as an option.
fn require_remote_name(remote: &str) -> Result<(), DomainError> {
    if remote.is_empty() || remote.starts_with('-') || remote.contains(['\0', '\n', '\r']) {
        Err(DomainError::Unknown(format!("invalid remote: {remote:?}")))
    } else {
        Ok(())
    }
}

/// A branch or remote-branch name handed to git as an argument: refused when empty,
/// option-like or carrying a control character, as `require_remote_name` does.
fn require_ref_name(name: &str) -> Result<(), DomainError> {
    if name.is_empty() || name.starts_with('-') || name.contains(['\0', '\n', '\r']) {
        Err(DomainError::Unknown(format!("invalid branch name: {name:?}")))
    } else {
        Ok(())
    }
}

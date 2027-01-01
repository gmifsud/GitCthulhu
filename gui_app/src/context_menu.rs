//! Right-click actions for every object the window lists: commits, local and remote branches,
//! tags, stashes, worktrees, and working-tree change rows. Pure: `context_actions` decides the
//! rows and their enabled state; the window maps each kind onto an existing message.

use crate::ref_admin::RefQuestion;
use core_domain::{Branch, FileDisposition, WorkingSetItem, Worktree, WorktreeBranch};

use crate::new_worktree::Upkeep;
use crate::selection::short_hash;
use crate::session::same_path;
use crate::tidy::{TidyAsk, TidyReach};

/// What the user right-clicked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ContextTarget {
    /// A file of a commit, a tag or a stash.
    CommitFile { commit: String, path: String },
    /// A folder of a commit's, a tag's or a stash's files. `path` has no slash at either end.
    CommitFolder { path: String },
    /// Lines of a blamed file: the commit that wrote them.
    Blamed(core_domain::BlameCommit),
    /// A commit row in the graph, with its subject line for copying.
    /// `parents` is how many parents the commit has: a merge has more than one.
    Commit { id: String, subject: String, parents: usize },
    /// Several commits selected together in the graph: each one's id and subject line, newest
    /// first. Nothing that changes history is offered on them.
    Commits { commits: Vec<(String, String)> },
    LocalBranch { name: String, tip: String },
    /// A remote-tracking branch such as `origin/feature/x`.
    RemoteBranch { name: String, tip: String },
    Tag { name: String, commit_id: String },
    Stash(core_domain::Stash),
    /// A remote's heading in the Explorer.
    Remote { name: String },
    /// The Fetch button.
    Fetch,
    /// A worktree: a tab, an Explorer row, a sidebar row or the history graph's working-copy row.
    /// `repository` is the folder of the repository it belongs to.
    Worktree { path: String, branch: String, is_main: bool, repository: String, marks: WorktreeMarks },
    /// A worktree of `repository` that git has a record of and whose folder is missing.
    MissingWorktree { repository: String, worktree: core_domain::MissingWorktree },
    /// A repository row of the sidebar's Repositories list.
    Repository { path: String, current: bool },
    /// The Repositories list's order control: Manual, A–Z, Group by kind.
    RepositoriesView,
    /// A workspace's chip in the title row (a working set, never All).
    Set { id: u32 },
    /// A row of the picked workspace, in the sidebar or as a tab of the strip. `set_name` is the
    /// workspace's name, for the labels; `item` is the row as it would be filed under another
    /// workspace.
    SetRow { set: u32, set_name: String, item: WorkingSetItem },
    /// A tab of the strip under a picked workspace, which offers `tab`'s menu and one more choice:
    /// "Remove from ‹workspace›" when the tab is one of its rows (`row`), else "Add to ‹workspace›".
    /// `tab` is the tab's worktree menu.
    StripTab { tab: Box<ContextTarget>, set: u32, set_name: String, row: bool },
    /// A file or folder row in the working-tree changes list.
    ChangePath {
        path: String,
        place: FileDisposition,
        is_dir: bool,
    },
    /// Several selected files in the working tree. The menu acts on all of them.
    Changes { files: Vec<crate::changes::MarkedFile> },
    /// A file with unresolved conflicts.
    Conflict { path: String, rebase: Option<core_domain::RebaseSides> },
    /// Text selected with the mouse, as selected.
    Text { text: String },
}

impl ContextTarget {
    /// The repository folder a worktree, a repository or a workspace row belongs to, for the menus
    /// that tag it.
    pub(crate) fn repository(&self) -> Option<&str> {
        match self {
            ContextTarget::Worktree { repository, .. } => Some(repository),
            ContextTarget::Repository { path, .. } => Some(path),
            ContextTarget::SetRow { item, .. } => Some(&item.repository),
            ContextTarget::StripTab { tab, .. } => tab.repository(),
            _ => None,
        }
    }
}

/// What the row a worktree menu opened on is, besides the worktree itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct WorktreeMarks {
    pub pinned: bool,
    pub hidden: bool,
    /// The row is in the sidebar's Pinned list, so its moves act on the pins.
    pub in_pinned_list: bool,
    /// A pin of a repository that is not open: only what needs no open repository is offered.
    pub foreign: bool,
    /// Git will not remove it, or clear its record, until it is unlocked.
    pub locked: bool,
    /// The menu is a tab's: it offers the repository's kind and organisation too.
    pub tab: bool,
}

/// Whether the lists a menu can move rows in are in the user's own order. Sorted A–Z there is
/// no order to change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct ListFacts {
    pub repositories_manual: bool,
    pub worktrees_manual: bool,
    /// Whether the list on screen is grouped by kind: the Repositories, or the picked workspace's rows.
    pub group_by_kind: bool,
    /// The workspace a chip's menu is for is the first / the last of them: there is nowhere to move
    /// it left / right.
    pub set_is_first: bool,
    pub set_is_last: bool,
    /// The workspace row the menu is for is pinned.
    pub row_pinned: bool,
    /// The repository the menu is for is a Backend or a Frontend, so it can have an organisation.
    pub organisable: bool,
    /// Whether the commit the menu is for can be changed.
    pub tidy: TidyReach,
}

/// One row in the context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContextAction {
    pub label: String,
    pub enabled: bool,
    pub kind: ContextActionKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ContextActionKind {
    OpenAsWorktree(core_domain::WorktreeBranch),
    DetachHead { commit_id: String },
    StageFiles(Vec<String>),
    UnstageFiles(Vec<String>),
    DiscardFiles(Vec<crate::changes::MarkedFile>),
    StashFiles(Vec<String>),
    IgnoreFiles(Vec<String>),
    /// `git rm --cached` these paths (they stay on disk), then add `ignore` to `.gitignore`.
    Untrack { paths: Vec<String>, ignore: Vec<String> },
    ResolveConflict { path: String, side: core_domain::ConflictSide },
    MarkResolved(String),
    /// Stage (or unstage when `unstage`) this path — a file or directory prefix.
    StageChange {
        path: String,
        unstage: bool,
    },
    /// Discard every matching change under `path` (file or folder prefix).
    DiscardChange {
        path: String,
        place: FileDisposition,
        is_dir: bool,
    },
    /// Append a `.gitignore` pattern for this path.
    IgnoreChange {
        path: String,
        is_dir: bool,
    },
    /// `git stash push -- <path>` (file or folder).
    StashChange { path: String },
    /// Reveal the path (or its parent for a file) in the OS file manager.
    OpenInOs { path: String, is_dir: bool },
    CheckoutBranch { name: String },
    /// Check out the local branch for a remote one, creating it (tracking) when missing.
    CheckoutRemote { remote: String, local: String },
    /// Open the New Branch dialog starting from any ref or commit.
    NewBranchFrom { start: String },
    /// Ask for the name of a tag on this commit.
    NewTag { commit_id: String },
    /// Ask before deleting this tag.
    DeleteTag { name: String },
    PushTag { remote: String, name: String },
    /// Open one of the dialogs that git is asked about first.
    AskRef(crate::ref_admin::RefQuestion),
    FetchAll,
    /// Fetch the branch a local branch follows; it need not be checked out.
    FetchBranch { name: String },
    /// Fast-forward a local branch to the branch it follows; it need not be checked out.
    PullBranch { name: String },
    MergeIntoCurrent { name: String },
    /// Merge this commit, whatever branch it is on, into the current branch.
    MergeCommit { id: String },
    RebaseCurrentOnto { name: String },
    RenameBranch { name: String },
    DeleteBranch { name: String },
    /// Pick a remote branch for the current branch to track.
    /// Open the Upstream dialog for a local branch.
    Upstream { branch: String },
    CherryPick { id: String },
    /// Record a new commit that undoes this one.
    Revert { id: String },
    ResetTo { id: String },
    /// Undo this commit, the HEAD one, keeping its changes staged.
    UndoCommit { id: String },
    /// Change commits that are already made, starting from this one.
    Tidy { ask: TidyAsk, id: String },
    CopyText { text: String },
    /// Narrow the diff to a folder of the selected commit's files and open the Diff window on
    /// it, as a double click on the folder does.
    OpenDiffFolder { path: String },
    OpenWorktreeTab { path: String },
    /// Open the Outgoing window on what a branch would push. `worktree` is where to read
    /// (`None`: the tab in front); `branch` is a local branch that need not be checked out
    /// (`None`: what is checked out there). It only reads, so it is offered while git is busy.
    ReviewOutgoing { worktree: Option<String>, branch: Option<String> },
    /// Open the Incoming window the same way: what a pull would bring, as of the last fetch.
    ReviewIncoming { worktree: Option<String>, branch: Option<String> },
    /// A worktree of `repository`, to go in workspace `set` when the row is of one.
    NewWorktree { repository: String, set: Option<u32> },
    /// Create a missing worktree again, clear its record, or unlock one.
    Upkeep { repository: String, path: String, upkeep: Upkeep },
    RemoveWorktree { path: String },
    /// Pin a worktree of `repository` to the sidebar (which shows it if it was hidden).
    PinWorktree { repository: String, path: String },
    UnpinWorktree { path: String },
    /// Hide a worktree of the open repository from its lists (which unpins it).
    HideWorktree { path: String },
    ShowWorktree { path: String },
    /// Move a row one step, or to the top, in the list it was right-clicked in.
    MoveInList { list: crate::sidebar::ListId, item: String, to: core_domain::ListMove },
    /// Take a repository off the Repositories list (asks first when it has an arrangement).
    ForgetRepository { path: String },
    /// A workspace's name, colour and icon.
    EditSet { id: u32 },
    /// A workspace's chip a step to the left (`Up`) or right (`Down`).
    MoveSet { id: u32, to: core_domain::ListMove },
    /// Delete a workspace; it asks first when the workspace has rows.
    DeleteSet { id: u32 },
    /// Choose a workspace to file this row under (or make one).
    AddToSet { item: WorkingSetItem },
    /// Add this row to the workspace `set` at once, as its last row.
    AddToWorkspace { set: u32, item: WorkingSetItem },
    /// Choose the kind of this repository folder, or Automatic.
    AskKind { repository: String },
    /// Choose the organisation of this repository folder (a Backend or a Frontend), or Automatic.
    AskOrganisation { repository: String },
    /// Put the Repositories list in his own order, or A–Z.
    SetRepositorySort(core_domain::ListSort),
    /// Group the Repositories list by kind, or stop.
    ToggleGroupByKind,
    /// Ask for his own name for a row of a workspace.
    RenameInSet { set: u32, folder: String },
    /// Ask for his own name for this repository folder; the folder is not renamed.
    RenameRepository { repository: String },
    /// Take a row out of a workspace and nothing else.
    RemoveFromSet { set: u32, folder: String },
    /// Show the history of a file: from the commit `from`, or from the current branch.
    FileHistory { path: String, from: Option<String> },
    /// Where a local branch has been.
    Reflog { branch: String },
    /// Blame the file as it was before a commit; `None` when that commit made it.
    BlameBefore(Option<core_domain::FileVersion>),
    /// Reveal an absolute folder (a worktree) in the OS file manager.
    OpenFolder { path: String },
    StashApply(core_domain::Stash),
    StashPop(core_domain::Stash),
    StashDrop(core_domain::Stash),
}

/// The local name a remote branch checks out as: `origin/feature/x` → `feature/x`.
pub(crate) fn local_name_for_remote(remote: &str) -> &str {
    remote.split_once('/').map_or(remote, |(_, rest)| rest)
}

/// "Upstream…" in a repository without a remote: grey, and the label says why.
const UPSTREAM_NO_REMOTE: &str = "Upstream… (no remote yet: press Publish first)";

/// Reverting a merge needs `-m` to pick the side to keep, which the menu cannot ask: the reason
/// is in the label, and the terminal does it.
fn revert_action(id: &str, parents: usize, idle: bool) -> ContextAction {
    if parents > 1 {
        action("Revert… (merge commit: use git revert -m in the terminal)", false, ContextActionKind::Revert { id: id.to_string() })
    } else {
        action("Revert…", idle, ContextActionKind::Revert { id: id.to_string() })
    }
}

/// The entries that change a commit already made. Across a merge they are grey, and the first says why.
fn tidy_actions(id: &str, reach: TidyReach, idle: bool) -> Vec<ContextAction> {
    let (free, has_older, why) = match reach {
        TidyReach::NotHere => return Vec::new(),
        TidyReach::Merge => (false, false, " (not across a merge)"),
        TidyReach::Free { has_older } => (true, has_older, ""),
    };
    let entry = |label: String, enabled: bool, ask: TidyAsk| {
        action(label, idle && enabled, ContextActionKind::Tidy { ask, id: id.to_string() })
    };
    vec![
        entry(format!("Change message…{why}"), free, TidyAsk::Reword),
        entry("Combine with the one before…".to_string(), has_older, TidyAsk::Combine),
        entry("Remove this commit…".to_string(), free, TidyAsk::Remove),
        entry("Tidy up from here…".to_string(), free, TidyAsk::List),
    ]
}

fn action(label: impl Into<String>, enabled: bool, kind: ContextActionKind) -> ContextAction {
    ContextAction {
        label: label.into(),
        enabled,
        kind,
    }
}

/// For the choices of the Repositories list's order menu: whether `kind` is the one in force (the
/// menu ticks it). `None` for every other kind of action, which has no tick.
pub(crate) fn view_choice_ticked(kind: &ContextActionKind, lists: ListFacts) -> Option<bool> {
    match kind {
        ContextActionKind::SetRepositorySort(core_domain::ListSort::Manual) => Some(lists.repositories_manual),
        ContextActionKind::SetRepositorySort(core_domain::ListSort::Name) => Some(!lists.repositories_manual),
        ContextActionKind::ToggleGroupByKind => Some(lists.group_by_kind),
        _ => None,
    }
}

/// Open-menu state: target plus approximate pointer position for the overlay.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ContextMenuState {
    pub target: ContextTarget,
    pub x: f32,
    pub y: f32,
    pub page: PageLink,
    pub tidy: TidyReach,
}

/// The web page of a branch on its remote's service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BranchPage {
    pub url: String,
    /// The remote branch the page is of, such as `origin/main`, when its name is not the name of
    /// the branch the menu is for.
    pub other_name: Option<String>,
}

/// What is known of the page of the branch an open menu is for. It is looked up when the menu
/// opens, so that no repository pays for it as it loads.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum PageLink {
    /// The menu is for no branch that can be looked up: it has no such row.
    #[default]
    NotAsked,
    Reading,
    /// Not on a remote, or on a service whose pages are not known.
    Missing,
    Found(BranchPage),
}

/// "Copy remote branch URL", greyed until there is one. It says which branch when that is not
/// the one the menu is for.
fn page_action(page: &PageLink) -> Option<ContextAction> {
    const LABEL: &str = "Copy remote branch URL";
    match page {
        PageLink::NotAsked => None,
        PageLink::Reading | PageLink::Missing => Some(action(LABEL, false, ContextActionKind::CopyText { text: String::new() })),
        PageLink::Found(BranchPage { url, other_name }) => {
            let label = other_name.as_ref().map_or_else(|| LABEL.to_string(), |name| format!("Copy URL of '{name}'"));
            Some(action(label, true, ContextActionKind::CopyText { text: url.clone() }))
        }
    }
}

/// "Pull" for local branch `name`, which need not be checked out. It only ever fast-forwards, so
/// the row says how many commits would come (as of the last fetch), and is grey with the reason
/// when the branch has diverged. A branch another worktree has checked out is pulled there, files
/// and all, so the row names that worktree. `current`: it is the branch of the tab in front.
fn pull_action(name: &str, current: bool, catalogue: &[Worktree], branches: &[Branch], can_run: bool) -> ContextAction {
    let kind = ContextActionKind::PullBranch { name: name.to_string() };
    let (ahead, behind) = branches
        .iter()
        .find(|branch| !branch.is_remote && branch.name == name)
        .map_or((0, 0), |branch| (branch.ahead, branch.behind));
    let other_worktree = (!current)
        .then(|| catalogue.iter().find(|row| row.branch == name))
        .flatten()
        .map(|row| crate::session::basename(&row.path));
    if ahead > 0 && behind > 0 {
        let how = match &other_worktree {
            _ if current => "use Pull in the top bar to merge or rebase".to_string(),
            Some(folder) => format!("merge or rebase in worktree '{folder}'"),
            None => "check it out to merge or rebase".to_string(),
        };
        return action(format!("Pull (diverged: {how})"), false, kind);
    }
    let count = match behind {
        0 => String::new(),
        1 => " 1 commit".to_string(),
        more => format!(" {more} commits"),
    };
    let place = other_worktree.map_or_else(String::new, |folder| format!(" into worktree '{folder}'"));
    action(format!("Pull{count}{place}"), can_run, kind)
}

/// Whether `branch` is already checked out in some catalogue worktree.
pub(crate) fn branch_checked_out_elsewhere(catalogue: &[Worktree], branch: &str) -> bool {
    catalogue.iter().any(|row| row.branch == branch)
}

/// `.gitignore` pattern for a change path (folders keep a trailing slash).
pub(crate) fn gitignore_pattern(path: &str, is_dir: bool) -> String {
    let trimmed = path.trim().trim_end_matches('/');
    if is_dir {
        format!("{trimmed}/")
    } else {
        trimmed.to_string()
    }
}

/// The actions of a commit's menu that are for one commit, as several selected commits list them.
const ONE_COMMIT_ACTIONS: [&str; 8] = [
    "New branch from here…",
    "New worktree from here…",
    "New tag here…",
    "Detach HEAD here",
    "Merge into current…",
    "Cherry-pick onto current…",
    "Reset current branch to here…",
    "Revert…",
];

/// Build menu rows for `target`. Pure; unit-tested. `head_is_merge`: the HEAD commit has more
/// than one parent. `page`: the page of the target's branch. `remotes`: with none, there is
/// nothing for "Upstream…" to track.
#[allow(clippy::too_many_arguments)]
pub(crate) fn context_actions(
    target: &ContextTarget,
    catalogue: &[Worktree],
    branches: &[Branch],
    active_head: Option<&str>,
    head_is_merge: bool,
    loading: bool,
    lists: ListFacts,
    page: &PageLink,
    remotes: &[String],
) -> Vec<ContextAction> {
    let idle = !loading;
    match target {
        ContextTarget::Commit { id, subject, parents } => {
            let short = short_hash(id);
            let on_head = active_head == Some(id.as_str());
            // A worktree already checked out here opens in a tab; only otherwise is a new one
            // offered. Offering to create one over an existing worktree made no sense.
            let mut actions: Vec<ContextAction> = catalogue
                .iter()
                .filter(|worktree| {
                    !worktree.branch.is_empty()
                        && branches.iter().any(|branch| !branch.is_remote && branch.name == worktree.branch && branch.tip == *id)
                })
                .map(|worktree| {
                    action(
                        format!("Open worktree '{}' in a tab", worktree.branch),
                        true,
                        ContextActionKind::OpenWorktreeTab { path: worktree.path.clone() },
                    )
                })
                .collect();
            actions.extend([
                action("New branch from here…", idle, ContextActionKind::NewBranchFrom { start: id.clone() }),
                action(
                    "New worktree from here…",
                    idle,
                    ContextActionKind::OpenAsWorktree(WorktreeBranch::New {
                        name: format!("wip/{short}"),
                        start: Some(id.clone()),
                    }),
                ),
                action("New tag here…", idle, ContextActionKind::NewTag { commit_id: id.clone() }),
                action(
                    "Start bisect: this one worked…",
                    idle && !on_head,
                    ContextActionKind::AskRef(RefQuestion::Bisect { good: id.clone() }),
                ),
                action("Detach HEAD here", idle && !on_head, ContextActionKind::DetachHead { commit_id: id.clone() }),
                action("Merge into current…", idle && !on_head, ContextActionKind::MergeCommit { id: id.clone() }),
                action("Cherry-pick onto current…", idle && !on_head, ContextActionKind::CherryPick { id: id.clone() }),
                action("Reset current branch to here…", idle && !on_head, ContextActionKind::ResetTo { id: id.clone() }),
                revert_action(id, *parents, idle),
            ]);
            if on_head {
                // A merge is not undone here (see `actions::MERGE_HEAD_REASON`).
                actions.push(action(
                    "Undo commit (keep changes)",
                    idle && !head_is_merge,
                    ContextActionKind::UndoCommit { id: id.clone() },
                ));
            }
            actions.extend(tidy_actions(id, lists.tidy, idle));
            actions.extend([
                action("Copy hash", true, ContextActionKind::CopyText { text: id.clone() }),
                action(format!("Copy short hash ({short})"), true, ContextActionKind::CopyText { text: short.to_string() }),
                action("Copy subject", !subject.is_empty(), ContextActionKind::CopyText { text: subject.clone() }),
            ]);
            // Every branch at this commit, local first, each copyable by name: the pills on the row,
            // without having to aim at one.
            let mut here: Vec<&Branch> = branches.iter().filter(|branch| branch.tip == *id).collect();
            here.sort_by_key(|branch| (branch.is_remote, branch.name.clone()));
            actions.extend(
                here.into_iter()
                    .map(|branch| action(format!("Copy '{}'", branch.name), true, ContextActionKind::CopyText { text: branch.name.clone() })),
            );
            actions
        }
        ContextTarget::Commits { commits } => {
            let lines = |part: fn(&(String, String)) -> &str| commits.iter().map(part).collect::<Vec<_>>().join("\n");
            let mut actions = vec![
                action("Copy ids", true, ContextActionKind::CopyText { text: lines(|commit| &commit.0) }),
                action("Copy subjects", true, ContextActionKind::CopyText { text: lines(|commit| &commit.1) }),
            ];
            // What acts on one commit is shown, greyed, with why. Each carries a copy of nothing
            // in place of its own action, so none can run on several commits by any route.
            actions.extend(ONE_COMMIT_ACTIONS.iter().map(|label| {
                action(format!("{label} ({})", crate::commit_span::SELECT_ONE), false, ContextActionKind::CopyText { text: String::new() })
            }));
            actions
        }
        ContextTarget::LocalBranch { name, tip } => {
            let current = branches
                .iter()
                .any(|branch| !branch.is_remote && branch.is_head && branch.name == *name);
            let elsewhere = branch_checked_out_elsewhere(catalogue, name);
            let mut actions = vec![
                action(
                    format!("Checkout '{name}'"),
                    idle && !current && !elsewhere,
                    ContextActionKind::CheckoutBranch { name: name.clone() },
                ),
                action(
                    format!("New branch from '{name}'…"),
                    idle,
                    ContextActionKind::NewBranchFrom { start: name.clone() },
                ),
                action(
                    "Open as worktree…",
                    idle && !current && !elsewhere,
                    ContextActionKind::OpenAsWorktree(WorktreeBranch::Existing(name.clone())),
                ),
                action(
                    format!("Merge '{name}' into current…"),
                    idle && !current,
                    ContextActionKind::MergeIntoCurrent { name: name.clone() },
                ),
                action(
                    format!("Rebase current onto '{name}'…"),
                    idle && !current,
                    ContextActionKind::RebaseCurrentOnto { name: name.clone() },
                ),
                action(
                    "Detach at tip",
                    idle && active_head != Some(tip.as_str()),
                    ContextActionKind::DetachHead { commit_id: tip.clone() },
                ),
                action("Fetch", idle && !remotes.is_empty(), ContextActionKind::FetchBranch { name: name.clone() }),
                pull_action(name, current, catalogue, branches, idle && !remotes.is_empty()),
                // By name, so a branch that is not checked out is listed without switching to it.
                action(
                    crate::outgoing_window::REVIEW_LABEL,
                    true,
                    ContextActionKind::ReviewOutgoing { worktree: None, branch: Some(name.clone()) },
                ),
                action(
                    crate::outgoing_window::REVIEW_INCOMING_LABEL,
                    true,
                    ContextActionKind::ReviewIncoming { worktree: None, branch: Some(name.clone()) },
                ),
                action("Reflog", idle, ContextActionKind::Reflog { branch: name.clone() }),
                action("Rename…", idle, ContextActionKind::RenameBranch { name: name.clone() }),
                action("Delete…", idle && !current, ContextActionKind::DeleteBranch { name: name.clone() }),
                action("Copy name", true, ContextActionKind::CopyText { text: name.clone() }),
            ];
            // Sets, changes or removes the upstream of any local branch. Without a remote there
            // is nothing to track yet.
            let has_remote = !remotes.is_empty();
            let label = if has_remote { "Upstream…" } else { UPSTREAM_NO_REMOTE };
            actions.insert(actions.len() - 3, action(label, idle && has_remote, ContextActionKind::Upstream { branch: name.clone() }));
            actions.extend(page_action(page));
            actions
        }
        ContextTarget::RemoteBranch { name, tip } => {
            let local = local_name_for_remote(name).to_string();
            let local_exists = branches.iter().any(|branch| !branch.is_remote && branch.name == local);
            let local_current = branches
                .iter()
                .any(|branch| !branch.is_remote && branch.is_head && branch.name == local);
            let checkout_label = if local_exists {
                format!("Checkout '{local}'")
            } else {
                format!("Checkout as new local branch '{local}'")
            };
            let mut actions = vec![
                action(
                    checkout_label,
                    idle && !local_current && !branch_checked_out_elsewhere(catalogue, &local),
                    ContextActionKind::CheckoutRemote {
                        remote: name.clone(),
                        local: local.clone(),
                    },
                ),
                action(
                    format!("New branch from '{name}'…"),
                    idle,
                    ContextActionKind::NewBranchFrom { start: name.clone() },
                ),
                action(
                    "Open as worktree…",
                    idle && !local_exists,
                    ContextActionKind::OpenAsWorktree(WorktreeBranch::Track {
                        name: local,
                        remote_branch: name.clone(),
                    }),
                ),
                action(
                    format!("Merge '{name}' into current…"),
                    idle,
                    ContextActionKind::MergeIntoCurrent { name: name.clone() },
                ),
                action(
                    format!("Rebase current onto '{name}'…"),
                    idle,
                    ContextActionKind::RebaseCurrentOnto { name: name.clone() },
                ),
                action(
                    "Detach at tip",
                    idle && active_head != Some(tip.as_str()),
                    ContextActionKind::DetachHead { commit_id: tip.clone() },
                ),
                action("Delete on the remote…", idle, ContextActionKind::AskRef(RefQuestion::DeleteRemoteBranch(name.clone()))),
                action("Copy name", true, ContextActionKind::CopyText { text: name.clone() }),
            ];
            actions.extend(page_action(page));
            actions
        }
        ContextTarget::Tag { name, commit_id } => {
            let mut actions = vec![
                action(format!("New branch from '{name}'…"), idle, ContextActionKind::NewBranchFrom { start: name.clone() }),
                action(
                    "Detach HEAD here",
                    idle && active_head != Some(commit_id.as_str()),
                    ContextActionKind::DetachHead { commit_id: commit_id.clone() },
                ),
            ];
            actions.extend(remotes.iter().map(|remote| {
                let push = ContextActionKind::PushTag { remote: remote.clone(), name: name.clone() };
                action(format!("Push '{name}' to {remote}"), idle, push)
            }));
            actions.extend([
                action("Delete tag…", idle, ContextActionKind::DeleteTag { name: name.clone() }),
                action("Copy name", true, ContextActionKind::CopyText { text: name.clone() }),
            ]);
            actions
        }
        ContextTarget::Remote { name } => vec![
            action("Edit…", idle, ContextActionKind::AskRef(RefQuestion::EditRemote(name.clone()))),
            action("Remove…", idle, ContextActionKind::AskRef(RefQuestion::RemoveRemote(name.clone()))),
            action("Copy name", true, ContextActionKind::CopyText { text: name.clone() }),
        ],
        ContextTarget::Fetch => vec![action("Fetch every remote", idle && !remotes.is_empty(), ContextActionKind::FetchAll)],
        ContextTarget::Stash(stash @ core_domain::Stash { index, message, .. }) => vec![
            action("Apply", idle, ContextActionKind::StashApply(stash.clone())),
            action("Pop", idle, ContextActionKind::StashPop(stash.clone())),
            action("Drop…", idle, ContextActionKind::StashDrop(stash.clone())),
            action("Copy message", !message.is_empty(), ContextActionKind::CopyText { text: message.clone() }),
            // The name git commands take: `git stash show stash@{2}`.
            action(format!("Copy name (stash@{{{index}}})"), true, ContextActionKind::CopyText { text: format!("stash@{{{index}}}") }),
        ],
        ContextTarget::Worktree { path, branch, is_main, repository, marks } => {
            // A row in the Pinned list moves the pins; any other moves the repository's order.
            let (list, movable) = if marks.in_pinned_list {
                (crate::sidebar::ListId::Pinned, true)
            } else {
                (crate::sidebar::ListId::Worktrees, lists.worktrees_manual)
            };
            let moves = move_actions(list, path, movable);
            let pin = pin_action(marks.pinned, repository, path);
            let open_folder = action("Open folder", true, ContextActionKind::OpenFolder { path: path.clone() });
            let copy_path = action("Copy path", true, ContextActionKind::CopyText { text: path.clone() });
            let file = action(
                "Add to workspace\u{2026}",
                true,
                ContextActionKind::AddToSet { item: WorkingSetItem::new(repository, path) },
            );
            let new_worktree =
                action("New worktree…", idle, ContextActionKind::NewWorktree { repository: repository.clone(), set: None });
            if marks.foreign {
                // Nothing here can reach into a repository that is not open.
                let mut actions = vec![pin];
                actions.extend(moves);
                actions.extend([file, new_worktree, open_folder, copy_path]);
                actions.extend(page_action(page));
                actions.extend(tag_actions(marks.tab, repository, lists));
                return actions;
            }
            let hide = if marks.hidden {
                action("Show", true, ContextActionKind::ShowWorktree { path: path.clone() })
            } else {
                action("Hide", true, ContextActionKind::HideWorktree { path: path.clone() })
            };
            let mut actions = vec![
                action("Open in tab", idle, ContextActionKind::OpenWorktreeTab { path: path.clone() }),
                action(
                    crate::outgoing_window::REVIEW_LABEL,
                    true,
                    ContextActionKind::ReviewOutgoing { worktree: Some(path.clone()), branch: None },
                ),
                action(
                    crate::outgoing_window::REVIEW_INCOMING_LABEL,
                    true,
                    ContextActionKind::ReviewIncoming { worktree: Some(path.clone()), branch: None },
                ),
                new_worktree,
                open_folder,
                copy_path,
                action(
                    if branch.is_empty() { "Copy branch".to_string() } else { format!("Copy branch '{branch}'") },
                    !branch.is_empty(),
                    ContextActionKind::CopyText { text: branch.clone() },
                ),
            ];
            actions.extend(page_action(page));
            if marks.locked {
                actions.push(upkeep_action("Unlock", idle, repository, path, Upkeep::Unlock));
            }
            actions.extend([
                action("Remove worktree…", idle && !is_main, ContextActionKind::RemoveWorktree { path: path.clone() }),
                pin,
                hide,
            ]);
            actions.extend(moves);
            actions.push(file);
            actions.extend(tag_actions(marks.tab, repository, lists));
            actions
        }
        ContextTarget::MissingWorktree { repository, worktree } => {
            let path = &worktree.path;
            let mut actions = vec![upkeep_action("Create again", idle, repository, path, Upkeep::CreateAgain)];
            if worktree.locked.is_some() {
                actions.push(upkeep_action("Unlock", idle, repository, path, Upkeep::Unlock));
            }
            actions.extend([
                // Git keeps a locked one's record: it may be on a drive that is not plugged in.
                upkeep_action("Clear record", idle && worktree.locked.is_none(), repository, path, Upkeep::ClearRecord),
                action("Copy path", true, ContextActionKind::CopyText { text: path.clone() }),
            ]);
            actions
        }
        ContextTarget::Repository { path, current } => {
            let mut actions = move_actions(crate::sidebar::ListId::Repositories, path, lists.repositories_manual);
            actions.push(action("New worktree…", idle, ContextActionKind::NewWorktree { repository: path.clone(), set: None }));
            actions.push(action(
                "Add to workspace\u{2026}",
                true,
                ContextActionKind::AddToSet { item: WorkingSetItem::new(path, path) },
            ));
            actions.push(action("Kind\u{2026}", true, ContextActionKind::AskKind { repository: path.clone() }));
            actions.extend(organisation_action(path, lists));
            actions.push(action("Rename\u{2026}", true, ContextActionKind::RenameRepository { repository: path.clone() }));
            actions.extend(page_action(page));
            actions.push(action("Forget", !current, ContextActionKind::ForgetRepository { path: path.clone() }));
            actions
        }
        ContextTarget::RepositoriesView => vec![
            action("Manual", true, ContextActionKind::SetRepositorySort(core_domain::ListSort::Manual)),
            action("A\u{2013}Z", true, ContextActionKind::SetRepositorySort(core_domain::ListSort::Name)),
            action("Group by kind", true, ContextActionKind::ToggleGroupByKind),
        ],
        ContextTarget::SetRow { set, set_name, item } => {
            let folder = item.folder();
            // Pins are of any repository: the row need not be of the open one.
            let mut actions = vec![pin_action(lists.row_pinned, &item.repository, folder)];
            actions.extend(move_actions(crate::sidebar::ListId::Set(*set), folder, lists.repositories_manual));
            actions.extend([
                action(
                    format!("Rename in {set_name}\u{2026}"),
                    true,
                    ContextActionKind::RenameInSet { set: *set, folder: folder.to_string() },
                ),
                action(
                    format!("Remove from {set_name}"),
                    true,
                    ContextActionKind::RemoveFromSet { set: *set, folder: folder.to_string() },
                ),
                action("Add to workspace\u{2026}", true, ContextActionKind::AddToSet { item: item.clone() }),
                action(
                    "New worktree…",
                    idle,
                    ContextActionKind::NewWorktree { repository: item.repository.clone(), set: Some(*set) },
                ),
                action("Open folder", true, ContextActionKind::OpenFolder { path: folder.to_string() }),
                action("Copy path", true, ContextActionKind::CopyText { text: folder.to_string() }),
            ]);
            actions.extend(page_action(page));
            // His rows are grouped by these two, so they are set from any of them.
            actions.extend(tag_actions(true, &item.repository, lists));
            actions
        }
        ContextTarget::StripTab { tab, set, set_name, row } => {
            let mut actions = context_actions(tab, catalogue, branches, active_head, head_is_merge, loading, lists, page, remotes);
            if let ContextTarget::Worktree { path, repository, .. } = &**tab {
                actions.push(if *row {
                    action(
                        format!("Remove from {set_name}"),
                        true,
                        ContextActionKind::RemoveFromSet { set: *set, folder: path.clone() },
                    )
                } else {
                    action(
                        format!("Add to {set_name}"),
                        true,
                        ContextActionKind::AddToWorkspace { set: *set, item: WorkingSetItem::new(repository, path) },
                    )
                });
            }
            actions
        }
        ContextTarget::Set { id } => {
            use core_domain::ListMove;
            let id = *id;
            vec![
                action("Edit…", true, ContextActionKind::EditSet { id }),
                action("Move left", !lists.set_is_first, ContextActionKind::MoveSet { id, to: ListMove::Up }),
                action("Move right", !lists.set_is_last, ContextActionKind::MoveSet { id, to: ListMove::Down }),
                action("Delete…", true, ContextActionKind::DeleteSet { id }),
            ]
        }
        ContextTarget::ChangePath {
            path,
            place,
            is_dir,
        } => change_path_actions(path, *place, *is_dir, loading),
        ContextTarget::Changes { files } => selection_actions(files, loading),
        ContextTarget::CommitFile { commit, path } => vec![
            file_history(path, Some(commit), true),
            action("Copy path", true, ContextActionKind::CopyText { text: path.clone() }),
        ],
        ContextTarget::CommitFolder { path } => vec![
            action(OPEN_FOLDER_DIFF_LABEL, true, ContextActionKind::OpenDiffFolder { path: path.clone() }),
            action("Copy path", true, ContextActionKind::CopyText { text: path.clone() }),
        ],
        ContextTarget::Blamed(commit) => vec![
            action("Blame before this commit", commit.before.is_some(), ContextActionKind::BlameBefore(commit.before.clone())),
            action("Copy hash", true, ContextActionKind::CopyText { text: commit.id.clone() }),
        ],
        ContextTarget::Conflict { path, rebase } => conflict_actions(path, rebase.as_ref(), loading),
        ContextTarget::Text { text } => vec![action("Copy", !text.is_empty(), ContextActionKind::CopyText { text: text.clone() })],
    }
}

fn upkeep_action(label: &str, enabled: bool, repository: &str, path: &str, upkeep: Upkeep) -> ContextAction {
    action(label, enabled, ContextActionKind::Upkeep { repository: repository.to_string(), path: path.to_string(), upkeep })
}

/// "Pin" or "Unpin", for the worktree of `repository` in the folder `path`.
fn pin_action(pinned: bool, repository: &str, path: &str) -> ContextAction {
    if pinned {
        action("Unpin", true, ContextActionKind::UnpinWorktree { path: path.to_string() })
    } else {
        action("Pin", true, ContextActionKind::PinWorktree { repository: repository.to_string(), path: path.to_string() })
    }
}

/// What a tab's menu says of its repository's kind, and of its organisation when it is a Backend or a
/// Frontend. Empty for a menu that is no tab's.
fn tag_actions(tab: bool, repository: &str, lists: ListFacts) -> Vec<ContextAction> {
    if !tab {
        return Vec::new();
    }
    let kind = action("Kind\u{2026}", true, ContextActionKind::AskKind { repository: repository.to_string() });
    std::iter::once(kind).chain(organisation_action(repository, lists)).collect()
}

/// "Organisation…", offered only for a Backend or a Frontend.
fn organisation_action(repository: &str, lists: ListFacts) -> Option<ContextAction> {
    lists.organisable.then(|| {
        action("Organisation\u{2026}", true, ContextActionKind::AskOrganisation { repository: repository.to_string() })
    })
}

/// "Move up", "Move down" and "Move to top" for `item` in `list`: the way to reorder without a drag.
fn move_actions(list: crate::sidebar::ListId, item: &str, enabled: bool) -> Vec<ContextAction> {
    use core_domain::ListMove;
    [("Move up", ListMove::Up), ("Move down", ListMove::Down), ("Move to top", ListMove::Top)]
        .into_iter()
        .map(|(label, to)| action(label, enabled, ContextActionKind::MoveInList { list, item: item.to_string(), to }))
        .collect()
}

fn files_label(verb: &str, count: usize) -> String {
    if count == 1 {
        format!("{verb} 1 file")
    } else {
        format!("{verb} {count} files")
    }
}

/// Stage, unstage, discard, stash and ignore for a multi-file selection. Each counts only the
/// files it applies to: unstage the staged ones, ignore the unversioned ones.
fn selection_actions(files: &[crate::changes::MarkedFile], loading: bool) -> Vec<ContextAction> {
    let idle = !loading;
    let paths_where = |keep: &dyn Fn(FileDisposition) -> bool| -> Vec<String> {
        files.iter().filter(|file| keep(file.place)).map(|file| file.path.clone()).collect()
    };
    let stage = paths_where(&|place| place != FileDisposition::Staged);
    let unstage = paths_where(&|place| place == FileDisposition::Staged);
    let tracked = paths_where(&|place| place != FileDisposition::Untracked);
    let untracked = paths_where(&|place| place == FileDisposition::Untracked);
    let all: Vec<String> = files.iter().map(|file| file.path.clone()).collect();
    vec![
        action(files_label("Stage", stage.len()), idle && !stage.is_empty(), ContextActionKind::StageFiles(stage)),
        action(files_label("Unstage", unstage.len()), idle && !unstage.is_empty(), ContextActionKind::UnstageFiles(unstage)),
        action(
            format!("{}…", files_label("Discard", files.len())),
            idle,
            ContextActionKind::DiscardFiles(files.to_vec()),
        ),
        action(format!("{}…", files_label("Stash", tracked.len())), idle && !tracked.is_empty(), ContextActionKind::StashFiles(tracked.clone())),
        action(files_label("Ignore", untracked.len()), idle && !untracked.is_empty(), ContextActionKind::IgnoreFiles(untracked)),
        action(
            format!("{} (keep on disk)", files_label("Untrack", tracked.len())),
            idle && !tracked.is_empty(),
            ContextActionKind::Untrack { paths: tracked.clone(), ignore: Vec::new() },
        ),
        action(
            format!("{} and ignore", files_label("Untrack", tracked.len())),
            idle && !tracked.is_empty(),
            ContextActionKind::Untrack {
                ignore: tracked.iter().map(|path| gitignore_pattern(path, false)).collect(),
                paths: tracked,
            },
        ),
        action("Copy paths", true, ContextActionKind::CopyText { text: all.join("\n") }),
    ]
}

pub(crate) const FILE_HISTORY_LABEL: &str = "History of this file";

/// What a commit's folder offers first: what a double click on it does.
pub(crate) const OPEN_FOLDER_DIFF_LABEL: &str = "Open in the Diff window";

fn file_history(path: &str, from: Option<&String>, enabled: bool) -> ContextAction {
    action(FILE_HISTORY_LABEL, enabled, ContextActionKind::FileHistory { path: path.to_string(), from: from.cloned() })
}

fn conflict_actions(path: &str, rebase: Option<&core_domain::RebaseSides>, loading: bool) -> Vec<ContextAction> {
    let idle = !loading;
    let side = |side| ContextActionKind::ResolveConflict { path: path.to_string(), side };
    let (yours, theirs) = match rebase {
        Some(sides) => (
            format!("Accept '{}' (the branch you rebase onto)", sides.onto),
            format!("Accept '{}' (your commit)", sides.branch),
        ),
        None => ("Accept yours (keep this branch)".to_string(), "Accept theirs (take the incoming change)".to_string()),
    };
    vec![
        action(yours, idle, side(core_domain::ConflictSide::Yours)),
        action(theirs, idle, side(core_domain::ConflictSide::Theirs)),
        action("Mark resolved (I edited the file)", idle, ContextActionKind::MarkResolved(path.to_string())),
        file_history(path, None, true),
        action("Copy path", true, ContextActionKind::CopyText { text: path.to_string() }),
    ]
}

fn change_path_actions(
    path: &str,
    place: FileDisposition,
    is_dir: bool,
    loading: bool,
) -> Vec<ContextAction> {
    let idle = !loading;
    let display = path.trim_end_matches('/');
    let (stage_label, unstage) = match place {
        FileDisposition::Staged => {
            if is_dir {
                ("Unstage folder", true)
            } else {
                ("Unstage file", true)
            }
        }
        FileDisposition::Unstaged | FileDisposition::Untracked => {
            if is_dir {
                ("Stage folder", false)
            } else {
                ("Stage file", false)
            }
        }
    };
    let discard_label = if is_dir {
        "Discard all changes in folder"
    } else {
        "Discard changes"
    };
    let ignore_label = if is_dir {
        format!("Ignore all files in '{display}/'")
    } else {
        format!("Ignore '{display}'")
    };
    let stash_label = if is_dir { "Stash folder" } else { "Stash file" };
    let open_label = if is_dir { "Open folder" } else { "Open containing folder" };

    let mut actions = vec![
        ContextAction {
            label: stage_label.into(),
            enabled: idle,
            kind: ContextActionKind::StageChange {
                path: path.to_string(),
                unstage,
            },
        },
        ContextAction {
            label: discard_label.into(),
            enabled: idle,
            kind: ContextActionKind::DiscardChange {
                path: path.to_string(),
                place,
                is_dir,
            },
        },
        ContextAction {
            label: ignore_label,
            enabled: idle,
            kind: ContextActionKind::IgnoreChange {
                path: path.to_string(),
                is_dir,
            },
        },
        ContextAction {
            label: stash_label.into(),
            // Stash pathspecs need tracked changes; untracked-only folders still get the row
            // but git may refuse — keep enabled when idle and let git report.
            enabled: idle && place != FileDisposition::Untracked,
            kind: ContextActionKind::StashChange {
                path: path.to_string(),
            },
        },
        // Untracking needs something tracked: unversioned rows show it greyed out.
        ContextAction {
            label: if is_dir { "Untrack folder (keep on disk)" } else { "Untrack file (keep on disk)" }.into(),
            enabled: idle && place != FileDisposition::Untracked,
            kind: ContextActionKind::Untrack {
                paths: vec![display.to_string()],
                ignore: Vec::new(),
            },
        },
        ContextAction {
            label: if is_dir { "Untrack folder and ignore" } else { "Untrack file and ignore" }.into(),
            enabled: idle && place != FileDisposition::Untracked,
            kind: ContextActionKind::Untrack {
                paths: vec![display.to_string()],
                ignore: vec![gitignore_pattern(path, is_dir)],
            },
        },
        ContextAction {
            label: open_label.into(),
            enabled: true,
            kind: ContextActionKind::OpenInOs {
                path: path.to_string(),
                is_dir,
            },
        },
    ];
    if !is_dir {
        // Before the folder, which stays last. An unversioned file has no history yet.
        actions.insert(actions.len() - 1, file_history(path, None, place != FileDisposition::Untracked));
    }
    actions
}

/// While a changes filter is active, a folder row's Stage, Unstage, Discard, Stash and Untrack
/// act on the filtered files under the folder, as explicit paths, not on the folder pathspec
/// (which git would expand to the files the filter hides). Ignore keeps its folder pattern: it
/// writes a rule and changes no file. `None` means the filter leaves nothing for the action.
/// With no filter, or on any other row or action, the action is returned unchanged.
pub(crate) fn scoped_to_filter(
    kind: ContextActionKind,
    target: &ContextTarget,
    status: Option<&core_domain::RepoStatus>,
    filter: &crate::changes::ChangeFilter,
) -> Option<ContextActionKind> {
    let (ContextTarget::ChangePath { path, place, is_dir: true }, Some(status), true) = (target, status, filter.is_active()) else {
        return Some(kind);
    };
    let paths = crate::changes::matching_filtered_paths(status, *place, path, true, filter);
    let scoped = match kind {
        ContextActionKind::StageChange { unstage: false, .. } => ContextActionKind::StageFiles(paths.clone()),
        ContextActionKind::StageChange { unstage: true, .. } => ContextActionKind::UnstageFiles(paths.clone()),
        ContextActionKind::DiscardChange { place, .. } => ContextActionKind::DiscardFiles(
            paths.iter().map(|path| crate::changes::MarkedFile { path: path.clone(), place }).collect(),
        ),
        ContextActionKind::StashChange { .. } => ContextActionKind::StashFiles(paths.clone()),
        ContextActionKind::Untrack { ignore, .. } => ContextActionKind::Untrack {
            ignore: if ignore.is_empty() { ignore } else { paths.iter().map(|path| gitignore_pattern(path, false)).collect() },
            paths: paths.clone(),
        },
        other => return Some(other),
    };
    (!paths.is_empty()).then_some(scoped)
}

/// True when the catalogue row is the session's own path (same folder).
#[allow(dead_code)]
pub(crate) fn catalogue_row_is_self(catalogue_path: &str, session_path: &str) -> bool {
    same_path(catalogue_path, session_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::Worktree;
    use core_domain::ListMove;
    use core_domain::WorkingSetItem;
    use crate::sidebar::ListId;

    /// The menus that do not depend on the sidebar's lists.
    fn context_actions(
        target: &ContextTarget,
        catalogue: &[Worktree],
        branches: &[Branch],
        active_head: Option<&str>,
        head_is_merge: bool,
        loading: bool,
        // Once chose "Set upstream…"; "Upstream…" is on every local branch now.
        _lacks_upstream: bool,
    ) -> Vec<ContextAction> {
        super::context_actions(target, catalogue, branches, active_head, head_is_merge, loading, ListFacts::default(), &PageLink::NotAsked, &[])
    }

    fn with_lists(target: &ContextTarget, lists: ListFacts) -> Vec<ContextAction> {
        super::context_actions(target, &[], &[], None, false, false, lists, &PageLink::NotAsked, &[])
    }

    fn with_page(target: &ContextTarget, page: &PageLink) -> Vec<ContextAction> {
        super::context_actions(target, &[], &[], None, false, false, manual(), page, &[])
    }

    /// Every menu that is for a branch, by what it was opened on.
    fn branch_menus() -> Vec<ContextTarget> {
        let worktree = || worktree_target(WorktreeMarks::default());
        vec![
            local("feature"),
            ContextTarget::RemoteBranch { name: "origin/feature".into(), tip: "tip1".into() },
            worktree(),
            worktree_target(WorktreeMarks { pinned: true, in_pinned_list: true, foreign: true, ..WorktreeMarks::default() }),
            ContextTarget::StripTab { tab: Box::new(worktree()), set: 3, set_name: "CIM Wolt".into(), row: true },
            ContextTarget::SetRow { set: 3, set_name: "CIM Wolt".into(), item: WorkingSetItem::new("/r", "/r/wt") },
            ContextTarget::Repository { path: "/r".into(), current: true },
        ]
    }

    #[test]
    fn a_tag_can_be_pushed_to_each_remote_and_deleted_and_a_commit_tagged() {
        let kinds = |target: &ContextTarget, remotes: &[&str]| -> Vec<(ContextActionKind, bool)> {
            let remotes: Vec<String> = remotes.iter().map(|name| (*name).to_string()).collect();
            super::context_actions(target, &[], &[], None, false, false, manual(), &PageLink::NotAsked, &remotes)
                .into_iter()
                .map(|action| (action.kind, action.enabled))
                .collect()
        };
        let tag = ContextTarget::Tag { name: "v1".into(), commit_id: "abc".into() };
        let push = |remote: &str| (ContextActionKind::PushTag { remote: remote.into(), name: "v1".into() }, true);
        let both = kinds(&tag, &["origin", "fork"]);
        assert!(both.contains(&push("origin")) && both.contains(&push("fork")));
        assert!(both.contains(&(ContextActionKind::DeleteTag { name: "v1".into() }, true)));
        assert!(!kinds(&tag, &[]).iter().any(|(kind, _)| matches!(kind, ContextActionKind::PushTag { .. })));

        let commit = ContextTarget::Commit { id: "abc".into(), subject: "s".into(), parents: 1 };
        assert!(kinds(&commit, &[]).contains(&(ContextActionKind::NewTag { commit_id: "abc".into() }, true)));
    }

    #[test]
    fn a_remote_and_its_branches_are_changed_from_their_menus() {
        let asks = |target: &ContextTarget, loading: bool| {
            context_actions(target, &[], &[], None, false, loading, false)
                .into_iter()
                .filter_map(|action| match action.kind {
                    ContextActionKind::AskRef(question) => Some((action.label, question, action.enabled)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let branch = ContextTarget::RemoteBranch { name: "origin/x".into(), tip: "abc".into() };
        let remote = ContextTarget::Remote { name: "origin".into() };
        for loading in [false, true] {
            assert_eq!(
                asks(&branch, loading),
                [("Delete on the remote…".to_string(), RefQuestion::DeleteRemoteBranch("origin/x".into()), !loading)]
            );
            assert_eq!(
                asks(&remote, loading),
                [
                    ("Edit…".to_string(), RefQuestion::EditRemote("origin".into()), !loading),
                    ("Remove…".to_string(), RefQuestion::RemoveRemote("origin".into()), !loading),
                ]
            );
        }
        let fetch = |remotes: &[String]| {
            super::context_actions(&ContextTarget::Fetch, &[], &[], None, false, false, ListFacts::default(), &PageLink::NotAsked, remotes)[0]
                .enabled
        };
        assert!(fetch(&["origin".to_string()]) && !fetch(&[]));
    }

    #[test]
    fn a_conflict_in_a_rebase_names_both_branches() {
        let conflict = |rebase| ContextTarget::Conflict { path: "a.txt".into(), rebase };
        let labels = |target: &ContextTarget| -> Vec<String> {
            context_actions(target, &[], &[], None, false, false, false).into_iter().take(2).map(|action| action.label.to_string()).collect()
        };
        assert_eq!(labels(&conflict(None)), ["Accept yours (keep this branch)", "Accept theirs (take the incoming change)"]);
        let sides = core_domain::RebaseSides { onto: "main".into(), branch: "feature".into(), step: None };
        assert_eq!(labels(&conflict(Some(sides))), ["Accept 'main' (the branch you rebase onto)", "Accept 'feature' (your commit)"]);
    }

    #[test]
    fn a_branchs_menu_copies_the_url_of_its_remote_branch() {
        const URL: &str = "https://github.com/acme/tool/tree/feature";
        let found = PageLink::Found(BranchPage { url: URL.into(), other_name: None });
        for target in branch_menus() {
            let without = with_page(&target, &PageLink::NotAsked);
            let actions = with_page(&target, &found);
            let at: Vec<usize> = (0..actions.len()).filter(|&at| actions[at].label == "Copy remote branch URL").collect();
            assert_eq!(at.len(), 1, "once, in {:?}", labels(&actions));
            assert!(actions[at[0]].enabled);
            assert_eq!(actions[at[0]].kind, ContextActionKind::CopyText { text: URL.into() });
            let mut rest = actions.clone();
            rest.remove(at[0]);
            assert_eq!(rest, without, "nothing else in the menu changes");
        }
    }

    #[test]
    fn the_url_row_is_greyed_while_read_and_when_there_is_none() {
        for target in branch_menus() {
            for page in [PageLink::Reading, PageLink::Missing] {
                let actions = with_page(&target, &page);
                let row = find(&actions, "Copy remote branch URL");
                assert!(!row.enabled, "{page:?} in {:?}", labels(&actions));
            }
        }
    }

    #[test]
    fn the_url_row_names_the_remote_branch_when_it_is_another() {
        let page = PageLink::Found(BranchPage { url: "https://github.com/a/b/tree/main".into(), other_name: Some("origin/main".into()) });
        let actions = with_page(&local("feature"), &page);
        assert!(find(&actions, "Copy URL of 'origin/main'").enabled);
        assert!(actions.iter().all(|action| action.label != "Copy remote branch URL"));
    }

    fn manual() -> ListFacts {
        ListFacts { repositories_manual: true, worktrees_manual: true, ..ListFacts::default() }
    }

    fn sorted() -> ListFacts {
        ListFacts::default()
    }

    fn worktree_target(marks: WorktreeMarks) -> ContextTarget {
        ContextTarget::Worktree {
            path: "/r/wt".into(),
            branch: "feature".into(),
            is_main: false,
            repository: "/r".into(),
            marks,
        }
    }

    fn labels(actions: &[ContextAction]) -> Vec<&str> {
        actions.iter().map(|action| action.label.as_str()).collect()
    }

    fn the_moves(actions: &[ContextAction]) -> Vec<&ContextAction> {
        actions.iter().filter(|action| matches!(action.kind, ContextActionKind::MoveInList { .. })).collect()
    }

    /// The menu of `target` while git is busy there (`loading`).
    fn while_busy(target: &ContextTarget) -> Vec<ContextAction> {
        super::context_actions(target, &[], &[], None, false, true, manual(), &PageLink::NotAsked, &[])
    }

    #[test]
    fn a_worktrees_menu_reviews_its_outgoing_commits() {
        let actions = while_busy(&worktree_target(WorktreeMarks::default()));
        let review = find(&actions, "Review outgoing commits");
        // What is checked out in that worktree, read there. It only reads, so it does not wait for git.
        assert_eq!(review.kind, ContextActionKind::ReviewOutgoing { worktree: Some("/r/wt".into()), branch: None });
        assert!(review.enabled);
        // What a pull would bring it, right under it and as free of git's being busy.
        let incoming = find(&actions, "Review incoming commits");
        assert_eq!(incoming.kind, ContextActionKind::ReviewIncoming { worktree: Some("/r/wt".into()), branch: None });
        assert!(incoming.enabled);
        let place = |label: &str| actions.iter().position(|action| action.label == label).expect("listed");
        assert_eq!(place("Review incoming commits"), place("Review outgoing commits") + 1);
        assert!(!find(&actions, "Open in tab").enabled, "what changes things waits");

        // A pin of a repository that is not open has nothing to read from.
        let foreign = while_busy(&worktree_target(WorktreeMarks { foreign: true, ..WorktreeMarks::default() }));
        assert!(foreign.iter().all(|action| action.label != "Review outgoing commits"), "{:?}", labels(&foreign));
    }

    #[test]
    fn a_tabs_menu_reviews_its_outgoing_commits() {
        let tab = worktree_target(WorktreeMarks { tab: true, ..WorktreeMarks::default() });
        let wanted = ContextActionKind::ReviewOutgoing { worktree: Some("/r/wt".into()), branch: None };
        assert_eq!(find(&while_busy(&tab), "Review outgoing commits").kind, wanted);
        // The same tab under a picked workspace.
        let strip = ContextTarget::StripTab { tab: Box::new(tab), set: 3, set_name: "CIM Wolt".into(), row: true };
        let review = find(&while_busy(&strip), "Review outgoing commits").clone();
        assert_eq!((review.kind, review.enabled), (wanted, true));
    }

    #[test]
    fn a_local_branchs_menu_reviews_its_outgoing_commits_without_switching() {
        let actions = while_busy(&ContextTarget::LocalBranch { name: "feature".into(), tip: "tip1".into() });
        let review = find(&actions, "Review outgoing commits");
        // By name, in the tab in front: the branch need not be checked out, and is not.
        assert_eq!(review.kind, ContextActionKind::ReviewOutgoing { worktree: None, branch: Some("feature".into()) });
        assert!(review.enabled);
        let incoming = find(&actions, "Review incoming commits");
        assert_eq!(incoming.kind, ContextActionKind::ReviewIncoming { worktree: None, branch: Some("feature".into()) });
        assert!(incoming.enabled);
        assert!(!find(&actions, "Checkout 'feature'").enabled);
        // A remote branch has nothing outgoing.
        let remote = while_busy(&ContextTarget::RemoteBranch { name: "origin/feature".into(), tip: "tip1".into() });
        assert!(remote.iter().all(|action| action.label != "Review outgoing commits"));
    }

    #[test]
    fn a_worktrees_menu_offers_pin_hide_and_moves() {
        let actions = with_lists(&worktree_target(WorktreeMarks::default()), manual());
        let names = labels(&actions);
        assert_eq!(
            names[..8],
            ["Open in tab", "Review outgoing commits", "Review incoming commits", "New worktree…", "Open folder", "Copy path", "Copy branch 'feature'", "Remove worktree…"]
        );
        assert_eq!(names[8..], ["Pin", "Hide", "Move up", "Move down", "Move to top", "Add to workspace…"]);
        assert_eq!(actions[8].kind, ContextActionKind::PinWorktree { repository: "/r".into(), path: "/r/wt".into() });
        assert_eq!(actions[9].kind, ContextActionKind::HideWorktree { path: "/r/wt".into() });
        assert_eq!(
            actions[10].kind,
            ContextActionKind::MoveInList { list: ListId::Worktrees, item: "/r/wt".into(), to: ListMove::Up }
        );
        assert_eq!(
            actions[12].kind,
            ContextActionKind::MoveInList { list: ListId::Worktrees, item: "/r/wt".into(), to: ListMove::Top }
        );
        assert!(actions[8..].iter().all(|action| action.enabled));

        // Pinned reads "Unpin", hidden reads "Show".
        let pinned = with_lists(&worktree_target(WorktreeMarks { pinned: true, ..WorktreeMarks::default() }), manual());
        assert_eq!(labels(&pinned)[8], "Unpin");
        assert_eq!(pinned[8].kind, ContextActionKind::UnpinWorktree { path: "/r/wt".into() });
        let hidden = with_lists(&worktree_target(WorktreeMarks { hidden: true, ..WorktreeMarks::default() }), manual());
        assert_eq!(labels(&hidden)[9], "Show");
        assert_eq!(hidden[9].kind, ContextActionKind::ShowWorktree { path: "/r/wt".into() });

        // Sorted A–Z there is no order to change; the pinned list is always the user's own.
        let by_name = with_lists(&worktree_target(WorktreeMarks::default()), sorted());
        assert!(the_moves(&by_name).iter().all(|action| !action.enabled));
        assert!(by_name[7].enabled && by_name[8].enabled, "pin and hide still work");
        let in_pinned = with_lists(&worktree_target(WorktreeMarks { pinned: true, in_pinned_list: true, ..WorktreeMarks::default() }), sorted());
        let moves = the_moves(&in_pinned);
        assert_eq!(moves.len(), 3);
        assert!(moves.iter().all(|action| action.enabled));
        assert!(moves.iter().all(|action| matches!(action.kind, ContextActionKind::MoveInList { list: ListId::Pinned, .. })));
    }

    #[test]
    fn a_pin_of_another_repository_offers_only_what_can_be_done_from_here() {
        let marks = WorktreeMarks { pinned: true, in_pinned_list: true, foreign: true, ..WorktreeMarks::default() };
        let actions = with_lists(&worktree_target(marks), sorted());
        assert_eq!(labels(&actions), ["Unpin", "Move up", "Move down", "Move to top", "Add to workspace…", "New worktree…", "Open folder", "Copy path"]);
        assert!(actions.iter().all(|action| action.enabled));
        assert!(matches!(actions[1].kind, ContextActionKind::MoveInList { list: ListId::Pinned, to: ListMove::Up, .. }));
    }

    #[test]
    fn a_repositorys_menu_moves_and_forgets() {
        let other = ContextTarget::Repository { path: "/r/other".into(), current: false };
        let actions = with_lists(&other, manual());
        assert_eq!(labels(&actions), ["Move up", "Move down", "Move to top", "New worktree…", "Add to workspace…", "Kind…", "Rename…", "Forget"]);
        assert!(actions.iter().all(|action| action.enabled));
        assert_eq!(
            actions[2].kind,
            ContextActionKind::MoveInList { list: ListId::Repositories, item: "/r/other".into(), to: ListMove::Top }
        );
        assert_eq!(actions[7].kind, ContextActionKind::ForgetRepository { path: "/r/other".into() });

        let current = ContextTarget::Repository { path: "/r/open".into(), current: true };
        let actions = with_lists(&current, manual());
        assert!(!actions[7].enabled, "the open repository is never forgotten");
        assert!(actions[..7].iter().all(|action| action.enabled));

        let by_name = with_lists(&other, ListFacts { repositories_manual: false, worktrees_manual: true, ..ListFacts::default() });
        assert!(by_name[..3].iter().all(|action| !action.enabled), "sorted A–Z: no order to change");
        assert!(by_name[3..].iter().all(|action| action.enabled));
    }

    #[test]
    fn a_repository_menu_offers_a_name_of_his_own() {
        let target = ContextTarget::Repository { path: "/r/other".into(), current: true };
        let actions = with_lists(&target, sorted());
        let rename = find(&actions, "Rename\u{2026}");
        assert!(rename.enabled, "even for the open repository, and sorted");
        assert_eq!(rename.kind, ContextActionKind::RenameRepository { repository: "/r/other".into() });
    }

    #[test]
    fn a_repository_menu_offers_kind() {
        let target = ContextTarget::Repository { path: "/r/other".into(), current: true };
        let actions = with_lists(&target, sorted());
        let at = actions.iter().position(|action| action.label == "Add to workspace…").expect("add to workspace");
        assert_eq!(actions[at + 1].label, "Kind…", "right after Add to workspace");
        assert!(actions[at + 1].enabled, "even for the open repository, and sorted");
        assert_eq!(actions[at + 1].kind, ContextActionKind::AskKind { repository: "/r/other".into() });
    }

    #[test]
    fn every_tab_menu_offers_kind_and_organisation_for_backend_and_frontend() {
        let tab = |repository: &str, marks: WorktreeMarks| ContextTarget::Worktree {
            path: "/r/wt".into(),
            branch: "feature".into(),
            is_main: false,
            repository: repository.into(),
            marks: WorktreeMarks { tab: true, ..marks },
        };
        let pinned = WorktreeMarks { pinned: true, in_pinned_list: true, ..WorktreeMarks::default() };
        let foreign = WorktreeMarks { foreign: true, ..pinned };
        let strip = |repository: &str, row: bool| ContextTarget::StripTab {
            tab: Box::new(tab(repository, WorktreeMarks::default())),
            set: 3,
            set_name: "CIM Wolt".into(),
            row,
        };
        let set_row = |repository: &str| ContextTarget::SetRow {
            set: 3,
            set_name: "CIM Wolt".into(),
            item: WorkingSetItem::new(repository, "/r/wt"),
        };
        let targets = [
            tab("/r", WorktreeMarks::default()),
            tab("/r", pinned),
            tab("/r", foreign),
            strip("/r", true),
            strip("/r", false),
            set_row("/r"),
        ];
        let backend = ListFacts { organisable: true, ..manual() };
        for target in &targets {
            let actions = with_lists(target, backend);
            let asked = |label: &str| actions.iter().filter(|action| action.label == label).collect::<Vec<_>>();
            let kind = asked("Kind…");
            assert_eq!(kind.len(), 1, "once, in {:?}", labels(&actions));
            assert!(kind[0].enabled);
            assert_eq!(kind[0].kind, ContextActionKind::AskKind { repository: "/r".into() });
            let organisation = asked("Organisation…");
            assert_eq!(organisation.len(), 1, "once, in {:?}", labels(&actions));
            assert!(organisation[0].enabled);
            assert_eq!(organisation[0].kind, ContextActionKind::AskOrganisation { repository: "/r".into() });

            // Tools and the rest: the kind only.
            let actions = with_lists(target, manual());
            assert!(actions.iter().any(|action| action.label == "Kind…"));
            assert!(actions.iter().all(|action| action.label != "Organisation…"), "{:?}", labels(&actions));
        }

        // A menu that is no tab's has neither.
        let sidebar_row = worktree_target(WorktreeMarks::default());
        let actions = with_lists(&sidebar_row, backend);
        assert!(actions.iter().all(|action| action.label != "Kind…" && action.label != "Organisation…"));
    }

    #[test]
    fn a_repository_row_offers_organisation_for_backend_and_frontend_only() {
        let target = ContextTarget::Repository { path: "/r/other".into(), current: false };
        let plain = with_lists(&target, manual());
        assert!(plain.iter().all(|action| action.label != "Organisation…"));

        let actions = with_lists(&target, ListFacts { organisable: true, ..manual() });
        let at = actions.iter().position(|action| action.label == "Kind…").expect("Kind…");
        assert_eq!(actions[at + 1].label, "Organisation…", "right after Kind…");
        assert!(actions[at + 1].enabled);
        assert_eq!(actions[at + 1].kind, ContextActionKind::AskOrganisation { repository: "/r/other".into() });
    }

    #[test]
    fn the_sort_menu_lists_manual_a_to_z_and_group_by_kind() {
        let target = ContextTarget::RepositoriesView;
        let grouped = ListFacts { repositories_manual: true, group_by_kind: true, ..ListFacts::default() };
        let actions = with_lists(&target, grouped);
        assert_eq!(labels(&actions), ["Manual", "A–Z", "Group by kind"]);
        assert!(actions.iter().all(|action| action.enabled));
        assert_eq!(actions[0].kind, ContextActionKind::SetRepositorySort(core_domain::ListSort::Manual));
        assert_eq!(actions[1].kind, ContextActionKind::SetRepositorySort(core_domain::ListSort::Name));
        assert_eq!(actions[2].kind, ContextActionKind::ToggleGroupByKind);

        // Ticked: the sort that is on, and grouping when it is on.
        let ticks = |lists: ListFacts| -> Vec<bool> {
            with_lists(&target, lists).iter().map(|action| view_choice_ticked(&action.kind, lists).unwrap_or(false)).collect()
        };
        assert_eq!(ticks(grouped), [true, false, true]);
        let by_name = ListFacts { repositories_manual: false, group_by_kind: false, ..ListFacts::default() };
        assert_eq!(ticks(by_name), [false, true, false]);

    }

    #[test]
    fn a_set_rows_menu() {
        let item = WorkingSetItem::new("/r", "/r/wt");
        let target = ContextTarget::SetRow { set: 3, set_name: "CIM Wolt".into(), item: item.clone() };
        let actions = with_lists(&target, manual());
        assert_eq!(
            labels(&actions),
            [
                "Pin",
                "Move up",
                "Move down",
                "Move to top",
                "Rename in CIM Wolt…",
                "Remove from CIM Wolt",
                "Add to workspace…",
                "New worktree…",
                "Open folder",
                "Copy path",
                "Kind…"
            ]
        );
        assert!(actions.iter().all(|action| action.enabled));
        assert_eq!(actions[0].kind, ContextActionKind::PinWorktree { repository: "/r".into(), path: "/r/wt".into() });
        assert_eq!(
            actions[3].kind,
            ContextActionKind::MoveInList { list: ListId::Set(3), item: "/r/wt".into(), to: ListMove::Top }
        );
        assert_eq!(actions[4].kind, ContextActionKind::RenameInSet { set: 3, folder: "/r/wt".into() });
        assert_eq!(actions[5].kind, ContextActionKind::RemoveFromSet { set: 3, folder: "/r/wt".into() });
        assert_eq!(actions[6].kind, ContextActionKind::AddToSet { item });
        assert_eq!(actions[8].kind, ContextActionKind::OpenFolder { path: "/r/wt".into() });
        assert_eq!(actions[9].kind, ContextActionKind::CopyText { text: "/r/wt".into() });

        let pinned = with_lists(&target, ListFacts { row_pinned: true, ..manual() });
        assert_eq!(labels(&pinned)[0], "Unpin");
        assert_eq!(pinned[0].kind, ContextActionKind::UnpinWorktree { path: "/r/wt".into() });

        // Sorted A–Z there is no order to change; pinning, renaming and removing still work.
        let by_name = with_lists(&target, sorted());
        assert!(the_moves(&by_name).iter().all(|action| !action.enabled));
        assert_eq!(by_name.iter().filter(|action| !action.enabled).count(), 3, "the moves and nothing else");
    }

    #[test]
    fn a_strip_tabs_menu_is_the_worktrees_with_one_more_choice() {
        let worktree = || worktree_target(WorktreeMarks::default());
        let base = with_lists(&worktree(), manual());

        let row = ContextTarget::StripTab { tab: Box::new(worktree()), set: 3, set_name: "CIM Wolt".into(), row: true };
        let actions = with_lists(&row, manual());
        assert_eq!(&actions[..base.len()], &base[..], "the worktree menu, as it is");
        assert_eq!(actions.len(), base.len() + 1);
        let last = actions.last().expect("a last choice");
        assert_eq!(last.label, "Remove from CIM Wolt");
        assert_eq!(last.kind, ContextActionKind::RemoveFromSet { set: 3, folder: "/r/wt".into() });
        assert!(last.enabled);

        let extra = ContextTarget::StripTab { tab: Box::new(worktree()), set: 3, set_name: "CIM Wolt".into(), row: false };
        let actions = with_lists(&extra, manual());
        assert_eq!(&actions[..base.len()], &base[..]);
        let last = actions.last().expect("a last choice");
        assert_eq!(last.label, "Add to CIM Wolt");
        assert_eq!(last.kind, ContextActionKind::AddToWorkspace { set: 3, item: WorkingSetItem::new("/r", "/r/wt") });
        assert!(last.enabled);
    }

    #[test]
    fn every_place_can_be_filed() {
        let filed = |target: &ContextTarget| -> ContextAction {
            let actions = with_lists(target, manual());
            let found: Vec<&ContextAction> = actions.iter().filter(|action| action.label == "Add to workspace…").collect();
            assert_eq!(found.len(), 1, "once, in {:?}", labels(&actions));
            assert!(found[0].enabled);
            found[0].clone()
        };

        let repository = ContextTarget::Repository { path: "/r/other".into(), current: false };
        assert_eq!(filed(&repository).kind, ContextActionKind::AddToSet { item: WorkingSetItem::new("/r/other", "/r/other") });
        let open = ContextTarget::Repository { path: "/r/open".into(), current: true };
        assert_eq!(filed(&open).kind, ContextActionKind::AddToSet { item: WorkingSetItem::new("/r/open", "/r/open") });

        let worktree = worktree_target(WorktreeMarks::default());
        assert_eq!(filed(&worktree).kind, ContextActionKind::AddToSet { item: WorkingSetItem::new("/r", "/r/wt") });
        let foreign = worktree_target(WorktreeMarks { pinned: true, in_pinned_list: true, foreign: true, ..WorktreeMarks::default() });
        assert_eq!(filed(&foreign).kind, ContextActionKind::AddToSet { item: WorkingSetItem::new("/r", "/r/wt") });
    }

    #[test]
    fn a_workspace_rows_new_worktree_goes_in_its_workspace() {
        let target = ContextTarget::SetRow { set: 3, set_name: "CIM Wolt".into(), item: WorkingSetItem::new("/r", "/r/wt") };
        let actions = with_lists(&target, manual());
        let new = find(&actions, "New worktree…");
        assert_eq!(new.kind, ContextActionKind::NewWorktree { repository: "/r".into(), set: Some(3) });
    }

    #[test]
    fn a_missing_worktrees_menu_offers_what_puts_it_right() {
        let target = |locked: Option<&str>| ContextTarget::MissingWorktree {
            repository: "/r".into(),
            worktree: core_domain::MissingWorktree {
                path: "/gone".into(),
                branch: Some("x".into()),
                head: String::new(),
                locked: locked.map(str::to_string),
            },
        };
        let actions = with_lists(&target(None), manual());
        assert_eq!(labels(&actions), ["Create again", "Clear record", "Copy path"]);
        assert!(actions.iter().all(|action| action.enabled));
        assert_eq!(
            actions[1].kind,
            ContextActionKind::Upkeep { repository: "/r".into(), path: "/gone".into(), upkeep: Upkeep::ClearRecord }
        );
        let locked = with_lists(&target(Some("on a stick")), manual());
        assert_eq!(labels(&locked), ["Create again", "Unlock", "Clear record", "Copy path"]);
        assert!(!locked[2].enabled, "unlock it first");
    }

    #[test]
    fn a_locked_worktree_offers_unlock() {
        let locked = with_lists(&worktree_target(WorktreeMarks { locked: true, ..WorktreeMarks::default() }), manual());
        assert!(find(&locked, "Unlock").enabled);
        assert!(!labels(&with_lists(&worktree_target(WorktreeMarks::default()), manual())).contains(&"Unlock"));
    }

    #[test]
    fn a_chips_menu() {
        let actions = with_lists(&ContextTarget::Set { id: 7 }, sorted());
        assert_eq!(labels(&actions), ["Edit…", "Move left", "Move right", "Delete…"]);
        assert!(actions.iter().all(|action| action.enabled), "the moves are on whatever the lists' sort");
        assert_eq!(actions[0].kind, ContextActionKind::EditSet { id: 7 });
        assert_eq!(actions[1].kind, ContextActionKind::MoveSet { id: 7, to: ListMove::Up });
        assert_eq!(actions[2].kind, ContextActionKind::MoveSet { id: 7, to: ListMove::Down });
        assert_eq!(actions[3].kind, ContextActionKind::DeleteSet { id: 7 });
    }

    #[test]
    fn a_chips_menu_cannot_move_past_the_ends() {
        let target = ContextTarget::Set { id: 7 };
        let enabled = |lists: ListFacts| {
            let actions = with_lists(&target, lists);
            (actions[1].enabled, actions[2].enabled)
        };
        assert_eq!(enabled(ListFacts { set_is_first: true, ..sorted() }), (false, true), "the first cannot go left");
        assert_eq!(enabled(ListFacts { set_is_last: true, ..sorted() }), (true, false), "the last cannot go right");
        assert_eq!(enabled(ListFacts { set_is_first: true, set_is_last: true, ..sorted() }), (false, false), "the only one");
        assert_eq!(enabled(sorted()), (true, true), "one in the middle");
    }

    fn wt(path: &str, branch: &str) -> Worktree {
        Worktree {
            path: path.into(),
            branch: branch.into(),
            locked: None,
            is_main: false,
        }
    }

    fn branch(name: &str, remote: bool, head: bool) -> Branch {
        Branch {
            name: name.into(),
            is_remote: remote,
            is_head: head,
            tip: "tip1".into(),
            ahead: 0,
            behind: 0,
        }
    }

    fn find<'a>(actions: &'a [ContextAction], label: &str) -> &'a ContextAction {
        actions
            .iter()
            .find(|action| action.label.starts_with(label))
            .unwrap_or_else(|| panic!("no '{label}' in {actions:?}"))
    }

    #[test]
    fn a_commit_row_copies_its_hash_subject_and_every_branch_on_it() {
        let target = ContextTarget::Commit { id: "abcdef0123456789".into(), subject: "Fix the parser".into(), parents: 1 };
        let mut here = branch("feature/x", false, false);
        here.tip = "abcdef0123456789".into();
        let mut remote = branch("origin/feature/x", true, false);
        remote.tip = "abcdef0123456789".into();
        let elsewhere = branch("main", false, false);
        let actions = context_actions(&target, &[], &[remote, elsewhere, here], Some("other"), false, false, false);
        let copied = |label: &str| match &find(&actions, label).kind {
            ContextActionKind::CopyText { text } => text.clone(),
            other => panic!("{label} does not copy: {other:?}"),
        };
        assert_eq!(copied("Copy short hash"), "abcdef0");
        assert_eq!(copied("Copy subject"), "Fix the parser");
        assert_eq!(copied("Copy 'feature/x'"), "feature/x");
        assert_eq!(copied("Copy 'origin/feature/x'"), "origin/feature/x");
        let names: Vec<&str> = actions.iter().filter(|a| a.label.starts_with("Copy '")).map(|a| a.label.as_str()).collect();
        assert_eq!(names, vec!["Copy 'feature/x'", "Copy 'origin/feature/x'"], "local first, and only branches at this commit");
    }

    #[test]
    fn a_stash_copies_its_message_and_the_name_git_takes() {
        let target = ContextTarget::Stash(core_domain::Stash { index: 2, message: "WIP on main: tidy".into(), commit_id: "abc".into() });
        let actions = context_actions(&target, &[], &[], None, false, false, false);
        assert!(matches!(&find(&actions, "Copy message").kind, ContextActionKind::CopyText { text } if text == "WIP on main: tidy"));
        assert!(matches!(&find(&actions, "Copy name (stash@{2})").kind, ContextActionKind::CopyText { text } if text == "stash@{2}"));
    }

    #[test]
    fn a_commit_of_the_current_branch_can_be_changed_but_not_across_a_merge() {
        let target = ContextTarget::Commit { id: "abc".into(), subject: "Fix".into(), parents: 1 };
        let offered = |tidy: TidyReach, loading: bool| -> Vec<(String, bool)> {
            let lists = ListFacts { tidy, ..ListFacts::default() };
            super::context_actions(&target, &[], &[], None, false, loading, lists, &PageLink::NotAsked, &[])
                .into_iter()
                .filter(|action| matches!(&action.kind, ContextActionKind::Tidy { id, .. } if id == "abc"))
                .map(|action| (action.label, action.enabled))
                .collect()
        };
        let rows = |first: &str, enabled: [bool; 4]| -> Vec<(String, bool)> {
            [first, "Combine with the one before…", "Remove this commit…", "Tidy up from here…"].into_iter().map(str::to_string).zip(enabled).collect()
        };
        assert_eq!(offered(TidyReach::Free { has_older: true }, false), rows("Change message…", [true; 4]));
        assert_eq!(offered(TidyReach::Free { has_older: false }, false), rows("Change message…", [true, false, true, true]));
        assert_eq!(offered(TidyReach::Free { has_older: true }, true), rows("Change message…", [false; 4]));
        assert_eq!(offered(TidyReach::Merge, false), rows("Change message… (not across a merge)", [false; 4]));
        assert_eq!(offered(TidyReach::NotHere, false), []);
    }

    #[test]
    fn commit_menu_branches_opens_and_detaches() {
        let target = ContextTarget::Commit {
            id: "abcdef0123456789".into(),
            subject: "Fix the parser".into(),
            parents: 1,
        };
        let actions = context_actions(&target, &[], &[], Some("other"), false, false, false);
        assert!(matches!(
            &find(&actions, "New branch from here").kind,
            ContextActionKind::NewBranchFrom { start } if start == "abcdef0123456789"
        ));
        assert!(matches!(
            &find(&actions, "New worktree from here").kind,
            ContextActionKind::OpenAsWorktree(WorktreeBranch::New { start: Some(id), .. }) if id == "abcdef0123456789"
        ));
        assert!(find(&actions, "Detach HEAD here").enabled);
        assert!(!actions.iter().any(|action| action.label.starts_with("Open worktree")), "no worktree is here");
    }

    #[test]
    fn a_commit_with_a_worktree_offers_to_open_it_in_a_tab() {
        let id = "abcdef0123456789";
        let target = ContextTarget::Commit { id: id.into(), subject: String::new(), parents: 1 };
        let branches = vec![Branch {
            name: "feature/x".into(),
            is_remote: false,
            is_head: false,
            tip: id.into(),
            ahead: 0,
            behind: 0,
        }];
        let catalogue = vec![Worktree { path: "D:/wt/x".into(), branch: "feature/x".into(), is_main: false, locked: None }];
        let actions = context_actions(&target, &catalogue, &branches, Some("other"), false, false, false);
        assert!(
            matches!(&actions[0].kind, ContextActionKind::OpenWorktreeTab { path } if path == "D:/wt/x"),
            "the existing worktree comes first: {:?}",
            actions[0]
        );
        assert_eq!(actions[0].label, "Open worktree 'feature/x' in a tab");
    }

    #[test]
    fn only_the_head_row_offers_to_undo_its_commit() {
        let id = "abcdef0123456789";
        let target = ContextTarget::Commit { id: id.into(), subject: String::new(), parents: 1 };
        let on_head = context_actions(&target, &[], &[], Some(id), false, false, false);
        let undo = find(&on_head, "Undo commit (keep changes)");
        assert!(undo.enabled);
        assert_eq!(undo.kind, ContextActionKind::UndoCommit { id: id.into() });
        let busy = context_actions(&target, &[], &[], Some(id), false, true, false);
        assert!(!find(&busy, "Undo commit").enabled);
        let elsewhere = context_actions(&target, &[], &[], Some("other"), false, false, false);
        assert!(!elsewhere.iter().any(|action| action.label.starts_with("Undo commit")));
        let merge = context_actions(&target, &[], &[], Some(id), true, false, false);
        assert!(!find(&merge, "Undo commit").enabled, "a merge commit is not undone here");
    }

    #[test]
    fn revert_of_a_merge_commit_is_disabled_with_a_reason() {
        let id = "abcdef0123456789";
        let merge = ContextTarget::Commit { id: id.into(), subject: String::new(), parents: 2 };
        let actions = context_actions(&merge, &[], &[], Some("other"), false, false, false);
        let revert = find(&actions, "Revert");
        assert_eq!(revert.label, "Revert… (merge commit: use git revert -m in the terminal)");
        assert!(!revert.enabled);
    }

    #[test]
    fn revert_is_offered_on_any_other_commit_and_waits_while_loading() {
        let id = "abcdef0123456789";
        let target = ContextTarget::Commit { id: id.into(), subject: String::new(), parents: 1 };
        for head in [Some("other"), Some(id)] {
            let revert = context_actions(&target, &[], &[], head, false, false, false);
            let revert = find(&revert, "Revert");
            assert_eq!(revert.label, "Revert…");
            assert!(revert.enabled);
            assert_eq!(revert.kind, ContextActionKind::Revert { id: id.into() });
        }
        let busy = context_actions(&target, &[], &[], Some("other"), false, true, false);
        assert!(!find(&busy, "Revert").enabled);
    }

    #[test]
    fn detach_disabled_when_already_on_commit() {
        let id = "abcdef0123456789";
        let target = ContextTarget::Commit { id: id.into(), subject: String::new(), parents: 1 };
        let actions = context_actions(&target, &[], &[], Some(id), false, false, false);
        assert!(!find(&actions, "Detach HEAD here").enabled);
        assert!(!find(&actions, "Cherry-pick").enabled);
    }

    #[test]
    fn branch_open_disabled_when_checked_out_elsewhere() {
        let target = ContextTarget::LocalBranch {
            name: "feature".into(),
            tip: "tip1".into(),
        };
        let catalogue = vec![wt(r"D:\repo-feature", "feature")];
        let actions = context_actions(&target, &catalogue, &[], Some("main-tip"), false, false, false);
        assert!(!find(&actions, "Open as worktree").enabled);
        assert!(!find(&actions, "Checkout").enabled);
        assert!(find(&actions, "New branch from").enabled);
    }

    #[test]
    fn the_current_branch_cannot_be_checked_out_merged_or_deleted() {
        let target = ContextTarget::LocalBranch {
            name: "main".into(),
            tip: "tip1".into(),
        };
        let branches = [branch("main", false, true)];
        let actions = context_actions(&target, &[], &branches, Some("tip1"), false, false, false);
        assert!(!find(&actions, "Checkout").enabled);
        assert!(!find(&actions, "Merge").enabled);
        assert!(!find(&actions, "Delete").enabled);
        assert!(find(&actions, "Rename").enabled);
    }

    #[test]
    fn a_remote_branch_checks_out_as_a_new_tracking_branch() {
        let target = ContextTarget::RemoteBranch {
            name: "origin/feature/x".into(),
            tip: "tip9".into(),
        };
        let actions = context_actions(&target, &[], &[branch("main", false, true)], Some("tip1"), false, false, false);
        let checkout = find(&actions, "Checkout as new local branch 'feature/x'");
        assert!(checkout.enabled);
        assert!(matches!(
            &checkout.kind,
            ContextActionKind::CheckoutRemote { remote, local } if remote == "origin/feature/x" && local == "feature/x"
        ));
        assert!(matches!(
            &find(&actions, "New branch from 'origin/feature/x'").kind,
            ContextActionKind::NewBranchFrom { start } if start == "origin/feature/x"
        ));
        assert!(matches!(
            &find(&actions, "Open as worktree").kind,
            ContextActionKind::OpenAsWorktree(WorktreeBranch::Track { name, remote_branch: start })
                if name == "feature/x" && start == "origin/feature/x"
        ));
    }

    #[test]
    fn a_remote_with_a_local_branch_checks_out_the_local_one() {
        let target = ContextTarget::RemoteBranch {
            name: "origin/dev".into(),
            tip: "tip9".into(),
        };
        let branches = [branch("main", false, true), branch("dev", false, false)];
        let actions = context_actions(&target, &[], &branches, Some("tip1"), false, false, false);
        assert!(find(&actions, "Checkout 'dev'").enabled);
        assert!(!find(&actions, "Open as worktree").enabled, "the local branch already exists");
    }

    #[test]
    fn the_main_worktree_cannot_be_removed() {
        let main = ContextTarget::Worktree {
            path: "/r/main".into(),
            branch: "main".into(),
            is_main: true,
            repository: "/r".into(),
            marks: WorktreeMarks::default(),
        };
        let linked = ContextTarget::Worktree {
            path: "/r/wt".into(),
            branch: "feature".into(),
            is_main: false,
            repository: "/r".into(),
            marks: WorktreeMarks::default(),
        };
        assert!(!find(&context_actions(&main, &[], &[], None, false, false, false), "Remove worktree").enabled);
        assert!(find(&context_actions(&linked, &[], &[], None, false, false, false), "Remove worktree").enabled);
        assert!(find(&context_actions(&linked, &[], &[], None, false, false, false), "Open in tab").enabled);
    }

    #[test]
    fn remote_names_drop_only_the_remote() {
        assert_eq!(local_name_for_remote("origin/feature/x"), "feature/x");
        assert_eq!(local_name_for_remote("upstream/main"), "main");
    }

    #[test]
    fn loading_disables_everything_but_copying() {
        let target = ContextTarget::LocalBranch {
            name: "feature".into(),
            tip: "tip1".into(),
        };
        let actions = context_actions(&target, &[], &[], Some("other"), false, true, false);
        // Copying changes nothing, and nor does the Outgoing window, which only reads.
        assert!(actions
            .iter()
            .all(|a| !a.enabled || matches!(a.kind, ContextActionKind::CopyText { .. } | ContextActionKind::ReviewOutgoing { .. } | ContextActionKind::ReviewIncoming { .. })));
    }

    #[test]
    fn folder_menu_offers_stage_discard_ignore_stash_untrack_open() {
        let target = ContextTarget::ChangePath {
            path: "scripts".into(),
            place: FileDisposition::Unstaged,
            is_dir: true,
        };
        let actions = context_actions(&target, &[], &[], None, false, false, false);
        assert_eq!(actions.len(), 7);
        assert_eq!(actions[6].label, "Open folder", "open stays last");
        assert_eq!(actions[0].label, "Stage folder");
        assert!(actions[2].label.contains("scripts/"));
        assert!(matches!(
            &actions[2].kind,
            ContextActionKind::IgnoreChange { is_dir: true, .. }
        ));
    }

    #[test]
    fn untrack_is_offered_for_tracked_rows_only() {
        let row = |place| ContextTarget::ChangePath { path: "bin/".into(), place, is_dir: true };
        let untrack = |actions: Vec<ContextAction>| {
            actions
                .into_iter()
                .filter(|action| matches!(action.kind, ContextActionKind::Untrack { .. }))
                .collect::<Vec<_>>()
        };
        let tracked = untrack(context_actions(&row(FileDisposition::Unstaged), &[], &[], None, false, false, false));
        assert_eq!(tracked.len(), 2);
        assert!(tracked.iter().all(|action| action.enabled));
        assert!(matches!(
            &tracked[1].kind,
            ContextActionKind::Untrack { paths, ignore } if paths == &vec!["bin".to_string()] && ignore == &vec!["bin/".to_string()]
        ));
        let unversioned = untrack(context_actions(&row(FileDisposition::Untracked), &[], &[], None, false, false, false));
        assert!(unversioned.iter().all(|action| !action.enabled));
    }

    #[test]
    fn a_file_offers_its_history_and_a_folder_does_not() {
        let offered = |target: ContextTarget| {
            context_actions(&target, &[], &[], None, false, false, false)
                .into_iter()
                .find(|action| action.label == FILE_HISTORY_LABEL)
                .map(|action| (action.enabled, action.kind))
        };
        let change = |place, is_dir| ContextTarget::ChangePath { path: "a.rs".into(), place, is_dir };
        let kind = |from: Option<&str>| ContextActionKind::FileHistory { path: "a.rs".into(), from: from.map(str::to_string) };
        assert_eq!(offered(change(FileDisposition::Unstaged, false)), Some((true, kind(None))));
        assert_eq!(offered(change(FileDisposition::Untracked, false)), Some((false, kind(None))));
        assert_eq!(offered(change(FileDisposition::Unstaged, true)), None);
        assert_eq!(offered(ContextTarget::Conflict { path: "a.rs".into(), rebase: None }), Some((true, kind(None))));
        let commit = ContextTarget::CommitFile { commit: "abc1234".into(), path: "a.rs".into() };
        assert_eq!(offered(commit), Some((true, kind(Some("abc1234")))));
    }

    #[test]
    fn a_folder_of_a_commit_offers_its_diff_window_and_its_path() {
        let actions = context_actions(&ContextTarget::CommitFolder { path: "src/view".into() }, &[], &[], None, false, false, false);
        let offered: Vec<(&str, bool, &ContextActionKind)> = actions.iter().map(|action| (action.label.as_str(), action.enabled, &action.kind)).collect();
        assert_eq!(
            offered,
            [
                (OPEN_FOLDER_DIFF_LABEL, true, &ContextActionKind::OpenDiffFolder { path: "src/view".into() }),
                ("Copy path", true, &ContextActionKind::CopyText { text: "src/view".into() }),
            ]
        );
    }

    #[test]
    fn blamed_lines_offer_the_file_before_their_commit() {
        let before = core_domain::FileVersion { commit: "0ld0000".into(), path: "older.rs".into() };
        let mut commit = core_domain::BlameCommit {
            id: "abc1234".into(),
            author: "A".into(),
            timestamp: 0,
            subject: "s".into(),
            path: "a.rs".into(),
            before: Some(before.clone()),
        };
        let first = |commit: &core_domain::BlameCommit| {
            context_actions(&ContextTarget::Blamed(commit.clone()), &[], &[], None, false, false, false).remove(0)
        };
        let action = first(&commit);
        assert_eq!((action.label.as_str(), action.enabled), ("Blame before this commit", true));
        assert_eq!(action.kind, ContextActionKind::BlameBefore(Some(before)));
        commit.before = None;
        assert!(!first(&commit).enabled, "the commit made the file");
    }

    #[test]
    fn staged_file_offers_unstage() {
        let target = ContextTarget::ChangePath {
            path: "a.rs".into(),
            place: FileDisposition::Staged,
            is_dir: false,
        };
        let actions = context_actions(&target, &[], &[], None, false, false, false);
        assert_eq!(actions[0].label, "Unstage file");
        assert!(matches!(
            &actions[0].kind,
            ContextActionKind::StageChange { unstage: true, .. }
        ));
    }


    #[test]
    fn a_filter_scopes_folder_actions_to_the_files_it_shows() {
        use crate::changes::ChangeFilter;
        let status = core_domain::RepoStatus {
            staged_files: vec![],
            unstaged_files: vec!["src/a.rs".into(), "src/b.md".into()],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        };
        let folder = ContextTarget::ChangePath { path: "src/".into(), place: FileDisposition::Unstaged, is_dir: true };
        let only_rs = ChangeFilter { text: "rs".into(), ..ChangeFilter::default() };
        let scope = |kind| scoped_to_filter(kind, &folder, Some(&status), &only_rs);
        let one = vec!["src/a.rs".to_string()];

        assert_eq!(scope(ContextActionKind::StageChange { path: "src/".into(), unstage: false }), Some(ContextActionKind::StageFiles(one.clone())));
        assert_eq!(scope(ContextActionKind::StashChange { path: "src/".into() }), Some(ContextActionKind::StashFiles(one.clone())));
        assert_eq!(
            scope(ContextActionKind::Untrack { paths: vec!["src".into()], ignore: vec!["src/".into()] }),
            Some(ContextActionKind::Untrack { paths: one.clone(), ignore: vec!["src/a.rs".into()] })
        );
        // Ignore keeps the folder pattern.
        let ignore = ContextActionKind::IgnoreChange { path: "src/".into(), is_dir: true };
        assert_eq!(scope(ignore.clone()), Some(ignore));
        // No filter: unchanged.
        let stage = ContextActionKind::StageChange { path: "src/".into(), unstage: false };
        assert_eq!(scoped_to_filter(stage.clone(), &folder, Some(&status), &ChangeFilter::default()), Some(stage));
        // The filter leaves nothing under the folder.
        let none = ChangeFilter { text: "zzz".into(), ..ChangeFilter::default() };
        assert_eq!(scoped_to_filter(ContextActionKind::StashChange { path: "src/".into() }, &folder, Some(&status), &none), None);
    }
    #[test]
    fn gitignore_pattern_adds_slash_for_dirs() {
        assert_eq!(gitignore_pattern("scripts", true), "scripts/");
        assert_eq!(gitignore_pattern("a.rs", false), "a.rs");
    }

    fn behind(name: &str, head: bool, ahead: usize, behind: usize) -> Branch {
        Branch { ahead, behind, ..branch(name, false, head) }
    }

    #[test]
    fn a_local_branch_is_fetched_and_pulled_from_its_menu_without_checking_it_out() {
        let branches = [branch("main", false, true), behind("feature", false, 0, 69), behind("one", false, 0, 1), behind("level", false, 0, 0)];
        let menu = |name: &str| with_remotes(&local(name), &branches, false, &["origin"]);

        let actions = menu("feature");
        let (fetch, pull) = (find(&actions, "Fetch"), find(&actions, "Pull"));
        assert_eq!((fetch.label.as_str(), fetch.enabled), ("Fetch", true));
        assert_eq!(fetch.kind, ContextActionKind::FetchBranch { name: "feature".into() });
        assert_eq!((pull.label.as_str(), pull.enabled), ("Pull 69 commits", true));
        assert_eq!(pull.kind, ContextActionKind::PullBranch { name: "feature".into() });
        // With what else goes to and from the remote, above what only reads.
        let at = |label: &str| actions.iter().position(|action| action.label.starts_with(label)).expect("there");
        assert_eq!((at("Fetch") + 1, at("Pull") + 1), (at("Pull"), at("Review outgoing commits")));

        assert_eq!(find(&menu("one"), "Pull").label, "Pull 1 commit");
        // Nothing known to come: the pull fetches first, and may find something.
        assert_eq!((find(&menu("level"), "Pull").label.as_str(), find(&menu("level"), "Pull").enabled), ("Pull", true));
        // The branch in front is pulled as any other, forwards only.
        assert_eq!(find(&with_remotes(&local("main"), &[behind("main", true, 0, 3)], false, &["origin"]), "Pull").label, "Pull 3 commits");
    }

    #[test]
    fn a_branch_that_has_diverged_is_not_pulled_and_the_row_says_why() {
        let branches = [branch("main", false, true), behind("feature", false, 2, 69)];
        let pull = find(&with_remotes(&local("feature"), &branches, false, &["origin"]), "Pull").clone();
        assert_eq!((pull.label.as_str(), pull.enabled), ("Pull (diverged: check it out to merge or rebase)", false));
        // Only ahead: nothing known to come, and git refuses by itself if that has changed.
        let ahead = [behind("feature", false, 2, 0)];
        assert!(find(&with_remotes(&local("feature"), &ahead, false, &["origin"]), "Pull").enabled);

        let in_front = [behind("main", true, 2, 69)];
        let pull = find(&with_remotes(&local("main"), &in_front, false, &["origin"]), "Pull").clone();
        assert_eq!((pull.label.as_str(), pull.enabled), ("Pull (diverged: use Pull in the top bar to merge or rebase)", false));
    }

    #[test]
    fn a_branch_in_another_worktree_is_pulled_there_and_the_row_names_it() {
        let branches = [branch("main", false, true), behind("feature", false, 0, 69), behind("split", false, 1, 2)];
        let catalogue = [wt(r"D:\repo", "main"), wt(r"D:\trees\repo-feature", "feature"), wt("/trees/split/", "split")];
        let menu = |name: &str| context_actions_with(&local(name), &catalogue, &branches, &["origin"]);
        assert_eq!(find(&menu("feature"), "Pull").label, "Pull 69 commits into worktree 'repo-feature'");
        assert!(find(&menu("feature"), "Pull").enabled);
        assert_eq!(find(&menu("feature"), "Fetch").label, "Fetch", "a fetch changes no file");
        let split = find(&menu("split"), "Pull").clone();
        assert_eq!((split.label.as_str(), split.enabled), ("Pull (diverged: merge or rebase in worktree 'split')", false));
        // The worktree in front is where he is: no need to name it.
        assert_eq!(find(&menu("main"), "Pull").label, "Pull");
    }

    #[test]
    fn without_a_remote_there_is_nothing_to_fetch_or_pull() {
        let actions = with_remotes(&local("feature"), &[behind("feature", false, 0, 0)], false, &[]);
        assert!(!find(&actions, "Fetch").enabled && !find(&actions, "Pull").enabled);
        let busy = while_busy(&local("feature"));
        assert!(!find(&busy, "Fetch").enabled && !find(&busy, "Pull").enabled);
    }

    fn context_actions_with(target: &ContextTarget, catalogue: &[Worktree], branches: &[Branch], remotes: &[&str]) -> Vec<ContextAction> {
        let remotes: Vec<String> = remotes.iter().map(|remote| remote.to_string()).collect();
        super::context_actions(target, catalogue, branches, None, false, false, ListFacts::default(), &PageLink::NotAsked, &remotes)
    }

    fn local(name: &str) -> ContextTarget {
        ContextTarget::LocalBranch { name: name.into(), tip: "tip1".into() }
    }

    fn with_remotes(target: &ContextTarget, branches: &[Branch], lacks_upstream: bool, remotes: &[&str]) -> Vec<ContextAction> {
        let remotes: Vec<String> = remotes.iter().map(|remote| remote.to_string()).collect();
        let _ = lacks_upstream;
        super::context_actions(target, &[], branches, None, false, false, ListFacts::default(), &PageLink::NotAsked, &remotes)
    }

    #[test]
    fn upstream_is_offered_on_every_local_branch_tracked_or_not() {
        let branches = [branch("topic", false, true), branch("main", false, false)];
        for (name, lacks_upstream) in [("topic", true), ("topic", false), ("main", true)] {
            let actions = with_remotes(&local(name), &branches, lacks_upstream, &["origin"]);
            let upstream = find(&actions, "Upstream…");
            assert_eq!(upstream.label, "Upstream…");
            assert!(upstream.enabled, "{name}");
            assert_eq!(upstream.kind, ContextActionKind::Upstream { branch: name.into() });
            assert!(!actions.iter().any(|action| action.label.starts_with("Set upstream")), "the old entry is gone");
        }
    }

    #[test]
    fn upstream_without_a_remote_says_where_to_go() {
        let branches = [branch("topic", false, true)];
        let actions = with_remotes(&local("topic"), &branches, true, &[]);
        let upstream = find(&actions, "Upstream…");
        assert!(!upstream.enabled);
        assert_eq!(upstream.label, "Upstream… (no remote yet: press Publish first)");
    }
}

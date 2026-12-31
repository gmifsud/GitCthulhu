//! The New worktree dialog: what is chosen, what is known of it, and what the palette offers.
//! Design: `docs/superpowers/specs/2026-12-21-git-operations-and-worktrees-design.md`.

use std::sync::atomic::{AtomicU64, Ordering};

use core_domain::{folder_name, folder_of_another, worktree_folder, NewWorktree, WorktreeBranch, WorktreeChoices, WorktreeFault};

use crate::context_menu::local_name_for_remote;
use crate::palette::{is_upstream_candidate, PaletteItem, PaletteKind, PaletteTarget};

/// Number of the newest read or check. Process-wide: opening a repository rebuilds the window's
/// state, and an answer meant for a dialog that has gone must not reach the next one.
static NEWEST: AtomicU64 = AtomicU64::new(0);

/// The number for a read about to start. Every earlier one is out of date from now on.
pub(crate) fn next_ask() -> u64 {
    NEWEST.fetch_add(1, Ordering::Relaxed) + 1
}

/// Whether `ask` is still the newest, for a check that waited for the typing to stop.
pub(crate) fn is_newest(ask: u64) -> bool {
    NEWEST.load(Ordering::Relaxed) == ask
}

/// What can be done for a worktree that is missing or locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Upkeep {
    /// The same folder, on the same branch or commit.
    CreateAgain,
    /// Let git forget it, which frees its branch.
    ClearRecord,
    Unlock,
}

impl Upkeep {
    pub(crate) fn action(self, path: &str) -> crate::activity::Action {
        let (label, command) = match self {
            Self::CreateAgain => ("Create worktree again", "git worktree add --force"),
            Self::ClearRecord => ("Clear worktree record", "git worktree remove"),
            Self::Unlock => ("Unlock worktree", "git worktree unlock"),
        };
        crate::activity::Action::new(label, path.to_string(), command.to_string())
    }
}

/// A read that runs off the window's thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Read<T> {
    /// Not asked for: something is still to be chosen.
    Idle,
    Running(u64),
    Done(T),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CreatePrompt {
    /// The folder of the repository the worktree is for.
    pub repository: String,
    pub choices: Read<WorktreeChoices>,
    pub branch: Option<WorktreeBranch>,
    pub path: String,
    pub check: Read<Vec<WorktreeFault>>,
    /// The workspace in use, when it may be added to.
    pub set: Option<u32>,
    pub add_to_set: bool,
    pub open_tab: bool,
    /// The listed repository the folder belongs to by its place, when that is another one.
    pub folder_of: Option<String>,
    /// The folder was typed, so it no longer follows the branch.
    typed: bool,
    /// The folder Browse chose: the worktree's goes in it.
    parent: Option<String>,
    /// Where a new branch starts, once chosen.
    start: Option<String>,
}

impl CreatePrompt {
    pub(crate) fn new(repository: String, branch: Option<WorktreeBranch>, set: Option<u32>) -> Self {
        let start = match &branch {
            Some(WorktreeBranch::New { start, .. }) => start.clone(),
            _ => None,
        };
        let mut prompt = Self {
            repository,
            choices: Read::Idle,
            branch,
            path: String::new(),
            check: Read::Idle,
            set,
            add_to_set: set.is_some(),
            open_tab: true,
            folder_of: None,
            typed: false,
            parent: None,
            start,
        };
        prompt.fill_folder();
        prompt
    }

    /// What is asked for, once a branch and a folder are chosen.
    pub(crate) fn wanted(&self) -> Option<NewWorktree> {
        let path = self.path.trim();
        let branch = self.branch.clone().filter(|_| !path.is_empty())?;
        Some(NewWorktree { path: path.to_string(), branch })
    }

    /// Checked, with nothing in the way.
    pub(crate) fn ready(&self) -> bool {
        self.folder_of.is_none() && matches!(&self.check, Read::Done(faults) if faults.is_empty())
    }

    pub(crate) fn choose_repository(&mut self, repository: String) {
        self.repository = repository;
        self.choices = Read::Idle;
        self.start = None;
        // A start in the last repository means nothing in this one.
        if let Some(WorktreeBranch::New { start, .. }) = &mut self.branch {
            *start = None;
        }
        self.parent = None;
        self.typed = false;
        self.fill_folder();
    }

    pub(crate) fn choices_read(&mut self, choices: WorktreeChoices) {
        self.choices = Read::Done(choices);
        let default = self.start();
        if let Some(WorktreeBranch::New { start, .. }) = &mut self.branch {
            *start = default;
        }
    }

    /// Where a new branch starts: what was chosen, else the remote's default branch, else HEAD.
    pub(crate) fn start(&self) -> Option<String> {
        self.start.clone().or_else(|| match &self.choices {
            Read::Done(choices) => choices.default_start.clone(),
            _ => None,
        })
    }

    pub(crate) fn choose_branch(&mut self, mut branch: WorktreeBranch) {
        if let WorktreeBranch::New { start: start @ None, .. } = &mut branch {
            *start = self.start();
        }
        self.branch = Some(branch);
        self.fill_folder();
    }

    pub(crate) fn choose_start(&mut self, start: String) {
        if let Some(WorktreeBranch::New { start: current, .. }) = &mut self.branch {
            *current = Some(start.clone());
        }
        self.start = Some(start);
    }

    pub(crate) fn type_folder(&mut self, path: String) {
        // Cleared, it follows the branch again from the next choice.
        self.typed = !path.trim().is_empty();
        self.path = path;
    }

    pub(crate) fn choose_parent(&mut self, parent: String) {
        self.parent = Some(parent);
        self.typed = false;
        self.fill_folder();
    }

    fn fill_folder(&mut self) {
        if self.typed {
            return;
        }
        let Some(branch) = self.branch.as_ref().map(WorktreeBranch::name) else {
            self.path = self.parent.clone().unwrap_or_default();
            return;
        };
        let suggested = worktree_folder(&crate::session::shown_path(&self.repository), branch);
        self.path = match &self.parent {
            Some(parent) => {
                let separator = if parent.contains('\\') { "\\" } else { "/" };
                format!("{}{separator}{}", parent.trim_end_matches(['/', '\\']), folder_name(&suggested))
            }
            None => suggested,
        };
    }

    /// What the check found, to be read: paths as this system writes them, and no word on a folder
    /// that is only taken because the branch is open in it.
    pub(crate) fn faults(&self) -> Vec<WorktreeFault> {
        let Read::Done(faults) = &self.check else {
            return Vec::new();
        };
        let open_at = |folder: &str| {
            faults.iter().any(|fault| {
                matches!(fault, WorktreeFault::OpenAt { path, .. } | WorktreeFault::HeldByMissing { path, .. }
                    if crate::session::same_path(path, folder))
            })
        };
        let folder_said = |fault: &WorktreeFault| match fault {
            WorktreeFault::FolderTaken { path, .. } | WorktreeFault::FolderRecorded(path) => open_at(path),
            _ => false,
        };
        faults.iter().filter(|fault| !folder_said(fault)).cloned().map(with_shown_paths).collect()
    }

    /// Note whose folder it is by its place, among the `listed` repositories.
    pub(crate) fn place_folder(&mut self, listed: &[String]) {
        self.folder_of = folder_of_another(self.path.trim(), &self.repository, listed).map(str::to_string);
    }

    /// One line on the branch, when nothing is wrong with it.
    pub(crate) fn branch_note(&self) -> Option<String> {
        Some(match self.branch.as_ref()? {
            WorktreeBranch::Existing(_) => "Local branch.".to_string(),
            WorktreeBranch::New { start, .. } => format!("New branch, from {}.", start_label(start.as_deref())),
            WorktreeBranch::Track { remote_branch, .. } => format!("New local branch that tracks {remote_branch}."),
        })
    }
}

fn with_shown_paths(fault: WorktreeFault) -> WorktreeFault {
    use crate::session::shown_path;
    match fault {
        WorktreeFault::OpenAt { branch, path } => WorktreeFault::OpenAt { branch, path: shown_path(&path) },
        WorktreeFault::HeldByMissing { branch, path } => WorktreeFault::HeldByMissing { branch, path: shown_path(&path) },
        WorktreeFault::FolderTaken { path, free } => WorktreeFault::FolderTaken { path: shown_path(&path), free },
        WorktreeFault::NotAFolder(path) => WorktreeFault::NotAFolder(shown_path(&path)),
        WorktreeFault::FolderRecorded(path) => WorktreeFault::FolderRecorded(shown_path(&path)),
        other => other,
    }
}

/// A start as it reads in the dialog.
fn start_label(start: Option<&str>) -> String {
    match start {
        None => "the current commit".to_string(),
        Some(id) if id.len() >= 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
            format!("commit {}", crate::selection::short_hash(id))
        }
        Some(name) => name.to_string(),
    }
}

/// What a missing worktree's row says under its name.
pub(crate) fn missing_note(worktree: &core_domain::MissingWorktree) -> String {
    let branch = worktree.branch.as_deref().unwrap_or(crate::sidebar::DETACHED);
    match worktree.locked.as_deref() {
        None => format!("folder missing \u{b7} {branch}"),
        Some("") => format!("folder missing, locked \u{b7} {branch}"),
        Some(reason) => format!("folder missing, locked: {reason} \u{b7} {branch}"),
    }
}

/// The branches a worktree can be on: the local ones, saying where one is already open, then the
/// remote ones with no local branch, then what was typed as a new branch.
pub(crate) fn branch_items(choices: &WorktreeChoices, start: Option<&str>, typed: &str) -> Vec<PaletteItem> {
    let local = |name: &str| choices.branches.iter().any(|branch| !branch.is_remote && branch.name == name);
    let item = |kind, label: &str, detail: String, branch| PaletteItem {
        kind,
        label: label.to_string(),
        detail,
        target: PaletteTarget::WorktreeBranch(branch),
    };
    let mut items: Vec<PaletteItem> = Vec::new();
    for branch in choices.branches.iter().filter(|branch| !branch.is_remote) {
        let open = choices.worktrees.iter().find(|worktree| worktree.branch == branch.name);
        let missing = choices.missing.iter().any(|worktree| worktree.branch.as_deref() == Some(branch.name.as_str()));
        let detail = match open {
            Some(worktree) => format!("open in {}", folder_name(&worktree.path)),
            None if missing => "its folder is missing".to_string(),
            None => String::new(),
        };
        items.push(item(PaletteKind::Branch, &branch.name, detail, WorktreeBranch::Existing(branch.name.clone())));
    }
    for branch in choices.branches.iter().filter(|branch| is_upstream_candidate(branch)) {
        let name = local_name_for_remote(&branch.name);
        if !local(name) {
            let track = WorktreeBranch::Track { name: name.to_string(), remote_branch: branch.name.clone() };
            items.push(item(PaletteKind::Remote, &branch.name, String::new(), track));
        }
    }
    let name = typed.trim();
    if !name.is_empty() && !local(name) {
        let new = WorktreeBranch::New { name: name.to_string(), start: start.map(str::to_string) };
        items.push(item(PaletteKind::Branch, &format!("{NEW_BRANCH}{name}"), format!("from {}", start_label(start)), new));
    }
    items
}

/// The label of the row that offers the name typed, ahead of the name.
const NEW_BRANCH: &str = "New branch: ";

/// Whether the last of `items` is the new branch, which stays last whatever is typed.
pub(crate) fn offers_new(items: &[PaletteItem]) -> bool {
    items.last().is_some_and(|item| item.label.starts_with(NEW_BRANCH))
}

/// Where a new branch can start.
pub(crate) fn start_items(choices: &WorktreeChoices) -> Vec<PaletteItem> {
    choices
        .branches
        .iter()
        .filter(|branch| !branch.is_remote || is_upstream_candidate(branch))
        .map(|branch| PaletteItem {
            kind: if branch.is_remote { PaletteKind::Remote } else { PaletteKind::Branch },
            label: branch.name.clone(),
            detail: branch.tip.chars().take(8).collect(),
            target: PaletteTarget::WorktreeStart(branch.name.clone()),
        })
        .collect()
}

/// The repositories a worktree can be made for, each by his name for it, else its folder's.
pub(crate) fn repository_items(listed: &[String], chosen: &str, names: &core_domain::SidebarSettings) -> Vec<PaletteItem> {
    listed
        .iter()
        .map(|path| PaletteItem {
            kind: PaletteKind::Repository,
            label: names.name_of(path).to_string(),
            detail: if core_domain::same_repository_path(path, chosen) { "chosen".to_string() } else { crate::session::shown_path(path) },
            target: PaletteTarget::WorktreeRepository(path.clone()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{Branch, MissingWorktree, Worktree};

    const FRONTEND: &str = "/isl/Frontend";
    const BACKEND: &str = "/isl/Backend";

    fn existing(name: &str) -> WorktreeBranch {
        WorktreeBranch::Existing(name.to_string())
    }

    fn fresh(name: &str, start: Option<&str>) -> WorktreeBranch {
        WorktreeBranch::New { name: name.to_string(), start: start.map(str::to_string) }
    }

    fn shown(path: &str) -> String {
        crate::session::shown_path(path)
    }

    #[test]
    fn a_repository_is_offered_by_his_name_for_it() {
        let mut names = core_domain::SidebarSettings::default();
        names.name_repository(BACKEND, "isl-api");
        let listed = [FRONTEND.to_string(), BACKEND.to_string()];
        let items = repository_items(&listed, FRONTEND, &names);
        let seen: Vec<(&str, &str)> = items.iter().map(|item| (item.label.as_str(), item.detail.as_str())).collect();
        assert_eq!(seen, [("Frontend", "chosen"), ("isl-api", shown(BACKEND).as_str())], "its folder is beside the name");
    }

    fn branch(name: &str, is_remote: bool) -> Branch {
        Branch { name: name.to_string(), is_remote, is_head: false, tip: "abcdef0123".to_string(), ahead: 0, behind: 0 }
    }

    fn choices() -> WorktreeChoices {
        WorktreeChoices {
            branches: vec![
                branch("main", false),
                branch("feature/a", false),
                branch("gone", false),
                branch("origin/HEAD", true),
                branch("origin/main", true),
                branch("origin/feature/b", true),
            ],
            worktrees: vec![Worktree { path: FRONTEND.into(), branch: "main".into(), is_main: true, locked: None }],
            missing: vec![MissingWorktree { path: "/x".into(), branch: Some("gone".into()), head: String::new(), locked: None }],
            default_start: Some("origin/main".into()),
        }
    }

    #[test]
    fn the_folder_follows_the_branch_and_the_repository_until_it_is_typed() {
        let mut prompt = CreatePrompt::new(BACKEND.into(), None, None);
        assert_eq!((prompt.path.as_str(), prompt.wanted()), ("", None));
        prompt.choose_branch(existing("feature/a"));
        assert_eq!(prompt.path, shown("/isl/Backend.worktrees/feature/a"));
        prompt.choose_repository(FRONTEND.into());
        assert_eq!(prompt.path, shown("/isl/Frontend.worktrees/feature/a"));
        prompt.type_folder("/mine".into());
        prompt.choose_branch(existing("main"));
        assert_eq!(prompt.path, "/mine");
        prompt.type_folder(String::new());
        prompt.choose_branch(existing("main"));
        assert_eq!(prompt.path, shown("/isl/Frontend.worktrees/main"));
    }

    #[test]
    fn browse_picks_the_folder_the_worktree_goes_in() {
        let mut prompt = CreatePrompt::new(FRONTEND.into(), Some(existing("feature/a")), None);
        prompt.choose_parent("/isl/Frontend.worktrees/feature".into());
        assert_eq!(prompt.path, "/isl/Frontend.worktrees/feature/a");
        prompt.choose_branch(existing("feature/other"));
        assert_eq!(prompt.path, "/isl/Frontend.worktrees/feature/other");
    }

    #[test]
    fn a_new_branch_starts_at_the_remotes_default_unless_another_start_is_chosen() {
        let mut prompt = CreatePrompt::new(FRONTEND.into(), Some(fresh("topic", None)), None);
        prompt.choices_read(choices());
        assert_eq!(prompt.branch, Some(fresh("topic", Some("origin/main"))));
        assert_eq!(prompt.branch_note().as_deref(), Some("New branch, from origin/main."));
        prompt.choose_start("feature/a".into());
        assert_eq!(prompt.branch, Some(fresh("topic", Some("feature/a"))));

        let commit = "0123456789012345678901234567890123456789";
        let mut from_commit = CreatePrompt::new(FRONTEND.into(), Some(fresh("wip/x", Some(commit))), None);
        from_commit.choices_read(choices());
        assert_eq!(from_commit.branch, Some(fresh("wip/x", Some(commit))));
        // That commit is of the first repository.
        from_commit.choose_repository(BACKEND.into());
        assert_eq!(from_commit.branch, Some(fresh("wip/x", None)));
    }

    #[test]
    fn a_branch_chosen_with_no_start_gets_the_default_one() {
        let mut prompt = CreatePrompt::new(FRONTEND.into(), None, None);
        prompt.choices_read(choices());
        prompt.choose_branch(fresh("topic", None));
        assert_eq!(prompt.branch, Some(fresh("topic", Some("origin/main"))));
    }

    #[test]
    fn a_folder_taken_by_the_branch_itself_is_said_once() {
        let mut prompt = CreatePrompt::new(FRONTEND.into(), Some(existing("feature/a")), None);
        let open = WorktreeFault::OpenAt { branch: "feature/a".into(), path: "/w/a".into() };
        let taken = |path: &str| WorktreeFault::FolderTaken { path: path.into(), free: None };
        prompt.check = Read::Done(vec![open.clone(), taken("/w/a")]);
        assert_eq!(prompt.faults(), [with_shown_paths(open.clone())]);
        prompt.check = Read::Done(vec![open, taken("/w/b")]);
        assert_eq!(prompt.faults().len(), 2, "another folder is a problem of its own");
    }

    #[test]
    fn create_waits_for_a_clean_check_and_a_folder_of_the_chosen_repository() {
        let mut prompt = CreatePrompt::new(FRONTEND.into(), Some(existing("feature/a")), None);
        assert!(!prompt.ready());
        prompt.check = Read::Done(vec![WorktreeFault::NoCommits]);
        assert!(!prompt.ready());
        prompt.check = Read::Done(Vec::new());
        assert!(prompt.ready());
        prompt.type_folder("/isl/Backend.worktrees/a".into());
        prompt.place_folder(&[BACKEND.to_string(), FRONTEND.to_string()]);
        assert_eq!(prompt.folder_of.as_deref(), Some(BACKEND));
        assert!(!prompt.ready());
    }

    #[test]
    fn the_branch_list_offers_local_then_remote_then_what_was_typed() {
        let rows = |typed: &str| -> Vec<(String, String)> {
            branch_items(&choices(), Some("origin/main"), typed).into_iter().map(|item| (item.label, item.detail)).collect()
        };
        let row = |label: &str, detail: &str| (label.to_string(), detail.to_string());
        let known = [
            row("main", "open in Frontend"),
            row("feature/a", ""),
            row("gone", "its folder is missing"),
            row("origin/feature/b", ""),
        ];
        assert_eq!(rows(""), known);
        assert_eq!(rows("main"), known, "a branch that is there is not offered as new");
        assert_eq!(rows(" topic ").last(), Some(&row("New branch: topic", "from origin/main")));
        let tracked = &branch_items(&choices(), None, "")[3];
        assert_eq!(
            tracked.target,
            PaletteTarget::WorktreeBranch(WorktreeBranch::Track { name: "feature/b".into(), remote_branch: "origin/feature/b".into() })
        );
    }

    #[test]
    fn an_answer_is_newest_only_until_the_next_is_asked_for() {
        let first = next_ask();
        let second = next_ask();
        assert!(second > first && !is_newest(first));
    }
}

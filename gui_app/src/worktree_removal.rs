//! Removing a worktree: what the dialog knows, when Remove may be pressed, and the job behind it.

use core_domain::{DomainError, GitRepository, WorktreeLosses, WorktreeRemoval};

/// The remove dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RemovePrompt {
    pub path: String,
    pub branch: String,
    pub check: RemovalCheck,
    /// The user ticked that what is listed may be deleted.
    pub agreed: bool,
    /// Branch to keep the loose commits on. Blank lets them go.
    pub keep_on: String,
}

/// What is known of what the removal would delete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RemovalCheck {
    Reading,
    Ready(WorktreeLosses),
    Failed(String),
    /// Git has let go of the worktree; its folder is still on disk.
    FolderLeft,
}

/// What a confirmed dialog asks the job for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RemovalRequest {
    /// Remove it, if it holds no more than what was `shown`.
    Remove { shown: WorktreeLosses, keep_on: Option<String> },
    /// Its contents could not be read, and the user agreed all the same.
    RemoveUnseen,
    /// Delete the folder that was left.
    Finish,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RemovalOutcome {
    Removed,
    FolderLeft,
    /// It holds something the dialog did not show. Nothing was removed.
    Changed(WorktreeLosses),
}

impl RemovePrompt {
    pub(crate) fn new(path: String, branch: String) -> Self {
        Self { path, branch, check: RemovalCheck::Reading, agreed: false, keep_on: String::new() }
    }

    /// Show `losses`. An earlier agreement was to another list.
    pub(crate) fn show(&mut self, losses: WorktreeLosses) {
        if self.keep_on.trim().is_empty() {
            self.keep_on = losses
                .commits
                .first()
                .map(|commit| format!("kept-{}", crate::selection::short_hash(&commit.id)))
                .unwrap_or_default();
        }
        self.check = RemovalCheck::Ready(losses);
        self.agreed = false;
    }

    /// Whether something goes for good, so the user has to tick that it may.
    pub(crate) fn needs_agreement(&self) -> bool {
        match &self.check {
            RemovalCheck::Ready(losses) => {
                !losses.uncommitted.is_empty()
                    || !losses.ignored.is_empty()
                    || !losses.submodules.is_empty()
                    || (!losses.commits.is_empty() && self.keep_on.trim().is_empty())
            }
            RemovalCheck::Failed(_) => true,
            RemovalCheck::Reading | RemovalCheck::FolderLeft => false,
        }
    }

    /// What Remove asks for now; `None` while it may not be pressed.
    pub(crate) fn request(&self) -> Option<RemovalRequest> {
        if self.needs_agreement() && !self.agreed {
            return None;
        }
        match &self.check {
            RemovalCheck::Reading => None,
            RemovalCheck::Ready(shown) => {
                let name = self.keep_on.trim();
                let keep_on = (!name.is_empty() && !shown.commits.is_empty()).then(|| name.to_string());
                Some(RemovalRequest::Remove { shown: shown.clone(), keep_on })
            }
            RemovalCheck::Failed(_) => Some(RemovalRequest::RemoveUnseen),
            RemovalCheck::FolderLeft => Some(RemovalRequest::Finish),
        }
    }
}

/// Whether `now` holds something that is not in `shown`.
fn holds_more(now: &WorktreeLosses, shown: &WorktreeLosses) -> bool {
    fn any_new<T: PartialEq>(now: &[T], shown: &[T]) -> bool {
        now.iter().any(|entry| !shown.contains(entry))
    }
    any_new(&now.uncommitted, &shown.uncommitted)
        || any_new(&now.ignored, &shown.ignored)
        || any_new(&now.submodules, &shown.submodules)
        || any_new(&now.commits, &shown.commits)
}

/// Carry out `request`. Reads the worktree once more first: the dialog may have been open a while.
pub(crate) fn run(repo: &dyn GitRepository, path: &str, request: RemovalRequest) -> Result<RemovalOutcome, DomainError> {
    let force = match request {
        RemovalRequest::Finish => return repo.remove_worktree_folder(path).map(|()| RemovalOutcome::Removed),
        RemovalRequest::RemoveUnseen => true,
        RemovalRequest::Remove { shown, keep_on } => {
            let now = repo.worktree_losses(path)?;
            if holds_more(&now, &shown) {
                return Ok(RemovalOutcome::Changed(now));
            }
            if let (Some(name), Some(newest)) = (keep_on, now.commits.first()) {
                repo.create_branch(&name, &newest.id, false)?;
            }
            // Git asks for force over changed files and submodules, not over what it ignores.
            !now.uncommitted.is_empty() || !now.submodules.is_empty()
        }
    };
    Ok(match repo.remove_worktree(path, force)? {
        WorktreeRemoval::Done => RemovalOutcome::Removed,
        WorktreeRemoval::FolderLeft => RemovalOutcome::FolderLeft,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::LooseCommit;
    use test_support::FakeGitRepository;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    fn loose(id: &str) -> LooseCommit {
        LooseCommit { id: id.into(), subject: "work".into() }
    }

    fn prompt(losses: WorktreeLosses) -> RemovePrompt {
        let mut prompt = RemovePrompt::new("D:/wt".into(), "feature".into());
        prompt.show(losses);
        prompt
    }

    fn holding(losses: WorktreeLosses) -> FakeGitRepository {
        FakeGitRepository { worktree_losses_result: Ok(losses), ..FakeGitRepository::ok() }
    }

    #[test]
    fn remove_waits_for_the_list_and_a_clean_worktree_needs_no_tick() {
        assert_eq!(RemovePrompt::new("D:/wt".into(), "feature".into()).request(), None);
        let clean = prompt(WorktreeLosses::default());
        assert!(!clean.needs_agreement());
        assert!(clean.request().is_some());
    }

    #[test]
    fn ignored_files_alone_need_the_tick() {
        let mut prompt = prompt(WorktreeLosses { ignored: names(&[".env"]), ..Default::default() });
        assert_eq!(prompt.request(), None);
        prompt.agreed = true;
        assert!(prompt.request().is_some());
    }

    #[test]
    fn loose_commits_are_kept_on_a_branch_unless_its_name_is_cleared() {
        let losses = WorktreeLosses { commits: vec![loose("ab12cd34ef"), loose("0000000000")], ..Default::default() };
        let mut prompt = prompt(losses.clone());
        assert!(prompt.keep_on.starts_with("kept-ab12"), "{}", prompt.keep_on);
        assert!(!prompt.needs_agreement());

        let repo = holding(losses);
        assert_eq!(run(&repo, "D:/wt", prompt.request().expect("ready")), Ok(RemovalOutcome::Removed));
        assert_eq!(*repo.branches_created.lock().unwrap(), [(prompt.keep_on.clone(), "ab12cd34ef".to_string())]);

        prompt.keep_on = " ".into();
        assert_eq!(prompt.request(), None, "letting commits go needs the tick");
    }

    #[test]
    fn a_new_list_asks_again() {
        let mut prompt = prompt(WorktreeLosses { ignored: names(&[".env"]), ..Default::default() });
        prompt.agreed = true;
        prompt.show(WorktreeLosses { ignored: names(&[".env", "b.log"]), ..Default::default() });
        assert_eq!(prompt.request(), None);
    }

    #[test]
    fn a_worktree_that_gained_a_file_is_not_removed() {
        let now = WorktreeLosses { ignored: names(&[".env", "new.log"]), ..Default::default() };
        let repo = holding(now.clone());
        let shown = WorktreeLosses { ignored: names(&[".env"]), ..Default::default() };
        assert_eq!(run(&repo, "D:/wt", RemovalRequest::Remove { shown, keep_on: None }), Ok(RemovalOutcome::Changed(now)));
        assert!(repo.worktree_removals.lock().unwrap().is_empty());
    }

    #[test]
    fn a_branch_that_cannot_be_made_stops_the_removal() {
        let losses = WorktreeLosses { commits: vec![loose("ab12cd34ef")], ..Default::default() };
        let refused = DomainError::Unknown("a branch named 'kept' already exists".into());
        let repo = FakeGitRepository { create_branch_result: Err(refused.clone()), ..holding(losses.clone()) };
        let request = RemovalRequest::Remove { shown: losses, keep_on: Some("kept".into()) };
        assert_eq!(run(&repo, "D:/wt", request), Err(refused));
        assert!(repo.worktree_removals.lock().unwrap().is_empty());
    }

    #[test]
    fn git_is_forced_only_over_changes_it_would_refuse() {
        for (losses, force) in [
            (WorktreeLosses { ignored: names(&[".env"]), ..Default::default() }, false),
            (WorktreeLosses { uncommitted: names(&["a.txt"]), ..Default::default() }, true),
            (WorktreeLosses { submodules: names(&["lib"]), ..Default::default() }, true),
        ] {
            let repo = holding(losses.clone());
            let _ = run(&repo, "D:/wt", RemovalRequest::Remove { shown: losses, keep_on: None });
            assert_eq!(*repo.worktree_removals.lock().unwrap(), [force]);
        }
    }
}

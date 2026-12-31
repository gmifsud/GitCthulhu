//! test_support
//! Shared test fakes for all adapter crates.
//! Add as `[dev-dependencies]` only — never in `[dependencies]`.

use core_domain::{
    Branch, Commit, DiffSource, DiffTexts, DiffWindowLauncher, DiffWindowReceiver, DiffWindowSender, FromWindow, ToWindow, DomainError, FileDisposition, ForceGuard, GitRepository, Hunk, LineCounts, LineEnds, LostStash, Patch,
    PullMode, RemoteBranch, RepoStatus, RepositoryConfig, RepositoryKey, Stash, Tag, Worktree, NewWorktree, WorktreeFault, WorktreeLosses, WorktreeRemoval,
};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};

mod outgoing;
mod outgoing_window;
pub use outgoing::{AskedSides, FakeOutgoingOpener, FakeOutgoingReads};
pub use outgoing_window::{FakeOutgoingWindow, OutgoingInbox};

/// Pre-configured fake that implements [`GitRepository`].
///
/// All methods return clones of the stored `Result` fields, so each call
/// is independent and deterministic.  Construct with [`FakeGitRepository::ok`]
/// for an all-success baseline and override individual fields for error paths.
pub struct FakeGitRepository {
    pub status_result: Result<RepoStatus, DomainError>,
    pub file_history_result: Result<Vec<core_domain::FileCommit>, DomainError>,
    pub reflog_result: Result<Vec<core_domain::ReflogEntry>, DomainError>,
    /// The branch, how many to skip, and how many to read.
    pub reflog_asks: std::sync::Mutex<Vec<(Option<String>, usize, usize)>>,
    /// Every `(path, from)` `file_history` was called with, oldest first.
    pub file_history_asks: std::sync::Mutex<Vec<(String, Option<String>)>>,
    pub log_result: Result<Vec<Commit>, DomainError>,
    /// What `history_roots` answers, in turn; the last answer stays. Empty: it cannot tell.
    pub history_roots_answers: Mutex<Vec<core_domain::HistoryRoots>>,
    pub branches_result: Result<Vec<Branch>, DomainError>,
    pub stashes_result: Result<Vec<Stash>, DomainError>,
    /// What `stashes` returns once `stash_push` has run; `None` leaves the list unchanged.
    pub stashes_after_push: Option<Result<Vec<Stash>, DomainError>>,
    pub stash_pushed: std::sync::atomic::AtomicBool,
    /// How many times `stash_pop` was called.
    pub stash_pop_calls: std::sync::atomic::AtomicUsize,
    pub tags_result: Result<Vec<Tag>, DomainError>,
    pub unpushed_result: Result<Vec<String>, DomainError>,
    pub incoming_result: Result<core_domain::FetchedAhead, DomainError>,
    /// What `include_upstreams_in_history` was last told; `None` when never.
    pub upstreams_in_history: Mutex<Option<bool>>,
    pub line_counts_result: Result<LineCounts, DomainError>,
    pub worktrees_result: Result<Vec<Worktree>, DomainError>,
    pub add_worktree_result: Result<Option<String>, DomainError>,
    /// Every worktree `add_worktree` was asked for.
    pub worktrees_added: Mutex<Vec<NewWorktree>>,
    pub check_worktree_result: Result<Vec<WorktreeFault>, DomainError>,
    pub worktree_losses_result: Result<WorktreeLosses, DomainError>,
    pub remove_worktree_result: Result<WorktreeRemoval, DomainError>,
    /// The `force` of every `remove_worktree`, oldest first.
    pub worktree_removals: Mutex<Vec<bool>>,
    /// Every branch `create_branch` was asked for, with its start point.
    pub branches_created: Mutex<Vec<(String, String)>>,
    /// Every command on a tag or a remote, in words, oldest first.
    pub ref_calls: Mutex<Vec<String>>,
    /// The commands on a tag or a remote that fail, by method name.
    pub ref_failures: Vec<&'static str>,
    /// What `delete_remote_tag` answers: whether the remote had the tag.
    pub remote_has_tag: bool,
    pub remote_branch_deletion: core_domain::RemoteBranchDeletion,
    pub remote_info: core_domain::RemoteInfo,
    pub clean_up_found: core_domain::CleanUpFound,
    /// How many commits `pull_branch` says the branch gained.
    pub pulled: usize,
    pub flow_setup: Option<core_domain::FlowSetup>,
    pub lfs_found: core_domain::LfsFound,
    pub bisect: Option<core_domain::BisectRun>,
    /// What `collect_garbage` says the store holds afterwards.
    pub store_after: core_domain::StoreSize,
    pub branch_deletion: core_domain::BranchDeletion,
    pub tidy_range: core_domain::TidyRange,
    /// Every plan `tidy_commits` was given, oldest first.
    pub tidy_plans: std::sync::Mutex<Vec<core_domain::TidyPlan>>,
    pub checkout_result: Result<(), DomainError>,
    pub create_branch_result: Result<(), DomainError>,
    pub rename_branch_result: Result<(), DomainError>,
    pub delete_branch_result: Result<(), DomainError>,
    pub cherry_pick_result: Result<(), DomainError>,
    pub revert_result: Result<(), DomainError>,
    pub reset_result: Result<(), DomainError>,
    pub merge_result: Result<(), DomainError>,
    pub abort_result: Result<(), DomainError>,
    pub continue_result: Result<(), DomainError>,
    pub resolve_result: Result<(), DomainError>,
    pub merge_tool_result: Result<Option<String>, DomainError>,
    pub run_merge_tool_result: Result<(), DomainError>,
    /// The look each merge tool was started with, in order.
    pub merge_tool_looks: Mutex<Vec<core_domain::MergeToolLook>>,
    pub rebase_result: Result<(), DomainError>,
    pub stage_result: Result<(), DomainError>,
    pub unstage_result: Result<(), DomainError>,
    pub untrack_result: Result<(), DomainError>,
    pub commit_result: Result<(), DomainError>,
    pub amend_result: Result<(), DomainError>,
    /// The undone commit's full message.
    pub undo_commit_result: Result<String, DomainError>,
    /// The full message `commit_message` reads.
    pub commit_message_result: Result<String, DomainError>,
    /// `Ok(true)`: git reported a change.
    pub fetch_result: Result<bool, DomainError>,
    /// Every `prune` `fetch` was called with, oldest first.
    pub fetch_prunes: std::sync::Mutex<Vec<bool>>,
    /// How many times `cancel_remote` was called.
    pub remote_cancels: std::sync::atomic::AtomicUsize,
    pub push_result: Result<(), DomainError>,
    pub pull_result: Result<(), DomainError>,
    /// Every mode `pull` was called with, oldest first.
    pub pull_modes: std::sync::Mutex<Vec<PullMode>>,
    pub remotes_result: Result<Vec<String>, DomainError>,
    /// What `remote_branch` answers, whichever branch it is asked for.
    pub remote_branch_result: Result<Option<RemoteBranch>, DomainError>,
    /// Every `(branch, is_remote)` `remote_branch` was called with, oldest first.
    pub remote_branch_asks: std::sync::Mutex<Vec<(String, bool)>>,
    pub publish_result: Result<(), DomainError>,
    pub set_upstream_result: Result<(), DomainError>,
    /// Every `(branch, upstream)` `set_upstream` was called with, oldest first.
    pub set_upstreams: std::sync::Mutex<Vec<(String, String)>>,
    pub force_push_result: Result<ForceGuard, DomainError>,
    /// Every `expected_upstream` `force_push` was called with, oldest first.
    pub force_push_upstreams: std::sync::Mutex<Vec<String>>,
    pub commit_patch_result: Result<Vec<Patch>, DomainError>,
    pub file_patch_result: Result<Patch, DomainError>,
    pub diff_texts_result: Result<DiffTexts, DomainError>,
    /// How many times `file_patch` was called.
    pub file_patch_calls: std::sync::Mutex<usize>,
    /// What each patch was asked to do about line ends, in order.
    pub line_ends_asked: std::sync::Mutex<Vec<LineEnds>>,
    pub compare_result: Result<Patch, DomainError>,
    pub discard_result: Result<(), DomainError>,
    /// Every `(path, place)` `discard_path` was called with, oldest first.
    pub discards: std::sync::Mutex<Vec<(String, FileDisposition)>>,
    /// Every hunk `stage_hunk` or `discard_hunk` was given, oldest first.
    pub hunk_edits: std::sync::Mutex<Vec<Hunk>>,
    pub stage_hunk_result: Result<(), DomainError>,
    pub discard_hunk_result: Result<(), DomainError>,
    pub stash_push_result: Result<(), DomainError>,
    pub stash_apply_result: Result<(), DomainError>,
    pub stash_pop_result: Result<(), DomainError>,
    pub stash_drop_result: Result<(), DomainError>,
    pub lost_stashes_result: Result<Vec<LostStash>, DomainError>,
    pub apply_stash_commit_result: Result<(), DomainError>,
    /// What `repository_config` says; `set_repository_config` changes it.
    pub config: Mutex<RepositoryConfig>,
    /// Why `set_repository_config` changes nothing.
    pub config_refusal: Mutex<Option<String>>,
}

impl FakeGitRepository {
    /// All methods return `Ok` with empty/no-op payloads.
    pub fn ok() -> Self {
        Self {
            status_result: Ok(RepoStatus {
                staged_files: vec![],
                unstaged_files: vec![],
                untracked_files: vec![],
                tracking: None,
                head_commit_id: None,
                kinds: Default::default(),
                operation: None,
                conflicted_files: vec![],
                rebase: None,
            }),
            reflog_result: Ok(vec![]),
            reflog_asks: std::sync::Mutex::default(),
            file_history_result: Ok(vec![]),
            file_history_asks: Default::default(),
            log_result: Ok(vec![]),
            history_roots_answers: Mutex::default(),
            branches_result: Ok(vec![]),
            stashes_result: Ok(vec![]),
            stashes_after_push: None,
            stash_pushed: Default::default(),
            stash_pop_calls: Default::default(),
            tags_result: Ok(vec![]),
            unpushed_result: Ok(vec![]),
            incoming_result: Ok(core_domain::FetchedAhead::default()),
            upstreams_in_history: Mutex::default(),
            line_counts_result: Ok(LineCounts::default()),
            worktrees_result: Ok(vec![]),
            add_worktree_result: Ok(None),
            worktrees_added: Mutex::default(),
            check_worktree_result: Ok(Vec::new()),
            worktree_losses_result: Ok(WorktreeLosses::default()),
            remove_worktree_result: Ok(WorktreeRemoval::Done),
            worktree_removals: Mutex::default(),
            branches_created: Mutex::default(),
            ref_calls: Mutex::default(),
            ref_failures: Vec::new(),
            remote_has_tag: true,
            remote_branch_deletion: core_domain::RemoteBranchDeletion::default(),
            remote_info: core_domain::RemoteInfo::default(),
            clean_up_found: core_domain::CleanUpFound::default(),
            pulled: 0,
            flow_setup: None,
            lfs_found: core_domain::LfsFound::default(),
            bisect: None,
            store_after: core_domain::StoreSize::default(),
            branch_deletion: core_domain::BranchDeletion::default(),
            tidy_range: Default::default(),
            tidy_plans: Default::default(),
            checkout_result: Ok(()),
            create_branch_result: Ok(()),
            rename_branch_result: Ok(()),
            delete_branch_result: Ok(()),
            cherry_pick_result: Ok(()),
            revert_result: Ok(()),
            reset_result: Ok(()),
            merge_result: Ok(()),
            abort_result: Ok(()),
            continue_result: Ok(()),
            resolve_result: Ok(()),
            merge_tool_result: Ok(None),
            run_merge_tool_result: Ok(()),
            merge_tool_looks: Mutex::new(Vec::new()),
            rebase_result: Ok(()),
            stage_result: Ok(()),
            unstage_result: Ok(()),
            untrack_result: Ok(()),
            commit_result: Ok(()),
            amend_result: Ok(()),
            undo_commit_result: Ok(String::new()),
            commit_message_result: Ok(String::new()),
            fetch_result: Ok(true),
            fetch_prunes: Default::default(),
            remote_cancels: Default::default(),
            push_result: Ok(()),
            pull_result: Ok(()),
            pull_modes: Default::default(),
            remotes_result: Ok(vec![]),
            remote_branch_result: Ok(None),
            remote_branch_asks: Default::default(),
            publish_result: Ok(()),
            set_upstream_result: Ok(()),
            set_upstreams: Default::default(),
            force_push_result: Ok(ForceGuard::LeaseAndIncludes),
            force_push_upstreams: Default::default(),
            commit_patch_result: Ok(vec![]),
            file_patch_calls: Default::default(),
            line_ends_asked: Default::default(),
            diff_texts_result: Ok(DiffTexts::Text { left: Some(String::new()), right: Some(String::new()) }),
            file_patch_result: Ok(Patch {
                path: String::new(),
                hunks: vec![],
                binary: false,
                kind: core_domain::ChangeKind::Modified,
                old_path: None,
            }),
            compare_result: Ok(Patch {
                path: String::new(),
                hunks: vec![],
                binary: false,
                kind: core_domain::ChangeKind::Modified,
                old_path: None,
            }),
            discard_result: Ok(()),
            discards: Default::default(),
            hunk_edits: Default::default(),
            stage_hunk_result: Ok(()),
            discard_hunk_result: Ok(()),
            stash_push_result: Ok(()),
            stash_apply_result: Ok(()),
            stash_pop_result: Ok(()),
            stash_drop_result: Ok(()),
            lost_stashes_result: Ok(vec![]),
            apply_stash_commit_result: Ok(()),
            config: Default::default(),
            config_refusal: Default::default(),
        }
    }
}

impl FakeGitRepository {
    fn ref_call(&self, method: &'static str, given: &[&str]) -> Result<(), DomainError> {
        let words: Vec<&str> = std::iter::once(method).chain(given.iter().copied()).collect();
        self.ref_calls.lock().expect("calls").push(words.join(" ").trim_end().to_string());
        if self.ref_failures.contains(&method) {
            return Err(DomainError::Unknown(format!("{method} refused")));
        }
        Ok(())
    }
}

/// The rows `file_history` hands out, page by page.
struct FakeFileHistory(Vec<core_domain::FileCommit>);

impl core_domain::FileHistoryCursor for FakeFileHistory {
    fn next_page(&mut self, count: usize) -> Result<Vec<core_domain::FileCommit>, DomainError> {
        let taken = count.min(self.0.len());
        Ok(self.0.drain(..taken).collect())
    }
}

impl GitRepository for FakeGitRepository {
    fn status(&self) -> Result<RepoStatus, DomainError> {
        self.status_result.clone()
    }

    fn log(&self, _max_count: Option<usize>) -> Result<Vec<Commit>, DomainError> {
        self.log_result.clone()
    }

    fn history_roots(&self) -> Result<Option<core_domain::HistoryRoots>, DomainError> {
        let mut answers = self.history_roots_answers.lock().expect("unpoisoned");
        Ok(if answers.len() > 1 { Some(answers.remove(0)) } else { answers.first().cloned() })
    }

    fn branches(&self) -> Result<Vec<Branch>, DomainError> {
        self.branches_result.clone()
    }

    fn stashes(&self) -> Result<Vec<Stash>, DomainError> {
        use std::sync::atomic::Ordering;
        match &self.stashes_after_push {
            Some(after) if self.stash_pushed.load(Ordering::SeqCst) => after.clone(),
            _ => self.stashes_result.clone(),
        }
    }

    fn tags(&self) -> Result<Vec<Tag>, DomainError> {
        self.tags_result.clone()
    }

    fn unpushed_commits(&self) -> Result<Vec<String>, DomainError> {
        self.unpushed_result.clone()
    }

    fn include_upstreams_in_history(&self, include: bool) {
        *self.upstreams_in_history.lock().expect("unpoisoned") = Some(include);
    }

    fn incoming_commits(&self) -> Result<core_domain::FetchedAhead, DomainError> {
        self.incoming_result.clone()
    }

    fn line_counts(&self, _untracked: &[String]) -> Result<LineCounts, DomainError> {
        self.line_counts_result.clone()
    }

    fn worktrees(&self) -> Result<Vec<Worktree>, DomainError> {
        self.worktrees_result.clone()
    }

    fn add_worktree(&self, wanted: &NewWorktree) -> Result<Option<String>, DomainError> {
        self.worktrees_added.lock().expect("added").push(wanted.clone());
        self.add_worktree_result.clone()
    }

    fn check_worktree(&self, _wanted: &NewWorktree) -> Result<Vec<WorktreeFault>, DomainError> {
        self.check_worktree_result.clone()
    }

    fn worktree_losses(&self, _path: &str) -> Result<WorktreeLosses, DomainError> {
        self.worktree_losses_result.clone()
    }

    fn remove_worktree_folder(&self, _path: &str) -> Result<(), DomainError> {
        Ok(())
    }

    fn remove_worktree(&self, _path: &str, force: bool) -> Result<WorktreeRemoval, DomainError> {
        self.worktree_removals.lock().expect("removals").push(force);
        self.remove_worktree_result.clone()
    }

    fn checkout_branch(&self, _branch_name: &str) -> Result<(), DomainError> {
        self.checkout_result.clone()
    }

    fn checkout_detached(&self, _commit_id: &str) -> Result<(), DomainError> {
        self.checkout_result.clone()
    }

    fn create_branch(&self, name: &str, start_point: &str, _follow: bool) -> Result<(), DomainError> {
        self.branches_created.lock().expect("branches").push((name.to_string(), start_point.to_string()));
        self.create_branch_result.clone()
    }

    fn rename_branch(&self, _from: &str, _to: &str) -> Result<(), DomainError> {
        self.rename_branch_result.clone()
    }

    fn delete_branch(&self, _name: &str) -> Result<(), DomainError> {
        self.delete_branch_result.clone()
    }

    fn branch_deletion(&self, _name: &str) -> Result<core_domain::BranchDeletion, DomainError> {
        Ok(self.branch_deletion.clone())
    }

    fn remove_branch(&self, name: &str, expected_tip: &str) -> Result<core_domain::BranchRemoval, DomainError> {
        self.ref_call("remove_branch", &[name, expected_tip]).map(|()| core_domain::BranchRemoval::Removed)
    }

    fn commits_to_tidy(&self, _from: &str) -> Result<core_domain::TidyRange, DomainError> {
        Ok(self.tidy_range.clone())
    }

    fn tidy_commits(&self, plan: &core_domain::TidyPlan) -> Result<core_domain::TidyOutcome, DomainError> {
        self.tidy_plans.lock().expect("unpoisoned").push(plan.clone());
        Ok(core_domain::TidyOutcome::Rewritten)
    }

    fn undo_tidy(&self, commit_id: &str, expected_head: &str) -> Result<(), DomainError> {
        self.ref_call("undo_tidy", &[commit_id, expected_head])
    }

    fn create_tag(&self, name: &str, commit_id: &str, message: &str) -> Result<(), DomainError> {
        self.ref_call("create_tag", &[name, commit_id, message])
    }

    fn delete_tag(&self, name: &str) -> Result<(), DomainError> {
        self.ref_call("delete_tag", &[name])
    }

    fn push_tag(&self, remote: &str, name: &str) -> Result<(), DomainError> {
        self.ref_call("push_tag", &[remote, name])
    }

    fn delete_remote_tag(&self, remote: &str, name: &str) -> Result<bool, DomainError> {
        self.ref_call("delete_remote_tag", &[remote, name]).map(|()| self.remote_has_tag)
    }

    fn remote_branch_deletion(&self, _name: &str) -> Result<core_domain::RemoteBranchDeletion, DomainError> {
        Ok(self.remote_branch_deletion.clone())
    }

    fn delete_remote_branch(&self, remote: &str, branch: &str, expected_tip: &str) -> Result<(), DomainError> {
        self.ref_call("delete_remote_branch", &[remote, branch, expected_tip])
    }

    fn remote_info(&self, _name: &str) -> Result<core_domain::RemoteInfo, DomainError> {
        Ok(self.remote_info.clone())
    }

    fn add_remote(&self, name: &str, address: &str) -> Result<(), DomainError> {
        self.ref_call("add_remote", &[name, address])
    }

    fn edit_remote(&self, name: &str, new_name: &str, address: Option<&str>) -> Result<(), DomainError> {
        self.ref_call("edit_remote", &[name, new_name, address.unwrap_or("(same address)")])
    }

    fn remove_remote(&self, name: &str) -> Result<(), DomainError> {
        self.ref_call("remove_remote", &[name])
    }

    fn fetch_remote(&self, name: &str, prune: bool) -> Result<(), DomainError> {
        self.ref_call("fetch_remote", &[name, if prune { "prune" } else { "" }])
    }

    fn fetch_all(&self, prune: bool) -> Result<(), DomainError> {
        self.ref_call("fetch_all", &[if prune { "prune" } else { "" }])
    }

    fn fetch_branch(&self, branch: &str) -> Result<(), DomainError> {
        self.ref_call("fetch_branch", &[branch])
    }

    fn pull_branch(&self, branch: &str) -> Result<usize, DomainError> {
        self.ref_call("pull_branch", &[branch]).map(|()| self.pulled)
    }

    fn clean_up_found(&self) -> Result<core_domain::CleanUpFound, DomainError> {
        Ok(self.clean_up_found.clone())
    }

    fn collect_garbage(&self) -> Result<core_domain::StoreSize, DomainError> {
        self.ref_call("collect_garbage", &[]).map(|()| self.store_after)
    }

    fn drop_stale_branches(&self, stale: &[core_domain::StaleBranch]) -> Result<(), DomainError> {
        let names: Vec<&str> = stale.iter().map(|branch| branch.name.as_str()).collect();
        self.ref_call("drop_stale_branches", &names)
    }

    fn flow_setup(&self) -> Result<Option<core_domain::FlowSetup>, DomainError> {
        Ok(self.flow_setup.clone())
    }

    fn lfs_found(&self) -> Result<core_domain::LfsFound, DomainError> {
        Ok(self.lfs_found.clone())
    }

    fn lfs_set_up(&self) -> Result<(), DomainError> {
        self.ref_call("lfs_set_up", &[])
    }

    fn lfs_track(&self, pattern: &str) -> Result<(), DomainError> {
        self.ref_call("lfs_track", &[pattern])
    }

    fn lfs_untrack(&self, pattern: &str) -> Result<(), DomainError> {
        self.ref_call("lfs_untrack", &[pattern])
    }

    fn lfs_download(&self) -> Result<(), DomainError> {
        self.ref_call("lfs_download", &[])
    }

    fn bisect_state(&self) -> Result<Option<core_domain::BisectRun>, DomainError> {
        Ok(self.bisect.clone())
    }

    fn bisect_start(&self, bad: &str, good: &str) -> Result<(), DomainError> {
        self.ref_call("bisect_start", &[bad, good])
    }

    fn bisect_mark(&self, mark: core_domain::BisectMark) -> Result<(), DomainError> {
        self.ref_call("bisect_mark", &[mark.label()])
    }

    fn bisect_stop(&self) -> Result<String, DomainError> {
        self.ref_call("bisect_stop", &[]).map(|()| ".git/gitcthulhu-bisect.log".to_string())
    }

    fn set_up_flow(&self, setup: &core_domain::FlowSetup) -> Result<(), DomainError> {
        self.ref_call("set_up_flow", &[&setup.main, &setup.develop, &setup.feature, &setup.release, &setup.hotfix, &setup.tag])
    }

    fn cherry_pick(&self, _commit_id: &str) -> Result<(), DomainError> {
        self.cherry_pick_result.clone()
    }

    fn revert(&self, _commit_id: &str) -> Result<(), DomainError> {
        self.revert_result.clone()
    }

    fn reset(&self, _commit_id: &str, _mode: core_domain::ResetMode) -> Result<(), DomainError> {
        self.reset_result.clone()
    }

    fn merge_branch(&self, _name: &str, _no_ff: bool) -> Result<(), DomainError> {
        self.merge_result.clone()
    }

    fn rebase_onto(&self, _name: &str) -> Result<(), DomainError> {
        self.rebase_result.clone()
    }

    fn stage_paths(&self, _paths: &[String]) -> Result<(), DomainError> {
        self.stage_result.clone()
    }

    fn unstage_paths(&self, _paths: &[String]) -> Result<(), DomainError> {
        self.unstage_result.clone()
    }

    fn untrack_paths(&self, _paths: &[String]) -> Result<(), DomainError> {
        self.untrack_result.clone()
    }

    fn commit(&self, _message: &str) -> Result<(), DomainError> {
        self.commit_result.clone()
    }

    fn amend(&self, _message: &str, _expected_head: &str) -> Result<(), DomainError> {
        self.amend_result.clone()
    }

    fn undo_commit(&self, _expected_head: &str) -> Result<String, DomainError> {
        self.undo_commit_result.clone()
    }

    fn commit_message(&self, _commit_id: &str) -> Result<String, DomainError> {
        self.commit_message_result.clone()
    }

    fn fetch(&self, prune: bool, _limit: Option<std::time::Duration>) -> Result<bool, DomainError> {
        self.fetch_prunes.lock().expect("unpoisoned").push(prune);
        self.fetch_result.clone()
    }

    fn cancel_remote(&self) {
        self.remote_cancels.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn push(&self) -> Result<(), DomainError> {
        self.push_result.clone()
    }

    fn pull(&self, mode: PullMode) -> Result<(), DomainError> {
        self.pull_modes.lock().expect("unpoisoned").push(mode);
        self.pull_result.clone()
    }

    fn remotes(&self) -> Result<Vec<String>, DomainError> {
        self.remotes_result.clone()
    }

    fn remote_branch(&self, branch: &str, is_remote: bool) -> Result<Option<RemoteBranch>, DomainError> {
        self.remote_branch_asks.lock().expect("unpoisoned").push((branch.to_string(), is_remote));
        self.remote_branch_result.clone()
    }

    fn publish(&self, _remote: &str) -> Result<(), DomainError> {
        self.publish_result.clone()
    }

    fn publish_as(&self, branch: &str, remote: &str, name: &str) -> Result<(), DomainError> {
        self.ref_call("publish_as", &[branch, remote, name])
    }

    fn unset_upstream(&self, branch: &str) -> Result<(), DomainError> {
        self.ref_call("unset_upstream", &[branch])
    }

    fn repository_config(&self) -> Result<RepositoryConfig, DomainError> {
        Ok(self.config.lock().expect("unpoisoned").clone())
    }

    fn set_repository_config(&self, key: RepositoryKey, value: Option<&str>) -> Result<(), DomainError> {
        if let Some(why) = self.config_refusal.lock().expect("unpoisoned").clone() {
            return Err(DomainError::Unknown(why));
        }
        self.config.lock().expect("unpoisoned")[key].own = value.map(str::to_string);
        Ok(())
    }

    fn set_upstream(&self, branch: &str, upstream: &str) -> Result<(), DomainError> {
        self.set_upstreams
            .lock()
            .expect("unpoisoned")
            .push((branch.to_string(), upstream.to_string()));
        self.set_upstream_result.clone()
    }

    fn force_push(&self, expected_upstream: &str) -> Result<ForceGuard, DomainError> {
        self.force_push_upstreams
            .lock()
            .expect("unpoisoned")
            .push(expected_upstream.to_string());
        self.force_push_result.clone()
    }

    fn reflog(&self, branch: Option<&str>, skip: usize, count: usize) -> Result<Vec<core_domain::ReflogEntry>, DomainError> {
        self.reflog_asks.lock().expect("unpoisoned").push((branch.map(str::to_string), skip, count));
        self.reflog_result.clone()
    }

    fn file_history(&self, path: &str, from: Option<&str>) -> Result<Box<dyn core_domain::FileHistoryCursor>, DomainError> {
        self.file_history_asks.lock().expect("unpoisoned").push((path.to_string(), from.map(str::to_string)));
        self.file_history_result.clone().map(|rows| Box::new(FakeFileHistory(rows)) as Box<dyn core_domain::FileHistoryCursor>)
    }

    fn commit_patch_as(&self, _commit_id: &str, line_ends: LineEnds) -> Result<Vec<Patch>, DomainError> {
        self.line_ends_asked.lock().expect("unpoisoned").push(line_ends);
        self.commit_patch_result.clone()
    }

    fn diff_texts(&self, _source: &DiffSource) -> Result<DiffTexts, DomainError> {
        self.diff_texts_result.clone()
    }

    fn file_patch_as(&self, _path: &str, _place: FileDisposition, line_ends: LineEnds) -> Result<Patch, DomainError> {
        self.line_ends_asked.lock().expect("unpoisoned").push(line_ends);
        *self.file_patch_calls.lock().expect("unpoisoned") += 1;
        self.file_patch_result.clone()
    }

    fn discard_path(&self, path: &str, place: FileDisposition) -> Result<(), DomainError> {
        self.discards.lock().expect("discards").push((path.to_string(), place));
        self.discard_result.clone()
    }

    fn stage_hunk(&self, _path: &str, hunk: &Hunk) -> Result<(), DomainError> {
        self.hunk_edits.lock().expect("hunk edits").push(hunk.clone());
        self.stage_hunk_result.clone()
    }

    fn discard_hunk(
        &self,
        _path: &str,
        hunk: &Hunk,
        _place: FileDisposition,
    ) -> Result<(), DomainError> {
        self.hunk_edits.lock().expect("hunk edits").push(hunk.clone());
        self.discard_hunk_result.clone()
    }

    fn stash_push(&self, _message: &str, _include_untracked: bool) -> Result<(), DomainError> {
        self.stash_pushed.store(true, std::sync::atomic::Ordering::SeqCst);
        self.stash_push_result.clone()
    }

    fn stash_push_paths(&self, _message: &str, _paths: &[String]) -> Result<(), DomainError> {
        self.stash_push_result.clone()
    }

    fn append_gitignore(&self, _patterns: &[String]) -> Result<(), DomainError> {
        Ok(())
    }

    fn stash_apply(&self, _commit_id: &str) -> Result<(), DomainError> {
        self.stash_apply_result.clone()
    }

    fn stash_pop(&self, _commit_id: &str) -> Result<(), DomainError> {
        self.stash_pop_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.stash_pop_result.clone()
    }

    fn stash_drop(&self, _commit_id: &str) -> Result<(), DomainError> {
        self.stash_drop_result.clone()
    }

    fn lost_stashes(&self) -> Result<Vec<LostStash>, DomainError> {
        self.lost_stashes_result.clone()
    }

    fn apply_stash_commit(&self, _commit_id: &str) -> Result<(), DomainError> {
        self.apply_stash_commit_result.clone()
    }

    fn abort_operation(&self, _operation: core_domain::RepoOperation) -> Result<(), DomainError> {
        self.abort_result.clone()
    }

    fn continue_operation(&self, _operation: core_domain::RepoOperation) -> Result<(), DomainError> {
        self.continue_result.clone()
    }

    fn resolve_conflict(&self, _path: &str, _side: core_domain::ConflictSide) -> Result<(), DomainError> {
        self.resolve_result.clone()
    }

    fn merge_tool(&self) -> Result<Option<String>, DomainError> {
        self.merge_tool_result.clone()
    }

    fn run_merge_tool(&self, _path: &str, _tool: &str, look: &core_domain::MergeToolLook) -> Result<(), DomainError> {
        self.merge_tool_looks.lock().expect("unpoisoned").push(look.clone());
        self.run_merge_tool_result.clone()
    }

    fn compare_file_as(&self, path: &str, _left: &str, _right: Option<&str>, line_ends: LineEnds) -> Result<Patch, DomainError> {
        self.line_ends_asked.lock().expect("unpoisoned").push(line_ends);
        self.compare_result.clone().map(|mut patch| {
            patch.path = path.to_string();
            patch
        })
    }

    fn compared_text(&self, _path: &str, _right: Option<&str>) -> Result<String, DomainError> {
        match self.diff_texts_result.clone()? {
            DiffTexts::Text { right, .. } => Ok(right.unwrap_or_default()),
            other => Err(DomainError::Unknown(format!("no text: {other:?}"))),
        }
    }
}

/// What the fake window will say next: a message, an error, or `None` for the window closing.
pub type Inbox = Arc<Mutex<VecDeque<Option<Result<FromWindow, DomainError>>>>>;

/// A diff window that lives in memory. `launch` hands back a sender that records into
/// `sent` and a receiver that pops `inbox`, blocking while it is empty until [`Self::push`].
pub struct FakeDiffWindow {
    pub found: bool,
    pub sent: Arc<Mutex<Vec<ToWindow>>>,
    pub inbox: Inbox,
    pub launch_result: Result<(), DomainError>,
    wake: Arc<Condvar>,
}

impl FakeDiffWindow {
    pub fn new(found: bool) -> Self {
        Self {
            found,
            sent: Default::default(),
            inbox: Default::default(),
            launch_result: Ok(()),
            wake: Default::default(),
        }
    }

    /// Queue what the window "sends" next (`None` ends the stream) and wake the receiver.
    pub fn push(&self, item: Option<Result<FromWindow, DomainError>>) {
        self.inbox.lock().expect("unpoisoned").push_back(item);
        self.wake.notify_all();
    }
}

impl DiffWindowLauncher for FakeDiffWindow {
    fn found(&self) -> bool {
        self.found
    }

    fn launch(&self) -> Result<(Box<dyn DiffWindowSender>, Box<dyn DiffWindowReceiver>), DomainError> {
        self.launch_result.clone()?;
        Ok((
            Box::new(FakeDiffWindowSender { sent: Arc::clone(&self.sent) }),
            Box::new(FakeDiffWindowReceiver { inbox: Arc::clone(&self.inbox), wake: Arc::clone(&self.wake) }),
        ))
    }
}

/// Hosts that only write down what they were asked to make and to open.
pub struct FakeHosts {
    pub created: Mutex<Vec<String>>,
    pub opened: Mutex<Vec<String>>,
    pub result: Result<core_domain::Creation, DomainError>,
}

impl FakeHosts {
    pub fn new(result: Result<core_domain::Creation, DomainError>) -> Self {
        Self { created: Default::default(), opened: Default::default(), result }
    }
}

impl core_domain::RepositoryHosts for FakeHosts {
    fn create(&self, hosted: &core_domain::Hosted, visibility: core_domain::Visibility) -> Result<core_domain::Creation, DomainError> {
        let made = format!("{} {}/{} {}", hosted.host.label(), hosted.owner, hosted.name, visibility.label());
        self.created.lock().expect("unpoisoned").push(made);
        self.result.clone()
    }

    fn open_page(&self, page: &str) -> Result<(), DomainError> {
        self.opened.lock().expect("unpoisoned").push(page.to_string());
        Ok(())
    }
}

/// An editor that only writes down what it was asked to open: (command, file, line).
pub struct FakeEditor {
    pub opened: Mutex<Vec<(String, std::path::PathBuf, u32)>>,
    pub result: Result<(), DomainError>,
}

impl FakeEditor {
    pub fn new(result: Result<(), DomainError>) -> Self {
        Self { opened: Default::default(), result }
    }
}

impl core_domain::EditorLauncher for FakeEditor {
    fn open(&self, command: &str, file: &std::path::Path, line: u32) -> Result<(), DomainError> {
        self.opened.lock().expect("unpoisoned").push((command.to_string(), file.to_path_buf(), line));
        self.result.clone()
    }
}

struct FakeDiffWindowSender {
    sent: Arc<Mutex<Vec<ToWindow>>>,
}

impl DiffWindowSender for FakeDiffWindowSender {
    fn send(&mut self, message: &ToWindow) -> Result<(), DomainError> {
        self.sent.lock().expect("unpoisoned").push(message.clone());
        Ok(())
    }
}

struct FakeDiffWindowReceiver {
    inbox: Inbox,
    wake: Arc<Condvar>,
}

impl DiffWindowReceiver for FakeDiffWindowReceiver {
    fn receive(&mut self) -> Option<Result<FromWindow, DomainError>> {
        let mut inbox = self.inbox.lock().expect("unpoisoned");
        loop {
            if let Some(item) = inbox.pop_front() {
                return item;
            }
            inbox = self.wake.wait(inbox).expect("unpoisoned");
        }
    }
}

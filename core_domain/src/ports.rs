use super::{BisectMark, BisectRun, CleanUpFound, FlowSetup, LfsFound, MergePreview, MergeToolLook, StaleBranch, StoreSize, TidyOutcome, TidyPlan, TidyRange,
    ActivityRecord, AppSettings, Blame, Branch, BranchDeletion, BranchRemoval, Commit, ConflictSide, DagNode, DomainError, FileDisposition, ForceGuard, FileHistoryCursor, HistoryRoots, Hunk, DiffSource, DiffTexts, LineCounts, LineEnds, LostStash, Patch,
    PullMode, ReflogEntry, RepositoryConfig, RepositoryKey, RemoteBranch, RemoteBranchDeletion, RemoteInfo, RepoOperation, RepoStatus, ResetMode, Stash, Tag, Worktree,
    MissingWorktree, NewWorktree, WorktreeChoices, WorktreeFault, WorktreeLosses, WorktreeRemoval,
};

/// Older commits one page at a time, from a walk that continues where the last page ended.
/// Made by [`GitRepository::log_cursor`]. A page shorter than asked means the history has
/// ended; every page after that is empty.
pub trait LogCursor: Send {
    fn next_page(&mut self, count: usize) -> Result<Vec<Commit>, DomainError>;
}

/// The whole remaining log, served in pages. What [`GitRepository::log_cursor`] gives when an
/// adapter has no walk to keep open.
struct ListCursor {
    rest: std::collections::VecDeque<Commit>,
}

impl LogCursor for ListCursor {
    fn next_page(&mut self, count: usize) -> Result<Vec<Commit>, DomainError> {
        let taken = count.min(self.rest.len());
        Ok(self.rest.drain(..taken).collect())
    }
}

/// The GitRepository port.
/// Adapters such as `git_adapter` implement this trait.
pub trait GitRepository {
    fn status(&self) -> Result<RepoStatus, DomainError>;
    /// [`Self::status`] with [`RepoStatus::tracking`] left `None`, for a worktree shown
    /// read-only, where ahead/behind is never shown. Adapters that read tracking through
    /// extra processes skip them here; the default reads the full status.
    fn status_without_tracking(&self) -> Result<RepoStatus, DomainError> {
        self.status().map(|status| RepoStatus { tracking: None, ..status })
    }
    fn log(&self, max_count: Option<usize>) -> Result<Vec<Commit>, DomainError>;
    /// What [`Self::log`] would read from now, so that a refresh can leave the history as it is
    /// when nothing in it changed. `None` when the adapter cannot tell.
    fn history_roots(&self) -> Result<Option<HistoryRoots>, DomainError> {
        Ok(None)
    }
    /// The same history as [`Self::log`], newest first, without the commits in
    /// `already_loaded`, read in pages that continue one walk: nothing is read twice.
    /// Adapters that cannot keep a walk open read the log once and page through that.
    fn log_cursor(&self, already_loaded: Vec<String>) -> Result<Box<dyn LogCursor>, DomainError> {
        let loaded: std::collections::HashSet<String> = already_loaded.into_iter().collect();
        let rest = self
            .log(None)?
            .into_iter()
            .filter(|commit| !loaded.contains(&commit.id))
            .collect();
        Ok(Box::new(ListCursor { rest }))
    }
    /// The commits that changed `path`, through its renames, reachable from the commit `from`, or
    /// from `HEAD`. Merges are left out. Empty when no commit changed it.
    fn file_history(&self, _path: &str, _from: Option<&str>) -> Result<Box<dyn FileHistoryCursor>, DomainError> {
        Err(DomainError::Unknown("this repository cannot list a file's history".to_string()))
    }
    /// Where the local branch `branch`, or this checkout, has pointed to: newest first, `count`
    /// moves after the first `skip`. Fewer than asked means that these are the last.
    fn reflog(&self, _branch: Option<&str>, _skip: usize, _count: usize) -> Result<Vec<ReflogEntry>, DomainError> {
        Err(DomainError::Unknown("this repository keeps no reflog".to_string()))
    }
    /// Who last changed each line of `path`: as the commit `at` has it, or as it is on disk.
    /// Refused, with the reason, for what has no lines to show: a binary file, a link, one over
    /// the size a diff is read at, one that is not there.
    fn blame(&self, _path: &str, _at: Option<&str>) -> Result<Blame, DomainError> {
        Err(DomainError::Unknown("this repository cannot blame a file".to_string()))
    }
    fn branches(&self) -> Result<Vec<Branch>, DomainError>;
    /// Tags that peel to a commit, sorted by name. The section is empty when there are none.
    fn tags(&self) -> Result<Vec<Tag>, DomainError>;
    /// `git stash list`, in the order git prints it. `stash@{0}` is the newest.
    fn stashes(&self) -> Result<Vec<Stash>, DomainError>;
    /// Ids of commits reachable from HEAD that no remote-tracking branch contains, newest first,
    /// at most 1000. Empty when there are no remotes or HEAD is unborn.
    fn unpushed_commits(&self) -> Result<Vec<String>, DomainError> {
        Err(DomainError::Unknown("this repository cannot list unpushed commits".to_string()))
    }
    /// Whether the history ([`Self::log`], [`Self::log_cursor`], [`Self::history_roots`]) also
    /// starts from the upstream of every local branch, so that it holds what was fetched and is
    /// in no local branch. Off until told otherwise; adapters without upstreams ignore it.
    fn include_upstreams_in_history(&self, _include: bool) {}
    /// The commits in that history that are on a local branch's upstream and on no local
    /// branch or `HEAD` (fetched, and not pulled), with the tip of each local branch's
    /// upstream. Empty while the history leaves the upstreams out.
    fn incoming_commits(&self) -> Result<crate::FetchedAhead, DomainError> {
        Ok(Default::default())
    }
    /// Added and removed lines for each staged, unstaged and untracked file. `untracked` is the
    /// untracked list the caller already read from `status`, so the worktree is not walked again.
    fn line_counts(&self, _untracked: &[String]) -> Result<LineCounts, DomainError> {
        Err(DomainError::Unknown("this repository cannot count changed lines".to_string()))
    }
    /// `git worktree list --porcelain`. The first row is the main worktree; those whose folder is
    /// missing are left out (see [`Self::missing_worktrees`]).
    fn worktrees(&self) -> Result<Vec<Worktree>, DomainError>;
    /// The worktrees git has a record of and whose folder is missing.
    fn missing_worktrees(&self) -> Result<Vec<MissingWorktree>, DomainError> {
        Ok(Vec::new())
    }
    /// What a new worktree is chosen from.
    fn worktree_choices(&self) -> Result<WorktreeChoices, DomainError> {
        Ok(WorktreeChoices {
            branches: self.branches()?,
            worktrees: self.worktrees()?,
            missing: self.missing_worktrees()?,
            default_start: None,
        })
    }
    /// Everything in the way of `wanted`; empty when git can make it. Changes nothing.
    fn check_worktree(&self, _wanted: &NewWorktree) -> Result<Vec<WorktreeFault>, DomainError> {
        Ok(Vec::new())
    }
    /// `git worktree add`, once [`Self::check_worktree`] finds nothing. A failure takes back the
    /// branch it made, never a folder, and says what is left. `Ok(Some(_))` when the worktree is
    /// there and only the repository's own hook failed afterwards.
    fn add_worktree(&self, wanted: &NewWorktree) -> Result<Option<String>, DomainError>;
    /// Make a missing worktree again, in the same folder and on the same branch or commit.
    fn restore_worktree(&self, _path: &str) -> Result<(), DomainError> {
        Err(DomainError::Unknown("this repository cannot make a worktree again".to_string()))
    }
    /// Forget a missing worktree, which frees its branch. Refused when its folder is back, or
    /// when it is all that holds some commits.
    fn clear_worktree_record(&self, _path: &str) -> Result<(), DomainError> {
        Err(DomainError::Unknown("this repository cannot clear a worktree's record".to_string()))
    }
    /// `git worktree unlock`.
    fn unlock_worktree(&self, _path: &str) -> Result<(), DomainError> {
        Err(DomainError::Unknown("this repository cannot unlock a worktree".to_string()))
    }
    /// What removing the worktree at `path` would delete for good. Nothing when its folder is gone.
    fn worktree_losses(&self, _path: &str) -> Result<WorktreeLosses, DomainError> {
        Err(DomainError::Unknown("this repository cannot list what a worktree holds".to_string()))
    }
    /// `git worktree remove`. `force` also removes a worktree with uncommitted changes; git refuses
    /// the main one. It deletes ignored files and loose commits without asking: read
    /// `worktree_losses` first.
    fn remove_worktree(&self, path: &str, force: bool) -> Result<WorktreeRemoval, DomainError>;
    /// Delete the folder a removal left behind (`WorktreeRemoval::FolderLeft`). Refuses a folder
    /// that git still uses, or that holds one.
    fn remove_worktree_folder(&self, _path: &str) -> Result<(), DomainError> {
        Err(DomainError::Unknown("this repository cannot delete a worktree's folder".to_string()))
    }
    fn checkout_branch(&self, branch_name: &str) -> Result<(), DomainError>;
    /// `git checkout --detach <commit_id>`. Refuses empty or option-like ids.
    fn checkout_detached(&self, commit_id: &str) -> Result<(), DomainError>;
    /// `git branch -- <name> <start_point>`. Does not check the new branch out. It follows a
    /// remote `start_point` when `follow` is set and `name` is that branch's own.
    fn create_branch(&self, name: &str, start_point: &str, follow: bool) -> Result<(), DomainError>;
    /// `git branch -m -- <from> <to>`. Renaming the current branch moves HEAD with it.
    fn rename_branch(&self, from: &str, to: &str) -> Result<(), DomainError>;
    /// `git branch -d -- <name>`. Refuses the current branch and a branch that is not merged.
    fn delete_branch(&self, name: &str) -> Result<(), DomainError>;
    /// What deleting the local branch `name` would do, whatever it is merged into.
    fn branch_deletion(&self, name: &str) -> Result<BranchDeletion, DomainError> {
        let _ = name;
        Err(DomainError::Unknown("this repository cannot look up a branch".to_string()))
    }
    /// `git branch -D -- <name>`, merged or not, as long as it is still at `expected_tip`.
    /// Refuses a branch that a worktree is on.
    fn remove_branch(&self, name: &str, expected_tip: &str) -> Result<BranchRemoval, DomainError> {
        let _ = (name, expected_tip);
        Err(DomainError::Unknown("this repository cannot delete a branch".to_string()))
    }
    /// The commits from HEAD down to `from`, to be changed. Refused when `from` is not under HEAD
    /// or a merge is among them.
    fn commits_to_tidy(&self, _from: &str) -> Result<TidyRange, DomainError> {
        Err(DomainError::Unknown("this repository cannot change its commits".to_string()))
    }
    /// Make the newest commits into what `plan` says, by `git rebase -i`. A conflict is an error
    /// that leaves the rebase in progress; [`Self::status`] tells.
    fn tidy_commits(&self, _plan: &TidyPlan) -> Result<TidyOutcome, DomainError> {
        Err(DomainError::Unknown("this repository cannot change its commits".to_string()))
    }
    /// `git reset --keep <commit_id>`, once HEAD is `expected_head`: the branch goes back, and
    /// uncommitted changes stay. Refused when they are in the way.
    fn undo_tidy(&self, _commit_id: &str, _expected_head: &str) -> Result<(), DomainError> {
        Err(DomainError::Unknown("this repository cannot change its commits".to_string()))
    }
    /// `git tag <name> <commit>`; annotated when `message` is not blank. Refuses a name that is
    /// taken: a tag is never moved. `commit_id` is a hex object id.
    fn create_tag(&self, name: &str, commit_id: &str, message: &str) -> Result<(), DomainError> {
        let _ = (name, commit_id, message);
        Err(DomainError::Unknown("this repository cannot make a tag".to_string()))
    }
    /// `git tag -d <name>`, here only.
    fn delete_tag(&self, _name: &str) -> Result<(), DomainError> {
        Err(DomainError::Unknown("this repository cannot delete a tag".to_string()))
    }
    /// Send one tag to `remote`. Refused when the remote has another tag of that name.
    fn push_tag(&self, remote: &str, name: &str) -> Result<(), DomainError> {
        let _ = (remote, name);
        Err(DomainError::Unknown("this repository cannot push a tag".to_string()))
    }
    /// Delete a tag on `remote`, leaving the one here. `Ok(false)` when the remote has none.
    fn delete_remote_tag(&self, remote: &str, name: &str) -> Result<bool, DomainError> {
        let _ = (remote, name);
        Err(DomainError::Unknown("this repository cannot delete a tag on a remote".to_string()))
    }
    /// `git cherry-pick -- <commit>`. `commit` is a hex object id.
    fn cherry_pick(&self, commit_id: &str) -> Result<(), DomainError>;
    /// `git revert --no-edit -- <commit>`: a new commit undoes `commit` on the current branch.
    /// `commit` is a hex object id. A conflict leaves the revert in progress
    /// ([`RepoStatus::operation`]) and returns git's message.
    fn revert(&self, _commit_id: &str) -> Result<(), DomainError> {
        Err(DomainError::Unknown("this repository cannot revert a commit".to_string()))
    }
    /// `git reset --soft`, `--mixed`, or `--hard` to a hex object id.
    fn reset(&self, commit_id: &str, mode: ResetMode) -> Result<(), DomainError>;
    /// `git merge [--no-ff] -- <name>`. With `no_ff` a merge commit is recorded even when a
    /// fast-forward is possible. A conflict leaves the merge in progress
    /// ([`RepoStatus::operation`]) and returns git's message.
    fn merge_branch(&self, name: &str, no_ff: bool) -> Result<(), DomainError>;
    /// `git rebase <name>`. Replays the current branch onto that tip.
    fn rebase_onto(&self, name: &str) -> Result<(), DomainError>;
    fn stage_paths(&self, paths: &[String]) -> Result<(), DomainError>;
    fn unstage_paths(&self, paths: &[String]) -> Result<(), DomainError>;
    /// `git rm --cached -r -- <paths>`: stop tracking, keep the files on disk. The next commit
    /// records the removal and the files show as unversioned. Git refuses a path whose staged
    /// content differs from both HEAD and the file, so no staged work is lost.
    fn untrack_paths(&self, paths: &[String]) -> Result<(), DomainError>;
    fn commit(&self, message: &str) -> Result<(), DomainError>;
    /// `git commit --amend -m <message>`: replace the HEAD commit with one that has this
    /// message and the staged changes. Refused with [`DomainError::HeadMoved`], changing
    /// nothing, when HEAD is not `expected_head`.
    fn amend(&self, message: &str, expected_head: &str) -> Result<(), DomainError> {
        let _ = (message, expected_head);
        Err(DomainError::Unknown("this repository cannot amend a commit".to_string()))
    }
    /// Take the HEAD commit off the branch and keep its changes staged:
    /// `git update-ref HEAD <parent> <expected_head>`, a compare-and-swap that moves the branch
    /// only if HEAD is still `expected_head`, and leaves the index and the worktree as they are.
    /// Returns the undone commit's full message. Changes nothing and refuses:
    /// - with [`DomainError::HeadMoved`] when HEAD is not `expected_head`;
    /// - while a merge, rebase, cherry-pick or revert is in progress
    ///   ("Finish or abort the <noun> first.") or the index has unmerged entries;
    /// - for a commit with no parent, and for a merge commit.
    fn undo_commit(&self, expected_head: &str) -> Result<String, DomainError> {
        let _ = expected_head;
        Err(DomainError::Unknown("this repository cannot undo a commit".to_string()))
    }
    /// The full message of one commit (summary, blank line, body), without the trailing
    /// newline. `commit_id` is a hex object id.
    fn commit_message(&self, commit_id: &str) -> Result<String, DomainError> {
        let _ = commit_id;
        Err(DomainError::Unknown("this repository cannot read a commit message".to_string()))
    }
    /// `git fetch [--prune]` of the default remote, using the repository's own credential
    /// helper and SSH config. Returns true when git reported anything (a ref it updated or
    /// pruned, or a warning), false when the fetch found nothing new, so an automatic fetch
    /// can skip the reload.
    /// `limit` is how long it may take when nobody is watching; `None` waits until it ends or
    /// [`Self::cancel_remote`] is called.
    fn fetch(&self, prune: bool, limit: Option<std::time::Duration>) -> Result<bool, DomainError>;
    /// Stop the fetch, pull or push that is talking to a server now. That call then fails, saying
    /// it was cancelled. Nothing happens when none is.
    fn cancel_remote(&self) {}
    /// `git push` of the current branch to its upstream, with no refspec.
    fn push(&self) -> Result<(), DomainError>;
    /// Push to `expected_upstream`, the branch the current one follows, whatever its name.
    fn push_to_upstream(&self, _expected_upstream: &str) -> Result<(), DomainError> {
        Err(DomainError::Unknown("pushing to another name is not supported".to_string()))
    }
    /// The remotes' names, as `git remote` lists them. Empty when there are none.
    fn remotes(&self) -> Result<Vec<String>, DomainError> {
        Err(DomainError::Unknown("this repository cannot list remotes".to_string()))
    }
    /// When anything was last fetched into this repository, from any of its worktrees, in
    /// seconds since 1970. `None` when nothing has been yet. The network is not asked.
    fn last_fetch(&self) -> Result<Option<i64>, DomainError> {
        Ok(None)
    }
    /// The remote branch that `branch` stands for, read from the configuration and the refs of the
    /// last fetch; the network is not asked. `None` when there is none. With `is_remote`, `branch`
    /// is a remote-tracking name such as `origin/feature/x`, which stands for itself. A local
    /// branch stands for the branch of its own name on the remote it tracks, else on `origin`,
    /// else on the only remote that has one; failing those, for the branch it tracks. Its own name
    /// comes first because a branch started from `origin/main` may still track `origin/main` after
    /// it is pushed.
    fn remote_branch(&self, branch: &str, is_remote: bool) -> Result<Option<RemoteBranch>, DomainError> {
        let _ = (branch, is_remote);
        Err(DomainError::Unknown("this repository cannot look up a remote branch".to_string()))
    }
    /// What deleting the remote branch `name`, such as `origin/feature/x`, would do. Read from the
    /// last fetch; the network is not asked.
    fn remote_branch_deletion(&self, name: &str) -> Result<RemoteBranchDeletion, DomainError> {
        let _ = name;
        Err(DomainError::Unknown("this repository cannot look up a remote branch".to_string()))
    }
    /// Delete `branch` on `remote`. Refused, changing nothing, when its tip there is no longer
    /// `expected_tip`, and for the remote's default branch.
    fn delete_remote_branch(&self, remote: &str, branch: &str, expected_tip: &str) -> Result<(), DomainError> {
        let _ = (remote, branch, expected_tip);
        Err(DomainError::Unknown("this repository cannot delete a remote branch".to_string()))
    }
    /// One remote's configuration and what depends on it.
    fn remote_info(&self, name: &str) -> Result<RemoteInfo, DomainError> {
        let _ = name;
        Err(DomainError::Unknown("this repository cannot look up a remote".to_string()))
    }
    /// `git remote add <name> <address>`. Fetches nothing.
    fn add_remote(&self, name: &str, address: &str) -> Result<(), DomainError> {
        let _ = (name, address);
        Err(DomainError::Unknown("this repository cannot add a remote".to_string()))
    }
    /// Rename a remote, its branches and upstreams with it, and give it `address` when there is
    /// one. A push address of its own is left as it is.
    fn edit_remote(&self, name: &str, new_name: &str, address: Option<&str>) -> Result<(), DomainError> {
        let _ = (name, new_name, address);
        Err(DomainError::Unknown("this repository cannot change a remote".to_string()))
    }
    /// `git remote remove <name>`: its branches leave the list, and local branches that followed
    /// them follow nothing. Nothing changes on the server.
    fn remove_remote(&self, name: &str) -> Result<(), DomainError> {
        let _ = name;
        Err(DomainError::Unknown("this repository cannot remove a remote".to_string()))
    }
    /// What git's configuration says for this repository, and what holds without its own entries.
    fn repository_config(&self) -> Result<RepositoryConfig, DomainError> {
        Err(DomainError::Unknown("this repository cannot read git's configuration".to_string()))
    }
    /// Give the repository a `value` of its own, which all its worktrees share, or with `None`
    /// take its own away. Nothing else changes: no file, and no other configuration.
    fn set_repository_config(&self, key: RepositoryKey, value: Option<&str>) -> Result<(), DomainError> {
        let _ = (key, value);
        Err(DomainError::Unknown("this repository cannot change git's configuration".to_string()))
    }
    /// `git fetch [--prune] <remote>`.
    fn fetch_remote(&self, name: &str, prune: bool) -> Result<(), DomainError> {
        let _ = (name, prune);
        Err(DomainError::Unknown("this repository cannot fetch from a remote".to_string()))
    }
    /// `git fetch --all [--prune]`. A remote that fails does not stop the others; the error then
    /// names the ones that did.
    fn fetch_all(&self, prune: bool) -> Result<(), DomainError> {
        let _ = prune;
        Err(DomainError::Unknown("this repository cannot fetch every remote".to_string()))
    }
    /// Fetch the one branch that local `branch` follows: `git fetch <its remote> <its branch there>`.
    /// Only the copy here of that remote branch moves; `branch` itself and every file stay.
    fn fetch_branch(&self, branch: &str) -> Result<(), DomainError> {
        let _ = branch;
        Err(DomainError::Unknown("this repository cannot fetch one branch".to_string()))
    }
    /// Bring local `branch` up to the branch it follows, forwards only, whether or not it is
    /// checked out here; `Ok` is how many commits it gained. A branch that is checked out in no
    /// worktree moves alone and no file changes. One that is checked out in a worktree is
    /// fast-forwarded there, so that worktree's files follow it, and git refuses when a change
    /// of the user's would be overwritten. A branch that has diverged is refused and nothing moves.
    fn pull_branch(&self, branch: &str) -> Result<usize, DomainError> {
        let _ = branch;
        Err(DomainError::Unknown("this repository cannot pull a branch that is not checked out".to_string()))
    }
    /// What Clean up would work on: the size of the object store, and the local copies of
    /// remote branches that are gone from their remote. Each remote is asked; nothing changes.
    fn clean_up_found(&self) -> Result<CleanUpFound, DomainError> {
        Err(DomainError::Unknown("this repository cannot be cleaned up".to_string()))
    }
    /// `git gc`: pack the objects and drop the unreachable ones that are older than git's two
    /// weeks. Never `--prune=now` and never `--aggressive`: what undo and the lost stashes are
    /// found by stays. Says what the store holds afterwards.
    fn collect_garbage(&self) -> Result<StoreSize, DomainError> {
        Err(DomainError::Unknown("this repository cannot be cleaned up".to_string()))
    }
    /// Drop these local copies of remote branches, each only while it is still at the commit
    /// given. Nothing changes on a server, and nothing unless all of them can go.
    fn drop_stale_branches(&self, stale: &[StaleBranch]) -> Result<(), DomainError> {
        let _ = stale;
        Err(DomainError::Unknown("this repository cannot be cleaned up".to_string()))
    }
    /// The names Git flow works with here, as the `git flow` tool keeps them in the repository's
    /// configuration. `None` when the repository is not set up for it.
    fn flow_setup(&self) -> Result<Option<FlowSetup>, DomainError> {
        Ok(None)
    }
    /// Write those names, and make the develop branch from the main one when it is not there.
    /// Refused, writing nothing, when the main branch is missing or a name is not one git takes.
    fn set_up_flow(&self, setup: &FlowSetup) -> Result<(), DomainError> {
        let _ = setup;
        Err(DomainError::Unknown("this repository cannot be set up for Git flow".to_string()))
    }
    /// How Git LFS stands here, as git-lfs itself says: its version, whether this repository is
    /// set up for it, the patterns tracked, and how many files are still pointers. A machine
    /// without git-lfs answers with no version and nothing else. Nothing changes.
    fn lfs_found(&self) -> Result<LfsFound, DomainError> {
        Ok(LfsFound::default())
    }
    /// `git lfs install --local`: the filters and hooks of this repository only.
    fn lfs_set_up(&self) -> Result<(), DomainError> {
        Err(DomainError::Unknown("this repository cannot use Git LFS".to_string()))
    }
    /// `git lfs track`: add the pattern to the top `.gitattributes`. Nothing is staged or
    /// committed. Refuses an empty pattern or one on more than a line.
    fn lfs_track(&self, pattern: &str) -> Result<(), DomainError> {
        let _ = pattern;
        Err(DomainError::Unknown("this repository cannot use Git LFS".to_string()))
    }
    /// `git lfs untrack`: take the pattern out of the top `.gitattributes`. Files already in
    /// LFS stay there. Refused, changing nothing, when that file does not name the pattern.
    fn lfs_untrack(&self, pattern: &str) -> Result<(), DomainError> {
        let _ = pattern;
        Err(DomainError::Unknown("this repository cannot use Git LFS".to_string()))
    }
    /// `git lfs pull`: download the files of the checked out commit that are still pointers.
    fn lfs_download(&self) -> Result<(), DomainError> {
        Err(DomainError::Unknown("this repository cannot use Git LFS".to_string()))
    }
    /// The bisect under way in this working tree, or `None`. Read from what git keeps, so one
    /// started in a terminal is seen too. Nothing changes.
    fn bisect_state(&self) -> Result<Option<BisectRun>, DomainError> {
        Ok(None)
    }
    /// `git bisect start <bad> <good>`. Refused, changing nothing, while a bisect is under way,
    /// while tracked files have uncommitted changes, or when either is not a commit here. A
    /// start git refuses half way is taken back.
    fn bisect_start(&self, bad: &str, good: &str) -> Result<(), DomainError> {
        let _ = (bad, good);
        Err(DomainError::Unknown("this repository cannot bisect".to_string()))
    }
    /// `git bisect good`, `bad` or `skip` for the commit checked out. Refused when no bisect is
    /// under way or when the first bad commit is already found.
    fn bisect_mark(&self, mark: BisectMark) -> Result<(), DomainError> {
        let _ = mark;
        Err(DomainError::Unknown("this repository cannot bisect".to_string()))
    }
    /// Keep the bisect's log in a file in the git folder, then `git bisect reset` to go back to
    /// where it started. Says where the log is. Nothing is reset when the log cannot be kept.
    fn bisect_stop(&self) -> Result<String, DomainError> {
        Err(DomainError::Unknown("this repository cannot bisect".to_string()))
    }
    /// `git push --set-upstream -- <remote> HEAD`: send the current branch to `remote` under
    /// its own name and track it from now on. Refuses an empty or option-like remote.
    fn publish(&self, remote: &str) -> Result<(), DomainError> {
        let _ = remote;
        Err(DomainError::Unknown("this repository cannot publish a branch".to_string()))
    }
    /// `git push --set-upstream -- <remote> refs/heads/<branch>:refs/heads/<name>`: send the
    /// local `branch`, checked out or not, to `remote` as `name` and track that from now on.
    /// Never forced: git refuses when `name` is there with other commits. Refuses an empty or
    /// option-like remote, branch or name, running nothing.
    fn publish_as(&self, branch: &str, remote: &str, name: &str) -> Result<(), DomainError> {
        let _ = (branch, remote, name);
        Err(DomainError::Unknown("this repository cannot publish a branch under another name".to_string()))
    }
    /// `git branch --unset-upstream -- <branch>`: the local `branch` tracks nothing from now on.
    /// Nothing changes on the remote.
    fn unset_upstream(&self, branch: &str) -> Result<(), DomainError> {
        let _ = branch;
        Err(DomainError::Unknown("this repository cannot stop tracking".to_string()))
    }
    /// `git branch --set-upstream-to=<upstream> -- <branch>`: make the local `branch` track
    /// `upstream` (a remote branch such as `origin/main`). Refuses an empty or option-like
    /// branch or upstream, running nothing.
    fn set_upstream(&self, branch: &str, upstream: &str) -> Result<(), DomainError> {
        let _ = (branch, upstream);
        Err(DomainError::Unknown("this repository cannot set an upstream".to_string()))
    }
    /// Replace the current branch's upstream with the local branch:
    /// `git push --force-with-lease [--force-if-includes] -- <remote> HEAD:<merge>`, naming the
    /// remote and branch from `branch.<name>.remote` and `.merge`, so no push configuration
    /// widens it. Refuses, changing nothing, when that upstream is not `expected_upstream`
    /// (the short name the user confirmed, such as `origin/main`), and git refuses when the
    /// remote moved since the last fetch. Returns the guard used.
    fn force_push(&self, expected_upstream: &str) -> Result<ForceGuard, DomainError> {
        let _ = expected_upstream;
        Err(DomainError::Unknown("this repository cannot force push".to_string()))
    }
    /// Pull the current branch's upstream as `mode` says (see [`PullMode`] for each command).
    /// With [`PullMode::FastForwardOnly`] a diverged branch fails and starts nothing; with
    /// `Merge` or `Rebase` a conflict leaves that operation in progress
    /// ([`RepoStatus::operation`]) and returns git's message.
    fn pull(&self, mode: PullMode) -> Result<(), DomainError>;
    /// Unified diff of `commit_id` against its first parent. An unknown id is an error.
    fn commit_patch_as(&self, commit_id: &str, line_ends: LineEnds) -> Result<Vec<Patch>, DomainError>;
    /// [`Self::commit_patch_as`] with every change in it.
    fn commit_patch(&self, commit_id: &str) -> Result<Vec<Patch>, DomainError> {
        self.commit_patch_as(commit_id, LineEnds::Show)
    }
    /// Unified diff of one path. Untracked files are read from the worktree.
    fn file_patch_as(&self, path: &str, place: FileDisposition, line_ends: LineEnds) -> Result<Patch, DomainError>;
    /// [`Self::file_patch_as`] with every change in it: the only one whose hunks can be applied.
    fn file_patch(&self, path: &str, place: FileDisposition) -> Result<Patch, DomainError> {
        self.file_patch_as(path, place, LineEnds::Show)
    }
    /// Both texts of one file version pair, for the diff window. Adapters that cannot read
    /// file versions keep the default.
    fn diff_texts(&self, _source: &DiffSource) -> Result<DiffTexts, DomainError> {
        Err(DomainError::Unknown("this repository cannot read file versions".to_string()))
    }
    /// Drop the change to one path at `place`. An unstaged change goes back to the staged version,
    /// which stays staged; a file with none (untracked, or `git add -N`) is deleted. A staged
    /// change goes back to `HEAD`, later edits with it; a file `HEAD` does not have is deleted.
    fn discard_path(&self, path: &str, place: FileDisposition) -> Result<(), DomainError>;
    /// Apply one hunk to the index.
    fn stage_hunk(&self, path: &str, hunk: &Hunk) -> Result<(), DomainError>;
    /// Reverse one hunk in the worktree, or in the index when `place` is staged.
    fn discard_hunk(
        &self,
        path: &str,
        hunk: &Hunk,
        place: FileDisposition,
    ) -> Result<(), DomainError>;
    /// `git stash push [--include-untracked]`. A blank message keeps git's own subject.
    fn stash_push(&self, message: &str, include_untracked: bool) -> Result<(), DomainError>;
    /// `git stash push` of `paths` and nothing else; untracked files among them are taken too, but
    /// not those in a folder that is named. Empty `paths` matches [`Self::stash_push`]. Refuses, changing nothing, a choice too long for git to carry out.
    fn stash_push_paths(&self, message: &str, paths: &[String]) -> Result<(), DomainError>;
    /// Append `patterns` to `.gitignore` (creating the file when missing). Patterns are relative.
    fn append_gitignore(&self, patterns: &[String]) -> Result<(), DomainError>;
    /// `git stash apply`. The stash entry remains. A stash is named by its commit
    /// ([`Stash::commit_id`]) here, in `stash_pop` and in `stash_drop`: every worktree shares one
    /// list, so its position may have moved since it was read. One no longer listed is refused.
    fn stash_apply(&self, commit_id: &str) -> Result<(), DomainError>;
    /// `git stash pop`. Git drops the entry only when the apply succeeds.
    fn stash_pop(&self, commit_id: &str) -> Result<(), DomainError>;
    /// `git stash drop`. The saved change is discarded.
    fn stash_drop(&self, commit_id: &str) -> Result<(), DomainError>;
    /// Stash commits that are no longer listed, newest first: unreachable commits shaped like
    /// a stash (two or more parents, a `WIP on` or `On` subject). Can take seconds.
    fn lost_stashes(&self) -> Result<Vec<LostStash>, DomainError> {
        Err(DomainError::Unknown("this repository cannot find lost stashes".to_string()))
    }
    /// `git stash apply <commit_id>`. Nothing is dropped and no entry is added.
    fn apply_stash_commit(&self, _commit_id: &str) -> Result<(), DomainError> {
        Err(DomainError::Unknown("this repository cannot apply a stash commit".to_string()))
    }
    /// `git merge --abort`, `git rebase --abort`… Restores the state before the operation.
    fn abort_operation(&self, operation: RepoOperation) -> Result<(), DomainError>;
    /// Finish the operation once every conflict is resolved and staged: the merge commit, or
    /// `--continue` for a rebase, cherry-pick or revert. Git's prepared message is kept.
    fn continue_operation(&self, operation: RepoOperation) -> Result<(), DomainError>;
    /// Leave out the commit a rebase, cherry-pick or revert is stopped at, and carry on with the rest.
    fn skip_operation(&self, _operation: RepoOperation) -> Result<(), DomainError> {
        Err(DomainError::Unknown("skipping is not supported".to_string()))
    }
    /// Keep one side of a conflicted file (`git checkout --ours|--theirs`) and stage it.
    fn resolve_conflict(&self, path: &str, side: ConflictSide) -> Result<(), DomainError>;
    /// What `git merge <name>` would do, without doing it (`git merge-tree`): nothing in the
    /// repository changes.
    fn merge_preview(&self, name: &str) -> Result<MergePreview, DomainError> {
        let _ = name;
        Err(DomainError::Unknown("this repository cannot preview a merge".to_string()))
    }
    /// The merge tool `git mergetool` would run here: `merge.tool` when set, otherwise the one
    /// tool with a `mergetool.<name>.cmd`, otherwise `None`. Never a guess from git's list of
    /// known tools: a guess may be a terminal tool, which would hang with no terminal.
    fn merge_tool(&self) -> Result<Option<String>, DomainError> {
        Ok(None)
    }
    /// `git mergetool --no-prompt --tool <tool> -- <path>`. Blocks until the tool closes. `Ok`
    /// when the merge was saved, which is when git stages the file; an error when the tool
    /// exited unresolved or failed. Cthulhu Resolve joins here once it is configured as a merge
    /// tool (resolver spec §8.4): the window never names it.
    /// `look` is how Cthulhu Resolve's merge window is to draw; another tool is not told.
    fn run_merge_tool(&self, path: &str, tool: &str, look: &MergeToolLook) -> Result<(), DomainError> {
        let _ = (path, tool, look);
        Err(DomainError::Unknown("this repository cannot run a merge tool".to_string()))
    }
    /// Diff of one path between two versions, both in working-tree form. `left` is a revision
    /// (branch, tag, commit, or `:2` / `:3` for the yours / theirs stage of a conflict);
    /// `right` is another, or `None` for the file on disk. A side without the file reads as empty.
    fn compare_file_as(&self, path: &str, left: &str, right: Option<&str>, line_ends: LineEnds) -> Result<Patch, DomainError>;
    /// [`Self::compare_file_as`] with every change in it.
    fn compare_file(&self, path: &str, left: &str, right: Option<&str>) -> Result<Patch, DomainError> {
        self.compare_file_as(path, left, right, LineEnds::Show)
    }
    /// The text `compare_file` reads for its `right` side. Adapters that cannot read file versions
    /// keep the default.
    fn compared_text(&self, _path: &str, _right: Option<&str>) -> Result<String, DomainError> {
        Err(DomainError::Unknown("this repository cannot read file versions".to_string()))
    }
}

pub trait CredentialStore {
    fn save_token(&self, user: &str, token: &str) -> Result<(), DomainError>;
    /// `AuthenticationFailed` when none is stored; any other error means it could not be read.
    fn get_token(&self, user: &str) -> Result<String, DomainError>;
    fn delete_token(&self, user: &str) -> Result<(), DomainError>;
}

pub trait SshManager {
    fn get_default_key_path(&self) -> Result<String, DomainError>;
    fn resolve_subsystem_path(&self, path: &str) -> String;
    fn prepare_ssh_env(&self) -> Result<(String, String), DomainError>;
    fn preflight_check(&self) -> Result<(), DomainError>;
}

/// Port for OAuth2 integration.
pub trait OAuthServer {
    fn start_loopback(&self, port: u16) -> Result<(), DomainError>;
    fn stop_loopback(&self) -> Result<(), DomainError>;
    fn get_callback_token(&self) -> Result<Option<String>, DomainError>;
}

/// Port for configuration persistence.
pub trait ConfigStore {
    fn load_settings(&self) -> Result<AppSettings, DomainError>;
    fn save_settings(&self, settings: &AppSettings) -> Result<(), DomainError>;
    fn watch_settings<F>(&self, callback: F) -> Result<(), DomainError>
    where
        F: Fn(AppSettings) + Send + 'static;
}

/// Port for each repository's activity log, kept between runs.
pub trait ActivityStore {
    /// The newest `limit` records of the repository at `repository`, oldest first.
    /// A repository with no log yet has none.
    fn load_activity(&self, repository: &str, limit: usize) -> Result<Vec<ActivityRecord>, DomainError>;
    fn append_activity(&self, repository: &str, record: &ActivityRecord) -> Result<(), DomainError>;
    fn clear_activity(&self, repository: &str) -> Result<(), DomainError>;
}

/// Port for DAG caching.
pub trait GraphCache {
    fn get_dag(&self, cache_key: &str) -> Result<Option<Vec<DagNode>>, DomainError>;
    fn store_dag(&self, cache_key: &str, dag: &[DagNode]) -> Result<(), DomainError>;
}

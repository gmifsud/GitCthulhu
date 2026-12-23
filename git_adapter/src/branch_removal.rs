//! Deleting a local branch whatever it is merged into, after saying what would be lost.
//! Design: `docs/superpowers/specs/2026-12-23-unmerged-branches-and-reflog-design.md`.

use crate::command::{run_git, run_git_stdout};
use crate::{require_branch_name, require_hex_commit, unknown, worktree_creation, GitoxideAdapter};
use core_domain::{BranchDeletion, BranchRemoval, DomainError};

const BRANCHES: &str = "refs/heads/";
const REMOTE_BRANCHES: &str = "refs/remotes/";

impl GitoxideAdapter {
    pub(crate) fn read_branch_deletion(&self, name: &str) -> Result<BranchDeletion, DomainError> {
        require_branch_name(name)?;
        let full = format!("{BRANCHES}{name}");
        let tip = self.commit_at(&full).ok_or_else(|| unknown(format!("{name} is no longer there.")))?;
        let follows = run_git_stdout(&self.repo_path, &["for-each-ref", "--format=%(upstream)", &full])?;
        let follows = Some(follows).filter(|upstream| !upstream.is_empty());
        let upstream = follows.as_deref().filter(|upstream| self.commit_at(upstream).is_some()).map(|upstream| {
            let short = upstream.strip_prefix(REMOTE_BRANCHES).or_else(|| upstream.strip_prefix(BRANCHES));
            short.unwrap_or(upstream).to_string()
        });

        // `--exclude` is for the next of these only, and takes the name without `refs/heads/`.
        let itself = format!("--exclude={name}");
        let (only_here, only_here_count) = self.commits_only_at(
            &tip,
            &[&itself, "--branches", "--remotes", "--tags"],
            BranchDeletion::LISTED,
        )?;
        Ok(BranchDeletion {
            name: name.to_string(),
            upstream_gone: follows.is_some() && upstream.is_none(),
            upstream,
            only_here,
            only_here_count,
            worktree: self.worktree_on(name)?,
            tip,
        })
    }

    pub(crate) fn remove_branch_at(&self, name: &str, expected_tip: &str) -> Result<BranchRemoval, DomainError> {
        require_branch_name(name)?;
        require_hex_commit(expected_tip)?;
        if self.commit_at(&format!("{BRANCHES}{name}")).as_deref() != Some(expected_tip) {
            return Ok(BranchRemoval::Moved);
        }
        // Not `update-ref -d`, which could compare the tip itself: that one deletes a branch a
        // worktree is on, and leaves the branch's settings behind.
        run_git(&self.repo_path, &["branch", "-D", "--", name]).map(|()| BranchRemoval::Removed)
    }

    /// The commits `tip` has and the refs that `others` picks do not, newest first: up to
    /// `listed` of them as "abc1234 Subject", and how many there are.
    pub(crate) fn commits_only_at(
        &self,
        tip: &str,
        others: &[&str],
        listed: usize,
    ) -> Result<(Vec<String>, usize), DomainError> {
        let range = [&[tip, "--not"], others].concat();
        let listed = format!("--max-count={listed}");
        let log = [&["log", "--format=%h %s", listed.as_str()], range.as_slice()].concat();
        let count = [&["rev-list", "--count"], range.as_slice()].concat();
        Ok((
            run_git_stdout(&self.repo_path, &log)?.lines().map(str::to_string).collect(),
            run_git_stdout(&self.repo_path, &count)?.parse().map_err(unknown)?,
        ))
    }

    /// The folder of the worktree that is on `branch`.
    pub(crate) fn worktree_on(&self, branch: &str) -> Result<Option<String>, DomainError> {
        let mut worktrees = worktree_creation::records(&self.repo_path)?.into_iter().map(|record| record.into_worktree());
        Ok(worktrees.find(|worktree| worktree.branch == branch).map(|worktree| worktree.path))
    }
}

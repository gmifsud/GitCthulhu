//! Remotes and the branches on them: what the questions about them show, and the commands.
//! Design: `docs/superpowers/specs/2026-12-22-tags-and-remotes-design.md`.

use crate::command::{self, run_git, run_git_stdout};
use crate::{require_ref_name, require_remote_name, unknown, worktree_creation, GitoxideAdapter};
use core_domain::{DomainError, RemoteBranchDeletion, RemoteInfo};

/// git's word for a lease that no longer holds.
const STALE_LEASE: &str = "stale info";
/// How git names each remote that `fetch --all` could not reach.
const COULD_NOT_FETCH: &str = "error: could not fetch ";
const FETCH_CANCELLED: &str = "Fetch cancelled.";

impl GitoxideAdapter {
    pub(crate) fn read_remote_branch_deletion(&self, name: &str) -> Result<RemoteBranchDeletion, DomainError> {
        require_ref_name(name)?;
        // A remote's name may hold a slash: the longest that fits is the one.
        let remotes = self.remote_names()?;
        let (remote, branch) = remotes
            .iter()
            .filter_map(|remote| Some((remote.as_str(), name.strip_prefix(remote.as_str())?.strip_prefix('/')?)))
            .max_by_key(|(remote, _)| remote.len())
            .ok_or_else(|| unknown(format!("{name} is not on a remote.")))?;
        let tip = self
            .commit_at(&format!("refs/remotes/{name}"))
            .ok_or_else(|| unknown(format!("{name} is no longer there.")))?;

        let elsewhere = format!("--exclude={name}");
        // `--exclude` is for the next of these only, so for the remote branches.
        let only_there = [tip.as_str(), "--not", "--branches", elsewhere.as_str(), "--remotes"];
        let listed = format!("--max-count={}", RemoteBranchDeletion::LISTED);
        let mut log = vec!["log", "--format=%h %s", listed.as_str()];
        log.extend(only_there);
        let mut count = vec!["rev-list", "--count"];
        count.extend(only_there);
        Ok(RemoteBranchDeletion {
            remote: remote.to_string(),
            branch: branch.to_string(),
            is_default: self.is_default_branch(remote, branch),
            only_there: run_git_stdout(&self.repo_path, &log)?.lines().map(str::to_string).collect(),
            only_there_count: run_git_stdout(&self.repo_path, &count)?.parse().map_err(unknown)?,
            local_can_go: self.is_merged_and_free(branch)?,
            tip,
        })
    }

    pub(crate) fn delete_branch_on(&self, remote: &str, branch: &str, expected_tip: &str) -> Result<(), DomainError> {
        require_remote_name(remote)?;
        require_ref_name(branch)?;
        crate::require_hex_commit(expected_tip)?;
        if self.is_default_branch(remote, branch) {
            return Err(unknown(format!("{branch} is the default branch of {remote}, so it is not deleted from here.")));
        }
        let full = format!("refs/heads/{branch}");
        let lease = format!("--force-with-lease={full}:{expected_tip}");
        self.stopper.push(&self.repo_path, &["push", &lease, "--", remote, &format!(":{full}")]).map_err(|error| match error {
            DomainError::Unknown(text) if text.contains(STALE_LEASE) => {
                unknown(format!("{remote}/{branch} has changed since your last fetch, so it was not deleted. Fetch and look again."))
            }
            other => other,
        })
    }

    pub(crate) fn read_remote_info(&self, name: &str) -> Result<RemoteInfo, DomainError> {
        require_remote_name(name)?;
        if !self.remote_names()?.iter().any(|known| known == name) {
            return Err(unknown(format!("There is no remote named {name}.")));
        }
        let heads = run_git_stdout(
            &self.repo_path,
            &["for-each-ref", "--format=%(refname:strip=2)%09%(upstream:remotename)", "refs/heads"],
        )?;
        let refs = run_git_stdout(&self.repo_path, &["for-each-ref", "--format=%(refname)", &format!("refs/remotes/{name}/")])?;
        let pointer = format!("refs/remotes/{name}/HEAD");
        Ok(RemoteInfo {
            name: name.to_string(),
            address: self.config(&format!("remote.{name}.url")).unwrap_or_default(),
            push_address: self.config(&format!("remote.{name}.pushurl")),
            branches: refs.lines().filter(|line| *line != pointer).count(),
            followers: heads
                .lines()
                .filter_map(|line| line.split_once('\t'))
                .filter(|(_, remote)| *remote == name)
                .map(|(branch, _)| branch.to_string())
                .collect(),
        })
    }

    pub(crate) fn add_remote_at(&self, name: &str, address: &str) -> Result<(), DomainError> {
        require_remote_name(name)?;
        require_address(address)?;
        run_git(&self.repo_path, &["remote", "add", "--", name, address])
    }

    pub(crate) fn change_remote(&self, name: &str, new_name: &str, address: Option<&str>) -> Result<(), DomainError> {
        require_remote_name(name)?;
        require_remote_name(new_name)?;
        address.map_or(Ok(()), require_address)?;
        // The rename first: it is the one that git may refuse, and then nothing has changed.
        if new_name != name {
            run_git(&self.repo_path, &["remote", "rename", "--", name, new_name])?;
        }
        match address {
            Some(address) => run_git(&self.repo_path, &["remote", "set-url", "--", new_name, address]),
            None => Ok(()),
        }
    }

    pub(crate) fn fetch_from(&self, name: &str, prune: bool) -> Result<(), DomainError> {
        require_remote_name(name)?;
        let mut args = vec!["fetch"];
        args.extend(prune.then_some("--prune"));
        args.extend(["--", name]);
        let output = self.stopper.output(&self.repo_path, &args, None)?.map_err(|_| unknown(FETCH_CANCELLED))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(DomainError::Unknown(command::git_failure_text(&output)))
        }
    }

    pub(crate) fn fetch_every_remote(&self, prune: bool) -> Result<(), DomainError> {
        let mut args = vec!["fetch", "--all"];
        args.extend(prune.then_some("--prune"));
        let output = self.stopper.output(&self.repo_path, &args, None)?.map_err(|_| unknown(FETCH_CANCELLED))?;
        if output.status.success() {
            return Ok(());
        }
        let reason = command::git_failure_text(&output);
        let said = String::from_utf8_lossy(&output.stderr);
        let failed: Vec<&str> = said.lines().filter_map(|line| line.strip_prefix(COULD_NOT_FETCH)).map(str::trim).collect();
        if failed.is_empty() {
            return Err(DomainError::Unknown(reason));
        }
        let others = if failed.len() < self.remote_names()?.len() { " The other remotes were fetched." } else { "" };
        Err(unknown(format!("Could not fetch from {}.{others}\n{reason}", failed.join(", "))))
    }

    fn remote_names(&self) -> Result<Vec<String>, DomainError> {
        core_domain::GitRepository::remotes(self)
    }

    fn commit_at(&self, reference: &str) -> Option<String> {
        run_git_stdout(&self.repo_path, &["rev-parse", "--verify", "--quiet", &format!("{reference}^{{commit}}")]).ok()
    }

    /// Known after a clone; not after `git remote add`, where the server's own refusal stands.
    fn is_default_branch(&self, remote: &str, branch: &str) -> bool {
        run_git_stdout(&self.repo_path, &["symbolic-ref", "--quiet", &format!("refs/remotes/{remote}/HEAD")])
            .is_ok_and(|target| target == format!("refs/remotes/{remote}/{branch}"))
    }

    /// There is a local `branch`, HEAD has all of it, and no worktree has it checked out.
    fn is_merged_and_free(&self, branch: &str) -> Result<bool, DomainError> {
        let full = format!("refs/heads/{branch}");
        if self.commit_at(&full).is_none() || run_git(&self.repo_path, &["merge-base", "--is-ancestor", &full, "HEAD"]).is_err() {
            return Ok(false);
        }
        let worktrees = worktree_creation::records(&self.repo_path)?;
        Ok(!worktrees.into_iter().any(|record| record.into_worktree().branch == branch))
    }
}

/// An address git takes as one, and not as an option.
fn require_address(address: &str) -> Result<(), DomainError> {
    if address.trim().is_empty() || address.starts_with('-') || address.contains(['\0', '\n', '\r']) {
        return Err(unknown("That is not an address git can use."));
    }
    Ok(())
}

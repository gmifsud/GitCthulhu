//! Remotes and the branches on them: what the questions about them show, and the commands.
//! Design: `docs/superpowers/specs/2026-12-22-tags-and-remotes-design.md`.

use crate::command::{self, run_git, run_git_stdout};
use crate::{require_ref_name, require_remote_name, unknown, Followed, GitoxideAdapter};
use core_domain::{DomainError, RemoteBranchDeletion, RemoteInfo};

/// git's word for a lease that no longer holds.
const STALE_LEASE: &str = "stale info";
/// How git names each remote that `fetch --all` could not reach.
const COULD_NOT_FETCH: &str = "error: could not fetch ";
const FETCH_CANCELLED: &str = "Fetch cancelled.";
const PULL_CANCELLED: &str = "Pull cancelled. Nothing was changed.";
/// How git marks a branch it would not move because that would not be a fast-forward.
const NOT_FORWARDS: &str = "(non-fast-forward)";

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
        let (only_there, only_there_count) =
            self.commits_only_at(&tip, &["--branches", &elsewhere, "--remotes"], RemoteBranchDeletion::LISTED)?;
        Ok(RemoteBranchDeletion {
            remote: remote.to_string(),
            branch: branch.to_string(),
            is_default: self.is_default_branch(remote, branch),
            only_there,
            only_there_count,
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

    /// The branch local `branch` follows, to `verb` from. Both names are fit to hand to git.
    fn followed_for(&self, branch: &str, verb: &str) -> Result<Followed, DomainError> {
        require_ref_name(branch)?;
        self.commit_at(&format!("refs/heads/{branch}")).ok_or_else(|| unknown(format!("{branch} is no longer there.")))?;
        let followed = self
            .followed(branch)
            .ok_or_else(|| unknown(format!("{branch} does not follow a remote branch, so there is nothing to {verb}.")))?;
        require_remote_name(&followed.remote)?;
        require_ref_name(&followed.merge)?;
        Ok(followed)
    }

    /// `git fetch -- <remote> <refspec>` in `folder`, which can be cancelled as any fetch can.
    fn fetch_one(&self, folder: &str, remote: &str, refspec: &str, cancelled: &str) -> Result<std::process::Output, DomainError> {
        self.stopper.output(folder, &["fetch", "--", remote, refspec], None)?.map_err(|_| unknown(cancelled))
    }

    pub(crate) fn fetch_followed(&self, branch: &str) -> Result<(), DomainError> {
        let Followed { remote, merge, .. } = self.followed_for(branch, "fetch")?;
        let output = self.fetch_one(&self.repo_path, &remote, &merge, FETCH_CANCELLED)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(DomainError::Unknown(command::git_failure_text(&output)))
        }
    }

    /// Forwards only, in two ways. A branch no worktree has checked out is fetched straight into
    /// (`git fetch <remote> <theirs>:<branch>`), which git itself refuses unless it is a
    /// fast-forward. One that a worktree has checked out is fetched and merged `--ff-only` in
    /// that worktree, since moving the branch alone would leave its files a commit behind and
    /// showing as changes.
    pub(crate) fn pull_followed(&self, branch: &str) -> Result<usize, DomainError> {
        let Followed { remote, merge, upstream } = self.followed_for(branch, "pull")?;
        let local = format!("refs/heads/{branch}");
        let before = self.commit_at(&local).ok_or_else(|| unknown(format!("{branch} is no longer there.")))?;
        let diverged = || {
            unknown(format!(
                "{branch} and {upstream} have diverged, so {branch} cannot be fast-forwarded. Nothing was changed: check it out to merge or rebase."
            ))
        };
        let holder = crate::worktree_creation::records(&self.repo_path)?
            .into_iter()
            .find(|record| record.branch.as_deref() == Some(branch) && !record.is_missing());
        match holder {
            None => {
                let output = self.fetch_one(&self.repo_path, &remote, &format!("{merge}:{local}"), PULL_CANCELLED)?;
                if !output.status.success() {
                    let refused = String::from_utf8_lossy(&output.stderr).contains(NOT_FORWARDS);
                    return Err(if refused { diverged() } else { DomainError::Unknown(command::git_failure_text(&output)) });
                }
            }
            Some(worktree) => {
                let output = self.fetch_one(&worktree.path, &remote, &merge, PULL_CANCELLED)?;
                if !output.status.success() {
                    return Err(DomainError::Unknown(command::git_failure_text(&output)));
                }
                let theirs = run_git_stdout(&worktree.path, &["rev-parse", "--verify", "--quiet", "FETCH_HEAD^{commit}"])?;
                let forwards = command::git_output(&self.repo_path, &["merge-base", "--is-ancestor", &before, &theirs])?.status.success();
                if !forwards && !command::git_output(&self.repo_path, &["merge-base", "--is-ancestor", &theirs, &before])?.status.success() {
                    return Err(diverged());
                }
                if forwards {
                    run_git(&worktree.path, &["merge", "--ff-only", &theirs])?;
                }
            }
        }
        let after = self.commit_at(&local).unwrap_or_else(|| before.clone());
        let gained = run_git_stdout(&self.repo_path, &["rev-list", "--count", &format!("{before}..{after}")])?;
        Ok(gained.parse().unwrap_or(0))
    }

    fn remote_names(&self) -> Result<Vec<String>, DomainError> {
        core_domain::GitRepository::remotes(self)
    }

    pub(crate) fn commit_at(&self, reference: &str) -> Option<String> {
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
        Ok(self.worktree_on(branch)?.is_none())
    }
}

/// An address git takes as one, and not as an option.
fn require_address(address: &str) -> Result<(), DomainError> {
    if address.trim().is_empty() || address.starts_with('-') || address.contains(['\0', '\n', '\r']) {
        return Err(unknown("That is not an address git can use."));
    }
    Ok(())
}

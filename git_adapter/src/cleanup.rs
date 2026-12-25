//! Clean up: the size of the object store, `git gc`, and the local copies of remote branches
//! that are gone from their remote.
//! Design: `docs/superpowers/specs/2026-12-25-clean-up-design.md`.

use crate::command::{git_failure_text, run_git, run_git_stdin, run_git_stdout};
use crate::{require_hex_commit, require_ref_name, require_remote_name, unknown, GitoxideAdapter};
use core_domain::{CleanUpFound, DomainError, GitRepository, StaleBranch, StoreSize};
use std::time::Duration;

/// How long one remote is given to say which branches it has.
const ASK_LIMIT: Duration = Duration::from_secs(20);
/// How `git remote prune --dry-run` starts the line of each branch it would drop; the words in
/// the brackets are in the user's language.
const WOULD_PRUNE: &str = " * [";
const REMOTES: &str = "refs/remotes/";

impl GitoxideAdapter {
    pub(crate) fn read_clean_up(&self) -> Result<CleanUpFound, DomainError> {
        Ok(CleanUpFound { size: self.store_size()?, stale: self.stale_branches() })
    }

    pub(crate) fn store_size(&self) -> Result<StoreSize, DomainError> {
        let said = run_git_stdout(&self.repo_path, &["count-objects", "-v"])?;
        let number = |key: &str| {
            said.lines()
                .filter_map(|line| line.split_once(": "))
                .find(|(name, _)| *name == key)
                .and_then(|(_, value)| value.trim().parse::<u64>().ok())
                .unwrap_or(0)
        };
        Ok(StoreSize {
            loose: number("count"),
            packs: number("packs"),
            kib: number("size") + number("size-pack") + number("size-garbage"),
        })
    }

    /// Asks each remote, as `git remote prune --dry-run` does. `Err` says which could not be
    /// asked; then none is listed, so that none is dropped on half an answer.
    fn stale_branches(&self) -> Result<Vec<StaleBranch>, String> {
        let text = |error: DomainError| match error {
            DomainError::Unknown(text) => text,
            other => format!("{other:?}"),
        };
        let mut stale = Vec::new();
        for remote in self.remotes().map_err(text)? {
            let could_not = |reason: String| format!("{remote} could not be asked.\n{reason}");
            require_remote_name(&remote).map_err(text)?;
            let args = ["remote", "prune", "--dry-run", "--", &remote];
            let output = match self.stopper.output(&self.repo_path, &args, Some(ASK_LIMIT)).map_err(text)? {
                Ok(output) if output.status.success() => output,
                Ok(output) => return Err(could_not(git_failure_text(&output))),
                Err(_) => return Err(could_not("It did not answer in time.".to_string())),
            };
            let said = String::from_utf8_lossy(&output.stdout);
            for name in said.lines().filter(|line| line.starts_with(WOULD_PRUNE)).filter_map(|line| line.rsplit_once("] ")) {
                let name = name.1.trim();
                if let Some(tip) = self.commit_at(&format!("{REMOTES}{name}")) {
                    stale.push(StaleBranch { name: name.to_string(), tip });
                }
            }
        }
        Ok(stale)
    }

    /// Plain `git gc`. Its two weeks of grace for unreachable objects are git's own, and are
    /// what keeps an undone commit or a dropped stash findable.
    pub(crate) fn gc(&self) -> Result<StoreSize, DomainError> {
        run_git(&self.repo_path, &["gc", "--quiet"])?;
        self.store_size()
    }

    /// One transaction: git checks every tip before it deletes any of them.
    pub(crate) fn drop_stale(&self, stale: &[StaleBranch]) -> Result<(), DomainError> {
        let remotes = self.remotes()?;
        let mut orders = String::new();
        for StaleBranch { name, tip } in stale {
            require_ref_name(name)?;
            require_hex_commit(tip)?;
            let on_a_remote = remotes.iter().any(|remote| {
                name.strip_prefix(remote.as_str()).and_then(|rest| rest.strip_prefix('/')).is_some_and(|branch| !branch.is_empty())
            });
            let full = format!("{REMOTES}{name}");
            if !on_a_remote || name.contains("..") || name.contains(' ') || self.commit_at(&full).is_none() {
                return Err(unknown(format!("{name} is not a branch of a remote here, so nothing was dropped.")));
            }
            orders.push_str(&format!("delete {full} {tip}\n"));
        }
        if orders.is_empty() {
            return Ok(());
        }
        run_git_stdin(&self.repo_path, &["update-ref", "--stdin"], orders.as_bytes()).map_err(|error| match error {
            DomainError::Unknown(reason) => {
                unknown(format!("A branch moved since it was listed, so nothing was dropped. Fetch and look again.\n{reason}"))
            }
            other => other,
        })
    }
}

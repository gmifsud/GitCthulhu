//! What one repository has of its own in git's configuration, and what holds without it.

use core_domain::{DomainError, RepositoryConfig, RepositoryKey};

use crate::command::{git_failure_text, git_output, run_git, run_git_patch};

/// What git calls the file only this repository reads, which its worktrees share.
const OWN: &str = "local";
/// What git exits with when there is nothing to take away.
const NOTHING_TO_UNSET: i32 = 5;

pub(crate) fn read(repo_path: &str) -> Result<RepositoryConfig, DomainError> {
    run_git_patch(repo_path, &["config", "--list", "--includes", "--show-scope", "-z"]).map(|list| parse(&list))
}

/// `git config --list --show-scope -z`: a scope, then a key and its value on the next line, each
/// closed by a null byte. Later entries win, as in git. A key alone is switched on.
pub(crate) fn parse(list: &[u8]) -> RepositoryConfig {
    let list = String::from_utf8_lossy(list);
    let mut parts = list.split('\0');
    let mut config = RepositoryConfig::default();
    while let (Some(scope), Some(entry)) = (parts.next(), parts.next()) {
        let (name, value) = entry.split_once('\n').unwrap_or((entry, "true"));
        let Some(key) = RepositoryKey::ALL.into_iter().find(|key| key.name() == name) else {
            continue;
        };
        let value = Some(value.to_string());
        if scope == OWN {
            config[key].own = value;
        } else {
            config[key].elsewhere = value;
        }
    }
    config
}

pub(crate) fn set(repo_path: &str, key: RepositoryKey, value: Option<&str>) -> Result<(), DomainError> {
    let Some(value) = value else {
        let output = git_output(repo_path, &["config", "--local", "--unset-all", key.name()])?;
        return if output.status.success() || output.status.code() == Some(NOTHING_TO_UNSET) {
            Ok(())
        } else {
            Err(DomainError::Unknown(git_failure_text(&output)))
        };
    };
    run_git(repo_path, &["config", "--local", "--replace-all", key.name(), value])
}

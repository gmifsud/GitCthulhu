//! Git LFS, by asking git-lfs itself: what is tracked, what is here, and what is still to come.
//! Design: `docs/superpowers/specs/2026-12-25-git-lfs-design.md`.

use crate::command::{git_failure_text, run_git, run_git_stdout};
use crate::{unknown, GitoxideAdapter};
use core_domain::{DomainError, LfsFound, LfsPattern};
use std::path::Path;

/// How `git lfs version` starts.
const VERSION_PREFIX: &str = "git-lfs/";
/// The setting that tells git to run git-lfs on a tracked file.
const CLEAN_FILTER: &str = "filter.lfs.clean";
/// The hook that sends the files on a push. Without it a push sends pointers to files the
/// server never gets.
const PUSH_HOOK: &str = "hooks/pre-push";
const HOOK_CALLS: &str = "lfs";
/// How git-lfs writes a space inside a pattern, in the attributes file and in its own list.
const WRITTEN_SPACE: &str = "[[:space:]]";
const DOWNLOAD_STOPPED: &str = "The download was stopped. What had arrived is kept.";

impl GitoxideAdapter {
    pub(crate) fn read_lfs(&self) -> Result<LfsFound, DomainError> {
        let Some(version) = self.lfs_version() else {
            return Ok(LfsFound::default());
        };
        let patterns = self.lfs_patterns()?;
        let mut found = LfsFound { version: Some(version), set_up: self.lfs_is_set_up(), patterns, ..LfsFound::default() };
        // Before the first commit there are no files to list, and git-lfs says so as an error.
        let listed = run_git_stdout(&self.repo_path, &["lfs", "ls-files", "--json"]).unwrap_or_default();
        let listed: serde_json::Value = serde_json::from_str(&listed).unwrap_or_default();
        for file in listed["files"].as_array().into_iter().flatten() {
            found.files += 1;
            found.bytes += file["size"].as_u64().unwrap_or(0);
            found.waiting += u64::from(!file["downloaded"].as_bool().unwrap_or(true));
        }
        Ok(found)
    }

    fn lfs_version(&self) -> Option<String> {
        let said = run_git_stdout(&self.repo_path, &["lfs", "version"]).ok()?;
        let version = said.split_whitespace().next()?.strip_prefix(VERSION_PREFIX)?;
        Some(version.to_string())
    }

    fn lfs_is_set_up(&self) -> bool {
        let hook = || {
            let said = run_git_stdout(&self.repo_path, &["rev-parse", "--git-path", PUSH_HOOK]).ok()?;
            std::fs::read_to_string(Path::new(&self.repo_path).join(said.trim())).ok()
        };
        self.config(CLEAN_FILTER).is_some() && hook().is_some_and(|script| script.contains(HOOK_CALLS))
    }

    fn lfs_patterns(&self) -> Result<Vec<LfsPattern>, DomainError> {
        let said = run_git_stdout(&self.repo_path, &["lfs", "track", "--json"])?;
        let said: serde_json::Value =
            serde_json::from_str(&said).map_err(|error| unknown(format!("git-lfs did not list its patterns: {error}")))?;
        let patterns = said["patterns"].as_array().into_iter().flatten();
        Ok(patterns
            .filter(|entry| entry["tracked"].as_bool().unwrap_or(true))
            .filter_map(|entry| {
                let source = entry["source"].as_str()?.replace('\\', "/");
                Some(LfsPattern { pattern: entry["pattern"].as_str()?.replace(WRITTEN_SPACE, " "), source })
            })
            .collect())
    }

    /// `git lfs install --local`: this repository only, never the user's own settings.
    pub(crate) fn lfs_install_here(&self) -> Result<(), DomainError> {
        run_git(&self.repo_path, &["lfs", "install", "--local"])
    }

    /// Writes the top `.gitattributes` and nothing else: no file is staged or committed.
    pub(crate) fn lfs_track_pattern(&self, pattern: &str) -> Result<(), DomainError> {
        let pattern = pattern.trim();
        if pattern.is_empty() || pattern.chars().any(char::is_control) {
            return Err(unknown("A pattern is something like *.psd, on one line."));
        }
        run_git(&self.repo_path, &["lfs", "track", "--", pattern])
    }

    /// Only a pattern the top `.gitattributes` names can be stopped. Files already in LFS stay
    /// there.
    pub(crate) fn lfs_untrack_pattern(&self, pattern: &str) -> Result<(), DomainError> {
        let tracked = self.lfs_patterns()?.iter().any(|known| known.at_the_top() && known.pattern == pattern);
        if !tracked {
            return Err(unknown(format!("{pattern} is not tracked by the top .gitattributes, so nothing was changed.")));
        }
        run_git(&self.repo_path, &["lfs", "untrack", "--", pattern])
    }

    /// `git lfs pull`: fetch the files of the commit that is checked out and put them in place
    /// of their pointers.
    pub(crate) fn lfs_pull(&self) -> Result<(), DomainError> {
        let output = self.stopper.output(&self.repo_path, &["lfs", "pull"], None)?.map_err(|_| unknown(DOWNLOAD_STOPPED))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(DomainError::Unknown(git_failure_text(&output)))
        }
    }
}

//! Where a branch or the checkout has been: git's reflog, a page at a time.

use std::collections::{BTreeSet, HashSet};

use core_domain::{Commit, DomainError, ReflogEntry};

use crate::command::{git_output, run_git_stdin_stdout, run_git_stdout};
use crate::{require_branch_name, unknown, GitoxideAdapter};

/// Id, parents, author, date, subject, `name@{when it moved}`, what happened. `-z` ends each
/// entry with the NUL that stands between the fields.
const FORMAT: &str = "--format=%H%x00%P%x00%an%x00%at%x00%s%x00%gd%x00%gs";
const FIELDS: usize = 7;

impl GitoxideAdapter {
    pub(crate) fn read_reflog(&self, branch: Option<&str>, skip: usize, count: usize) -> Result<Vec<ReflogEntry>, DomainError> {
        let of = match branch {
            Some(name) => {
                require_branch_name(name)?;
                let full = format!("refs/heads/{name}");
                self.commit_at(&full).ok_or_else(|| unknown(format!("{name} is no longer there.")))?;
                full
            }
            // Before the first commit git fails, and there is nothing to tell.
            None if !git_output(&self.repo_path, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?.status.success() => {
                return Ok(Vec::new());
            }
            None => "HEAD".to_string(),
        };
        let (skip, count) = (format!("--skip={skip}"), format!("--max-count={count}"));
        let args = [
            "log", "-g", "-z", "--date=unix", "--no-show-signature", "--no-color", "--encoding=UTF-8", FORMAT, &skip, &count,
            &of, "--",
        ];
        let told = run_git_stdout(&self.repo_path, &args)?;
        let fields: Vec<&str> = told.split('\0').collect();
        let mut entries: Vec<ReflogEntry> = fields.chunks_exact(FIELDS).map(entry).collect();
        let lost = self.on_no_ref(&entries)?;
        for entry in &mut entries {
            entry.on_no_branch = lost.contains(&entry.commit.id);
        }
        Ok(entries)
    }

    /// The commits, among those of `entries` and what they are built on, that no ref holds.
    fn on_no_ref(&self, entries: &[ReflogEntry]) -> Result<HashSet<String>, DomainError> {
        if entries.is_empty() {
            return Ok(HashSet::new());
        }
        // Given by stdin: a page of them is longer than Windows allows a command to be.
        let ids: BTreeSet<&str> = entries.iter().map(|entry| entry.commit.id.as_str()).collect();
        let ids: Vec<&str> = ids.into_iter().collect();
        let args = ["rev-list", "--not", "--branches", "--remotes", "--tags", "--not", "--stdin"];
        let lost = run_git_stdin_stdout(&self.repo_path, &args, (ids.join("\n") + "\n").into_bytes())?;
        Ok(lost.lines().map(str::to_string).collect())
    }
}

fn entry(fields: &[&str]) -> ReflogEntry {
    let moved_at = fields[5].rsplit_once("@{").and_then(|(_, at)| at.strip_suffix('}')?.parse().ok());
    ReflogEntry {
        commit: Commit {
            id: fields[0].to_string(),
            parent_ids: fields[1].split_whitespace().map(str::to_string).collect(),
            author: fields[2].to_string(),
            timestamp: fields[3].parse().unwrap_or_default(),
            message: fields[4].to_string(),
        },
        git_line: fields[6].to_string(),
        moved_at: moved_at.unwrap_or_default(),
        on_no_branch: false,
    }
}

//! The read behind selecting several commits in the history: the selected commits and every
//! commit between them, each with the files it changed. Reads only.
//!
//! The list has the shape of the Outgoing window's, and is asked for and read the same way
//! (`crate::outgoing`), so that `outgoing_files` and `outgoing_comparison` serve both.

use std::collections::{HashMap, HashSet};

use core_domain::{CommitSpan, DomainError, OutgoingCommit, OutgoingFile};

use crate::command::{git_failure_text, git_output, run_git_stdin_stdout};
use crate::outgoing::{parse_log, FORMAT, LOG_WITH_FILES};
use crate::GitoxideAdapter;

/// The most commits a span lists at all, with or without their files. Past this the answer is
/// an error, not a list that is quietly short: a selected commit that is cut off from the
/// others would be compared as if it were on another line of history.
const WALK_LIMIT: usize = 100_000;
/// How many ids one `git merge-base` is given. Windows allows a command line of about 32,000
/// characters, which is under 800 ids; a selection may be longer than that.
const MERGE_BASE_CHUNK: usize = 200;
/// The lengths of a full commit id: SHA-1 and SHA-256, in hexadecimal.
const FULL_ID_LENGTHS: [usize; 2] = [40, 64];

impl GitoxideAdapter {
    /// [`core_domain::OutgoingReads::commit_span`] with the most commits to read with their
    /// files, which tests make small.
    pub(crate) fn commit_span_up_to(&self, selected: &[String], limit: usize) -> Result<CommitSpan, DomainError> {
        // Each id once, in the order given.
        let mut seen = HashSet::new();
        let selected: Vec<&str> = selected.iter().map(String::as_str).filter(|id| seen.insert(*id)).collect();
        if selected.is_empty() {
            return Ok(CommitSpan { commits: Vec::new(), complete: true });
        }
        // Checked before any is put on a command line, or before `^` in git's input.
        for id in &selected {
            require_full_id(id)?;
        }
        let revisions = self.span_revisions(&selected)?;

        // The revisions go in through stdin: there may be more than a command line holds.
        let count = format!("--max-count={}", limit.saturating_add(1));
        let with_files = [LOG_WITH_FILES.as_slice(), &[&count, "--stdin", "--"]].concat();
        let mut commits = parse_log(run_git_stdin_stdout(&self.repo_path, &with_files, revisions.clone().into_bytes())?.as_bytes())?;
        // One more than the limit was asked for: its being there says the span goes on.
        let complete = commits.len() <= limit;
        if !complete {
            commits.truncate(limit);
            commits.extend(self.rest_of_span(&revisions, limit, &seen)?);
        }
        Ok(CommitSpan { commits, complete })
    }

    /// The commits of the span after the first `limit`, in the same order. Only the selected
    /// ones have their files: reading every commit's files is what the limit is there to save,
    /// while the ids and parents are cheap and keep the selected commits joined to each other.
    fn rest_of_span(&self, revisions: &str, limit: usize, selected: &HashSet<&str>) -> Result<Vec<OutgoingCommit>, DomainError> {
        let skip = format!("--skip={limit}");
        let count = format!("--max-count={}", WALK_LIMIT.saturating_add(1));
        // The same walk as the first, so `--skip` takes up exactly where that one stopped.
        let without_files = ["log", "--topo-order", "-z", "--no-show-signature", "--no-color", "--encoding=UTF-8", FORMAT, &skip, &count, "--stdin", "--"];
        let mut rest = parse_log(run_git_stdin_stdout(&self.repo_path, &without_files, revisions.as_bytes().to_vec())?.as_bytes())?;
        if rest.len() > WALK_LIMIT {
            return Err(crate::unknown(format!("the selected commits are more than {WALK_LIMIT} commits apart, which is too many to show as one change")));
        }

        let late: Vec<&str> = rest.iter().map(|commit| commit.id.as_str()).filter(|id| selected.contains(id)).collect();
        if late.is_empty() {
            return Ok(rest);
        }
        // `--no-walk`: these commits and no others, each with its files.
        let only_these = [LOG_WITH_FILES.as_slice(), &["--no-walk=unsorted", "--stdin", "--"]].concat();
        let listing = run_git_stdin_stdout(&self.repo_path, &only_these, (late.join("\n") + "\n").into_bytes())?;
        let mut files: HashMap<String, Vec<OutgoingFile>> = parse_log(listing.as_bytes())?.into_iter().map(|commit| (commit.id, commit.files)).collect();
        for commit in &mut rest {
            if let Some(found) = files.remove(&commit.id) {
                commit.files = found;
            }
        }
        Ok(rest)
    }

    /// What `git log --stdin` is given, one revision a line: the selected commits to walk
    /// from, and (with a `^` before them) the commits to stop at.
    ///
    /// A commit between two selected ones is never an ancestor of every selected commit, so
    /// the walk can stop at the newest commits that are (their common ancestors). When one of
    /// the selected commits is itself under all the others, that is too early by one: it has
    /// to be listed, so the walk stops at its parents instead.
    fn span_revisions(&self, selected: &[&str]) -> Result<String, DomainError> {
        let common = self.common_ancestors(selected)?;
        let mut lines: Vec<String> = selected.iter().map(|id| id.to_string()).collect();
        match common.as_slice() {
            // `id^@` is git's way of saying "every parent of id": nothing, for a first commit.
            [only] if selected.contains(&only.as_str()) => lines.push(format!("^{only}^@")),
            _ => lines.extend(common.iter().map(|id| format!("^{id}"))),
        }
        Ok(lines.join("\n") + "\n")
    }

    /// The newest commits that every one of `ids` descends from (or is). Empty when they share
    /// no history.
    fn common_ancestors(&self, ids: &[&str]) -> Result<Vec<String>, DomainError> {
        let mut common: Vec<String> = Vec::new();
        // In chunks, each with the answer so far: a common ancestor of that answer and of the
        // next ids is one of them all. Where an answer is several commits (histories that
        // crossed) this may settle on an older commit than it need, which only lists more.
        for chunk in ids.chunks(MERGE_BASE_CHUNK) {
            let mut arguments = vec!["merge-base", "--octopus", "--all"];
            arguments.extend(common.iter().map(String::as_str));
            arguments.extend(chunk);
            let output = git_output(&self.repo_path, &arguments)?;
            let found: Vec<String> = String::from_utf8_lossy(&output.stdout).lines().map(|line| line.trim().to_string()).filter(|line| !line.is_empty()).collect();
            match output.status.code() {
                Some(0) => common = found,
                // 1 and not a word: no common ancestor, which is an answer and not a failure.
                Some(1) if output.stderr.is_empty() => return Ok(Vec::new()),
                _ => return Err(DomainError::Unknown(git_failure_text(&output))),
            }
        }
        Ok(common)
    }
}

/// A full commit id and nothing else: it is written into git's input beside `^`, where a
/// name, a range or an option would be read as something it is not.
fn require_full_id(id: &str) -> Result<(), DomainError> {
    if FULL_ID_LENGTHS.contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(DomainError::Unknown(format!("invalid commit: {id:?}")))
    }
}

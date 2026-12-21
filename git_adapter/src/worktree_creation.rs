//! Making a worktree: what stands in the way, found before git runs, and what is put right when
//! git stops half way. And the worktrees whose folder has gone.

use crate::command::{run_git, run_git_stdout};
use crate::worktree::{parse_worktree_porcelain, WorktreeRecord};
use crate::worktree_removal::same_folder;
use crate::{require_branch_name, unknown};
use core_domain::{DomainError, NewWorktree, WorktreeBranch, WorktreeFault};
use std::path::Path;

const LOCAL: &str = "refs/heads/";
/// How far `name-2`, `name-3` and so on are tried for a free folder.
const LAST_SUFFIX: u32 = 99;

/// Every worktree git has a record of, those whose folder is missing included.
pub(crate) fn records(repo_path: &str) -> Result<Vec<WorktreeRecord>, DomainError> {
    run_git_stdout(repo_path, &["worktree", "list", "--porcelain"]).map(|list| parse_worktree_porcelain(&list))
}

pub(crate) fn check(repo_path: &str, wanted: &NewWorktree) -> Result<Vec<WorktreeFault>, DomainError> {
    let records = records(repo_path)?;
    let mut faults: Vec<WorktreeFault> = branch_fault(repo_path, &wanted.branch, &records)?.into_iter().collect();
    faults.extend(folder_fault(&wanted.path, &records));
    Ok(faults)
}

fn branch_fault(
    repo_path: &str,
    branch: &WorktreeBranch,
    records: &[WorktreeRecord],
) -> Result<Option<WorktreeFault>, DomainError> {
    let name = branch.name();
    if name.trim().is_empty() {
        return Ok(Some(WorktreeFault::NoBranch));
    }
    let listed = run_git_stdout(repo_path, &["for-each-ref", "--format=%(refname)", LOCAL])?;
    let mut branches = listed.lines().filter_map(|line| line.strip_prefix(LOCAL));
    let start = match branch {
        WorktreeBranch::Existing(_) => {
            if !branches.any(|branch| branch == name) {
                return Ok(Some(WorktreeFault::NoSuchBranch(name.to_string())));
            }
            let held = records.iter().find(|record| record.branch.as_deref() == Some(name));
            return Ok(held.map(|record| {
                let (branch, path) = (name.to_string(), record.path.clone());
                if record.is_missing() {
                    WorktreeFault::HeldByMissing { branch, path }
                } else {
                    WorktreeFault::OpenAt { branch, path }
                }
            }));
        }
        WorktreeBranch::New { start, .. } => start.as_deref(),
        WorktreeBranch::Track { remote_branch, .. } => Some(remote_branch.as_str()),
    };
    if require_branch_name(name).is_err() || run_git(repo_path, &["check-ref-format", "--branch", name]).is_err() {
        return Ok(Some(WorktreeFault::BadBranchName(name.to_string())));
    }
    for other in branches {
        if stored_name(other) == stored_name(name) {
            return Ok(Some(WorktreeFault::BranchExists(other.to_string())));
        }
        if is_above(other, name) || is_above(name, other) {
            return Ok(Some(WorktreeFault::BranchClash { name: name.to_string(), other: other.to_string() }));
        }
    }
    Ok(match start {
        Some(start) if commit_at(repo_path, start).is_none() => Some(WorktreeFault::NoSuchStart(start.to_string())),
        None if commit_at(repo_path, "HEAD").is_none() => Some(WorktreeFault::NoCommits),
        _ => None,
    })
}

/// A branch's name as its file has it: Windows does not tell `Feature` from `feature`.
fn stored_name(name: &str) -> String {
    if cfg!(windows) { name.to_lowercase() } else { name.to_string() }
}

/// Whether `folder` would have to be a folder for `name` to be there.
fn is_above(folder: &str, name: &str) -> bool {
    stored_name(name).strip_prefix(&stored_name(folder)).is_some_and(|rest| rest.starts_with('/'))
}

fn commit_at(repo_path: &str, revision: &str) -> Option<String> {
    if revision.is_empty() || revision.starts_with('-') {
        return None;
    }
    run_git_stdout(repo_path, &["rev-parse", "--verify", "--quiet", &format!("{revision}^{{commit}}")]).ok()
}

fn folder_fault(path: &str, records: &[WorktreeRecord]) -> Option<WorktreeFault> {
    if path.trim().is_empty() {
        return Some(WorktreeFault::NoFolder);
    }
    let folder = Path::new(path);
    if !folder.is_absolute() || path.contains('\0') {
        return Some(WorktreeFault::FolderNotFull(path.to_string()));
    }
    if records.iter().any(|record| record.is_missing() && same_folder(Path::new(&record.path), folder)) {
        return Some(WorktreeFault::FolderRecorded(path.to_string()));
    }
    // The nearest thing on disk, going up: it must be a folder for git to make one in it.
    if let Some(there) = folder.ancestors().find(|above| above.exists()) {
        if !there.is_dir() {
            return Some(WorktreeFault::NotAFolder(there.to_string_lossy().into_owned()));
        }
    }
    if is_free(folder) {
        return None;
    }
    let plain = path.trim_end_matches(['/', '\\']);
    let free = (2..=LAST_SUFFIX).map(|number| format!("{plain}-{number}")).find(|other| {
        is_free(Path::new(other)) && !records.iter().any(|record| same_folder(Path::new(&record.path), Path::new(other)))
    });
    Some(WorktreeFault::FolderTaken { path: path.to_string(), free })
}

/// Not there, or an empty folder. One that cannot be read is not free.
fn is_free(folder: &Path) -> bool {
    !folder.exists() || std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none())
}

pub(crate) fn add(repo_path: &str, wanted: &NewWorktree) -> Result<Option<String>, DomainError> {
    if let Some(fault) = check(repo_path, wanted)?.first() {
        return Err(unknown(fault.message()));
    }
    let path = wanted.path.as_str();
    // `--no-track`: started from `origin/main`, git would otherwise have it track that branch.
    let (args, start) = match &wanted.branch {
        WorktreeBranch::Existing(name) => {
            return run_add(repo_path, path, &["worktree", "add", "--", path, name]).map_err(|error| failed(error, path, None));
        }
        WorktreeBranch::New { name, start } => {
            let start = start.as_deref().unwrap_or("HEAD");
            (["worktree", "add", "--no-track", "-b", name, "--", path, start], start)
        }
        WorktreeBranch::Track { name, remote_branch } => {
            (["worktree", "add", "--track", "-b", name, "--", path, remote_branch], remote_branch.as_str())
        }
    };
    let tip = commit_at(repo_path, start);
    run_add(repo_path, path, &args).map_err(|error| {
        // The check saw no such branch, so this attempt made it. If its tip has moved since,
        // something else is using it.
        let name = wanted.branch.name();
        let made = commit_at(repo_path, &format!("{LOCAL}{name}"));
        let kept = made.is_some() && (made != tip || run_git(repo_path, &["branch", "-D", "--", name]).is_err());
        failed(error, path, kept.then_some(name))
    })
}

/// Run `git worktree add`. When it fails and the worktree is there all the same, only a hook of
/// the repository failed: that is a warning.
fn run_add(repo_path: &str, path: &str, args: &[&str]) -> Result<Option<String>, DomainError> {
    let Err(error) = run_git(repo_path, args) else {
        return Ok(None);
    };
    let made = records(repo_path)?
        .iter()
        .any(|record| !record.is_missing() && same_folder(Path::new(&record.path), Path::new(path)));
    if made { Ok(Some(text_of(error))) } else { Err(error) }
}

fn text_of(error: DomainError) -> String {
    match error {
        DomainError::Unknown(text) => text,
        other => format!("{other:?}"),
    }
}

/// Git's words, then what is left behind.
fn failed(error: DomainError, path: &str, branch: Option<&str>) -> DomainError {
    let mut text = text_of(error);
    if let Some(branch) = branch {
        text.push_str(&format!("\nThe branch '{branch}' was made and is still there."));
    }
    if !is_free(Path::new(path)) {
        text.push_str(&format!("\nSome files are left in {path}."));
    }
    unknown(text)
}

/// The remote's default branch as `origin/main`; `origin` comes before any other remote.
pub(crate) fn default_start(repo_path: &str) -> Option<String> {
    let heads = run_git_stdout(repo_path, &["for-each-ref", "--format=%(symref:short)", "refs/remotes/*/HEAD"]).ok()?;
    let mut heads: Vec<&str> = heads.lines().filter(|head| !head.is_empty()).collect();
    heads.sort_by_key(|head| !head.starts_with("origin/"));
    heads.first().map(|head| (*head).to_string())
}

/// The record of the missing worktree at `path`, when it may be changed.
fn missing_record(repo_path: &str, path: &str) -> Result<WorktreeRecord, DomainError> {
    let record = records(repo_path)?
        .into_iter()
        .find(|record| same_folder(Path::new(&record.path), Path::new(path)))
        .ok_or_else(|| unknown(format!("Git has no worktree at {path}.")))?;
    if !record.is_missing() || !is_free(Path::new(path)) {
        return Err(unknown(format!("The folder {path} is there again, so nothing was changed.")));
    }
    if record.locked.is_some() {
        return Err(unknown("This worktree is locked. Unlock it first."));
    }
    Ok(record)
}

pub(crate) fn restore(repo_path: &str, path: &str) -> Result<(), DomainError> {
    let record = missing_record(repo_path, path)?;
    // One `--force` lets git use a folder it has a missing worktree recorded at.
    let args = match &record.branch {
        Some(branch) => ["worktree", "add", "--force", "--", &record.path, branch],
        None => ["worktree", "add", "--force", "--detach", &record.path, &record.head],
    };
    run_add(repo_path, path, &args).map(|_| ())
}

pub(crate) fn clear(repo_path: &str, path: &str) -> Result<(), DomainError> {
    let record = missing_record(repo_path, path)?;
    if record.branch.is_none() {
        let head = record.head.as_str();
        let loose = run_git_stdout(repo_path, &["rev-list", "--count", head, "--not", "--branches", "--remotes", "--tags"])?;
        if loose != "0" {
            let commits = if loose == "1" { "commit" } else { "commits" };
            return Err(unknown(format!(
                "This record is all that holds {loose} {commits}, up to {}. Create the worktree again to keep them.",
                head.get(..8).unwrap_or(head)
            )));
        }
    }
    run_git(repo_path, &["worktree", "remove", "--", &record.path])
}

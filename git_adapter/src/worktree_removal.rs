//! Removing a worktree: what it would delete for good, and what is left when git stops half way.
//!
//! `git worktree remove` checks only for uncommitted changes. It deletes ignored files and commits
//! made on a detached HEAD without a word, and when a file is held open it forgets the worktree
//! but leaves the folder.

use crate::command::{run_git, run_git_patch, run_git_stdout};
use crate::unknown;
use crate::worktree::require_worktree_path;
use core_domain::{DomainError, LooseCommit, WorktreeLosses, WorktreeRemoval};
use std::path::{Path, PathBuf};

/// Mode of a submodule's entry in the index.
const SUBMODULE_MODE: &str = "160000 ";

pub(crate) fn losses(path: &str) -> Result<WorktreeLosses, DomainError> {
    require_worktree_path(path)?;
    if !Path::new(path).exists() {
        return Ok(WorktreeLosses::default());
    }
    let mut found = WorktreeLosses::default();
    let status = run_git_patch(
        path,
        &["--no-optional-locks", "status", "--porcelain", "-z", "--untracked-files=normal", "--ignored=traditional"],
    )?;
    let status = String::from_utf8_lossy(&status);
    let mut entries = status.split('\0').filter(|entry| !entry.is_empty());
    while let Some(entry) = entries.next() {
        let Some((state, name)) = entry.split_at_checked(3) else { continue };
        // A renamed or copied file is followed by the name it had.
        if state.contains(['R', 'C']) {
            entries.next();
        }
        let list = if state.starts_with("!!") { &mut found.ignored } else { &mut found.uncommitted };
        list.push(name.to_string());
    }
    found.uncommitted.sort();
    found.ignored.sort();

    let index = run_git_patch(path, &["ls-files", "--stage", "-z"])?;
    found.submodules = String::from_utf8_lossy(&index)
        .split('\0')
        .filter(|entry| entry.starts_with(SUBMODULE_MODE))
        .filter_map(|entry| entry.split_once('\t').map(|(_, name)| name.to_string()))
        .collect();

    // A branch with no commit yet has nothing to lose, and nothing for `log` to read.
    if run_git(path, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok() {
        let log = run_git_stdout(
            path,
            &["log", "--format=%H %s", "--no-show-signature", "HEAD", "--not", "--branches", "--remotes", "--tags"],
        )?;
        found.commits = log
            .lines()
            .map(|line| {
                let (id, subject) = line.split_once(' ').unwrap_or((line, ""));
                LooseCommit { id: id.to_string(), subject: subject.to_string() }
            })
            .collect();
    }
    Ok(found)
}

pub(crate) fn remove(repo_path: &str, path: &str, force: bool) -> Result<WorktreeRemoval, DomainError> {
    require_worktree_path(path)?;
    let listed = || Ok::<_, DomainError>(recorded(repo_path)?.iter().any(|entry| same_folder(entry, Path::new(path))));
    let was_listed = listed()?;
    let args: &[&str] = if force {
        &["worktree", "remove", "--force", "--", path]
    } else {
        &["worktree", "remove", "--", path]
    };
    let removed = run_git(repo_path, args);
    if !was_listed || listed()? {
        removed?;
        return Err(unknown("Git still lists this worktree. Nothing more was done."));
    }
    // Git has let go of it, whatever it answered: only the folder is left to look at.
    if Path::new(path).exists() {
        return Ok(WorktreeRemoval::FolderLeft);
    }
    Ok(WorktreeRemoval::Done)
}

pub(crate) fn remove_leftover(repo_path: &str, path: &str) -> Result<(), DomainError> {
    require_worktree_path(path)?;
    let folder = Path::new(path);
    if !folder.is_absolute() {
        return Err(unknown("Only a full path can be deleted."));
    }
    let Ok(kind) = folder.symlink_metadata() else {
        return Ok(());
    };
    let refuse = |why: &str| Err(unknown(format!("{path} was not deleted: {why}")));
    if !kind.is_dir() {
        return refuse("it is not a folder.");
    }
    let real = folder.canonicalize().map_err(unknown)?;
    if real.parent().is_none() {
        return refuse("it is a whole drive.");
    }
    for worktree in recorded(repo_path)? {
        if worktree.canonicalize().is_ok_and(|worktree| worktree.starts_with(&real)) {
            return refuse("git uses it, or a worktree inside it.");
        }
    }
    let git_dir = run_git_stdout(repo_path, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    let git_dir = Path::new(&git_dir).canonicalize().map_err(unknown)?;
    if git_dir.starts_with(&real) || real.starts_with(&git_dir) {
        return refuse("it is part of the repository's own data.");
    }
    // What is left of a removed worktree has no `.git`, or one that points nowhere. Files a
    // repository tracks mean the folder is in use after all.
    if folder.join(".git").is_dir() || run_git_patch(path, &["ls-files", "-z"]).is_ok_and(|files| !files.is_empty()) {
        return refuse("a repository uses it.");
    }
    std::fs::remove_dir_all(folder)
        .map_err(|error| unknown(format!("The folder could not be deleted: {error}")))
}

/// Every worktree git has a record of, those whose folder is gone included.
fn recorded(repo_path: &str) -> Result<Vec<PathBuf>, DomainError> {
    let list = run_git_stdout(repo_path, &["worktree", "list", "--porcelain"])?;
    Ok(list.lines().filter_map(|line| line.strip_prefix("worktree ")).map(PathBuf::from).collect())
}

/// Whether two paths name one folder. Paths are compared as written when it is gone.
pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    if let (Ok(a), Ok(b)) = (a.canonicalize(), b.canonicalize()) {
        return a == b;
    }
    let plain = |path: &Path| {
        let text = path.to_string_lossy().replace('\\', "/");
        let text = text.trim_end_matches('/');
        if cfg!(windows) { text.to_lowercase() } else { text.to_string() }
    };
    plain(a) == plain(b)
}

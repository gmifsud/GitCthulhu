//! What a new worktree is asked for, and what stands in its way.
//! Design: `docs/superpowers/specs/2026-12-21-git-operations-and-worktrees-design.md`.

use crate::{Branch, Worktree};

/// A worktree to make: a new folder, with one branch checked out in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewWorktree {
    pub path: String,
    pub branch: WorktreeBranch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorktreeBranch {
    /// A local branch that is there already.
    Existing(String),
    /// A new branch that tracks nothing. `start` is where it begins; `None` is HEAD.
    New { name: String, start: Option<String> },
    /// A new local branch that starts at `remote_branch` (`origin/x`) and tracks it.
    Track { name: String, remote_branch: String },
}

impl WorktreeBranch {
    /// The local branch the worktree will be on.
    pub fn name(&self) -> &str {
        match self {
            Self::Existing(name) | Self::New { name, .. } | Self::Track { name, .. } => name,
        }
    }
}

impl NewWorktree {
    pub fn existing(path: &str, branch: &str) -> Self {
        Self { path: path.to_string(), branch: WorktreeBranch::Existing(branch.to_string()) }
    }

    pub fn new_branch(path: &str, name: &str, start: Option<&str>) -> Self {
        let branch = WorktreeBranch::New { name: name.to_string(), start: start.map(str::to_string) };
        Self { path: path.to_string(), branch }
    }
}

/// A worktree git still has a record of, whose folder is not there. It holds its branch. The
/// folder may only be on a drive that is not plugged in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingWorktree {
    pub path: String,
    /// `None` when its HEAD was on no branch.
    pub branch: Option<String>,
    /// The commit it was at.
    pub head: String,
    /// The reason it was locked with, which may be empty.
    pub locked: Option<String>,
}

/// What the New worktree dialog chooses from, read from one repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorktreeChoices {
    pub branches: Vec<Branch>,
    pub worktrees: Vec<Worktree>,
    pub missing: Vec<MissingWorktree>,
    /// The remote's default branch (`origin/main`), when the repository knows it.
    pub default_start: Option<String>,
}

/// Why a worktree cannot be made as asked. Found before git runs, so nothing has changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorktreeFault {
    NoBranch,
    /// Git does not allow this as a branch name.
    BadBranchName(String),
    NoSuchBranch(String),
    BranchExists(String),
    /// Git keeps a branch as a file, so `x` and `x/y` cannot both be there.
    BranchClash { name: String, other: String },
    NoSuchStart(String),
    NoCommits,
    /// The branch is checked out in the worktree at `path`.
    OpenAt { branch: String, path: String },
    /// The branch belongs to a worktree whose folder is missing.
    HeldByMissing { branch: String, path: String },
    NoFolder,
    FolderNotFull(String),
    /// `free` is a folder beside it that can be used.
    FolderTaken { path: String, free: Option<String> },
    /// Something that is not a folder is at `path`, or in the way to it.
    NotAFolder(String),
    /// Git has a record of a worktree here, and its folder is missing.
    FolderRecorded(String),
}

impl WorktreeFault {
    /// Whether it is the folder that has to change, and not the branch.
    pub fn is_folder(&self) -> bool {
        matches!(
            self,
            Self::NoFolder
                | Self::FolderNotFull(_)
                | Self::FolderTaken { .. }
                | Self::NotAFolder(_)
                | Self::FolderRecorded(_)
        )
    }

    pub fn message(&self) -> String {
        match self {
            Self::NoBranch => "Choose a branch.".to_string(),
            Self::BadBranchName(name) => format!("Git does not allow '{name}' as a branch name."),
            Self::NoSuchBranch(name) => format!("There is no branch '{name}' in this repository."),
            Self::BranchExists(name) => format!("There is already a branch '{name}'."),
            Self::BranchClash { name, other } => {
                format!("Git cannot have both '{name}' and '{other}': one is a folder of the other.")
            }
            Self::NoSuchStart(start) => format!("There is no commit, branch or tag '{start}' to start from."),
            Self::NoCommits => "This repository has no commits yet, so there is nothing to check out.".to_string(),
            Self::OpenAt { branch, path } => format!("'{branch}' is already open in {path}."),
            Self::HeldByMissing { branch, path } => {
                format!("'{branch}' belongs to the worktree at {path}, whose folder is missing.")
            }
            Self::NoFolder => "Choose a folder.".to_string(),
            Self::FolderNotFull(_) => "Give the whole path, from the drive.".to_string(),
            Self::FolderTaken { path, .. } => format!("{path} already has files in it. Git needs a new or empty folder."),
            Self::NotAFolder(path) => format!("{path} is a file, not a folder."),
            Self::FolderRecorded(path) => format!("Git already has a worktree at {path}, whose folder is missing."),
        }
    }
}

/// Characters Windows does not allow in a folder's name, and git does in a branch's.
const NOT_IN_FOLDERS: [char; 7] = ['<', '>', ':', '"', '|', '?', '*'];

/// Where a repository's worktrees go: beside it, in `name.worktrees`.
pub fn worktrees_folder(repository: &str) -> String {
    format!("{}.worktrees", repository.trim_end_matches(['/', '\\']))
}

/// The folder suggested for `branch`: under [`worktrees_folder`], each `/` a folder.
pub fn worktree_folder(repository: &str, branch: &str) -> String {
    let base = worktrees_folder(repository);
    let separator = if repository.contains('\\') { "\\" } else { "/" };
    let parts: Vec<String> = branch
        .split(['/', '\\'])
        // Windows drops a dot or a blank at the end of a name.
        .map(|part| part.trim().trim_end_matches('.').replace(NOT_IN_FOLDERS, "-"))
        .filter(|part| !part.is_empty())
        .collect();
    std::iter::once(base).chain(parts).collect::<Vec<_>>().join(separator)
}

/// The repository of `listed` that `path` belongs to by its place (inside it, or inside its
/// worktrees folder), when that is not `chosen`.
pub fn folder_of_another<'a>(path: &str, chosen: &str, listed: &'a [String]) -> Option<&'a str> {
    let plain = |path: &str| path.replace('\\', "/").trim_end_matches('/').to_lowercase();
    let path = format!("{}/", plain(path));
    let holds = |repository: &str| {
        [plain(repository), plain(&worktrees_folder(repository))].iter().any(|folder| path.starts_with(&format!("{folder}/")))
    };
    if holds(chosen) {
        return None;
    }
    listed.iter().map(String::as_str).find(|repository| holds(repository))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_gets_a_folder_for_each_part_beside_its_repository() {
        assert_eq!(
            worktree_folder("D:\\Repos\\ISL\\ISL-Frontend", "feature/23542-Eyesel"),
            "D:\\Repos\\ISL\\ISL-Frontend.worktrees\\feature\\23542-Eyesel"
        );
        assert_eq!(worktree_folder("/r/app/", "fix"), "/r/app.worktrees/fix");
    }

    #[test]
    fn a_name_windows_cannot_store_is_changed_in_the_folder() {
        assert_eq!(worktree_folder("D:\\app", "fix|this/v1."), "D:\\app.worktrees\\fix-this\\v1");
    }

    #[test]
    fn a_folder_of_another_repository_names_it() {
        let listed = ["D:\\ISL\\Backend".to_string(), "D:\\ISL\\Frontend".to_string()];
        let of = |path: &str| folder_of_another(path, "D:\\ISL\\Frontend", &listed);
        assert_eq!(of("D:\\ISL\\Backend.worktrees\\x"), Some("D:\\ISL\\Backend"));
        assert_eq!(of("d:/isl/backend/x"), Some("D:\\ISL\\Backend"));
        assert_eq!(of("D:\\ISL\\Frontend.worktrees\\x"), None);
        assert_eq!(of("D:\\ISL\\Backend-2\\x"), None);
    }
}

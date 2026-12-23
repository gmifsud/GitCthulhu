//! The history of one file.

use crate::{Commit, DomainError};

/// A commit that changed a file, and what the file was called in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCommit {
    pub commit: Commit,
    /// The file's name in this commit: its diff has to be asked for under this one.
    pub path: String,
    /// The name it had before, when this commit renamed it.
    pub renamed_from: Option<String>,
}

/// A file's commits, newest first, one page at a time.
/// Made by [`crate::GitRepository::file_history`]. A page shorter than asked means the history
/// has ended; every page after that is empty. Dropping it stops the read.
pub trait FileHistoryCursor: Send {
    fn next_page(&mut self, count: usize) -> Result<Vec<FileCommit>, DomainError>;
}

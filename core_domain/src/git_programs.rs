//! Which git the app runs.

use crate::DomainError;

/// A git on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitProgram {
    pub path: String,
    /// As git says it, such as `2.47.1.windows.1`.
    pub version: String,
}

/// Port: the git that every git command runs. Blocking: call it off the UI thread.
pub trait GitPrograms: Send + Sync {
    /// The gits that are found by themselves; the first is the one used when none is chosen.
    fn here(&self) -> Vec<String>;
    fn in_use(&self) -> Result<GitProgram, DomainError>;
    /// Use the git at `path` from now on, or with "" the first one found. A program that is not
    /// git is refused, and the one in use stays.
    fn choose(&self, path: &str) -> Result<GitProgram, DomainError>;
}

//! What the question about deleting a branch is asked with.

/// What deleting a local branch would do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchDeletion {
    pub name: String,
    /// The commit it is at: nothing is deleted once it is another one.
    pub tip: String,
    /// The branch it follows, such as `origin/feature/x`, when that is there.
    pub upstream: Option<String>,
    /// It follows a branch that is no longer there: often one merged on the server.
    pub upstream_gone: bool,
    /// The commits that no other branch, remote branch or tag holds, newest first, each as
    /// "abc1234 Subject". Only the first [`Self::LISTED`]; `only_here_count` counts them all.
    pub only_here: Vec<String>,
    pub only_here_count: usize,
    /// The folder of the worktree that is on it. It cannot be deleted then.
    pub worktree: Option<String>,
}

impl BranchDeletion {
    pub const LISTED: usize = 10;
}

/// What came of deleting a branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchRemoval {
    Removed,
    /// It is at another commit than the user was shown, so nothing was deleted.
    Moved,
}

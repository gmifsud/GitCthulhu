//! What the questions about a remote and its branches are asked with.

/// What deleting a branch on its remote would do, as of the last fetch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteBranchDeletion {
    pub remote: String,
    /// The branch's own name there, such as `feature/x`.
    pub branch: String,
    /// The commit last seen at its tip: the delete is refused once it is another one.
    pub tip: String,
    /// The branch a clone of the remote starts on. It is not deleted from here.
    pub is_default: bool,
    /// The commits no other branch holds, newest first, each as "abc1234 Subject". Only the
    /// first [`Self::LISTED`]; `only_there_count` counts them all.
    pub only_there: Vec<String>,
    pub only_there_count: usize,
    /// The branch of that name here can go too: HEAD has all of it, and no worktree is on it.
    pub local_can_go: bool,
}

impl RemoteBranchDeletion {
    pub const LISTED: usize = 10;
}

/// A remote as the configuration has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteInfo {
    pub name: String,
    /// As it is written. It may carry a password or a token, so it is not for the screen as it
    /// stands.
    pub address: String,
    /// Where pushes go when that is somewhere else.
    pub push_address: Option<String>,
    /// How many of its branches the last fetch left here.
    pub branches: usize,
    /// The local branches that follow one of its branches.
    pub followers: Vec<String>,
}

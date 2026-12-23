//! Who last changed each line of a file.

/// A version of a file: its name in a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileVersion {
    pub commit: String,
    pub path: String,
}

/// A commit that wrote lines of a blamed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameCommit {
    pub id: String,
    pub author: String,
    pub timestamp: i64,
    /// The first line of its message.
    pub subject: String,
    /// What the file was called in it.
    pub path: String,
    /// The file just before this commit. `None` when the commit made the file.
    pub before: Option<FileVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameLine {
    /// Which of [`Blame::commits`] wrote it. `None`: not committed yet.
    pub commit: Option<usize>,
    /// Without its line end.
    pub text: String,
}

/// A whole file, line by line, with the commit each line comes from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Blame {
    pub commits: Vec<BlameCommit>,
    pub lines: Vec<BlameLine>,
}

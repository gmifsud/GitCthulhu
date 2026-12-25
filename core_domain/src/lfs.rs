//! What the Git LFS dialog shows.
//! Design: `docs/superpowers/specs/2026-12-25-git-lfs-design.md`.

/// The attributes file `git lfs track` and `git lfs untrack` write when run at the top of the
/// working tree. Only its patterns can be stopped from here.
pub const LFS_TOP_ATTRIBUTES: &str = ".gitattributes";

/// A pattern whose files go to LFS, such as `*.psd`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LfsPattern {
    pub pattern: String,
    /// The attributes file that names it, from the top of the working tree.
    pub source: String,
}

impl LfsPattern {
    pub fn at_the_top(&self) -> bool {
        self.source == LFS_TOP_ATTRIBUTES
    }
}

/// How Git LFS stands in a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LfsFound {
    /// The version of git-lfs on this machine, or `None` when it is not installed. Then the
    /// rest is empty.
    pub version: Option<String>,
    /// Whether git is told to run git-lfs on these files and the hook that sends them on a push
    /// is in place.
    pub set_up: bool,
    pub patterns: Vec<LfsPattern>,
    /// The LFS files of the commit that is checked out.
    pub files: u64,
    /// Their size together, in bytes.
    pub bytes: u64,
    /// How many of them are not on this machine yet: the working tree has a pointer for each.
    pub waiting: u64,
}

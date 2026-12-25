//! What Clean up shows before it runs, and what it is run with.
//! Design: `docs/superpowers/specs/2026-12-25-clean-up-design.md`.

/// How much the object store holds, as `git count-objects -v` says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StoreSize {
    /// Objects that are each a file of their own.
    pub loose: u64,
    pub packs: u64,
    /// Loose objects, packs and what git calls garbage together, in KiB.
    pub kib: u64,
}

/// A local copy of a remote branch, such as `origin/feature/x`, whose branch is gone from the
/// remote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StaleBranch {
    pub name: String,
    /// The commit it is at. It is dropped only while it is still there, and the commit is how
    /// the branch is made again.
    pub tip: String,
}

/// What Clean up would work on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanUpFound {
    pub size: StoreSize,
    /// The copies that could go, or why the remotes could not be asked.
    pub stale: Result<Vec<StaleBranch>, String>,
}

impl Default for CleanUpFound {
    fn default() -> Self {
        Self { size: StoreSize::default(), stale: Ok(Vec::new()) }
    }
}

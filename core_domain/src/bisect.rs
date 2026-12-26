//! Bisect: finding the commit that broke something, by marking commits good or bad.
//! Design: `docs/superpowers/specs/2026-12-26-bisect-design.md`.

/// What the user says of the commit that is checked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BisectMark {
    /// It still worked.
    Good,
    /// It is broken.
    Bad,
    /// It cannot be tested, so git picks another near it.
    Skip,
}

impl BisectMark {
    pub fn label(self) -> &'static str {
        match self {
            Self::Good => "Good",
            Self::Bad => "Bad",
            Self::Skip => "Skip",
        }
    }
}

/// A commit, as far as Bisect shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BisectCommit {
    pub id: String,
    pub subject: String,
}

/// A bisect that is under way in this working tree, however it was started.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BisectRun {
    /// The branch, or the commit, that was checked out when it started and that stopping
    /// returns to.
    pub started_on: String,
    /// The commit checked out now: the one to test.
    pub testing: BisectCommit,
    /// Roughly how many more commits are to be tested after this one. `None` until both a good
    /// and a bad commit are marked.
    pub steps_left: Option<u64>,
    /// What was marked so far, oldest first.
    pub marked: Vec<(BisectMark, BisectCommit)>,
    /// The answer, once git has it. Nothing more is marked then.
    pub first_bad: Option<BisectCommit>,
}

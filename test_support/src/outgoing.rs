//! Fakes for the Outgoing window's reads: what a branch would push, and two versions of a file.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use core_domain::{CommitSpan, DiffTexts, DomainError, Incoming, IncomingBasis, Outgoing, OutgoingBasis, OutgoingDiff, OutgoingOpener, OutgoingReads, OutgoingSide};

/// The left and right side one `outgoing_diff` was asked for.
pub type AskedSides = (Option<OutgoingSide>, Option<OutgoingSide>);

/// A fake [`OutgoingReads`] that answers with clones of its `*_result` fields and notes what
/// it was asked.
///
/// The window is given a boxed copy of the reads by the opener, so every field is shared
/// (`Arc`) between a clone and the original: a test keeps one, changes an answer through it
/// (`*reads.outgoing_result.lock().unwrap() = …`) and reads the asks from it.
#[derive(Clone)]
pub struct FakeOutgoingReads {
    pub outgoing_result: Arc<Mutex<Result<Outgoing, DomainError>>>,
    pub outgoing_diff_result: Arc<Mutex<Result<OutgoingDiff, DomainError>>>,
    /// What `incoming` answers: a `main` that follows nothing until a test says otherwise.
    pub incoming_result: Arc<Mutex<Result<Incoming, DomainError>>>,
    /// The branch of every `incoming`, oldest first.
    pub incoming_asks: Arc<Mutex<Vec<Option<String>>>>,
    /// The branch of every `outgoing`, oldest first.
    pub outgoing_asks: Arc<Mutex<Vec<Option<String>>>>,
    /// The two sides of every `outgoing_diff`, oldest first.
    pub outgoing_diff_asks: Arc<Mutex<Vec<AskedSides>>>,
    /// What `commit_span` answers: an empty, complete span until a test says otherwise.
    pub commit_span_result: Arc<Mutex<Result<CommitSpan, DomainError>>>,
    /// The selected ids of every `commit_span`, oldest first.
    pub commit_span_asks: Arc<Mutex<Vec<Vec<String>>>>,
}

impl FakeOutgoingReads {
    /// Nothing outgoing on a `main` without a remote, and two empty texts.
    pub fn ok() -> Self {
        Self::with(Outgoing { branch: Some("main".to_string()), basis: OutgoingBasis::NoRemote, cut: false, commits: Vec::new() })
    }

    /// Reads that list `outgoing`.
    pub fn with(outgoing: Outgoing) -> Self {
        let diff = OutgoingDiff { texts: DiffTexts::Text { left: Some(String::new()), right: Some(String::new()) }, hunks: Vec::new() };
        Self {
            outgoing_result: Arc::new(Mutex::new(Ok(outgoing))),
            outgoing_diff_result: Arc::new(Mutex::new(Ok(diff))),
            incoming_result: Arc::new(Mutex::new(Ok(Incoming {
                branch: Some("main".to_string()),
                basis: IncomingBasis::NoUpstream,
                cut: false,
                commits: Vec::new(),
                ahead: 0,
                fetched_at: None,
            }))),
            incoming_asks: Arc::default(),
            outgoing_asks: Arc::default(),
            outgoing_diff_asks: Arc::default(),
            commit_span_result: Arc::new(Mutex::new(Ok(CommitSpan { commits: Vec::new(), complete: true }))),
            commit_span_asks: Arc::default(),
        }
    }
}

impl OutgoingReads for FakeOutgoingReads {
    fn outgoing(&self, branch: Option<&str>) -> Result<Outgoing, DomainError> {
        self.outgoing_asks.lock().unwrap().push(branch.map(str::to_string));
        self.outgoing_result.lock().unwrap().clone()
    }

    fn incoming(&self, branch: Option<&str>) -> Result<Incoming, DomainError> {
        self.incoming_asks.lock().unwrap().push(branch.map(str::to_string));
        self.incoming_result.lock().unwrap().clone()
    }

    fn outgoing_diff(&self, left: Option<&OutgoingSide>, right: Option<&OutgoingSide>) -> Result<OutgoingDiff, DomainError> {
        self.outgoing_diff_asks.lock().unwrap().push((left.cloned(), right.cloned()));
        self.outgoing_diff_result.lock().unwrap().clone()
    }

    fn commit_span(&self, selected: &[String]) -> Result<CommitSpan, DomainError> {
        self.commit_span_asks.lock().unwrap().push(selected.to_vec());
        self.commit_span_result.lock().unwrap().clone()
    }
}

/// A fake [`OutgoingOpener`]: every worktree opens onto a clone of `reads`, or is refused.
pub struct FakeOutgoingOpener {
    pub reads: FakeOutgoingReads,
    /// Set to refuse every `open` with these words.
    pub open_refusal: Option<String>,
    /// Every worktree `open` was asked for, oldest first.
    pub opened: Mutex<Vec<PathBuf>>,
}

impl FakeOutgoingOpener {
    pub fn ok() -> Self {
        Self::with(FakeOutgoingReads::ok())
    }

    /// An opener onto `reads`; keep a clone of them to change answers and see what was asked.
    pub fn with(reads: FakeOutgoingReads) -> Self {
        Self { reads, open_refusal: None, opened: Mutex::default() }
    }
}

impl OutgoingOpener for FakeOutgoingOpener {
    fn open(&self, worktree: &Path) -> Result<Box<dyn OutgoingReads>, DomainError> {
        self.opened.lock().unwrap().push(worktree.to_path_buf());
        match &self.open_refusal {
            Some(why) => Err(DomainError::Unknown(why.clone())),
            None => Ok(Box::new(self.reads.clone())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opened_reads_share_their_answers_and_asks_with_the_test() {
        let opener = FakeOutgoingOpener::ok();
        let reads = opener.open(Path::new("somewhere")).expect("opens");

        assert_eq!(reads.outgoing(Some("topic")).expect("reads").commits, Vec::new());
        *opener.reads.outgoing_result.lock().unwrap() = Err(DomainError::Unknown("no".to_string()));

        assert_eq!(reads.outgoing(None), Err(DomainError::Unknown("no".to_string())));
        assert_eq!(*opener.reads.outgoing_asks.lock().unwrap(), vec![Some("topic".to_string()), None]);
        assert_eq!(*opener.opened.lock().unwrap(), vec![PathBuf::from("somewhere")]);
    }

    #[test]
    fn a_span_is_answered_and_its_ask_noted() {
        let reads = FakeOutgoingReads::ok();
        let selected = vec!["a".to_string(), "b".to_string()];

        assert_eq!(reads.commit_span(&selected), Ok(CommitSpan { commits: Vec::new(), complete: true }));
        *reads.commit_span_result.lock().unwrap() = Err(DomainError::Unknown("no".to_string()));

        assert_eq!(reads.clone().commit_span(&selected[..1]), Err(DomainError::Unknown("no".to_string())));
        assert_eq!(*reads.commit_span_asks.lock().unwrap(), vec![selected.clone(), selected[..1].to_vec()]);
    }

    #[test]
    fn a_refusing_opener_says_why() {
        let opener = FakeOutgoingOpener { open_refusal: Some("locked".to_string()), ..FakeOutgoingOpener::ok() };
        // `err()`: the reads themselves cannot be printed, so `expect_err` is not to be had.
        assert_eq!(opener.open(Path::new("somewhere")).err(), Some(DomainError::Unknown("locked".to_string())));
    }
}

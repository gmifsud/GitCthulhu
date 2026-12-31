//! The Outgoing window: a separate process (Cthulhu Resolve in `outgoing-window` mode) that
//! lists the commits a branch would push, the files they touch and one file's comparison.
//! GitCthulhu feeds it JSON lines as it does the diff window, with a protocol of its own.
//!
//! This file is the contract between the git reads, the window's plumbing and the window:
//! types and traits only. The rules that work on them are in `outgoing_compare.rs`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{DiffTexts, DomainError, FileStatus, Hunk, WindowFile, WindowHunk};

/// The protocol version both sides say in `hello`.
pub const OUTGOING_WINDOW_PROTOCOL: u32 = 2;

/// Which way the commits of a list would move: out with a push, or in with a pull. One window
/// shows either; version 1 of the protocol knew `Outgoing` alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDirection {
    #[default]
    Outgoing,
    Incoming,
}

/// The most commits a list holds. One more is asked for, to know the list was cut.
pub const OUTGOING_LIMIT: usize = 1000;

/// Which commits count as outgoing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OutgoingBasis {
    /// The branch has an upstream that still exists: the commits it lacks (`upstream..branch`).
    /// `name` is its short name, such as `origin/main`.
    Upstream { name: String },
    /// No upstream, or one that is gone: the commits on no remote branch at all.
    NoRemote,
}

/// One file a commit changed, against its first parent (a root commit: against nothing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingFile {
    pub path: String,
    /// Where a renamed file was before this commit.
    pub old_path: Option<String>,
    /// `Added`, `Modified`, `Deleted` or `Renamed` only. A copy is `Added`; a change of type
    /// is `Modified`.
    pub status: FileStatus,
}

/// One outgoing commit with the files it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingCommit {
    /// The full id.
    pub id: String,
    /// Full ids, first parent first. A parent may lie outside the list.
    pub parent_ids: Vec<String>,
    /// The first line of the message.
    pub summary: String,
    pub author: String,
    /// Seconds since the epoch, the author's date.
    pub time: i64,
    pub files: Vec<OutgoingFile>,
}

/// What a branch would push. `commits` are newest first, every child before its parents
/// (`--topo-order`), at most [`OUTGOING_LIMIT`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    /// The branch's short name; `None` on a detached `HEAD`.
    pub branch: Option<String>,
    pub basis: OutgoingBasis,
    /// More than [`OUTGOING_LIMIT`] commits are outgoing; the oldest are left out.
    pub cut: bool,
    pub commits: Vec<OutgoingCommit>,
}

/// Why an [`Incoming`] list holds what it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IncomingBasis {
    /// The branch has an upstream that still exists: the commits the branch lacks
    /// (`branch..upstream`), as of the last fetch. `name` is its short name.
    Upstream { name: String },
    /// The branch follows no remote branch (or `HEAD` is on no branch): nothing can come in.
    NoUpstream,
    /// The branch follows `name`, and that remote branch is no longer there.
    Gone { name: String },
}

/// What a pull would bring into a branch, as of the last fetch. `commits` are newest first,
/// every child before its parents, at most [`OUTGOING_LIMIT`]: the same commits, read the same
/// way, as an [`Outgoing`] list with its two ends swapped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    /// The branch's short name; `None` on a detached `HEAD`.
    pub branch: Option<String>,
    pub basis: IncomingBasis,
    /// More than [`OUTGOING_LIMIT`] commits are incoming; the oldest are left out.
    pub cut: bool,
    pub commits: Vec<OutgoingCommit>,
    /// How many commits the branch has that its upstream lacks: above 0, the two have
    /// diverged and a pull will merge or rebase.
    pub ahead: usize,
    /// When the repository was last fetched, in seconds since the epoch, if that is known: the
    /// list is as of then.
    pub fetched_at: Option<i64>,
}

/// The most commits a [`CommitSpan`] reads with their files.
pub const SPAN_LIMIT: usize = 1000;

/// Several commits picked in the history, and every commit between them: what
/// `outgoing_files` and `outgoing_comparison` need to show the selection as one change.
///
/// `commits` are newest first, every child before its parents, each with the files it changed
/// against its first parent (renames paired), and always hold every selected commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitSpan {
    pub commits: Vec<OutgoingCommit>,
    /// `false` when the span holds more than [`SPAN_LIMIT`] commits. The commits after the
    /// first [`SPAN_LIMIT`] are then listed without their files, unless they are selected: the
    /// files and the two sides of a comparison are still right, but the unselected commits
    /// inside a comparison are not all named.
    pub complete: bool,
}

/// One version of a file: `path` as it was named at `revision` (a full commit id).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingSide {
    pub revision: String,
    pub path: String,
}

/// The two versions of one file that a selection of commits compares, worked out by
/// `outgoing_compare::comparison`. A `None` side is a version that does not exist: the left of
/// a file the selection added, the right of one it deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingComparison {
    pub left: Option<OutgoingSide>,
    pub right: Option<OutgoingSide>,
    /// Commits that are not selected but whose change to the file is inside the comparison.
    pub unselected_included: Vec<String>,
    /// Selected commits that touch the file but are on another line of history than `right`,
    /// so their change is not in the comparison.
    pub selected_left_out: Vec<String>,
}

/// The texts of a comparison and the hunks between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingDiff {
    pub texts: DiffTexts,
    /// Empty unless `texts` is `Text`.
    pub hunks: Vec<Hunk>,
}

/// Reads for the Outgoing window, for one repository or worktree. Reads only: nothing here
/// changes the repository.
pub trait OutgoingReads: Send + Sync {
    /// The outgoing commits of `branch` (a local branch's short name), or of `HEAD` for `None`.
    fn outgoing(&self, branch: Option<&str>) -> Result<Outgoing, DomainError>;

    /// The incoming commits of `branch` (a local branch's short name), or of `HEAD` for `None`.
    ///
    /// The default is a branch without an upstream, for reads that know no remote.
    fn incoming(&self, _branch: Option<&str>) -> Result<Incoming, DomainError> {
        Ok(Incoming { branch: None, basis: IncomingBasis::NoUpstream, cut: false, commits: Vec::new(), ahead: 0, fetched_at: None })
    }

    /// The texts of the two sides and their hunks. Both `None` is an error.
    fn outgoing_diff(&self, left: Option<&OutgoingSide>, right: Option<&OutgoingSide>) -> Result<OutgoingDiff, DomainError>;

    /// The commits `selected` (full ids, in any order) and every commit between them, for a
    /// selection of several commits in the history. Nothing selected is an empty span.
    ///
    /// The default is an empty span, for reads that cannot walk the history.
    fn commit_span(&self, _selected: &[String]) -> Result<CommitSpan, DomainError> {
        Ok(CommitSpan { commits: Vec::new(), complete: true })
    }
}

/// Opens the reads for the worktree at a path. The window keeps what this gives, so it does
/// not depend on a tab being loaded.
pub trait OutgoingOpener: Send + Sync {
    fn open(&self, worktree: &Path) -> Result<Box<dyn OutgoingReads>, DomainError>;
}

/// How the graph's lines cross one commit's row, in lanes counted from 0 at the left.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingLanes {
    /// The lane the commit's dot is on.
    pub node: u32,
    /// Lanes whose line comes from the row above and ends at the dot.
    pub up: Vec<u32>,
    /// Lanes a line leaves the dot on, towards the row below.
    pub down: Vec<u32>,
    /// Lanes whose line passes the row without touching the dot.
    pub through: Vec<u32>,
}

/// One row of the window's commit list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingRow {
    pub id: String,
    pub summary: String,
    pub author: String,
    pub time: i64,
    /// More than one parent.
    pub merge: bool,
    pub lanes: OutgoingLanes,
}

/// GitCthulhu to the Outgoing window. `list` numbers the `Outgoing` a message belongs to;
/// `selection` and `path` repeat what the window asked with, so it can drop a late answer.
// A handful exist at a time, so the large ones cost nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToOutgoing {
    /// A new list. The window selects every commit that was selected before and is still
    /// there, or all of them the first time, and answers with `SelectCommits`.
    Outgoing {
        list: u64,
        /// The repository's name, as tabs show it.
        repository: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        basis: OutgoingBasis,
        cut: bool,
        /// The widest row's count of lanes.
        lanes: u32,
        commits: Vec<OutgoingRow>,
        /// `Incoming`: the commits are what a pull would bring, and `basis` names the upstream
        /// they are on (`NoRemote`: the branch follows none).
        #[serde(default)]
        direction: ReviewDirection,
        /// Incoming only: the upstream the branch follows, when that remote branch is gone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gone_upstream: Option<String>,
        /// Incoming only: how many commits the branch has that its upstream lacks.
        #[serde(default)]
        ahead: u32,
        /// Incoming only: when the repository was last fetched, in seconds since the epoch.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fetched_at: Option<i64>,
    },
    /// The files of the selection, each once, sorted by path.
    Files { list: u64, selection: u64, files: Vec<WindowFile> },
    /// One file's comparison. The fields from `repository` to `hunks` mean what they do in the
    /// diff window's `show`; every hunk's `actions` is empty, as the window is read-only.
    Show {
        list: u64,
        selection: u64,
        repository: String,
        path: String,
        status: FileStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        old_path: Option<String>,
        left_revision: String,
        right_revision: String,
        can_open: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cannot_open_reason: Option<String>,
        left_text: String,
        right_text: String,
        left_absent: bool,
        right_absent: bool,
        hunks: Vec<WindowHunk>,
        /// Said above the code for as long as the file is on show, such as
        /// "Includes 2 commits not selected". Left out when there is nothing to say.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
        /// The commits `note` is about, for the list to mark.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        marked: Vec<String>,
    },
    /// In place of the code: a binary file, one too large, a read that failed.
    Placeholder { list: u64, selection: u64, path: String, text: String },
    /// The colours of the code of the `Show` for this list, selection and file, sent after it
    /// once they are worked out. Until then the window colours the code itself.
    Colours {
        list: u64,
        selection: u64,
        path: String,
        #[serde(flatten)]
        colours: crate::CodeColours,
    },
    /// A line for the status bar.
    Status { text: String },
    /// As the diff window's `settings`.
    Settings(crate::WindowSettings),
    Close,
}

/// The Outgoing window to GitCthulhu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromOutgoing {
    Hello { protocol: u32 },
    /// The selection changed. `selection` is the window's own count, one higher each time.
    SelectCommits { list: u64, selection: u64, ids: Vec<String> },
    /// The user picked a file of the selection's tree.
    PickFile { list: u64, selection: u64, path: String },
    /// Open the working copy of `path` in the user's editor, at the 1-based `line`.
    OpenFile { path: String, line: u32 },
    /// Read the list again: the Refresh button, or the window came to the front.
    Refresh,
    /// As the diff window's: read, and not acted on.
    SetFontSize { size: u8 },
    /// The user flipped Wrap in the window (it already wraps, or not, as `wrap` says).
    SetWrap { wrap: bool },
    Closed,
}

/// Both ends of a started Outgoing window.
pub type OutgoingWindowLink = (Box<dyn OutgoingWindowSender>, Box<dyn OutgoingWindowReceiver>);

/// Finds and starts the Outgoing window.
pub trait OutgoingWindowLauncher: Send + Sync {
    /// Whether Cthulhu Resolve is built and can be started.
    fn found(&self) -> bool;
    /// Starts the window and blocks until its `hello`. A protocol mismatch, or a copy too old
    /// to know the mode, is an `Err` saying the copy is out of date.
    fn launch(&self) -> Result<OutgoingWindowLink, DomainError>;
}

/// Writes to the window. Dropping it closes the window's stdin, which closes the window.
pub trait OutgoingWindowSender: Send {
    fn send(&mut self, message: &ToOutgoing) -> Result<(), DomainError>;
}

/// Reads from the window.
pub trait OutgoingWindowReceiver: Send {
    /// Blocks for the next message; `None` at the end of the stream.
    fn receive(&mut self) -> Option<Result<FromOutgoing, DomainError>>;
}

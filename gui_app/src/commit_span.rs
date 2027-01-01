//! Several commits selected in the history, shown as one change: the files they touch in the
//! tree, and one net diff per file in the Diff pane.
//!
//! The rules of what a click selects are in `commit_marks.rs`; what the files and a file's two
//! sides are is `core_domain`'s (`outgoing_files`, `outgoing_comparison`), shared with the
//! Outgoing window so both agree. This file is the wiring: the reads, off the UI thread, and
//! what the views draw from them.
//!
//! The selected commit (the one clicked last) keeps its own patch in `session.patches`, read as
//! before, because the separate Diff window still follows only that commit. What the pane and
//! the tree show for the whole selection is kept here, beside it.

use std::collections::HashSet;

use core_domain::{
    outgoing_comparison, ChangeKind, CommitSpan, DiffTexts, DomainError, FileStatus, OutgoingComparison, OutgoingDiff, Patch,
    WindowFile, SPAN_LIMIT,
};
use iced::Task;

use crate::app::{GitApp, Message};
use crate::commit_marks::{is_marked, pick, CommitMarks, Pick};
use crate::history_index::ids_between;
use crate::jobs::error_message;
use crate::outgoing_window::Reads;
use crate::selection::{short_hash, Selection};
use crate::session::{SessionKey, WorktreeSession};

/// The reason beside an action that needs one commit, while several are selected.
pub(crate) const SELECT_ONE: &str = "Select one commit";
/// The Diff pane, with several commits selected and no file picked yet.
pub(crate) const PICK_A_FILE: &str = "Select a file to see its change across the selected commits.";
/// A file the selection both added and deleted, or one no selected commit changed.
const NOT_IN_SELECTION: &str = "The selected commits do not change this file.";
/// A file whose first and last versions across the selection are the same.
const NO_NET_CHANGE: &str = "No difference in this file from before the selected commits to after them.";
/// The most commits the details panel lists; the rest are counted under them.
pub(crate) const LISTED_COMMITS: usize = 100;

/// What is kept for a selection of several commits.
#[derive(Debug, Clone)]
pub(crate) struct SpanView {
    /// The selected ids, sorted: what the reads were asked for. An answer for other ids is late
    /// and is dropped.
    pub(crate) ids: Vec<String>,
    /// The span is being read.
    pub(crate) pending: bool,
    /// Why the span could not be read, as shown to the user.
    pub(crate) error: Option<String>,
    pub(crate) read: Option<SpanRead>,
    /// The file picked in the tree.
    pub(crate) shown: Option<SpanFile>,
}

/// A span as it was read, with what the views need worked out once (ADR 0007).
#[derive(Debug, Clone)]
pub(crate) struct SpanRead {
    /// The reads the span came from, kept for its files' diffs.
    pub(crate) reads: Reads,
    pub(crate) span: CommitSpan,
    /// The files of the selection, each once, sorted by path.
    pub(crate) files: Vec<WindowFile>,
    /// The selected commits, newest first, for the details panel.
    pub(crate) picked: Vec<PickedCommit>,
}

/// One selected commit, as the details panel lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PickedCommit {
    pub(crate) id: String,
    pub(crate) summary: String,
    pub(crate) author: String,
    pub(crate) time: i64,
}

/// The file on show in the Diff pane and what its diff holds.
#[derive(Debug, Clone)]
pub(crate) struct SpanFile {
    pub(crate) path: String,
    /// The two versions compared, and the commits folded in or left out.
    pub(crate) comparison: OutgoingComparison,
    pub(crate) pending: bool,
    pub(crate) error: Option<String>,
    /// The net diff, once read.
    pub(crate) patch: Option<Patch>,
}

/// A line above a file's diff that says what the diff holds besides, or without, what was
/// selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Notice {
    pub(crate) text: String,
    /// The commits the line names, as full ids.
    pub(crate) ids: Vec<String>,
    /// Each id is a button that adds its commit to the selection.
    pub(crate) adds: bool,
}

/// The selected ids in one order, whatever order they were clicked in: the key of a span.
pub(crate) fn span_key(marked: &[String]) -> Vec<String> {
    let mut ids = marked.to_vec();
    ids.sort();
    ids
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The tree's heading: "N files in M commits".
pub(crate) fn tree_header(files: usize, commits: usize) -> String {
    format!("{} in {}", count(files, "file", "files"), count(commits, "commit", "commits"))
}

/// The lines above a file's diff. Empty when the diff holds exactly what was selected.
pub(crate) fn notices(comparison: &OutgoingComparison, complete: bool) -> Vec<Notice> {
    let mut lines = Vec::new();
    let included = &comparison.unselected_included;
    if !included.is_empty() {
        lines.push(Notice {
            text: format!("Includes {} you did not select: ", count(included.len(), "commit", "commits")),
            ids: included.clone(),
            adds: true,
        });
    }
    let left_out = &comparison.selected_left_out;
    if !left_out.is_empty() {
        lines.push(Notice {
            text: format!("Not shown: {} on another line: ", count(left_out.len(), "selected commit", "selected commits")),
            ids: left_out.clone(),
            adds: false,
        });
    }
    if !complete {
        lines.push(Notice {
            text: format!("The selection spans more than {SPAN_LIMIT} commits; unselected commits inside it are not all listed."),
            ids: Vec::new(),
            adds: false,
        });
    }
    lines
}

/// The selected commits of `span`, newest first.
fn picked(span: &CommitSpan, ids: &[String]) -> Vec<PickedCommit> {
    let selected: HashSet<&str> = ids.iter().map(String::as_str).collect();
    span.commits
        .iter()
        .filter(|commit| selected.contains(commit.id.as_str()))
        .map(|commit| PickedCommit { id: commit.id.clone(), summary: commit.summary.clone(), author: commit.author.clone(), time: commit.time })
        .collect()
}

/// The earliest and the latest date among `picked`.
pub(crate) fn date_range(picked: &[PickedCommit]) -> Option<(i64, i64)> {
    let first = picked.iter().map(|commit| commit.time).min()?;
    let last = picked.iter().map(|commit| commit.time).max()?;
    Some((first, last))
}

/// Each author among `picked` once, in the order they first appear.
pub(crate) fn authors(picked: &[PickedCommit]) -> Vec<&str> {
    let mut seen = HashSet::new();
    picked.iter().map(|commit| commit.author.as_str()).filter(|author| seen.insert(*author)).collect()
}

fn change_kind(status: FileStatus) -> ChangeKind {
    match status {
        FileStatus::Added => ChangeKind::Added,
        FileStatus::Modified => ChangeKind::Modified,
        FileStatus::Deleted => ChangeKind::Deleted,
        FileStatus::Renamed => ChangeKind::Renamed,
        FileStatus::Untracked => ChangeKind::Untracked,
        FileStatus::Conflicted => ChangeKind::Conflicted,
    }
}

/// Opens the worktree's reads and reads the span of `ids`, with its files. Blocking.
pub(crate) fn read_span(opener: &dyn core_domain::OutgoingOpener, worktree: &str, ids: &[String]) -> Result<SpanRead, DomainError> {
    let reads = Reads(std::sync::Arc::from(opener.open(std::path::Path::new(worktree))?));
    let span = reads.0.commit_span(ids)?;
    let files = core_domain::outgoing_files(&span.commits, ids);
    let picked = picked(&span, ids);
    Ok(SpanRead { reads, span, files, picked })
}

impl SpanView {
    /// What the Diff pane says in place of a diff, when it has none to draw.
    pub(crate) fn pane_note(&self) -> Option<&str> {
        if self.pending {
            return Some("Loading…");
        }
        if let Some(error) = &self.error {
            return Some(error);
        }
        match &self.shown {
            None => Some(PICK_A_FILE),
            Some(file) if file.pending => Some("Loading…"),
            Some(file) => match (&file.error, &file.patch) {
                (Some(error), _) => Some(error),
                (None, None) => Some(PICK_A_FILE),
                // Changed and changed back, say: the two ends are the same text.
                (None, Some(patch)) if patch.hunks.is_empty() && !patch.binary => Some(NO_NET_CHANGE),
                (None, Some(_)) => None,
            },
        }
    }

    /// The lines above the diff on show.
    pub(crate) fn notices(&self) -> Vec<Notice> {
        match (&self.read, &self.shown) {
            (Some(read), Some(file)) => notices(&file.comparison, read.span.complete),
            _ => Vec::new(),
        }
    }
}

impl WorktreeSession {
    /// What the Diff pane draws: the selection's patches, or with several commits selected the
    /// one net diff of the file picked in the tree.
    pub(crate) fn pane_patches(&self) -> &[Patch] {
        if self.marked_commits().is_none() {
            return self.diff_files();
        }
        let patch = self.commit_span.as_ref().and_then(|span| span.shown.as_ref()).and_then(|file| file.patch.as_ref());
        patch.map_or(&[], std::slice::from_ref)
    }

    /// Numbers what the Diff pane shows, for reads made for it: a read for a diff that has been
    /// replaced since is dropped.
    pub(crate) fn pane_generation(&self) -> u64 {
        self.patch_generation.wrapping_add(self.span_serial)
    }

    /// With several commits selected and a file's diff on show: the short ids of its two sides
    /// and its two names, the old one first. `None` on a side is a version that does not exist.
    pub(crate) fn span_sides(&self) -> Option<[Option<(String, String)>; 2]> {
        self.marked_commits()?;
        let file = self.commit_span.as_ref()?.shown.as_ref()?;
        file.patch.as_ref()?;
        let side = |side: &Option<core_domain::OutgoingSide>| {
            side.as_ref().map(|side| (short_hash(&side.revision).to_string(), side.path.clone()))
        };
        Some([side(&file.comparison.left), side(&file.comparison.right)])
    }
}

impl GitApp {
    /// A row of the history was picked: `how` says with which keys held.
    pub(crate) fn pick_commit(&mut self, clicked: String, how: Pick) -> Task<Message> {
        let Some(session) = self.active_session() else {
            return Task::none();
        };
        let primary = match &session.selection {
            Some(Selection::Commit { id }) => Some(id.as_str()),
            _ => None,
        };
        let (marks, primary) = {
            let index = session.history_index.borrow();
            pick(&session.commit_marks, primary, &clicked, how, |a, b| index.as_ref().and_then(|index| ids_between(index, a, b)))
        };
        match primary {
            Some(id) => self.select(Selection::Commit { id }, marks),
            // A Ctrl+click took out the only commit selected: nothing in the history is.
            None => self.update(Message::ShowWorkingTree),
        }
    }

    /// A commit named above a diff is added to the selection. The commit clicked last stays the
    /// one the details and the Diff window follow.
    pub(crate) fn mark_commit(&mut self, id: String) -> Task<Message> {
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        let Some(Selection::Commit { id: primary }) = &session.selection else {
            return Task::none();
        };
        if session.marked_commits().is_none() || is_marked(&session.commit_marks, Some(primary), &id) {
            return Task::none();
        }
        // Before the last: the last is the one clicked last.
        let at = session.commit_marks.marked.len() - 1;
        session.commit_marks.marked.insert(at, id);
        self.start_patch()
    }

    /// Escape with several commits selected: back to the one clicked last.
    pub(crate) fn collapse_commit_marks(&mut self) -> Option<Task<Message>> {
        // A dialog, a menu, the palette or Settings is over the window: Escape is theirs.
        if self.modal_open() || self.palette.is_some() || self.settings_panel.open {
            return None;
        }
        let session = self.active_session()?;
        session.marked_commits()?;
        let Some(Selection::Commit { id }) = session.selection.clone() else {
            return None;
        };
        let marks = CommitMarks { marked: Vec::new(), anchor: Some(id.clone()) };
        Some(self.select(Selection::Commit { id }, marks))
    }

    /// The menu for a right click on a commit's row. On one of several selected commits it is
    /// the menu of them all; on any other row the selection becomes that row first, so what
    /// the menu acts on is what is highlighted.
    pub(crate) fn commit_menu_target(
        &mut self,
        target: crate::context_menu::ContextTarget,
    ) -> (crate::context_menu::ContextTarget, Task<Message>) {
        use crate::context_menu::ContextTarget;
        let ContextTarget::Commit { id, .. } = &target else {
            return (target, Task::none());
        };
        let Some(session) = self.active_session() else {
            return (target, Task::none());
        };
        let Some(marked) = session.marked_commits() else {
            return (target, Task::none());
        };
        if !marked.contains(id) {
            let picked = self.pick_commit(id.clone(), Pick::Plain);
            return (target, picked);
        }
        // In the history's order, newest first, as they are read on screen. One pass over the
        // loaded commits, on a click.
        let marked: HashSet<&str> = marked.iter().map(String::as_str).collect();
        let commits = session
            .state
            .commits
            .iter()
            .filter(|commit| marked.contains(commit.id.as_str()))
            .map(|commit| (commit.id.clone(), crate::commit_panel::split_message(&commit.message).0.to_string()))
            .collect();
        (ContextTarget::Commits { commits }, Task::none())
    }

    /// Reads what the Diff pane and the tree show for the several commits selected in the tab
    /// in front. Called by `start_patch`, which has already asked for the selected commit's
    /// own patch.
    pub(crate) fn start_span(&mut self) -> Task<Message> {
        let opener = std::sync::Arc::clone(&self.outgoing.opener);
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        let Some(marked) = session.marked_commits() else {
            session.commit_span = None;
            return Task::none();
        };
        let ids = span_key(marked);
        if let Some(span) = session.commit_span.as_ref().filter(|span| span.ids == ids && span.error.is_none()) {
            // The same commits again, after git was read: what is on show stays. A file whose
            // diff was let go (the tab was away) is read again.
            let again = span.shown.as_ref().filter(|file| file.patch.is_none() && !file.pending && file.error.is_none());
            return match again.map(|file| file.path.clone()) {
                Some(path) => self.show_span_file(path),
                None => Task::none(),
            };
        }
        session.span_serial = session.span_serial.wrapping_add(1);
        session.blame = None;
        session.commit_span = Some(SpanView { ids: ids.clone(), pending: true, error: None, read: None, shown: None });
        let key = session.key();
        let worktree = session.path.clone();
        let asked = ids.clone();
        Task::perform(crate::jobs::read_span_in_background(opener, worktree, ids), move |result| Message::SpanRead {
            session: key.clone(),
            ids: asked.clone(),
            result,
        })
    }

    /// The span asked for by [`Self::start_span`] was read, or why not.
    pub(crate) fn span_read(&mut self, key: SessionKey, ids: Vec<String>, result: Result<SpanRead, DomainError>) -> Task<Message> {
        let front = self.active_session().is_some_and(|session| session.id == key.id);
        let Some(session) = self.session_mut_for(&key) else {
            return Task::none();
        };
        // Another selection was made since: its own answer is on its way.
        let Some(span) = session.commit_span.as_mut().filter(|span| span.ids == ids && span.pending) else {
            return Task::none();
        };
        span.pending = false;
        let read = match result {
            Ok(read) => read,
            Err(error) => {
                span.error = Some(error_message(&error));
                session.focused_diff_path = None;
                return Task::none();
            }
        };
        // The file that was on show stays on show when the new selection still changes it.
        let kept = session.focused_diff_path.take().filter(|path| read.files.iter().any(|file| file.path == *path));
        span.read = Some(read);
        match kept {
            Some(path) if front => self.show_span_file(path),
            _ => Task::none(),
        }
    }

    /// A file of the several selected commits was picked in the tree: read its one net diff.
    pub(crate) fn show_span_file(&mut self, path: String) -> Task<Message> {
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        let key = session.key();
        let Some(span) = session.commit_span.as_mut() else {
            return Task::none();
        };
        let Some(read) = &span.read else {
            return Task::none();
        };
        session.focused_diff_path = Some(path.clone());
        session.diff_change = None;
        session.blame = None;
        session.span_serial = session.span_serial.wrapping_add(1);
        // Another diff: what was kept of the last one counts in lines that are gone.
        session.diff_lines_limit = crate::session::DIFF_LINES_PER_PAGE;
        session.diff_folds = Default::default();
        session.diff_colours = Default::default();
        session.diff_selection = None;
        session.diff_columns.first = 0;
        let Some(comparison) = outgoing_comparison(&read.span.commits, &span.ids, &path) else {
            let nothing = OutgoingComparison { left: None, right: None, unselected_included: Vec::new(), selected_left_out: Vec::new() };
            span.shown = Some(SpanFile { path, comparison: nothing, pending: false, error: Some(NOT_IN_SELECTION.to_string()), patch: None });
            return Task::none();
        };
        let reads = read.reads.clone();
        let ids = span.ids.clone();
        span.shown = Some(SpanFile { path: path.clone(), comparison: comparison.clone(), pending: true, error: None, patch: None });
        Task::perform(crate::jobs::read_span_diff_in_background(reads, comparison), move |result| Message::SpanDiffRead {
            session: key.clone(),
            ids: ids.clone(),
            path: path.clone(),
            result,
        })
    }

    /// The diff asked for by [`Self::show_span_file`] was read, or why not.
    pub(crate) fn span_diff_read(&mut self, key: SessionKey, ids: Vec<String>, path: String, result: Result<OutgoingDiff, DomainError>) -> Task<Message> {
        let front = self.active_session().is_some_and(|session| session.id == key.id);
        let Some(session) = self.session_mut_for(&key) else {
            return Task::none();
        };
        let Some(span) = session.commit_span.as_mut().filter(|span| span.ids == ids) else {
            return Task::none();
        };
        let status = span.read.as_ref().and_then(|read| read.files.iter().find(|file| file.path == path)).map(|file| file.status);
        // Another file was picked since, or none is.
        let Some(file) = span.shown.as_mut().filter(|file| file.path == path && file.pending) else {
            return Task::none();
        };
        file.pending = false;
        match result {
            Ok(OutgoingDiff { texts: DiffTexts::TooLarge, .. }) => file.error = Some(crate::diff_window::TOO_LARGE.to_string()),
            Ok(OutgoingDiff { texts, hunks }) => {
                let old_path = file.comparison.left.as_ref().map(|left| left.path.clone()).filter(|old| *old != path);
                file.patch = Some(Patch {
                    path,
                    hunks,
                    binary: texts == DiffTexts::Binary,
                    kind: status.map_or(ChangeKind::Modified, change_kind),
                    old_path,
                });
            }
            Err(error) => file.error = Some(error_message(&error)),
        }
        session.diff_offset = 0.0;
        if !front {
            return Task::none();
        }
        let scroll = self.scroll_diff(crate::diff_select::Surface::Pane, 0.0);
        let read = self.read_shown_file(crate::diff_select::Surface::Pane);
        Task::batch([scroll, read])
    }

    /// The tree's file was let go of (Escape): the pane asks for a file again.
    pub(crate) fn clear_span_file(&mut self) {
        if let Some(session) = self.active_session_mut() {
            if let Some(span) = session.commit_span.as_mut() {
                span.shown = None;
                session.span_serial = session.span_serial.wrapping_add(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ListKeyName;
    use core_domain::{Hunk, OutgoingCommit, OutgoingFile, OutgoingSide};
    use std::sync::Arc;
    use test_support::{FakeGitRepository, FakeOutgoingOpener, FakeOutgoingReads, FakeOutgoingWindow};

    // Full ids, newest first: the history as the list draws it.
    const E: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    const D: &str = "dddddddddddddddddddddddddddddddddddddddd";
    const C: &str = "cccccccccccccccccccccccccccccccccccccccc";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const DRAWN: [&str; 5] = [E, D, C, B, A];

    struct Fixture {
        app: GitApp,
        opener: Arc<FakeOutgoingOpener>,
    }

    fn commit(id: &str, parent: Option<&str>) -> core_domain::Commit {
        core_domain::Commit {
            id: id.to_string(),
            parent_ids: parent.into_iter().map(str::to_string).collect(),
            author: "Ada".to_string(),
            message: format!("subject of {}", &id[..1]),
            timestamp: 1_700_000_000,
        }
    }

    /// An app on a history of five commits in a line, E the newest, drawn in that order.
    fn fixture() -> Fixture {
        let window = Arc::new(FakeOutgoingWindow::new(true));
        let opener = Arc::new(FakeOutgoingOpener::with(FakeOutgoingReads::ok()));
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.set_outgoing_window(window as crate::OutgoingWindowKeeper, Arc::clone(&opener) as crate::OutgoingOpenerKeeper);
        app.session_mut().state.commits = vec![commit(E, Some(D)), commit(D, Some(C)), commit(C, Some(B)), commit(B, Some(A)), commit(A, None)];
        *app.session().history_index.borrow_mut() = Some(crate::history_index::index_of(&DRAWN));
        Fixture { app, opener }
    }

    fn press(app: &mut GitApp, id: &str, modifiers: iced::keyboard::Modifiers) {
        let _ = app.update(Message::ModifiersChanged(modifiers));
        let _ = app.update(Message::CommitPressed(id.to_string()));
        let _ = app.update(Message::ModifiersChanged(iced::keyboard::Modifiers::default()));
    }

    fn click(app: &mut GitApp, id: &str) {
        press(app, id, iced::keyboard::Modifiers::default());
    }

    fn ctrl_click(app: &mut GitApp, id: &str) {
        press(app, id, iced::keyboard::Modifiers::COMMAND);
    }

    fn arrow(app: &mut GitApp, key: ListKeyName, shift: bool) {
        let _ = app.update(Message::ListKey { key, shift });
    }

    fn marked(app: &GitApp) -> Vec<&str> {
        app.session().marked_commits().unwrap_or_default().iter().map(String::as_str).collect()
    }

    fn primary(app: &GitApp) -> Option<&str> {
        match &app.session().selection {
            Some(Selection::Commit { id }) => Some(id.as_str()),
            _ => None,
        }
    }

    fn touched(id: &str, parent: &str, paths: &[&str]) -> OutgoingCommit {
        OutgoingCommit {
            id: id.to_string(),
            parent_ids: vec![parent.to_string()],
            summary: format!("subject of {}", &id[..1]),
            author: if id == D { "Grace".to_string() } else { "Ada".to_string() },
            time: 1_700_000_000 + i64::from(id.as_bytes()[0]),
            files: paths.iter().map(|path| OutgoingFile { path: (*path).to_string(), old_path: None, status: FileStatus::Modified }).collect(),
        }
    }

    /// D, C and B in a line, each changing `a.txt`; D also changes `b.txt`.
    fn three_in_a_line() -> CommitSpan {
        CommitSpan { commits: vec![touched(D, C, &["a.txt", "b.txt"]), touched(C, B, &["a.txt"]), touched(B, A, &["a.txt"])], complete: true }
    }

    /// The answer the app is waiting for, read as the job would and handed back.
    fn answer_span(fixture: &mut Fixture) {
        let session = fixture.app.session();
        let ids = session.commit_span.as_ref().expect("a span was asked for").ids.clone();
        let result = read_span(fixture.opener.as_ref(), &session.path, &ids);
        let _ = fixture.app.update(Message::SpanRead { session: session.key(), ids, result });
    }

    fn answer_diff(fixture: &mut Fixture, path: &str) {
        let session = fixture.app.session();
        let span = session.commit_span.as_ref().expect("a span");
        let file = span.shown.as_ref().expect("a file was picked");
        let result = span.read.as_ref().expect("read").reads.0.outgoing_diff(file.comparison.left.as_ref(), file.comparison.right.as_ref());
        let _ = fixture.app.update(Message::SpanDiffRead { session: session.key(), ids: span.ids.clone(), path: path.to_string(), result });
    }

    /// D and B selected, their span read: C lies between them, unselected.
    fn two_apart() -> Fixture {
        let mut fixture = fixture();
        *fixture.opener.reads.commit_span_result.lock().expect("unpoisoned") = Ok(three_in_a_line());
        click(&mut fixture.app, D);
        ctrl_click(&mut fixture.app, B);
        answer_span(&mut fixture);
        fixture
    }

    #[test]
    fn ctrl_click_marks_two() {
        let mut fixture = fixture();
        click(&mut fixture.app, D);
        assert!(marked(&fixture.app).is_empty(), "one commit is the plain selection");
        ctrl_click(&mut fixture.app, B);

        assert_eq!(marked(&fixture.app), [D, B]);
        assert_eq!(primary(&fixture.app), Some(B), "the last clicked is the selected commit");
        let mut asked = vec![B.to_string(), D.to_string()];
        asked.sort();
        assert_eq!(fixture.app.session().commit_span.as_ref().map(|span| span.ids.clone()), Some(asked), "their span is asked for, by sorted ids");

        ctrl_click(&mut fixture.app, B);
        assert!(marked(&fixture.app).is_empty(), "a second Ctrl+click takes it out");
        assert_eq!(primary(&fixture.app), Some(D));
        assert!(fixture.app.session().commit_span.is_none());
    }

    #[test]
    fn shift_click_marks_the_rows_between() {
        let mut fixture = fixture();
        click(&mut fixture.app, D);
        press(&mut fixture.app, A, iced::keyboard::Modifiers::SHIFT);
        assert_eq!(marked(&fixture.app), [D, C, B, A]);
        assert_eq!(primary(&fixture.app), Some(A));
    }

    #[test]
    fn shift_down_twice_marks_three() {
        let mut fixture = fixture();
        click(&mut fixture.app, D);
        arrow(&mut fixture.app, ListKeyName::Down, true);
        arrow(&mut fixture.app, ListKeyName::Down, true);
        assert_eq!(marked(&fixture.app), [D, C, B]);
        assert_eq!(primary(&fixture.app), Some(B));

        arrow(&mut fixture.app, ListKeyName::Up, true);
        assert_eq!(marked(&fixture.app), [D, C], "Shift+Up gives a row back");
    }

    #[test]
    fn escape_keeps_the_last_clicked() {
        let mut fixture = fixture();
        click(&mut fixture.app, D);
        ctrl_click(&mut fixture.app, B);
        let _ = fixture.app.update(Message::Escape);

        assert!(marked(&fixture.app).is_empty());
        assert_eq!(primary(&fixture.app), Some(B));
        assert!(fixture.app.session().commit_span.is_none());
    }

    #[test]
    fn a_plain_arrow_collapses() {
        let mut fixture = fixture();
        click(&mut fixture.app, D);
        arrow(&mut fixture.app, ListKeyName::Down, true);
        arrow(&mut fixture.app, ListKeyName::Down, false);

        assert!(marked(&fixture.app).is_empty());
        assert_eq!(primary(&fixture.app), Some(B), "one row down from the last one");
    }

    #[test]
    fn a_stale_span_answer_is_dropped() {
        let mut fixture = fixture();
        click(&mut fixture.app, D);
        ctrl_click(&mut fixture.app, B);
        let key = fixture.app.session().key();
        let late = fixture.app.session().commit_span.as_ref().expect("asked").ids.clone();
        ctrl_click(&mut fixture.app, A);

        *fixture.opener.reads.commit_span_result.lock().expect("unpoisoned") = Ok(three_in_a_line());
        let result = read_span(fixture.opener.as_ref(), &key.path, &late);
        let _ = fixture.app.update(Message::SpanRead { session: key, ids: late, result });

        let span = fixture.app.session().commit_span.as_ref().expect("the newer span");
        assert!(span.read.is_none(), "the answer for two commits is not shown for three");
        assert!(span.pending, "the newer read is still awaited");
    }

    #[test]
    fn the_tree_counts_the_files_and_the_commits() {
        let fixture = two_apart();
        let span = fixture.app.session().commit_span.as_ref().expect("a span");
        let read = span.read.as_ref().expect("read");
        assert_eq!(read.files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), ["a.txt", "b.txt"]);
        assert_eq!(tree_header(read.files.len(), span.ids.len()), "2 files in 2 commits");
        assert_eq!(tree_header(1, 3), "1 file in 3 commits");
        // The app's own read runs on its thread beside the one this test made, so there may be two.
        let asks = fixture.opener.reads.commit_span_asks.lock().expect("unpoisoned").clone();
        assert!(asks.contains(&span.ids) && asks.iter().all(|ask| ask.len() == 2), "{asks:?}");
        let opened = fixture.opener.opened.lock().expect("unpoisoned").clone();
        assert!(!opened.is_empty() && opened.iter().all(|path| path.as_path() == std::path::Path::new(&fixture.app.session().path)), "{opened:?}");
    }

    #[test]
    fn a_file_shows_one_net_diff_and_names_the_commit_between() {
        let mut fixture = two_apart();
        *fixture.opener.reads.outgoing_diff_result.lock().expect("unpoisoned") = Ok(OutgoingDiff {
            texts: DiffTexts::Text { left: Some("one\n".into()), right: Some("two\n".into()) },
            hunks: vec![Hunk { header: "@@ -1 +1 @@".into(), lines: Vec::new() }],
        });
        let _ = fixture.app.update(Message::FocusDiffPath("a.txt".into()));
        assert_eq!(fixture.app.session().commit_span.as_ref().and_then(SpanView::pane_note), Some("Loading…"));
        answer_diff(&mut fixture, "a.txt");

        let session = fixture.app.session();
        let side = |revision: &str| Some(OutgoingSide { revision: revision.to_string(), path: "a.txt".to_string() });
        // Asked by the app's own read as well as by this test's, each for the same two sides.
        let asks = fixture.opener.reads.outgoing_diff_asks.lock().expect("unpoisoned").clone();
        assert!(!asks.is_empty() && asks.iter().all(|ask| *ask == (side(A), side(D))), "from before the oldest to the newest: {asks:?}");
        assert_eq!(session.pane_patches().len(), 1, "one diff for the file");
        assert_eq!(session.pane_patches()[0].hunks.len(), 1);
        assert_eq!(session.pane_patches()[0].path, "a.txt");
        let span = session.commit_span.as_ref().expect("a span");
        assert_eq!(span.pane_note(), None);
        assert_eq!(
            span.notices(),
            vec![Notice { text: "Includes 1 commit you did not select: ".into(), ids: vec![C.to_string()], adds: true }]
        );

        // The name above the diff is a button: it adds the commit, and the file stays on show.
        let _ = fixture.app.update(Message::MarkCommit(C.to_string()));
        assert_eq!(marked(&fixture.app), [D, C, B]);
        assert_eq!(primary(&fixture.app), Some(B), "the last clicked stays the selected commit");
        answer_span(&mut fixture);
        answer_diff(&mut fixture, "a.txt");
        let span = fixture.app.session().commit_span.as_ref().expect("a span");
        assert_eq!(span.shown.as_ref().map(|file| file.path.as_str()), Some("a.txt"));
        assert!(span.notices().is_empty(), "nothing is folded in any more");
    }

    #[test]
    fn a_file_no_unselected_commit_touched_has_no_notice() {
        let mut fixture = two_apart();
        let _ = fixture.app.update(Message::FocusDiffPath("b.txt".into()));
        answer_diff(&mut fixture, "b.txt");
        assert!(fixture.app.session().commit_span.as_ref().expect("a span").notices().is_empty());
    }

    #[test]
    fn the_notices_name_what_is_folded_in_and_what_is_left_out() {
        let comparison = OutgoingComparison {
            left: None,
            right: None,
            unselected_included: vec![C.to_string(), B.to_string()],
            selected_left_out: vec![A.to_string()],
        };
        let lines = notices(&comparison, true);
        assert_eq!(
            lines,
            vec![
                Notice { text: "Includes 2 commits you did not select: ".into(), ids: vec![C.to_string(), B.to_string()], adds: true },
                Notice { text: "Not shown: 1 selected commit on another line: ".into(), ids: vec![A.to_string()], adds: false },
            ]
        );
        let two_out = OutgoingComparison { unselected_included: Vec::new(), selected_left_out: vec![A.to_string(), B.to_string()], ..comparison };
        assert_eq!(notices(&two_out, true)[0].text, "Not shown: 2 selected commits on another line: ");
        let exact = OutgoingComparison { selected_left_out: Vec::new(), ..two_out };
        assert!(notices(&exact, true).is_empty(), "a diff of exactly what was selected says nothing");
    }

    #[test]
    fn a_span_over_the_limit_says_not_all_are_listed() {
        let mut fixture = fixture();
        *fixture.opener.reads.commit_span_result.lock().expect("unpoisoned") = Ok(CommitSpan { complete: false, ..three_in_a_line() });
        click(&mut fixture.app, D);
        ctrl_click(&mut fixture.app, B);
        answer_span(&mut fixture);
        let _ = fixture.app.update(Message::FocusDiffPath("b.txt".into()));
        answer_diff(&mut fixture, "b.txt");

        let lines = fixture.app.session().commit_span.as_ref().expect("a span").notices();
        assert_eq!(
            lines.last().map(|line| line.text.as_str()),
            Some("The selection spans more than 1000 commits; unselected commits inside it are not all listed.")
        );
    }

    #[test]
    fn a_span_that_cannot_be_read_says_why() {
        let mut fixture = fixture();
        *fixture.opener.reads.commit_span_result.lock().expect("unpoisoned") =
            Err(DomainError::Unknown("the selected commits are more than 100000 commits apart".into()));
        click(&mut fixture.app, D);
        ctrl_click(&mut fixture.app, B);
        answer_span(&mut fixture);

        let span = fixture.app.session().commit_span.as_ref().expect("a span");
        let said = span.error.as_deref().expect("the error is kept to be shown");
        assert!(said.contains("more than 100000 commits apart"), "{said}");
        assert_eq!(span.pane_note(), Some(said), "the Diff pane says it too");
        assert!(!span.pending);
    }

    #[test]
    fn a_diff_that_cannot_be_read_says_why() {
        let mut fixture = two_apart();
        *fixture.opener.reads.outgoing_diff_result.lock().expect("unpoisoned") = Err(DomainError::Unknown("no such object".into()));
        let _ = fixture.app.update(Message::FocusDiffPath("a.txt".into()));
        answer_diff(&mut fixture, "a.txt");
        let span = fixture.app.session().commit_span.as_ref().expect("a span");
        assert!(span.pane_note().is_some_and(|note| note.contains("no such object")));
        assert!(fixture.app.session().pane_patches().is_empty());
    }

    #[test]
    fn selecting_anything_but_a_commit_clears_the_marks() {
        let mut fixture = fixture();
        click(&mut fixture.app, D);
        ctrl_click(&mut fixture.app, B);
        let _ = fixture.app.update(Message::Select(Selection::Branch { name: "main".into(), current: true }));

        let session = fixture.app.session();
        assert_eq!(session.commit_marks, CommitMarks::default());
        assert!(session.commit_span.is_none());

        // And a commit selected some other way than by its row is one commit alone.
        click(&mut fixture.app, D);
        ctrl_click(&mut fixture.app, B);
        let _ = fixture.app.update(Message::Select(Selection::Commit { id: C.into() }));
        assert!(fixture.app.session().commit_marks.marked.is_empty());
        assert_eq!(fixture.app.session().commit_marks.anchor.as_deref(), Some(C));
    }

    #[test]
    fn a_history_reload_drops_the_marked_commits_that_are_gone() {
        let mut fixture = fixture();
        click(&mut fixture.app, D);
        ctrl_click(&mut fixture.app, C);
        ctrl_click(&mut fixture.app, B);

        // B, the selected one, is gone: the latest marked that is left takes its place.
        fixture.app.session_mut().state.commits.retain(|commit| commit.id != B);
        fixture.app.session_mut().reconcile_selection();
        assert_eq!(marked(&fixture.app), [D, C]);
        assert_eq!(primary(&fixture.app), Some(C));

        // One left: it is the plain selection.
        fixture.app.session_mut().state.commits.retain(|commit| commit.id != C);
        fixture.app.session_mut().reconcile_selection();
        assert!(fixture.app.session().commit_marks.marked.is_empty());
        assert_eq!(primary(&fixture.app), Some(D));
    }

    #[test]
    fn a_right_click_on_a_marked_commit_offers_copies_and_greys_the_rest() {
        use crate::context_menu::{context_actions, ContextActionKind, ContextTarget, ListFacts, PageLink};
        let mut fixture = fixture();
        click(&mut fixture.app, D);
        ctrl_click(&mut fixture.app, B);
        let row = |id: &str| ContextTarget::Commit { id: id.to_string(), subject: String::new(), parents: 1 };
        let _ = fixture.app.update(Message::OpenContextMenu { target: row(B) });

        let target = fixture.app.context_menu.as_ref().expect("a menu").target.clone();
        assert_eq!(
            target,
            ContextTarget::Commits { commits: vec![(D.to_string(), "subject of d".to_string()), (B.to_string(), "subject of b".to_string())] }
        );
        let actions = context_actions(&target, &[], &[], None, false, false, ListFacts::default(), &PageLink::NotAsked, &[]);
        let copy = |label: &str| actions.iter().find(|action| action.label == label).map(|action| (action.enabled, action.kind.clone()));
        assert_eq!(copy("Copy ids"), Some((true, ContextActionKind::CopyText { text: format!("{D}\n{B}") })));
        assert_eq!(copy("Copy subjects"), Some((true, ContextActionKind::CopyText { text: "subject of d\nsubject of b".to_string() })));
        let greyed: Vec<&str> = actions.iter().filter(|action| !action.enabled).map(|action| action.label.as_str()).collect();
        assert!(!greyed.is_empty());
        for label in &greyed {
            assert!(label.ends_with("(Select one commit)"), "{label}");
        }
        for wanted in ["Cherry-pick", "Revert", "Reset", "New tag"] {
            assert!(greyed.iter().any(|label| label.starts_with(wanted)), "{wanted} is offered, greyed");
        }
        // Nothing but the two copies can be pressed, and a greyed row carries no action on a commit.
        assert_eq!(actions.iter().filter(|action| action.enabled).count(), 2);
        assert!(actions.iter().all(|action| matches!(action.kind, ContextActionKind::CopyText { .. })));

        // A right click on a row outside the selection is about that row alone.
        let _ = fixture.app.update(Message::CloseContextMenu);
        let _ = fixture.app.update(Message::OpenContextMenu { target: row(A) });
        assert_eq!(fixture.app.context_menu.as_ref().map(|menu| menu.target.clone()), Some(row(A)));
        assert!(marked(&fixture.app).is_empty());
        assert_eq!(primary(&fixture.app), Some(A));
    }

    #[test]
    fn cherry_pick_revert_and_reset_do_not_run_on_several_commits() {
        for ask in [Message::AskCherryPick, Message::AskRevert, Message::AskReset] {
            let mut fixture = fixture();
            click(&mut fixture.app, D);
            ctrl_click(&mut fixture.app, B);
            let _ = fixture.app.update(ask.clone());
            assert!(fixture.app.history_prompt.is_none(), "{ask:?} asked nothing");
            assert_eq!(fixture.app.error.as_deref(), Some(SELECT_ONE));

            // With one commit it asks, as before.
            click(&mut fixture.app, D);
            let _ = fixture.app.update(Message::ClearError);
            let _ = fixture.app.update(ask.clone());
            assert!(fixture.app.history_prompt.is_some(), "{ask:?} asks about one commit");
        }
    }

    #[test]
    fn the_details_list_the_selected_commits_their_dates_and_authors() {
        let fixture = two_apart();
        let read = fixture.app.session().commit_span.as_ref().and_then(|span| span.read.as_ref()).expect("read");
        assert_eq!(read.picked.iter().map(|commit| commit.id.as_str()).collect::<Vec<_>>(), [D, B], "newest first, the unselected one left out");
        assert_eq!(authors(&read.picked), ["Grace", "Ada"]);
        let (first, last) = date_range(&read.picked).expect("dates");
        assert!(first < last);
        assert_eq!((first, last), (read.picked[1].time, read.picked[0].time));
    }

    #[test]
    fn the_selected_commits_own_patch_is_still_read_for_the_diff_window() {
        let mut fixture = two_apart();
        let session = fixture.app.session();
        assert_eq!(session.patch_query(), Some(crate::jobs::PatchQuery::Commit(B.to_string())));
        let (key, generation) = (session.key(), session.patch_generation);
        let own = Patch { path: "own.txt".into(), hunks: Vec::new(), binary: false, kind: ChangeKind::Modified, old_path: None };
        let _ = fixture.app.update(Message::PatchLoaded { session: key, generation, result: Ok(vec![own]) });

        let session = fixture.app.session();
        assert_eq!(session.patches.len(), 1, "kept for the Diff window");
        assert!(session.pane_patches().is_empty(), "the pane shows the selection, not the one commit");
    }
}

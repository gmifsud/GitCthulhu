//! The history of one file, or the reflog, shown in the history pane in place of the graph.
//! Designs: `docs/superpowers/specs/2026-12-23-file-history-and-blame-design.md` and
//! `2026-12-23-unmerged-branches-and-reflog-design.md`.

use std::sync::{Arc, Mutex};

use core_domain::{Commit, DomainError, FileCommit, FileHistoryCursor, ReflogEntry};
use iced::widget::scrollable;
use iced::Task;

use crate::app::{GitApp, Message};
use crate::commit_graph::ROW_HEIGHT;
use crate::jobs::{error_message, in_background, SharedRepository};
use crate::selection::Selection;
use crate::session::{SessionKey, WorktreeSession};

pub(crate) const FILE_HISTORY_SCROLL_ID: &str = "file-history-scroll";
/// The first rows, enough to fill the pane at once.
const FIRST_PAGE: usize = 50;
/// The rows after them, read one page after another to the end.
const NEXT_PAGE: usize = 1_000;

/// The read under way, shared with the job advancing it.
type Cursor = Arc<Mutex<Option<Box<dyn FileHistoryCursor>>>>;

#[derive(Debug, Clone)]
pub(crate) enum FileHistoryMessage {
    /// Show the history of `path` from the commit `from`, or from the current branch.
    Open { path: String, from: Option<String> },
    /// Show where this local branch has been, or the checkout in front.
    OpenReflog { branch: Option<String> },
    /// The next rows of the history numbered `id`.
    Page { session: SessionKey, id: u64, result: Result<Vec<HistoryRow>, DomainError> },
    /// The row at this place was clicked.
    Pick(usize),
    Scrolled { offset: f32, height: f32 },
    /// The scrollbar was dragged to `offset`.
    ScrollTo { offset: f32, height: f32 },
    /// Back to the graph.
    Close,
}

/// What the rows are about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HistoryOf {
    File { path: String, from: Option<String> },
    /// The moves of a local branch, or of the checkout.
    Reflog { branch: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HistoryRow {
    File(FileCommit),
    Reflog(ReflogEntry),
}

impl HistoryRow {
    pub(crate) fn commit(&self) -> &Commit {
        match self {
            Self::File(row) => &row.commit,
            Self::Reflog(entry) => &entry.commit,
        }
    }
}

pub(crate) struct FileHistory {
    /// Numbers the reads of this tab, so that a page of an earlier one is dropped.
    id: u64,
    pub(crate) of: HistoryOf,
    pub(crate) rows: Vec<HistoryRow>,
    /// The row picked last: a reflog can have one commit in several.
    picked: Option<usize>,
    /// More rows are on their way.
    pub(crate) reading: bool,
    pub(crate) error: Option<String>,
    pub(crate) offset: f32,
    pub(crate) height: f32,
    /// The commit `HEAD` was at when this was read.
    head: Option<String>,
    /// The load of the repository this was read after.
    load: u64,
    /// The rows are of an earlier read: the next page replaces them.
    stale: bool,
    cursor: Cursor,
}

impl FileHistory {
    pub(crate) fn commit(&self, id: &str) -> Option<&Commit> {
        self.rows.iter().map(HistoryRow::commit).find(|commit| commit.id == id)
    }

    /// The row the commit `id` was picked in, or the first that has it.
    pub(crate) fn place_of(&self, id: &str) -> Option<usize> {
        let has = |at: &usize| self.rows.get(*at).is_some_and(|row| row.commit().id == id);
        self.picked.filter(has).or_else(|| self.rows.iter().position(|row| row.commit().id == id))
    }

    /// The height of all the rows.
    pub(crate) fn total(&self) -> f32 {
        self.rows.len() as f32 * ROW_HEIGHT
    }

    /// The rows drawn: those in a view `height` tall and `margin` px above and below it. An offset
    /// left from a longer history is held to this one, so the list is never drawn empty.
    pub(crate) fn window(&self, margin: f32, height: f32) -> (usize, usize) {
        let offset = self.offset.min(self.total() - height).max(0.0);
        let first = ((offset - margin) / ROW_HEIGHT).floor().max(0.0) as usize;
        let last = ((offset + height + margin) / ROW_HEIGHT).ceil().max(0.0) as usize;
        let last = last.min(self.rows.len());
        (first.min(last), last)
    }
}

fn next_page(
    repo: SharedRepository,
    cursor: Cursor,
    of: HistoryOf,
    loaded: usize,
    count: usize,
) -> Result<Vec<HistoryRow>, DomainError> {
    let (path, from) = match of {
        HistoryOf::File { path, from } => (path, from),
        HistoryOf::Reflog { branch } => {
            let entries = repo.reflog(branch.as_deref(), loaded, count)?;
            return Ok(entries.into_iter().map(HistoryRow::Reflog).collect());
        }
    };
    let mut slot = cursor.lock().map_err(|_| DomainError::Unknown("the file history was poisoned".to_string()))?;
    if slot.is_none() {
        *slot = Some(repo.file_history(&path, from.as_deref())?);
    }
    let page = slot.as_mut().expect("set above").next_page(count)?;
    Ok(page.into_iter().map(HistoryRow::File).collect())
}

/// Ask for the next `count` rows of the tab's list.
fn read_more(session: &mut WorktreeSession, count: usize) -> Task<Message> {
    let key = session.key();
    let repo = session.adapter.clone();
    let Some(history) = session.file_history.as_mut() else {
        return Task::none();
    };
    history.reading = true;
    let id = history.id;
    let loaded = if history.stale { 0 } else { history.rows.len() };
    let (cursor, of) = (Arc::clone(&history.cursor), history.of.clone());
    Task::perform(
        in_background(
            move || next_page(repo, cursor, of, loaded, count),
            || Err(DomainError::Unknown("reading the history was interrupted".to_string())),
        ),
        move |result| Message::FileHistory(FileHistoryMessage::Page { session: key.clone(), id, result }),
    )
}

/// How many rows were asked for when `loaded` had arrived.
fn page_size(loaded: usize) -> usize {
    if loaded == 0 {
        FIRST_PAGE
    } else {
        NEXT_PAGE
    }
}

impl GitApp {
    pub(crate) fn on_file_history(&mut self, message: FileHistoryMessage) -> Task<Message> {
        match message {
            FileHistoryMessage::Open { path, from } => self.open_history(HistoryOf::File { path, from }),
            FileHistoryMessage::OpenReflog { branch } => self.open_history(HistoryOf::Reflog { branch }),
            FileHistoryMessage::Page { session, id, result } => self.file_history_page(&session, id, result),
            FileHistoryMessage::Pick(at) => self.pick_file_commit(at),
            FileHistoryMessage::Scrolled { offset, height } => {
                self.note_file_history_scroll(offset, height);
                Task::none()
            }
            FileHistoryMessage::ScrollTo { offset, height } => {
                self.note_file_history_scroll(offset, height);
                scroll_to(offset)
            }
            FileHistoryMessage::Close => self.close_file_history(),
        }
    }

    fn note_file_history_scroll(&mut self, offset: f32, height: f32) {
        if let Some(history) = self.active_session_mut().and_then(|session| session.file_history.as_mut()) {
            history.offset = offset;
            history.height = height;
        }
    }

    fn open_history(&mut self, of: HistoryOf) -> Task<Message> {
        if self.compare.is_some() {
            self.close_compare();
        }
        self.inspect = None;
        self.key_list = crate::app::KeyList::Graph;
        // The commit it was asked from is the one on show: its diff goes to the file.
        let focused = match &of {
            HistoryOf::File { path, from: Some(_) } => self.update(Message::FocusDiffPath(path.clone())),
            _ => Task::none(),
        };
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        session.file_history_id += 1;
        session.file_history = Some(FileHistory {
            id: session.file_history_id,
            of,
            rows: Vec::new(),
            picked: None,
            reading: true,
            error: None,
            offset: 0.0,
            height: 0.0,
            head: session.seen_head().map(str::to_string),
            load: session.load_generation,
            stale: false,
            cursor: Cursor::default(),
        });
        let read = read_more(session, FIRST_PAGE);
        Task::batch([focused, read, scroll_to(0.0)])
    }

    fn file_history_page(
        &mut self,
        key: &SessionKey,
        id: u64,
        result: Result<Vec<HistoryRow>, DomainError>,
    ) -> Task<Message> {
        let Some(session) = self.session_mut_for(key) else {
            return Task::none();
        };
        let Some(history) = session.file_history.as_mut().filter(|history| history.id == id) else {
            return Task::none();
        };
        history.reading = false;
        if std::mem::take(&mut history.stale) {
            history.rows.clear();
        }
        match result {
            Ok(page) => {
                let more = page.len() >= page_size(history.rows.len());
                history.rows.extend(page);
                if more {
                    return read_more(session, NEXT_PAGE);
                }
                // The walk is over: nothing of it is kept.
                history.cursor = Cursor::default();
            }
            Err(error) => history.error = Some(error_message(&error)),
        }
        Task::none()
    }

    fn pick_file_commit(&mut self, at: usize) -> Task<Message> {
        let Some(history) = self.active_session_mut().and_then(|session| session.file_history.as_mut()) else {
            return Task::none();
        };
        let Some(row) = history.rows.get(at).cloned() else {
            return Task::none();
        };
        history.picked = Some(at);
        let selected = self.update(Message::Select(Selection::Commit { id: row.commit().id.clone() }));
        let HistoryRow::File(row) = row else {
            return selected;
        };
        // The name the file had then: the commit's diff knows it by no other.
        let focused = self.update(Message::FocusDiffPath(row.path));
        Task::batch([selected, focused])
    }

    /// Up and Down in the list. `None` when the graph is what is shown.
    pub(crate) fn walk_file_history(&mut self, step: i32) -> Option<Task<Message>> {
        let session = self.active_session()?;
        let history = session.file_history.as_ref()?;
        let Some(last) = history.rows.len().checked_sub(1) else {
            return Some(Task::none());
        };
        let current = match &session.selection {
            Some(Selection::Commit { id }) => history.place_of(id),
            _ => None,
        };
        let at = current.map_or(0, |at| (at as i64 + i64::from(step)).clamp(0, last as i64) as usize);
        Some(self.pick_and_reveal(at))
    }

    /// Select the commit `id` in the file's history and scroll to it. `None` when no file's
    /// history is open, or it does not have the commit.
    pub(crate) fn reveal_in_file_history(&mut self, id: &str) -> Option<Task<Message>> {
        let history = self.active_session()?.file_history.as_ref()?;
        let at = history.place_of(id)?;
        Some(self.pick_and_reveal(at))
    }

    fn pick_and_reveal(&mut self, at: usize) -> Task<Message> {
        let Some(history) = self.active_session().and_then(|session| session.file_history.as_ref()) else {
            return Task::none();
        };
        let revealed = crate::app::reveal_offset(at as f32 * ROW_HEIGHT, history.offset, history.height);
        let picked = self.pick_file_commit(at);
        let Some(y) = revealed else {
            return picked;
        };
        if let Some(history) = self.active_session_mut().and_then(|session| session.file_history.as_mut()) {
            history.offset = y;
        }
        Task::batch([picked, scroll_to(y)])
    }

    pub(crate) fn close_file_history(&mut self) -> Task<Message> {
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        if session.file_history.take().is_none() {
            return Task::none();
        }
        // A commit only the file's history had is not in the graph to be selected.
        let gone = matches!(&session.selection, Some(Selection::Commit { id }) if !session.commit_loaded(id));
        // The graph is drawn anew: it goes back to where it was.
        self.scroll_restore = true;
        if gone {
            self.update(Message::ShowWorkingTree)
        } else {
            Task::none()
        }
    }

    /// Read the list of the tab in front again when `HEAD` has moved since: a commit, a switch or
    /// a pull may have changed it. The reflog also after each load of the repository: a branch may
    /// have moved, or one now holds a commit that none did. The rows stay until the new ones are
    /// here.
    pub(crate) fn follow_head_in_file_history(&mut self) -> Task<Message> {
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        let Some(history) = session.file_history.as_ref() else {
            return Task::none();
        };
        let head = session.seen_head();
        let head_moved = head.is_some() && history.head.as_deref() != head;
        let changed = match &history.of {
            HistoryOf::File { from, .. } => from.is_none() && head_moved,
            HistoryOf::Reflog { .. } => head_moved || history.load != session.load_generation,
        };
        if !changed {
            return Task::none();
        }
        let head = head.map(str::to_string);
        session.file_history_id += 1;
        let (id, load) = (session.file_history_id, session.load_generation);
        if let Some(history) = session.file_history.as_mut() {
            history.id = id;
            history.head = head.or(history.head.take());
            history.load = load;
            history.stale = true;
            history.error = None;
            history.cursor = Cursor::default();
        }
        read_more(session, FIRST_PAGE)
    }
}

pub(crate) fn scroll_to(y: f32) -> Task<Message> {
    scrollable::scroll_to(scrollable::Id::new(FILE_HISTORY_SCROLL_ID), scrollable::AbsoluteOffset { x: 0.0, y })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{Patch, RepoStatus};
    use test_support::FakeGitRepository;

    fn row(id: &str, path: &str) -> HistoryRow {
        HistoryRow::File(FileCommit {
            commit: Commit {
                id: id.into(),
                parent_ids: vec![],
                author: "A".into(),
                message: format!("message {id}"),
                timestamp: 0,
            },
            path: path.into(),
            renamed_from: None,
        })
    }

    fn rows(count: usize) -> Vec<HistoryRow> {
        (0..count).map(|at| row(&format!("{at:07x}"), "a.rs")).collect()
    }

    fn app() -> GitApp {
        GitApp::with_repo(Arc::new(FakeGitRepository::ok()))
    }

    fn send(app: &mut GitApp, message: FileHistoryMessage) {
        drop(app.update(Message::FileHistory(message)));
    }

    fn open(app: &mut GitApp) {
        send(app, FileHistoryMessage::Open { path: "a.rs".into(), from: None });
    }

    fn history(app: &GitApp) -> &FileHistory {
        app.session().file_history.as_ref().expect("open")
    }

    fn page(app: &mut GitApp, rows: Vec<HistoryRow>) {
        let (session, id) = (app.session().key(), history(app).id);
        send(app, FileHistoryMessage::Page { session, id, result: Ok(rows) });
    }

    /// `HEAD` is seen at `id`, and any message comes by.
    fn move_head(app: &mut GitApp, id: &str) {
        app.session_mut().state.current_status = Some(RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: Some(id.into()),
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        });
        send(app, FileHistoryMessage::Scrolled { offset: 0.0, height: 0.0 });
    }

    #[test]
    fn a_full_page_asks_for_the_next_and_a_short_one_ends_the_history() {
        let mut app = app();
        open(&mut app);
        assert!(history(&app).reading);
        page(&mut app, rows(FIRST_PAGE));
        assert!(history(&app).reading, "there may be more");
        page(&mut app, rows(3));
        assert!(!history(&app).reading);
        assert_eq!(history(&app).rows.len(), FIRST_PAGE + 3);
    }

    #[test]
    fn a_page_of_a_history_left_behind_is_dropped() {
        let mut app = app();
        open(&mut app);
        let (session, id) = (app.session().key(), history(&app).id);
        send(&mut app, FileHistoryMessage::Open { path: "b.rs".into(), from: Some("abc1234".into()) });
        send(&mut app, FileHistoryMessage::Page { session, id, result: Ok(rows(2)) });
        assert!(history(&app).rows.is_empty());
        assert_eq!(history(&app).of, HistoryOf::File { path: "b.rs".into(), from: Some("abc1234".into()) });
    }

    fn moved(id: &str) -> HistoryRow {
        HistoryRow::Reflog(ReflogEntry {
            commit: row(id, "").commit().clone(),
            git_line: "commit: x".into(),
            moved_at: 0,
            on_no_branch: false,
        })
    }

    fn picked(app: &GitApp) -> (Option<usize>, Option<Selection>) {
        (history(app).picked, app.session().selection.clone())
    }

    #[test]
    fn one_commit_in_several_places_of_the_reflog_does_not_stop_the_arrow_keys() {
        let mut app = app();
        send(&mut app, FileHistoryMessage::OpenReflog { branch: None });
        page(&mut app, vec![moved("aaa"), moved("bbb"), moved("aaa"), moved("ccc")]);
        for (at, id) in [(0, "aaa"), (1, "bbb"), (2, "aaa"), (3, "ccc")] {
            drop(app.walk_file_history(1).expect("open"));
            assert_eq!(picked(&app), (Some(at), Some(Selection::Commit { id: id.into() })));
        }
        drop(app.walk_file_history(-1).expect("open"));
        assert_eq!(picked(&app).0, Some(2));
    }

    #[test]
    fn the_palette_opens_the_reflog_of_the_checkout() {
        let mut app = app();
        drop(app.update(app.message_for(crate::actions::ActionId::Reflog)));
        assert_eq!(history(&app).of, HistoryOf::Reflog { branch: None });
        assert!(app.session().focused_diff_path.is_none());
    }

    #[test]
    fn the_reflog_is_read_again_after_a_load_and_a_file_s_history_is_not() {
        for (message, again) in [
            (FileHistoryMessage::OpenReflog { branch: Some("main".into()) }, true),
            (FileHistoryMessage::Open { path: "a.rs".into(), from: None }, false),
        ] {
            let mut app = app();
            send(&mut app, message);
            page(&mut app, vec![moved("aaa")]);
            app.session_mut().load_generation += 1;
            send(&mut app, FileHistoryMessage::Scrolled { offset: 0.0, height: 0.0 });
            assert_eq!(history(&app).reading, again);
            assert_eq!(history(&app).rows.len(), 1, "the old rows stay meanwhile");
        }
    }

    #[test]
    fn the_reflog_is_asked_for_where_the_last_page_ended() {
        let entries = vec![ReflogEntry {
            commit: row("aaa", "").commit().clone(),
            git_line: "commit: x".into(),
            moved_at: 0,
            on_no_branch: true,
        }];
        let repo = Arc::new(FakeGitRepository { reflog_result: Ok(entries.clone()), ..FakeGitRepository::ok() });
        let of = HistoryOf::Reflog { branch: Some("main".into()) };
        let page = next_page(repo.clone(), Cursor::default(), of, 50, NEXT_PAGE).expect("read");
        assert_eq!(page, [HistoryRow::Reflog(entries[0].clone())]);
        assert_eq!(*repo.reflog_asks.lock().expect("asks"), [(Some("main".to_string()), 50, NEXT_PAGE)]);
    }

    #[test]
    fn closing_the_reflog_lets_go_of_a_commit_the_graph_does_not_have() {
        let mut app = app();
        send(&mut app, FileHistoryMessage::OpenReflog { branch: None });
        page(&mut app, vec![moved("aaa")]);
        send(&mut app, FileHistoryMessage::Pick(0));
        assert!(app.session().commit("aaa").is_some());
        send(&mut app, FileHistoryMessage::Close);
        assert_ne!(app.session().selection, Some(Selection::Commit { id: "aaa".into() }));
    }

    #[test]
    fn from_a_commit_s_file_the_diff_shows_that_file() {
        let mut app = app();
        send(&mut app, FileHistoryMessage::Open { path: "b.rs".into(), from: Some("abc1234".into()) });
        assert_eq!(app.session().focused_diff_path.as_deref(), Some("b.rs"));
    }

    #[test]
    fn a_row_selects_its_commit_and_the_name_the_file_had_in_it() {
        let mut app = app();
        open(&mut app);
        page(&mut app, vec![row("bbbbbbb", "a.rs"), row("aaaaaaa", "old.rs")]);
        send(&mut app, FileHistoryMessage::Pick(1));
        let picked = Selection::Commit { id: "aaaaaaa".into() };
        assert_eq!(app.session().selection, Some(picked.clone()));
        assert_eq!(app.session().focused_diff_path.as_deref(), Some("old.rs"));
        // The commit is not among the graph's loaded ones, and is shown all the same.
        assert_eq!(app.session().shown_selection(), picked);
        app.session_mut().reconcile_selection();
        assert_eq!(app.session().selection, Some(picked));
    }

    #[test]
    fn the_arrows_walk_the_rows_and_stop_at_the_ends() {
        let mut app = app();
        open(&mut app);
        page(&mut app, vec![row("bbbbbbb", "a.rs"), row("aaaaaaa", "a.rs")]);
        for (step, wanted) in [(1, "bbbbbbb"), (1, "aaaaaaa"), (1, "aaaaaaa"), (-1, "bbbbbbb"), (-1, "bbbbbbb")] {
            assert!(app.walk_file_history(step).is_some());
            assert_eq!(app.session().selection, Some(Selection::Commit { id: wanted.into() }));
        }
    }

    #[test]
    fn escape_brings_the_graph_back_and_lets_go_of_a_commit_it_does_not_have() {
        let mut app = app();
        open(&mut app);
        page(&mut app, vec![row("bbbbbbb", "a.rs")]);
        send(&mut app, FileHistoryMessage::Pick(0));
        drop(app.update(Message::Escape));
        assert!(app.session().file_history.is_none());
        assert!(matches!(app.session().selection, Some(Selection::Branch { current: true, .. })));
    }

    #[test]
    fn a_commit_the_graph_has_stays_selected_when_the_history_closes() {
        let mut app = app();
        app.session_mut().state.commits = vec![row("bbbbbbb", "a.rs").commit().clone()];
        open(&mut app);
        page(&mut app, vec![row("bbbbbbb", "a.rs")]);
        send(&mut app, FileHistoryMessage::Pick(0));
        app.session_mut().patches = vec![Patch {
            path: "a.rs".into(),
            hunks: vec![],
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        }];
        send(&mut app, FileHistoryMessage::Close);
        assert_eq!(app.session().selection, Some(Selection::Commit { id: "bbbbbbb".into() }));
        assert_eq!(app.session().patches.len(), 1, "its diff stays");
    }

    #[test]
    fn choosing_a_branch_or_searching_the_graph_goes_back_to_it() {
        for message in [
            Message::RefClicked { name: "main".into(), remote: false },
            Message::ToggleFocusCurrentBranch,
            Message::FocusHistorySearch,
        ] {
            let mut app = app();
            open(&mut app);
            drop(app.update(message.clone()));
            assert!(app.session().file_history.is_none(), "{message:?}");
        }
    }

    #[test]
    fn a_new_commit_reads_the_history_again_and_keeps_the_rows_until_then() {
        let mut app = app();
        move_head(&mut app, "aaaaaaa");
        open(&mut app);
        page(&mut app, vec![row("aaaaaaa", "a.rs")]);
        move_head(&mut app, "bbbbbbb");
        assert!(history(&app).reading);
        assert_eq!(history(&app).rows.len(), 1, "still the old rows");
        page(&mut app, vec![row("bbbbbbb", "a.rs"), row("aaaaaaa", "a.rs")]);
        assert_eq!(history(&app).rows.len(), 2, "replaced, not added to");
    }

    #[test]
    fn a_history_from_a_commit_does_not_change_with_head() {
        let mut app = app();
        move_head(&mut app, "aaaaaaa");
        send(&mut app, FileHistoryMessage::Open { path: "a.rs".into(), from: Some("aaaaaaa".into()) });
        page(&mut app, vec![row("aaaaaaa", "a.rs")]);
        move_head(&mut app, "bbbbbbb");
        assert!(!history(&app).reading);
    }

    #[test]
    fn the_commit_commands_work_on_a_commit_the_graph_has_not_loaded() {
        let mut app = app();
        open(&mut app);
        page(&mut app, vec![row("bbbbbbb", "a.rs")]);
        send(&mut app, FileHistoryMessage::Pick(0));
        drop(app.update(Message::AskCherryPick));
        assert!(app.history_prompt.is_some());
    }

    #[test]
    fn the_details_know_the_commit() {
        let mut app = app();
        open(&mut app);
        page(&mut app, vec![row("bbbbbbb", "a.rs")]);
        assert!(app.session().commit("bbbbbbb").is_some());
        send(&mut app, FileHistoryMessage::Close);
        assert!(app.session().commit("bbbbbbb").is_none());
    }

    #[test]
    fn a_failed_read_says_why() {
        let mut app = app();
        open(&mut app);
        let (session, id) = (app.session().key(), history(&app).id);
        let result = Err(DomainError::Unknown("no such commit".into()));
        send(&mut app, FileHistoryMessage::Page { session, id, result });
        assert_eq!(history(&app).error.as_deref(), Some("no such commit"));
        assert!(!history(&app).reading);
    }

    #[test]
    fn only_the_rows_near_the_view_are_drawn() {
        let mut app = app();
        open(&mut app);
        page(&mut app, rows(FIRST_PAGE));
        page(&mut app, rows(900));
        send(&mut app, FileHistoryMessage::Scrolled { offset: 100.0 * ROW_HEIGHT, height: 10.0 * ROW_HEIGHT });
        assert_eq!(history(&app).window(0.0, 10.0 * ROW_HEIGHT), (100, 110));
        assert_eq!(history(&app).window(5.0 * ROW_HEIGHT, 10.0 * ROW_HEIGHT), (95, 115));
    }

    #[test]
    fn the_job_opens_the_history_once_and_pages_through_it() {
        let commits = rows(3)
            .into_iter()
            .filter_map(|row| match row {
                HistoryRow::File(row) => Some(row),
                HistoryRow::Reflog(_) => None,
            })
            .collect();
        let fake = Arc::new(FakeGitRepository { file_history_result: Ok(commits), ..FakeGitRepository::ok() });
        let of = HistoryOf::File { path: "a.rs".into(), from: Some("abc1234".into()) };
        let cursor = Cursor::default();
        let read = |count| {
            next_page(fake.clone(), Arc::clone(&cursor), of.clone(), 0, count).expect("reads").len()
        };
        assert_eq!([read(2), read(2), read(2)], [2, 1, 0]);
        let asks = fake.file_history_asks.lock().expect("unpoisoned");
        assert_eq!(*asks, [("a.rs".to_string(), Some("abc1234".to_string()))]);
    }
}

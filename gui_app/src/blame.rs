//! Who last changed each line of the file on show, in the Diff pane in place of its diff.
//! Design: `docs/superpowers/specs/2026-12-23-file-history-and-blame-design.md`.

use std::sync::Arc;

use core_domain::{Blame, BlameCommit, ChangeKind, DomainError, FileVersion};
use iced::widget::scrollable;
use iced::Task;

use crate::app::{GitApp, Message};
use crate::diff_select::Surface;
use crate::diff_view::{display_text, Layout, Line};
use crate::jobs::{error_message, in_background, SharedRepository};
use crate::selection::{short_hash, Selection};
use crate::session::{SessionKey, WorktreeSession};

pub(crate) const BLAME_SCROLL_ID: &str = "blame-scroll";

const NO_FILE: &str = "Choose a file to blame.";
const SEVERAL_FILES: &str = "Choose one file of the commit to blame.";
const BINARY: &str = "A binary file has no lines to blame.";
const DELETED: &str = "The file is deleted here, so it has no lines to blame.";
const CONFLICTED: &str = "Resolve the file's conflict before blaming it.";

/// Height of one line of a blamed file.
pub(crate) const ROW_HEIGHT: f32 = 20.0;

#[derive(Debug, Clone)]
pub(crate) enum BlameMessage {
    /// Blame the file on show, or bring its diff back.
    Toggle,
    /// The read numbered `id` ended.
    Read { session: SessionKey, id: u64, result: Result<Arc<BlamedFile>, DomainError> },
    /// The block of this commit was clicked: an index into the blame's commits.
    Pick(usize),
    /// Blame the file as it was just before a change.
    Before(FileVersion),
    /// Undo the last [`Self::Before`].
    Back,
    Scrolled { x: f32, offset: f32 },
    /// The scrollbar was dragged to `offset`.
    ScrollTo(f32),
}

/// A version of a file to blame: in the commit `at`, or on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BlameSource {
    pub(crate) path: String,
    pub(crate) at: Option<String>,
}

/// A blame made ready to draw.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct BlamedFile {
    pub(crate) blame: Blame,
    /// The number of the block each line is in: lines beside each other with the same commit.
    pub(crate) blocks: Vec<usize>,
    /// The line with the most characters.
    pub(crate) longest: usize,
}

pub(crate) struct BlameView {
    /// Numbers the reads of this tab, so that an earlier one is dropped.
    id: u64,
    /// The file whose diff is behind this, and the commit that diff is of.
    root: BlameSource,
    pub(crate) source: BlameSource,
    /// What was shown before each step back in time, and where it was scrolled to.
    trail: Vec<(BlameSource, f32)>,
    pub(crate) file: Option<Arc<BlamedFile>>,
    pub(crate) reading: bool,
    pub(crate) error: Option<String>,
    pub(crate) x: f32,
    pub(crate) offset: f32,
    /// A commit picked that the graph has yet to load.
    seeking: Option<BlameCommit>,
}

/// What Blame would show for the diff on show, or why it cannot.
pub(crate) fn blame_target(session: &WorktreeSession) -> Result<BlameSource, &'static str> {
    let patch = match session.pane_patches() {
        [] => return Err(NO_FILE),
        [one] => one,
        several => session
            .focused_diff_path
            .as_deref()
            .and_then(|focused| several.iter().find(|patch| patch.path == focused))
            .ok_or(SEVERAL_FILES)?,
    };
    let at = commit_on_show(session);
    let conflicted = at.is_none() && crate::compare::is_conflicted(session.state.current_status.as_ref(), &patch.path);
    if conflicted || patch.kind == ChangeKind::Conflicted {
        return Err(CONFLICTED);
    }
    if patch.binary {
        return Err(BINARY);
    }
    if patch.kind == ChangeKind::Deleted {
        return Err(DELETED);
    }
    Ok(BlameSource { path: patch.path.clone(), at })
}

/// The commit whose diff is on show; `None` for a changed file's.
fn commit_on_show(session: &WorktreeSession) -> Option<String> {
    match session.pane_query() {
        Some(crate::jobs::PatchQuery::Commit(id)) => Some(id),
        _ => None,
    }
}

impl BlamedFile {
    /// `tab` columns between tab stops.
    pub(crate) fn new(mut blame: Blame, tab: usize) -> Self {
        let mut blocks: Vec<usize> = Vec::with_capacity(blame.lines.len());
        let mut longest = (0, 0);
        for (at, line) in blame.lines.iter_mut().enumerate() {
            line.text = display_text(&line.text, tab);
            longest = longest.max((line.text.chars().count(), at));
        }
        for (at, line) in blame.lines.iter().enumerate() {
            let block = match at.checked_sub(1) {
                None => 0,
                Some(above) => blocks[above] + usize::from(blame.lines[above].commit != line.commit),
            };
            blocks.push(block);
        }
        Self { blame, blocks, longest: longest.1 }
    }

    /// Whether the line at `at` is the first of its block.
    fn starts_block(&self, at: usize) -> bool {
        at == 0 || self.blocks[at - 1] != self.blocks[at]
    }
}

impl BlameView {
    pub(crate) fn can_go_back(&self) -> bool {
        !self.trail.is_empty()
    }

    /// The commit being looked for in older history.
    pub(crate) fn sought(&self) -> Option<&str> {
        self.seeking.as_ref().map(|commit| commit.id.as_str())
    }

    /// Whether the line at `at` says who wrote it: the first of its block, or the first wholly in
    /// a view `height` tall, where the block's own first line has been scrolled away.
    pub(crate) fn names_block(&self, at: usize, height: f32) -> bool {
        let first_in_view = (self.held_offset(height) / ROW_HEIGHT).ceil() as usize;
        at == first_in_view || self.file.as_ref().is_some_and(|file| file.starts_block(at))
    }

    fn count(&self) -> usize {
        self.file.as_ref().map_or(0, |file| file.blame.lines.len())
    }

    /// The height of everything in the pane.
    pub(crate) fn content(&self) -> f32 {
        self.count() as f32 * ROW_HEIGHT
    }

    /// Where a view `height` tall is scrolled to. An offset left from a longer version of the file
    /// is held to this one's end.
    fn held_offset(&self, height: f32) -> f32 {
        self.offset.min(self.content() - height).max(0.0)
    }

    /// The lines drawn: those in a view `height` tall and `margin` px above and below it.
    pub(crate) fn window(&self, margin: f32, height: f32) -> (usize, usize) {
        let offset = self.held_offset(height);
        let first = ((offset - margin) / ROW_HEIGHT).floor().max(0.0) as usize;
        let last = (((offset + height + margin) / ROW_HEIGHT).ceil().max(0.0) as usize).min(self.count());
        (first.min(last), last)
    }
}

/// The number of the first line of the new file that `layout` draws at `offset` or below it.
pub(crate) fn line_shown_at(layout: &Layout, offset: f32) -> Option<u32> {
    let mut top = 0.0;
    for line in &layout.lines {
        top += layout.height_of(line);
        if top <= offset {
            continue;
        }
        let number = match line {
            Line::Split { right, .. } => right.number,
            Line::Unified { new, .. } => *new,
            _ => None,
        };
        if number.is_some() {
            return number;
        }
    }
    None
}

pub(crate) fn read(session: &mut WorktreeSession) -> Task<Message> {
    let key = session.key();
    let tab = session.state.settings.diffs.tab();
    let repo: SharedRepository = session.adapter.clone();
    session.blame_id += 1;
    let id = session.blame_id;
    let Some(view) = session.blame.as_mut() else {
        return Task::none();
    };
    view.id = id;
    view.reading = true;
    let BlameSource { path, at } = view.source.clone();
    Task::perform(
        in_background(
            move || repo.blame(&path, at.as_deref()).map(|blame| Arc::new(BlamedFile::new(blame, tab))),
            || Err(DomainError::Unknown("reading the blame was interrupted".to_string())),
        ),
        move |result| Message::Blame(BlameMessage::Read { session: key.clone(), id, result }),
    )
}

pub(crate) fn scroll_to(x: f32, y: f32) -> Task<Message> {
    scrollable::scroll_to(scrollable::Id::new(BLAME_SCROLL_ID), scrollable::AbsoluteOffset { x, y })
}

impl GitApp {
    pub(crate) fn on_blame(&mut self, message: BlameMessage) -> Task<Message> {
        match message {
            BlameMessage::Toggle => self.toggle_blame(),
            BlameMessage::Read { session, id, result } => self.blame_read(&session, id, result),
            BlameMessage::Pick(at) => self.pick_blamed(at),
            BlameMessage::Before(version) => self.blame_before(version),
            BlameMessage::Back => self.blame_back(),
            BlameMessage::Scrolled { x, offset } => {
                if let Some(view) = self.blame_mut() {
                    (view.x, view.offset) = (x, offset);
                }
                Task::none()
            }
            BlameMessage::ScrollTo(offset) => {
                let Some(view) = self.blame_mut() else {
                    return Task::none();
                };
                view.offset = offset;
                scroll_to(view.x, offset)
            }
        }
    }

    fn blame_mut(&mut self) -> Option<&mut BlameView> {
        self.active_session_mut()?.blame.as_mut()
    }

    fn toggle_blame(&mut self) -> Task<Message> {
        if self.active_session().is_some_and(|session| session.blame.is_some()) {
            return self.close_blame();
        }
        let layout = self.diff_layout(Surface::Pane);
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        let Ok(source) = blame_target(session) else {
            return Task::none();
        };
        let line = line_shown_at(&layout, session.diff_offset).unwrap_or(1);
        let offset = line.saturating_sub(1) as f32 * ROW_HEIGHT;
        session.blame = Some(BlameView {
            id: 0,
            root: source.clone(),
            source,
            trail: Vec::new(),
            file: None,
            reading: true,
            error: None,
            x: 0.0,
            offset,
            seeking: None,
        });
        // The keys and the find bar were the diff's, which is out of sight now.
        session.diff_selection = None;
        let read = read(session);
        self.diff_focus = self.diff_focus.filter(|surface| *surface != Surface::Pane);
        self.diff_find = self.diff_find.take().filter(|find| find.surface != Surface::Pane);
        read
    }

    pub(crate) fn close_blame(&mut self) -> Task<Message> {
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        if session.blame.take().is_none() {
            return Task::none();
        }
        scrollable::scroll_to(
            scrollable::Id::new(crate::app::DIFF_SCROLL_ID),
            scrollable::AbsoluteOffset { x: 0.0, y: session.diff_offset },
        )
    }

    fn blame_read(&mut self, key: &SessionKey, id: u64, result: Result<Arc<BlamedFile>, DomainError>) -> Task<Message> {
        let front = self.active_session().is_some_and(|session| session.id == key.id);
        let Some(session) = self.session_mut_for(key) else {
            return Task::none();
        };
        let Some(view) = session.blame.as_mut().filter(|view| view.id == id) else {
            return Task::none();
        };
        view.reading = false;
        match result {
            Ok(file) => {
                view.file = Some(file);
                view.error = None;
            }
            Err(error) => {
                view.file = None;
                view.error = Some(error_message(&error));
            }
        }
        if front {
            scroll_to(view.x, view.offset)
        } else {
            Task::none()
        }
    }

    fn blame_before(&mut self, version: FileVersion) -> Task<Message> {
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        let Some(view) = session.blame.as_mut() else {
            return Task::none();
        };
        let source = BlameSource { path: version.path, at: Some(version.commit) };
        let left = std::mem::replace(&mut view.source, source);
        view.trail.push((left, view.offset));
        view.start_over();
        read(session)
    }

    fn blame_back(&mut self) -> Task<Message> {
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        let Some(view) = session.blame.as_mut() else {
            return Task::none();
        };
        let Some((source, offset)) = view.trail.pop() else {
            return Task::none();
        };
        view.source = source;
        view.offset = offset;
        view.start_over();
        read(session)
    }

    /// Show the commit that wrote a block. One the graph has not loaded yet is loaded first.
    fn pick_blamed(&mut self, at: usize) -> Task<Message> {
        let Some(session) = self.active_session_mut() else {
            return Task::none();
        };
        let Some(view) = session.blame.as_mut() else {
            return Task::none();
        };
        let Some(commit) = view.file.as_ref().and_then(|file| file.blame.commits.get(at)).cloned() else {
            return Task::none();
        };
        view.seeking = Some(commit);
        let key = session.key();
        if session.history_more_pending {
            // The page on its way is looked at when it lands.
            if !session.sought_is_loaded() {
                session.history_urgent = true;
                return Task::none();
            }
        }
        let settled = self.settle_blame_seek(&key);
        if self.blame_seeks(&key) {
            return Task::batch([settled, self.stream_history(&key, true)]);
        }
        settled
    }

    /// Whether the tab still needs older history for a commit picked in its blame.
    pub(crate) fn blame_seeks(&self, key: &SessionKey) -> bool {
        self.sessions
            .iter()
            .find(|session| session.id == key.id)
            .and_then(|session| session.blame.as_ref())
            .is_some_and(|view| view.seeking.is_some())
    }

    /// More history has arrived: open the commit picked in the blame when it is there, and give
    /// up when there is no more to load.
    pub(crate) fn settle_blame_seek(&mut self, key: &SessionKey) -> Task<Message> {
        let front = self.active_session().is_some_and(|session| session.id == key.id);
        let Some(session) = self.session_mut_for(key) else {
            return Task::none();
        };
        let loaded = session.sought_is_loaded();
        let ended = !session.history_may_have_more();
        let Some(view) = session.blame.as_mut() else {
            return Task::none();
        };
        // A tab left behind has been moved on from.
        if !front {
            view.seeking = None;
            return Task::none();
        }
        if loaded {
            return view.seeking.take().map_or_else(Task::none, |commit| self.open_blamed(commit));
        }
        if ended {
            if let Some(commit) = view.seeking.take() {
                let missing = format!("The history has no commit {}: no branch reaches it.", short_hash(&commit.id));
                self.error.get_or_insert(missing);
            }
        }
        Task::none()
    }

    fn open_blamed(&mut self, commit: BlameCommit) -> Task<Message> {
        let in_file_history = self.reveal_in_file_history(&commit.id);
        let shown = match in_file_history {
            Some(shown) => shown,
            None => {
                let graph = self.close_file_history();
                let selected = self.update(Message::Select(Selection::Commit { id: commit.id.clone() }));
                Task::batch([graph, selected, self.reveal_commit(&commit.id)])
            }
        };
        // The name the file had then: the commit's diff knows it by no other.
        let focused = self.update(Message::FocusDiffPath(commit.path));
        Task::batch([shown, focused])
    }
}

impl BlameView {
    /// Another version is to be read: nothing of the last one is kept.
    fn start_over(&mut self) {
        self.file = None;
        self.error = None;
        self.seeking = None;
    }
}

impl WorktreeSession {
    fn sought_is_loaded(&self) -> bool {
        self.blame.as_ref().and_then(BlameView::sought).is_some_and(|id| self.commit_loaded(id))
    }

    /// The diff is about to be read again, or another one is. A blame of another file or commit
    /// ends; one of the file on disk is read again, as the file may have changed.
    pub(crate) fn follow_patch_in_blame(&mut self) -> Task<Message> {
        let at = commit_on_show(self);
        let path = match &self.selection {
            Some(Selection::File { path, .. }) => Some(path.clone()),
            _ => None,
        };
        let Some(view) = self.blame.as_ref() else {
            return Task::none();
        };
        let same = view.root.at == at && (at.is_some() || path.as_deref() == Some(view.root.path.as_str()));
        if !same {
            self.blame = None;
            return Task::none();
        }
        if view.source.at.is_some() {
            return Task::none();
        }
        read(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::Selection;
    use core_domain::{BlameLine, ChangeKind, Commit, DiffLine, DiffLineKind, FileDisposition, Hunk, Patch};
    use test_support::FakeGitRepository;

    fn patch(path: &str) -> Patch {
        Patch { path: path.into(), hunks: vec![], binary: false, kind: ChangeKind::Modified, old_path: None }
    }

    /// The changed file `a.rs` on show.
    fn app() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().selection = Some(Selection::File { path: "a.rs".into(), place: FileDisposition::Unstaged });
        app.session_mut().patches = vec![patch("a.rs")];
        app
    }

    /// The files `paths` of the commit `ccccccc` on show.
    fn app_on_commit(paths: &[&str]) -> GitApp {
        let mut app = app();
        app.session_mut().selection = Some(Selection::Commit { id: "ccccccc".into() });
        app.session_mut().patches = paths.iter().map(|path| patch(path)).collect();
        app
    }

    fn commit(id: &str, path: &str) -> BlameCommit {
        BlameCommit {
            id: id.into(),
            author: "A".into(),
            timestamp: 0,
            subject: format!("message {id}"),
            path: path.into(),
            before: Some(FileVersion { commit: "0ld0000".into(), path: "older.rs".into() }),
        }
    }

    fn line(commit: Option<usize>, text: &str) -> BlameLine {
        BlameLine { commit, text: text.into() }
    }

    fn blamed() -> Blame {
        Blame {
            commits: vec![commit("aaaaaaa", "old.rs"), commit("bbbbbbb", "a.rs")],
            lines: vec![line(Some(0), "one"), line(Some(0), "\ttwo"), line(None, "three"), line(Some(1), "4"), line(Some(0), "5")],
        }
    }

    fn send(app: &mut GitApp, message: BlameMessage) {
        drop(app.update(Message::Blame(message)));
    }

    fn view(app: &GitApp) -> &BlameView {
        app.session().blame.as_ref().expect("blame is on")
    }

    fn arrive(app: &mut GitApp) {
        let (session, id) = (app.session().key(), view(app).id);
        send(app, BlameMessage::Read { session, id, result: Ok(Arc::new(BlamedFile::new(blamed(), 4))) });
    }

    fn source(path: &str, at: Option<&str>) -> BlameSource {
        BlameSource { path: path.into(), at: at.map(str::to_string) }
    }

    fn logged(id: &str) -> Commit {
        Commit { id: id.into(), parent_ids: vec![], author: "A".into(), message: id.into(), timestamp: 0 }
    }

    #[test]
    fn a_changed_file_is_blamed_on_disk_and_a_commit_s_file_as_of_the_commit() {
        assert_eq!(blame_target(app().session()), Ok(source("a.rs", None)));
        assert_eq!(blame_target(app_on_commit(&["b.rs"]).session()), Ok(source("b.rs", Some("ccccccc"))));
        let mut several = app_on_commit(&["b.rs", "c.rs"]);
        assert!(blame_target(several.session()).unwrap_err().contains("one file"));
        several.session_mut().focused_diff_path = Some("c.rs".into());
        assert_eq!(blame_target(several.session()), Ok(source("c.rs", Some("ccccccc"))));
    }

    #[test]
    fn a_file_without_lines_to_blame_says_why() {
        let refused = |app: &GitApp| blame_target(app.session()).expect_err("refused");
        let mut app = app();
        app.session_mut().patches[0].binary = true;
        assert!(refused(&app).contains("binary"));
        app.session_mut().patches[0].binary = false;
        app.session_mut().patches[0].kind = ChangeKind::Deleted;
        assert!(refused(&app).contains("deleted"));
        app.session_mut().patches[0].kind = ChangeKind::Conflicted;
        assert!(refused(&app).contains("conflict"));
        app.session_mut().patches.clear();
        assert!(refused(&app).contains("file"));
        send(&mut app, BlameMessage::Toggle);
        assert!(app.session().blame.is_none());
    }

    #[test]
    fn lines_beside_each_other_with_one_commit_are_a_block() {
        let file = BlamedFile::new(blamed(), 4);
        assert_eq!(file.blocks, [0, 0, 1, 2, 3]);
        assert_eq!(file.blame.lines[1].text, "    two", "a tab is drawn as spaces");
        assert_eq!(file.longest, 1);
    }

    #[test]
    fn the_switch_shows_the_blame_and_brings_the_diff_back() {
        let mut app = app();
        send(&mut app, BlameMessage::Toggle);
        assert!(view(&app).reading);
        arrive(&mut app);
        assert!(!view(&app).reading);
        assert_eq!(view(&app).file.as_ref().expect("read").blame.lines.len(), 5);
        send(&mut app, BlameMessage::Toggle);
        assert!(app.session().blame.is_none());
        assert_eq!(app.session().patches.len(), 1, "the diff is still there");
    }

    #[test]
    fn it_opens_at_the_lines_the_diff_was_showing() {
        let mut app = app();
        let lines = (0..50).map(|_| DiffLine::new(DiffLineKind::Context, "x")).collect();
        app.session_mut().patches[0].hunks = vec![Hunk { header: "@@ -101,50 +201,50 @@".into(), lines }];
        app.session_mut().diff_offset = 0.0;
        send(&mut app, BlameMessage::Toggle);
        assert_eq!(view(&app).offset, 200.0 * ROW_HEIGHT);
    }

    #[test]
    fn a_read_left_behind_is_dropped() {
        let mut app = app();
        send(&mut app, BlameMessage::Toggle);
        let (session, id) = (app.session().key(), view(&app).id);
        send(&mut app, BlameMessage::Toggle);
        send(&mut app, BlameMessage::Toggle);
        send(&mut app, BlameMessage::Read { session, id, result: Ok(Arc::new(BlamedFile::new(blamed(), 4))) });
        assert!(view(&app).file.is_none());
    }

    #[test]
    fn a_refused_file_says_why_in_the_pane() {
        let mut app = app();
        send(&mut app, BlameMessage::Toggle);
        let (session, id) = (app.session().key(), view(&app).id);
        send(&mut app, BlameMessage::Read { session, id, result: Err(DomainError::Unknown("it is a link.".into())) });
        assert!(view(&app).error.as_deref().expect("told").contains("it is a link."));
        assert!(!view(&app).reading);
    }

    #[test]
    fn choosing_something_else_ends_it() {
        for message in [
            Message::Select(Selection::Commit { id: "ddddddd".into() }),
            Message::Select(Selection::File { path: "b.rs".into(), place: FileDisposition::Unstaged }),
            Message::FocusDiffPath("b.rs".into()),
            Message::ClearDiffFocus,
            Message::Escape,
        ] {
            let mut app = app();
            send(&mut app, BlameMessage::Toggle);
            assert!(view(&app).reading);
            let told = format!("{message:?}");
            drop(app.update(message));
            assert!(app.session().blame.is_none(), "{told}");
        }
    }

    #[test]
    fn a_file_read_again_on_disk_is_blamed_again_and_its_lines_stay_until_then() {
        let mut app = app();
        send(&mut app, BlameMessage::Toggle);
        arrive(&mut app);
        let before = view(&app).id;
        drop(app.start_patch());
        assert!(view(&app).reading && view(&app).id != before);
        assert!(view(&app).file.is_some());
    }

    #[test]
    fn a_commit_s_file_never_changes_and_is_not_read_again() {
        let mut app = app_on_commit(&["b.rs"]);
        send(&mut app, BlameMessage::Toggle);
        arrive(&mut app);
        drop(app.start_patch());
        assert!(!view(&app).reading && view(&app).file.is_some());
    }

    #[test]
    fn before_a_commit_goes_back_in_time_and_back_undoes_it() {
        let mut app = app();
        send(&mut app, BlameMessage::Toggle);
        arrive(&mut app);
        send(&mut app, BlameMessage::Scrolled { x: 0.0, offset: 40.0 });
        for (commit, path) in [("1111111", "a.rs"), ("2222222", "old.rs")] {
            send(&mut app, BlameMessage::Before(FileVersion { commit: commit.into(), path: path.into() }));
            assert!(view(&app).reading && view(&app).file.is_none());
            arrive(&mut app);
        }
        assert_eq!(view(&app).source, source("old.rs", Some("2222222")));
        // What is on disk changing does not matter to a commit's version.
        drop(app.start_patch());
        assert!(!view(&app).reading);
        send(&mut app, BlameMessage::Back);
        assert_eq!(view(&app).source, source("a.rs", Some("1111111")));
        assert!(view(&app).can_go_back());
        send(&mut app, BlameMessage::Back);
        assert_eq!((view(&app).source.clone(), view(&app).offset), (source("a.rs", None), 40.0));
        assert!(!view(&app).can_go_back());
    }

    #[test]
    fn a_block_opens_its_commit_at_the_name_the_file_had_in_it() {
        let mut app = app();
        app.session_mut().state.commits = vec![logged("bbbbbbb"), logged("aaaaaaa")];
        send(&mut app, BlameMessage::Toggle);
        arrive(&mut app);
        send(&mut app, BlameMessage::Pick(0));
        assert_eq!(app.session().selection, Some(Selection::Commit { id: "aaaaaaa".into() }));
        assert_eq!(app.session().focused_diff_path.as_deref(), Some("old.rs"));
        assert!(app.session().blame.is_none());
    }

    #[test]
    fn the_graph_goes_to_the_commit_also_when_it_was_never_scrolled() {
        let mut app = app();
        let commits: Vec<_> = (0..100).map(|at| logged(&format!("{at:07}"))).chain([logged("aaaaaaa")]).collect();
        app.session_mut().state.apply_event(core_domain::ViewEvent::LogUpdated(commits));
        send(&mut app, BlameMessage::Toggle);
        arrive(&mut app);
        assert_eq!((app.history_scroll, app.history_viewport), (0.0, 0.0));
        send(&mut app, BlameMessage::Pick(0));
        let row = crate::commit_graph::ROW_HEIGHT;
        assert!(app.history_scroll > 80.0 * row && app.history_scroll <= 100.0 * row, "{}", app.history_scroll);
    }

    /// Blame on, with a commit picked that is older than what the graph has.
    fn seeking() -> GitApp {
        let mut app = app();
        app.session_mut().state.commits = vec![logged("bbbbbbb")];
        app.session_mut().history_limit = 1;
        send(&mut app, BlameMessage::Toggle);
        arrive(&mut app);
        send(&mut app, BlameMessage::Pick(0));
        app
    }

    #[test]
    fn a_commit_the_graph_has_not_loaded_is_loaded_first() {
        let mut app = seeking();
        assert!(app.session().history_more_pending, "older history is on its way");
        assert_eq!(view(&app).sought(), Some("aaaaaaa"));
        let key = app.session().key();
        let filler = |from: usize| (from..from + app.session().history_limit).map(|at| logged(&format!("{at:07}"))).collect::<Vec<_>>();
        let page = filler(0);
        drop(app.update(Message::HistoryPageLoaded(key.clone(), Ok(page))));
        assert!(app.session().history_more_pending && view(&app).sought().is_some(), "and further");
        drop(app.update(Message::HistoryPageLoaded(key, Ok(vec![logged("aaaaaaa")]))));
        assert_eq!(app.session().selection, Some(Selection::Commit { id: "aaaaaaa".into() }));
        assert_eq!(app.session().focused_diff_path.as_deref(), Some("old.rs"));
    }

    #[test]
    fn a_commit_no_branch_reaches_is_said_to_be_missing() {
        let mut app = seeking();
        let key = app.session().key();
        drop(app.update(Message::HistoryPageLoaded(key, Ok(vec![]))));
        assert_eq!(view(&app).sought(), None);
        assert!(app.error.as_deref().expect("told").contains("aaaaaaa"));
    }

    #[test]
    fn only_the_lines_in_view_are_drawn() {
        let mut app = app();
        send(&mut app, BlameMessage::Toggle);
        arrive(&mut app);
        send(&mut app, BlameMessage::Scrolled { x: 0.0, offset: ROW_HEIGHT });
        assert_eq!(view(&app).window(0.0, ROW_HEIGHT * 2.0), (1, 3));
        send(&mut app, BlameMessage::Scrolled { x: 0.0, offset: 90_000.0 });
        assert_eq!(view(&app).window(0.0, ROW_HEIGHT * 2.0), (3, 5), "never past the end");
    }

    #[test]
    fn a_block_is_named_on_its_first_line_and_on_the_first_line_in_view() {
        let mut app = app();
        send(&mut app, BlameMessage::Toggle);
        arrive(&mut app);
        let named = |app: &GitApp| (0..5).filter(|at| view(app).names_block(*at, ROW_HEIGHT * 2.0)).collect::<Vec<_>>();
        assert_eq!(named(&app), [0, 2, 3, 4]);
        send(&mut app, BlameMessage::Scrolled { x: 0.0, offset: ROW_HEIGHT * 0.5 });
        assert_eq!(named(&app), [0, 1, 2, 3, 4], "line 1 is the first that is wholly in view");
        // Going back to a shorter version: its own end is what is seen.
        let file = BlamedFile::new(Blame { commits: vec![commit("a", "a.rs")], lines: vec![line(Some(0), "x"); 10] }, 4);
        app.session_mut().blame.as_mut().expect("on").file = Some(Arc::new(file));
        send(&mut app, BlameMessage::Scrolled { x: 0.0, offset: 90_000.0 });
        let named: Vec<_> = (0..10).filter(|at| view(&app).names_block(*at, ROW_HEIGHT * 5.0)).collect();
        assert_eq!(named, [0, 5]);
    }
}

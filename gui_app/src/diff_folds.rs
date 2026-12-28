//! Which unchanged lines of a diff are on show.
//!
//! Git's patch leaves out the lines between two changes, so to open a fold the file itself is
//! read. The two reads are apart in time: a file whose lines are not those the patch names is
//! not used, and its folds stay shut.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use core_domain::{DiffLineKind, DiffSource, DiffTexts, DomainError, GitRepository, Patch};
use iced::Task;

use crate::app::{GitApp, Message};
use crate::diff_select::Surface;
use crate::diff_view::{display_text, Line};
use crate::jobs::{error_message, PatchQuery};
use crate::session::SessionKey;

/// Why a fold that was pressed stays shut.
const CHANGED_SINCE: &str = "The file has changed since this diff was read. Refresh to see it.";
const TOO_MANY: &str = "Too many lines to open here.";

/// The folds opened in one diff, and the files read to fill them.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct DiffFolds {
    /// The new version of each file read, a line at a time, its tabs as they are. Unchanged lines
    /// are the same in the old one.
    texts: HashMap<String, Arc<[String]>>,
    /// The first line of each fold opened, by its number in the new version. A number and not a
    /// fold's place in the list: staging a change joins the folds either side of it.
    opened: BTreeSet<(String, u32)>,
    /// The files shut to their title row, where several are shown. Their lines are not laid out.
    closed: BTreeSet<String>,
}

impl DiffFolds {
    /// Take `text` as the new version of `patch`'s file. False when it is not the one the patch
    /// was made from.
    pub(crate) fn read(&mut self, patch: &Patch, text: &str) -> bool {
        let lines: Arc<[String]> = text.lines().map(str::to_string).collect();
        let fits = fits(patch, &lines);
        if fits {
            self.texts.insert(patch.path.clone(), lines);
        }
        fits
    }

    pub(crate) fn lines(&self, path: &str) -> Option<&[String]> {
        self.texts.get(path).map(|lines| &**lines)
    }

    pub(crate) fn open(&mut self, path: &str, first: u32) {
        self.opened.insert((path.to_string(), first));
    }

    /// Whether the fold of lines `first..=last` was opened.
    pub(crate) fn is_open(&self, path: &str, first: u32, last: u32) -> bool {
        self.opened.range((path.to_string(), first)..=(path.to_string(), last)).next().is_some()
    }

    pub(crate) fn any_open(&self) -> bool {
        !self.opened.is_empty()
    }

    pub(crate) fn shut(&mut self, path: &str) {
        self.opened.retain(|(of, _)| of != path);
    }

    pub(crate) fn shut_all(&mut self) {
        self.opened.clear();
    }

    /// Whether a file is shut to its title row.
    pub(crate) fn is_closed(&self, path: &str) -> bool {
        self.closed.contains(path)
    }

    /// Shut a file to its title row, or show its lines again.
    pub(crate) fn toggle_file(&mut self, path: &str) {
        if !self.closed.remove(path) {
            self.closed.insert(path.to_string());
        }
    }

    pub(crate) fn close_files(&mut self, paths: impl IntoIterator<Item = String>) {
        self.closed.extend(paths);
    }

    pub(crate) fn open_files(&mut self) {
        self.closed.clear();
    }

    /// The same diff read again as `patches`: keep what still holds.
    pub(crate) fn keep_for(&mut self, patches: &[Patch]) {
        let of = |path: &str| patches.iter().find(|patch| patch.path == path);
        self.texts.retain(|path, lines| of(path).is_some_and(|patch| fits(patch, lines)));
        self.opened.retain(|(path, _)| of(path).is_some());
        self.closed.retain(|path| of(path).is_some());
    }
}

/// Whether the new side of every hunk of `patch` is what `lines` has there.
fn fits(patch: &Patch, lines: &[String]) -> bool {
    // Any tab width will do: both sides get the same.
    let seen = |text: &str| display_text(text, 1);
    patch.hunks.iter().all(|hunk| {
        let Some(ranges) = hunk.ranges() else {
            return false;
        };
        let from = ranges.first_new().saturating_sub(1) as usize;
        let new = hunk.lines.iter().filter(|line| line.kind != DiffLineKind::Removed);
        new.enumerate().all(|(at, line)| lines.get(from + at).is_some_and(|text| seen(text) == seen(&line.text)))
    })
}

/// Where the new version of a diffed file is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NewSide {
    Diff(DiffSource),
    /// The right side of a compare: a revision, or the file on disk.
    Compared { path: String, right: Option<String> },
}

impl NewSide {
    /// Blocking.
    pub(crate) fn read(&self, repo: &dyn GitRepository) -> Result<String, DomainError> {
        let no_text = |why: &str| Err(DomainError::Unknown(why.to_string()));
        match self {
            NewSide::Compared { path, right } => repo.compared_text(path, right.as_deref()),
            NewSide::Diff(source) => match repo.diff_texts(source)? {
                DiffTexts::Text { right: Some(text), .. } => Ok(text),
                DiffTexts::Text { right: None, .. } => no_text("the file was deleted"),
                DiffTexts::Binary => no_text(crate::diff_window::BINARY),
                DiffTexts::TooLarge => no_text(crate::diff_window::TOO_LARGE),
            },
        }
    }
}

/// The diff a file was read for. An older one than that on show is of no use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FoldsOf {
    Pane { session: SessionKey, generation: u64 },
    Compare { generation: u64 },
}

/// A file read to fill the folds of its diff.
#[derive(Debug, Clone)]
pub(crate) struct FileRead {
    pub of: FoldsOf,
    pub path: String,
    /// For a fold that was pressed, so a failure is said. Without it the file was read ahead.
    pub asked: bool,
    pub result: Result<String, DomainError>,
}

impl GitApp {
    fn folds(&self, surface: Surface) -> Option<(&DiffFolds, &[Patch])> {
        match surface {
            Surface::Pane => self.active_session().map(|session| (&session.diff_folds, session.pane_patches())),
            Surface::Compare => self.compare.as_ref().map(|compare| (&compare.folds, compare.patches())),
        }
    }

    fn folds_mut(&mut self, surface: Surface) -> Option<&mut DiffFolds> {
        match surface {
            Surface::Pane => self.active_session_mut().map(|session| &mut session.diff_folds),
            Surface::Compare => self.compare.as_mut().map(|compare| &mut compare.folds),
        }
    }

    /// Read the file of a diff that shows one, so its folds open at once and the one after its
    /// last change can be counted.
    pub(crate) fn read_shown_file(&mut self, surface: Surface) -> Task<Message> {
        // The pane is not on show while the diff has a window of its own.
        if surface == Surface::Pane && matches!(self.diff_window, crate::diff_window::DiffWindowState::On { .. }) {
            return Task::none();
        }
        let focus = match surface {
            Surface::Pane => self.active_session().and_then(|session| session.focused_diff_path.as_deref()),
            Surface::Compare => None,
        };
        let Some((_, patches)) = self.folds(surface) else {
            return Task::none();
        };
        let shown: Vec<Patch> = patches.iter().filter(|patch| focus.is_none_or(|path| patch.path == path)).cloned().collect();
        let read = match &shown[..] {
            [patch] if !patch.hunks.is_empty() => self.read_new_side(surface, patch.path.clone(), false),
            _ => Task::none(),
        };
        Task::batch([self.colour_patches(surface, shown), read])
    }

    /// The diff `surface` shows now.
    pub(crate) fn shown_diff(&self, surface: Surface) -> Option<FoldsOf> {
        match surface {
            Surface::Pane => {
                self.active_session().map(|session| FoldsOf::Pane { session: session.key(), generation: session.pane_generation() })
            }
            Surface::Compare => self.compare.as_ref().map(|compare| FoldsOf::Compare { generation: compare.generation }),
        }
    }

    /// Where the diff `of` is on show, if it still is.
    pub(crate) fn surface_showing(&self, of: &FoldsOf) -> Option<Surface> {
        match of {
            FoldsOf::Pane { session, generation } => {
                let wanted = |front: &&crate::session::WorktreeSession| front.id == session.id && front.pane_generation() == *generation;
                self.active_session().filter(wanted).map(|_| Surface::Pane)
            }
            FoldsOf::Compare { generation } => {
                self.compare.as_ref().filter(|compare| compare.generation == *generation).map(|_| Surface::Compare)
            }
        }
    }

    fn read_new_side(&self, surface: Surface, path: String, asked: bool) -> Task<Message> {
        let (repo, side, of) = match surface {
            Surface::Pane => {
                let Some(session) = self.active_session() else {
                    return Task::none();
                };
                let source = match session.pane_query() {
                    Some(PatchQuery::Commit(id)) => DiffSource::Commit { id, path: path.clone() },
                    Some(PatchQuery::File { place, .. }) => DiffSource::File { path: path.clone(), place },
                    None => return Task::none(),
                };
                let of = FoldsOf::Pane { session: session.key(), generation: session.pane_generation() };
                (session.adapter.clone(), NewSide::Diff(source), of)
            }
            Surface::Compare => {
                let Some(compare) = &self.compare else {
                    return Task::none();
                };
                let Some(session) = self.sessions.iter().find(|session| session.path == compare.session_path) else {
                    return Task::none();
                };
                let right = match &compare.right {
                    crate::compare::CompareSide::WorkingTree => None,
                    crate::compare::CompareSide::Revision(name) => Some(name.clone()),
                };
                let of = FoldsOf::Compare { generation: compare.generation };
                (session.adapter.clone(), NewSide::Compared { path: path.clone(), right }, of)
            }
        };
        Task::perform(crate::jobs::read_new_side_in_background(repo, side), move |result| {
            Message::DiffFileRead(FileRead { of: of.clone(), path: path.clone(), asked, result })
        })
    }

    pub(crate) fn open_diff_fold(&mut self, surface: Surface, path: String, first: u32) -> Task<Message> {
        self.refold(surface, |folds| folds.open(&path, first));
        if self.folds(surface).is_some_and(|(folds, _)| folds.lines(&path).is_none()) {
            return self.read_new_side(surface, path, true);
        }
        let shut = |line: &Line| matches!(line, Line::Fold { path: of, first: at, .. } if *of == path && *at == first);
        if self.diff_layout(surface).lines.iter().any(shut) {
            self.error = Some(TOO_MANY.to_string());
        }
        Task::none()
    }

    pub(crate) fn diff_file_read(&mut self, read: FileRead) -> Task<Message> {
        let FileRead { of, path, asked, result } = read;
        let Some(surface) = self.surface_showing(&of) else {
            return Task::none();
        };
        let Some(patch) = self.folds(surface).and_then(|(_, patches)| patches.iter().find(|patch| patch.path == path)).cloned() else {
            return Task::none();
        };
        let mut fits = false;
        let failed = match &result {
            Ok(text) => {
                let place = self.diff_show_all.then(|| self.top_line(surface)).flatten();
                self.refold(surface, |folds| fits = folds.read(&patch, text));
                if fits {
                    let lines = self.folds(surface).and_then(|(folds, _)| folds.texts.get(&path).cloned());
                    let colour = lines.map_or_else(Task::none, |lines| self.colour_file(surface, patch, lines));
                    return Task::batch([self.keep_top_line(surface, place), colour]);
                }
                CHANGED_SINCE.to_string()
            }
            Err(error) => error_message(error),
        };
        if asked {
            if let Some(folds) = self.folds_mut(surface) {
                folds.shut(&path);
            }
            self.error = Some(failed);
        }
        Task::none()
    }

    /// Show every unchanged line, or fold them all: also those opened one at a time.
    pub(crate) fn toggle_diff_unchanged(&mut self) -> Task<Message> {
        let surface = if self.compare.is_some() { Surface::Compare } else { Surface::Pane };
        let place = self.top_line(surface);
        let some_open = self.folds(surface).is_some_and(|(folds, _)| folds.any_open());
        let all = !self.diff_show_all && !some_open;
        // Both diffs change with it: the pane's is still there behind Compare.
        let before = [Surface::Pane, Surface::Compare].map(|surface| (surface, self.diff_layout(surface).lines));
        self.diff_show_all = all;
        if let Some(folds) = self.folds_mut(surface) {
            folds.shut_all();
        }
        for (surface, before) in &before {
            self.drop_moved_selection(*surface, before);
        }
        let read = match self.folds(surface) {
            Some((folds, patches)) if all && patches.iter().any(|patch| folds.lines(&patch.path).is_none()) => {
                self.read_shown_file(surface)
            }
            _ => Task::none(),
        };
        Task::batch([self.keep_top_line(surface, place), read])
    }

    /// Whether the button above several files shuts them all: one of them is open. With every
    /// file shut it opens them all.
    pub(crate) fn diff_files_closable(&self) -> bool {
        self.folds(Surface::Pane).is_some_and(|(folds, patches)| patches.iter().any(|patch| !folds.is_closed(&patch.path)))
    }

    /// Shut one file of several to its title row, or show its lines again.
    pub(crate) fn toggle_diff_file(&mut self, surface: Surface, path: String) -> Task<Message> {
        self.refile(surface, |folds| folds.toggle_file(&path))
    }

    /// Shut every file of the pane's diff to its title row, or open them all.
    pub(crate) fn toggle_diff_files(&mut self) -> Task<Message> {
        let surface = Surface::Pane;
        if self.diff_files_closable() {
            let paths: Vec<String> = self.folds(surface).map(|(_, patches)| patches.iter().map(|patch| patch.path.clone()).collect()).unwrap_or_default();
            self.refile(surface, |folds| folds.close_files(paths))
        } else {
            self.refile(surface, DiffFolds::open_files)
        }
    }

    /// Change which files are shut. The file at the top of the view stays there.
    fn refile(&mut self, surface: Surface, change: impl FnOnce(&mut DiffFolds)) -> Task<Message> {
        let place = self.top_file(surface);
        self.refold(surface, change);
        // The differences are counted in the files on show.
        if let (Surface::Pane, Some(session)) = (surface, self.active_session_mut()) {
            session.diff_change = None;
        }
        self.keep_top_file(surface, place)
    }

    /// The file whose rows are at the top of the view, and how far below its title row the view
    /// starts. `None` where one file is shown.
    fn top_file(&mut self, surface: Surface) -> Option<(String, f32)> {
        let layout = self.diff_layout(surface);
        let offset = *self.diff_view_state(surface)?.1;
        let tops = crate::diff_select::tops(&layout);
        // The last title row at or above the top of the view.
        layout.lines.iter().zip(&tops).rev().find_map(|(line, top)| match line {
            Line::File { path, .. } if *top <= offset => Some((path.clone(), offset - top)),
            _ => None,
        })
    }

    /// Scroll so the file of `place` is where it was: its title row at the top when it is shut,
    /// and never past the end of what is left to show.
    fn keep_top_file(&mut self, surface: Surface, place: Option<(String, f32)>) -> Task<Message> {
        let Some((path, below)) = place else {
            return Task::none();
        };
        let layout = self.diff_layout(surface);
        let tops = crate::diff_select::tops(&layout);
        let title = layout.lines.iter().zip(&tops).find_map(|(line, top)| match line {
            Line::File { path: of, shut, .. } if *of == path => Some(if *shut { *top } else { top + below }),
            _ => None,
        });
        let (Some(wanted), Some((_, _, viewport))) = (title, self.diff_view_state(surface)) else {
            return Task::none();
        };
        let end = (tops.last().copied().unwrap_or_default() - viewport).max(0.0);
        self.scroll_diff(surface, wanted.min(end))
    }

    /// Change the folds of a diff.
    fn refold(&mut self, surface: Surface, change: impl FnOnce(&mut DiffFolds)) {
        let before = self.diff_layout(surface).lines;
        if let Some(folds) = self.folds_mut(surface) {
            change(folds);
        }
        self.drop_moved_selection(surface, &before);
    }

    /// A selection names rows by their place. It goes when those up to its end are not the ones
    /// they were `before`.
    fn drop_moved_selection(&mut self, surface: Surface, before: &[Line]) {
        let now = self.diff_layout(surface).lines;
        let Some((selection, _, _)) = self.diff_view_state(surface) else {
            return;
        };
        if let Some(held) = *selection {
            let end = held.range().1.line;
            if before.get(..=end) != now.get(..=end) {
                *selection = None;
            }
        }
    }

    /// The first line of the file in view, and how far below the top of the view it starts. With
    /// several files a number does not say which line it is.
    pub(crate) fn top_line(&mut self, surface: Surface) -> Option<(u32, f32)> {
        let layout = self.diff_layout(surface);
        let (_, offset, _) = self.diff_view_state(surface)?;
        let number = crate::blame::line_shown_at(&layout, *offset)?;
        Some((number, row_of(&layout, number)? - *offset))
    }

    pub(crate) fn keep_top_line(&mut self, surface: Surface, place: Option<(u32, f32)>) -> Task<Message> {
        let layout = self.diff_layout(surface);
        match place.and_then(|(number, below)| Some(row_of(&layout, number)? - below)) {
            Some(offset) => self.scroll_diff(surface, offset),
            None => Task::none(),
        }
    }

    /// Where both diffs are, before long lines start or stop wrapping.
    pub(crate) fn diff_places(&mut self) -> [(Surface, Option<(u32, f32)>); 2] {
        [Surface::Pane, Surface::Compare].map(|surface| (surface, self.top_line(surface)))
    }

    /// Put both diffs back where they were: on the line each had at its top or, with several
    /// files, as far down as it was. The list is told either way: it is built anew when wrapping
    /// is turned on or off, and would start from its top.
    pub(crate) fn keep_diff_places(&mut self, places: [(Surface, Option<(u32, f32)>); 2]) -> Task<Message> {
        Task::batch(places.map(|(surface, place)| {
            let layout = self.diff_layout(surface);
            let kept = place.and_then(|(number, below)| Some(row_of(&layout, number)? - below));
            match kept.or_else(|| self.diff_view_state(surface).map(|(_, offset, _)| *offset)) {
                Some(offset) => self.scroll_diff(surface, offset),
                None => Task::none(),
            }
        }))
    }
}

/// Where line `number` of the new version is drawn, in a diff of one file.
fn row_of(layout: &crate::diff_view::Layout, number: u32) -> Option<f32> {
    if layout.lines.iter().any(|line| matches!(line, Line::File { .. })) {
        return None;
    }
    let at = layout.lines.iter().position(|line| match line {
        Line::Split { right, .. } => right.number == Some(number),
        Line::Unified { new, .. } => *new == Some(number),
        _ => false,
    })?;
    crate::diff_select::tops(layout).get(at).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_select::{DiffSelection, Pane, Pos};
    use crate::selection::Selection;
    use core_domain::{ChangeKind, DiffLine, FileDisposition, Hunk};
    use test_support::FakeGitRepository;

    /// 100 lines of which 40 and 80 changed.
    fn file() -> String {
        (1..=100).map(|n| format!("line {n}\n")).collect()
    }

    fn change(line: u32) -> Hunk {
        let of = |kind, text: String| DiffLine::new(kind, text);
        Hunk {
            header: format!("@@ -{line} +{line} @@"),
            lines: vec![of(DiffLineKind::Removed, format!("old {line}")), of(DiffLineKind::Added, format!("line {line}"))],
        }
    }

    fn patch(path: &str) -> Patch {
        Patch { path: path.into(), hunks: vec![change(40), change(80)], binary: false, kind: ChangeKind::Modified, old_path: None }
    }

    fn app() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().selection = Some(Selection::File { path: "a.rs".into(), place: FileDisposition::Unstaged });
        load(&mut app, vec![patch("a.rs")]);
        app
    }

    /// The diff of what is selected is asked for, and lands.
    fn load(app: &mut GitApp, patches: Vec<Patch>) {
        let _ = app.start_patch();
        let (session, generation) = (app.session().key(), app.session().patch_generation);
        let _ = app.update(Message::PatchLoaded { session, generation, result: Ok(patches) });
    }

    fn land(app: &mut GitApp, asked: bool, result: Result<String, DomainError>) {
        let of = FoldsOf::Pane { session: app.session().key(), generation: app.session().patch_generation };
        let _ = app.update(Message::DiffFileRead(FileRead { of, path: "a.rs".into(), asked, result }));
    }

    fn open(app: &mut GitApp, first: u32) {
        let _ = app.update(Message::OpenDiffFold { surface: Surface::Pane, path: "a.rs".into(), first });
    }

    fn folds(app: &GitApp) -> Vec<(u32, u32)> {
        let lines = app.diff_layout(Surface::Pane).lines;
        lines.iter().filter_map(|line| if let Line::Fold { first, count, .. } = line { Some((*first, *count)) } else { None }).collect()
    }

    #[test]
    fn a_fold_pressed_opens_once_the_file_has_been_read() {
        let mut app = app();
        assert_eq!(folds(&app), [(1, 39), (41, 39)]);
        open(&mut app, 41);
        assert_eq!(folds(&app), [(1, 39), (41, 39)], "nothing to show in it yet");
        land(&mut app, true, Ok(file()));
        assert_eq!(folds(&app), [(1, 39), (81, 20)]);
        open(&mut app, 81);
        assert_eq!(folds(&app), [(1, 39)], "the file is at hand now");
    }

    #[test]
    fn a_file_read_for_an_older_diff_is_dropped() {
        let mut app = app();
        let of = FoldsOf::Pane { session: app.session().key(), generation: app.session().patch_generation - 1 };
        let _ = app.update(Message::DiffFileRead(FileRead { of, path: "a.rs".into(), asked: false, result: Ok(file()) }));
        assert_eq!(folds(&app).len(), 2, "the fold at the end is not known");
    }

    #[test]
    fn colours_worked_out_for_an_older_diff_are_dropped() {
        let mut app = app();
        let colour = |app: &mut GitApp, of: FoldsOf| {
            let read = crate::code_colours::tests::all_of(of, vec![patch("a.rs")]);
            let _ = app.update(Message::DiffColoursRead(read));
            app.session().diff_colours.of("a.rs").is_some()
        };
        let now = app.shown_diff(Surface::Pane).expect("a diff");
        let _ = app.start_patch();
        assert!(!colour(&mut app, now));
        let now = app.shown_diff(Surface::Pane).expect("a diff");
        assert!(colour(&mut app, now));
        // The same diff read again keeps them on show; another has none yet.
        load(&mut app, vec![patch("a.rs")]);
        assert!(app.session().diff_colours.of("a.rs").is_some());
        app.session_mut().selection = Some(Selection::File { path: "b.rs".into(), place: FileDisposition::Unstaged });
        load(&mut app, vec![patch("b.rs")]);
        assert!(app.session().diff_colours.of("a.rs").is_none());
    }

    #[test]
    fn only_a_fold_that_was_pressed_says_why_it_stays_shut() {
        let failed = || Err(DomainError::Unknown("gone".into()));
        let mut app = app();
        land(&mut app, false, failed());
        assert_eq!(app.error, None);
        open(&mut app, 1);
        land(&mut app, true, failed());
        assert!(app.error.as_deref().is_some_and(|error| error.contains("gone")), "{:?}", app.error);
        app.error = None;
        open(&mut app, 1);
        land(&mut app, true, Ok("another file\n".into()));
        assert_eq!(app.error.as_deref(), Some(CHANGED_SINCE));
        assert!(!app.session().diff_folds.any_open(), "it does not open by itself later");
    }

    #[test]
    fn a_selection_stays_only_while_its_lines_are_where_they_were() {
        let mut app = app();
        land(&mut app, false, Ok(file()));
        // Line 40 is the second row, below the first fold.
        let at = |col| Pos { line: 1, col };
        let held = Some(DiffSelection { pane: Pane::Right, anchor: at(0), caret: at(4) });
        app.session_mut().diff_selection = held;
        open(&mut app, 81);
        assert_eq!(app.session().diff_selection, held, "what opened is below it");
        open(&mut app, 1);
        assert_eq!(app.session().diff_selection, None, "its row number means another line now");
    }

    #[test]
    fn showing_everything_keeps_the_line_at_the_top_of_the_view() {
        let mut app = app();
        land(&mut app, false, Ok(file()));
        let row = app.diff_layout(Surface::Pane).row;
        // Rows: fold, 40, fold, 80, fold. The view starts at line 80.
        app.session_mut().diff_offset = 3.0 * row;
        let _ = app.update(Message::ToggleDiffUnchanged);
        assert!(app.diff_show_all);
        assert_eq!(folds(&app), []);
        assert_eq!(app.session().diff_offset, 79.0 * row);
        let _ = app.update(Message::ToggleDiffUnchanged);
        assert_eq!((folds(&app).len(), app.session().diff_offset), (3, 3.0 * row));
    }

    #[test]
    fn folding_again_shuts_the_ones_opened_by_hand_too() {
        let mut app = app();
        land(&mut app, false, Ok(file()));
        open(&mut app, 1);
        let _ = app.update(Message::ToggleDiffUnchanged);
        assert!(!app.diff_show_all, "with some open the button shuts them");
        assert_eq!(folds(&app).len(), 3);
    }

    #[test]
    fn the_same_file_read_again_keeps_its_folds_and_its_place() {
        let mut app = app();
        land(&mut app, false, Ok(file()));
        open(&mut app, 41);
        app.session_mut().diff_offset = 90.0;
        // Line 80 is staged: one change is left.
        load(&mut app, vec![Patch { hunks: vec![change(40)], ..patch("a.rs") }]);
        assert_eq!((folds(&app), app.session().diff_offset), (vec![(1, 39)], 90.0));

        app.session_mut().selection = Some(Selection::File { path: "b.rs".into(), place: FileDisposition::Unstaged });
        load(&mut app, vec![patch("b.rs")]);
        assert_eq!((app.session().diff_folds.any_open(), app.session().diff_offset), (false, 0.0), "another file starts at its top");
    }

    /// Three files of one commit, each with the two changes of [`patch`].
    fn several() -> GitApp {
        let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
        app.session_mut().selection = Some(Selection::File { path: "a.rs".into(), place: FileDisposition::Unstaged });
        load(&mut app, vec![patch("a.rs"), patch("src/b.rs"), patch("c.rs")]);
        app
    }

    /// The file rows, with `-` before a closed one, and how many rows of text are on show.
    fn files(app: &GitApp) -> (Vec<String>, usize) {
        let lines = app.diff_layout(Surface::Pane).lines;
        let named = lines.iter().filter_map(|line| match line {
            Line::File { path, shut, .. } => Some(format!("{}{path}", if *shut { "-" } else { "" })),
            _ => None,
        });
        (named.collect(), lines.iter().filter(|line| line.is_text()).count())
    }

    fn toggle(app: &mut GitApp, path: &str) {
        let _ = app.update(Message::ToggleDiffFile { surface: Surface::Pane, path: path.into() });
    }

    #[test]
    fn a_file_s_row_closes_it_and_opens_it_again() {
        let mut app = several();
        assert_eq!(files(&app), (vec!["a.rs".to_string(), "src/b.rs".into(), "c.rs".into()], 6));
        toggle(&mut app, "src/b.rs");
        assert_eq!(files(&app), (vec!["a.rs".to_string(), "-src/b.rs".into(), "c.rs".into()], 4));
        toggle(&mut app, "src/b.rs");
        assert_eq!(files(&app).1, 6);
    }

    #[test]
    fn every_file_closes_at_once_and_opens_at_once() {
        let mut app = several();
        toggle(&mut app, "c.rs");
        assert!(app.diff_files_closable(), "one is closed, two are not");
        let _ = app.update(Message::ToggleDiffFiles);
        assert_eq!(files(&app), (vec!["-a.rs".to_string(), "-src/b.rs".into(), "-c.rs".into()], 0));
        assert!(!app.diff_files_closable());
        let _ = app.update(Message::ToggleDiffFiles);
        assert_eq!(files(&app), (vec!["a.rs".to_string(), "src/b.rs".into(), "c.rs".into()], 6));
    }

    #[test]
    fn closing_keeps_the_file_at_the_top_of_the_view_there() {
        let mut app = several();
        app.diff_viewport = 40.0;
        let layout = app.diff_layout(Surface::Pane);
        let tops = crate::diff_select::tops(&layout);
        // Rows: a.rs, fold, 40, fold, 80, src/b.rs, fold, 40, … The view starts in src/b.rs.
        app.session_mut().diff_offset = tops[7];
        let _ = app.update(Message::ToggleDiffFiles);
        assert_eq!(app.session().diff_offset, crate::diff_view::FILE_HEIGHT, "its row is the second");
        let _ = app.update(Message::ToggleDiffFiles);
        assert_eq!(app.session().diff_offset, tops[5], "and it is at the top once open again");
        // A file below the view closes without moving what is in view.
        app.session_mut().diff_offset = tops[2];
        toggle(&mut app, "c.rs");
        assert_eq!(app.session().diff_offset, tops[2]);
    }

    #[test]
    fn closed_files_fit_the_view_without_a_scroll_past_their_end() {
        let mut app = several();
        app.diff_viewport = 400.0;
        let tops = crate::diff_select::tops(&app.diff_layout(Surface::Pane));
        app.session_mut().diff_offset = tops[11];
        let _ = app.update(Message::ToggleDiffFiles);
        assert_eq!(app.session().diff_offset, 0.0, "three rows are all there is to show");
    }

    #[test]
    fn closing_a_file_drops_a_selection_and_a_difference_that_moved() {
        let mut app = several();
        let at = |col| Pos { line: 7, col };
        app.session_mut().diff_selection = Some(DiffSelection { pane: Pane::Right, anchor: at(0), caret: at(4) });
        app.session_mut().diff_change = Some(3);
        toggle(&mut app, "c.rs");
        assert!(app.session().diff_selection.is_some(), "what closed is below it");
        toggle(&mut app, "a.rs");
        assert_eq!((app.session().diff_selection, app.session().diff_change), (None, None));
    }

    #[test]
    fn closed_files_stay_closed_when_the_same_diff_is_read_again() {
        let mut app = several();
        toggle(&mut app, "a.rs");
        toggle(&mut app, "c.rs");
        // The same commit read again, c.rs no longer in it.
        load(&mut app, vec![patch("a.rs"), patch("src/b.rs"), patch("d.rs")]);
        assert_eq!(files(&app).0, ["-a.rs", "src/b.rs", "d.rs"]);
        app.session_mut().selection = Some(Selection::File { path: "b.rs".into(), place: FileDisposition::Unstaged });
        load(&mut app, vec![patch("a.rs"), patch("b.rs")]);
        assert_eq!(files(&app).0, ["a.rs", "b.rs"], "another diff starts open");
    }

    #[test]
    fn compare_opens_its_folds_from_its_own_right_side() {
        let mut app = app();
        let _ = app.update(Message::OpenCompare { path: Some("a.rs".into()), against: None });
        let generation = app.compare.as_ref().expect("open").generation;
        let _ = app.update(Message::CompareLoaded { generation, result: Ok(patch("a.rs")) });
        let _ = app.update(Message::OpenDiffFold { surface: Surface::Compare, path: "a.rs".into(), first: 1 });
        let of = FoldsOf::Compare { generation };
        let _ = app.update(Message::DiffFileRead(FileRead { of, path: "a.rs".into(), asked: true, result: Ok(file()) }));
        let shut = |app: &GitApp, surface| app.diff_layout(surface).lines.iter().filter(|line| matches!(line, Line::Fold { .. })).count();
        assert_eq!((shut(&app, Surface::Compare), shut(&app, Surface::Pane)), (2, 2), "the pane's own stay shut");
        let _ = app.update(Message::CompareLoaded { generation, result: Ok(patch("a.rs")) });
        assert!(!app.compare.as_ref().expect("open").folds.any_open(), "another result starts folded");
    }
}

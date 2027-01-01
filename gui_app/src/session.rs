//! One open worktree tab: its adapter, [`AppState`], and UI bag.
//!
//! `GitApp` owns a `Vec<WorktreeSession>` and an active index. Everything
//! repository-scoped lives here so switching tabs is a pointer move, never a reload.

use std::collections::HashSet;

use core_domain::{AppSettings, AppState, Branch, FileDisposition, Hunk, Patch, ViewEvent};
use core_domain::WorktreeTabRetention;
use iced::widget::text_editor;

use crate::changes::{ChangeFilter, MarkedFile};
use crate::jobs::{PatchQuery, SharedRepository, WorktreeEdit};
use crate::selection::{visible_selection, Selection};

/// The message a commit records: the summary, then one blank line and the body when the body
/// has any text. A blank summary gives an empty message, whatever the body says: a body alone
/// is never a commit. Every way of committing builds its message here.
pub(crate) fn full_commit_message(summary: &str, body: &str) -> String {
    let summary = summary.trim();
    if summary.is_empty() {
        String::new()
    } else if body.trim().is_empty() {
        summary.to_string()
    } else {
        format!("{summary}\n\n{}", body.trim_end())
    }
}

/// Split a message into summary and body: the first line, then what follows once blank lines
/// are skipped.
pub(crate) fn split_summary_and_body(message: &str) -> (String, String) {
    let message = message.trim_start();
    let (summary, rest) = message.split_once('\n').unwrap_or((message, ""));
    let body = rest.trim_start_matches(['\r', '\n']).trim_end();
    (summary.trim_end().to_string(), body.to_string())
}

/// Diff lines drawn per "Show more" step. One widget per line, so this bounds layout cost.
pub(crate) const DIFF_LINES_PER_PAGE: usize = 400;

/// True when two worktree paths name the same folder. Git prints `D:/a/b`, the folder dialog
/// gives `D:\a\b`, and Windows paths ignore case, so compare a normalised form.
pub(crate) fn same_path(a: &str, b: &str) -> bool {
    fn normal(path: &str) -> String {
        let flat = path.trim().replace('\\', "/");
        let trimmed = flat.trim_end_matches('/');
        if cfg!(windows) {
            trimmed.to_lowercase()
        } else {
            trimmed.to_string()
        }
    }
    normal(a) == normal(b)
}

/// `path` as it is shown: on Windows with backslashes throughout. Git names linked worktrees
/// `D:/a/b` and the folder dialog gives `D:\a\b`, and the two read as different places side by
/// side. For the screen only: paths are kept, and compared, as they came.
pub(crate) fn shown_path(path: &str) -> String {
    if cfg!(windows) {
        path.replace('/', "\\")
    } else {
        path.to_string()
    }
}

/// Next session number. Process-wide, because opening a repository rebuilds `GitApp` and a
/// counter kept there would start again and hand an old number to a new session.
static NEXT_SESSION_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Names one session for its whole life. Never reused, so a result for a session that has
/// closed — even one reopened on the same folder — cannot reach its successor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SessionId(u64);

impl SessionId {
    fn next() -> Self {
        Self(NEXT_SESSION_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }

    /// Matches no session: for tests and for work not started by one.
    #[cfg(test)]
    pub(crate) const NONE: Self = Self(0);
}

/// What a background job remembers about the session that started it: who (to route the
/// result) and where (for the activity log and messages).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionKey {
    pub(crate) id: SessionId,
    pub(crate) path: String,
}

/// Outgoing and incoming counts for `branch`, given the header's `tracking` counts: the
/// checked-out local branch takes those, any other branch git's own.
pub(crate) fn branch_counts_with(tracking: Option<(usize, usize)>, branch: &core_domain::Branch) -> (usize, usize) {
    if branch.is_head && !branch.is_remote {
        if let Some(counts) = tracking {
            return counts;
        }
    }
    (branch.ahead, branch.behind)
}

/// Last folder name of a path, for tab and explorer labels. Falls back to the whole path.
pub(crate) fn basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
}

/// Which accordion section the user can collapse in the Explorer rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExplorerSection {
    Local,
    Remote,
    Worktrees,
    Stashes,
    Tags,
}

/// Collapsed state for each Explorer accordion section.
///
/// All fields default to `false` (open), matching the spec requirement that every
/// section starts visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct ExplorerCollapsed {
    pub local: bool,
    pub remote: bool,
    pub worktrees: bool,
    pub stashes: bool,
    pub tags: bool,
}


/// Where each commit row of a history list sits, in scroll px from the top of the list.
#[derive(Debug, Clone, Default)]
pub(crate) struct HistoryLayout {
    /// Commit id and top of each row, in drawing order (tops increase).
    pub(crate) rows: Vec<(String, f32)>,
}

impl HistoryLayout {
    /// The row under `offset`: its commit and top.
    pub(crate) fn row_at(&self, offset: f32) -> Option<(&str, f32)> {
        let after = self.rows.partition_point(|(_, top)| *top <= offset);
        after.checked_sub(1).map(|at| (self.rows[at].0.as_str(), self.rows[at].1))
    }

    pub(crate) fn top_of(&self, commit: &str) -> Option<f32> {
        self.rows.iter().find(|(id, _)| id == commit).map(|(_, top)| *top)
    }
}

/// A publish waiting on a create and its checkout: the remote, and the new branch's name
/// for the activity entry (the branch list is not yet re-read when the publish starts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingPublish {
    pub(crate) remote: String,
    pub(crate) branch: String,
}

/// Everything bound to one open worktree path.
pub(crate) struct WorktreeSession {
    /// This session's identity; background results are routed by it, never by path alone.
    pub(crate) id: SessionId,
    /// Absolute working directory this session opened.
    pub(crate) path: String,
    pub(crate) adapter: SharedRepository,
    pub(crate) state: AppState,
    pub(crate) selection: Option<Selection>,
    /// The commit's summary line. The rest of its message is `commit_body`.
    pub(crate) commit_message: String,
    pub(crate) commit_body: text_editor::Content,
    /// The Amend box is ticked, holding the HEAD id it was ticked on: committing replaces that
    /// commit instead of adding one, and is refused if HEAD is no longer it.
    pub(crate) amending: Option<String>,
    pub(crate) marked_files: Vec<MarkedFile>,
    /// What the changes list is narrowed to. Kept across refreshes.
    pub(crate) change_filter: ChangeFilter,
    /// Folder prefixes collapsed in Tree mode, keyed with their disposition.
    pub(crate) collapsed_dirs: HashSet<(FileDisposition, String)>,
    /// Staged / Unstaged / Untracked headers the user has folded shut.
    pub(crate) collapsed_sections: HashSet<FileDisposition>,
    pub(crate) patches: Vec<Patch>,
    pub(crate) patch_error: Option<String>,
    pub(crate) patch_pending: bool,
    pub(crate) patch_generation: u64,
    /// When set, the Diff pane shows only this path (from a commit/tag file click).
    pub(crate) focused_diff_path: Option<String>,
    /// When set, the Diff pane (and the Diff window's list) shows only the files under this
    /// folder of a commit, tag or stash. Read it through [`WorktreeSession::diff_folder`].
    pub(crate) focused_diff_folder: Option<DiffFolder>,
    /// How many diff lines the diff pane draws before offering "Show more".
    pub(crate) diff_lines_limit: usize,
    /// After a successful create, check out this local branch name in this session.
    pub(crate) pending_checkout: Option<String>,
    /// After that checkout, publish the new branch with its upstream set.
    pub(crate) pending_publish: Option<PendingPublish>,
    /// The push running is that publish: if it fails, the new branch is still re-read.
    pub(crate) chained_publish: bool,
    /// The push running here, so that the same one can be offered again if GitHub refuses it.
    pub(crate) pushing: Option<crate::push_blocked::PushAgain>,
    /// When true, the history graph shows only commits reachable from this session's HEAD.
    pub(crate) focus_current_branch: bool,
    /// Which Explorer accordion sections are currently collapsed.
    pub(crate) explorer_collapsed: ExplorerCollapsed,
    /// Branch-tree folders the user opened or closed, relative to their default
    /// (local folders and each remote start open; folders inside a remote start closed).
    pub(crate) ref_folders_toggled: HashSet<String>,
    /// Log filtered to this branch (local or remote name) after a click in the branch tree.
    /// `focus_current_branch` takes precedence.
    pub(crate) branch_filter: Option<String>,
    /// Log narrowed to commits by this author (the filter bar's User ▾).
    pub(crate) author_filter: Option<String>,
    /// The difference last jumped to in the Diff pane (‹ › arrows).
    pub(crate) diff_change: Option<usize>,
    /// Where a Shift-click range in the working tree starts: the last plain or Ctrl click.
    pub(crate) selection_anchor: Option<MarkedFile>,
    /// The commits selected together in the history, and where a Shift+click measures from.
    /// `selection` stays the one clicked last (the primary). Read through
    /// [`Self::marked_commits`], which answers only while that primary is one of them.
    pub(crate) commit_marks: crate::commit_marks::CommitMarks,
    /// What was read for `commit_marks`: the files of the selection and the file on show.
    pub(crate) commit_span: Option<crate::commit_span::SpanView>,
    /// Bumped whenever the file `commit_span` shows changes. See [`Self::pane_generation`].
    pub(crate) span_serial: u64,
    /// Commits asked for in the history: one page to start, one more each time the list is
    /// scrolled near its end. Kept across refreshes so a reload never cuts the history short.
    pub(crate) history_limit: usize,
    /// A next page of history is being read.
    pub(crate) history_more_pending: bool,
    /// The walk older pages come from. Replaced by [`Self::restart_history`] when the log is
    /// reloaded from the top, so the next page continues from what is then loaded.
    pub(crate) history_cursor: crate::jobs::HistoryCursor,
    /// When the page under way was asked for, for the perf trace.
    pub(crate) history_asked_at: Option<std::time::Instant>,
    /// The user reached the end of what has arrived while more was on its way: read bigger
    /// chunks until the history catches up.
    pub(crate) history_urgent: bool,
    /// Bumped whenever this tab's commits, branches, tags, checked-out commit or unpushed set change,
    /// so the history row index knows to rebuild (and only then).
    pub(crate) history_generation: u64,
    /// The history list's row index, built from the state above. See `history_index`.
    pub(crate) history_index: std::cell::RefCell<Option<crate::history_index::HistoryIndex>>,
    /// Which branch a commit is on, for the Diff window. See [`crate::diff_window::CommitBranches`].
    pub(crate) commit_branches: std::cell::RefCell<Option<crate::diff_window::CommitBranches>>,
    /// Where the history list was scrolled to, in px, and the commit at the top of the view
    /// then. The commit is the anchor: when newer commits arrive above it, returning scrolls
    /// to it rather than to a pixel offset that now shows something else.
    pub(crate) history_offset: f32,
    pub(crate) history_anchor: Option<String>,
    /// The history of one file, shown in place of the graph while it is open.
    pub(crate) file_history: Option<crate::file_history::FileHistory>,
    /// Who wrote each line of the file on show, in place of its diff while it is on.
    pub(crate) blame: Option<crate::blame::BlameView>,
    /// The branch deleted last here, to be offered back.
    pub(crate) deleted_branch: Option<core_domain::BranchDeletion>,
    /// The commits rewritten last here, to be taken back.
    pub(crate) tidied: Option<crate::tidy::Tidied>,
    /// Numbers the blame reads of this tab.
    pub(crate) blame_id: u64,
    /// Numbers the reads of file histories in this tab.
    pub(crate) file_history_id: u64,
    /// How far below the anchor commit's top the view was.
    pub(crate) history_anchor_within: f32,
    /// Where each commit row sat the last time this tab's history was drawn. Rows are as tall
    /// as their text, so this, not a fixed row height, maps a scroll offset to a commit.
    pub(crate) history_layout: std::cell::RefCell<HistoryLayout>,
    /// Where the Diff pane was scrolled to, in px.
    pub(crate) diff_offset: f32,
    /// The text selected in the Diff pane, or its bare caret.
    pub(crate) diff_selection: Option<crate::diff_select::DiffSelection>,
    /// How far the Diff pane's text is scrolled sideways, in characters, and how many fit.
    pub(crate) diff_columns: crate::diff_select::Columns,
    /// The unchanged lines opened in the Diff pane.
    pub(crate) diff_folds: crate::diff_folds::DiffFolds,
    /// The colours of the code in the Diff pane.
    pub(crate) diff_colours: crate::code_colours::DiffColours,
    /// What `patches` was read for, or is being: asked for again, it keeps its folds and its place.
    pub(crate) patch_shown: Option<PatchQuery>,
    /// Put the Diff pane back at `diff_offset` once the diff loads (after a return to this tab).
    pub(crate) diff_restore_pending: bool,
    /// Numbers this tab's loads. The parts read behind the graph carry it, and a part from an
    /// older load is dropped: a newer load's own parts are on their way.
    pub(crate) load_generation: u64,
    /// The extras part of load `load_generation` starts once its graph part lands, so it never
    /// competes with the read that lifts the loading cover.
    pub(crate) extras_after_graph: bool,
    /// Load this tab the first time it is shown (in front, or inspected), not before. Set for
    /// tabs put back at launch behind the front one, and for the tabs of a repository taken
    /// back, so a launch with many tabs reads about as much as a launch with one.
    pub(crate) load_on_show: bool,
    /// The changes part of load `load_generation` (status, line counts) has not landed yet.
    pub(crate) changes_pending: bool,
    /// The work holding this tab (`state.loading`) is an automatic fetch, or the reload after
    /// it. It keeps git actions waiting like any other, but never covers the window: the user
    /// did not ask for it. Cleared once `loading` ends.
    pub(crate) quiet_load: bool,
    /// The next `load_on_show` load is quiet (`quiet_load`): set for the tabs of a repository
    /// come back to warm, whose kept history stays on screen while git is read again.
    pub(crate) quiet_on_show: bool,
    /// He opened this tab himself (the Explorer, the `+` list, Ctrl+P, a menu, a pin or a row, the
    /// tab a new worktree opens), rather than the app (the repository's own folder on open, a tab
    /// put back). With a workspace picked, only such tabs show besides its rows. Kept while the tab
    /// is open, parked or not; never saved.
    pub(crate) opened_by_hand: bool,
}

impl WorktreeSession {
    /// Build a fresh session for `path`, seeding its state with the current settings.
    pub(crate) fn new(path: String, adapter: SharedRepository, settings: AppSettings) -> Self {
        let mut state = AppState::new();
        // The folds of the changes list are the same in every tab, and kept between runs.
        let collapsed_sections = settings.change_folds.places().collect();
        // Before the first read: whether the history holds what was fetched and not pulled.
        adapter.include_upstreams_in_history(settings.history_incoming);
        state.apply_event(ViewEvent::SettingsUpdated(settings));
        Self {
            id: SessionId::next(),
            path,
            adapter,
            state,
            selection: None,
            commit_message: String::new(),
            commit_body: text_editor::Content::new(),
            amending: None,
            marked_files: Vec::new(),
            change_filter: ChangeFilter::default(),
            collapsed_dirs: HashSet::new(),
            collapsed_sections,
            patches: Vec::new(),
            patch_error: None,
            patch_pending: false,
            patch_generation: 0,
            focused_diff_path: None,
            focused_diff_folder: None,
            diff_lines_limit: DIFF_LINES_PER_PAGE,
            pending_checkout: None,
            pending_publish: None,
            chained_publish: false,
            pushing: None,
            focus_current_branch: false,
            explorer_collapsed: ExplorerCollapsed::default(),
            ref_folders_toggled: HashSet::new(),
            branch_filter: None,
            author_filter: None,
            diff_change: None,
            selection_anchor: None,
            commit_marks: Default::default(),
            commit_span: None,
            span_serial: 0,
            history_limit: crate::jobs::COMMIT_PAGE_SIZE,
            history_more_pending: false,
            history_cursor: crate::jobs::HistoryCursor::default(),
            history_asked_at: None,
            history_urgent: false,
            history_generation: 0,
            history_index: std::cell::RefCell::new(None),
            commit_branches: std::cell::RefCell::new(None),
            history_offset: 0.0,
            history_anchor: None,
            blame: None,
            deleted_branch: None,
            tidied: None,
            blame_id: 0,
            file_history: None,
            file_history_id: 0,
            history_anchor_within: 0.0,
            history_layout: std::cell::RefCell::new(HistoryLayout::default()),
            diff_offset: 0.0,
            diff_selection: None,
            diff_columns: Default::default(),
            diff_folds: Default::default(),
            diff_colours: Default::default(),
            patch_shown: None,
            diff_restore_pending: false,
            load_generation: 0,
            extras_after_graph: false,
            load_on_show: false,
            changes_pending: false,
            quiet_load: false,
            quiet_on_show: false,
            opened_by_hand: false,
        }
    }

    /// Outgoing and incoming counts for `branch`. The checked-out branch reads the same
    /// tracking state as the header (`git rev-list @{upstream}...HEAD`), so the two can never
    /// disagree; other branches read git's `for-each-ref` tracking.
    pub(crate) fn branch_counts(&self, branch: &core_domain::Branch) -> (usize, usize) {
        branch_counts_with(self.tracking_counts(), branch)
    }

    /// The header's own counts for the checked-out branch, when the status has them.
    pub(crate) fn tracking_counts(&self) -> Option<(usize, usize)> {
        self.state.current_status.as_ref().and_then(|status| status.tracking.as_ref()).map(|tracking| (tracking.ahead, tracking.behind))
    }

    /// Remember a history scroll: the offset and the commit then at the top of the view.
    pub(crate) fn note_history_scroll(&mut self, offset: f32) {
        self.history_offset = offset.max(0.0);
        let layout = self.history_layout.borrow();
        if let Some((id, top)) = layout.row_at(self.history_offset) {
            self.history_anchor = Some(id.to_string());
            self.history_anchor_within = self.history_offset - top;
            return;
        }
        drop(layout);
        // Not drawn yet: fall back to whole rows of the base height.
        let row_height = crate::commit_graph::ROW_HEIGHT;
        let row = (self.history_offset / row_height) as usize;
        self.history_anchor = self.state.dag_nodes.get(row).map(|node| node.commit_id.clone());
        self.history_anchor_within = self.history_offset % row_height;
    }

    /// The offset that puts the anchor commit back at the top of the view, keeping how far
    /// into its row the view was. Falls back to the plain offset when the anchor is gone
    /// (rewritten history, a reset) or was never set.
    pub(crate) fn anchored_history_offset(&self) -> f32 {
        let Some(anchor) = self.history_anchor.as_ref() else {
            return self.history_offset;
        };
        if let Some(top) = self.history_layout.borrow().top_of(anchor) {
            return top + self.history_anchor_within;
        }
        let row_height = crate::commit_graph::ROW_HEIGHT;
        self.state
            .dag_nodes
            .iter()
            .position(|node| &node.commit_id == anchor)
            .map(|row| row as f32 * row_height + self.history_anchor_within)
            .unwrap_or(self.history_offset)
    }

    /// True when the last read filled the page, so older commits may exist.
    pub(crate) fn history_may_have_more(&self) -> bool {
        self.state.commits.len() >= self.history_limit
    }

    /// Forget the walk. The log was reloaded from the top, so the next page starts a new walk
    /// that leaves out everything loaded by then. A page still on its way from the old walk
    /// is harmless: what it brings is appended once and never twice.
    pub(crate) fn restart_history(&mut self) {
        self.history_cursor = crate::jobs::HistoryCursor::default();
    }

    /// Let go of the walk while no page is being read: it keeps a thread, the repository's packs
    /// open and some megabytes of what it has read. Should older history be asked for again, a new
    /// walk starts and leaves out what is loaded.
    pub(crate) fn release_history(&mut self) {
        if !self.history_more_pending {
            self.restart_history();
        }
    }

    /// Ids of every loaded commit, for a new walk to leave out.
    pub(crate) fn loaded_commit_ids(&self) -> Vec<String> {
        self.state.commits.iter().map(|commit| commit.id.clone()).collect()
    }

    /// Add the commits of `page` that are not loaded yet, in their order, after the loaded
    /// ones. True when something was added (the graph and the row index then rebuild).
    pub(crate) fn append_history(&mut self, page: Vec<core_domain::Commit>) -> bool {
        let known: HashSet<&str> = self.state.commits.iter().map(|commit| commit.id.as_str()).collect();
        let fresh: Vec<core_domain::Commit> = page.into_iter().filter(|commit| !known.contains(commit.id.as_str())).collect();
        if fresh.is_empty() {
            return false;
        }
        let mut all = std::mem::take(&mut self.state.commits);
        all.extend(fresh);
        // Older commits of the same history: what it was read from still holds.
        let roots = self.state.history_roots.take();
        self.state.apply_event(ViewEvent::LogUpdated(all));
        self.state.history_roots = roots;
        true
    }

    /// Identity plus path, for a job this session starts.
    pub(crate) fn key(&self) -> SessionKey {
        SessionKey {
            id: self.id,
            path: self.path.clone(),
        }
    }

    /// The query the diff pane should load for the current selection, or `None` when the
    /// selection draws no patch (a branch, remote, or non-file row).
    pub(crate) fn patch_query(&self) -> Option<PatchQuery> {
        match self.selection.clone() {
            Some(Selection::Commit { id } | Selection::Tag { commit_id: id, .. }) => {
                Some(PatchQuery::Commit(id))
            }
            Some(Selection::File { path, place }) => Some(PatchQuery::File { path, place }),
            // A stash is a commit; its first-parent diff is the stashed change.
            Some(Selection::Stash { commit_id, .. }) => self
                .state
                .stashes
                .iter()
                .find(|stash| stash.commit_id == commit_id)
                .map(|stash| PatchQuery::Commit(stash.commit_id.clone())),
            _ => None,
        }
    }

    /// Where the hunks on show can be staged, unstaged or discarded: in a file of the working tree
    /// or the index, never in a commit. Not in a diff that leaves line ends out, whose hunks do
    /// not say what is in the file; a new file has none to leave out.
    pub(crate) fn hunk_place(&self) -> Option<FileDisposition> {
        let Some(Selection::File { place, .. }) = &self.selection else {
            return None;
        };
        let whole = self.state.settings.diffs.line_ends == core_domain::LineEnds::Show;
        (whole || *place == FileDisposition::Untracked).then_some(*place)
    }

    pub(crate) fn hunk_at(&self, path: &str, index: usize) -> Option<Hunk> {
        self.patches
            .iter()
            .find(|patch| patch.path == path)
            .and_then(|patch| patch.hunks.get(index))
            .cloned()
    }

    /// The commits selected together, when there are several: two or more, the selected commit
    /// among them. `None` is the plain selection of one thing, as before.
    pub(crate) fn marked_commits(&self) -> Option<&[String]> {
        let Some(Selection::Commit { id }) = &self.selection else {
            return None;
        };
        let marked = &self.commit_marks.marked;
        (marked.len() > 1 && marked.contains(id)).then_some(marked.as_slice())
    }

    /// Forgets the marks once the selection is no longer one of them: another kind of row was
    /// selected, or a commit some other way than by a press on its row.
    pub(crate) fn settle_commit_marks(&mut self) {
        if self.marked_commits().is_some() {
            return;
        }
        self.commit_marks.marked.clear();
        self.commit_span = None;
        if !matches!(self.selection, Some(Selection::Commit { .. })) {
            self.commit_marks.anchor = None;
        }
    }

    /// After the history was read again: marked commits that are gone drop out. When the
    /// selected one is among them, the latest marked that is left takes its place.
    fn prune_commit_marks(&mut self) {
        if self.commit_marks.marked.is_empty() {
            return;
        }
        let loaded: HashSet<&str> = self.state.commits.iter().map(|commit| commit.id.as_str()).collect();
        let last = crate::commit_marks::retain(&mut self.commit_marks, |id| loaded.contains(id));
        if let Some(Selection::Commit { id }) = &self.selection {
            if !loaded.contains(id.as_str()) {
                if let Some(next) = last.or_else(|| self.commit_marks.marked.last().cloned()) {
                    self.selection = Some(Selection::Commit { id: next });
                }
            }
        }
    }

    /// The diff the pane has on show, for reading its new side: the selection's, or with several
    /// commits selected the newest version of the file their comparison ends at.
    pub(crate) fn pane_query(&self) -> Option<PatchQuery> {
        if self.marked_commits().is_none() {
            return self.patch_query();
        }
        let right = self.commit_span.as_ref()?.shown.as_ref()?.comparison.right.as_ref()?;
        Some(PatchQuery::Commit(right.revision.clone()))
    }

    pub(crate) fn reconcile_selection(&mut self) {
        self.prune_commit_marks();
        let Some(stored) = self.selection.clone() else {
            return;
        };
        let visible = self.shown_selection();
        if matches!(
            stored,
            Selection::File { .. }
                | Selection::Commit { .. }
                | Selection::Stash { .. }
                | Selection::Tag { .. }
        ) && matches!(visible, Selection::Branch { .. })
        {
            self.selection = None;
            return;
        }
        self.selection = Some(visible);
    }

    /// Every changed file the filter shows.
    pub(crate) fn all_changed_files(&self) -> Vec<MarkedFile> {
        let Some(status) = &self.state.current_status else {
            return Vec::new();
        };
        let mut marks = Vec::new();
        for (files, place) in [
            (&status.staged_files, FileDisposition::Staged),
            (&status.unstaged_files, FileDisposition::Unstaged),
            (&status.untracked_files, FileDisposition::Untracked),
        ] {
            for path in files.iter().filter(|path| self.shows(place, path)) {
                marks.push(MarkedFile {
                    path: path.clone(),
                    place,
                });
            }
        }
        marks
    }

    /// Whether the changes list shows `path` in `place`: the filter lets it through, and it is
    /// not an Unversioned File while those are hidden (Settings → Changes).
    fn shows(&self, place: FileDisposition, path: &str) -> bool {
        if place == FileDisposition::Untracked && !self.state.settings.show_untracked {
            return false;
        }
        let Some(status) = self.state.current_status.as_ref() else {
            return true;
        };
        crate::changes::filter_matches(&self.change_filter, path, place, status.kinds.of(place, path))
    }

    /// Drops the marks, and the Shift anchor, that the list now hides (the filter, or hidden
    /// Unversioned Files), so no action on the selection can reach a file the user cannot see.
    pub(crate) fn drop_hidden_marks(&mut self) {
        if !self.change_filter.is_active() && self.state.settings.show_untracked {
            return;
        }
        let marks = std::mem::take(&mut self.marked_files);
        self.marked_files = marks.into_iter().filter(|mark| self.shows(mark.place, &mark.path)).collect();
        if self.selection_anchor.as_ref().is_some_and(|anchor| !self.shows(anchor.place, &anchor.path)) {
            self.selection_anchor = None;
        }
    }

    pub(crate) fn retain_marks(&mut self) {
        let Some(status) = &self.state.current_status else {
            self.marked_files.clear();
            return;
        };
        self.marked_files.retain(|mark| {
            let files = match mark.place {
                FileDisposition::Staged => &status.staged_files,
                FileDisposition::Unstaged => &status.unstaged_files,
                FileDisposition::Untracked => &status.untracked_files,
            };
            files.iter().any(|path| path == &mark.path)
        });
        // A refresh can turn a marked file into one the filter hides (Modified to Deleted).
        self.drop_hidden_marks();
    }

    pub(crate) fn shown_selection(&self) -> Selection {
        // A file's history reaches commits the graph has not loaded.
        if let Some(Selection::Commit { id }) = &self.selection {
            if self.file_history.as_ref().is_some_and(|history| history.commit(id).is_some()) {
                return Selection::Commit { id: id.clone() };
            }
        }
        visible_selection(
            self.selection.as_ref(),
            &self.state.branches,
            &self.state.commits,
            &self.state.stashes,
            &self.state.tags,
            self.state.current_status.as_ref(),
        )
    }

    /// Whether a branch-tree folder is open: its default, flipped when the user toggled it.
    pub(crate) fn ref_folder_open(&self, key: &str) -> bool {
        // "remote/<name>" is one segment deep; anything deeper inside a remote starts closed.
        let default_open = !key.starts_with("remote/") || key.matches('/').count() <= 1;
        default_open != self.ref_folders_toggled.contains(key)
    }

    /// The diff file one step after (or before) the focused one, in patch order. With no file
    /// focused, forward is the first and back the last. `None` at either end.
    pub(crate) fn diff_step(&self, forward: bool) -> Option<String> {
        let paths: Vec<&str> = self.diff_files().iter().map(|patch| patch.path.as_str()).collect();
        let at = self
            .focused_diff_path
            .as_deref()
            .and_then(|focused| paths.iter().position(|path| *path == focused));
        let next = match (at, forward) {
            (None, true) => Some(0),
            (None, false) => paths.len().checked_sub(1),
            (Some(index), true) => Some(index + 1),
            (Some(index), false) => index.checked_sub(1),
        };
        next.and_then(|index| paths.get(index)).map(|path| (*path).to_string())
    }

    /// The folder the diff is narrowed to, while its range still holds exactly its files: the
    /// patches may have been read again, or be on their way, since it was selected.
    pub(crate) fn diff_folder(&self) -> Option<&DiffFolder> {
        let folder = self.focused_diff_folder.as_ref()?;
        let range = &folder.range;
        let inside = |at: usize| self.patches.get(at).is_some_and(|patch| folder.holds(&patch.path));
        let whole = !range.is_empty()
            && inside(range.start)
            && inside(range.end - 1)
            && !range.start.checked_sub(1).is_some_and(inside)
            && !inside(range.end);
        whole.then_some(folder)
    }

    /// The selected commit's files as the diff lists them: all of them, or those of the folder
    /// it is narrowed to.
    pub(crate) fn diff_files(&self) -> &[core_domain::Patch] {
        match self.diff_folder() {
            Some(folder) => &self.patches[folder.range.clone()],
            None => &self.patches,
        }
    }

    /// Where `folder`'s files are in the patches, as one range. Patches come in path order, so
    /// they are side by side; if these are not, they are put in path order first. `None` when
    /// no file is under it.
    fn folder_range(&mut self, folder: &str) -> Option<std::ops::Range<usize>> {
        let holds = |patch: &core_domain::Patch| DiffFolder::path_holds(folder, &patch.path);
        let count = self.patches.iter().filter(|patch| holds(patch)).count();
        let start = self.patches.iter().position(holds)?;
        if !self.patches[start..].iter().take(count).all(holds) {
            self.patches.sort_by(|a, b| a.path.cmp(&b.path));
            let start = self.patches.iter().position(holds)?;
            return Some(start..start + count);
        }
        Some(start..start + count)
    }

    /// Another diff is on show: what was kept of the last one counts in lines that are gone.
    fn another_diff(&mut self) {
        self.diff_change = None;
        self.blame = None;
        self.span_serial = self.span_serial.wrapping_add(1);
        self.diff_lines_limit = DIFF_LINES_PER_PAGE;
        self.diff_folds = Default::default();
        self.diff_colours = Default::default();
        self.diff_selection = None;
        self.diff_columns.first = 0;
    }

    /// Narrow the diff to the files under `folder`. False, and nothing changed, when it has none.
    pub(crate) fn select_diff_folder(&mut self, folder: &str) -> bool {
        let Some(range) = self.folder_range(folder) else {
            return false;
        };
        self.focused_diff_folder = Some(DiffFolder { path: folder.to_string(), range });
        self.focused_diff_path = None;
        self.another_diff();
        true
    }

    /// Show every file again. False when no folder was selected.
    pub(crate) fn clear_diff_folder(&mut self) -> bool {
        if self.focused_diff_folder.take().is_none() {
            return false;
        }
        self.another_diff();
        true
    }

    /// The patches were read again: find the selected folder's files in them, or let it go.
    pub(crate) fn keep_diff_folder(&mut self) {
        if let Some(folder) = self.focused_diff_folder.take() {
            self.focused_diff_folder = self.folder_range(&folder.path).map(|range| DiffFolder { range, ..folder });
        }
    }

    pub(crate) fn toggle_ref_folder(&mut self, key: &str) {
        if !self.ref_folders_toggled.remove(key) {
            self.ref_folders_toggled.insert(key.to_string());
        }
    }

    pub(crate) fn local_branch(&self, name: &str) -> Option<&Branch> {
        self.state
            .branches
            .iter()
            .find(|branch| !branch.is_remote && branch.name == name)
    }

    pub(crate) fn remote_branch(&self, name: &str) -> Option<&Branch> {
        self.state
            .branches
            .iter()
            .find(|branch| branch.is_remote && branch.name == name)
    }

    /// A commit the graph has loaded, or the file history that is open.
    pub(crate) fn commit(&self, id: &str) -> Option<&core_domain::Commit> {
        self.state
            .commits
            .iter()
            .find(|commit| commit.id == id)
            .or_else(|| self.file_history.as_ref()?.commit(id))
    }

    pub(crate) fn commit_loaded(&self, id: &str) -> bool {
        self.commit(id).is_some()
    }

    /// Flip the collapsed flag for one Explorer accordion section.
    pub(crate) fn toggle_explorer(&mut self, section: ExplorerSection) {
        match section {
            ExplorerSection::Local => {
                self.explorer_collapsed.local = !self.explorer_collapsed.local;
            }
            ExplorerSection::Remote => {
                self.explorer_collapsed.remote = !self.explorer_collapsed.remote;
            }
            ExplorerSection::Worktrees => {
                self.explorer_collapsed.worktrees = !self.explorer_collapsed.worktrees;
            }
            ExplorerSection::Stashes => {
                self.explorer_collapsed.stashes = !self.explorer_collapsed.stashes;
            }
            ExplorerSection::Tags => {
                self.explorer_collapsed.tags = !self.explorer_collapsed.tags;
            }
        }
    }

    /// The commit this tab's summary and body describe: a new commit, or, while Amend is
    /// ticked, a replacement for the HEAD the draft was prepared for (the one Amend was
    /// ticked on), never whatever HEAD has become since.
    pub(crate) fn commit_edit(&self) -> WorktreeEdit {
        let message = full_commit_message(&self.commit_message, &self.commit_body.text());
        if let Some(head) = &self.amending {
            WorktreeEdit::Amend {
                message,
                expected_head: head.clone(),
            }
        } else {
            WorktreeEdit::Commit(message)
        }
    }

    /// Neither the summary nor the body holds any text: a prefill (Amend's, Undo's) may fill
    /// it without losing anything the user typed.
    pub(crate) fn draft_is_empty(&self) -> bool {
        self.commit_message.trim().is_empty() && self.commit_body.text().trim().is_empty()
    }

    /// The HEAD commit as this tab last read it; `None` before the first commit or the first load.
    pub(crate) fn seen_head(&self) -> Option<&str> {
        self.state.current_status.as_ref()?.head_commit_id.as_deref()
    }

    /// The HEAD commit has more than one parent. False while it is not loaded.
    pub(crate) fn head_is_merge(&self) -> bool {
        let Some(head) = self.seen_head() else {
            return false;
        };
        // HEAD is among the newest commits, so this stops near the start of the list.
        self.state
            .commits
            .iter()
            .find(|commit| commit.id == head)
            .is_some_and(|commit| commit.parent_ids.len() > 1)
    }

    /// `head` is on a remote already, so rewriting it means the next push must force.
    /// Without a remote nothing is pushed; with one, `unpushed` lists what no remote has.
    pub(crate) fn head_is_on_a_remote(&self, head: &str) -> bool {
        !self.state.remotes.is_empty() && !self.state.unpushed.contains(head)
    }

    /// Empty the summary and the body.
    pub(crate) fn clear_commit_message(&mut self) {
        self.commit_message.clear();
        self.commit_body = text_editor::Content::new();
    }

    #[cfg(test)]
    pub(crate) fn test_stub() -> Self {
        use std::sync::Arc;
        Self::new(
            r"D:\repo".to_string(),
            Arc::new(test_support::FakeGitRepository::ok()),
            AppSettings::default(),
        )
    }
}

/// What a session keeps when the user switches away from its tab. Pure; unit-tested here.
pub(crate) fn apply_retention(session: &mut WorktreeSession, mode: WorktreeTabRetention) {
    match mode {
        WorktreeTabRetention::Full => {}
        WorktreeTabRetention::Partial => {
            clear_selection(session);
        }
        WorktreeTabRetention::PathOnly => {
            clear_selection(session);
            session.clear_commit_message();
            session.amending = None;
            session.marked_files.clear();
            session.change_filter = ChangeFilter::default();
        }
    }
}

/// Forget the selection and the diff drawn for it. Without clearing the patches the Diff pane
/// would keep showing the old selection's diff when the tab comes back; bumping the generation
/// drops a patch load still in flight.
/// A folder of the selected commit that the diff is narrowed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffFolder {
    /// From the repository's root, with no slash at either end: `src/view`.
    pub(crate) path: String,
    /// Where its files are in the session's patches.
    pub(crate) range: std::ops::Range<usize>,
}

impl DiffFolder {
    /// Whether `path` is a file somewhere under this folder.
    pub(crate) fn holds(&self, path: &str) -> bool {
        Self::path_holds(&self.path, path)
    }

    /// `src` holds `src/a.rs` and `src/view/b.rs`, and neither `src2/a.rs` nor `src`.
    fn path_holds(folder: &str, path: &str) -> bool {
        path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
    }
}

fn clear_selection(session: &mut WorktreeSession) {
    session.selection = None;
    session.commit_marks = Default::default();
    session.commit_span = None;
    session.focused_diff_path = None;
    session.focused_diff_folder = None;
    session.patches.clear();
    session.patch_error = None;
    session.patch_pending = false;
    session.patch_generation = session.patch_generation.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::{ChangeChip, ChangeFilter, MarkedFile};
    use crate::selection::Selection;
    use core_domain::{FileDisposition, WorktreeTabRetention};

    #[test]
    fn a_path_is_shown_with_one_kind_of_separator() {
        let mixed = "C:/Repos/wt\\docs";
        assert_eq!(shown_path(mixed), if cfg!(windows) { "C:\\Repos\\wt\\docs" } else { mixed });
        assert_eq!(shown_path(""), "");
    }

    #[test]
    fn a_head_is_on_a_remote_only_when_the_repository_has_one() {
        use core_domain::ViewEvent;
        let mut session = WorktreeSession::test_stub();
        // A remote-tracking branch left behind by a removed remote is not a remote.
        session.state.apply_event(ViewEvent::BranchesUpdated(vec![core_domain::Branch {
            name: "gone/main".into(),
            is_remote: true,
            is_head: false,
            tip: "abc".into(),
            ahead: 0,
            behind: 0,
        }]));
        assert!(!session.head_is_on_a_remote("abc"));
        // A remote that was never fetched still makes a pushed HEAD's rewrite need a force push.
        session.state.apply_event(ViewEvent::BranchesUpdated(vec![]));
        session.state.apply_event(ViewEvent::RemotesUpdated(vec!["origin".into()]));
        assert!(session.head_is_on_a_remote("abc"));
        session.state.apply_event(ViewEvent::UnpushedUpdated(vec!["abc".into()]));
        assert!(!session.head_is_on_a_remote("abc"));
    }

    #[test]
    fn explorer_collapsed_defaults_open_except_optional() {
        let session = WorktreeSession::test_stub();
        assert!(!session.explorer_collapsed.local);
        assert!(!session.explorer_collapsed.remote);
        assert!(!session.explorer_collapsed.worktrees);
        assert!(!session.explorer_collapsed.stashes);
        assert!(!session.explorer_collapsed.tags);
    }

    #[test]
    fn toggle_explorer_section_flips_one_flag() {
        let mut session = WorktreeSession::test_stub();
        session.toggle_explorer(ExplorerSection::Stashes);
        assert!(session.explorer_collapsed.stashes);
        assert!(!session.explorer_collapsed.local);
    }

    #[test]
    fn toggle_explorer_section_twice_restores_open() {
        let mut session = WorktreeSession::test_stub();
        session.toggle_explorer(ExplorerSection::Tags);
        session.toggle_explorer(ExplorerSection::Tags);
        assert!(!session.explorer_collapsed.tags);
    }

    #[test]
    fn ref_folders_default_open_locally_and_closed_inside_a_remote() {
        let mut session = WorktreeSession::test_stub();
        assert!(session.ref_folder_open("local/feature"));
        assert!(session.ref_folder_open("remote/origin"));
        assert!(!session.ref_folder_open("remote/origin/EYC"));
        session.toggle_ref_folder("remote/origin/EYC");
        assert!(session.ref_folder_open("remote/origin/EYC"));
        session.toggle_ref_folder("local/feature");
        assert!(!session.ref_folder_open("local/feature"));
    }

    #[test]
    fn diff_step_walks_the_files_and_stops_at_the_ends() {
        let mut session = WorktreeSession::test_stub();
        session.patches = ["a", "b", "c"]
            .into_iter()
            .map(|path| core_domain::Patch { path: path.into(), hunks: vec![], binary: false, kind: core_domain::ChangeKind::Modified, old_path: None })
            .collect();
        assert_eq!(session.diff_step(true).as_deref(), Some("a"));
        assert_eq!(session.diff_step(false).as_deref(), Some("c"));
        session.focused_diff_path = Some("b".into());
        assert_eq!(session.diff_step(true).as_deref(), Some("c"));
        assert_eq!(session.diff_step(false).as_deref(), Some("a"));
        session.focused_diff_path = Some("c".into());
        assert_eq!(session.diff_step(true), None);
    }

    fn with_files(paths: &[&str]) -> WorktreeSession {
        let mut session = WorktreeSession::test_stub();
        session.patches = paths
            .iter()
            .map(|path| core_domain::Patch { path: (*path).into(), hunks: vec![], binary: false, kind: core_domain::ChangeKind::Modified, old_path: None })
            .collect();
        session
    }

    fn shown(session: &WorktreeSession) -> Vec<&str> {
        session.diff_files().iter().map(|patch| patch.path.as_str()).collect()
    }

    #[test]
    fn a_selected_folder_narrows_the_diff_to_its_files_and_stepping_stays_in_it() {
        let mut session = with_files(&["main.js", "src/a.ts", "src/view/b.ts", "src2/c.ts", "zed.md"]);
        session.focused_diff_path = Some("zed.md".into());
        assert!(session.select_diff_folder("src"));
        assert_eq!(shown(&session), ["src/a.ts", "src/view/b.ts"], "src2 only starts with its name");
        assert_eq!(session.focused_diff_path, None, "the folder replaces the one file");
        assert_eq!(session.diff_step(true).as_deref(), Some("src/a.ts"));
        session.focused_diff_path = Some("src/view/b.ts".into());
        assert_eq!(session.diff_step(true), None, "the folder's last file is the end");
        assert_eq!(session.diff_step(false).as_deref(), Some("src/a.ts"));
        assert!(session.clear_diff_folder());
        assert_eq!(shown(&session).len(), 5);
        assert!(!session.clear_diff_folder());
    }

    #[test]
    fn a_folder_with_no_file_is_not_selected() {
        let mut session = with_files(&["main.js", "src/a.ts"]);
        assert!(!session.select_diff_folder("docs"));
        assert!(!session.select_diff_folder("main.js"), "a file is no folder");
        assert_eq!(session.focused_diff_folder, None);
        assert_eq!(shown(&session), ["main.js", "src/a.ts"]);
    }

    #[test]
    fn files_out_of_path_order_are_put_in_order_so_a_folder_is_one_range() {
        let mut session = with_files(&["src/a.ts", "main.js", "src/b.ts"]);
        assert!(session.select_diff_folder("src"));
        assert_eq!(shown(&session), ["src/a.ts", "src/b.ts"]);
        assert_eq!(session.patches.len(), 3, "none is lost");
    }

    #[test]
    fn a_folder_selected_before_the_patches_changed_never_shows_other_files() {
        let mut session = with_files(&["main.js", "src/a.ts", "src/b.ts"]);
        assert!(session.select_diff_folder("src"));
        // Being read again: nothing to narrow.
        let kept = std::mem::take(&mut session.patches);
        assert!(session.diff_folder().is_none());
        assert!(shown(&session).is_empty());
        // Read again, with a file more before it: the range is found again.
        session.patches = with_files(&["a.md", "main.js", "src/a.ts", "src/b.ts"]).patches;
        assert!(session.diff_folder().is_none(), "the old range holds main.js");
        assert_eq!(shown(&session).len(), 4);
        session.keep_diff_folder();
        assert_eq!(shown(&session), ["src/a.ts", "src/b.ts"]);
        // Another commit's files, with none under it: the folder is let go.
        session.patches = with_files(&["docs/x.md"]).patches;
        session.keep_diff_folder();
        assert_eq!(session.focused_diff_folder, None);
        drop(kept);
    }

    #[test]
    fn narrowing_starts_another_diff() {
        let mut session = with_files(&["main.js", "src/a.ts"]);
        session.diff_change = Some(3);
        session.diff_lines_limit = 9;
        let before = session.pane_generation();
        assert!(session.select_diff_folder("src"));
        assert_eq!(session.diff_change, None);
        assert_eq!(session.diff_lines_limit, DIFF_LINES_PER_PAGE);
        assert_ne!(session.pane_generation(), before, "a read for the diff before is dropped");
    }

    fn dirty_session() -> WorktreeSession {
        let mut session = WorktreeSession::test_stub();
        session.commit_message = "wip".into();
        session.commit_body = text_editor::Content::with_text("details");
        session.marked_files = vec![MarkedFile {
            path: "a.rs".into(),
            place: FileDisposition::Unstaged,
        }];
        session.selection = Some(Selection::Commit { id: "abc".into() });
        session.focused_diff_path = Some("a.rs".into());
        session
    }

    #[test]
    fn same_path_ignores_slash_direction_and_trailing_separators() {
        assert!(same_path(r"D:\repo\wt", "D:/repo/wt/"));
        assert!(!same_path(r"D:\repo\wt", r"D:\repo\other"));
    }

    #[test]
    fn basename_is_the_last_folder() {
        assert_eq!(basename(r"D:\repo\wt"), "wt");
        assert_eq!(basename("D:/repo/wt/"), "wt");
        assert_eq!(basename("solo"), "solo");
    }

    #[test]
    fn partial_clears_selection_keeps_message_and_marks() {
        let mut session = dirty_session();
        apply_retention(&mut session, WorktreeTabRetention::Partial);
        assert_eq!(session.commit_message, "wip");
        assert_eq!(session.marked_files.len(), 1);
        assert!(session.selection.is_none());
        assert!(session.focused_diff_path.is_none());
    }

    #[test]
    fn leaving_with_a_cleared_selection_also_clears_its_diff() {
        let mut session = dirty_session();
        session.patches = vec![core_domain::Patch {
            path: "a.rs".into(),
            hunks: vec![],
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        }];
        session.patch_pending = true;
        let generation = session.patch_generation;
        apply_retention(&mut session, WorktreeTabRetention::Partial);
        assert!(session.patches.is_empty());
        assert!(!session.patch_pending);
        assert_ne!(session.patch_generation, generation);
    }

    #[test]
    fn full_keeps_the_diff() {
        let mut session = dirty_session();
        session.patches = vec![core_domain::Patch {
            path: "a.rs".into(),
            hunks: vec![],
            binary: false,
            kind: core_domain::ChangeKind::Modified,
            old_path: None,
        }];
        apply_retention(&mut session, WorktreeTabRetention::Full);
        assert_eq!(session.patches.len(), 1);
    }

    #[test]
    fn full_keeps_everything() {
        let mut session = dirty_session();
        apply_retention(&mut session, WorktreeTabRetention::Full);
        assert_eq!(session.commit_message, "wip");
        assert_eq!(session.marked_files.len(), 1);
        assert!(session.selection.is_some());
        assert_eq!(session.focused_diff_path.as_deref(), Some("a.rs"));
    }

    #[test]
    fn a_body_follows_the_summary_after_one_blank_line() {
        assert_eq!(full_commit_message(" Fix parser ", "Long story.\n\n"), "Fix parser\n\nLong story.");
        assert_eq!(full_commit_message("Fix parser", "  \n"), "Fix parser");
        assert_eq!(full_commit_message("  ", "why"), "");
    }

    #[test]
    fn a_suggestion_splits_into_summary_and_body() {
        assert_eq!(split_summary_and_body("Fix parser"), ("Fix parser".to_string(), String::new()));
        assert_eq!(
            split_summary_and_body("Fix parser\n\n\nLong story.\nMore.\n"),
            ("Fix parser".to_string(), "Long story.\nMore.".to_string())
        );
        assert_eq!(
            split_summary_and_body("Fix parser\r\n\r\nBody"),
            ("Fix parser".to_string(), "Body".to_string())
        );
    }

    #[test]
    fn the_commit_edit_carries_summary_and_body() {
        let mut session = WorktreeSession::test_stub();
        session.commit_message = "Fix parser".into();
        session.commit_body = text_editor::Content::with_text("Long story.\n");
        assert!(matches!(
            session.commit_edit(),
            WorktreeEdit::Commit(message) if message == "Fix parser\n\nLong story."
        ));
    }

    #[test]
    fn partial_and_full_keep_the_body() {
        for mode in [WorktreeTabRetention::Partial, WorktreeTabRetention::Full] {
            let mut session = dirty_session();
            apply_retention(&mut session, mode);
            assert_eq!(session.commit_body.text().trim_end(), "details");
        }
    }

    #[test]
    fn path_only_unticks_amend_and_the_others_keep_it() {
        let mut session = dirty_session();
        session.amending = Some("abc".into());
        apply_retention(&mut session, WorktreeTabRetention::Partial);
        assert_eq!(session.amending.as_deref(), Some("abc"));
        apply_retention(&mut session, WorktreeTabRetention::PathOnly);
        assert_eq!(session.amending, None);
    }

    #[test]
    fn path_only_clears_summary_and_body() {
        let mut session = dirty_session();
        apply_retention(&mut session, WorktreeTabRetention::PathOnly);
        assert!(session.commit_message.is_empty());
        assert!(session.commit_body.text().trim().is_empty());
    }

    #[test]
    fn the_filter_survives_partial_and_full_and_path_only_clears_it() {
        for (mode, kept) in [
            (WorktreeTabRetention::Full, true),
            (WorktreeTabRetention::Partial, true),
            (WorktreeTabRetention::PathOnly, false),
        ] {
            let mut session = dirty_session();
            session.change_filter.text = "rs".into();
            session.change_filter.chips.insert(ChangeChip::New);
            apply_retention(&mut session, mode);
            assert_eq!(session.change_filter != ChangeFilter::default(), kept, "{mode:?}");
        }
    }

    #[test]
    fn a_refresh_drops_marks_the_filter_now_hides() {
        use core_domain::{ChangeKind, RepoStatus};
        let status = |kind| {
            let mut status = RepoStatus {
                staged_files: vec![],
                unstaged_files: vec!["a.rs".into()],
                untracked_files: vec![],
                tracking: None,
                head_commit_id: None,
                kinds: Default::default(),
                operation: None,
                conflicted_files: vec![],
                rebase: None,
            };
            status.kinds.unstaged.insert("a.rs".into(), kind);
            status
        };
        let mut session = WorktreeSession::test_stub();
        session.change_filter.chips.insert(ChangeChip::Modified);
        session.state.current_status = Some(status(ChangeKind::Modified));
        session.marked_files = vec![MarkedFile { path: "a.rs".into(), place: FileDisposition::Unstaged }];
        session.retain_marks();
        assert_eq!(session.marked_files.len(), 1);

        session.state.current_status = Some(status(ChangeKind::Deleted));
        session.retain_marks();
        assert!(session.marked_files.is_empty());
    }

    #[test]
    fn path_only_clears_message_marks_and_selection() {
        let mut session = dirty_session();
        apply_retention(&mut session, WorktreeTabRetention::PathOnly);
        assert!(session.commit_message.is_empty());
        assert!(session.marked_files.is_empty());
        assert!(session.selection.is_none());
        assert!(session.focused_diff_path.is_none());
    }
}

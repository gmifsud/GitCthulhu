//! The history list's row index: everything needed to draw any row, worked out once per change
//! instead of on every redraw.
//!
//! iced rebuilds the view on every message, mouse moves included. Filtering, searching, laying
//! out lanes, finding each commit's refs and measuring every row on each of those rebuilds made
//! the window slow once the history grew. The index holds that work's result, keyed by what it
//! depends on; a redraw only finds the rows in view (a binary search over row tops) and builds
//! those. No widget outlives its frame, so memory holds this plain data and nothing else.

use crate::commit_graph::{GraphRow, RowInks};
use crate::ref_pills::RefPill;

/// The divider between two columns.
pub(crate) const COL_GAP: f32 = 1.0;
/// Seven hex digits.
pub(crate) const HASH_WIDTH: f32 = 76.0;
/// Fits "17 Nov 2026 11:03".
pub(crate) const WHEN_WIDTH: f32 = 128.0;
pub(crate) const AUTHOR_WIDTH: f32 = 110.0;
/// The narrowest an undragged Description column gets; past that the list scrolls sideways.
pub(crate) const MIN_DESCRIPTION_WIDTH: f32 = 240.0;
/// The Refs column fits the widest label in view, between these, unless the user sized it.
pub(crate) const MIN_REFS_WIDTH: f32 = 110.0;
pub(crate) const MAX_REFS_WIDTH: f32 = 400.0;
/// The most of the pane a fitted Refs column takes, so long names do not crowd out the rest.
const REFS_SHARE: f32 = 1.0 / 3.0;

/// What an index was built from. Any difference means rebuilding it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IndexKey {
    /// The session's `history_generation`.
    pub(crate) generation: u64,
    /// The sizes the rows were measured at, in tenths of a point, in the order of `fonts`.
    pub(crate) size_tenths: (u32, u32),
    /// The fonts the rows were measured in: the UI font and the text font.
    pub(crate) fonts: (iced::Font, iced::Font),
    pub(crate) query: String,
    pub(crate) author: Option<String>,
    pub(crate) branch_filter: Option<String>,
    pub(crate) focus: bool,
    /// Cards or the table: a row's height is one or the other's. In the key, not left to whoever
    /// changes the setting, so a tab that was away then (its repository left for another) is laid
    /// out again when it is next drawn.
    pub(crate) cards: bool,
    /// The worktrees' colours are kept in the rows, as this theme shows them.
    pub(crate) theme: core_domain::ThemeChoice,
    /// Worktrees decide which pills read as worktrees, and their colours: see
    /// [`crate::worktree_ink::catalogue_fingerprint`].
    pub(crate) worktrees: u64,
    /// The checked-out branch's counts, drawn on its pill.
    pub(crate) head_counts: Option<(usize, usize)>,
}

/// One commit row, ready to draw.
#[derive(Debug, Clone)]
pub(crate) struct IndexRow {
    pub(crate) commit_id: String,
    pub(crate) subject: String,
    pub(crate) author: String,
    pub(crate) timestamp: i64,
    /// How many parents the commit has: a merge has more than one.
    pub(crate) parents: usize,
    /// On no remote yet: drawn with an up arrow before the short hash.
    pub(crate) unpushed: bool,
    /// Fetched and on no local branch: drawn with a down arrow before the short hash, a filled
    /// dot and a muted summary.
    pub(crate) incoming: bool,
    pub(crate) graph: GraphRow,
    /// Worktree colours on this row's dot and lines.
    pub(crate) inks: RowInks,
    pub(crate) pills: Vec<RefPill>,
    /// Height in px: every row is one line, [`crate::commit_graph::ROW_HEIGHT`].
    pub(crate) height: f32,
    /// Distance from the first commit row's top, in px.
    pub(crate) top: f32,
}

#[derive(Debug, Clone)]
pub(crate) struct HistoryIndex {
    pub(crate) key: IndexKey,
    pub(crate) rows: Vec<IndexRow>,
    /// Height of every row together.
    pub(crate) total: f32,
    /// The branch the log is filtered to, if any, and whether its tip is not loaded.
    pub(crate) filter: Option<String>,
    pub(crate) filter_unloaded: bool,
    /// Commits the filter kept (before search).
    pub(crate) shown: usize,
    /// A search or author filter picked rows out, so lanes do not join them up.
    pub(crate) narrowing: bool,
    /// For each row, the widest the Graph and Refs columns need to be for it and every row
    /// above it. The view sizes both columns from the entry at the bottom of what it draws:
    /// O(1) per frame, narrow at the top of history, never shrinking while scrolling down.
    pub(crate) fit: Vec<ColumnFit>,
}

/// The width the Graph and Refs columns need, in px.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct ColumnFit {
    pub(crate) graph: f32,
    pub(crate) refs: f32,
}

impl ColumnFit {
    fn max(self, other: ColumnFit) -> ColumnFit {
        ColumnFit { graph: self.graph.max(other.graph), refs: self.refs.max(other.refs) }
    }
}

/// Running maxima of `needs`, row by row: what [`HistoryIndex::fit`] holds.
pub(crate) fn running_fit(needs: impl IntoIterator<Item = ColumnFit>) -> Vec<ColumnFit> {
    let mut widest = ColumnFit::default();
    needs
        .into_iter()
        .map(|need| {
            widest = widest.max(need);
            widest
        })
        .collect()
}

impl HistoryIndex {
    /// What the Graph and Refs columns need for the rows above `last` (the end of the drawn
    /// window): every row from the top down to the bottom of the view.
    pub(crate) fn fit_down_to(&self, last: usize) -> ColumnFit {
        last.checked_sub(1).and_then(|at| self.fit.get(at.min(self.fit.len().saturating_sub(1)))).copied().unwrap_or_default()
    }

    /// The `first..last` rows touching `top..bottom` (px from the first commit row).
    pub(crate) fn window(&self, top: f32, bottom: f32) -> (usize, usize) {
        let first = self.rows.partition_point(|row| row.top + row.height < top);
        let last = self.rows.partition_point(|row| row.top < bottom).max(first);
        (first, last)
    }
}

/// Every history column's width, in px. None is ever hidden: when together they are wider than
/// the pane, the list scrolls sideways.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Columns {
    pub(crate) refs: f32,
    pub(crate) graph: f32,
    pub(crate) description: f32,
    pub(crate) when: f32,
    pub(crate) author: f32,
    pub(crate) hash: f32,
}

impl Columns {
    /// For a pane with `space` px of room. A width the user dragged is used as it is. Otherwise
    /// Refs and Graph take what `fit` says their rows need, Refs up to its share of the pane, and
    /// Description takes what is left. Only Description depends on the other columns, so
    /// dragging one never moves what is left of it.
    pub(crate) fn for_space(space: f32, fit: ColumnFit, dragged: &core_domain::HistoryColumnWidths) -> Self {
        let or = |width: Option<u16>, otherwise: f32| width.map_or(otherwise, f32::from);
        let mut columns = Columns {
            refs: or(dragged.refs, fit.refs.min((space * REFS_SHARE).max(MIN_REFS_WIDTH))),
            graph: or(dragged.graph, fit.graph),
            description: 0.0,
            when: or(dragged.date, WHEN_WIDTH),
            author: or(dragged.author, AUTHOR_WIDTH),
            hash: or(dragged.commit, HASH_WIDTH),
        };
        if let Some(width) = dragged.description {
            columns.description = f32::from(width);
            return columns;
        }
        columns.description = (space - columns.total()).max(MIN_DESCRIPTION_WIDTH);
        columns
    }

    /// The columns and the dividers between them.
    pub(crate) fn total(&self) -> f32 {
        self.refs + self.graph + self.description + self.when + self.author + self.hash + COL_GAP * 5.0
    }
}

/// The commit `step` rows from `current` in draw order, held at the first and last row (the
/// arrow keys never wrap). With no current commit, or one the list does not draw, the first
/// row. `None` only for an empty list.
pub(crate) fn step_commit(index: &HistoryIndex, current: Option<&str>, step: i32) -> Option<String> {
    let last = index.rows.len().checked_sub(1)?;
    let at = current.and_then(|id| index.rows.iter().position(|row| row.commit_id == id));
    let target = match at {
        Some(at) => (at as i64 + i64::from(step)).clamp(0, last as i64) as usize,
        None => 0,
    };
    Some(index.rows[target].commit_id.clone())
}

/// The ids of the rows from `a` to `b` as the list draws them, both included, top row first
/// whichever of the two is higher. `None` when either is not drawn (filtered out, or gone).
///
/// Looks through the rows once, so it is for a click, not for every redraw (ADR 0007).
pub(crate) fn ids_between(index: &HistoryIndex, a: &str, b: &str) -> Option<Vec<String>> {
    let position = |id: &str| index.rows.iter().position(|row| row.commit_id == id);
    let (a, b) = (position(a)?, position(b)?);
    let (first, last) = (a.min(b), a.max(b));
    Some(index.rows[first..=last].iter().map(|row| row.commit_id.clone()).collect())
}

#[cfg(test)]
pub(crate) fn index_of(ids: &[&str]) -> HistoryIndex {
    let rows: Vec<IndexRow> = ids
        .iter()
        .enumerate()
        .map(|(at, id)| IndexRow { commit_id: (*id).to_string(), ..tests::row(at as f32 * 24.0, 24.0) })
        .collect();
    HistoryIndex {
        key: IndexKey {
            generation: 0,
            size_tenths: (0, 0),
            fonts: (iced::Font::DEFAULT, iced::Font::MONOSPACE),
            query: String::new(),
            author: None,
            branch_filter: None,
            focus: false,
            cards: false,
            theme: core_domain::ThemeChoice::Dark,
            worktrees: 0,
            head_counts: None,
        },
        total: rows.len() as f32 * 24.0,
        shown: rows.len(),
        rows,
        filter: None,
        filter_unloaded: false,
        narrowing: false,
        fit: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn row(top: f32, height: f32) -> IndexRow {
        IndexRow {
            commit_id: String::new(),
            subject: String::new(),
            author: String::new(),
            timestamp: 0,
            parents: 1,
            unpushed: false,
            incoming: false,
            graph: GraphRow { lane: 0, incoming: vec![], passing: vec![], outgoing: vec![] },
            inks: RowInks::default(),
            pills: vec![],
            height,
            top,
        }
    }

    #[test]
    fn the_window_is_the_rows_touching_the_range() {
        let index = HistoryIndex {
            key: IndexKey {
                generation: 0,
                size_tenths: (0, 0),
                fonts: (iced::Font::DEFAULT, iced::Font::MONOSPACE),
                query: String::new(),
                author: None,
                branch_filter: None,
                focus: false,
                cards: false,
                theme: core_domain::ThemeChoice::Dark,
                worktrees: 0,
                head_counts: None,
            },
            rows: vec![row(0.0, 24.0), row(24.0, 48.0), row(72.0, 24.0), row(96.0, 24.0)],
            total: 120.0,
            filter: None,
            filter_unloaded: false,
            shown: 4,
            narrowing: false,
            fit: Vec::new(),
        };
        assert_eq!(index.window(0.0, 30.0), (0, 2));
        assert_eq!(index.window(50.0, 80.0), (1, 3), "a tall row is kept while any of it shows");
        assert_eq!(index.window(500.0, 900.0), (4, 4));
    }

    const FIT: ColumnFit = ColumnFit { graph: 116.0, refs: 160.0 };

    fn auto() -> core_domain::HistoryColumnWidths {
        core_domain::HistoryColumnWidths::default()
    }

    #[test]
    fn a_wide_pane_gives_the_description_what_is_left() {
        let columns = Columns::for_space(1_400.0, FIT, &auto());
        assert_eq!((columns.refs, columns.graph), (160.0, 116.0));
        assert_eq!(columns.total(), 1_400.0, "nothing to scroll");
    }

    #[test]
    fn long_refs_take_no_more_than_their_share_of_the_pane() {
        let long = ColumnFit { refs: MAX_REFS_WIDTH, ..FIT };
        assert_eq!(Columns::for_space(900.0, long, &auto()).refs, 300.0);
        assert_eq!(Columns::for_space(300.0, long, &auto()).refs, MIN_REFS_WIDTH, "nor less than the least");
        assert_eq!(Columns::for_space(4_000.0, long, &auto()).refs, MAX_REFS_WIDTH);
    }

    #[test]
    fn an_ordinary_label_is_whole_in_a_1280_px_window() {
        // "feature/login" with its mark and "+3", in the history pane between both side panels.
        let columns = Columns::for_space(612.0, FIT, &auto());
        assert_eq!(columns.refs, FIT.refs);
    }

    #[test]
    fn dragging_a_column_never_moves_the_ones_left_of_it() {
        let long = ColumnFit { refs: MAX_REFS_WIDTH, ..FIT };
        for space in [612.0, 1_400.0] {
            let before = Columns::for_space(space, long, &auto());
            let held = Some(before.description as u16);
            for dragged in [
                core_domain::HistoryColumnWidths { graph: Some(200), ..auto() },
                core_domain::HistoryColumnWidths { description: Some(90), ..auto() },
                core_domain::HistoryColumnWidths { description: held, date: Some(300), ..auto() },
                core_domain::HistoryColumnWidths { description: held, commit: Some(300), ..auto() },
            ] {
                let after = Columns::for_space(space, long, &dragged);
                assert_eq!(after.refs, before.refs);
                if dragged.graph.is_none() {
                    assert_eq!(after.graph, before.graph);
                }
            }
        }
    }

    #[test]
    fn a_1280_px_window_keeps_every_column_and_scrolls_to_the_last() {
        // The reported window: a 640 px history pane less its scrollbar and padding, five lanes.
        let space = 640.0 - 12.0 - 16.0;
        let columns = Columns::for_space(space, ColumnFit { refs: MAX_REFS_WIDTH, ..FIT }, &auto());
        assert_eq!(columns.description, MIN_DESCRIPTION_WIDTH, "a readable description");
        assert_eq!((columns.when, columns.author, columns.hash), (WHEN_WIDTH, AUTHOR_WIDTH, HASH_WIDTH));
        assert!(columns.total() > space, "what does not fit is reached by scrolling sideways");
        let description_ends = columns.refs + columns.graph + columns.description + COL_GAP * 2.0;
        assert!(description_ends <= space, "the description is in view before any scrolling");
    }

    #[test]
    fn a_dragged_width_is_used_as_it_is() {
        let dragged = core_domain::HistoryColumnWidths { refs: Some(300), description: Some(90), author: Some(44), ..auto() };
        for space in [200.0, 2_000.0] {
            let columns = Columns::for_space(space, FIT, &dragged);
            assert_eq!((columns.refs, columns.description, columns.author), (300.0, 90.0, 44.0));
        }
    }

    #[test]
    fn the_columns_fit_the_rows_from_the_top_down_to_the_bottom_of_the_view() {
        let need = |graph, refs| ColumnFit { graph, refs };
        let mut index = index_of(&["a", "b", "c", "d"]);
        index.fit = running_fit([need(40.0, 120.0), need(80.0, 110.0), need(60.0, 200.0), need(300.0, 90.0)]);

        assert_eq!(index.fit_down_to(2), need(80.0, 120.0), "the first two rows in view");
        assert_eq!(index.fit_down_to(3), need(80.0, 200.0), "a wider label scrolled in");
        assert_eq!(index.fit_down_to(4), need(300.0, 200.0), "never narrower than above");
        assert_eq!(index.fit_down_to(0), ColumnFit::default(), "nothing drawn");
        assert_eq!(index.fit_down_to(99), need(300.0, 200.0), "past the end holds at the last row");
    }

    #[test]
    fn the_ids_between_two_commits_are_the_drawn_rows_in_drawn_order() {
        let index = index_of(&["a", "b", "c", "d"]);
        let ids = |a, b| ids_between(&index, a, b);
        assert_eq!(ids("b", "d"), Some(vec!["b".to_string(), "c".to_string(), "d".to_string()]));
        assert_eq!(ids("d", "b"), ids("b", "d"), "drawn order, whichever end is named first");
        assert_eq!(ids("c", "c"), Some(vec!["c".to_string()]), "both ends are included");
        assert_eq!(ids("a", "d").map(|ids| ids.len()), Some(4));
    }

    #[test]
    fn there_is_nothing_between_commits_that_are_not_both_drawn() {
        let index = index_of(&["a", "b", "c"]);
        assert_eq!(ids_between(&index, "gone", "c"), None);
        assert_eq!(ids_between(&index, "a", "gone"), None);
        assert_eq!(ids_between(&index_of(&[]), "a", "a"), None);
    }

    #[test]
    fn down_moves_to_the_next_drawn_commit_and_stops_at_the_end() {
        let index = index_of(&["a", "b", "c"]);
        assert_eq!(step_commit(&index, Some("a"), 1).as_deref(), Some("b"));
        assert_eq!(step_commit(&index, Some("b"), 1).as_deref(), Some("c"));
        assert_eq!(step_commit(&index, Some("c"), 1).as_deref(), Some("c"), "never wraps");
        assert_eq!(step_commit(&index, Some("a"), -1).as_deref(), Some("a"), "never wraps");
        assert_eq!(step_commit(&index, Some("c"), -1).as_deref(), Some("b"));
        assert_eq!(step_commit(&index, None, 1).as_deref(), Some("a"), "nothing selected starts at the top");
        assert_eq!(step_commit(&index, Some("gone"), -1).as_deref(), Some("a"), "an undrawn commit starts at the top");
        assert_eq!(step_commit(&index_of(&[]), Some("a"), 1), None);
    }
}

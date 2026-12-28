//! The rules of selecting several commits in the history: what a click, a Ctrl+click and a
//! Shift+click each do to the selection.
//!
//! Pure: no window, no repository. The caller says which rows lie between two commits as the
//! list draws them (see [`crate::history_index::ids_between`]), so a filter or a search decides
//! what a Shift+click takes and what is highlighted is what is selected.
//!
//! One commit alone is the plain selection the app already had (the "primary" commit, kept by
//! the caller). [`CommitMarks`] only holds something once there are two or more.

// Nothing in the window calls these yet. `expect` (not `allow`) so the build says when that
// stops being true and this line can go.
#![cfg_attr(not(test), expect(dead_code, reason = "wired into the history in the next commit"))]

/// The commits selected together, and where a Shift+click measures from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CommitMarks {
    /// Empty, or two or more commit ids: one commit alone is the plain selection. Ordered by
    /// when each was added, the latest last; a Shift+click's range runs from the anchor to the
    /// clicked commit.
    pub(crate) marked: Vec<String>,
    /// The last plainly clicked commit: a Shift+click takes the rows from it to the click.
    pub(crate) anchor: Option<String>,
}

/// How a commit was picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pick {
    /// A click: that commit alone.
    Plain,
    /// Ctrl+click: adds the commit, or takes it out.
    Toggle,
    /// Shift+click: every drawn row from the anchor to this one.
    Range,
}

/// The marks and the primary commit after `clicked` is picked. The primary is `None` only when
/// a Toggle took out the last selected commit.
///
/// `between` gives the ids of the drawn rows from one commit to another, both included, or
/// `None` when either is not drawn.
pub(crate) fn pick(
    marks: &CommitMarks,
    primary: Option<&str>,
    clicked: &str,
    how: Pick,
    between: impl Fn(&str, &str) -> Option<Vec<String>>,
) -> (CommitMarks, Option<String>) {
    let plain = || (CommitMarks { marked: Vec::new(), anchor: Some(clicked.to_string()) }, Some(clicked.to_string()));
    match how {
        Pick::Plain => plain(),
        Pick::Toggle => {
            // Everything selected now: the marks, or the one plain commit when there are none.
            let mut selected = if marks.marked.is_empty() {
                primary.map(str::to_string).into_iter().collect()
            } else {
                marks.marked.clone()
            };
            let new_primary = if let Some(at) = selected.iter().position(|id| id == clicked) {
                selected.remove(at);
                // Taking out the primary hands it to the most recently added one that is left.
                match primary {
                    Some(kept) if kept != clicked && selected.iter().any(|id| id == kept) => Some(kept.to_string()),
                    _ => selected.last().cloned(),
                }
            } else {
                selected.push(clicked.to_string());
                Some(clicked.to_string())
            };
            // The anchor stays: a Shift+click measures from the last *plain* click.
            (CommitMarks { marked: several(selected), anchor: marks.anchor.clone() }, new_primary)
        }
        Pick::Range => {
            // Nothing plainly clicked yet (a commit selected some other way): measure from it.
            let Some(anchor) = marks.anchor.as_deref().or(primary) else {
                return plain();
            };
            // The anchor is filtered out or gone: there is no range to draw, so start again.
            let Some(mut range) = between(anchor, clicked) else {
                return plain();
            };
            // Drawn order is top to bottom; a click above the anchor is turned round so the
            // clicked commit is always the latest added.
            if range.first().is_some_and(|id| id == clicked) {
                range.reverse();
            }
            (CommitMarks { marked: several(range), anchor: Some(anchor.to_string()) }, Some(clicked.to_string()))
        }
    }
}

/// `ids` when there are two or more; otherwise nothing, as one commit is the plain selection.
fn several(ids: Vec<String>) -> Vec<String> {
    if ids.len() < 2 { Vec::new() } else { ids }
}

/// After a refresh: drops the marked commits that no longer exist. When that leaves one, the
/// marks are emptied and that one is returned, for the caller to make the plain selection.
///
/// The anchor is left alone even when it is gone: [`pick`] then finds no range from it and
/// starts again from the clicked commit.
pub(crate) fn retain(marks: &mut CommitMarks, exists: impl Fn(&str) -> bool) -> Option<String> {
    marks.marked.retain(|id| exists(id));
    match marks.marked.len() {
        0 => None,
        1 => marks.marked.pop(),
        _ => None,
    }
}

/// Whether the row for `id` is drawn as selected: one of the marks, or the primary commit.
pub(crate) fn is_marked(marks: &CommitMarks, primary: Option<&str>, id: &str) -> bool {
    primary == Some(id) || marks.marked.iter().any(|marked| marked == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_index::{ids_between, index_of};

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_string()).collect()
    }

    /// Picks in the list `drawn`, carrying the marks and the primary on as the app will.
    fn then(state: (CommitMarks, Option<String>), drawn: &[&str], clicked: &str, how: Pick) -> (CommitMarks, Option<String>) {
        let index = index_of(drawn);
        pick(&state.0, state.1.as_deref(), clicked, how, |a, b| ids_between(&index, a, b))
    }

    const FIVE: [&str; 5] = ["a", "b", "c", "d", "e"];

    fn nothing() -> (CommitMarks, Option<String>) {
        (CommitMarks::default(), None)
    }

    #[test]
    fn a_plain_pick_selects_one_and_sets_the_anchor() {
        let (marks, primary) = then(nothing(), &FIVE, "b", Pick::Plain);
        assert_eq!(marks, CommitMarks { marked: vec![], anchor: Some("b".into()) });
        assert_eq!(primary.as_deref(), Some("b"));

        let several = then(then((marks, primary), &FIVE, "d", Pick::Range), &FIVE, "a", Pick::Plain);
        assert_eq!(several.0, CommitMarks { marked: vec![], anchor: Some("a".into()) }, "a click drops the others");
        assert_eq!(several.1.as_deref(), Some("a"));
    }

    #[test]
    fn ctrl_adds_then_removes() {
        let state = then(nothing(), &FIVE, "a", Pick::Plain);
        let state = then(state, &FIVE, "c", Pick::Toggle);
        assert_eq!((state.0.marked.clone(), state.1.as_deref()), (ids(&["a", "c"]), Some("c")));
        assert_eq!(state.0.anchor.as_deref(), Some("a"), "the anchor is the last plain click");

        let state = then(state, &FIVE, "e", Pick::Toggle);
        assert_eq!((state.0.marked.clone(), state.1.as_deref()), (ids(&["a", "c", "e"]), Some("e")));

        let state = then(state, &FIVE, "e", Pick::Toggle);
        assert_eq!(state.0.marked, ids(&["a", "c"]));
        assert_eq!(state.1.as_deref(), Some("c"), "the most recently added one left becomes primary");

        let state = then(state, &FIVE, "a", Pick::Toggle);
        assert_eq!(state.0.marked, ids(&[]), "one commit alone is the plain selection");
        assert_eq!(state.1.as_deref(), Some("c"), "taking out another leaves the primary");

        let state = then(state, &FIVE, "c", Pick::Toggle);
        assert_eq!((state.0.marked.clone(), state.1), (ids(&[]), None), "the last one taken out");

        let state = then((state.0, None), &FIVE, "d", Pick::Toggle);
        assert_eq!((state.0.marked.clone(), state.1.as_deref()), (ids(&[]), Some("d")), "Ctrl+click on nothing selects");
    }

    #[test]
    fn shift_takes_the_rows_between_as_drawn() {
        let down = then(then(nothing(), &FIVE, "b", Pick::Plain), &FIVE, "d", Pick::Range);
        assert_eq!(down.0, CommitMarks { marked: ids(&["b", "c", "d"]), anchor: Some("b".into()) });
        assert_eq!(down.1.as_deref(), Some("d"));

        let up = then(then(nothing(), &FIVE, "d", Pick::Plain), &FIVE, "b", Pick::Range);
        assert_eq!(up.0.marked, ids(&["d", "c", "b"]), "from the anchor to the click");
        assert_eq!(up.1.as_deref(), Some("b"));

        let filtered = ["a", "c", "e"];
        let state = then(then(nothing(), &filtered, "a", Pick::Plain), &filtered, "e", Pick::Range);
        assert_eq!(state.0.marked, ids(&["a", "c", "e"]), "rows a filter hides are not taken");

        for id in FIVE {
            assert_eq!(is_marked(&down.0, down.1.as_deref(), id), ["b", "c", "d"].contains(&id), "{id}");
        }
    }

    #[test]
    fn shift_twice_from_one_anchor_replaces_the_range() {
        let state = then(then(nothing(), &FIVE, "a", Pick::Plain), &FIVE, "d", Pick::Range);
        assert_eq!(state.0.marked, ids(&["a", "b", "c", "d"]));

        let state = then(state, &FIVE, "b", Pick::Range);
        assert_eq!(state.0, CommitMarks { marked: ids(&["a", "b"]), anchor: Some("a".into()) });
        assert_eq!(state.1.as_deref(), Some("b"));

        let state = then(state, &FIVE, "a", Pick::Range);
        assert_eq!(state.0, CommitMarks { marked: vec![], anchor: Some("a".into()) }, "back to the anchor alone");
        assert_eq!(state.1.as_deref(), Some("a"));

        let added = then(then(state, &FIVE, "e", Pick::Toggle), &FIVE, "c", Pick::Range);
        assert_eq!(added.0.marked, ids(&["a", "b", "c"]), "a range replaces what Ctrl added");
    }

    #[test]
    fn shift_with_no_drawn_anchor_is_a_plain_pick() {
        let state = then(nothing(), &FIVE, "d", Pick::Range);
        assert_eq!(state.0, CommitMarks { marked: vec![], anchor: Some("d".into()) }, "nothing selected at all");
        assert_eq!(state.1.as_deref(), Some("d"));

        let state = then((CommitMarks::default(), Some("gone".into())), &FIVE, "d", Pick::Range);
        assert_eq!(state.0, CommitMarks { marked: vec![], anchor: Some("d".into()) }, "the selected commit is not drawn");
        assert_eq!(state.1.as_deref(), Some("d"));

        // A commit selected without a click (the arrow keys, or at start) is measured from.
        let state = then((CommitMarks::default(), Some("b".into())), &FIVE, "d", Pick::Range);
        assert_eq!(state.0, CommitMarks { marked: ids(&["b", "c", "d"]), anchor: Some("b".into()) });
    }

    #[test]
    fn shift_when_the_anchor_is_no_longer_drawn_makes_the_clicked_commit_the_only_one_and_the_anchor() {
        // Filtered out: `b` was clicked, then a search hid it.
        let state = then(then(nothing(), &FIVE, "b", Pick::Plain), &FIVE, "c", Pick::Toggle);
        let state = then(state, &["a", "c", "d", "e"], "e", Pick::Range);
        assert_eq!(state.0, CommitMarks { marked: vec![], anchor: Some("e".into()) });
        assert_eq!(state.1.as_deref(), Some("e"));

        // Gone after a refresh, with other commits still selected.
        let (mut marks, _) = then(then(nothing(), &FIVE, "a", Pick::Plain), &FIVE, "d", Pick::Range);
        let left = ["b", "c", "d", "e"];
        assert_eq!(retain(&mut marks, |id| left.contains(&id)), None);
        assert_eq!(marks.marked, ids(&["b", "c", "d"]));
        let state = then((marks, Some("d".into())), &left, "c", Pick::Range);
        assert_eq!(state.0, CommitMarks { marked: vec![], anchor: Some("c".into()) });
        assert_eq!(state.1.as_deref(), Some("c"));
    }

    #[test]
    fn a_refresh_drops_what_is_gone_and_collapses_to_one() {
        let several = CommitMarks { marked: ids(&["a", "b", "c", "d"]), anchor: Some("a".into()) };

        let mut marks = several.clone();
        assert_eq!(retain(&mut marks, |id| id != "b"), None);
        assert_eq!(marks, CommitMarks { marked: ids(&["a", "c", "d"]), anchor: Some("a".into()) });

        let mut marks = several.clone();
        assert_eq!(retain(&mut marks, |id| id == "c").as_deref(), Some("c"), "the one left is handed back");
        assert_eq!(marks.marked, ids(&[]), "one commit alone is the plain selection");

        let mut marks = several;
        assert_eq!(retain(&mut marks, |_| false), None);
        assert_eq!(marks.marked, ids(&[]));
    }
}

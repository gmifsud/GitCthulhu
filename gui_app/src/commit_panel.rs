//! What the Commit panel says about one commit, worked out from what is already loaded: its
//! summary apart from its description, how much it changed, its children, and its neighbours
//! in the history. Pure, so the view only draws.

use core_domain::{Commit, DiffLineKind, Patch};

/// Files and lines a commit changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Stats {
    pub files: usize,
    pub added: usize,
    pub removed: usize,
}

pub(crate) fn stats(patches: &[Patch]) -> Stats {
    let count = |kind: DiffLineKind| {
        patches.iter().flat_map(|patch| &patch.hunks).flat_map(|hunk| &hunk.lines).filter(|line| line.kind == kind).count()
    };
    Stats { files: patches.len(), added: count(DiffLineKind::Added), removed: count(DiffLineKind::Removed) }
}

/// The first line, and what follows the blank line after it.
pub(crate) fn split_message(message: &str) -> (&str, &str) {
    let (summary, rest) = message.split_once('\n').unwrap_or((message, ""));
    (summary.trim_end(), rest.trim())
}

/// The loaded commits that have `id` as a parent, in the history's order.
pub(crate) fn children<'a>(commits: &'a [Commit], id: &str) -> Vec<&'a Commit> {
    commits.iter().filter(|commit| commit.parent_ids.iter().any(|parent| parent == id)).collect()
}

/// The commits above and below `id` in the history as it is listed.
pub(crate) fn neighbours<'a>(commits: &'a [Commit], id: &str) -> (Option<&'a Commit>, Option<&'a Commit>) {
    let Some(at) = commits.iter().position(|commit| commit.id == id) else {
        return (None, None);
    };
    (at.checked_sub(1).and_then(|above| commits.get(above)), commits.get(at + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{ChangeKind, DiffLine, Hunk, LineEnd};

    fn commit(id: &str, parents: &[&str]) -> Commit {
        Commit {
            id: id.to_string(),
            parent_ids: parents.iter().map(|parent| parent.to_string()).collect(),
            author: "Ada".to_string(),
            message: id.to_string(),
            timestamp: 0,
        }
    }

    fn line(kind: DiffLineKind) -> DiffLine {
        DiffLine { kind, text: String::new(), end: LineEnd::Lf, raw: None }
    }

    #[test]
    fn stats_count_files_and_changed_lines_but_not_context() {
        let hunk = Hunk {
            header: String::new(),
            lines: vec![line(DiffLineKind::Context), line(DiffLineKind::Added), line(DiffLineKind::Added), line(DiffLineKind::Removed)],
        };
        let patch = |path: &str| Patch { path: path.to_string(), hunks: vec![hunk.clone()], binary: false, kind: ChangeKind::Modified, old_path: None };
        assert_eq!(stats(&[patch("a"), patch("b")]), Stats { files: 2, added: 4, removed: 2 });
        assert_eq!(stats(&[]), Stats::default());
    }

    #[test]
    fn a_message_is_its_summary_and_the_description_under_it() {
        assert_eq!(split_message("Fix rounding\n\nHalves went down.\nNow they go up.\n"), ("Fix rounding", "Halves went down.\nNow they go up."));
        assert_eq!(split_message("Only a summary\n"), ("Only a summary", ""));
        assert_eq!(split_message("Windows\r\n\r\nbody\r\n"), ("Windows", "body"));
    }

    #[test]
    fn children_are_the_loaded_commits_that_name_it_as_a_parent() {
        let commits = [commit("merge", &["b", "c"]), commit("c", &["a"]), commit("b", &["a"]), commit("a", &[])];
        let ids = |found: Vec<&Commit>| found.into_iter().map(|commit| commit.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(children(&commits, "a")), ["c", "b"]);
        assert_eq!(ids(children(&commits, "b")), ["merge"]);
        assert!(children(&commits, "merge").is_empty());
    }

    #[test]
    fn neighbours_are_the_rows_above_and_below_and_none_past_the_ends() {
        let commits = [commit("3", &["2"]), commit("2", &["1"]), commit("1", &[])];
        fn ids<'a>((above, below): (Option<&'a Commit>, Option<&'a Commit>)) -> (Option<&'a str>, Option<&'a str>) {
            (above.map(|commit| commit.id.as_str()), below.map(|commit| commit.id.as_str()))
        }
        assert_eq!(ids(neighbours(&commits, "2")), (Some("3"), Some("1")));
        assert_eq!(ids(neighbours(&commits, "3")), (None, Some("2")));
        assert_eq!(ids(neighbours(&commits, "1")), (Some("2"), None));
        assert_eq!(ids(neighbours(&commits, "gone")), (None, None));
    }
}

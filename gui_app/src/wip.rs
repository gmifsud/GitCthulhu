//! Working-changes rows in the history graph: their labels, and the read-only status of
//! worktrees that have no tab.
//!
//! A WIP row reads "WIP · branch · folder" so it never passes for a branch pill. Folder
//! names that collide gain parent folders until they differ.

use core_domain::RepoStatus;

use crate::selection::{short_hash, Selection};
use crate::session::{same_path, SessionId};

/// First word of every WIP label.
pub(crate) const WIP_WORD: &str = "WIP";
/// Between the parts of a WIP label.
pub(crate) const WIP_SEPARATOR: &str = " · ";
/// Stands in for the branch when HEAD is detached.
pub(crate) const DETACHED_WORD: &str = "detached";

/// "WIP · branch · folder". `branch` is `None` or empty when HEAD is detached.
pub(crate) fn wip_label(branch: Option<&str>, folder: &str) -> String {
    let branch = branch.filter(|name| !name.is_empty()).unwrap_or(DETACHED_WORD);
    [WIP_WORD, branch, folder].join(WIP_SEPARATOR)
}

/// Path segments, root first, with either slash and no empty parts.
fn segments(path: &str) -> Vec<&str> {
    path.split(['/', '\\']).filter(|part| !part.is_empty()).collect()
}

/// Comparison form of a label: Windows folders ignore case.
fn fold(label: &str) -> String {
    if cfg!(windows) {
        label.to_lowercase()
    } else {
        label.to_string()
    }
}

/// One label per path: the folder name, with parent folders added (`a/wt`, `b/wt`) only
/// where two paths would otherwise read the same. Paths that name the same folder share
/// a label and do not count as a collision.
pub(crate) fn folder_labels(paths: &[&str]) -> Vec<String> {
    let parts: Vec<Vec<&str>> = paths.iter().map(|path| segments(path)).collect();
    let mut depth = vec![1usize; paths.len()];
    let label_at = |index: usize, depth: usize| -> String {
        let segs = &parts[index];
        if segs.is_empty() {
            return paths[index].to_string();
        }
        let from = segs.len().saturating_sub(depth);
        segs[from..].join("/")
    };
    // Each pass widens every label that still collides; it ends once none can grow.
    loop {
        let labels: Vec<String> = (0..paths.len()).map(|index| label_at(index, depth[index])).collect();
        let mut grew = false;
        for index in 0..paths.len() {
            let clash = (0..paths.len()).any(|other| {
                other != index
                    && !same_path(paths[index], paths[other])
                    && fold(&labels[other]) == fold(&labels[index])
            });
            if clash && depth[index] < parts[index].len() {
                depth[index] += 1;
                grew = true;
            }
        }
        if !grew {
            return labels;
        }
    }
}

/// The label `folder_labels` gives `path` among `paths`, or its folder name when absent.
pub(crate) fn folder_label(paths: &[&str], path: &str) -> String {
    let labels = folder_labels(paths);
    paths
        .iter()
        .position(|candidate| same_path(candidate, path))
        .map(|index| labels[index].clone())
        .unwrap_or_else(|| crate::session::basename(path).to_string())
}

/// Hover text of a WIP row: the full path, branch and HEAD, and what a click does.
pub(crate) fn wip_tooltip(
    path: &str,
    branch: Option<&str>,
    head: Option<(&str, &str)>,
    active: bool,
) -> String {
    let branch = branch.filter(|name| !name.is_empty()).unwrap_or("(detached HEAD)");
    let head = match head {
        Some((id, subject)) if !subject.is_empty() => format!("{} {subject}", short_hash(id)),
        Some((id, _)) => short_hash(id).to_string(),
        None => "unknown".to_string(),
    };
    let role = if active {
        "Active worktree: commands act here"
    } else {
        "Click to inspect · double-click to open in a tab"
    };
    let path = crate::session::shown_path(path);
    format!("{path}\nBranch: {branch}\nHEAD: {head}\n{role}")
}

/// True when the worktree has staged, unstaged, untracked or conflicted paths.
pub(crate) fn is_dirty(status: &RepoStatus) -> bool {
    change_count(status) > 0
}

/// Every changed path, counted once per list it is in.
pub(crate) fn change_count(status: &RepoStatus) -> usize {
    status.staged_files.len()
        + status.unstaged_files.len()
        + status.untracked_files.len()
        + status.conflicted_files.len()
}

/// The last read of a worktree that has no tab. Built by a transient adapter that only
/// reads status; `generation` names the read so an older one landing late is dropped.
///
/// A probe is a cache: it is read again only when it is [`stale`](Self::stale), older than
/// [`PROBE_MAX_AGE`], or never landed — not on every catalogue load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorktreeProbe {
    pub(crate) path: String,
    pub(crate) generation: u64,
    /// `None` while the first read is running, or when it failed.
    pub(crate) status: Option<RepoStatus>,
    pub(crate) error: Option<String>,
    /// A read for `generation` is running.
    pub(crate) reading: bool,
    /// When the last read landed, status or error.
    pub(crate) read_at: Option<std::time::Instant>,
    /// The user asked for a refresh since the last read: read again even if one is running.
    pub(crate) stale: bool,
}

/// How long a probe's status is trusted before a periodic pass reads it again.
pub(crate) const PROBE_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(5 * 60);

impl WorktreeProbe {
    /// A probe for `path` that has never been read.
    pub(crate) fn unread(path: String) -> Self {
        Self { path, generation: 0, status: None, error: None, reading: false, read_at: None, stale: false }
    }

    /// Whether a probe pass at `now` should read this worktree again.
    pub(crate) fn wants_read(&self, now: std::time::Instant) -> bool {
        if self.stale {
            return true;
        }
        if self.reading {
            return false;
        }
        self.read_at.is_none_or(|at| now.saturating_duration_since(at) >= PROBE_MAX_AGE)
    }
}

/// A worktree shown in the Inspector without being activated. `session` is its tab when it
/// has one; `selection_at` is the active tab's selection when inspection began, so picking
/// anything else ends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InspectTarget {
    pub(crate) worktree_path: String,
    pub(crate) session: Option<SessionId>,
    pub(crate) selection_at: Option<Selection>,
}

/// One Working changes row, already labelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WipRow {
    pub(crate) path: String,
    /// Index of its tab, or `None` for a worktree read through a probe.
    pub(crate) session: Option<usize>,
    pub(crate) label: String,
    pub(crate) tooltip: String,
    pub(crate) changes: usize,
    pub(crate) active: bool,
    pub(crate) inspected: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tip_shows_the_path_as_the_rest_of_the_window_does() {
        let tip = wip_tooltip("D:/Repos/wt/docs", Some("docs"), None, true);
        assert!(tip.starts_with(&format!("{}\n", crate::session::shown_path("D:/Repos/wt/docs"))), "{tip}");
    }

    #[test]
    fn the_label_names_wip_then_branch_then_folder() {
        assert_eq!(wip_label(Some("feature/analyse"), "wt"), "WIP · feature/analyse · wt");
    }

    #[test]
    fn a_detached_worktree_says_so_instead_of_a_branch() {
        assert_eq!(wip_label(None, "wt"), "WIP · detached · wt");
        assert_eq!(wip_label(Some(""), "wt"), "WIP · detached · wt");
    }

    #[test]
    fn distinct_folders_keep_their_bare_names() {
        assert_eq!(
            folder_labels(&[r"D:\repo", r"D:\wt\Knowl-analy-3bd5e"]),
            vec!["repo".to_string(), "Knowl-analy-3bd5e".to_string()]
        );
    }

    #[test]
    fn shared_folder_names_gain_parent_folders() {
        assert_eq!(
            folder_labels(&[r"D:\a\wt", r"D:\b\wt", r"D:\repo"]),
            vec!["a/wt".to_string(), "b/wt".to_string(), "repo".to_string()]
        );
    }

    #[test]
    fn parents_are_added_until_the_labels_differ() {
        assert_eq!(
            folder_labels(&["/x/one/wt", "/y/one/wt"]),
            vec!["x/one/wt".to_string(), "y/one/wt".to_string()]
        );
    }

    #[test]
    fn the_same_folder_twice_is_not_a_collision() {
        assert_eq!(
            folder_labels(&["D:/repo/wt", r"D:\repo\wt\"]),
            vec!["wt".to_string(), "wt".to_string()]
        );
    }

    #[test]
    fn a_path_that_is_one_long_suffix_of_another_stops_growing() {
        // "/wt" cannot grow past its only segment; "/a/wt" grows once and differs.
        assert_eq!(folder_labels(&["/wt", "/a/wt"]), vec!["wt".to_string(), "a/wt".to_string()]);
    }

    #[test]
    fn folder_label_looks_up_one_path() {
        let paths = [r"D:\a\wt", r"D:\b\wt"];
        assert_eq!(folder_label(&paths, "D:/b/wt"), "b/wt");
        assert_eq!(folder_label(&paths, r"D:\elsewhere\x"), "x");
    }

    #[test]
    fn the_tooltip_holds_path_branch_head_and_role() {
        let tip = wip_tooltip(r"D:\wt\x", Some("feature/y"), Some(("abcdef0123", "Fix it")), false);
        assert_eq!(
            tip,
            "D:\\wt\\x\nBranch: feature/y\nHEAD: abcdef0 Fix it\nClick to inspect · double-click to open in a tab"
        );
        let active = wip_tooltip("/r", None, None, true);
        assert!(active.contains("Branch: (detached HEAD)"));
        assert!(active.contains("HEAD: unknown"));
        assert!(active.ends_with("Active worktree: commands act here"));
    }

    #[test]
    fn dirty_counts_every_list() {
        let mut status = RepoStatus {
            staged_files: vec![],
            unstaged_files: vec![],
            untracked_files: vec![],
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        };
        assert!(!is_dirty(&status));
        status.conflicted_files.push("c".into());
        status.untracked_files.push("u".into());
        assert!(is_dirty(&status));
        assert_eq!(change_count(&status), 2);
    }
}

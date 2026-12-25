//! The rules of the Outgoing window, worked out from the list alone: which files a selection
//! of commits shows, which two versions of a file it compares, and how the list's rows are
//! drawn. Pure functions: nothing here reads the repository.
//!
//! A file is followed by name, from the newest commit down. A commit that renamed it hands
//! the older commits its old name, so one file is one entry however often it moved.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::{build_dag, Commit, FileStatus, OutgoingCommit, OutgoingComparison, OutgoingFile, OutgoingLanes, OutgoingRow, OutgoingSide, WindowFile};

/// One commit's change to a file. `commit` is the commit's place in the list.
// The `'a` says these only borrow from the list they were built from, and copy nothing.
struct Touch<'a> {
    commit: usize,
    file: &'a OutgoingFile,
}

/// One file through the list: every commit that changed it, newest first, under whatever name
/// it had at the time.
struct Thread<'a> {
    /// The name it has after the newest commit that changed it: what the tree calls it.
    newest: &'a str,
    touches: Vec<Touch<'a>>,
}

/// Sorts every commit's files into threads, walking the list from the newest commit down.
fn threads(commits: &[OutgoingCommit]) -> Vec<Thread<'_>> {
    let mut threads: Vec<Thread> = Vec::new();
    // The name each thread goes by among the commits still to come (the older ones).
    let mut current: HashMap<&str, usize> = HashMap::new();
    for (commit, listed) in commits.iter().enumerate() {
        let mut renamed = Vec::new();
        for file in &listed.files {
            let thread = match current.get(file.path.as_str()) {
                Some(&thread) => thread,
                None => {
                    threads.push(Thread { newest: &file.path, touches: Vec::new() });
                    current.insert(&file.path, threads.len() - 1);
                    threads.len() - 1
                }
            };
            threads[thread].touches.push(Touch { commit, file });
            if let Some(old_path) = &file.old_path {
                renamed.push((file.path.as_str(), old_path.as_str(), thread));
            }
        }
        // Only once the whole commit is sorted: a commit may rename `a` to `b` and add a new
        // `a`, and the older commits' `a` is then the renamed file, not the new one.
        for (path, _, thread) in &renamed {
            if current.get(path) == Some(thread) {
                current.remove(path);
            }
        }
        for (_, old_path, thread) in renamed {
            current.insert(old_path, thread);
        }
    }
    threads
}

/// Who descends from whom, inside the list.
struct Ancestry<'a> {
    commits: &'a [OutgoingCommit],
    places: HashMap<&'a str, usize>,
    /// For a commit's place: whether each commit of the list is that commit or one of its
    /// ancestors. Worked out when first asked, as most selections need one or none.
    reached: HashMap<usize, Vec<bool>>,
}

impl<'a> Ancestry<'a> {
    fn new(commits: &'a [OutgoingCommit]) -> Self {
        let places = commits.iter().enumerate().map(|(place, commit)| (commit.id.as_str(), place)).collect();
        Self { commits, places, reached: HashMap::new() }
    }

    /// The commit at `from` and its ancestors, as far as the list holds them.
    fn of(&mut self, from: usize) -> &[bool] {
        let (commits, places) = (self.commits, &self.places);
        self.reached.entry(from).or_insert_with(|| {
            let mut reached = vec![false; commits.len()];
            let mut waiting = vec![from];
            while let Some(place) = waiting.pop() {
                // `replace` gives back what was there: `true` means it was already visited.
                if std::mem::replace(&mut reached[place], true) {
                    continue;
                }
                waiting.extend(commits[place].parent_ids.iter().filter_map(|parent| places.get(parent.as_str())));
            }
            reached
        })
    }
}

/// What `selected` compares for one thread; `None` when no selected commit changed the file.
fn compare(thread: &Thread, selected: &HashSet<&str>, ancestry: &mut Ancestry) -> Option<OutgoingComparison> {
    let commits = ancestry.commits;
    let is_selected = |touch: &&Touch| selected.contains(commits[touch.commit].id.as_str());
    let chosen: Vec<&Touch> = thread.touches.iter().filter(is_selected).collect();
    let newest = *chosen.first()?;
    // A single commit is its own line of history, so only a longer selection pays for the walk.
    let reached = (chosen.len() > 1).then(|| ancestry.of(newest.commit));
    let within = |touch: &Touch| reached.is_none_or(|reached| reached[touch.commit]);
    // A selected commit on another line than `newest` (the far side of a merge) is not in what
    // `newest` holds, so it neither sets the left side nor is passed over in silence.
    let oldest = chosen.iter().copied().rev().find(|touch| within(touch)).unwrap_or(newest);

    let right = (newest.file.status != FileStatus::Deleted)
        .then(|| OutgoingSide { revision: commits[newest.commit].id.clone(), path: newest.file.path.clone() });
    let before = oldest.file.old_path.as_ref().unwrap_or(&oldest.file.path);
    let left = match (oldest.file.status, commits[oldest.commit].parent_ids.first()) {
        (FileStatus::Added, _) | (_, None) => None,
        (_, Some(parent)) => Some(OutgoingSide { revision: parent.clone(), path: before.clone() }),
    };
    let id = |touch: &Touch| commits[touch.commit].id.clone();
    let between = |touch: &&Touch| newest.commit < touch.commit && touch.commit < oldest.commit;
    Some(OutgoingComparison {
        left,
        right,
        unselected_included: thread.touches.iter().filter(|touch| between(touch) && !is_selected(touch) && within(touch)).map(id).collect(),
        selected_left_out: chosen.iter().copied().filter(|touch| !within(touch)).map(id).collect(),
    })
}

/// The first thread called `path` that the selection changed, compared. Two files can have
/// had one name (one deleted, another renamed onto it); the newer is the one the tree shows.
fn compare_named<'a>(threads: &[Thread<'a>], path: &str, selected: &HashSet<&str>, ancestry: &mut Ancestry<'a>) -> Option<OutgoingComparison> {
    threads.iter().filter(|thread| thread.newest == path).find_map(|thread| compare(thread, selected, ancestry))
}

fn as_set(selected: &[String]) -> HashSet<&str> {
    selected.iter().map(String::as_str).collect()
}

/// The files of `selected` (ids), each once, sorted by path: what the tree shows.
///
/// A file is under its newest name. One the selection both added and deleted is left out.
pub fn outgoing_files(commits: &[OutgoingCommit], selected: &[String]) -> Vec<WindowFile> {
    let selected = as_set(selected);
    let mut ancestry = Ancestry::new(commits);
    // A `BTreeMap` keeps its keys in order, so the answer comes out sorted by path.
    let mut files: BTreeMap<&str, Option<WindowFile>> = BTreeMap::new();
    for thread in threads(commits) {
        if files.contains_key(thread.newest) {
            continue;
        }
        let Some(comparison) = compare(&thread, &selected, &mut ancestry) else {
            continue;
        };
        let path = thread.newest.to_string();
        let file = match (comparison.left, comparison.right) {
            (None, None) => None,
            (None, Some(_)) => Some(WindowFile { path, status: FileStatus::Added, old_path: None }),
            (Some(_), None) => Some(WindowFile { path, status: FileStatus::Deleted, old_path: None }),
            (Some(left), Some(right)) if left.path != right.path => Some(WindowFile { path, status: FileStatus::Renamed, old_path: Some(left.path) }),
            (Some(_), Some(_)) => Some(WindowFile { path, status: FileStatus::Modified, old_path: None }),
        };
        // Kept even when `None`, so an older file of the same name does not take its place.
        files.insert(thread.newest, file);
    }
    files.into_values().flatten().collect()
}

/// The two sides `selected` compares for the file now called `path`; `None` when no selected
/// commit touches it.
pub fn outgoing_comparison(commits: &[OutgoingCommit], selected: &[String], path: &str) -> Option<OutgoingComparison> {
    compare_named(&threads(commits), path, &as_set(selected), &mut Ancestry::new(commits))
}

/// The rows of the window's list, with lanes from `build_dag`, and the widest row's lane count.
///
/// A parent outside the list (the upstream's commit, as a rule) keeps its lane to the last
/// row, as the main window's graph does: the line shows where the list joins older history.
pub fn outgoing_rows(commits: &[OutgoingCommit]) -> (Vec<OutgoingRow>, u32) {
    // `build_dag` takes the history's own commit type; it reads the ids and parents only.
    let plain: Vec<Commit> = commits
        .iter()
        .map(|commit| Commit { id: commit.id.clone(), parent_ids: commit.parent_ids.clone(), author: String::new(), message: String::new(), timestamp: commit.time })
        .collect();
    let nodes = build_dag(&plain);

    // `heading[lane]` is the commit the line in that lane leads to, below the row in hand.
    let mut heading: Vec<Option<&str>> = Vec::new();
    let mut widest = 0;
    let rows = commits
        .iter()
        .zip(&nodes)
        .map(|(commit, node)| {
            let mut lanes = OutgoingLanes { node: narrow(node.lane), ..OutgoingLanes::default() };
            for (lane, slot) in heading.iter_mut().enumerate() {
                match *slot {
                    Some(id) if id == node.commit_id => {
                        lanes.up.push(narrow(lane));
                        *slot = None;
                    }
                    Some(_) => lanes.through.push(narrow(lane)),
                    None => {}
                }
            }
            for (parent, lane) in &node.connections {
                if heading.len() <= *lane {
                    heading.resize(*lane + 1, None);
                }
                heading[*lane] = Some(parent.as_str());
                lanes.down.push(narrow(*lane));
            }
            let used = [lanes.node].into_iter().chain(lanes.up.iter().chain(&lanes.down).chain(&lanes.through).copied());
            widest = widest.max(used.max().unwrap_or(0) + 1);
            OutgoingRow { id: commit.id.clone(), summary: commit.summary.clone(), author: commit.author.clone(), time: commit.time, merge: commit.parent_ids.len() > 1, lanes }
        })
        .collect();
    (rows, widest)
}

/// A lane as the window is told it. A list holds a thousand commits at most, so it always fits.
fn narrow(lane: usize) -> u32 {
    u32::try_from(lane).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file entry from git's letter: `("M", "a.txt")`, or `("R", "new.txt<old.txt")`.
    fn file(entry: &(&str, &str)) -> OutgoingFile {
        let (letter, names) = *entry;
        let (path, old_path) = match names.split_once('<') {
            Some((path, old)) => (path, Some(old.to_string())),
            None => (names, None),
        };
        let status = match letter {
            "A" => FileStatus::Added,
            "D" => FileStatus::Deleted,
            "R" => FileStatus::Renamed,
            _ => FileStatus::Modified,
        };
        OutgoingFile { path: path.to_string(), old_path, status }
    }

    fn commit(id: &str, parents: &[&str], files: &[(&str, &str)]) -> OutgoingCommit {
        OutgoingCommit {
            id: id.to_string(),
            parent_ids: parents.iter().map(|parent| parent.to_string()).collect(),
            summary: format!("commit {id}"),
            author: "Test Author".to_string(),
            time: 0,
            files: files.iter().map(file).collect(),
        }
    }

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    fn side(revision: &str, path: &str) -> Option<OutgoingSide> {
        Some(OutgoingSide { revision: revision.to_string(), path: path.to_string() })
    }

    /// Four commits in a line on top of `base`, which is on the upstream and not listed.
    fn line() -> Vec<OutgoingCommit> {
        vec![
            commit("c4", &["c3"], &[("M", "a.txt")]),
            commit("c3", &["c2"], &[("M", "a.txt"), ("A", "b.txt")]),
            commit("c2", &["c1"], &[("M", "other.txt")]),
            commit("c1", &["base"], &[("M", "a.txt")]),
        ]
    }

    #[test]
    fn one_commit_compares_against_its_parent() {
        let found = outgoing_comparison(&line(), &ids(&["c3"]), "a.txt").expect("c3 changed a.txt");

        assert_eq!(found.left, side("c2", "a.txt"));
        assert_eq!(found.right, side("c3", "a.txt"));
        assert!(found.unselected_included.is_empty() && found.selected_left_out.is_empty());
        assert_eq!(outgoing_comparison(&line(), &ids(&["c2"]), "a.txt"), None, "c2 did not change a.txt");
    }

    #[test]
    fn a_run_compares_end_to_end() {
        let commits = line();
        let all = ids(&["c4", "c3", "c2", "c1"]);

        let found = outgoing_comparison(&commits, &all, "a.txt").expect("changed");
        assert_eq!((found.left, found.right), (side("base", "a.txt"), side("c4", "a.txt")));
        assert!(found.unselected_included.is_empty() && found.selected_left_out.is_empty());

        let files = outgoing_files(&commits, &all);
        let shown: Vec<(&str, FileStatus)> = files.iter().map(|file| (file.path.as_str(), file.status)).collect();
        assert_eq!(shown, vec![("a.txt", FileStatus::Modified), ("b.txt", FileStatus::Added), ("other.txt", FileStatus::Modified)], "each once, sorted");
    }

    #[test]
    fn gaps_name_the_unselected_commits_inside() {
        let commits = line();

        // c4 and c1 with a gap: c3 changed the file in between and c2 did not.
        let found = outgoing_comparison(&commits, &ids(&["c1", "c4"]), "a.txt").expect("changed");
        assert_eq!((found.left, found.right), (side("base", "a.txt"), side("c4", "a.txt")));
        assert_eq!(found.unselected_included, ids(&["c3"]), "only the unselected commit that changed this file");
        assert!(found.selected_left_out.is_empty());

        // Unselected commits outside the two ends are not in the comparison.
        let found = outgoing_comparison(&commits, &ids(&["c3"]), "a.txt").expect("changed");
        assert!(found.unselected_included.is_empty(), "c4 above and c1 below are outside");
    }

    #[test]
    fn a_rename_in_the_range_compares_old_name_to_new() {
        let commits = vec![
            commit("c3", &["c2"], &[("M", "new.txt")]),
            commit("c2", &["c1"], &[("R", "new.txt<old.txt")]),
            commit("c1", &["base"], &[("M", "old.txt")]),
        ];
        let all = ids(&["c3", "c2", "c1"]);

        let files = outgoing_files(&commits, &all);
        assert_eq!(files, vec![WindowFile { path: "new.txt".to_string(), status: FileStatus::Renamed, old_path: Some("old.txt".to_string()) }], "one entry, under its newest name");

        let found = outgoing_comparison(&commits, &all, "new.txt").expect("changed");
        assert_eq!((found.left, found.right), (side("base", "old.txt"), side("c3", "new.txt")));
        assert_eq!(outgoing_comparison(&commits, &all, "old.txt"), None, "the old name is no file of its own");

        // The rename left unselected: it is still inside, and is named.
        let found = outgoing_comparison(&commits, &ids(&["c3", "c1"]), "new.txt").expect("changed");
        assert_eq!((found.left, found.right), (side("base", "old.txt"), side("c3", "new.txt")));
        assert_eq!(found.unselected_included, ids(&["c2"]));

        // Only the commit before the rename: the file is still under its newest name in the
        // tree, and both sides read it by the name it had then.
        let files = outgoing_files(&commits, &ids(&["c1"]));
        assert_eq!(files, vec![WindowFile { path: "new.txt".to_string(), status: FileStatus::Modified, old_path: None }]);
        let found = outgoing_comparison(&commits, &ids(&["c1"]), "new.txt").expect("changed");
        assert_eq!((found.left, found.right), (side("base", "old.txt"), side("c1", "old.txt")));
    }

    #[test]
    fn added_then_deleted_is_not_a_file() {
        let commits = vec![
            commit("c3", &["c2"], &[("D", "scratch.txt")]),
            commit("c2", &["c1"], &[("M", "scratch.txt"), ("M", "kept.txt")]),
            commit("c1", &["base"], &[("A", "scratch.txt")]),
        ];

        let files = outgoing_files(&commits, &ids(&["c3", "c2", "c1"]));
        assert_eq!(files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), vec!["kept.txt"]);
        let found = outgoing_comparison(&commits, &ids(&["c3", "c2", "c1"]), "scratch.txt").expect("touched");
        assert_eq!((found.left, found.right), (None, None));

        // Without the commit that added it, the selection deletes a file that was there.
        let files = outgoing_files(&commits, &ids(&["c3", "c2"]));
        let scratch = files.iter().find(|file| file.path == "scratch.txt").expect("listed");
        assert_eq!(scratch.status, FileStatus::Deleted);
        let found = outgoing_comparison(&commits, &ids(&["c3", "c2"]), "scratch.txt").expect("touched");
        assert_eq!((found.left, found.right), (side("c1", "scratch.txt"), None));
    }

    #[test]
    fn a_selected_commit_on_a_merged_line_is_left_out_and_said() {
        // `merge` joins the line of `side` into the line of `main`; git lists `side` first.
        let commits = vec![
            commit("merge", &["main", "side"], &[("M", "a.txt")]),
            commit("side", &["base"], &[("M", "a.txt")]),
            commit("main", &["base"], &[("M", "a.txt")]),
        ];

        let found = outgoing_comparison(&commits, &ids(&["side", "main"]), "a.txt").expect("changed");
        assert_eq!((found.left, found.right), (side("base", "a.txt"), side("side", "a.txt")), "the newest selected commit and its own line");
        assert_eq!(found.selected_left_out, ids(&["main"]), "main is not in what side holds");
        assert!(found.unselected_included.is_empty());

        // With the merge selected, both lines are inside it and nothing is left out.
        let found = outgoing_comparison(&commits, &ids(&["merge", "side", "main"]), "a.txt").expect("changed");
        assert_eq!((found.left, found.right), (side("base", "a.txt"), side("merge", "a.txt")));
        assert!(found.selected_left_out.is_empty() && found.unselected_included.is_empty());

        // The merge and the first commit of its own line: the merged-in commit is inside.
        let found = outgoing_comparison(&commits, &ids(&["merge", "main"]), "a.txt").expect("changed");
        assert_eq!(found.unselected_included, ids(&["side"]));
    }

    #[test]
    fn a_file_added_by_the_selection_has_no_left() {
        let commits = vec![
            commit("c2", &["c1"], &[("M", "new.txt")]),
            commit("c1", &[], &[("A", "new.txt"), ("M", "odd.txt")]),
        ];

        let found = outgoing_comparison(&commits, &ids(&["c2", "c1"]), "new.txt").expect("changed");
        assert_eq!((found.left, found.right), (None, side("c2", "new.txt")));
        assert_eq!(outgoing_files(&commits, &ids(&["c2", "c1"]))[0].status, FileStatus::Added);

        // A commit without a parent has nothing before it, whatever its entry says.
        let found = outgoing_comparison(&commits, &ids(&["c1"]), "odd.txt").expect("changed");
        assert_eq!((found.left, found.right), (None, side("c1", "odd.txt")));

        // Selected alone, the later commit changes a file that was already there.
        let found = outgoing_comparison(&commits, &ids(&["c2"]), "new.txt").expect("changed");
        assert_eq!(found.left, side("c1", "new.txt"));
    }

    #[test]
    fn a_name_taken_over_by_a_rename_is_one_entry() {
        // c2 deleted the old `a.txt` and renamed `b.txt` onto its name.
        let commits = vec![commit("c2", &["c1"], &[("R", "a.txt<b.txt")]), commit("c1", &["base"], &[("D", "a.txt"), ("M", "b.txt")])];
        let all = ids(&["c2", "c1"]);

        let files = outgoing_files(&commits, &all);
        assert_eq!(files.len(), 1, "{files:?}");
        assert_eq!((files[0].path.as_str(), files[0].old_path.as_deref()), ("a.txt", Some("b.txt")));
        let found = outgoing_comparison(&commits, &all, "a.txt").expect("changed");
        assert_eq!((found.left, found.right), (side("base", "b.txt"), side("c2", "a.txt")));
    }

    #[test]
    fn ids_that_are_not_listed_select_nothing() {
        assert!(outgoing_files(&line(), &ids(&["gone"])).is_empty());
        assert!(outgoing_files(&line(), &[]).is_empty());
        assert_eq!(outgoing_comparison(&[], &ids(&["c1"]), "a.txt"), None);
    }

    #[test]
    fn rows_put_a_merge_on_two_lanes() {
        let commits = vec![
            commit("tip", &["merge"], &[]),
            commit("merge", &["main", "side"], &[]),
            commit("main", &["base"], &[]),
            commit("side", &["base"], &[]),
        ];

        let (rows, widest) = outgoing_rows(&commits);

        assert_eq!(widest, 2);
        assert_eq!(rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), vec!["tip", "merge", "main", "side"]);
        assert_eq!(rows.iter().map(|row| row.merge).collect::<Vec<_>>(), vec![false, true, false, false]);
        let lanes = |node: u32, up: &[u32], down: &[u32], through: &[u32]| OutgoingLanes { node, up: up.to_vec(), down: down.to_vec(), through: through.to_vec() };
        assert_eq!(rows[0].lanes, lanes(0, &[], &[0], &[]));
        assert_eq!(rows[1].lanes, lanes(0, &[0], &[0, 1], &[]), "the merge sends a line down each lane");
        assert_eq!(rows[2].lanes, lanes(0, &[0], &[0], &[1]), "the merged line passes the first parent's row");
        assert_eq!(rows[3].lanes, lanes(1, &[1], &[1], &[0]), "the unlisted base keeps both lanes open");
        assert_eq!((rows[0].summary.as_str(), rows[0].author.as_str()), ("commit tip", "Test Author"));
    }

    #[test]
    fn an_empty_list_has_no_rows_and_no_lanes() {
        assert_eq!(outgoing_rows(&[]), (Vec::new(), 0));
    }
}

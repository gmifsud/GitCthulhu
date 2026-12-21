use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use core_domain::{ChangeKind, ChangeKinds, FileDisposition, LineCounts, RepoStatus};

/// A path the user has marked in the working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MarkedFile {
    pub path: String,
    pub place: FileDisposition,
}

/// What the Discard question says.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DiscardQuestion {
    pub title: &'static str,
    pub detail: String,
    pub body: String,
    pub confirm: &'static str,
}

/// Names shown of the files a discard deletes; the rest are counted.
const DELETED_NAMES_SHOWN: usize = 3;

/// Ask about discarding `files`, saying what each kind of change goes back to and naming the
/// files that would be deleted from disk. It mirrors `GitRepository::discard_path`.
pub(crate) fn discard_question(files: &[MarkedFile], status: Option<&RepoStatus>) -> DiscardQuestion {
    let empty = ChangeKinds::default();
    let kinds = status.map_or(&empty, |status| &status.kinds);
    let is_in = |list: Option<&Vec<String>>, path: &str| list.is_some_and(|list| list.iter().any(|entry| entry == path));
    // A file can be marked in both lists; its staged change then decides, as it takes the edits too.
    let mut places: std::collections::BTreeMap<&str, FileDisposition> = Default::default();
    for file in files {
        let place = places.entry(&file.path).or_insert(file.place);
        if file.place == FileDisposition::Staged {
            *place = FileDisposition::Staged;
        }
    }
    let is_new = |(path, place): &(&str, FileDisposition)| {
        matches!(kinds.of(*place, path), ChangeKind::Added | ChangeKind::Untracked)
    };
    let (deleted, kept): (Vec<_>, Vec<_>) = places.into_iter().partition(is_new);
    let has_staged_version = |(path, place): &(&str, FileDisposition)| {
        *place == FileDisposition::Unstaged && is_in(status.map(|status| &status.staged_files), path)
    };
    let loses_later_edits = kept.iter().any(|(path, place)| {
        *place == FileDisposition::Staged && is_in(status.map(|status| &status.unstaged_files), path)
    });

    match (deleted.as_slice(), kept.as_slice()) {
        ([(path, _)], []) => {
            return DiscardQuestion {
                title: "Delete this file?",
                detail: path.to_string(),
                body: "The file is new, so discarding it deletes it from disk. This cannot be undone.".into(),
                confirm: "Delete",
            }
        }
        ([], [file @ (path, _)]) => {
            let mut body = String::from(if has_staged_version(file) {
                "The file goes back to its staged version. What is staged stays staged."
            } else {
                "The file goes back to the last commit."
            });
            if loses_later_edits {
                body.push_str(" Its edits that are not staged go too.");
            }
            return DiscardQuestion { title: "Discard this change?", detail: path.to_string(), body, confirm: "Discard" };
        }
        _ => {}
    }

    let mut parts = Vec::new();
    if !deleted.is_empty() {
        let count = match deleted.len() {
            1 => "1 new file is".to_string(),
            many => format!("{many} new files are"),
        };
        let mut part = format!("{count} deleted from disk, which cannot be undone:");
        for (path, _) in deleted.iter().take(DELETED_NAMES_SHOWN) {
            part.push('\n');
            part.push_str(path);
        }
        if deleted.len() > DELETED_NAMES_SHOWN {
            part.push_str(&format!("\nand {} more", deleted.len() - DELETED_NAMES_SHOWN));
        }
        parts.push(part);
    }
    if !kept.is_empty() {
        let who = if deleted.is_empty() { "The files go" } else { "The other files go" };
        let staged_versions = kept.iter().filter(|file| has_staged_version(file)).count();
        let to = match staged_versions {
            0 => "to the last commit.",
            all if all == kept.len() => "to their staged versions. What is staged stays staged.",
            _ => "to their staged versions, or to the last commit where nothing is staged.",
        };
        let edits = if loses_later_edits { " Staged files lose their later edits too." } else { "" };
        parts.push(format!("{who} back {to}{edits}"));
    }
    DiscardQuestion {
        title: "Discard these changes?",
        detail: format!("{} files", deleted.len() + kept.len()),
        body: parts.join("\n\n"),
        confirm: if kept.is_empty() { "Delete" } else { "Discard" },
    }
}

/// A kind or place the changes list can be narrowed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ChangeChip {
    Staged,
    Unstaged,
    New,
    Modified,
    Deleted,
}

impl ChangeChip {
    pub(crate) const ALL: [ChangeChip; 5] =
        [ChangeChip::Staged, ChangeChip::Unstaged, ChangeChip::New, ChangeChip::Modified, ChangeChip::Deleted];

    pub(crate) fn label(self) -> &'static str {
        match self {
            ChangeChip::Staged => "Staged",
            ChangeChip::Unstaged => "Unstaged",
            ChangeChip::New => "New",
            ChangeChip::Modified => "Modified",
            ChangeChip::Deleted => "Deleted",
        }
    }

    fn matches(self, place: FileDisposition, kind: ChangeKind) -> bool {
        match self {
            ChangeChip::Staged => place == FileDisposition::Staged,
            ChangeChip::Unstaged => place != FileDisposition::Staged,
            ChangeChip::New => matches!(kind, ChangeKind::Added | ChangeKind::Untracked),
            ChangeChip::Modified => matches!(kind, ChangeKind::Modified | ChangeKind::Renamed),
            ChangeChip::Deleted => kind == ChangeKind::Deleted,
        }
    }
}

/// What the changes list is narrowed to. The default shows everything.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ChangeFilter {
    /// A case-insensitive piece of the path.
    pub text: String,
    /// Chips OR together; none chosen matches every file.
    pub chips: BTreeSet<ChangeChip>,
}

impl ChangeFilter {
    pub(crate) fn is_active(&self) -> bool {
        !self.text.is_empty() || !self.chips.is_empty()
    }
}

/// Whether `filter` shows a file. Conflicted files are never hidden.
pub(crate) fn filter_matches(filter: &ChangeFilter, path: &str, place: FileDisposition, kind: ChangeKind) -> bool {
    if kind == ChangeKind::Conflicted {
        return true;
    }
    let text_matches = filter.text.is_empty() || path.to_lowercase().contains(&filter.text.to_lowercase());
    text_matches && (filter.chips.is_empty() || filter.chips.iter().any(|chip| chip.matches(place, kind)))
}

/// The files of one section that `filter` shows. Borrows `files` when nothing is filtered, so
/// the common case copies nothing; callers build this once per section, not per row.
pub(crate) fn filtered_files<'a>(
    files: &'a [String],
    place: FileDisposition,
    kinds: &ChangeKinds,
    filter: &ChangeFilter,
) -> Cow<'a, [String]> {
    if !filter.is_active() {
        return Cow::Borrowed(files);
    }
    Cow::Owned(
        files
            .iter()
            .filter(|path| filter_matches(filter, path, place, kinds.of(place, path)))
            .cloned()
            .collect(),
    )
}

/// Paths a Stage or Unstage should touch: the session's marks, less those the filter hides.
pub(crate) fn filtered_marked_paths(session: &crate::session::WorktreeSession, stage: bool) -> Vec<String> {
    let marks = &session.marked_files;
    let filter = &session.change_filter;
    let Some(status) = session.state.current_status.as_ref().filter(|_| filter.is_active()) else {
        return marked_paths(marks, stage);
    };
    let shown: Vec<MarkedFile> = marks
        .iter()
        .filter(|mark| filter_matches(filter, &mark.path, mark.place, status.kinds.of(mark.place, &mark.path)))
        .cloned()
        .collect();
    marked_paths(&shown, stage)
}

/// One line of the working tree, either a folder or a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChangeRow {
    Directory {
        name: String,
        /// Folder path with `/` separators, e.g. `gui_app/src`.
        prefix: String,
        depth: usize,
        /// File descendants not drawn because this folder is collapsed.
        hidden: usize,
        /// Every file under this folder, drawn or not ("3 files").
        files: usize,
    },
    File {
        name: String,
        path: String,
        depth: usize,
        place: FileDisposition,
    },
}

/// Whether a changes-panel row stages or unstages its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileAction {
    Stage,
    Unstage,
}

/// One group of changed files in the changes panel.
#[derive(Debug, PartialEq)]
pub(crate) struct ChangeSection<'a> {
    pub title: &'static str,
    pub files: &'a [String],
    pub action: FileAction,
    pub place: FileDisposition,
}

/// The non-empty groups of `status`, in the order `git status` prints them. Unversioned Files
/// are left out when `show_untracked` is off (Settings → Changes).
pub(crate) fn change_sections(status: &RepoStatus, show_untracked: bool) -> Vec<ChangeSection<'_>> {
    [
        (
            "Staged",
            &status.staged_files,
            FileAction::Unstage,
            FileDisposition::Staged,
        ),
        (
            "Changes",
            &status.unstaged_files,
            FileAction::Stage,
            FileDisposition::Unstaged,
        ),
        (
            "Unversioned Files",
            &status.untracked_files,
            FileAction::Stage,
            FileDisposition::Untracked,
        ),
    ]
    .into_iter()
    .filter(|(_, files, _, place)| !files.is_empty() && (show_untracked || *place != FileDisposition::Untracked))
    .map(|(title, files, action, place)| ChangeSection {
        title,
        files: files.as_slice(),
        action,
        place,
    })
    .collect()
}

/// Flat paths, or the same paths folded into folders. Folders are shared.
/// `collapsed` holds prefixes (e.g. `gui_app/src`) whose children should be omitted.
pub(crate) fn change_rows(
    files: &[String],
    place: FileDisposition,
    as_tree: bool,
    collapsed: &HashSet<String>,
) -> Vec<ChangeRow> {
    if !as_tree {
        return files
            .iter()
            .map(|path| ChangeRow::File {
                name: path.clone(),
                path: path.clone(),
                depth: 0,
                place,
            })
            .collect();
    }
    let mut root = Node::default();
    for path in files {
        let parts: Vec<&str> = path
            .split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() {
            continue;
        }
        insert(&mut root, &parts, path);
    }
    let mut rows = Vec::new();
    flatten(&root, 0, "", place, collapsed, &mut rows);
    rows
}

/// Every file row in the order the working tree draws them: sections in `git status` order,
/// folded sections, collapsed folders, files the filter hides and hidden Unversioned Files left
/// out. Shift-click ranges and the arrow keys walk this order.
pub(crate) fn visible_files(
    status: &RepoStatus,
    as_tree: bool,
    folded_sections: &HashSet<FileDisposition>,
    collapsed_dirs: &HashSet<(FileDisposition, String)>,
    filter: &ChangeFilter,
    show_untracked: bool,
) -> Vec<MarkedFile> {
    let mut order = Vec::new();
    for section in change_sections(status, show_untracked) {
        if folded_sections.contains(&section.place) {
            continue;
        }
        let collapsed: HashSet<String> = collapsed_dirs
            .iter()
            .filter(|(place, _)| *place == section.place)
            .map(|(_, prefix)| prefix.clone())
            .collect();
        let files = filtered_files(section.files, section.place, &status.kinds, filter);
        for row in change_rows(&files, section.place, as_tree, &collapsed) {
            if let ChangeRow::File { path, place, .. } = row {
                order.push(MarkedFile { path, place });
            }
        }
    }
    order
}

/// The files from `anchor` to `target` inclusive, in `order`. Either end missing from the
/// order gives just `target`.
pub(crate) fn selection_range(order: &[MarkedFile], anchor: &MarkedFile, target: &MarkedFile) -> Vec<MarkedFile> {
    match (order.iter().position(|f| f == anchor), order.iter().position(|f| f == target)) {
        (Some(a), Some(b)) => order[a.min(b)..=a.max(b)].to_vec(),
        _ => vec![target.clone()],
    }
}

/// The file `step` places from `current` in `order`, held at the first and last (the arrow keys
/// never wrap). With no current file, or one the list does not draw (filtered out, or inside a
/// folded folder), the first. `None` only for an empty list.
pub(crate) fn step_file(order: &[MarkedFile], current: Option<&MarkedFile>, step: i32) -> Option<MarkedFile> {
    let last = order.len().checked_sub(1)?;
    let at = current.and_then(|file| order.iter().position(|shown| shown == file));
    let target = match at {
        Some(at) => (at as i64 + i64::from(step)).clamp(0, last as i64) as usize,
        None => 0,
    };
    order.get(target).cloned()
}

/// The letter a file wears for how it changed, as git prints it, and the word for it.
pub(crate) fn kind_mark(kind: ChangeKind) -> (&'static str, &'static str) {
    match kind {
        ChangeKind::Added => ("A", "Added"),
        ChangeKind::Modified => ("M", "Modified"),
        ChangeKind::Deleted => ("D", "Deleted"),
        ChangeKind::Renamed => ("R", "Renamed"),
        ChangeKind::Conflicted => ("C", "Conflicted"),
        ChangeKind::Untracked => ("U", "Unversioned"),
    }
}

/// What a folder row says of the files under it, at any depth.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct FolderTotals {
    pub files: usize,
    pub marked: usize,
    pub added: u32,
    pub removed: u32,
}

impl FolderTotals {
    /// Whether the folder's box is ticked: `None` when only some of its files are marked.
    pub(crate) fn ticked(&self) -> Option<bool> {
        match self.marked {
            0 => Some(false),
            marked if marked == self.files => Some(true),
            _ => None,
        }
    }
}

/// Every folder's totals over the `files` a section shows, by folder path (`gui_app/src`).
/// One walk for the whole section, however many folder rows read it.
pub(crate) fn folder_totals(
    files: &[String],
    place: FileDisposition,
    counts: &LineCounts,
    marked: &HashSet<&str>,
) -> HashMap<String, FolderTotals> {
    let mut totals: HashMap<String, FolderTotals> = HashMap::new();
    for path in files {
        let (added, removed) = counts.of(place, path).unwrap_or_default();
        let is_marked = usize::from(marked.contains(path.as_str()));
        let unified = path.replace('\\', "/");
        for (at, _) in unified.match_indices('/') {
            // Looked up before it is owned: this runs per redraw, and most folders are known.
            let name = &unified[..at];
            if !totals.contains_key(name) {
                totals.insert(name.to_string(), FolderTotals::default());
            }
            let Some(folder) = totals.get_mut(name) else {
                continue;
            };
            folder.files += 1;
            folder.marked += is_marked;
            folder.added += added;
            folder.removed += removed;
        }
    }
    totals
}

/// The folder a file path sits in, as the folder rows key it (`src/ui` for `src/ui/a.rs`).
/// `None` for a file at the top.
pub(crate) fn parent_prefix(path: &str) -> Option<String> {
    let unified = path.replace('\\', "/");
    unified.rfind('/').filter(|&at| at > 0).map(|at| unified[..at].to_string())
}

/// Paths in `marks` that a Stage or Unstage command should touch.
pub(crate) fn marked_paths(marks: &[MarkedFile], stage: bool) -> Vec<String> {
    marks
        .iter()
        .filter(|mark| {
            if stage {
                mark.place != FileDisposition::Staged
            } else {
                mark.place == FileDisposition::Staged
            }
        })
        .map(|mark| mark.path.clone())
        .collect()
}

/// Files under `path` in `status` for `place`. A file target returns itself when listed.
pub(crate) fn matching_change_paths(
    status: &RepoStatus,
    place: FileDisposition,
    path: &str,
    is_dir: bool,
) -> Vec<String> {
    matching_filtered_paths(status, place, path, is_dir, &ChangeFilter::default())
}

/// [`matching_change_paths`], less the files `filter` hides. Folder actions use this while a
/// filter is active, so they reach only the files the folder row counts.
pub(crate) fn matching_filtered_paths(
    status: &RepoStatus,
    place: FileDisposition,
    path: &str,
    is_dir: bool,
    filter: &ChangeFilter,
) -> Vec<String> {
    let files = match place {
        FileDisposition::Staged => &status.staged_files,
        FileDisposition::Unstaged => &status.unstaged_files,
        FileDisposition::Untracked => &status.untracked_files,
    };
    if !is_dir {
        return files
            .iter()
            .find(|file| file.as_str() == path)
            .cloned()
            .into_iter()
            .collect();
    }
    let prefix = path.trim_end_matches(['/', '\\']);
    let with_slash = format!("{prefix}/");
    files
        .iter()
        .filter(|file| {
            let normalized = file.replace('\\', "/");
            (normalized == prefix || normalized.starts_with(&with_slash))
                && filter_matches(filter, file, place, status.kinds.of(place, file))
        })
        .cloned()
        .collect()
}

#[derive(Default)]
struct Node {
    dirs: BTreeMap<String, Node>,
    files: BTreeMap<String, String>,
}

fn insert(node: &mut Node, parts: &[&str], path: &str) {
    if parts.len() == 1 {
        node.files.insert(parts[0].to_string(), path.to_string());
        return;
    }
    insert(
        node.dirs.entry(parts[0].to_string()).or_default(),
        &parts[1..],
        path,
    );
}

fn file_count(node: &Node) -> usize {
    node.files.len() + node.dirs.values().map(file_count).sum::<usize>()
}

fn join_prefix(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

fn flatten(
    node: &Node,
    depth: usize,
    prefix: &str,
    place: FileDisposition,
    collapsed: &HashSet<String>,
    rows: &mut Vec<ChangeRow>,
) {
    for (name, child) in &node.dirs {
        // A folder holding only one folder joins it on one row ("src/modules/customer"),
        // as the JetBrains changes tree does, so deep paths do not walk off the right edge.
        let (mut name, mut child) = (name.clone(), child);
        while child.files.is_empty() && child.dirs.len() == 1 {
            let (inner_name, inner) = child.dirs.iter().next().expect("one folder");
            name = format!("{name}/{inner_name}");
            child = inner;
        }
        let child_prefix = join_prefix(prefix, &name);
        let is_collapsed = collapsed.contains(&child_prefix);
        let hidden = if is_collapsed {
            file_count(child)
        } else {
            0
        };
        rows.push(ChangeRow::Directory {
            name,
            prefix: child_prefix.clone(),
            depth,
            hidden,
            files: file_count(child),
        });
        if !is_collapsed {
            flatten(child, depth + 1, &child_prefix, place, collapsed, rows);
        }
    }
    for (name, path) in &node.files {
        rows.push(ChangeRow::File {
            name: name.clone(),
            path: path.clone(),
            depth,
            place,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_status(staged: &[&str], unstaged: &[&str], untracked: &[&str]) -> RepoStatus {
        let owned = |files: &[&str]| files.iter().map(|file| file.to_string()).collect();
        RepoStatus {
            staged_files: owned(staged),
            unstaged_files: owned(unstaged),
            untracked_files: owned(untracked),
            tracking: None,
            head_commit_id: None,
            kinds: Default::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    fn asked(files: &[(&str, FileDisposition)], status: &RepoStatus) -> DiscardQuestion {
        let files: Vec<_> = files.iter().map(|(path, place)| MarkedFile { path: path.to_string(), place: *place }).collect();
        discard_question(&files, Some(status))
    }

    #[test]
    fn an_unstaged_discard_says_where_the_file_goes_back_to() {
        let plain = asked(&[("a.rs", FileDisposition::Unstaged)], &repo_status(&[], &["a.rs"], &[]));
        assert_eq!((plain.title, plain.detail.as_str()), ("Discard this change?", "a.rs"));
        assert_eq!(plain.body, "The file goes back to the last commit.");

        let staged_too = asked(&[("a.rs", FileDisposition::Unstaged)], &repo_status(&["a.rs"], &["a.rs"], &[]));
        assert_eq!(staged_too.body, "The file goes back to its staged version. What is staged stays staged.");
    }

    #[test]
    fn a_staged_discard_says_later_edits_go_too_only_when_there_are_some() {
        let both = asked(&[("a.rs", FileDisposition::Staged)], &repo_status(&["a.rs"], &["a.rs"], &[]));
        assert_eq!(both.body, "The file goes back to the last commit. Its edits that are not staged go too.");
        let staged = asked(&[("a.rs", FileDisposition::Staged)], &repo_status(&["a.rs"], &[], &[]));
        assert_eq!(staged.body, "The file goes back to the last commit.");
    }

    #[test]
    fn a_discard_that_deletes_a_file_says_so() {
        let mut status = repo_status(&["new.rs"], &[], &["x.log"]);
        status.kinds.staged.insert("new.rs".into(), ChangeKind::Added);
        for file in [("new.rs", FileDisposition::Staged), ("x.log", FileDisposition::Untracked)] {
            let question = asked(&[file], &status);
            assert_eq!(question.title, "Delete this file?");
            assert_eq!(question.confirm, "Delete");
            assert_eq!(question.body, "The file is new, so discarding it deletes it from disk. This cannot be undone.");
        }
    }

    /// A new file that is staged, then edited: only the edit goes.
    #[test]
    fn discarding_a_later_edit_to_a_new_file_deletes_nothing() {
        let mut status = repo_status(&["new.rs"], &["new.rs"], &[]);
        status.kinds.staged.insert("new.rs".into(), ChangeKind::Added);
        let question = asked(&[("new.rs", FileDisposition::Unstaged)], &status);
        assert_eq!(question.confirm, "Discard");
        assert_eq!(question.body, "The file goes back to its staged version. What is staged stays staged.");
    }

    #[test]
    fn a_discard_of_many_names_the_files_it_deletes_once_each() {
        let mut status = repo_status(&["n1", "n2"], &["a", "n1"], &["n3", "n4", "n5"]);
        status.kinds.staged.extend([("n1".into(), ChangeKind::Added), ("n2".into(), ChangeKind::Added)]);
        let question = asked(
            &[
                ("a", FileDisposition::Unstaged),
                ("n1", FileDisposition::Unstaged),
                ("n1", FileDisposition::Staged),
                ("n2", FileDisposition::Staged),
                ("n3", FileDisposition::Untracked),
                ("n4", FileDisposition::Untracked),
                ("n5", FileDisposition::Untracked),
            ],
            &status,
        );
        assert_eq!((question.title, question.detail.as_str()), ("Discard these changes?", "6 files"));
        assert_eq!(
            question.body,
            "5 new files are deleted from disk, which cannot be undone:\nn1\nn2\nn3\nand 2 more\n\n\
             The other files go back to the last commit."
        );
    }

    #[test]
    fn a_folder_totals_the_files_under_it_at_any_depth() {
        let files: Vec<String> = ["src/ui/a.rs", "src/ui/b.rs", "src/c.rs", "top.rs"].map(String::from).to_vec();
        let mut counts = LineCounts::default();
        counts.unstaged.insert("src/ui/a.rs".into(), Some((3, 1)));
        counts.unstaged.insert("src/c.rs".into(), Some((10, 0)));
        // A binary file has no count, and one in another section does not add here.
        counts.unstaged.insert("src/ui/b.rs".into(), None);
        counts.staged.insert("src/ui/b.rs".into(), Some((99, 99)));
        let marked = HashSet::from(["src/ui/a.rs", "src/ui/b.rs"]);

        let totals = folder_totals(&files, FileDisposition::Unstaged, &counts, &marked);

        assert_eq!(totals["src/ui"], FolderTotals { files: 2, marked: 2, added: 3, removed: 1 });
        assert_eq!(totals["src"], FolderTotals { files: 3, marked: 2, added: 13, removed: 1 });
        assert_eq!(totals.len(), 2, "a file at the top is in no folder");
        assert_eq!(totals["src/ui"].ticked(), Some(true));
        assert_eq!(totals["src"].ticked(), None, "some, not all");
        assert_eq!(FolderTotals { files: 2, ..Default::default() }.ticked(), Some(false));
    }

    #[test]
    fn every_kind_of_change_has_its_own_letter() {
        use ChangeKind::*;
        let letters: HashSet<_> =
            [Added, Modified, Deleted, Renamed, Conflicted, Untracked].map(|kind| kind_mark(kind).0).into_iter().collect();
        assert_eq!(letters.len(), 6);
    }

    #[test]
    fn clean_status_has_no_sections() {
        assert!(change_sections(&repo_status(&[], &[], &[]), true).is_empty());
    }

    #[test]
    fn sections_follow_git_status_order() {
        let status = repo_status(&["a.rs"], &["b.rs"], &["c.rs"]);
        let titles: Vec<_> = change_sections(&status, true)
            .iter()
            .map(|section| section.title)
            .collect();
        assert_eq!(titles, vec!["Staged", "Changes", "Unversioned Files"]);
    }

    #[test]
    fn hidden_unversioned_files_leave_the_list_and_the_walking_order() {
        let status = repo_status(&["a.rs"], &["b.rs"], &["c.rs", "d.rs"]);

        let titles: Vec<_> = change_sections(&status, false).iter().map(|section| section.title).collect();
        assert_eq!(titles, vec!["Staged", "Changes"]);

        let order = visible_files(&status, false, &HashSet::new(), &HashSet::new(), &ChangeFilter::default(), false);
        assert!(order.iter().all(|file| file.place != FileDisposition::Untracked), "arrow keys skip them");
        assert_eq!(order.len(), 2);
    }

    #[test]
    fn a_tree_shares_folders_and_a_list_keeps_the_path() {
        let files = vec![
            "gui_app/src/a.rs".to_string(),
            "gui_app/src/b.rs".to_string(),
        ];
        let none = HashSet::new();
        let listed = change_rows(&files, FileDisposition::Unstaged, false, &none);
        assert!(matches!(
            &listed[0],
            ChangeRow::File { name, .. } if name == "gui_app/src/a.rs"
        ));

        let tree = change_rows(&files, FileDisposition::Unstaged, true, &none);
        assert_eq!(
            tree,
            vec![
                ChangeRow::Directory {
                    name: "gui_app/src".into(),
                    prefix: "gui_app/src".into(),
                    depth: 0,
                    hidden: 0,
                    files: 2,
                },
                ChangeRow::File {
                    name: "a.rs".into(),
                    path: "gui_app/src/a.rs".into(),
                    depth: 1,
                    place: FileDisposition::Unstaged,
                },
                ChangeRow::File {
                    name: "b.rs".into(),
                    path: "gui_app/src/b.rs".into(),
                    depth: 1,
                    place: FileDisposition::Unstaged,
                },
            ]
        );
    }

    #[test]
    fn a_collapsed_folder_hides_its_children() {
        let files = vec![
            "gui_app/src/a.rs".to_string(),
            "gui_app/src/b.rs".to_string(),
            "readme.md".to_string(),
        ];
        let collapsed = HashSet::from(["gui_app/src".to_string()]);
        let tree = change_rows(&files, FileDisposition::Unstaged, true, &collapsed);
        assert_eq!(
            tree,
            vec![
                ChangeRow::Directory {
                    name: "gui_app/src".into(),
                    prefix: "gui_app/src".into(),
                    depth: 0,
                    hidden: 2,
                    files: 2,
                },
                ChangeRow::File {
                    name: "readme.md".into(),
                    path: "readme.md".into(),
                    depth: 0,
                    place: FileDisposition::Unstaged,
                },
            ]
        );
    }

    #[test]
    fn shift_ranges_follow_the_drawn_order_across_sections() {
        let status = repo_status(&["s.rs"], &["a.rs", "b.rs"], &["n.rs"]);
        let order = visible_files(&status, false, &HashSet::new(), &HashSet::new(), &ChangeFilter::default(), true);
        let file = |path: &str, place| MarkedFile { path: path.into(), place };
        let picked = selection_range(&order, &file("n.rs", FileDisposition::Untracked), &file("a.rs", FileDisposition::Unstaged));
        assert_eq!(
            picked,
            [file("a.rs", FileDisposition::Unstaged), file("b.rs", FileDisposition::Unstaged), file("n.rs", FileDisposition::Untracked)]
        );
        let folded = HashSet::from([FileDisposition::Unstaged]);
        assert_eq!(visible_files(&status, false, &folded, &HashSet::new(), &ChangeFilter::default(), true).len(), 2);
    }

    #[test]
    fn a_folder_with_two_children_is_not_joined() {
        let files = vec!["app/src/a.rs".to_string(), "app/tests/b.rs".to_string()];
        let tree = change_rows(&files, FileDisposition::Unstaged, true, &HashSet::new());
        let names: Vec<(usize, &str)> = tree
            .iter()
            .map(|row| match row {
                ChangeRow::Directory { name, depth, .. } | ChangeRow::File { name, depth, .. } => (*depth, name.as_str()),
            })
            .collect();
        assert_eq!(names, [(0, "app"), (1, "src"), (2, "a.rs"), (1, "tests"), (2, "b.rs")]);
    }

    #[test]
    fn marked_paths_keep_only_the_place_the_command_changes() {
        let marks = vec![
            MarkedFile {
                path: "a.rs".into(),
                place: FileDisposition::Staged,
            },
            MarkedFile {
                path: "b.rs".into(),
                place: FileDisposition::Unstaged,
            },
            MarkedFile {
                path: "c.rs".into(),
                place: FileDisposition::Untracked,
            },
        ];
        assert_eq!(
            marked_paths(&marks, true),
            vec!["b.rs".to_string(), "c.rs".to_string()]
        );
        assert_eq!(marked_paths(&marks, false), vec!["a.rs".to_string()]);
    }

    #[test]
    fn empty_groups_are_left_out() {
        let status = repo_status(&["a.rs"], &[], &["c.rs", "d.rs"]);
        let sections = change_sections(&status, true);
        assert_eq!(
            sections,
            vec![
                ChangeSection {
                    title: "Staged",
                    files: &status.staged_files,
                    action: FileAction::Unstage,
                    place: FileDisposition::Staged,
                },
                ChangeSection {
                    title: "Unversioned Files",
                    files: &status.untracked_files,
                    action: FileAction::Stage,
                    place: FileDisposition::Untracked,
                },
            ]
        );
    }

    #[test]
    fn matching_change_paths_expands_a_folder_prefix() {
        let status = repo_status(
            &[],
            &["scripts/a.sh", "scripts/b.sh", "other.rs"],
            &[],
        );
        assert_eq!(
            matching_change_paths(&status, FileDisposition::Unstaged, "scripts", true),
            vec!["scripts/a.sh".to_string(), "scripts/b.sh".to_string()]
        );
        assert_eq!(
            matching_change_paths(&status, FileDisposition::Unstaged, "other.rs", false),
            vec!["other.rs".to_string()]
        );
    }

    fn filter(text: &str, chips: &[ChangeChip]) -> ChangeFilter {
        ChangeFilter { text: text.into(), chips: chips.iter().copied().collect() }
    }

    #[test]
    fn text_and_chips_filter_and_conflicts_always_show() {
        use ChangeChip::*;
        use FileDisposition::{Staged as InIndex, Unstaged as InTree, Untracked as Loose};
        let table = [
            (filter("", &[]), "a.rs", InTree, ChangeKind::Modified, true),
            (filter("RS", &[]), "src/A.rs", InTree, ChangeKind::Modified, true),
            (filter("rs", &[]), "b.md", InTree, ChangeKind::Modified, false),
            (filter("", &[Staged]), "a.rs", InIndex, ChangeKind::Modified, true),
            (filter("", &[Staged]), "a.rs", InTree, ChangeKind::Modified, false),
            (filter("", &[Unstaged]), "a.rs", InTree, ChangeKind::Modified, true),
            (filter("", &[Unstaged]), "a.rs", Loose, ChangeKind::Untracked, true),
            (filter("", &[Unstaged]), "a.rs", InIndex, ChangeKind::Modified, false),
            (filter("", &[New]), "a.rs", Loose, ChangeKind::Untracked, true),
            (filter("", &[New]), "a.rs", InIndex, ChangeKind::Added, true),
            (filter("", &[New]), "a.rs", InTree, ChangeKind::Modified, false),
            (filter("", &[Modified]), "a.rs", InTree, ChangeKind::Renamed, true),
            (filter("", &[Modified]), "a.rs", InTree, ChangeKind::Deleted, false),
            (filter("", &[Deleted]), "a.rs", InTree, ChangeKind::Deleted, true),
            // Chips OR together; text and chips AND.
            (filter("", &[Deleted, New]), "a.rs", Loose, ChangeKind::Untracked, true),
            (filter("md", &[Deleted, New]), "a.rs", Loose, ChangeKind::Untracked, false),
            (filter("zzz", &[Deleted]), "a.rs", InTree, ChangeKind::Conflicted, true),
        ];
        for (filter, path, place, kind, shown) in table {
            assert_eq!(filter_matches(&filter, path, place, kind), shown, "{filter:?} on {path} {place:?} {kind:?}");
        }
    }

    #[test]
    fn shift_ranges_walk_only_the_files_the_filter_shows() {
        let status = repo_status(&["s.rs"], &["a.rs", "b.md", "c.rs"], &[]);
        let order = visible_files(&status, false, &HashSet::new(), &HashSet::new(), &filter("rs", &[]), true);
        let paths: Vec<&str> = order.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["s.rs", "a.rs", "c.rs"]);
    }

    #[test]
    fn a_filter_keeps_the_folder_chain_of_the_files_it_shows() {
        let files = vec!["app/src/a.rs".to_string(), "app/tests/b.md".to_string()];
        let kept = filtered_files(&files, FileDisposition::Unstaged, &ChangeKinds::default(), &filter("rs", &[]));
        assert_eq!(kept.as_ref(), ["app/src/a.rs".to_string()]);
        let rows = change_rows(&kept, FileDisposition::Unstaged, true, &HashSet::new());
        assert!(matches!(&rows[0], ChangeRow::Directory { name, files: 1, .. } if name == "app/src"));
    }

    #[test]
    fn parent_prefix_names_the_folder_a_path_sits_in() {
        assert_eq!(parent_prefix("src/ui/a.rs").as_deref(), Some("src/ui"));
        assert_eq!(parent_prefix("src/ui").as_deref(), Some("src"));
        assert_eq!(parent_prefix("a.rs"), None);
        assert_eq!(parent_prefix(r"src\a.rs").as_deref(), Some("src"));
    }

    #[test]
    fn step_file_holds_at_both_ends() {
        let file = |path: &str| MarkedFile { path: path.into(), place: FileDisposition::Unstaged };
        let order = [file("a"), file("b")];
        assert_eq!(step_file(&order, Some(&file("a")), 1), Some(file("b")));
        assert_eq!(step_file(&order, Some(&file("b")), 1), Some(file("b")));
        assert_eq!(step_file(&order, Some(&file("a")), -1), Some(file("a")));
        assert_eq!(step_file(&order, Some(&file("hidden")), 1), Some(file("a")));
        assert_eq!(step_file(&[], None, 1), None);
    }
}

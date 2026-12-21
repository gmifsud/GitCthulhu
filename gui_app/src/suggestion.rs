//! What ✦ (Suggest commit message) describes, and the capped request it sends the provider.
//!
//! ✦ describes what Commit will commit: the staged files; when amending, the last commit's
//! changes as well; with nothing staged, every change, as a draft to start from.

use core_domain::{ChangeKind, Commit, FileDisposition, LineCounts, RepoStatus};

/// Characters of diff text sent in all.
pub(crate) const DIFF_LIMIT: usize = 12_000;
/// Characters of diff text sent for any one file, so one large file cannot crowd out the rest.
pub(crate) const FILE_DIFF_LIMIT: usize = 3_000;
/// Files listed by name; past this the request carries only how many more there are.
pub(crate) const FILE_LIST_LIMIT: usize = 200;
/// Recent subjects sent so the suggestion can follow the repository's style.
pub(crate) const RECENT_SUBJECTS: usize = 15;

/// One file the suggestion describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionFile {
    pub path: String,
    pub kind: ChangeKind,
    /// `(added, removed)`; `None` when there is no count (binary, too large, or not loaded).
    pub lines: Option<(u32, u32)>,
    /// git reported the file as binary.
    pub binary: bool,
}

/// Everything ✦ sends the provider, which alone decides how to word the prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionRequest {
    /// The files described, in order, up to [`FILE_LIST_LIMIT`]; complete whatever the diff cap cuts.
    pub files: Vec<SuggestionFile>,
    /// Files past [`FILE_LIST_LIMIT`], counted but not named.
    pub more_files: usize,
    /// Each file's diff, capped per file and in all, with a marker wherever text was cut.
    pub diff: String,
    /// The newest commits' subjects, newest first.
    pub recent_subjects: Vec<String>,
    /// The checked-out branch; `None` when `HEAD` is detached.
    pub branch: Option<String>,
    /// The message replaces the last commit's.
    pub amending: bool,
}

/// A working-tree file in scope, with where it is listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScopedFile {
    pub path: String,
    pub place: FileDisposition,
    pub kind: ChangeKind,
    /// The line counts already loaded for the file: used when its patch is not read.
    pub lines: Option<(u32, u32)>,
}

/// The files ✦ describes, plus the commit being amended, whose changes come first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Scope {
    pub files: Vec<ScopedFile>,
    pub amend_head: Option<String>,
}

impl Scope {
    /// Nothing to describe: no files and no commit being amended.
    pub(crate) fn is_empty(&self) -> bool {
        self.files.is_empty() && self.amend_head.is_none()
    }
}

/// What Commit would commit, as files: the staged ones, or with nothing staged and no amend,
/// the unstaged and untracked ones.
pub(crate) fn suggestion_scope(status: Option<&RepoStatus>, counts: &LineCounts, amending: Option<&str>) -> Scope {
    let amend_head = amending.map(str::to_string);
    let Some(status) = status else {
        return Scope { files: Vec::new(), amend_head };
    };
    let scoped = |paths: &[String], place: FileDisposition| {
        paths
            .iter()
            .map(move |path| ScopedFile {
                path: path.clone(),
                place,
                kind: status.kinds.of(place, path),
                lines: counts.of(place, path),
            })
            .collect::<Vec<_>>()
    };
    let files = if !status.staged_files.is_empty() || amend_head.is_some() {
        scoped(&status.staged_files, FileDisposition::Staged)
    } else {
        let mut files = scoped(&status.unstaged_files, FileDisposition::Unstaged);
        files.extend(scoped(&status.untracked_files, FileDisposition::Untracked));
        files
    };
    Scope { files, amend_head }
}

/// Whether [`suggestion_scope`] would find anything, without building it: the view asks on
/// every rebuild, so this must not grow with the repository (ADR 0007).
pub(crate) fn has_something_to_suggest(status: Option<&RepoStatus>, amending: Option<&str>) -> bool {
    amending.is_some()
        || status.is_some_and(|status| {
            !status.staged_files.is_empty() || !status.unstaged_files.is_empty() || !status.untracked_files.is_empty()
        })
}

/// The first line of the newest commits' messages, blank ones skipped.
pub(crate) fn recent_subjects(commits: &[Commit]) -> Vec<String> {
    commits
        .iter()
        .filter_map(|commit| commit.message.lines().next().map(str::trim))
        .filter(|subject| !subject.is_empty())
        .take(RECENT_SUBJECTS)
        .map(str::to_string)
        .collect()
}

/// The request from each file and its diff text, in order, with the caps applied. A file whose
/// patch was not read (`None`: past the budget) is listed and counted as not shown.
pub(crate) fn assemble(
    entries: Vec<(SuggestionFile, Option<String>)>,
    recent_subjects: Vec<String>,
    branch: Option<String>,
    amending: bool,
) -> SuggestionRequest {
    let more_files = entries.len().saturating_sub(FILE_LIST_LIMIT);
    let mut files = Vec::with_capacity(entries.len().min(FILE_LIST_LIMIT));
    let mut diff = String::new();
    let mut used = 0;
    let mut not_shown = 0;
    for (file, text) in entries.into_iter().take(FILE_LIST_LIMIT) {
        let Some(text) = text else {
            not_shown += 1;
            files.push(file);
            continue;
        };
        if !text.is_empty() {
            let room = FILE_DIFF_LIMIT.min(DIFF_LIMIT - used);
            if room == 0 {
                not_shown += 1;
            } else {
                let (piece, cut) = match prefix_chars(&text, room) {
                    Some(prefix) => (prefix, true),
                    None => (text.as_str(), false),
                };
                used += piece.chars().count();
                diff.push_str(piece);
                if !piece.ends_with('\n') {
                    diff.push('\n');
                }
                if cut {
                    diff.push_str(&format!("[diff of {} cut]\n", file.path));
                }
            }
        }
        files.push(file);
    }
    if not_shown > 0 {
        diff.push_str(&format!("[{not_shown} more files not shown; see the file list]\n"));
    }
    SuggestionRequest { files, more_files, diff, recent_subjects, branch, amending }
}

/// The first `max` characters of `text`, or `None` when it is no longer than that. Cuts on a
/// character boundary, never inside one.
fn prefix_chars(text: &str, max: usize) -> Option<&str> {
    text.char_indices().nth(max).map(|(at, _)| &text[..at])
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::{ChangeKind, ChangeKinds, Commit, FileDisposition, LineCounts, RepoStatus};

    fn status(staged: &[&str], unstaged: &[&str], untracked: &[&str]) -> RepoStatus {
        let list = |paths: &[&str]| paths.iter().map(|path| path.to_string()).collect();
        RepoStatus {
            staged_files: list(staged),
            unstaged_files: list(unstaged),
            untracked_files: list(untracked),
            tracking: None,
            head_commit_id: Some("abc".into()),
            kinds: ChangeKinds::default(),
            operation: None,
            conflicted_files: vec![],
            rebase: None,
        }
    }

    fn file(path: &str) -> SuggestionFile {
        SuggestionFile { path: path.into(), kind: ChangeKind::Modified, lines: Some((1, 1)), binary: false }
    }

    #[test]
    fn staged_files_are_the_scope_when_any_are_staged() {
        let scope = suggestion_scope(Some(&status(&["a.rs"], &["b.rs"], &[])), &LineCounts::default(), None);
        assert_eq!(
            scope.files,
            vec![ScopedFile { path: "a.rs".into(), place: FileDisposition::Staged, kind: ChangeKind::Modified, lines: None }]
        );
        assert_eq!(scope.amend_head, None);
    }

    #[test]
    fn amending_adds_the_last_commit_to_the_staged_files() {
        let scope = suggestion_scope(Some(&status(&["a.rs"], &["b.rs"], &[])), &LineCounts::default(), Some("abc"));
        assert_eq!(scope.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["a.rs"]);
        assert_eq!(scope.amend_head.as_deref(), Some("abc"));

        let nothing_staged = suggestion_scope(Some(&status(&[], &["b.rs"], &[])), &LineCounts::default(), Some("abc"));
        assert!(nothing_staged.files.is_empty());
        assert!(!nothing_staged.is_empty());
    }

    #[test]
    fn nothing_staged_falls_back_to_unstaged_and_untracked() {
        let mut changes = status(&[], &["b.rs"], &["n.txt"]);
        changes.kinds.unstaged.insert("b.rs".into(), ChangeKind::Modified);
        let scope = suggestion_scope(Some(&changes), &LineCounts::default(), None);
        let seen: Vec<_> = scope.files.iter().map(|f| (f.path.as_str(), f.place, f.kind)).collect();
        assert_eq!(
            seen,
            vec![
                ("b.rs", FileDisposition::Unstaged, ChangeKind::Modified),
                ("n.txt", FileDisposition::Untracked, ChangeKind::Untracked),
            ]
        );
    }

    #[test]
    fn no_status_or_no_changes_is_an_empty_scope() {
        assert!(suggestion_scope(None, &LineCounts::default(), None).is_empty());
        assert!(suggestion_scope(Some(&status(&[], &[], &[])), &LineCounts::default(), None).is_empty());
    }

    #[test]
    fn recent_subjects_are_first_lines_newest_first_and_at_most_fifteen() {
        let commits: Vec<Commit> = (0..20)
            .map(|n| Commit {
                id: format!("{n}"),
                parent_ids: vec![],
                author: "Ada".into(),
                message: match n {
                    0 => "Fix x\n\nbody".to_string(),
                    1 => "   ".to_string(),
                    _ => format!("Change {n}"),
                },
                timestamp: 0,
            })
            .collect();
        let subjects = recent_subjects(&commits);
        assert_eq!(subjects.len(), 15);
        assert_eq!(subjects[0], "Fix x");
        assert_eq!(subjects[1], "Change 2");
        assert!(subjects.iter().all(|subject| !subject.trim().is_empty()));
    }

    #[test]
    fn assemble_caps_each_file_and_the_whole() {
        let entries = ["a.rs", "b.rs", "c.rs"].map(|path| (file(path), Some("x".repeat(5_000)))).to_vec();
        let request = assemble(entries, vec![], None, false);
        for path in ["a.rs", "b.rs", "c.rs"] {
            assert!(request.diff.contains(&format!("[diff of {path} cut]")), "{path} is marked as cut");
        }
        let longest_run = request.diff.split('\n').map(|line| line.chars().count()).max().unwrap();
        assert!(longest_run <= FILE_DIFF_LIMIT);
        assert!(request.diff.chars().count() <= DIFF_LIMIT + 200);
        assert_eq!(request.files.len(), 3);
    }

    #[test]
    fn files_past_the_total_keep_their_entry_but_lose_their_diff() {
        let entries = (0..6).map(|n| (file(&format!("f{n}.rs")), Some("y".repeat(2_900)))).collect();
        let request = assemble(entries, vec![], None, false);
        assert_eq!(request.files.len(), 6);
        assert!(request.diff.chars().count() <= DIFF_LIMIT + 200);
        assert!(request.diff.contains("more files not shown; see the file list]"));
    }

    #[test]
    fn a_cut_inside_a_multi_byte_character_does_not_split_it() {
        let request = assemble(vec![(file("arrows.rs"), Some("→".repeat(3_001)))], vec![], None, false);
        let body: String = request.diff.lines().filter(|line| line.starts_with('→')).collect();
        assert!(body.chars().all(|ch| ch == '→'));
        assert_eq!(body.chars().count(), FILE_DIFF_LIMIT);
    }

    #[test]
    fn a_long_file_list_ends_with_a_count() {
        let entries = (0..250).map(|n| (file(&format!("f{n}.rs")), Some(String::new()))).collect();
        let request = assemble(entries, vec![], None, false);
        assert_eq!(request.files.len(), FILE_LIST_LIMIT);
        assert_eq!(request.more_files, 50);
    }

    #[test]
    fn a_binary_file_is_listed_without_counts() {
        let binary = SuggestionFile { path: "logo.png".into(), kind: ChangeKind::Added, lines: None, binary: true };
        let request = assemble(vec![(binary, Some("binary file\n".into()))], vec![], None, false);
        assert_eq!(request.files[0].lines, None);
    }

    #[test]
    fn the_context_is_carried_through() {
        let request = assemble(vec![(file("a.rs"), Some("+a\n".into()))], vec!["Fix x".into()], Some("main".into()), true);
        assert_eq!(request.recent_subjects, vec!["Fix x".to_string()]);
        assert_eq!(request.branch.as_deref(), Some("main"));
        assert!(request.amending);
        assert!(request.diff.contains("+a"));
    }

    #[test]
    fn scoped_files_carry_their_loaded_counts() {
        let mut counts = LineCounts::default();
        counts.staged.insert("a.rs".into(), Some((4, 2)));
        let scope = suggestion_scope(Some(&status(&["a.rs"], &[], &[])), &counts, None);
        assert_eq!(scope.files[0].lines, Some((4, 2)));
    }

    #[test]
    fn the_cheap_check_agrees_with_the_scope() {
        let none = LineCounts::default();
        let cases = [
            (None, None),
            (Some(status(&[], &[], &[])), None),
            (Some(status(&[], &[], &[])), Some("abc")),
            (Some(status(&["a.rs"], &[], &[])), None),
            (Some(status(&[], &["b.rs"], &[])), None),
            (Some(status(&[], &[], &["n.txt"])), None),
        ];
        for (changes, amending) in cases {
            assert_eq!(
                has_something_to_suggest(changes.as_ref(), amending),
                !suggestion_scope(changes.as_ref(), &none, amending).is_empty(),
                "{changes:?} amending {amending:?}"
            );
        }
    }

    #[test]
    fn an_unread_file_is_listed_and_counted_as_not_shown() {
        let request = assemble(vec![(file("a.rs"), Some("+a\n".into())), (file("b.rs"), None)], vec![], None, false);
        assert_eq!(request.files.len(), 2);
        assert!(request.diff.contains("[1 more files not shown; see the file list]"), "{}", request.diff);
    }
}

//! Several commits selected in the history, on real repositories: the span that is read for
//! them, and what the Outgoing window's rules then make of it.

use core_domain::{outgoing_comparison, outgoing_files, CommitSpan, DiffTexts, FileStatus, OutgoingComparison, OutgoingReads, OutgoingSide, WindowFile, SPAN_LIMIT};

use super::*;

fn side(revision: &str, path: &str) -> Option<OutgoingSide> {
    Some(OutgoingSide { revision: revision.to_string(), path: path.to_string() })
}

fn subjects(span: &CommitSpan) -> Vec<&str> {
    span.commits.iter().map(|commit| commit.summary.as_str()).collect()
}

/// The id of the commit with this subject, read from the repository and not from the span.
fn id_of(dir: &std::path::Path, subject: &str) -> String {
    let output = fixture_git(dir, &["log", "--all", "--format=%H %s"]).output().expect("run git");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let found = text.lines().find_map(|line| line.split_once(' ').filter(|(_, rest)| *rest == subject).map(|(id, _)| id.to_string()));
    found.unwrap_or_else(|| panic!("no commit called {subject}"))
}

fn file(path: &str, status: FileStatus, old_path: Option<&str>) -> WindowFile {
    WindowFile { path: path.to_string(), status, old_path: old_path.map(str::to_string) }
}

/// Eight lines, so that changes to the first and the last are separate hunks and merge cleanly.
fn eight_lines(first: &str, last: &str) -> String {
    format!("{first}\ntwo\nthree\nfour\nfive\nsix\nseven\n{last}\n")
}

/// `first` to `fourth` in a line: `a.txt` is changed by all but `third`, which adds `b.txt`.
fn line_of_four() -> TestRepo {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "one\n", "first");
    commit_file(&dir, "a.txt", "one\ntwo\n", "second");
    commit_file(&dir, "b.txt", "b\n", "third");
    commit_file(&dir, "a.txt", "one\ntwo\nfour\n", "fourth");
    repo
}

/// A line of `count` commits made in one go, each rewriting `a.txt`; their ids, oldest first.
/// `git fast-import` writes them without a checkout, which is what makes a thousand quick.
fn long_line(count: usize) -> (TestRepo, Vec<String>) {
    use std::io::Write;
    let repo = TestRepo::new();
    let mut stream = String::new();
    for number in 1..=count {
        let message = format!("commit {number}");
        let content = format!("{number}\n");
        stream.push_str(&format!("commit refs/heads/main\nmark :{number}\ncommitter Test Author <author@example.com> {} +0000\n", 1_700_000_000 + number));
        stream.push_str(&format!("data {}\n{message}\n", message.len()));
        if number > 1 {
            stream.push_str(&format!("from :{}\n", number - 1));
        }
        stream.push_str(&format!("M 100644 inline a.txt\ndata {}\n{content}\n", content.len()));
    }
    let mut import = fixture_git(repo.workdir(), &["fast-import", "--quiet"]).stdin(std::process::Stdio::piped()).spawn().expect("start git");
    import.stdin.take().expect("piped").write_all(stream.as_bytes()).expect("write the commits");
    assert!(import.wait().expect("git ends").success(), "fast-import failed");

    let listed = fixture_git(repo.workdir(), &["rev-list", "--reverse", "refs/heads/main"]).output().expect("run git");
    let ids: Vec<String> = String::from_utf8_lossy(&listed.stdout).lines().map(str::to_string).collect();
    assert_eq!(ids.len(), count);
    (repo, ids)
}

#[test]
fn neighbours_are_the_whole_span() {
    let repo = line_of_four();
    let dir = repo.workdir();
    let (first, second, third) = (id_of(dir, "first"), id_of(dir, "second"), id_of(dir, "third"));
    let selected = vec![second.clone(), third.clone()];

    let span = repo.adapter().commit_span(&selected).expect("read");

    assert!(span.complete);
    assert_eq!(subjects(&span), vec!["third", "second"], "newest first, and nothing older or newer than the selection");
    assert_eq!(span.commits[1].parent_ids, vec![first.clone()], "a parent may lie outside the span");
    assert_eq!(outgoing_files(&span.commits, &selected), vec![file("a.txt", FileStatus::Modified, None), file("b.txt", FileStatus::Added, None)]);
    assert_eq!(
        outgoing_comparison(&span.commits, &selected, "a.txt"),
        Some(OutgoingComparison { left: side(&first, "a.txt"), right: side(&second, "a.txt"), unselected_included: Vec::new(), selected_left_out: Vec::new() })
    );
}

#[test]
fn the_order_the_ids_are_given_in_does_not_matter() {
    let repo = line_of_four();
    let dir = repo.workdir();
    let (second, fourth) = (id_of(dir, "second"), id_of(dir, "fourth"));

    let newest_first = repo.adapter().commit_span(&[fourth.clone(), second.clone()]).expect("read");
    let oldest_first = repo.adapter().commit_span(&[second.clone(), fourth, second]).expect("read");

    assert_eq!(subjects(&newest_first), vec!["fourth", "third", "second"]);
    assert_eq!(newest_first, oldest_first, "and an id given twice counts once");
}

#[test]
fn a_gap_names_the_unselected_commit_that_changed_the_same_file() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "one\n", "first");
    commit_file(&dir, "a.txt", "one\ntwo\n", "second");
    commit_file(&dir, "a.txt", "one\ntwo\nthree\n", "third");
    commit_file(&dir, "b.txt", "b\n", "aside");
    commit_file(&dir, "a.txt", "one\ntwo\nthree\nfour\n", "fourth");
    let id = |subject: &str| id_of(&dir, subject);
    let selected = vec![id("fourth"), id("second")];
    let adapter = repo.adapter();

    let span = adapter.commit_span(&selected).expect("read");

    assert!(span.complete);
    assert_eq!(subjects(&span), vec!["fourth", "aside", "third", "second"]);
    let comparison = outgoing_comparison(&span.commits, &selected, "a.txt").expect("changed");
    assert_eq!(comparison.unselected_included, vec![id("third")], "its change is inside the diff; `aside` changed another file");
    assert!(comparison.selected_left_out.is_empty());
    assert_eq!((&comparison.left, &comparison.right), (&side(&id("first"), "a.txt"), &side(&id("fourth"), "a.txt")));
    assert_eq!(outgoing_files(&span.commits, &selected), vec![file("a.txt", FileStatus::Modified, None)], "`b.txt` is no selected commit's");

    // The texts come from the read the Outgoing window uses, and hold the unselected change.
    let diff = adapter.outgoing_diff(comparison.left.as_ref(), comparison.right.as_ref()).expect("read");
    assert_eq!(diff.texts, DiffTexts::Text { left: Some("one\n".to_string()), right: Some("one\ntwo\nthree\nfour\n".to_string()) });
    assert_eq!(diff.hunks.len(), 1);
}

#[test]
fn a_rename_inside_the_selection_is_followed() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    let text = |last: &str| (0..40).map(|line| format!("line {line}\n")).collect::<String>() + last;
    commit_file(&dir, "old.txt", &text("first\n"), "first");
    git_in(&dir, &["mv", "old.txt", "new.txt"]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "renamed"]);
    commit_file(&dir, "new.txt", &text("edited\n"), "edited");
    let id = |subject: &str| id_of(&dir, subject);
    let selected = vec![id("renamed"), id("edited")];

    let span = repo.adapter().commit_span(&selected).expect("read");

    assert_eq!(subjects(&span), vec!["edited", "renamed"]);
    let renamed = &span.commits[1].files[0];
    assert_eq!((renamed.status, renamed.path.as_str(), renamed.old_path.as_deref()), (FileStatus::Renamed, "new.txt", Some("old.txt")));
    assert_eq!(outgoing_files(&span.commits, &selected), vec![file("new.txt", FileStatus::Renamed, Some("old.txt"))]);
    let comparison = outgoing_comparison(&span.commits, &selected, "new.txt").expect("changed");
    assert_eq!((comparison.left, comparison.right), (side(&id("first"), "old.txt"), side(&id("edited"), "new.txt")));
}

/// `first`, then `on side` and `on main` each change another end of `a.txt`, then `main`
/// merges `side`, then `after` changes the file once more.
fn merged_repo() -> TestRepo {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", &eight_lines("one", "eight"), "first");
    git_in(&dir, &["checkout", "-q", "-b", "side"]);
    commit_file(&dir, "a.txt", &eight_lines("one", "EIGHT"), "on side");
    git_in(&dir, &["checkout", "-q", "main"]);
    commit_file(&dir, "a.txt", &eight_lines("ONE", "eight"), "on main");
    git_in(&dir, &["-c", "commit.gpgsign=false", "merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    commit_file(&dir, "a.txt", &eight_lines("ONE", "EIGHT!"), "after");
    repo
}

#[test]
fn a_merge_selected_alone_is_its_change_against_its_first_parent() {
    let repo = merged_repo();
    let dir = repo.workdir();
    let (merge, on_main) = (id_of(dir, "merge side"), id_of(dir, "on main"));
    let selected = vec![merge.clone()];

    let span = repo.adapter().commit_span(&selected).expect("read");

    assert!(span.complete);
    assert_eq!(subjects(&span), vec!["merge side"], "not the commits it merged in");
    assert_eq!(span.commits[0].parent_ids, vec![on_main.clone(), id_of(dir, "on side")], "first parent first");
    assert_eq!(outgoing_files(&span.commits, &selected), vec![file("a.txt", FileStatus::Modified, None)], "what the merge brought to main");
    let comparison = outgoing_comparison(&span.commits, &selected, "a.txt").expect("changed");
    assert_eq!((comparison.left, comparison.right), (side(&on_main, "a.txt"), side(&merge, "a.txt")));
}

#[test]
fn a_selected_commit_on_the_merged_in_line_is_named_as_left_out() {
    let repo = merged_repo();
    let dir = repo.workdir();
    let (on_side, on_main, first) = (id_of(dir, "on side"), id_of(dir, "on main"), id_of(dir, "first"));
    let selected = vec![on_side.clone(), on_main.clone()];

    let span = repo.adapter().commit_span(&selected).expect("read");

    assert!(span.complete);
    let mut listed = subjects(&span);
    listed.sort_unstable();
    assert_eq!(listed, vec!["on main", "on side"], "neither is under the other: nothing lies between them");
    let comparison = outgoing_comparison(&span.commits, &selected, "a.txt").expect("changed");
    // Whichever of the two git lists first is the right side; the other is on another line.
    let (shown, other) = if span.commits[0].id == on_side { (on_side, on_main) } else { (on_main, on_side) };
    assert_eq!((comparison.left, comparison.right), (side(&first, "a.txt"), side(&shown, "a.txt")));
    assert_eq!(comparison.selected_left_out, vec![other]);
    assert!(comparison.unselected_included.is_empty());
}

#[test]
fn a_selection_across_a_merge_stops_at_its_oldest_commit() {
    let repo = merged_repo();
    let dir = repo.workdir();
    let id = |subject: &str| id_of(dir, subject);
    let selected = vec![id("after"), id("on main")];

    let span = repo.adapter().commit_span(&selected).expect("read");

    assert!(span.complete);
    let listed = subjects(&span);
    assert_eq!((listed[0], listed[1]), ("after", "merge side"));
    assert!(listed.contains(&"on side"), "what the merge brought in is inside the diff: {listed:?}");
    assert!(!listed.contains(&"first"), "history older than the oldest selected commit is not read: {listed:?}");
    let comparison = outgoing_comparison(&span.commits, &selected, "a.txt").expect("changed");
    assert_eq!((&comparison.left, &comparison.right), (&side(&id("first"), "a.txt"), &side(&id("after"), "a.txt")));
    assert!(comparison.unselected_included.contains(&id("merge side")), "{comparison:?}");
    assert!(comparison.selected_left_out.is_empty());
}

#[test]
fn a_merge_and_a_commit_it_merged_in_are_one_line() {
    let repo = merged_repo();
    let dir = repo.workdir();
    let id = |subject: &str| id_of(dir, subject);
    let selected = vec![id("merge side"), id("on side")];

    let span = repo.adapter().commit_span(&selected).expect("read");

    let listed = subjects(&span);
    assert_eq!(listed[0], "merge side");
    assert!(listed.contains(&"on side") && !listed.contains(&"first") && !listed.contains(&"after"), "{listed:?}");
    let comparison = outgoing_comparison(&span.commits, &selected, "a.txt").expect("changed");
    assert_eq!((&comparison.left, &comparison.right), (&side(&id("first"), "a.txt"), &side(&id("merge side"), "a.txt")));
    assert!(comparison.selected_left_out.is_empty(), "the merge holds what it merged in");
}

#[test]
fn the_first_commit_of_a_repository_can_be_selected() {
    let repo = line_of_four();
    let dir = repo.workdir();
    let (first, second) = (id_of(dir, "first"), id_of(dir, "second"));
    let selected = vec![first.clone(), second.clone()];

    let span = repo.adapter().commit_span(&selected).expect("read");

    assert_eq!(subjects(&span), vec!["second", "first"]);
    assert!(span.commits[1].parent_ids.is_empty());
    assert_eq!(outgoing_files(&span.commits, &selected), vec![file("a.txt", FileStatus::Added, None)]);
    let comparison = outgoing_comparison(&span.commits, &selected, "a.txt").expect("changed");
    assert_eq!((comparison.left, comparison.right), (None, side(&second, "a.txt")));
}

#[test]
fn commits_with_no_history_in_common_are_both_read() {
    let repo = line_of_four();
    let dir = repo.workdir().to_path_buf();
    git_in(&dir, &["checkout", "-q", "--orphan", "elsewhere"]);
    // An orphan branch starts with the old branch's files staged: take them out.
    git_in(&dir, &["rm", "-r", "-q", "-f", "."]);
    commit_file(&dir, "c.txt", "c\n", "unrelated");
    let selected = vec![id_of(&dir, "unrelated"), id_of(&dir, "second")];

    let span = repo.adapter().commit_span(&selected).expect("read");

    assert!(span.complete);
    for subject in ["unrelated", "second"] {
        assert!(subjects(&span).contains(&subject), "{:?}", subjects(&span));
    }
    let paths: Vec<String> = outgoing_files(&span.commits, &selected).into_iter().map(|file| file.path).collect();
    assert_eq!(paths, vec!["a.txt", "c.txt"]);
}

#[test]
fn nothing_selected_is_an_empty_span() {
    let repo = line_of_four();

    assert_eq!(repo.adapter().commit_span(&[]), Ok(CommitSpan { commits: Vec::new(), complete: true }));
}

#[test]
fn only_full_commit_ids_are_taken() {
    let repo = line_of_four();
    let adapter = repo.adapter();
    let second = id_of(repo.workdir(), "second");

    for bad in ["main", "HEAD~1", "--all", &second[..12], &format!("{second}^"), &format!("{second}..HEAD"), ""] {
        let refused = adapter.commit_span(&[second.clone(), bad.to_string()]).expect_err("refused");
        assert!(matches!(&refused, DomainError::Unknown(text) if text.contains("invalid commit")), "{bad:?}: {refused:?}");
    }
    let unknown = "0123456789012345678901234567890123456789".to_string();
    assert!(adapter.commit_span(&[second, unknown]).is_err(), "git says there is no such commit");
}

#[test]
fn a_span_over_the_limit_keeps_the_selected_commits_joined() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    for name in ["one", "two", "three", "four", "five", "six"] {
        commit_file(&dir, "a.txt", name, name);
    }
    let id = |subject: &str| id_of(&dir, subject);
    let selected = vec![id("six"), id("two")];
    let adapter = repo.adapter();

    let cut = adapter.commit_span_up_to(&selected, 3).expect("read");

    assert!(!cut.complete);
    assert_eq!(subjects(&cut), vec!["six", "five", "four", "three", "two"], "every commit of the span, so that `two` is known to be under `six`");
    let with_files: Vec<&str> = cut.commits.iter().filter(|commit| !commit.files.is_empty()).map(|commit| commit.summary.as_str()).collect();
    assert_eq!(with_files, vec!["six", "five", "four", "two"], "the first three, and the selected commit after them");
    let comparison = outgoing_comparison(&cut.commits, &selected, "a.txt").expect("changed");
    assert_eq!((&comparison.left, &comparison.right), (&side(&id("one"), "a.txt"), &side(&id("six"), "a.txt")), "the two sides are right all the same");
    assert!(comparison.selected_left_out.is_empty(), "`two` is on the same line as `six`");
    assert_eq!(comparison.unselected_included, vec![id("five"), id("four")], "`three` is past the limit: not all are named");

    let whole = adapter.commit_span_up_to(&selected, 5).expect("read");
    assert!(whole.complete, "exactly the limit is not cut");
    assert_eq!(whole.commits.len(), 5);
    assert!(whole.commits.iter().all(|commit| !commit.files.is_empty()));
}

/// Review focus 3 of the plan: more than a thousand commits between the two selected ones.
#[test]
fn a_span_of_a_thousand_and_one_is_cut_and_holds_both_selected_commits() {
    let (repo, ids) = long_line(SPAN_LIMIT + 1);
    let (oldest, newest) = (ids[0].clone(), ids[SPAN_LIMIT].clone());
    let selected = vec![oldest.clone(), newest.clone()];

    let span = repo.adapter().commit_span(&selected).expect("read");

    assert!(!span.complete);
    assert_eq!(span.commits.len(), SPAN_LIMIT + 1);
    assert_eq!((span.commits[0].id.as_str(), span.commits[SPAN_LIMIT].id.as_str()), (newest.as_str(), oldest.as_str()));
    assert!(span.commits.iter().all(|commit| !commit.files.is_empty()), "the newest thousand, and the oldest because it is selected");
    assert_eq!(outgoing_files(&span.commits, &selected), vec![file("a.txt", FileStatus::Added, None)]);
    let comparison = outgoing_comparison(&span.commits, &selected, "a.txt").expect("changed");
    assert_eq!((&comparison.left, &comparison.right), (&None, &side(&newest, "a.txt")));
    assert!(comparison.selected_left_out.is_empty());
    assert_eq!(comparison.unselected_included.len(), SPAN_LIMIT - 1, "the unselected commits that were read with their files");

    let whole = repo.adapter().commit_span(&[ids[1].clone(), newest]).expect("read");
    assert!(whole.complete, "a thousand is not cut");
    assert_eq!(whole.commits.len(), SPAN_LIMIT);
}

/// More ids than one `git merge-base` is given at a time.
#[test]
fn a_long_selection_is_read_in_one_span() {
    let (repo, ids) = long_line(450);
    let selected: Vec<String> = ids[5..].to_vec();

    let span = repo.adapter().commit_span(&selected).expect("read");

    assert!(span.complete);
    assert_eq!(span.commits.len(), 445, "from the oldest selected commit up, and nothing under it");
    assert_eq!(span.commits.last().map(|commit| commit.id.as_str()), Some(ids[5].as_str()));
    let comparison = outgoing_comparison(&span.commits, &selected, "a.txt").expect("changed");
    assert_eq!((comparison.left, comparison.right), (side(&ids[4], "a.txt"), side(&ids[449], "a.txt")));
}

/// A read of a real, large repository, which is in a folder a temp repository never is: one
/// that may belong to another user, where git and gix read their config differently. Reads
/// only. Run it with
/// GITCTHULHU_BIG_REPO=D:/Repos/Backend cargo test -p git_adapter a_real_repository_gives_a_span -- --ignored --nocapture
#[test]
#[ignore = "needs GITCTHULHU_BIG_REPO"]
fn a_real_repository_gives_a_span() {
    let path = std::env::var("GITCTHULHU_BIG_REPO").expect("set GITCTHULHU_BIG_REPO to a repository");
    let listed = fixture_git(std::path::Path::new(&path), &["rev-list", "--first-parent", "--max-count=40", "HEAD"]).output().expect("run git");
    let ids: Vec<String> = String::from_utf8_lossy(&listed.stdout).lines().map(str::to_string).collect();
    assert!(ids.len() > 30, "too short a history: {}", String::from_utf8_lossy(&listed.stderr));
    let selected = vec![ids[0].clone(), ids[30].clone()];
    let adapter = GitoxideAdapter::discover(&path).expect("open");

    let started = std::time::Instant::now();
    let span = adapter.commit_span(&selected).expect("read");
    let took = started.elapsed();

    for id in &selected {
        assert!(span.commits.iter().any(|commit| &commit.id == id));
    }
    let files = outgoing_files(&span.commits, &selected);
    println!("{} commits, complete: {}, {} files, in {took:?}", span.commits.len(), span.complete, files.len());
    if let Some(file) = files.first() {
        let comparison = outgoing_comparison(&span.commits, &selected, &file.path).expect("changed");
        let diff = adapter.outgoing_diff(comparison.left.as_ref(), comparison.right.as_ref()).expect("read");
        println!("{}: {} hunks, {} unselected inside, {} left out", file.path, diff.hunks.len(), comparison.unselected_included.len(), comparison.selected_left_out.len());
    }
}

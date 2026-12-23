//! The commits that changed one file, read by git itself.

use core_domain::FileCommit;

use super::*;

fn repo() -> TestRepo {
    let repo = TestRepo::new();
    git_in(repo.workdir(), &["config", "core.autocrlf", "false"]);
    repo
}

fn commit(repo: &TestRepo, message: &str) {
    git_in(repo.workdir(), &["add", "-A"]);
    git_in(repo.workdir(), &["commit", "-qm", message]);
}

fn write(repo: &TestRepo, path: &str, text: &str, message: &str) {
    repo.write_file(path, text);
    commit(repo, message);
}

fn history(repo: &TestRepo, path: &str, from: Option<&str>) -> Vec<FileCommit> {
    repo.adapter().file_history(path, from).expect("opens").next_page(100).expect("reads")
}

fn subjects(rows: &[FileCommit]) -> Vec<&str> {
    rows.iter().map(|row| row.commit.message.as_str()).collect()
}

/// Forty lines, so a changed one leaves a rename easy to see.
fn long_text(last: &str) -> String {
    (0..40).map(|line| format!("line {line}\n")).collect::<String>() + last
}

#[test]
fn only_the_commits_that_changed_the_file_newest_first() {
    let repo = repo();
    write(&repo, "a.txt", "one\n", "first");
    write(&repo, "b.txt", "other\n", "elsewhere");
    write(&repo, "a.txt", "two\n", "second");

    let rows = history(&repo, "a.txt", None);

    assert_eq!(subjects(&rows), ["second", "first"]);
    assert_eq!(rows[0].commit.id, head_id_text(repo.workdir()));
    assert_eq!(rows[0].path, "a.txt");
    assert_eq!(rows[0].renamed_from, None);
    // The same facts the history pane has for the commit.
    let logged = repo.adapter().log(None).expect("log");
    assert_eq!(rows[0].commit, logged[0]);
    assert_eq!(rows[1].commit, *logged.last().expect("the first commit"));
}

#[test]
fn a_rename_is_followed_and_each_row_has_the_name_of_its_time() {
    let repo = repo();
    write(&repo, "old name.txt", &long_text("one\n"), "made");
    git_in(repo.workdir(), &["mv", "old name.txt", "new.txt"]);
    write(&repo, "new.txt", &long_text("two\n"), "renamed and changed");
    write(&repo, "new.txt", &long_text("three\n"), "changed");

    let rows = history(&repo, "new.txt", None);

    assert_eq!(subjects(&rows), ["changed", "renamed and changed", "made"]);
    let names: Vec<_> = rows.iter().map(|row| (row.path.as_str(), row.renamed_from.as_deref())).collect();
    assert_eq!(names, [("new.txt", None), ("new.txt", Some("old name.txt")), ("old name.txt", None)]);
    // Every row's diff is found under the name the row gives.
    for row in &rows {
        let patches = repo.adapter().commit_patch(&row.commit.id).expect("patch");
        assert!(patches.iter().any(|patch| patch.path == row.path), "{row:?}");
    }
}

#[test]
fn it_starts_at_the_commit_asked_for() {
    let repo = repo();
    write(&repo, "a.txt", "one\n", "first");
    write(&repo, "a.txt", "two\n", "second");
    let second = head_id_text(repo.workdir());
    write(&repo, "a.txt", "three\n", "third");

    assert_eq!(subjects(&history(&repo, "a.txt", Some(&second))), ["second", "first"]);
}

#[test]
fn a_deleted_file_still_has_its_history() {
    let repo = repo();
    write(&repo, "a.txt", "one\n", "made");
    std::fs::remove_file(repo.workdir().join("a.txt")).expect("removed");
    commit(&repo, "deleted");
    write(&repo, "b.txt", "other\n", "later");

    assert_eq!(subjects(&history(&repo, "a.txt", None)), ["deleted", "made"]);
}

#[test]
fn a_name_is_never_a_pattern_and_odd_names_arrive_whole() {
    let repo = repo();
    write(&repo, "[ab] \u{e9}.txt", "one\n", "brackets");
    write(&repo, "a \u{e9}.txt", "one\n", "what the pattern would match");

    let rows = history(&repo, "[ab] \u{e9}.txt", None);

    assert_eq!(subjects(&rows), ["brackets"]);
    assert_eq!(rows[0].path, "[ab] \u{e9}.txt");
}

#[test]
fn merges_are_left_out_and_both_sides_are_in() {
    let repo = repo();
    write(&repo, "a.txt", &long_text("end\n"), "base");
    git_in(repo.workdir(), &["checkout", "-qb", "side"]);
    write(&repo, "a.txt", &format!("top\n{}", long_text("end\n")), "on the side");
    git_in(repo.workdir(), &["checkout", "-q", "-"]);
    write(&repo, "a.txt", &long_text("other end\n"), "on the main line");
    git_in(repo.workdir(), &["merge", "-q", "--no-edit", "side"]);

    let rows = history(&repo, "a.txt", None);

    let mut found = subjects(&rows);
    found.sort_unstable();
    assert_eq!(found, ["base", "on the main line", "on the side"]);
}

#[test]
fn pages_go_on_where_the_last_ended_and_then_are_empty() {
    let repo = repo();
    for number in 1..=5 {
        write(&repo, "a.txt", &format!("{number}\n"), &format!("change {number}"));
    }
    let mut cursor = repo.adapter().file_history("a.txt", None).expect("opens");

    assert_eq!(subjects(&cursor.next_page(2).expect("page")), ["change 5", "change 4"]);
    assert_eq!(subjects(&cursor.next_page(2).expect("page")), ["change 3", "change 2"]);
    assert_eq!(subjects(&cursor.next_page(2).expect("page")), ["change 1"]);
    assert!(cursor.next_page(2).expect("page").is_empty());
}

#[test]
fn a_file_no_commit_has_is_an_empty_history() {
    let repo = repo();
    assert!(history(&repo, "a.txt", None).is_empty(), "before the first commit");
    write(&repo, "a.txt", "one\n", "first");
    repo.write_file("new.txt", "new\n");
    assert!(history(&repo, "new.txt", None).is_empty(), "never committed");
}

#[test]
fn what_is_not_a_commit_or_a_path_is_refused_and_an_unknown_commit_is_an_error() {
    let repo = repo();
    write(&repo, "a.txt", "one\n", "first");
    let adapter = repo.adapter();
    assert!(adapter.file_history("a.txt", Some("--all")).is_err());
    assert!(adapter.file_history("../a.txt", None).is_err());
    let unknown = "1234567890123456789012345678901234567890";
    let read = adapter.file_history("a.txt", Some(unknown)).and_then(|mut cursor| cursor.next_page(10));
    assert!(read.is_err(), "{read:?}");
}

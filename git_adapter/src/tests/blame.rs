//! Who wrote each line of a file, read by git itself.

use core_domain::{Blame, FileVersion};

use super::operations::git_text;
use super::*;

fn repo() -> TestRepo {
    let repo = TestRepo::new();
    git_in(repo.workdir(), &["config", "core.autocrlf", "false"]);
    repo
}

fn write(repo: &TestRepo, path: &str, text: &str, message: &str) -> String {
    repo.write_file(path, text);
    git_in(repo.workdir(), &["add", "-A"]);
    git_in(repo.workdir(), &["commit", "-qm", message]);
    head_id_text(repo.workdir())
}

fn blame(repo: &TestRepo, path: &str, at: Option<&str>) -> Blame {
    repo.adapter().blame(path, at).expect("blames")
}

/// Each line's text and the subject of its commit, "-" when it is not committed.
fn lines(blame: &Blame) -> Vec<(&str, &str)> {
    blame
        .lines
        .iter()
        .map(|line| (line.text.as_str(), line.commit.map_or("-", |at| blame.commits[at].subject.as_str())))
        .collect()
}

fn refusal(repo: &TestRepo, path: &str, at: Option<&str>) -> String {
    match repo.adapter().blame(path, at) {
        Err(DomainError::Unknown(why)) => why,
        other => panic!("{path}: {other:?}"),
    }
}

#[test]
fn each_line_names_the_commit_that_last_changed_it() {
    let repo = repo();
    write(&repo, "a.txt", "one\ntwo\n", "first");
    let second = write(&repo, "a.txt", "one\nTWO\nthree\n", "second");

    let blame = blame(&repo, "a.txt", None);

    assert_eq!(lines(&blame), [("one", "first"), ("TWO", "second"), ("three", "second")]);
    let logged = repo.adapter().log(None).expect("log");
    let commit = blame.commits.iter().find(|commit| commit.subject == "second").expect("listed");
    assert_eq!((&commit.id, &commit.author, commit.timestamp), (&second, &logged[0].author, logged[0].timestamp));
}

#[test]
fn lines_changed_on_disk_are_not_committed_yet() {
    let repo = repo();
    let first = write(&repo, "a.txt", "one\ntwo\n", "first");
    repo.write_file("a.txt", "one\nmine\ntwo\n");

    assert_eq!(lines(&blame(&repo, "a.txt", None)), [("one", "first"), ("mine", "-"), ("two", "first")]);
    // Staged is not committed either.
    git_in(repo.workdir(), &["add", "a.txt"]);
    assert_eq!(lines(&blame(&repo, "a.txt", None))[1], ("mine", "-"));
    // The commit's own version has none of it.
    assert_eq!(lines(&blame(&repo, "a.txt", Some(&first))), [("one", "first"), ("two", "first")]);
}

#[test]
fn the_version_before_a_commit_can_be_blamed_through_a_rename() {
    let repo = repo();
    let old = "a \"b\" é [x].txt";
    // A quote cannot be in a file's name on Windows.
    let old = if cfg!(windows) { "a b é [x].txt" } else { old };
    let body: String = (0..20).map(|line| format!("line {line}\n")).collect();
    let made = write(&repo, old, &body, "made");
    git_in(repo.workdir(), &["mv", old, "new.txt"]);
    write(&repo, "new.txt", &body.replace("line 3\n", "LINE 3\n"), "renamed");

    let now = blame(&repo, "new.txt", None);

    assert_eq!(lines(&now)[3], ("LINE 3", "renamed"));
    assert_eq!(lines(&now)[4], ("line 4", "made"));
    let commit = |subject: &str| now.commits.iter().find(|commit| commit.subject == subject).expect("listed");
    let before = FileVersion { commit: made.clone(), path: old.to_string() };
    assert_eq!(commit("renamed").before, Some(before));
    assert_eq!(commit("made").before, None, "it made the file");
    assert_eq!((commit("renamed").path.as_str(), commit("made").path.as_str()), ("new.txt", old));
    assert_eq!(lines(&blame(&repo, old, Some(&made)))[3], ("line 3", "made"));
}

#[test]
fn line_ends_and_a_missing_last_one_are_not_part_of_the_text() {
    let repo = repo();
    write(&repo, "a.txt", "one\r\n\r\n\ttwo", "first");
    assert_eq!(lines(&blame(&repo, "a.txt", None)), [("one", "first"), ("", "first"), ("\ttwo", "first")]);

    write(&repo, "empty.txt", "", "empty");
    assert_eq!(blame(&repo, "empty.txt", None), Blame::default());
}

#[test]
fn a_file_with_no_lines_to_show_is_refused_with_the_reason() {
    let repo = repo();
    write(&repo, "a.txt", "one\n", "first");
    std::fs::write(repo.workdir().join("pic.bin"), b"a\0b").unwrap();
    std::fs::write(repo.workdir().join("big.txt"), vec![b'x'; 4 * 1024 * 1024 + 1]).unwrap();
    git_in(repo.workdir(), &["add", "-A"]);
    git_in(repo.workdir(), &["commit", "-qm", "more"]);
    let head = head_id_text(repo.workdir());

    for at in [None, Some(head.as_str())] {
        assert!(refusal(&repo, "pic.bin", at).contains("binary"), "{at:?}");
        assert!(refusal(&repo, "big.txt", at).contains("4 MB"), "{at:?}");
        assert!(refusal(&repo, "gone.txt", at).contains("not there"), "{at:?}");
    }
    assert!(repo.adapter().blame("../a.txt", None).is_err());
    assert!(repo.adapter().blame("a.txt", Some("--contents=x")).is_err());
}

#[test]
fn a_link_in_a_commit_is_refused() {
    let repo = repo();
    write(&repo, "a.txt", "one\n", "first");
    let blob = git_text(&repo, &["rev-parse", "HEAD:a.txt"]);
    git_in(repo.workdir(), &["update-index", "--add", "--cacheinfo", &format!("120000,{},link", blob)]);
    git_in(repo.workdir(), &["commit", "-qm", "link"]);
    assert!(refusal(&repo, "link", Some(&head_id_text(repo.workdir()))).contains("link"));
}

#[test]
fn a_new_file_is_wholly_not_committed() {
    let repo = repo();
    write(&repo, "a.txt", "one\n", "first");
    repo.write_file("new.txt", "mine\n");
    assert_eq!(lines(&blame(&repo, "new.txt", None)), [("mine", "-")]);
    git_in(repo.workdir(), &["add", "new.txt"]);
    assert_eq!(lines(&blame(&repo, "new.txt", None)), [("mine", "-")]);
}

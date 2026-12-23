//! Where the checkout and a branch have been.
//! Design: `docs/superpowers/specs/2026-12-23-unmerged-branches-and-reflog-design.md`.

use super::operations::git_text;
use super::*;
use core_domain::ReflogEntry;

fn read(repo: &TestRepo, branch: Option<&str>) -> Vec<ReflogEntry> {
    repo.adapter().reflog(branch, 0, 100).expect("read")
}

/// "words / subject", newest first, with a mark on commits nothing holds.
fn told(entries: &[ReflogEntry]) -> Vec<String> {
    let mark = |entry: &ReflogEntry| if entry.on_no_branch { " / lost" } else { "" };
    entries.iter().map(|entry| format!("{} / {}{}", entry.in_words(), entry.commit.message, mark(entry))).collect()
}

/// Two commits made by git itself, so that they are in the reflog.
fn two_commits() -> (TestRepo, String) {
    let repo = TestRepo::new();
    commit_file(repo.workdir(), "a.txt", "1\n", "one");
    commit_file(repo.workdir(), "a.txt", "2\n", "two");
    let main = git_text(&repo, &["branch", "--show-current"]);
    (repo, main)
}

#[test]
fn work_left_behind_by_a_reset_and_an_amend_is_found_and_marked() {
    let (repo, _) = two_commits();
    let two = git_text(&repo, &["rev-parse", "HEAD"]);
    git_in(repo.workdir(), &["reset", "-q", "--hard", "HEAD~1"]);
    commit_file(repo.workdir(), "a.txt", "3\n", "three");
    git_in(repo.workdir(), &["commit", "-q", "--amend", "-m", "better"]);
    let entries = read(&repo, None);
    assert_eq!(
        told(&entries),
        ["Amend / better", "Commit / three / lost", "Reset to HEAD~1 / one", "Commit / two / lost", "First commit / one"]
    );
    assert_eq!(entries[3].commit.id, two);
    assert_eq!(entries[3].commit.parent_ids, [entries[4].commit.id.clone()]);
    assert!(entries[0].moved_at > 1_700_000_000, "a time: {}", entries[0].moved_at);

    git_in(repo.workdir(), &["tag", "kept", &two]);
    assert!(!read(&repo, None)[3].on_no_branch, "a tag holds it");
}

#[test]
fn a_checkout_and_a_rebase_are_told_and_a_branch_has_its_own_list() {
    let (repo, main) = two_commits();
    git_in(repo.workdir(), &["checkout", "-q", "-b", "topic", "HEAD~1"]);
    commit_file(repo.workdir(), "b.txt", "b\n", "beside");
    git_in(repo.workdir(), &["rebase", "-q", &main]);
    let head = told(&read(&repo, None));
    assert!(head.contains(&format!("Checkout from {main} to topic / one")), "{head:?}");
    assert!(head[0].starts_with("Rebase, finish / beside"), "{head:?}");
    let topic = told(&read(&repo, Some("topic")));
    assert_eq!(topic, ["Rebase, finish / beside", "Commit / beside / lost", "Created from HEAD~1 / one"]);
    // A tag of the same name is not the branch.
    git_in(repo.workdir(), &["tag", "topic", &main]);
    assert_eq!(read(&repo, Some("topic")).len(), 3);
}

#[test]
fn it_is_read_in_pages() {
    let (repo, _) = two_commits();
    commit_file(repo.workdir(), "a.txt", "3\n", "three");
    let page = |skip, count| told(&repo.adapter().reflog(None, skip, count).expect("read"));
    assert_eq!(page(0, 2), ["Commit / three", "Commit / two"]);
    assert_eq!(page(2, 2), ["First commit / one"]);
    assert!(page(3, 2).is_empty());
}

#[test]
fn nothing_yet_is_empty_and_a_bad_name_is_refused() {
    let repo = TestRepo::new();
    assert!(read(&repo, None).is_empty(), "no commit yet");
    let (repo, main) = two_commits();
    std::fs::remove_file(repo.workdir().join(".git/logs/refs/heads").join(&main)).expect("the branch's log");
    assert!(read(&repo, Some(&main)).is_empty());
    for name in ["", "--all", "a b", "nothing"] {
        repo.adapter().reflog(Some(name), 0, 5).expect_err(name);
    }
}

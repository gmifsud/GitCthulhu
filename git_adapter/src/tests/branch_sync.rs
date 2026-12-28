//! Fetch and pull for a branch that is not the one checked out here: nothing but that branch (and
//! its copy of the remote's) moves, and only ever forwards.

use super::*;

const WORK: &str = "refs/heads/work";
const ORIGIN_WORK: &str = "refs/remotes/origin/work";

fn adapter_at(dir: &std::path::Path) -> GitoxideAdapter {
    GitoxideAdapter::new(dir.to_str().expect("utf-8"))
}

fn commit_at(dir: &std::path::Path, reference: &str) -> String {
    let output = fixture_git(dir, &["rev-parse", "--verify", reference]).output().expect("rev-parse");
    assert!(output.status.success(), "{reference} is not there");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// A clone on its default branch, with `work` following `origin/work`. Origin has `work`
/// checked out, so a commit made there is on it.
fn clone_following_work() -> (TestRepo, tempfile::TempDir, String) {
    let (origin, dest) = origin_and_clone();
    let main = origin.head_branch();
    git_in(dest.path(), &["checkout", "-q", "-b", "work"]);
    commit_file(dest.path(), "work.txt", "one\n", "Only on work");
    git_in(dest.path(), &["push", "-q", "-u", "origin", "work"]);
    git_in(dest.path(), &["checkout", "-q", &main]);
    git_in(origin.workdir(), &["checkout", "-q", "work"]);
    (origin, dest, main)
}

/// Two more commits on origin's `work`; its new tip.
fn two_more_there(origin: &TestRepo) -> String {
    commit_file(origin.workdir(), "work.txt", "two\n", "Second on work");
    commit_file(origin.workdir(), "work.txt", "three\n", "Third on work");
    commit_at(origin.workdir(), WORK)
}

fn git_text(dir: &std::path::Path, args: &[&str]) -> String {
    let output = fixture_git(dir, args).output().expect("run git");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn said(error: DomainError) -> String {
    match error {
        DomainError::Unknown(text) => text,
        other => panic!("no message: {other:?}"),
    }
}

#[test]
fn fetching_a_branch_moves_only_its_copy_of_the_remote_branch() {
    let (origin, dest, main) = clone_following_work();
    let there = two_more_there(&origin);
    git_in(origin.workdir(), &["checkout", "-q", &main]);
    commit_file(origin.workdir(), "a.txt", "two\n", "Second on the default branch");
    let (work, origin_main) = (commit_at(dest.path(), WORK), commit_at(dest.path(), &format!("refs/remotes/origin/{main}")));

    adapter_at(dest.path()).fetch_branch("work").expect("fetch");

    assert_eq!(commit_at(dest.path(), ORIGIN_WORK), there);
    assert_eq!(commit_at(dest.path(), WORK), work, "the branch itself stays");
    assert_eq!(commit_at(dest.path(), &format!("refs/remotes/origin/{main}")), origin_main, "no other branch was fetched");
}

#[test]
fn a_branch_that_follows_nothing_is_neither_fetched_nor_pulled() {
    let (_origin, dest, _) = clone_following_work();
    git_in(dest.path(), &["branch", "-q", "alone"]);
    let adapter = adapter_at(dest.path());
    assert_eq!(said(adapter.fetch_branch("alone").expect_err("no upstream")), "alone does not follow a remote branch, so there is nothing to fetch.");
    assert_eq!(said(adapter.pull_branch("alone").expect_err("no upstream")), "alone does not follow a remote branch, so there is nothing to pull.");
    for name in ["", "-x", "no-such-branch"] {
        adapter.fetch_branch(name).expect_err("refused");
        adapter.pull_branch(name).expect_err("refused");
    }
}

#[test]
fn pulling_a_branch_that_is_not_checked_out_forwards_it_and_touches_no_file() {
    let (origin, dest, main) = clone_following_work();
    let there = two_more_there(&origin);
    let head = commit_at(dest.path(), "HEAD");
    let adapter = adapter_at(dest.path());

    assert_eq!(adapter.pull_branch("work").expect("pull"), 2);

    assert_eq!(commit_at(dest.path(), WORK), there);
    assert_eq!(commit_at(dest.path(), ORIGIN_WORK), there);
    assert_eq!(commit_at(dest.path(), "HEAD"), head);
    assert_eq!(git_text(dest.path(), &["symbolic-ref", "--short", "HEAD"]), main, "still on the branch it was on");
    assert!(!dest.path().join("work.txt").exists(), "no file of the other branch appeared");
    assert_eq!(git_text(dest.path(), &["status", "--porcelain"]), "");

    assert_eq!(adapter.pull_branch("work").expect("again"), 0, "nothing new");
}

#[test]
fn pulling_a_branch_that_has_diverged_moves_nothing() {
    let (origin, dest, main) = clone_following_work();
    two_more_there(&origin);
    git_in(dest.path(), &["checkout", "-q", "work"]);
    commit_file(dest.path(), "mine.txt", "mine\n", "Only here");
    git_in(dest.path(), &["checkout", "-q", &main]);
    let work = commit_at(dest.path(), WORK);

    let reason = said(adapter_at(dest.path()).pull_branch("work").expect_err("diverged"));

    assert_eq!(
        reason,
        "work and origin/work have diverged, so work cannot be fast-forwarded. Nothing was changed: check it out to merge or rebase."
    );
    assert_eq!(commit_at(dest.path(), WORK), work);
}

#[test]
fn pulling_a_branch_checked_out_in_another_worktree_brings_its_files_along() {
    let (origin, dest, _) = clone_following_work();
    let there = two_more_there(&origin);
    let beside = tempfile::tempdir().expect("folder");
    let other = beside.path().join("work-tree");
    git_in(dest.path(), &["worktree", "add", "-q", other.to_str().expect("utf-8"), "work"]);
    // His own, and not in the way of what comes.
    std::fs::write(other.join("notes.txt"), "mine\n").expect("write");

    assert_eq!(adapter_at(dest.path()).pull_branch("work").expect("pull"), 2);

    assert_eq!(commit_at(dest.path(), WORK), there);
    assert_eq!(std::fs::read_to_string(other.join("work.txt")).expect("read").replace('\r', ""), "three\n", "the files follow the branch");
    assert_eq!(git_text(&other, &["status", "--porcelain"]), "?? notes.txt", "in step, and his file is still his");
    assert_eq!(std::fs::read_to_string(other.join("notes.txt")).expect("read"), "mine\n");
}

#[test]
fn a_change_in_the_other_worktree_that_the_pull_would_overwrite_stops_it() {
    let (origin, dest, _) = clone_following_work();
    two_more_there(&origin);
    let beside = tempfile::tempdir().expect("folder");
    let other = beside.path().join("work-tree");
    git_in(dest.path(), &["worktree", "add", "-q", other.to_str().expect("utf-8"), "work"]);
    std::fs::write(other.join("work.txt"), "not committed\n").expect("write");
    let work = commit_at(dest.path(), WORK);

    let reason = said(adapter_at(dest.path()).pull_branch("work").expect_err("in the way"));

    assert!(reason.contains("work.txt"), "{reason}");
    assert_eq!(commit_at(dest.path(), WORK), work);
    assert_eq!(std::fs::read_to_string(other.join("work.txt")).expect("read"), "not committed\n");
}

#[test]
fn a_diverged_branch_in_another_worktree_is_refused_with_the_same_words() {
    let (origin, dest, _) = clone_following_work();
    two_more_there(&origin);
    let beside = tempfile::tempdir().expect("folder");
    let other = beside.path().join("work-tree");
    git_in(dest.path(), &["worktree", "add", "-q", other.to_str().expect("utf-8"), "work"]);
    commit_file(&other, "mine.txt", "mine\n", "Only here");
    let work = commit_at(dest.path(), WORK);

    let reason = said(adapter_at(dest.path()).pull_branch("work").expect_err("diverged"));

    assert!(reason.starts_with("work and origin/work have diverged"), "{reason}");
    assert_eq!(commit_at(dest.path(), WORK), work);
    assert!(!other.join(".git").is_dir() && git_text(&other, &["status", "--porcelain"]).is_empty(), "no merge was started");
}

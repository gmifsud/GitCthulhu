//! Fetched commits that are on no local branch: in the history when it is asked to hold the
//! branches' upstreams, and listed so that the graph can mark them.

use super::*;

fn adapter_at(dir: &std::path::Path) -> GitoxideAdapter {
    GitoxideAdapter::new(dir.to_str().expect("utf-8 path"))
}

/// A clone of a repository with one commit, `first`, and the adapter of the clone.
fn clone_with_one_commit() -> (TestRepo, tempfile::TempDir, GitoxideAdapter) {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    let clone = cloned_from(&origin);
    let adapter = adapter_at(clone.path());
    (origin, clone, adapter)
}

fn subjects(adapter: &GitoxideAdapter) -> Vec<String> {
    adapter.log(None).expect("log").iter().map(|commit| commit.message.trim().to_string()).collect()
}

#[test]
fn the_history_holds_what_was_fetched_only_when_asked_to() {
    let (origin, _clone, adapter) = clone_with_one_commit();
    let second = origin.commit("second", &[("a.txt", "two\n")], 60);
    adapter.fetch(false, None).expect("fetch");

    assert_eq!(subjects(&adapter), vec!["first"], "as it was: local branches alone");
    assert_eq!(adapter.incoming_commits().expect("read"), Vec::<String>::new(), "and nothing to mark in it");

    adapter.include_upstreams_in_history(true);
    assert_eq!(subjects(&adapter), vec!["second", "first"]);
    assert_eq!(adapter.incoming_commits().expect("read"), vec![second.to_string()]);

    adapter.include_upstreams_in_history(false);
    assert_eq!(subjects(&adapter), vec!["first"]);
}

#[test]
fn a_branch_that_has_also_moved_on_shows_both_sides_and_marks_the_fetched_one() {
    let (origin, clone, adapter) = clone_with_one_commit();
    adapter.include_upstreams_in_history(true);
    commit_file(clone.path(), "b.txt", "b\n", "mine");
    let theirs = origin.commit("theirs", &[("a.txt", "two\n")], 60);
    adapter.fetch(false, None).expect("fetch");

    let mut seen = subjects(&adapter);
    seen.sort();
    assert_eq!(seen, vec!["first", "mine", "theirs"]);
    assert_eq!(adapter.incoming_commits().expect("read"), vec![theirs.to_string()]);
}

#[test]
fn a_remote_branch_that_no_local_branch_follows_stays_out() {
    let (origin, clone, adapter) = clone_with_one_commit();
    adapter.include_upstreams_in_history(true);
    let first = head_at(clone.path());
    origin.commit_to("refs/heads/topic", "on topic", &[("c.txt", "c\n")], first, 60);
    adapter.fetch(false, None).expect("fetch");

    assert_eq!(subjects(&adapter), vec!["first"]);
    assert_eq!(adapter.incoming_commits().expect("read"), Vec::<String>::new());
}

#[test]
fn a_fetched_commit_that_another_local_branch_has_is_not_marked() {
    let (origin, clone, adapter) = clone_with_one_commit();
    adapter.include_upstreams_in_history(true);
    origin.commit("second", &[("a.txt", "two\n")], 60);
    adapter.fetch(false, None).expect("fetch");
    let branch = origin.head_branch();
    git_in(clone.path(), &["branch", "--no-track", "ahead", &format!("origin/{branch}")]);

    assert_eq!(subjects(&adapter), vec!["second", "first"]);
    assert_eq!(adapter.incoming_commits().expect("read"), Vec::<String>::new(), "it is in a local branch");
}

#[test]
fn an_upstream_that_is_gone_is_passed_over() {
    let (origin, clone, adapter) = clone_with_one_commit();
    adapter.include_upstreams_in_history(true);
    let branch = origin.head_branch();
    git_in(clone.path(), &["update-ref", "-d", &format!("refs/remotes/origin/{branch}")]);

    assert_eq!(subjects(&adapter), vec!["first"]);
    assert_eq!(adapter.incoming_commits().expect("read"), Vec::<String>::new());
}

#[test]
fn the_roots_move_with_an_upstream_so_a_fetch_reads_the_history_again() {
    let (origin, _clone, adapter) = clone_with_one_commit();
    adapter.include_upstreams_in_history(true);
    let before = adapter.history_roots().expect("roots");
    origin.commit("second", &[("a.txt", "two\n")], 60);
    adapter.fetch(false, None).expect("fetch");

    assert_ne!(adapter.history_roots().expect("roots"), before);
}

#[test]
fn the_cursor_walks_the_upstreams_as_the_log_does() {
    let (origin, _clone, adapter) = clone_with_one_commit();
    adapter.include_upstreams_in_history(true);
    origin.commit("second", &[("a.txt", "two\n")], 60);
    adapter.fetch(false, None).expect("fetch");

    let mut cursor = adapter.log_cursor(Vec::new()).expect("cursor");
    let page = cursor.next_page(10).expect("page");
    let seen: Vec<&str> = page.iter().map(|commit| commit.message.trim()).collect();
    assert_eq!(seen, vec!["second", "first"]);
}

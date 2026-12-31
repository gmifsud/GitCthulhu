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
    assert_eq!(adapter.incoming_commits().expect("read").commits, Vec::<String>::new(), "and nothing to mark in it");

    adapter.include_upstreams_in_history(true);
    assert_eq!(subjects(&adapter), vec!["second", "first"]);
    assert_eq!(adapter.incoming_commits().expect("read").commits, vec![second.to_string()]);
    // And where main's upstream is, for a graph filtered to main.
    assert_eq!(adapter.incoming_commits().expect("read").upstream_tips, vec![("main".to_string(), second.to_string())]);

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
    assert_eq!(adapter.incoming_commits().expect("read").commits, vec![theirs.to_string()]);
}

#[test]
fn a_remote_branch_that_no_local_branch_follows_stays_out() {
    let (origin, clone, adapter) = clone_with_one_commit();
    adapter.include_upstreams_in_history(true);
    let first = head_at(clone.path());
    origin.commit_to("refs/heads/topic", "on topic", &[("c.txt", "c\n")], first, 60);
    adapter.fetch(false, None).expect("fetch");

    assert_eq!(subjects(&adapter), vec!["first"]);
    assert_eq!(adapter.incoming_commits().expect("read").commits, Vec::<String>::new());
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
    assert_eq!(adapter.incoming_commits().expect("read").commits, Vec::<String>::new(), "it is in a local branch");
}

#[test]
fn an_upstream_that_is_gone_is_passed_over() {
    let (origin, clone, adapter) = clone_with_one_commit();
    adapter.include_upstreams_in_history(true);
    let branch = origin.head_branch();
    git_in(clone.path(), &["update-ref", "-d", &format!("refs/remotes/origin/{branch}")]);

    assert_eq!(subjects(&adapter), vec!["first"]);
    assert_eq!(adapter.incoming_commits().expect("read").commits, Vec::<String>::new());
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

/// The subjects of an Incoming list, newest first.
fn incoming_subjects(incoming: &core_domain::Incoming) -> Vec<&str> {
    incoming.commits.iter().map(|commit| commit.summary.as_str()).collect()
}

#[test]
fn the_window_lists_what_the_branch_lacks_with_the_files_of_each_commit() {
    use core_domain::{IncomingBasis, OutgoingReads};
    let (origin, _clone, adapter) = clone_with_one_commit();
    origin.commit("second", &[("b.txt", "b\n")], 60);
    // A commit's files here are its whole tree, so `b.txt` is named again to stay.
    let third = origin.commit("third", &[("a.txt", "two\n"), ("b.txt", "b\n")], 120);
    adapter.fetch(false, None).expect("fetch");

    let incoming = adapter.incoming(None).expect("read");

    assert_eq!(incoming.branch.as_deref(), Some("main"));
    assert_eq!(incoming.basis, IncomingBasis::Upstream { name: "origin/main".to_string() });
    assert_eq!(incoming_subjects(&incoming), vec!["third", "second"], "newest first, and not what main has");
    assert_eq!(incoming.commits[0].id, third.to_string());
    assert_eq!(incoming.commits[0].files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), vec!["a.txt"]);
    assert_eq!((incoming.ahead, incoming.cut), (0, false));
}

#[test]
fn a_branch_that_has_everything_has_nothing_incoming() {
    use core_domain::{IncomingBasis, OutgoingReads};
    let (_origin, _clone, adapter) = clone_with_one_commit();

    let incoming = adapter.incoming(None).expect("read");

    assert_eq!(incoming.basis, IncomingBasis::Upstream { name: "origin/main".to_string() });
    assert!(incoming.commits.is_empty());
}

#[test]
fn a_diverged_branch_says_how_many_commits_of_its_own_it_has() {
    use core_domain::OutgoingReads;
    let (origin, clone, adapter) = clone_with_one_commit();
    commit_file(clone.path(), "b.txt", "b\n", "mine");
    commit_file(clone.path(), "c.txt", "c\n", "mine too");
    origin.commit("theirs", &[("a.txt", "two\n")], 60);
    adapter.fetch(false, None).expect("fetch");

    let incoming = adapter.incoming(None).expect("read");

    assert_eq!(incoming_subjects(&incoming), vec!["theirs"]);
    assert_eq!(incoming.ahead, 2);
}

#[test]
fn a_branch_without_an_upstream_says_so_and_lists_nothing() {
    use core_domain::{IncomingBasis, OutgoingReads};
    let (_origin, clone, adapter) = clone_with_one_commit();
    git_in(clone.path(), &["checkout", "-q", "-b", "topic"]);

    let incoming = adapter.incoming(None).expect("read");

    assert_eq!(incoming.branch.as_deref(), Some("topic"));
    assert_eq!(incoming.basis, IncomingBasis::NoUpstream);
    assert!(incoming.commits.is_empty());
}

#[test]
fn an_upstream_that_is_gone_is_named_and_lists_nothing() {
    use core_domain::{IncomingBasis, OutgoingReads};
    let (origin, clone, adapter) = clone_with_one_commit();
    let branch = origin.head_branch();
    git_in(clone.path(), &["update-ref", "-d", &format!("refs/remotes/origin/{branch}")]);

    let incoming = adapter.incoming(None).expect("read");

    assert_eq!(incoming.basis, IncomingBasis::Gone { name: format!("origin/{branch}") });
    assert!(incoming.commits.is_empty());
}

#[test]
fn another_branch_is_read_without_checking_it_out() {
    use core_domain::OutgoingReads;
    let (origin, clone, adapter) = clone_with_one_commit();
    git_in(clone.path(), &["checkout", "-q", "-b", "topic"]);
    origin.commit("second", &[("a.txt", "two\n")], 60);
    adapter.fetch(false, None).expect("fetch");

    let incoming = adapter.incoming(Some("main")).expect("read");

    assert_eq!(incoming.branch.as_deref(), Some("main"));
    assert_eq!(incoming_subjects(&incoming), vec!["second"]);
}

#[test]
fn a_detached_head_has_no_upstream() {
    use core_domain::{IncomingBasis, OutgoingReads};
    let (_origin, clone, adapter) = clone_with_one_commit();
    git_in(clone.path(), &["checkout", "-q", "--detach"]);

    let incoming = adapter.incoming(None).expect("read");

    assert_eq!((incoming.branch, incoming.basis), (None, IncomingBasis::NoUpstream));
}

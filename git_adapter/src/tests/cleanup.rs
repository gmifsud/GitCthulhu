//! Clean up: what it finds, `git gc`, and the stale copies of remote branches.

use super::*;
use core_domain::StaleBranch;

fn adapter_at(dir: &std::path::Path) -> GitoxideAdapter {
    GitoxideAdapter::new(dir.to_str().expect("utf-8"))
}

fn text_in(dir: &std::path::Path, args: &[&str]) -> String {
    let output = fixture_git(dir, args).output().expect("git");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// A clone whose `origin/gone` is a branch that origin no longer has. Says the commit it is at.
fn clone_with_a_stale_branch() -> (TestRepo, tempfile::TempDir, String) {
    let (origin, dest) = origin_and_clone();
    git_in(origin.workdir(), &["branch", "gone"]);
    git_in(dest.path(), &["fetch", "-q"]);
    git_in(origin.workdir(), &["branch", "-q", "-D", "gone"]);
    let tip = text_in(dest.path(), &["rev-parse", "origin/gone"]);
    (origin, dest, tip)
}

#[test]
fn gc_packs_the_loose_objects_and_keeps_what_nothing_points_at() {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "one\n")], 0);
    repo.commit("second", &[("a.txt", "two\n")], 1);
    // A commit no branch has, as after an undo: what "lost stashes" and the reflog find.
    let dropped = repo.commit("dropped", &[("a.txt", "three\n")], 2).to_string();
    git_in(repo.workdir(), &["reset", "-q", "--hard", "HEAD~1"]);
    git_in(repo.workdir(), &["reflog", "expire", "--expire=now", "--all"]);
    let adapter = repo.adapter();

    let before = adapter.clean_up_found().expect("found");
    assert!(before.size.loose >= 6, "two commits, their trees and blobs: {before:?}");
    assert_eq!(before.size.packs, 0);
    assert_eq!(before.stale, Ok(vec![]), "no remote, so nothing stale");

    let after = adapter.collect_garbage().expect("gc");
    // Newer gits keep what nothing points at in a pack of its own.
    assert!((1..=2).contains(&after.packs), "{after:?}");
    assert!(after.loose < before.size.loose, "{after:?}");
    assert_eq!(after, adapter.clean_up_found().expect("found").size);
    assert_eq!(text_in(repo.workdir(), &["cat-file", "-t", &dropped]), "commit", "younger than two weeks, so it stays");
}

#[test]
fn a_branch_gone_from_its_remote_is_found_and_dropped_only_where_it_was_seen() {
    let (_origin, dest, tip) = clone_with_a_stale_branch();
    let adapter = adapter_at(dest.path());
    let stale = vec![StaleBranch { name: "origin/gone".into(), tip: tip.clone() }];
    assert_eq!(adapter.clean_up_found().expect("found").stale, Ok(stale.clone()));
    assert_eq!(text_in(dest.path(), &["rev-parse", "origin/gone"]), tip, "asking changes nothing");

    let moved = text_in(dest.path(), &["rev-parse", "HEAD"]);
    assert_eq!(moved, tip, "the fixture has one commit");
    let elsewhere = [StaleBranch { name: "origin/gone".into(), tip: "1234567890123456789012345678901234567890".into() }];
    adapter.drop_stale_branches(&elsewhere).expect_err("not at that commit");
    assert_eq!(text_in(dest.path(), &["rev-parse", "origin/gone"]), tip);

    adapter.drop_stale_branches(&stale).expect("drop");
    assert_eq!(text_in(dest.path(), &["for-each-ref", "--format=%(refname)", "refs/remotes/origin/gone"]), "");
    assert_eq!(adapter.clean_up_found().expect("found").stale, Ok(vec![]));
}

#[test]
fn only_copies_of_remote_branches_are_dropped() {
    let (origin, dest, tip) = clone_with_a_stale_branch();
    let adapter = adapter_at(dest.path());
    let main = origin.head_branch();
    for name in [main.as_str(), "-d", "nowhere/gone", "origin/../heads/x"] {
        let wrong = [StaleBranch { name: name.to_string(), tip: tip.clone() }];
        adapter.drop_stale_branches(&wrong).expect_err(name);
    }
    assert_eq!(text_in(dest.path(), &["rev-parse", &main]), tip, "the local branch is still there");
    // One that cannot go keeps the others too.
    let mixed = [
        StaleBranch { name: "origin/gone".into(), tip: tip.clone() },
        StaleBranch { name: "origin/never".into(), tip: tip.clone() },
    ];
    adapter.drop_stale_branches(&mixed).expect_err("one is not there");
    assert_eq!(text_in(dest.path(), &["rev-parse", "origin/gone"]), tip);
}

#[test]
fn a_remote_that_cannot_be_reached_is_said_and_the_size_is_still_read() {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "one\n")], 0);
    let nowhere = repo.workdir().join("not-there");
    git_in(repo.workdir(), &["remote", "add", "origin", nowhere.to_str().expect("utf-8")]);
    let found = repo.adapter().clean_up_found().expect("found");
    assert!(found.size.loose > 0);
    let why = found.stale.expect_err("no such remote");
    assert!(why.starts_with("origin could not be asked."), "{why}");
}

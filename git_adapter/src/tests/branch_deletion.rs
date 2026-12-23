//! Deleting a branch whatever it holds.
//! Design: `docs/superpowers/specs/2026-12-23-unmerged-branches-and-reflog-design.md`.

use super::operations::git_text;
use super::*;
use core_domain::BranchRemoval;

/// `topic` with `commits` of its own beside the branch the repository starts on, which is
/// checked out and named.
fn with_topic(commits: usize) -> (TestRepo, String) {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "one\n")], 0);
    git_in(repo.workdir(), &["reset", "-q", "--hard"]);
    let main = git_text(&repo, &["branch", "--show-current"]);
    git_in(repo.workdir(), &["checkout", "-q", "-b", "topic"]);
    for at in 0..commits {
        commit_file(repo.workdir(), "t.txt", &format!("{at}\n"), &format!("Topic {at}"));
    }
    git_in(repo.workdir(), &["checkout", "-q", &main]);
    (repo, main)
}

fn tip(repo: &TestRepo) -> String {
    git_text(repo, &["rev-parse", "topic"])
}

fn exists(repo: &TestRepo) -> bool {
    !git_text(repo, &["branch", "--list", "topic"]).is_empty()
}

#[test]
fn the_commits_only_a_branch_has_are_listed_and_counted() {
    let (repo, _) = with_topic(12);
    let found = repo.adapter().branch_deletion("topic").expect("read");
    assert_eq!((found.only_here.len(), found.only_here_count), (10, 12));
    assert!(found.only_here[0].ends_with(" Topic 11"), "newest first: {:?}", found.only_here);
    assert_eq!((found.name.as_str(), found.tip), ("topic", tip(&repo)));
    assert_eq!((found.upstream, found.upstream_gone, found.worktree), (None, false, None));
}

#[test]
fn commits_another_branch_or_a_tag_has_are_not_lost() {
    for keep in [["branch", "same", "topic"], ["tag", "kept", "topic"]] {
        let (repo, _) = with_topic(2);
        git_in(repo.workdir(), &keep);
        let found = repo.adapter().branch_deletion("topic").expect("read");
        assert_eq!(found.only_here_count, 0, "{keep:?}");
        // git itself refuses it: it is not merged into the branch that is checked out.
        assert!(repo.adapter().delete_branch("topic").is_err());
        assert_eq!(repo.adapter().remove_branch("topic", &found.tip), Ok(BranchRemoval::Removed));
        assert!(!exists(&repo));
    }
}

#[test]
fn an_unmerged_branch_goes_and_can_be_made_again_where_it_was() {
    let (repo, _) = with_topic(2);
    let was = tip(&repo);
    let adapter = repo.adapter();
    assert_eq!(adapter.remove_branch("topic", &was), Ok(BranchRemoval::Removed));
    assert!(!exists(&repo));
    adapter.create_branch("topic", &was, false).expect("made again");
    assert_eq!(tip(&repo), was);
    assert_eq!(git_text(&repo, &["log", "-1", "--format=%s", "topic"]), "Topic 1");
}

#[test]
fn a_branch_that_moved_since_it_was_shown_stays() {
    let (repo, main) = with_topic(1);
    let shown = tip(&repo);
    git_in(repo.workdir(), &["checkout", "-q", "topic"]);
    commit_file(repo.workdir(), "t.txt", "later\n", "Later");
    git_in(repo.workdir(), &["checkout", "-q", &main]);
    assert_eq!(repo.adapter().remove_branch("topic", &shown), Ok(BranchRemoval::Moved));
    assert!(exists(&repo));
}

#[test]
fn a_branch_in_a_worktree_names_the_folder_and_stays() {
    let (repo, main) = with_topic(1);
    let beside = tempfile::tempdir().expect("folder");
    let folder = beside.path().join("wt");
    git_in(repo.workdir(), &["worktree", "add", "-q", folder.to_str().expect("utf-8"), "topic"]);
    let adapter = repo.adapter();
    let found = adapter.branch_deletion("topic").expect("read");
    assert!(found.worktree.as_deref().is_some_and(|path| path.ends_with("wt")), "{:?}", found.worktree);
    adapter.remove_branch("topic", &found.tip).expect_err("in use");
    assert!(exists(&repo));
    let current = adapter.branch_deletion(&main).expect("read");
    assert!(current.worktree.is_some(), "the one checked out here too");
}

#[test]
fn a_branch_knows_the_one_it_follows_and_whether_that_is_gone() {
    let (origin, dest) = origin_and_clone();
    git_in(origin.workdir(), &["branch", "feature/x"]);
    git_in(dest.path(), &["fetch", "-q"]);
    git_in(dest.path(), &["branch", "-q", "--track", "feature/x", "origin/feature/x"]);
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8"));
    let found = adapter.branch_deletion("feature/x").expect("read");
    assert_eq!((found.upstream.as_deref(), found.upstream_gone), (Some("origin/feature/x"), false));

    git_in(dest.path(), &["update-ref", "-d", "refs/remotes/origin/feature/x"]);
    let found = adapter.branch_deletion("feature/x").expect("read");
    assert_eq!((found.upstream, found.upstream_gone), (None, true));
}

#[test]
fn a_name_that_is_no_branch_is_refused() {
    let (repo, _) = with_topic(1);
    let adapter = repo.adapter();
    let was = tip(&repo);
    for name in ["", "-D", "a b", "nothing"] {
        adapter.branch_deletion(name).expect_err(name);
    }
    adapter.remove_branch("-D", &was).expect_err("an option");
    adapter.remove_branch("topic", "HEAD").expect_err("not an id");
    // Gone already is not where the user saw it.
    assert_eq!(adapter.remove_branch("nothing", &was), Ok(BranchRemoval::Moved));
}

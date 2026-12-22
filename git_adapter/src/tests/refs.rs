//! Tags and remotes. Design: `docs/superpowers/specs/2026-12-22-tags-and-remotes-design.md`.

use super::operations::git_text;
use super::*;

/// The full names of the refs under `prefix`.
fn refs_in(dir: &std::path::Path, prefix: &str) -> Vec<String> {
    let output = fixture_git(dir, &["for-each-ref", "--format=%(refname)", prefix]).output().expect("for-each-ref");
    String::from_utf8_lossy(&output.stdout).lines().map(str::to_string).collect()
}

fn adapter_at(dir: &std::path::Path) -> GitoxideAdapter {
    GitoxideAdapter::new(dir.to_str().expect("utf-8"))
}

#[test]
fn a_tag_with_a_message_is_annotated_and_one_without_is_plain() {
    let repo = TestRepo::new();
    let head = repo.commit("first", &[("a.txt", "one\n")], 0).to_string();
    // Set by the user, this would ask for a key, or for a message in an editor.
    git_in(repo.workdir(), &["config", "tag.gpgSign", "true"]);
    let adapter = repo.adapter();

    adapter.create_tag("v1", &head, " ").expect("plain");
    assert_eq!(git_text(&repo, &["cat-file", "-t", "v1"]), "commit");

    git_in(repo.workdir(), &["config", "tag.gpgSign", "false"]);
    adapter.create_tag("v2", &head, "#12 is in").expect("annotated");
    assert_eq!(git_text(&repo, &["cat-file", "-t", "v2"]), "tag");
    assert_eq!(git_text(&repo, &["for-each-ref", "--format=%(contents:subject)", "refs/tags/v2"]), "#12 is in");
}

#[test]
fn a_tag_is_never_moved_and_a_bad_name_is_refused() {
    let repo = TestRepo::new();
    let first = repo.commit("first", &[("a.txt", "one\n")], 0).to_string();
    let second = repo.commit("second", &[("a.txt", "two\n")], 1).to_string();
    let adapter = repo.adapter();
    adapter.create_tag("v1", &first, "").expect("new");
    adapter.create_tag("v1", &second, "").expect_err("taken");
    assert_eq!(git_text(&repo, &["rev-parse", "v1"]), first);
    for name in ["", "-d", "a b", "a..b"] {
        adapter.create_tag(name, &second, "").expect_err(name);
        adapter.delete_tag(name).expect_err(name);
    }
    adapter.delete_tag("v1").expect("delete");
    assert_eq!(refs_in(repo.workdir(), "refs/tags"), Vec::<String>::new());
}

#[test]
fn one_tag_is_pushed_and_deleted_on_the_remote_though_a_branch_has_its_name() {
    let (origin, dest) = origin_and_clone();
    let adapter = adapter_at(dest.path());
    let head = adapter.log(Some(1)).expect("log")[0].id.clone();
    adapter.create_branch("v1", "HEAD", false).expect("a branch named like the tag");
    adapter.create_tag("v1", &head, "").expect("tag");
    adapter.create_tag("v2", &head, "").expect("another tag");

    adapter.push_tag("origin", "v1").expect("push");
    assert_eq!(refs_in(origin.workdir(), "refs/tags"), ["refs/tags/v1"], "only the one asked for");
    assert!(!refs_in(origin.workdir(), "refs/heads").contains(&"refs/heads/v1".to_string()));

    assert!(adapter.delete_remote_tag("origin", "v1").expect("delete there"));
    assert_eq!(refs_in(origin.workdir(), "refs/tags"), Vec::<String>::new());
    assert_eq!(refs_in(dest.path(), "refs/tags"), ["refs/tags/v1", "refs/tags/v2"], "still here");
    assert!(!adapter.delete_remote_tag("origin", "v1").expect("nothing to delete is no failure"));
    adapter.delete_remote_tag("nowhere", "v1").expect_err("an unknown remote is");
}

#[test]
fn a_pushed_tag_never_replaces_another_one_on_the_remote() {
    let (origin, dest) = origin_and_clone();
    let there = origin.commit("later", &[("a.txt", "two\n")], 1).to_string();
    git_in(origin.workdir(), &["tag", "v1"]);
    let adapter = adapter_at(dest.path());
    let head = adapter.log(Some(1)).expect("log")[0].id.clone();
    adapter.create_tag("v1", &head, "").expect("tag");
    adapter.push_tag("origin", "v1").expect_err("taken there");
    assert_eq!(git_text(&origin, &["rev-parse", "v1"]), there);
}

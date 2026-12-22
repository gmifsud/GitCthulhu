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

// ── Branches on a remote ──────────────────────────────────────────────────

/// A clone whose origin also has `work`, one commit ahead of its default branch. That default is
/// known, as after any clone.
fn origin_with_work() -> (TestRepo, tempfile::TempDir, String) {
    let (origin, dest) = origin_and_clone();
    let main = origin.head_branch();
    git_in(dest.path(), &["checkout", "-q", "-b", "work"]);
    write_and_commit(dest.path(), "work.txt", "Only on work");
    git_in(dest.path(), &["push", "-q", "-u", "origin", "work"]);
    git_in(dest.path(), &["checkout", "-q", &main]);
    (origin, dest, main)
}

fn write_and_commit(dir: &std::path::Path, file: &str, subject: &str) {
    std::fs::write(dir.join(file), subject).expect("write");
    git_in(dir, &["add", "."]);
    git_in(dir, &["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", subject]);
}

#[test]
fn deleting_a_remote_branch_lists_the_commits_only_it_has() {
    let (_origin, dest, main) = origin_with_work();
    let adapter = adapter_at(dest.path());

    let held_here = adapter.remote_branch_deletion("origin/work").expect("read");
    assert_eq!((held_here.remote.as_str(), held_here.branch.as_str()), ("origin", "work"));
    assert_eq!(held_here.only_there_count, 0, "the local branch has it too");
    assert!(!held_here.local_can_go, "the local branch is not merged");
    assert!(!held_here.is_default);

    git_in(dest.path(), &["branch", "-q", "-D", "work"]);
    let only_there = adapter.remote_branch_deletion("origin/work").expect("read");
    assert_eq!(only_there.only_there_count, 1);
    assert!(only_there.only_there[0].ends_with(" Only on work"), "{:?}", only_there.only_there);
    assert!(!only_there.local_can_go, "there is none");

    assert!(adapter.remote_branch_deletion(&format!("origin/{main}")).expect("read").is_default);
    adapter.remote_branch_deletion("origin/nothing").expect_err("not there");
}

#[test]
fn the_list_of_commits_is_cut_and_counted() {
    let (_origin, dest, main) = origin_with_work();
    git_in(dest.path(), &["checkout", "-q", "work"]);
    for index in 0..11 {
        write_and_commit(dest.path(), "work.txt", &format!("More {index}"));
    }
    git_in(dest.path(), &["push", "-q"]);
    git_in(dest.path(), &["checkout", "-q", &main]);
    git_in(dest.path(), &["branch", "-q", "-D", "work"]);
    let found = adapter_at(dest.path()).remote_branch_deletion("origin/work").expect("read");
    assert_eq!((found.only_there.len(), found.only_there_count), (10, 12));
    assert!(found.only_there[0].ends_with(" More 10"), "newest first");
}

#[test]
fn a_merged_local_branch_can_go_too_unless_a_worktree_is_on_it() {
    let (_origin, dest, _) = origin_with_work();
    let adapter = adapter_at(dest.path());
    git_in(dest.path(), &["merge", "-q", "--ff-only", "work"]);
    assert!(adapter.remote_branch_deletion("origin/work").expect("read").local_can_go);

    let beside = tempfile::tempdir().expect("folder");
    let folder = beside.path().join("wt");
    git_in(dest.path(), &["worktree", "add", "-q", folder.to_str().expect("utf-8"), "work"]);
    assert!(!adapter.remote_branch_deletion("origin/work").expect("read").local_can_go);
}

#[test]
fn a_remote_branch_is_deleted_only_as_it_was_last_seen() {
    let (origin, dest, main) = origin_with_work();
    let adapter = adapter_at(dest.path());
    let seen = adapter.remote_branch_deletion("origin/work").expect("read").tip;

    // Somebody else pushes to it.
    let base = git_text(&origin, &["rev-parse", &main]);
    git_in(origin.workdir(), &["update-ref", "refs/heads/work", &base]);
    let refused = adapter.delete_remote_branch("origin", "work", &seen).expect_err("moved");
    assert_eq!(refused, DomainError::Unknown("origin/work has changed since your last fetch, so it was not deleted. Fetch and look again.".into()));
    assert!(refs_in(origin.workdir(), "refs/heads").contains(&"refs/heads/work".to_string()));

    git_in(dest.path(), &["fetch", "-q"]);
    let seen = adapter.remote_branch_deletion("origin/work").expect("read").tip;
    adapter.delete_remote_branch("origin", "work", &seen).expect("as last seen");
    assert!(!refs_in(origin.workdir(), "refs/heads").contains(&"refs/heads/work".to_string()));
    assert!(!refs_in(dest.path(), "refs/remotes").contains(&"refs/remotes/origin/work".to_string()));
    assert!(refs_in(dest.path(), "refs/heads").contains(&"refs/heads/work".to_string()), "the local one stays");
}

#[test]
fn the_default_branch_of_a_remote_is_not_deleted() {
    let (origin, dest, main) = origin_with_work();
    // The server would allow it.
    git_in(origin.workdir(), &["config", "receive.denyDeleteCurrent", "ignore"]);
    let adapter = adapter_at(dest.path());
    let tip = adapter.remote_branch_deletion(&format!("origin/{main}")).expect("read").tip;
    adapter.delete_remote_branch("origin", &main, &tip).expect_err("the default");
    assert!(refs_in(origin.workdir(), "refs/heads").contains(&format!("refs/heads/{main}")));
}

// ── Remotes ───────────────────────────────────────────────────────────────

fn remote_config(dir: &std::path::Path, key: &str) -> Option<String> {
    let output = fixture_git(dir, &["config", "--get", key]).output().expect("config");
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[test]
fn a_remote_is_added_and_fetched_from() {
    let (origin, dest, main) = origin_with_work();
    let adapter = adapter_at(dest.path());
    let address = origin.workdir().to_str().expect("utf-8");
    adapter.add_remote("second", address).expect("add");
    assert_eq!(adapter.remotes().expect("remotes"), ["origin", "second"]);
    assert_eq!(adapter.remote_info("second").expect("info").branches, 0, "nothing fetched yet");
    adapter.fetch_remote("second", false).expect("fetch");
    assert!(refs_in(dest.path(), "refs/remotes/second").contains(&format!("refs/remotes/second/{main}")));

    adapter.add_remote("second", "elsewhere").expect_err("taken");
    assert_eq!(remote_config(dest.path(), "remote.second.url").as_deref(), Some(address));
    for (name, address) in [("", "x"), ("-x", "x"), ("third", ""), ("third", "--upload-pack=x")] {
        adapter.add_remote(name, address).expect_err("refused");
    }
    assert_eq!(adapter.remotes().expect("remotes"), ["origin", "second"]);
}

#[test]
fn renaming_a_remote_carries_its_branches_upstreams_and_push_address() {
    let (_origin, dest, main) = origin_with_work();
    git_in(dest.path(), &["remote", "set-url", "--push", "origin", "https://example.com/push.git"]);
    let adapter = adapter_at(dest.path());
    let address = adapter.remote_info("origin").expect("info").address;

    adapter.edit_remote("origin", "upstream", None).expect("rename");
    let info = adapter.remote_info("upstream").expect("info");
    assert_eq!(info.address, address, "not given another");
    assert_eq!(info.push_address.as_deref(), Some("https://example.com/push.git"));
    assert_eq!((info.branches, info.followers), (2, {
        let mut both = vec![main, "work".to_string()];
        both.sort();
        both
    }));

    adapter.edit_remote("upstream", "upstream", Some("https://example.com/other.git")).expect("address");
    let info = adapter.remote_info("upstream").expect("info");
    assert_eq!(info.address, "https://example.com/other.git");
    assert_eq!(info.push_address.as_deref(), Some("https://example.com/push.git"), "kept");

    git_in(dest.path(), &["remote", "add", "taken", "x"]);
    adapter.edit_remote("upstream", "taken", Some("https://example.com/third.git")).expect_err("taken");
    assert_eq!(adapter.remote_info("upstream").expect("info").address, "https://example.com/other.git", "nothing changed");
}

#[test]
fn removing_a_remote_takes_its_branches_and_the_upstreams_and_nothing_else() {
    let (origin, dest, _) = origin_with_work();
    let there = refs_in(origin.workdir(), "refs");
    let here = refs_in(dest.path(), "refs/heads");
    let adapter = adapter_at(dest.path());
    adapter.remove_remote("origin").expect("remove");
    assert_eq!(adapter.remotes().expect("remotes"), Vec::<String>::new());
    assert_eq!(refs_in(dest.path(), "refs/remotes"), Vec::<String>::new());
    assert_eq!(remote_config(dest.path(), "branch.work.remote"), None);
    assert_eq!(refs_in(dest.path(), "refs/heads"), here);
    assert_eq!(refs_in(origin.workdir(), "refs"), there);
    adapter.remote_info("origin").expect_err("gone");
}

#[test]
fn fetching_every_remote_goes_on_past_one_that_fails_and_names_it() {
    let (origin, dest, main) = origin_with_work();
    let adapter = adapter_at(dest.path());
    adapter.add_remote("a-dead-one", "no/such/folder").expect("add");
    adapter.add_remote("second", origin.workdir().to_str().expect("utf-8")).expect("add");

    let DomainError::Unknown(said) = adapter.fetch_all(false).expect_err("one is dead") else { panic!("no message") };
    assert!(said.starts_with("Could not fetch from a-dead-one. The other remotes were fetched.\n"), "{said}");
    assert!(refs_in(dest.path(), "refs/remotes/second").contains(&format!("refs/remotes/second/{main}")));

    adapter.remove_remote("a-dead-one").expect("remove");
    git_in(origin.workdir(), &["branch", "-q", "-D", "work"]);
    adapter.fetch_all(false).expect("fetch");
    assert!(refs_in(dest.path(), "refs/remotes/origin").contains(&"refs/remotes/origin/work".to_string()), "not pruned unasked");
    adapter.fetch_all(true).expect("fetch and prune");
    assert!(!refs_in(dest.path(), "refs/remotes/origin").contains(&"refs/remotes/origin/work".to_string()));
}

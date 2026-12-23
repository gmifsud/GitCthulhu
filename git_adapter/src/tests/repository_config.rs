//! What one repository has of its own in git's configuration.

use super::hunks::git_text;
use super::*;
use core_domain::RepositoryKey::{self, *};

fn committed() -> TestRepo {
    let repo = TestRepo::new();
    repo.write_file("a.txt", "one\n");
    git_in(repo.workdir(), &["add", "-A"]);
    git_in(repo.workdir(), &["commit", "-qm", "first"]);
    repo
}

fn own(repo: &TestRepo, key: RepositoryKey) -> Option<String> {
    repo.adapter().repository_config().expect("read")[key].own.clone()
}

#[test]
fn a_repository_commits_under_its_own_name_until_it_is_taken_away() {
    let repo = committed();
    let before = own(&repo, Name);
    let adapter = repo.adapter();
    adapter.set_repository_config(Name, Some("Someone Else")).expect("name");
    adapter.set_repository_config(Email, Some("else@example.com")).expect("email");
    assert_eq!(own(&repo, Name).as_deref(), Some("Someone Else"));

    repo.write_file("a.txt", "two\n");
    git_in(repo.workdir(), &["add", "-A"]);
    adapter.commit("second").expect("commit");
    assert_eq!(git_text(&repo, &["log", "-1", "--format=%an <%ae>"]).trim(), "Someone Else <else@example.com>");

    assert!(before.is_some(), "the test repository has a name to begin with");
    adapter.set_repository_config(Name, None).expect("taken away");
    assert_eq!(own(&repo, Name), None);
    adapter.set_repository_config(Name, None).expect("nothing to take away is fine");
}

#[test]
fn what_holds_elsewhere_is_told_apart_from_the_repositorys_own() {
    let config = crate::repository_config::parse(
        b"system\0core.autocrlf\ntrue\0global\0user.name\nEverywhere\0global\0user.signingkey\nssh-ed25519 A\nB\0\
          local\0user.name\nHere\0local\0commit.gpgsign\0global\0core.autocrlf\ninput\0command\0core.fscache\nfalse\0",
    );
    let value = |key: RepositoryKey| (config[key].own.as_deref(), config[key].elsewhere.as_deref());
    assert_eq!(value(Name), (Some("Here"), Some("Everywhere")));
    assert_eq!(value(Email), (None, None));
    assert_eq!(value(SignCommits), (Some("true"), None), "an entry without a value is on");
    assert_eq!(value(SigningKey), (None, Some("ssh-ed25519 A\nB")));
    assert_eq!(value(LineEndings), (None, Some("input")), "the user's own comes after the computer's");
}

#[test]
fn a_worktree_shares_what_its_repository_has() {
    let repo = committed();
    let folder = tempfile::tempdir().expect("folder");
    let worktree = folder.path().join("wt");
    git_in(repo.workdir(), &["worktree", "add", "-q", "-b", "other", worktree.to_str().expect("path")]);
    let there = GitoxideAdapter::new(worktree.to_str().expect("path"));
    there.set_repository_config(Email, Some("both@example.com")).expect("email");
    assert_eq!(own(&repo, Email).as_deref(), Some("both@example.com"));
}

#[test]
fn a_repository_signs_with_its_own_key() {
    let repo = committed();
    let keys = tempfile::tempdir().expect("keys");
    let key = keys.path().join("key");
    let made = std::process::Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&key)
        .status();
    if !made.is_ok_and(|status| status.success()) {
        eprintln!("skipped: no ssh-keygen here to make a key with");
        return;
    }
    git_in(repo.workdir(), &["config", "gpg.format", "ssh"]);
    let adapter = repo.adapter();
    adapter.set_repository_config(SigningKey, Some(&key.to_string_lossy())).expect("key");
    adapter.set_repository_config(SignCommits, Some("true")).expect("sign");
    let signed = || git_text(&repo, &["cat-file", "commit", "HEAD"]).contains("BEGIN SSH SIGNATURE");
    repo.write_file("a.txt", "two\n");
    git_in(repo.workdir(), &["add", "-A"]);
    adapter.commit("signed").expect("commit");
    assert!(signed());

    adapter.set_repository_config(SignCommits, None).expect("as everywhere");
    repo.write_file("a.txt", "three\n");
    git_in(repo.workdir(), &["add", "-A"]);
    adapter.commit("plain").expect("commit");
    assert!(!signed());
}

/// The window's own reading of what changed must follow too, not only git's.
#[test]
fn line_endings_hold_from_the_next_refresh_and_touch_no_file() {
    let repo = committed();
    let adapter = repo.adapter();
    let changed = || adapter.status().expect("status").unstaged_files.len();
    adapter.set_repository_config(LineEndings, Some("true")).expect("set");
    std::fs::remove_file(repo.workdir().join("a.txt")).expect("remove");
    git_in(repo.workdir(), &["checkout", "-q", "--", "a.txt"]);
    let on_disk = || std::fs::read(repo.workdir().join("a.txt")).expect("read");
    assert_eq!((on_disk().as_slice(), changed()), (&b"one\r\n"[..], 0));
    adapter.set_repository_config(LineEndings, Some("false")).expect("set");
    assert_eq!((on_disk().as_slice(), changed()), (&b"one\r\n"[..], 1), "as git status has it");
    adapter.set_repository_config(LineEndings, Some("true")).expect("set");
    assert_eq!(changed(), 0);
}

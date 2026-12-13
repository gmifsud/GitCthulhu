//! Hunks that create, delete, fill or empty a file, applied in every direction: to the index,
//! out of it, and out of the working tree.

use super::*;

const TEXT: &str = "one\ntwo\n";
/// git's id of the empty blob.
const EMPTY_BLOB: &str = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";

/// A repository holding `a.txt` ([`TEXT`]), `run.sh` (the same, executable) and `empty.txt`.
fn repo() -> TestRepo {
    let repo = TestRepo::new();
    for (name, text) in [("a.txt", TEXT), ("run.sh", TEXT), ("empty.txt", "")] {
        repo.write_file(name, text);
    }
    git_in(repo.workdir(), &["add", "-A"]);
    git_in(repo.workdir(), &["update-index", "--chmod=+x", "run.sh"]);
    git_in(repo.workdir(), &["commit", "-qm", "first"]);
    // Where the disk has executable bits, `run.sh` gets its own.
    git_in(repo.workdir(), &["checkout-index", "-f", "-a"]);
    repo
}

/// `path` in the index as `<mode> <blob>`, or nothing.
fn index_entry(repo: &TestRepo, path: &str) -> Option<String> {
    let listing = git_text(repo, &["ls-files", "-s", "--", path]);
    let (entry, _) = listing.split_once(" 0\t")?;
    Some(entry.to_string())
}

fn git_text(repo: &TestRepo, args: &[&str]) -> String {
    run_git_stdout(repo.workdir().to_str().expect("utf-8 path"), args).expect("git")
}

fn entry(mode: &str, text: &str) -> Option<String> {
    let id = gix::objs::compute_hash(gix::hash::Kind::Sha1, gix::objs::Kind::Blob, text.as_bytes());
    Some(format!("{mode} {}", id))
}

fn remove(repo: &TestRepo, path: &str) {
    std::fs::remove_file(repo.workdir().join(path)).expect("removed");
}

/// The one hunk the app shows for `path`.
fn only_hunk(repo: &TestRepo, path: &str, place: FileDisposition) -> Hunk {
    let mut patch = repo.adapter().file_patch(path, place).expect("patch");
    assert_eq!(patch.hunks.len(), 1, "{path} has one hunk");
    patch.hunks.remove(0)
}

fn stage(repo: &TestRepo, path: &str, place: FileDisposition) {
    repo.adapter().stage_hunk(path, &only_hunk(repo, path, place)).expect("stage hunk");
}

fn discard(repo: &TestRepo, path: &str, place: FileDisposition) {
    repo.adapter().discard_hunk(path, &only_hunk(repo, path, place), place).expect("discard hunk");
}

// -- Into the index ---------------------------------------------------------

#[test]
fn staging_an_untracked_files_hunk_adds_the_file() {
    let repo = repo();
    repo.write_file("new.txt", TEXT);
    stage(&repo, "new.txt", FileDisposition::Untracked);
    assert_eq!(index_entry(&repo, "new.txt"), entry("100644", TEXT));
}

#[test]
fn staging_a_deleted_files_hunk_removes_it_from_the_index() {
    let repo = repo();
    for name in ["a.txt", "run.sh"] {
        remove(&repo, name);
        stage(&repo, name, FileDisposition::Unstaged);
        assert_eq!(index_entry(&repo, name), None, "{name}");
    }
}

#[test]
fn staging_the_hunk_that_empties_a_file_keeps_it_empty_in_the_index() {
    let repo = repo();
    repo.write_file("a.txt", "");
    stage(&repo, "a.txt", FileDisposition::Unstaged);
    assert_eq!(index_entry(&repo, "a.txt"), Some(format!("100644 {EMPTY_BLOB}")));
}

#[test]
fn staging_the_hunk_that_fills_an_empty_file() {
    let repo = repo();
    repo.write_file("empty.txt", TEXT);
    stage(&repo, "empty.txt", FileDisposition::Unstaged);
    assert_eq!(index_entry(&repo, "empty.txt"), entry("100644", TEXT));
}

#[test]
fn staging_the_hunk_of_a_file_added_without_its_content() {
    let repo = repo();
    repo.write_file("new.txt", TEXT);
    git_in(repo.workdir(), &["add", "--intent-to-add", "new.txt"]);
    stage(&repo, "new.txt", FileDisposition::Unstaged);
    assert_eq!(index_entry(&repo, "new.txt"), entry("100644", TEXT));
    assert_eq!(git_text(&repo, &["diff", "--cached", "--name-only"]), "new.txt");
}

#[test]
fn staging_a_hunk_of_an_executable_file_keeps_it_executable() {
    let repo = repo();
    for text in ["one\n", ""] {
        repo.write_file("run.sh", text);
        stage(&repo, "run.sh", FileDisposition::Unstaged);
        assert_eq!(index_entry(&repo, "run.sh"), entry("100755", text));
    }
}

#[test]
fn staging_a_deleted_file_a_folder_replaced_removes_it_from_the_index() {
    let repo = repo();
    remove(&repo, "a.txt");
    std::fs::create_dir(repo.workdir().join("a.txt")).expect("a folder");
    repo.write_file("a.txt/inner.txt", TEXT);
    stage(&repo, "a.txt", FileDisposition::Unstaged);
    assert_eq!(index_entry(&repo, "a.txt"), None);
}

/// git will not hold a file beside a folder of the same name, so the folder's files go first.
#[test]
fn a_file_that_replaced_a_folder_is_not_staged_over_it_and_can_be_discarded() {
    let repo = repo();
    std::fs::create_dir(repo.workdir().join("dir")).expect("a folder");
    repo.write_file("dir/inner.txt", "inner\n");
    git_in(repo.workdir(), &["add", "dir"]);
    std::fs::remove_dir_all(repo.workdir().join("dir")).expect("removed");
    repo.write_file("dir", TEXT);
    let hunk = only_hunk(&repo, "dir", FileDisposition::Untracked);
    assert!(repo.adapter().stage_hunk("dir", &hunk).is_err());
    assert_eq!(index_entry(&repo, "dir/inner.txt"), entry("100644", "inner\n"));
    discard(&repo, "dir", FileDisposition::Untracked);
    assert!(!repo.workdir().join("dir").exists());
}

#[cfg(unix)]
#[test]
fn staging_an_untracked_executable_takes_its_mode_unless_the_repository_ignores_modes() {
    use std::os::unix::fs::PermissionsExt;
    let repo = repo();
    for (name, ignored, mode) in [("new.sh", "true", "100755"), ("other.sh", "false", "100644")] {
        git_in(repo.workdir(), &["config", "core.fileMode", ignored]);
        repo.write_file(name, TEXT);
        let executable = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(repo.workdir().join(name), executable).expect("executable");
        stage(&repo, name, FileDisposition::Untracked);
        assert_eq!(index_entry(&repo, name), entry(mode, TEXT), "{name}");
    }
}

// -- Out of the index -------------------------------------------------------

#[test]
fn unstaging_a_new_files_hunk_leaves_it_untracked() {
    let repo = repo();
    repo.write_file("new.txt", TEXT);
    git_in(repo.workdir(), &["add", "new.txt"]);
    discard(&repo, "new.txt", FileDisposition::Staged);
    assert_eq!(index_entry(&repo, "new.txt"), None);
    assert_eq!(repo.read_file("new.txt").as_deref(), Some(TEXT));
}

#[test]
fn unstaging_a_new_files_hunk_before_the_first_commit() {
    let repo = TestRepo::new();
    repo.write_file("new.txt", TEXT);
    git_in(repo.workdir(), &["add", "new.txt"]);
    discard(&repo, "new.txt", FileDisposition::Staged);
    assert_eq!(index_entry(&repo, "new.txt"), None);
}

#[test]
fn unstaging_a_new_executable_files_hunk() {
    let repo = repo();
    repo.write_file("new.sh", TEXT);
    git_in(repo.workdir(), &["add", "new.sh"]);
    git_in(repo.workdir(), &["update-index", "--chmod=+x", "new.sh"]);
    discard(&repo, "new.sh", FileDisposition::Staged);
    assert_eq!(index_entry(&repo, "new.sh"), None);
}

#[test]
fn unstaging_a_deleted_files_hunk_puts_it_back_in_the_index_with_its_mode() {
    let repo = repo();
    for (name, mode) in [("a.txt", "100644"), ("run.sh", "100755")] {
        git_in(repo.workdir(), &["rm", "-q", "--", name]);
        discard(&repo, name, FileDisposition::Staged);
        assert_eq!(index_entry(&repo, name), entry(mode, TEXT), "{name}");
        assert_eq!(repo.read_file(name), None, "the disk is left alone");
    }
}

#[test]
fn unstaging_the_hunk_that_empties_or_fills_a_file() {
    let repo = repo();
    repo.write_file("a.txt", "");
    repo.write_file("empty.txt", TEXT);
    git_in(repo.workdir(), &["add", "-A"]);
    discard(&repo, "a.txt", FileDisposition::Staged);
    discard(&repo, "empty.txt", FileDisposition::Staged);
    assert_eq!(index_entry(&repo, "a.txt"), entry("100644", TEXT));
    assert_eq!(index_entry(&repo, "empty.txt"), Some(format!("100644 {EMPTY_BLOB}")));
}

// -- Out of the working tree ------------------------------------------------

#[test]
fn discarding_an_untracked_files_hunk_deletes_the_file() {
    let repo = repo();
    repo.write_file("new.txt", TEXT);
    discard(&repo, "new.txt", FileDisposition::Untracked);
    assert_eq!(repo.read_file("new.txt"), None);
}

#[test]
fn discarding_a_deleted_files_hunk_writes_the_file_again() {
    let repo = repo();
    for name in ["a.txt", "run.sh"] {
        remove(&repo, name);
        discard(&repo, name, FileDisposition::Unstaged);
        assert_eq!(repo.read_file(name).as_deref(), Some(TEXT), "{name}");
    }
    git_in(repo.workdir(), &["update-index", "-q", "--refresh"]);
    assert_eq!(git_text(&repo, &["status", "--porcelain"]), "", "the modes are back too");
}

#[test]
fn discarding_the_hunk_that_empties_or_fills_a_file() {
    let repo = repo();
    repo.write_file("a.txt", "");
    repo.write_file("empty.txt", TEXT);
    discard(&repo, "a.txt", FileDisposition::Unstaged);
    discard(&repo, "empty.txt", FileDisposition::Unstaged);
    assert_eq!(repo.read_file("a.txt").as_deref(), Some(TEXT));
    assert_eq!(repo.read_file("empty.txt").as_deref(), Some(""));
}

/// The file changed after its hunk was shown: git finds that the hunk is not all of it.
#[test]
fn a_whole_file_hunk_that_is_out_of_date_is_refused() {
    let repo = repo();
    repo.write_file("new.txt", TEXT);
    let hunk = only_hunk(&repo, "new.txt", FileDisposition::Untracked);
    repo.write_file("new.txt", "one\ntwo\nthree\n");
    assert!(repo.adapter().discard_hunk("new.txt", &hunk, FileDisposition::Untracked).is_err());
    assert_eq!(repo.read_file("new.txt").as_deref(), Some("one\ntwo\nthree\n"));

    remove(&repo, "a.txt");
    let hunk = only_hunk(&repo, "a.txt", FileDisposition::Unstaged);
    repo.write_file("a.txt", "one\ntwo\nthree\n");
    git_in(repo.workdir(), &["add", "a.txt"]);
    remove(&repo, "a.txt");
    assert!(repo.adapter().stage_hunk("a.txt", &hunk).is_err());
    assert_eq!(index_entry(&repo, "a.txt"), entry("100644", "one\ntwo\nthree\n"));
}

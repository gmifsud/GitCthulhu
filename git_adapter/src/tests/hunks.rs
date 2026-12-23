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

pub(super) fn git_text(repo: &TestRepo, args: &[&str]) -> String {
    run_git_stdout(repo.workdir().to_str().expect("utf-8 path"), args).expect("git")
}

fn entry(mode: &str, text: impl AsRef<[u8]>) -> Option<String> {
    let id = gix::objs::compute_hash(gix::hash::Kind::Sha1, gix::objs::Kind::Blob, text.as_ref()).expect("hash");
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

// -- Line ends, byte for byte -----------------------------------------------

/// Commit `before`, write `after`, then stage, unstage and discard the one hunk between them
/// (`None`: no such file). Each must leave exactly the bytes of one side or the other. With
/// `autocrlf` the disk has CRLF where the index has LF.
fn every_way(autocrlf: bool, before: Option<&str>, after: Option<&str>) {
    every_way_in_bytes(autocrlf, before.map(str::as_bytes), after.map(str::as_bytes));
}

fn every_way_in_bytes(autocrlf: bool, before: Option<&[u8]>, after: Option<&[u8]>) {
    let repo = repo();
    let on_disk = repo.workdir().join("ends.txt");
    let write = |text: &[u8]| std::fs::write(&on_disk, text).expect("written");
    let read = || std::fs::read(&on_disk).ok();
    git_in(repo.workdir(), &["config", "core.autocrlf", if autocrlf { "true" } else { "false" }]);
    let path = "ends.txt";
    if let Some(text) = before {
        write(text);
        git_in(repo.workdir(), &["add", path]);
        git_in(repo.workdir(), &["commit", "-qm", "before"]);
    }
    match after {
        Some(text) => write(text),
        None => remove(&repo, path),
    }
    let stored = |text: Option<&[u8]>| {
        let mut bytes = text?.to_vec();
        if autocrlf {
            // Every CR in these texts is part of a CRLF.
            bytes.retain(|byte| *byte != b'\r');
        }
        entry("100644", bytes)
    };
    let shown = |text: Option<&[u8]>| text.map(|text| text.escape_ascii().to_string());
    let place = if before.is_some() { FileDisposition::Unstaged } else { FileDisposition::Untracked };
    let case = format!("{:?} to {:?}, autocrlf {autocrlf}", shown(before), shown(after));

    let hunk = only_hunk(&repo, path, place);
    for line in &hunk.lines {
        assert!(!line.text.contains('\r'), "{case}: {line:?} would show its line end");
    }
    repo.adapter().stage_hunk(path, &hunk).unwrap_or_else(|error| panic!("stage {case}: {error:?}"));
    assert_eq!(index_entry(&repo, path), stored(after), "staged {case}");

    let staged = only_hunk(&repo, path, FileDisposition::Staged);
    repo.adapter()
        .discard_hunk(path, &staged, FileDisposition::Staged)
        .unwrap_or_else(|error| panic!("unstage {case}: {error:?}"));
    assert_eq!(index_entry(&repo, path), stored(before), "unstaged {case}");
    assert_eq!(read().as_deref(), after, "unstaging leaves the disk: {case}");

    repo.adapter()
        .discard_hunk(path, &hunk, place)
        .unwrap_or_else(|error| panic!("discard {case}: {error:?}"));
    assert_eq!(read().as_deref(), before, "discarded {case}");
}

/// No last newline, CRLF, and both.
const ENDS: [&str; 3] = ["one\ntwo", "one\r\ntwo\r\n", "one\r\ntwo"];

#[test]
fn a_changed_line_keeps_the_files_line_ends() {
    for text in ENDS {
        every_way(false, Some(text), Some(&text.replace("one", "1")));
        every_way(false, Some(text), Some(&text.replace("two", "2")));
    }
}

#[test]
fn a_deleted_file_keeps_its_line_ends() {
    for text in ENDS {
        every_way(false, Some(text), None);
    }
}

#[test]
fn an_untracked_file_keeps_its_line_ends() {
    for text in ENDS {
        every_way(false, None, Some(text));
    }
}

#[test]
fn text_appended_to_a_file_of_lf_lines_keeps_its_own_line_ends() {
    for text in ENDS {
        every_way(false, Some("zero\n"), Some(&format!("zero\n{text}")));
    }
}

#[test]
fn a_hunk_that_changes_only_line_ends() {
    every_way(false, Some("one\ntwo"), Some("one\ntwo\n"));
    every_way(false, Some("one\ntwo\n"), Some("one\r\ntwo\r\n"));
}

/// git's answer ends with the hunk's last line, so nothing may trim that answer.
#[test]
fn a_hunk_that_ends_in_blanks_keeps_them() {
    every_way(false, Some("one\n\n"), Some("1\n\n"));
    every_way(false, Some("one\n"), Some("one\ntwo \t\n"));
    every_way(false, Some("one\r\n\r\n"), Some("1\r\n\r\n"));
}

#[test]
fn with_autocrlf_the_index_gets_lf_and_the_disk_keeps_crlf() {
    for text in ["one\r\ntwo\r\n", "one\r\ntwo"] {
        every_way(true, None, Some(text));
        every_way(true, Some(text), None);
        every_way(true, Some(text), Some(&text.replace("one", "1")));
        every_way(true, Some(text), Some(&text.replace("two", "2")));
    }
}

/// Latin-1 text: `\xe9` alone is no UTF-8, so what is shown for it is not what the file holds.
#[test]
fn text_that_is_not_utf_8_keeps_its_bytes() {
    /// A file's bytes before and after; `None` where it does not exist.
    type Change<'a> = (Option<&'a [u8]>, Option<&'a [u8]>);
    let changes: [Change; 5] = [
        (None, Some(b"caf\xe9\ntwo\n")),
        (Some(b"caf\xe9\ntwo\n"), None),
        (Some(b"caf\xe9\ntwo\n"), Some(b"caf\xe8\ntwo\n")),
        (Some(b"caf\xe9\ntwo\n"), Some(b"caf\xe9\n2\n")),
        (Some(b"one\n"), Some(b"one\ncaf\xe9")),
    ];
    for (before, after) in changes {
        every_way_in_bytes(false, before, after);
    }
    every_way_in_bytes(true, None, Some(b"caf\xe9\r\ntwo\r\n"));
    every_way_in_bytes(true, Some(b"caf\xe9\r\ntwo\r\n"), Some(b"caf\xe9\r\n2\r\n"));
}

/// git converts no line ends in a file whose index text has CRLF already.
#[test]
fn with_autocrlf_a_file_committed_with_crlf_keeps_it_in_the_index() {
    let repo = repo();
    repo.write_file("a.txt", "one\r\ntwo\r\n");
    git_in(repo.workdir(), &["commit", "-qam", "crlf"]);
    git_in(repo.workdir(), &["config", "core.autocrlf", "true"]);
    repo.write_file("a.txt", "one\r\n2\r\n");
    let hunk = only_hunk(&repo, "a.txt", FileDisposition::Unstaged);
    stage(&repo, "a.txt", FileDisposition::Unstaged);
    assert_eq!(index_entry(&repo, "a.txt"), entry("100644", "one\r\n2\r\n"));
    discard(&repo, "a.txt", FileDisposition::Staged);
    assert_eq!(index_entry(&repo, "a.txt"), entry("100644", "one\r\ntwo\r\n"));
    repo.adapter().discard_hunk("a.txt", &hunk, FileDisposition::Unstaged).expect("discard hunk");
    assert_eq!(repo.read_file("a.txt").as_deref(), Some("one\r\ntwo\r\n"));
}

/// `.gitattributes` has the last word, as it has for `git add`.
#[test]
fn an_untracked_files_hunk_is_stored_as_its_attributes_say() {
    let repo = repo();
    repo.write_file(".gitattributes", "*.raw -text\n*.txt text\n");
    for (autocrlf, name, stored) in [("true", "new.raw", "one\r\n"), ("false", "new.txt", "one\n")] {
        git_in(repo.workdir(), &["config", "core.autocrlf", autocrlf]);
        repo.write_file(name, "one\r\n");
        stage(&repo, name, FileDisposition::Untracked);
        assert_eq!(index_entry(&repo, name), entry("100644", stored), "{name}");
    }
}

#[test]
fn a_diff_can_leave_out_lines_whose_line_end_alone_changed() {
    let repo = repo();
    let adapter = repo.adapter();
    let changed = |patch: &Patch| -> Vec<String> {
        let lines = patch.hunks.iter().flat_map(|hunk| &hunk.lines);
        lines.filter(|line| line.kind != core_domain::DiffLineKind::Context).map(|line| line.text.trim_end().to_string()).collect()
    };
    let (show, ignore) = (LineEnds::Show, LineEnds::Ignore);
    repo.write_file("a.txt", "one\r\ntwo\r\n");
    repo.write_file("run.sh", "one\r\n2\r\n");
    for place in [FileDisposition::Unstaged, FileDisposition::Staged] {
        if place == FileDisposition::Staged {
            git_in(repo.workdir(), &["add", "-A"]);
        }
        let of = |path: &str, line_ends| changed(&adapter.file_patch_as(path, place, line_ends).expect("patch"));
        assert_eq!(of("a.txt", show).len(), 4, "every line, twice");
        assert_eq!(of("a.txt", ignore), [""; 0]);
        assert_eq!(of("run.sh", ignore), ["two", "2"], "a line that says something else is still there");
    }
    let compared = |line_ends| changed(&adapter.compare_file_as("run.sh", "HEAD", None, line_ends).expect("compared"));
    assert_eq!((compared(show).len(), compared(ignore).len()), (4, 2));

    git_in(repo.workdir(), &["commit", "-qm", "second"]);
    let head = git_text(&repo, &["rev-parse", "HEAD"]);
    let of = |line_ends| adapter.commit_patch_as(head.trim(), line_ends).expect("patch").iter().map(|patch| changed(patch).len()).sum::<usize>();
    assert_eq!((of(show), of(ignore)), (8, 2));
}

//! Chosen lines of a hunk, staged, unstaged and discarded by git itself.

use core_domain::{HunkBase, LineChoice};

use super::*;

const FILE: &str = "a.txt";

/// A repository whose `HEAD` holds `committed` as [`FILE`], if anything.
fn repo(committed: Option<&str>) -> TestRepo {
    let repo = TestRepo::new();
    git_in(repo.workdir(), &["config", "core.autocrlf", "false"]);
    repo.write_file("other.txt", "other\n");
    if let Some(text) = committed {
        repo.write_file(FILE, text);
    }
    git_in(repo.workdir(), &["add", "-A"]);
    git_in(repo.workdir(), &["commit", "-qm", "first"]);
    repo
}

fn write(repo: &TestRepo, text: Option<&str>) {
    match text {
        Some(text) => {
            repo.write_file(FILE, text);
        }
        None => std::fs::remove_file(repo.workdir().join(FILE)).expect("removed"),
    }
}

fn staged(repo: &TestRepo) -> Option<String> {
    let output = std::process::Command::new("git")
        .current_dir(repo.workdir())
        .args(["show", &format!(":{FILE}")])
        .output()
        .expect("git");
    output.status.success().then(|| String::from_utf8(output.stdout).expect("utf-8"))
}

fn on_disk(repo: &TestRepo) -> Option<String> {
    std::fs::read_to_string(repo.workdir().join(FILE)).ok()
}

/// The lines numbered `old` and `new`, cut out of hunk `at` of the file's diff at `place`.
fn cut(repo: &TestRepo, place: FileDisposition, at: usize, base: HunkBase, old: &[u32], new: &[u32]) -> Hunk {
    let patch = repo.adapter().file_patch(FILE, place).expect("patch");
    let choice = LineChoice { old: old.iter().copied().collect(), new: new.iter().copied().collect() };
    patch.hunks[at].only(&choice, base).expect("a changed line was chosen").hunk
}

fn stage(repo: &TestRepo, place: FileDisposition, old: &[u32], new: &[u32]) {
    let hunk = cut(repo, place, 0, HunkBase::Old, old, new);
    repo.adapter().stage_hunk(FILE, &hunk).expect("staged");
}

/// Unstages at `Staged`, discards anywhere else.
fn take_back(repo: &TestRepo, place: FileDisposition, old: &[u32], new: &[u32]) {
    let hunk = cut(repo, place, 0, HunkBase::New, old, new);
    repo.adapter().discard_hunk(FILE, &hunk, place).expect("taken back");
}

const BEFORE: &str = "top\na\nb\nc\nend\n";
const AFTER: &str = "top\nA\nB\nC\nend\n";

#[test]
fn each_of_three_changed_lines_goes_alone_in_every_direction() {
    for (line, one_new, one_old) in [
        (2, "top\nA\nb\nc\nend\n", "top\na\nB\nC\nend\n"),
        (3, "top\na\nB\nc\nend\n", "top\nA\nb\nC\nend\n"),
        (4, "top\na\nb\nC\nend\n", "top\nA\nB\nc\nend\n"),
    ] {
        let repo = repo(Some(BEFORE));
        write(&repo, Some(AFTER));
        stage(&repo, FileDisposition::Unstaged, &[line], &[line]);
        assert_eq!(staged(&repo).as_deref(), Some(one_new), "staged line {line}");
        assert_eq!(on_disk(&repo).as_deref(), Some(AFTER), "the disk is left alone");

        git_in(repo.workdir(), &["add", FILE]);
        take_back(&repo, FileDisposition::Staged, &[line], &[line]);
        assert_eq!(staged(&repo).as_deref(), Some(one_old), "unstaged line {line}");
        assert_eq!(on_disk(&repo).as_deref(), Some(AFTER), "the disk is left alone");

        git_in(repo.workdir(), &["reset", "-q"]);
        take_back(&repo, FileDisposition::Unstaged, &[line], &[line]);
        assert_eq!(on_disk(&repo).as_deref(), Some(one_old), "discarded line {line}");
        assert_eq!(staged(&repo).as_deref(), Some(BEFORE), "the index is left alone");
    }
}

#[test]
fn a_removal_or_an_addition_alone() {
    let repo = repo(Some(BEFORE));
    write(&repo, Some(AFTER));
    stage(&repo, FileDisposition::Unstaged, &[3], &[]);
    assert_eq!(staged(&repo).as_deref(), Some("top\na\nc\nend\n"));
    git_in(repo.workdir(), &["reset", "-q"]);
    stage(&repo, FileDisposition::Unstaged, &[], &[3]);
    assert_eq!(staged(&repo).as_deref(), Some("top\na\nb\nB\nc\nend\n"));
}

#[test]
fn lines_of_a_new_file() {
    let repo = repo(None);
    write(&repo, Some("a\nb\nc\n"));
    stage(&repo, FileDisposition::Untracked, &[], &[2]);
    assert_eq!(staged(&repo).as_deref(), Some("b\n"));

    git_in(repo.workdir(), &["add", FILE]);
    take_back(&repo, FileDisposition::Staged, &[], &[2]);
    assert_eq!(staged(&repo).as_deref(), Some("a\nc\n"), "still a new file, with the rest");

    git_in(repo.workdir(), &["reset", "-q"]);
    take_back(&repo, FileDisposition::Untracked, &[], &[2]);
    assert_eq!(on_disk(&repo).as_deref(), Some("a\nc\n"));
    assert_eq!(staged(&repo), None, "still untracked");
}

#[test]
fn lines_of_a_deleted_file() {
    let repo = repo(Some("a\nb\nc\n"));
    write(&repo, None);
    stage(&repo, FileDisposition::Unstaged, &[2], &[]);
    assert_eq!(staged(&repo).as_deref(), Some("a\nc\n"));

    git_in(repo.workdir(), &["reset", "-q"]);
    take_back(&repo, FileDisposition::Unstaged, &[2], &[]);
    assert_eq!(on_disk(&repo).as_deref(), Some("b\n"), "the chosen line is back, in a file of its own");

    write(&repo, None);
    git_in(repo.workdir(), &["add", "-A"]);
    take_back(&repo, FileDisposition::Staged, &[2], &[]);
    assert_eq!(staged(&repo).as_deref(), Some("b\n"));
}

#[test]
fn a_line_added_after_a_last_line_without_a_newline_is_not_joined_to_it() {
    let repo = repo(Some("a\nb"));
    write(&repo, Some("a\nb\nc"));
    stage(&repo, FileDisposition::Unstaged, &[], &[3]);
    assert_eq!(staged(&repo).as_deref(), Some("a\nb\nc"));
    take_back(&repo, FileDisposition::Staged, &[], &[3]);
    assert_eq!(staged(&repo).as_deref(), Some("a\nb\n"), "`b` keeps the newline it was given");
}

#[test]
fn windows_line_ends_are_kept() {
    let crlf = |text: &str| text.replace('\n', "\r\n");
    let repo = repo(Some(&crlf(BEFORE)));
    write(&repo, Some(&crlf(AFTER)));
    stage(&repo, FileDisposition::Unstaged, &[3], &[3]);
    assert_eq!(staged(&repo), Some(crlf("top\na\nB\nc\nend\n")));
    take_back(&repo, FileDisposition::Unstaged, &[2], &[2]);
    assert_eq!(on_disk(&repo), Some(crlf("top\na\nB\nC\nend\n")));
}

#[test]
fn with_autocrlf_the_index_gets_lf_and_the_disk_keeps_crlf() {
    let crlf = |text: &str| text.replace('\n', "\r\n");
    let repo = repo(Some(BEFORE));
    git_in(repo.workdir(), &["config", "core.autocrlf", "true"]);
    write(&repo, Some(&crlf(AFTER)));
    stage(&repo, FileDisposition::Unstaged, &[3], &[3]);
    assert_eq!(staged(&repo).as_deref(), Some("top\na\nB\nc\nend\n"));
    take_back(&repo, FileDisposition::Unstaged, &[2], &[2]);
    assert_eq!(on_disk(&repo), Some(crlf("top\na\nB\nC\nend\n")));
}

/// Twenty equal blocks: only a hunk's line numbers say which one is meant. The first hunk adds as
/// many lines as a block has, so numbers from the wrong side name the block next door.
#[test]
fn lines_among_repeated_text_go_where_they_were_chosen() {
    let block = |line: &str| format!("{{\n  one\n  {line}\n  two\n}}\n");
    let before = block("x").repeat(20);
    let after = format!("n1\nn2\nn3\nn4\nn5\n{}{}{}", block("x").repeat(10), block("y"), block("x").repeat(9));
    let repo = repo(Some(&before));
    write(&repo, Some(&after));
    let changed = |text: &str, wanted: &str| text.lines().position(|line| line.trim() == wanted);

    let place = FileDisposition::Unstaged;
    let patch = repo.adapter().file_patch(FILE, place).expect("patch");
    assert_eq!(patch.hunks.len(), 2, "{patch:?}");
    let (old, new) = (53, 58);
    let hunk = cut(&repo, place, 1, HunkBase::Old, &[old], &[new]);
    repo.adapter().stage_hunk(FILE, &hunk).expect("staged");
    assert_eq!(changed(&staged(&repo).expect("staged"), "y"), Some(old as usize - 1), "in the block it was chosen in");

    git_in(repo.workdir(), &["reset", "-q"]);
    let hunk = cut(&repo, place, 1, HunkBase::New, &[old], &[new]);
    repo.adapter().discard_hunk(FILE, &hunk, place).expect("discarded");
    let disk = on_disk(&repo).expect("there");
    assert_eq!((changed(&disk, "y"), changed(&disk, "n1")), (None, Some(0)));
}

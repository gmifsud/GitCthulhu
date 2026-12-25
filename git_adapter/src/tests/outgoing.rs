//! The Outgoing window's reads, on real repositories: what a branch would push, and the two
//! versions of a file that a selection of its commits compares.

use core_domain::{outgoing_comparison, outgoing_files, DiffLineKind, FileStatus, LineEnd, Outgoing, OutgoingBasis, OutgoingCommit, OutgoingDiff, OutgoingFile, OutgoingOpener, OutgoingReads, OutgoingSide};

use super::*;

fn adapter_at(dir: &std::path::Path) -> GitoxideAdapter {
    GitoxideAdapter::new(dir.to_str().expect("utf-8 path"))
}

/// A clone of a repository with one commit, `first`, which is therefore on `origin/main`.
fn clone_with_one_commit() -> (TestRepo, tempfile::TempDir) {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    let clone = cloned_from(&origin);
    (origin, clone)
}

fn subjects(outgoing: &Outgoing) -> Vec<&str> {
    outgoing.commits.iter().map(|commit| commit.summary.as_str()).collect()
}

/// `(status, path, old path)` of each file, for short assertions.
fn files(commit: &OutgoingCommit) -> Vec<(FileStatus, &str, Option<&str>)> {
    commit.files.iter().map(|file| (file.status, file.path.as_str(), file.old_path.as_deref())).collect()
}

fn side(revision: &str, path: &str) -> OutgoingSide {
    OutgoingSide { revision: revision.to_string(), path: path.to_string() }
}

fn texts(diff: &OutgoingDiff) -> (Option<&str>, Option<&str>) {
    match &diff.texts {
        DiffTexts::Text { left, right } => (left.as_deref(), right.as_deref()),
        other => panic!("expected text, got {other:?}"),
    }
}

/// Forty lines, so a changed one leaves a rename easy for git to see.
fn long_text(last: &str) -> String {
    (0..40).map(|line| format!("line {line}\n")).collect::<String>() + last
}

fn write_bytes(dir: &std::path::Path, name: &str, bytes: &[u8], message: &str) {
    std::fs::write(dir.join(name), bytes).expect("write file");
    git_in(dir, &["add", name]);
    git_in(dir, &["-c", "commit.gpgsign=false", "commit", "-m", message]);
}

#[test]
fn lists_what_the_upstream_lacks() {
    let (_origin, clone) = clone_with_one_commit();
    let base = head_at(clone.path()).to_string();
    commit_file(clone.path(), "b.txt", "b\n", "second");
    let second = head_at(clone.path()).to_string();
    commit_file(clone.path(), "a.txt", "one\ntwo\n", "third");
    let third = head_at(clone.path()).to_string();

    let outgoing = adapter_at(clone.path()).outgoing(None).expect("read");

    assert_eq!(outgoing.branch.as_deref(), Some("main"));
    assert_eq!(outgoing.basis, OutgoingBasis::Upstream { name: "origin/main".to_string() });
    assert!(!outgoing.cut);
    assert_eq!(subjects(&outgoing), vec!["third", "second"], "newest first, and not what origin has");
    let newest = &outgoing.commits[0];
    assert_eq!((newest.id.as_str(), &newest.parent_ids), (third.as_str(), &vec![second.clone()]));
    assert_eq!(newest.author, "Test Author");
    assert!(newest.time > 1_600_000_000, "{}", newest.time);
    assert_eq!(files(newest), vec![(FileStatus::Modified, "a.txt", None)]);
    let older = &outgoing.commits[1];
    assert_eq!((older.id.as_str(), &older.parent_ids), (second.as_str(), &vec![base]), "a parent may lie outside the list");
    assert_eq!(files(older), vec![(FileStatus::Added, "b.txt", None)]);
}

#[test]
fn a_branch_level_with_its_upstream_has_nothing_outgoing() {
    let (_origin, clone) = clone_with_one_commit();

    let outgoing = adapter_at(clone.path()).outgoing(None).expect("read");

    assert_eq!(outgoing.basis, OutgoingBasis::Upstream { name: "origin/main".to_string() });
    assert!(outgoing.commits.is_empty() && !outgoing.cut);
}

#[test]
fn no_upstream_lists_commits_on_no_remote() {
    let (_origin, clone) = clone_with_one_commit();
    git_in(clone.path(), &["checkout", "-q", "-b", "topic"]);
    commit_file(clone.path(), "b.txt", "b\n", "on topic");

    let outgoing = adapter_at(clone.path()).outgoing(None).expect("read");

    assert_eq!(outgoing.branch.as_deref(), Some("topic"));
    assert_eq!(outgoing.basis, OutgoingBasis::NoRemote);
    assert_eq!(subjects(&outgoing), vec!["on topic"], "first is on origin/main, so it is not outgoing");
}

#[test]
fn a_repository_without_remotes_lists_its_commits() {
    let repo = TestRepo::new();
    commit_file(repo.workdir(), "a.txt", "one\n", "first");
    commit_file(repo.workdir(), "a.txt", "two\n", "second");

    let outgoing = repo.adapter().outgoing(None).expect("read");

    assert_eq!(outgoing.basis, OutgoingBasis::NoRemote);
    assert_eq!(subjects(&outgoing), vec!["second", "first"]);
    assert!(!outgoing.cut);
}

/// The upstream is still named in the configuration, but its branch is no longer there.
#[test]
fn a_gone_upstream_falls_back_to_no_remote() {
    let (origin, clone) = clone_with_one_commit();
    git_in(clone.path(), &["checkout", "-q", "-b", "topic", "--track", "origin/main"]);
    commit_file(clone.path(), "b.txt", "b\n", "on topic");
    git_in(clone.path(), &["update-ref", "-d", &format!("refs/remotes/origin/{}", origin.head_branch())]);

    let outgoing = adapter_at(clone.path()).outgoing(None).expect("read");

    assert_eq!(outgoing.basis, OutgoingBasis::NoRemote);
    assert_eq!(subjects(&outgoing), vec!["on topic", "first"], "no remote branch holds either now");
}

#[test]
fn another_branch_is_listed_without_checking_it_out() {
    let (_origin, clone) = clone_with_one_commit();
    git_in(clone.path(), &["checkout", "-q", "-b", "feature"]);
    commit_file(clone.path(), "f.txt", "f\n", "feature work");
    git_in(clone.path(), &["checkout", "-q", "main"]);
    commit_file(clone.path(), "m.txt", "m\n", "main work");
    let adapter = adapter_at(clone.path());

    let outgoing = adapter.outgoing(Some("feature")).expect("read");

    assert_eq!(outgoing.branch.as_deref(), Some("feature"));
    assert_eq!(outgoing.basis, OutgoingBasis::NoRemote);
    assert_eq!(subjects(&outgoing), vec!["feature work"]);
    let head = gix::open(clone.path()).expect("open").head_name().expect("head").expect("on a branch");
    assert_eq!(head.shorten().to_string(), "main", "the checkout did not move");
    assert_eq!(subjects(&adapter.outgoing(Some("main")).expect("read")), vec!["main work"], "a named branch has its own upstream");

    for bad in ["missing", "-x", "main..feature", "feature:f.txt", ":1", "two words", ""] {
        assert!(adapter.outgoing(Some(bad)).is_err(), "{bad:?} is no branch to list");
    }
}

#[test]
fn a_detached_head_lists_commits_on_no_remote() {
    let (_origin, clone) = clone_with_one_commit();
    git_in(clone.path(), &["checkout", "-q", "--detach"]);
    commit_file(clone.path(), "b.txt", "b\n", "detached work");

    let outgoing = adapter_at(clone.path()).outgoing(None).expect("read");

    assert_eq!(outgoing.branch, None);
    assert_eq!(outgoing.basis, OutgoingBasis::NoRemote);
    assert_eq!(subjects(&outgoing), vec!["detached work"]);
}

#[test]
fn an_unborn_head_has_nothing_outgoing() {
    let repo = TestRepo::new();

    let outgoing = repo.adapter().outgoing(None).expect("read");

    assert_eq!(outgoing, Outgoing { branch: Some("main".to_string()), basis: OutgoingBasis::NoRemote, cut: false, commits: Vec::new() });
}

#[test]
fn the_list_is_cut_at_the_limit() {
    let repo = TestRepo::new();
    for name in ["one", "two", "three", "four"] {
        commit_file(repo.workdir(), "a.txt", name, name);
    }
    let adapter = repo.adapter();

    let cut = adapter.outgoing_up_to(None, 3).expect("read");
    assert!(cut.cut);
    assert_eq!(subjects(&cut), vec!["four", "three", "two"], "the oldest is the one left out");

    let whole = adapter.outgoing_up_to(None, 4).expect("read");
    assert!(!whole.cut, "exactly the limit is not cut");
    assert_eq!(whole.commits.len(), 4);
}

/// `main` and `side` each add a file, and `main` then merges `side`.
fn merged_repo() -> TestRepo {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "one\n", "first");
    git_in(&dir, &["checkout", "-q", "-b", "side"]);
    commit_file(&dir, "s.txt", "side\n", "on side");
    git_in(&dir, &["checkout", "-q", "main"]);
    commit_file(&dir, "m.txt", "main\n", "on main");
    git_in(&dir, &["-c", "commit.gpgsign=false", "merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    repo
}

#[test]
fn a_merge_lists_its_files_against_its_first_parent() {
    let repo = merged_repo();

    let outgoing = repo.adapter().outgoing(None).expect("read");

    let merge = &outgoing.commits[0];
    assert_eq!(merge.summary, "merge side");
    assert_eq!(merge.parent_ids.len(), 2);
    let parent_subject = |parent: &String| outgoing.commits.iter().find(|commit| &commit.id == parent).expect("listed").summary.clone();
    assert_eq!(merge.parent_ids.iter().map(parent_subject).collect::<Vec<_>>(), vec!["on main", "on side"], "first parent first");
    assert_eq!(files(merge), vec![(FileStatus::Added, "s.txt", None)], "what the merge brought to main, not what main had");
    assert_eq!(outgoing.commits.len(), 4);
    assert_eq!(subjects(&outgoing)[3], "first", "every child is before its parents");
}

#[test]
fn a_root_commit_lists_its_files_as_added() {
    let repo = TestRepo::new();
    commit_file(repo.workdir(), "a.txt", "one\n", "first");

    let outgoing = repo.adapter().outgoing(None).expect("read");

    assert_eq!(outgoing.commits.len(), 1);
    assert!(outgoing.commits[0].parent_ids.is_empty());
    assert_eq!(files(&outgoing.commits[0]), vec![(FileStatus::Added, "a.txt", None)]);
}

#[test]
fn a_rename_carries_its_old_path() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "old.txt", &long_text("end\n"), "first");
    git_in(&dir, &["mv", "old.txt", "new.txt"]);
    commit_file(&dir, "new.txt", &long_text("END\n"), "rename and edit");
    commit_file(&dir, "gone.txt", "x\n", "add");
    git_in(&dir, &["rm", "-q", "gone.txt"]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "delete"]);

    let outgoing = repo.adapter().outgoing(None).expect("read");

    assert_eq!(subjects(&outgoing), vec!["delete", "add", "rename and edit", "first"]);
    assert_eq!(files(&outgoing.commits[2]), vec![(FileStatus::Renamed, "new.txt", Some("old.txt"))]);
    assert_eq!(files(&outgoing.commits[0]), vec![(FileStatus::Deleted, "gone.txt", None)]);
}

#[test]
fn names_with_spaces_and_accents_survive() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    std::fs::create_dir_all(dir.join("mes documents")).expect("folder");
    commit_file(&dir, "mes documents/résumé final.txt", "un\n", "Ajoute le résumé — « final »");
    git_in(&dir, &["mv", "mes documents/résumé final.txt", "mes documents/résumé d'été.txt"]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "Renomme"]);

    let outgoing = repo.adapter().outgoing(None).expect("read");

    assert_eq!(subjects(&outgoing), vec!["Renomme", "Ajoute le résumé — « final »"]);
    assert_eq!(files(&outgoing.commits[1]), vec![(FileStatus::Added, "mes documents/résumé final.txt", None)]);
    assert_eq!(files(&outgoing.commits[0]), vec![(FileStatus::Renamed, "mes documents/résumé d'été.txt", Some("mes documents/résumé final.txt"))]);

    // And the names read back as files.
    let adapter = repo.adapter();
    let (new, old) = (&outgoing.commits[0], &outgoing.commits[1]);
    let diff = adapter
        .outgoing_diff(Some(&side(&old.id, "mes documents/résumé final.txt")), Some(&side(&new.id, "mes documents/résumé d'été.txt")))
        .expect("read");
    assert_eq!(texts(&diff), (Some("un\n"), Some("un\n")));
    assert!(diff.hunks.is_empty(), "the same text under two names");
}

#[test]
fn diff_of_two_revisions_gives_texts_and_hunks() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "one\ntwo\nthree\n", "first");
    let first = head_at(&dir).to_string();
    commit_file(&dir, "a.txt", "one\nTWO\nthree\n", "second");
    git_in(&dir, &["mv", "a.txt", "b.txt"]);
    commit_file(&dir, "b.txt", "one\nTWO\nthree\nfour\n", "third");
    let third = head_at(&dir).to_string();

    // Two revisions that are not neighbours, and a name on each side.
    let diff = repo.adapter().outgoing_diff(Some(&side(&first, "a.txt")), Some(&side(&third, "b.txt"))).expect("read");

    assert_eq!(texts(&diff), (Some("one\ntwo\nthree\n"), Some("one\nTWO\nthree\nfour\n")));
    assert_eq!(diff.hunks.len(), 1);
    assert!(diff.hunks[0].header.starts_with("@@ -1,3 +1,4 @@"), "{}", diff.hunks[0].header);
    let lines: Vec<(DiffLineKind, &str)> = diff.hunks[0].lines.iter().map(|line| (line.kind, line.text.as_str())).collect();
    assert_eq!(
        lines,
        vec![
            (DiffLineKind::Context, "one"),
            (DiffLineKind::Removed, "two"),
            (DiffLineKind::Added, "TWO"),
            (DiffLineKind::Context, "three"),
            (DiffLineKind::Added, "four"),
        ]
    );
}

#[test]
fn an_absent_side_is_absent_not_empty() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "one\ntwo\n", "first");
    commit_file(&dir, "empty.txt", "", "an empty file");
    let head = head_at(&dir).to_string();
    let adapter = repo.adapter();

    let added = adapter.outgoing_diff(None, Some(&side(&head, "a.txt"))).expect("read");
    assert_eq!(texts(&added), (None, Some("one\ntwo\n")));
    assert_eq!(added.hunks.len(), 1);
    assert!(added.hunks[0].lines.iter().all(|line| line.kind == DiffLineKind::Added));

    let deleted = adapter.outgoing_diff(Some(&side(&head, "a.txt")), None).expect("read");
    assert_eq!(texts(&deleted), (Some("one\ntwo\n"), None));
    assert!(deleted.hunks[0].lines.iter().all(|line| line.kind == DiffLineKind::Removed));

    let empty = adapter.outgoing_diff(None, Some(&side(&head, "empty.txt"))).expect("read");
    assert_eq!(texts(&empty), (None, Some("")), "an empty file is there");
    assert!(empty.hunks.is_empty());

    // A side that names a file the revision does not have is absent too.
    let missing = adapter.outgoing_diff(Some(&side(&head, "nowhere.txt")), Some(&side(&head, "a.txt"))).expect("read");
    assert_eq!(texts(&missing), (None, Some("one\ntwo\n")));

    assert!(adapter.outgoing_diff(None, None).is_err(), "nothing to compare");
    for (revision, path) in [("-x", "a.txt"), ("HEAD:a.txt", "a.txt"), (head.as_str(), "../a.txt"), (head.as_str(), ""), ("0000000000000000000000000000000000000000", "a.txt")] {
        assert!(adapter.outgoing_diff(None, Some(&side(revision, path))).is_err(), "{revision:?} {path:?}");
    }
}

#[test]
fn crlf_and_non_utf8_text_keep_their_hunks() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    // Latin-1: the 0xE9 is an e with an acute accent there, and no character at all in UTF-8.
    write_bytes(&dir, "menu.txt", b"un\r\ncaf\xe9\r\ntrois\r\n", "first");
    let first = head_at(&dir).to_string();
    write_bytes(&dir, "menu.txt", b"un\r\ncaf\xe9 noir\r\ntrois\r\n", "second");
    let second = head_at(&dir).to_string();

    let diff = repo.adapter().outgoing_diff(Some(&side(&first, "menu.txt")), Some(&side(&second, "menu.txt"))).expect("read");

    assert_eq!(texts(&diff), (Some("un\r\ncaf\u{FFFD}\r\ntrois\r\n"), Some("un\r\ncaf\u{FFFD} noir\r\ntrois\r\n")));
    assert_eq!(diff.hunks.len(), 1);
    assert!(diff.hunks[0].header.starts_with("@@ -1,3 +1,3 @@"), "{}", diff.hunks[0].header);
    let changed: Vec<(DiffLineKind, &str, LineEnd)> =
        diff.hunks[0].lines.iter().filter(|line| line.kind != DiffLineKind::Context).map(|line| (line.kind, line.text.as_str(), line.end)).collect();
    assert_eq!(changed, vec![(DiffLineKind::Removed, "caf\u{FFFD}", LineEnd::CrLf), (DiffLineKind::Added, "caf\u{FFFD} noir", LineEnd::CrLf)]);
}

#[test]
fn a_binary_file_is_binary() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    write_bytes(&dir, "picture.bin", b"\x89PNG\0\0\x01\x02", "first");
    let first = head_at(&dir).to_string();
    write_bytes(&dir, "picture.bin", b"\x89PNG\0\0\x03\x04", "second");
    let second = head_at(&dir).to_string();

    let diff = repo.adapter().outgoing_diff(Some(&side(&first, "picture.bin")), Some(&side(&second, "picture.bin"))).expect("read");

    assert_eq!(diff, OutgoingDiff { texts: DiffTexts::Binary, hunks: Vec::new() });
}

#[test]
fn a_side_over_the_limit_is_too_large() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "big.txt", "small\n", "first");
    let first = head_at(&dir).to_string();
    commit_file(&dir, "big.txt", &"0123456789abcde\n".repeat(270_000), "second");
    let second = head_at(&dir).to_string();

    let diff = repo.adapter().outgoing_diff(Some(&side(&first, "big.txt")), Some(&side(&second, "big.txt"))).expect("read");

    assert_eq!(diff, OutgoingDiff { texts: DiffTexts::TooLarge, hunks: Vec::new() });
}

/// The list, the rules and the texts together: a file renamed and edited across the selection
/// is one entry, read under its old name on the left and its new name on the right.
#[test]
fn a_renamed_file_compares_through_the_real_reads() {
    let (_origin, clone) = clone_with_one_commit();
    let dir = clone.path();
    commit_file(dir, "old.txt", &long_text("end\n"), "add");
    git_in(dir, &["mv", "old.txt", "new.txt"]);
    commit_file(dir, "new.txt", &long_text("END\n"), "rename");
    commit_file(dir, "new.txt", &long_text("END\nmore\n"), "edit");
    let adapter = adapter_at(dir);
    let outgoing = adapter.outgoing(None).expect("read");
    let ids = |subjects: &[&str]| -> Vec<String> { outgoing.commits.iter().filter(|commit| subjects.contains(&commit.summary.as_str())).map(|commit| commit.id.clone()).collect() };

    // The rename and the edit: the file was there before, under its old name.
    let selected = ids(&["rename", "edit"]);
    let shown = outgoing_files(&outgoing.commits, &selected);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!((shown[0].path.as_str(), shown[0].status, shown[0].old_path.as_deref()), ("new.txt", FileStatus::Renamed, Some("old.txt")));
    let comparison = outgoing_comparison(&outgoing.commits, &selected, "new.txt").expect("changed");
    let diff = adapter.outgoing_diff(comparison.left.as_ref(), comparison.right.as_ref()).expect("read");
    assert_eq!(texts(&diff), (Some(long_text("end\n").as_str()), Some(long_text("END\nmore\n").as_str())));
    assert_eq!(diff.hunks.len(), 1);

    // All three: the selection added it, so there is no left side.
    let all = ids(&["add", "rename", "edit"]);
    assert_eq!(outgoing_files(&outgoing.commits, &all)[0].status, FileStatus::Added);
    let comparison = outgoing_comparison(&outgoing.commits, &all, "new.txt").expect("changed");
    assert_eq!(comparison.left, None);
    let diff = adapter.outgoing_diff(comparison.left.as_ref(), comparison.right.as_ref()).expect("read");
    assert_eq!(texts(&diff).0, None);
}

/// A merge in the range, through the real list: selected without its merge, the commit on the
/// merged-in line is named as left out when the other line's commit is the newer one listed.
#[test]
fn a_real_merge_reports_the_commit_on_the_other_line() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\n", "first");
    git_in(&dir, &["checkout", "-q", "-b", "side"]);
    commit_file(&dir, "a.txt", "one\ntwo\nthree\nfour\nfive\nsix\nseven\nEIGHT\n", "on side");
    git_in(&dir, &["checkout", "-q", "main"]);
    commit_file(&dir, "a.txt", "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\neight\n", "on main");
    git_in(&dir, &["-c", "commit.gpgsign=false", "merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    let outgoing = repo.adapter().outgoing(None).expect("read");
    let id = |subject: &str| outgoing.commits.iter().find(|commit| commit.summary == subject).expect("listed").id.clone();
    assert_eq!(files(&outgoing.commits[0]), vec![(FileStatus::Modified, "a.txt", None)], "the merge changed a.txt against main");

    let comparison = outgoing_comparison(&outgoing.commits, &[id("on side"), id("on main")], "a.txt").expect("changed");

    // Whichever of the two git lists first is the right side; the other is on another line.
    let listed_first = outgoing.commits.iter().find(|commit| commit.summary.starts_with("on ")).expect("listed");
    let other = if listed_first.summary == "on side" { id("on main") } else { id("on side") };
    assert_eq!(comparison.right, Some(side(&listed_first.id, "a.txt")));
    assert_eq!(comparison.left, Some(side(&id("first"), "a.txt")));
    assert_eq!(comparison.selected_left_out, vec![other]);
    assert!(comparison.unselected_included.is_empty());
}

#[test]
fn the_opener_reads_the_worktree_it_is_given() {
    let repo = TestRepo::new();
    commit_file(repo.workdir(), "a.txt", "one\n", "first");
    let opener = crate::outgoing_opener();

    let reads = opener.open(repo.workdir()).expect("a repository");
    assert_eq!(subjects(&reads.outgoing(None).expect("read")), vec!["first"]);

    let nowhere = tempfile::tempdir().expect("temp dir");
    assert!(opener.open(nowhere.path()).is_err(), "not a repository");
}

/// The contract has no status for a copy: the new file is simply added.
#[test]
fn a_copy_is_listed_as_added() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", &long_text("end\n"), "first");
    git_in(&dir, &["config", "diff.renames", "copies"]);
    std::fs::copy(dir.join("a.txt"), dir.join("b.txt")).expect("copy");
    // `copies` pairs a new file only with one changed in the same commit.
    std::fs::write(dir.join("a.txt"), long_text("END\n")).expect("edit");
    git_in(&dir, &["add", "a.txt", "b.txt"]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "copy"]);

    let outgoing = repo.adapter().outgoing(None).expect("read");

    let mut listed = outgoing.commits[0].files.clone();
    listed.sort_by(|left, right| left.path.cmp(&right.path));
    assert_eq!(
        listed,
        vec![
            OutgoingFile { path: "a.txt".to_string(), old_path: None, status: FileStatus::Modified },
            OutgoingFile { path: "b.txt".to_string(), old_path: None, status: FileStatus::Added },
        ]
    );
}

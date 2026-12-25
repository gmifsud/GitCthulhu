//! Git LFS through git-lfs itself. A machine without git-lfs has nothing to test here beyond
//! saying so.

use super::operations::git_text;
use super::*;
use core_domain::{LfsFound, LfsPattern};

fn save(repo: &TestRepo, subject: &str, file: &str, content: &str) {
    repo.write_file(file, content);
    git_in(repo.workdir(), &["add", "--all"]);
    git_in(repo.workdir(), &["commit", "-q", "-m", subject]);
}

/// `None` where git-lfs is not installed, after checking that the adapter says so.
fn with_lfs() -> Option<TestRepo> {
    let repo = TestRepo::new();
    save(&repo, "first", "a.txt", "one\n");
    let found = repo.adapter().lfs_found().expect("read");
    if found.version.is_none() {
        assert_eq!(found, LfsFound::default(), "without git-lfs nothing else is said");
        return None;
    }
    Some(repo)
}

fn top(pattern: &str) -> LfsPattern {
    LfsPattern { pattern: pattern.into(), source: ".gitattributes".into() }
}

#[test]
fn a_fresh_repository_has_no_patterns_and_no_files_and_reading_changes_nothing() {
    let Some(repo) = with_lfs() else { return };
    let found = repo.adapter().lfs_found().expect("read");
    assert!(!found.set_up, "the tests read no user settings, so nothing tells git about git-lfs");
    assert_eq!((found.patterns.len(), found.files, found.waiting), (0, 0, 0));
    assert_eq!(git_text(&repo, &["status", "--porcelain"]), "", "reading writes no file");
    // The one thing git-lfs itself leaves behind when asked anything.
    assert_eq!(git_text(&repo, &["config", "--local", "--get", "lfs.repositoryformatversion"]), "0");
}

#[test]
fn setting_up_touches_this_repository_only_and_is_then_seen() {
    let Some(repo) = with_lfs() else { return };
    let adapter = repo.adapter();
    adapter.lfs_set_up().expect("set up");
    assert!(adapter.lfs_found().expect("read").set_up);
    assert!(git_text(&repo, &["config", "--local", "--get", "filter.lfs.clean"]).contains("git-lfs"));
}

#[test]
fn tracking_writes_the_attributes_file_and_commits_nothing() {
    let Some(repo) = with_lfs() else { return };
    let adapter = repo.adapter();
    let head = git_text(&repo, &["rev-parse", "HEAD"]);
    adapter.lfs_track("  *.psd ").expect("track");
    adapter.lfs_track("big files/*.bin").expect("track a pattern with a space");

    assert_eq!(adapter.lfs_found().expect("read").patterns, vec![top("*.psd"), top("big files/*.bin")]);
    assert_eq!(git_text(&repo, &["rev-parse", "HEAD"]), head, "nothing is committed");
    assert_eq!(git_text(&repo, &["status", "--porcelain"]), "?? .gitattributes", "and nothing is staged");
}

#[test]
fn a_pattern_that_is_empty_or_on_two_lines_is_refused_and_writes_nothing() {
    let Some(repo) = with_lfs() else { return };
    for pattern in ["", "   ", "*.a\n*.b"] {
        repo.adapter().lfs_track(pattern).expect_err("refused");
    }
    assert_eq!(git_text(&repo, &["status", "--porcelain"]), "");
}

#[test]
fn stopping_a_pattern_takes_its_line_out_and_leaves_the_others() {
    let Some(repo) = with_lfs() else { return };
    let adapter = repo.adapter();
    adapter.lfs_track("*.psd").expect("track");
    adapter.lfs_track("big files/*.bin").expect("track");
    adapter.lfs_untrack("big files/*.bin").expect("untrack");
    assert_eq!(adapter.lfs_found().expect("read").patterns, vec![top("*.psd")]);
}

#[test]
fn a_pattern_that_is_not_in_the_top_file_cannot_be_stopped() {
    let Some(repo) = with_lfs() else { return };
    let adapter = repo.adapter();
    adapter.lfs_track("*.psd").expect("track");
    std::fs::create_dir(repo.workdir().join("sub")).expect("folder");
    repo.write_file("sub/.gitattributes", "*.bin filter=lfs diff=lfs merge=lfs -text\n");
    let before = adapter.lfs_found().expect("read").patterns;
    assert!(before.contains(&LfsPattern { pattern: "sub/*.bin".into(), source: "sub/.gitattributes".into() }), "{before:?}");

    for pattern in ["sub/*.bin", "*.bin", "*.zip"] {
        let error = adapter.lfs_untrack(pattern).expect_err("refused");
        assert!(format!("{error:?}").contains("nothing was changed"), "{error:?}");
    }
    assert_eq!(adapter.lfs_found().expect("read").patterns, before);
}

#[test]
fn committed_files_are_counted_with_their_size_and_none_is_waiting() {
    let Some(repo) = with_lfs() else { return };
    let adapter = repo.adapter();
    adapter.lfs_set_up().expect("set up");
    adapter.lfs_track("*.psd").expect("track");
    save(&repo, "art", "a.psd", "12345");
    let found = adapter.lfs_found().expect("read");
    assert_eq!((found.files, found.bytes, found.waiting), (1, 5, 0));
    adapter.lfs_download().expect("with nothing waiting and no remote there is nothing to do");
}

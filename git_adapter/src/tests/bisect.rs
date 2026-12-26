//! Bisect with real git: eight commits in a row, the fifth is the one that broke it.

use super::operations::git_text;
use super::*;
use core_domain::BisectMark::{Bad, Good, Skip};

const COMMITS: usize = 8;

/// `c1` to `c8` on `main`, each changing `a.txt`.
fn eight() -> TestRepo {
    let repo = TestRepo::new();
    for n in 1..=COMMITS {
        repo.write_file("a.txt", &format!("{n}\n"));
        git_in(repo.workdir(), &["add", "--all"]);
        git_in(repo.workdir(), &["commit", "-q", "-m", &format!("c{n}")]);
    }
    git_in(repo.workdir(), &["branch", "-M", "main"]);
    repo
}

fn subject(repo: &TestRepo) -> String {
    git_text(repo, &["log", "-1", "--format=%s"])
}

#[test]
fn nothing_is_under_way_until_a_bisect_starts_and_then_it_reads_as_git_keeps_it() {
    let repo = eight();
    let adapter = repo.adapter();
    assert_eq!(adapter.bisect_state().expect("read"), None);

    adapter.bisect_start("HEAD", "HEAD~7").expect("start");
    let run = adapter.bisect_state().expect("read").expect("under way");
    assert_eq!(run.started_on, "main");
    assert_eq!(run.testing.subject, subject(&repo), "the commit checked out is the one to test");
    assert_eq!(run.testing.subject, "c4");
    assert_eq!(run.steps_left, Some(2));
    let marked: Vec<_> = run.marked.iter().map(|(mark, commit)| (*mark, commit.subject.as_str())).collect();
    assert_eq!(marked, [(Bad, "c8"), (Good, "c1")]);
    assert_eq!(run.first_bad, None);
}

#[test]
fn marks_narrow_it_down_to_the_first_bad_commit_and_then_no_more_are_taken() {
    let repo = eight();
    let adapter = repo.adapter();
    adapter.bisect_start("main", "main~7").expect("start");
    adapter.bisect_mark(Good).expect("c4 worked");
    adapter.bisect_mark(Skip).expect("c6 cannot be tested");
    adapter.bisect_mark(Bad).expect("the next is broken");
    let mut run = adapter.bisect_state().expect("read").expect("under way");
    // After a skip git may need one more answer.
    while run.first_bad.is_none() {
        let broken = run.testing.subject.trim_start_matches('c').parse::<usize>().expect("number") >= 5;
        adapter.bisect_mark(if broken { Bad } else { Good }).expect("mark");
        run = adapter.bisect_state().expect("read").expect("under way");
    }
    let found = run.first_bad.expect("found");
    assert_eq!(found.subject, "c5");
    assert_eq!(found.id, git_text(&repo, &["rev-parse", "main~3"]));

    let before = git_text(&repo, &["bisect", "log"]);
    let error = adapter.bisect_mark(Good).expect_err("the answer is not spoiled");
    assert!(format!("{error:?}").contains(&found.id), "{error:?}");
    assert_eq!(git_text(&repo, &["bisect", "log"]), before);
}

#[test]
fn stopping_keeps_the_log_and_goes_back_to_the_branch_it_started_on() {
    let repo = eight();
    let adapter = repo.adapter();
    adapter.bisect_start("HEAD", "HEAD~7").expect("start");
    adapter.bisect_mark(Bad).expect("mark");
    let log = git_text(&repo, &["bisect", "log"]);

    let kept = adapter.bisect_stop().expect("stop");
    assert_eq!(adapter.bisect_state().expect("read"), None);
    assert_eq!(git_text(&repo, &["symbolic-ref", "--short", "HEAD"]), "main");
    assert_eq!(subject(&repo), "c8");
    let text = std::fs::read_to_string(&kept).expect("the kept log");
    assert!(text.starts_with("# ---- a bisect that started on main"), "{text}");
    assert!(text.replace("\r\n", "\n").contains(&log.replace("\r\n", "\n")), "{text}");

    // A second bisect is kept after the first, not over it.
    adapter.bisect_start("HEAD", "HEAD~3").expect("start again");
    adapter.bisect_stop().expect("stop again");
    let both = std::fs::read_to_string(&kept).expect("the kept log");
    assert_eq!(both.matches("# ---- a bisect that started on main").count(), 2);
    assert!(both.starts_with(&text));
}

#[test]
fn a_start_that_cannot_be_is_refused_and_leaves_nothing_behind() {
    let repo = eight();
    let adapter = repo.adapter();
    let head = git_text(&repo, &["rev-parse", "HEAD"]);
    let refused = |bad: &str, good: &str| {
        let error = adapter.bisect_start(bad, good).expect_err("refused");
        assert_eq!(adapter.bisect_state().expect("read"), None, "{bad} {good}: {error:?}");
        assert_eq!(git_text(&repo, &["symbolic-ref", "--short", "HEAD"]), "main");
        assert_eq!(git_text(&repo, &["rev-parse", "HEAD"]), head);
        format!("{error:?}")
    };
    assert!(refused("HEAD", "nowhere").contains("is not a commit here"));
    assert!(refused("HEAD", "--all").contains("is not a commit here"));
    assert!(refused("HEAD", "").contains("is not a commit here"));
    assert!(refused("HEAD", "main").contains("are the same"));
    // The good commit is ahead of the bad one: git begins, then refuses.
    refused("HEAD~7", "HEAD");

    repo.write_file("a.txt", "edited\n");
    assert!(refused("HEAD", "HEAD~7").contains("Commit or stash your changes first"));
    assert_eq!(std::fs::read_to_string(repo.workdir().join("a.txt")).expect("file"), "edited\n", "the edit is untouched");
}

#[test]
fn marking_and_stopping_need_a_bisect_and_a_second_start_is_refused() {
    let repo = eight();
    let adapter = repo.adapter();
    adapter.bisect_mark(Good).expect_err("nothing to mark");
    adapter.bisect_stop().expect_err("nothing to stop");
    adapter.bisect_start("HEAD", "HEAD~7").expect("start");
    let before = adapter.bisect_state().expect("read");
    adapter.bisect_start("HEAD", "HEAD~3").expect_err("one at a time");
    assert_eq!(adapter.bisect_state().expect("read"), before);
}

#[test]
fn a_bisect_started_in_a_terminal_with_other_words_is_read_and_marked_in_them() {
    let repo = eight();
    git_in(repo.workdir(), &["bisect", "start", "--term-new=slow", "--term-old=fast"]);
    git_in(repo.workdir(), &["bisect", "slow", "HEAD"]);
    git_in(repo.workdir(), &["bisect", "fast", "HEAD~7"]);
    let adapter = repo.adapter();
    let run = adapter.bisect_state().expect("read").expect("under way");
    let marked: Vec<_> = run.marked.iter().map(|(mark, commit)| (*mark, commit.subject.as_str())).collect();
    assert_eq!(marked, [(Bad, "c8"), (Good, "c1")]);
    assert_eq!(run.steps_left, Some(2));
    adapter.bisect_mark(Good).expect("marked as fast");
    assert!(git_text(&repo, &["bisect", "log"]).contains("git bisect fast"));
}

//! Changing commits that are already made.
//! Design: `docs/superpowers/specs/2026-12-23-interactive-rebase-design.md`.

use super::operations::git_text;
use super::*;
use core_domain::{RepoOperation, TidyChoice, TidyOutcome, TidyPlan, TidyRange, TidyStep};
use TidyChoice::{Combine, Keep, Remove};

/// Four commits, each with a file of its own, and Ann as their author. Oldest first: A, B, C, D.
fn four() -> TestRepo {
    let repo = TestRepo::new();
    for name in ["A", "B", "C", "D"] {
        repo.write_file(&format!("{name}.txt"), name);
        git_in(repo.workdir(), &["add", "--all"]);
        git_in(repo.workdir(), &["commit", "-q", "--author=Ann <ann@example.invalid>", "--date=2020-01-02T03:04:05+0200", "-m", name]);
    }
    repo
}

/// Four commits that each change the same line.
fn clashing() -> TestRepo {
    let repo = TestRepo::new();
    for name in ["A", "B", "C", "D"] {
        commit_file(repo.workdir(), "a.txt", &format!("{name}\n"), name);
    }
    repo
}

fn id(repo: &TestRepo, name: &str) -> String {
    git_text(repo, &["rev-parse", name])
}

fn range(repo: &TestRepo, from: &str) -> TidyRange {
    repo.adapter().commits_to_tidy(&id(repo, from)).expect("read")
}

/// A plan for the range from `from`, by the messages of its commits, oldest first.
fn plan(repo: &TestRepo, from: &str, steps: &[(&str, TidyChoice, Option<&str>)]) -> TidyPlan {
    let range = range(repo, from);
    let of = |name: &str| range.commits.iter().find(|commit| commit.message == name).expect("in the range").id.clone();
    let steps = steps.iter().map(|(name, choice, message)| TidyStep {
        id: of(name),
        choice: *choice,
        message: message.map(str::to_string),
    });
    TidyPlan { steps: steps.collect(), head: range.head, base: range.base }
}

/// Newest first.
fn messages(repo: &TestRepo) -> Vec<String> {
    git_text(repo, &["log", "--format=%B%x00"]).split('\0').map(|text| text.trim().to_string()).filter(|text| !text.is_empty()).collect()
}

#[test]
fn the_commits_that_can_be_changed_are_listed() {
    let repo = four();
    git_in(repo.workdir(), &["branch", "older", "HEAD~1"]);
    git_in(repo.workdir(), &["update-ref", "refs/remotes/origin/x", "HEAD~2"]);
    let found = range(&repo, "HEAD~2");
    assert_eq!((found.head.as_str(), found.base.as_deref()), (id(&repo, "HEAD").as_str(), Some(id(&repo, "HEAD~3").as_str())));
    let listed: Vec<_> = found.commits.iter().map(|commit| (commit.message.as_str(), commit.on_a_remote)).collect();
    assert_eq!(listed, [("D", false), ("C", false), ("B", true)]);
    assert_eq!(found.other_branches, ["older"]);
    assert!(!found.uncommitted);
    repo.write_file("new.txt", "untracked");
    assert!(!range(&repo, "HEAD").uncommitted, "an untracked file is not in the way");
    repo.write_file("A.txt", "edited");
    let all = range(&repo, "HEAD~3");
    assert_eq!((all.base, all.commits.len(), all.uncommitted), (None, 4, true));
}

#[test]
fn commits_across_a_merge_or_on_another_branch_are_refused() {
    let repo = four();
    git_in(repo.workdir(), &["checkout", "-q", "-b", "side", "HEAD~1"]);
    commit_file(repo.workdir(), "side.txt", "side\n", "side");
    let side = id(&repo, "HEAD");
    git_in(repo.workdir(), &["checkout", "-q", "-"]);
    let refusal = |from: &str| format!("{:?}", repo.adapter().commits_to_tidy(from).expect_err("refused"));
    assert!(refusal(&side).contains("not on the branch"), "{}", refusal(&side));
    git_in(repo.workdir(), &["merge", "-q", "--no-edit", "side"]);
    assert!(refusal(&id(&repo, "HEAD~1")).contains("merge commit"));
    assert!(refusal(&id(&repo, "HEAD")).contains("merge commit"));
    commit_file(repo.workdir(), "after.txt", "after\n", "after");
    assert_eq!(range(&repo, "HEAD").commits.len(), 1);
}

#[test]
fn commits_are_moved_combined_removed_and_given_another_message_at_once() {
    let repo = four();
    let message = "A and D\n\n#12 first\n\nlast";
    let plan = plan(&repo, "HEAD~3", &[("A", Keep, Some(message)), ("D", Combine, None), ("C", Keep, None), ("B", Remove, None)]);
    assert_eq!(repo.adapter().tidy_commits(&plan), Ok(TidyOutcome::Rewritten));
    assert_eq!(messages(&repo), ["C", message]);
    assert_eq!(git_text(&repo, &["log", "--format=%an %ad", "--date=iso"]), ["Ann 2020-01-02 03:04:05 +0200"; 2].join("\n"));
    assert_eq!(git_text(&repo, &["ls-files"]), "A.txt\nC.txt\nD.txt");
    assert!(!repo.workdir().join(".git/gitcthulhu-plan").exists());
}

#[test]
fn a_new_message_alone_leaves_the_older_commits_as_they_are() {
    let repo = four();
    let older = id(&repo, "HEAD~2");
    let plan = plan(&repo, "HEAD~1", &[("C", Keep, Some("Better  \n")), ("D", Keep, None)]);
    repo.adapter().tidy_commits(&plan).expect("rewrite");
    assert_eq!((messages(&repo), id(&repo, "HEAD~2")), (vec!["D".into(), "Better".into(), "B".into(), "A".into()], older));
}

#[test]
fn every_commit_listed_can_be_removed() {
    let repo = four();
    let plan = plan(&repo, "HEAD~1", &[("C", Remove, None), ("D", Remove, None)]);
    repo.adapter().tidy_commits(&plan).expect("rewrite");
    assert_eq!(messages(&repo), ["B", "A"]);
    assert!(!repo.workdir().join("D.txt").exists());
}

#[test]
fn nothing_is_changed_once_the_branch_has_moved_or_when_the_plan_is_not_for_it() {
    let repo = four();
    let old = plan(&repo, "HEAD~1", &[("C", Remove, None), ("D", Keep, None)]);
    let short = TidyPlan { steps: old.steps[..1].to_vec(), ..old.clone() };
    commit_file(repo.workdir(), "new.txt", "new\n", "new");
    let head = id(&repo, "HEAD");
    assert_eq!(repo.adapter().tidy_commits(&old), Ok(TidyOutcome::Moved));
    let short = TidyPlan { head: head.clone(), ..short };
    assert_eq!(repo.adapter().tidy_commits(&short), Ok(TidyOutcome::Moved), "a commit would go without a word");
    assert_eq!(id(&repo, "HEAD"), head);
}

#[test]
fn uncommitted_changes_stop_it_before_it_starts() {
    let repo = four();
    let plan = plan(&repo, "HEAD", &[("D", Keep, Some("other"))]);
    repo.write_file("A.txt", "edited");
    let head = id(&repo, "HEAD");
    assert!(repo.adapter().tidy_commits(&plan).is_err());
    assert_eq!((id(&repo, "HEAD"), repo.read_file("A.txt").as_deref()), (head, Some("edited")));
    assert_eq!(repo.adapter().status().expect("status").operation, None);
}

#[test]
fn a_users_own_settings_do_not_change_the_plan() {
    let repo = four();
    commit_file(repo.workdir(), "f.txt", "f\n", "fixup! C");
    git_in(repo.workdir(), &["branch", "keeps", "HEAD~1"]);
    for (key, value) in [
        ("rebase.autoSquash", "true"),
        ("rebase.updateRefs", "true"),
        ("rebase.missingCommitsCheck", "error"),
        ("rebase.autoStash", "true"),
        ("rebase.rebaseMerges", "true"),
        ("sequence.editor", "false"),
        ("core.editor", "false"),
    ] {
        git_in(repo.workdir(), &["config", key, value]);
    }
    let kept = id(&repo, "keeps");
    let plan = plan(&repo, "HEAD~2", &[("C", Keep, Some("See")), ("D", Keep, None), ("fixup! C", Keep, None)]);
    repo.adapter().tidy_commits(&plan).expect("rewrite");
    assert_eq!(messages(&repo), ["fixup! C", "D", "See", "B", "A"]);
    assert_eq!(id(&repo, "keeps"), kept);
}

#[test]
fn a_conflict_stops_it_and_says_how_far_it_is() {
    let repo = clashing();
    let before = id(&repo, "HEAD");
    let both = "B with D\n\n#7 kept";
    let plan = plan(&repo, "HEAD~2", &[("B", Keep, Some(both)), ("D", Combine, None), ("C", Keep, None)]);
    let adapter = repo.adapter();
    assert!(adapter.tidy_commits(&plan).is_err());
    let status = adapter.status().expect("status");
    assert_eq!((status.operation, status.rebase.and_then(|rebase| rebase.step)), (Some(RepoOperation::Rebase), Some((2, 3))));
    for text in ["one\n", "two\n"] {
        repo.write_file("a.txt", text);
        adapter.stage_paths(&["a.txt".to_string()]).expect("resolve");
        let _ = adapter.continue_operation(RepoOperation::Rebase);
    }
    assert_eq!(adapter.status().expect("status").operation, None);
    assert_eq!(messages(&repo), ["C", both, "A"]);

    git_in(repo.workdir(), &["reset", "-q", "--hard", &before]);
    assert!(adapter.tidy_commits(&plan).is_err());
    adapter.abort_operation(RepoOperation::Rebase).expect("abort");
    assert_eq!((id(&repo, "HEAD"), repo.read_file("a.txt").as_deref()), (before, Some("D\n")));
}

#[test]
fn undo_puts_the_old_commits_back_and_keeps_other_changes() {
    let repo = four();
    let before = id(&repo, "HEAD");
    let plan = plan(&repo, "HEAD~1", &[("C", Keep, None), ("D", Remove, None)]);
    let adapter = repo.adapter();
    adapter.tidy_commits(&plan).expect("rewrite");
    let after = id(&repo, "HEAD");
    repo.write_file("A.txt", "edited");
    assert!(adapter.undo_tidy(&before, &before).is_err(), "the branch is somewhere else");
    adapter.undo_tidy(&before, &after).expect("undo");
    assert_eq!((id(&repo, "HEAD"), repo.read_file("A.txt").as_deref()), (before, Some("edited")));
    assert!(repo.workdir().join("D.txt").exists());
}

#[test]
fn undo_refuses_when_it_would_overwrite_a_change() {
    let repo = clashing();
    let before = id(&repo, "HEAD");
    let plan = plan(&repo, "HEAD", &[("D", Remove, None)]);
    let adapter = repo.adapter();
    adapter.tidy_commits(&plan).expect("rewrite");
    let after = id(&repo, "HEAD");
    repo.write_file("a.txt", "mine\n");
    assert!(adapter.undo_tidy(&before, &after).is_err());
    assert_eq!((id(&repo, "HEAD"), repo.read_file("a.txt").as_deref()), (after, Some("mine\n")));
}

#[test]
fn a_commit_with_another_message_is_signed_when_commits_are() {
    let repo = four();
    let key = repo.workdir().join(".git/key");
    let made = std::process::Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&key).output();
    if !made.is_ok_and(|made| made.status.success()) {
        eprintln!("skipped: no ssh-keygen here");
        return;
    }
    for (name, value) in [("gpg.format", "ssh"), ("user.signingKey", &*key.to_string_lossy()), ("commit.gpgSign", "true")] {
        git_in(repo.workdir(), &["config", name, value]);
    }
    let plan = plan(&repo, "HEAD~1", &[("C", Keep, Some("signed")), ("D", Keep, None)]);
    repo.adapter().tidy_commits(&plan).expect("rewrite");
    for commit in ["HEAD", "HEAD~1"] {
        assert!(git_text(&repo, &["cat-file", "commit", commit]).contains("gpgsig"), "{commit}");
    }
}

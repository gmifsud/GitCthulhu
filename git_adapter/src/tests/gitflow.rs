//! Git flow's setup in the repository's configuration.

use super::operations::git_text;
use super::*;
use core_domain::{finish_flow, start_flow, FlowFinish, FlowKind, FlowSetup};

/// A commit made by git itself, so that the files and the index agree with it.
fn save(repo: &TestRepo, subject: &str, file: &str, content: &str) {
    repo.write_file(file, content);
    git_in(repo.workdir(), &["add", "--all"]);
    git_in(repo.workdir(), &["commit", "-q", "-m", subject]);
}

fn on_main() -> TestRepo {
    let repo = TestRepo::new();
    save(&repo, "first", "a.txt", "one\n");
    git_in(repo.workdir(), &["branch", "-M", "main"]);
    repo
}

#[test]
fn a_repository_is_not_set_up_until_it_is_and_then_reads_as_written() {
    let repo = on_main();
    let adapter = repo.adapter();
    assert_eq!(adapter.flow_setup().expect("read"), None);

    let setup = FlowSetup { tag: "v".into(), feature: "feat/".into(), ..FlowSetup::default() };
    adapter.set_up_flow(&setup).expect("set up");
    assert_eq!(adapter.flow_setup().expect("read"), Some(setup));
    assert_eq!(git_text(&repo, &["rev-parse", "develop"]), git_text(&repo, &["rev-parse", "main"]), "develop is made from main");
    assert_eq!(git_text(&repo, &["symbolic-ref", "--short", "HEAD"]), "main", "nothing is checked out");
    // What the `git flow` tool looks for before it takes the repository for set up.
    for (key, value) in [("gitflow.branch.master", "main"), ("gitflow.prefix.bugfix", "bugfix/"), ("gitflow.prefix.support", "support/")] {
        assert_eq!(git_text(&repo, &["config", "--get", key]), value, "{key}");
    }
}

#[test]
fn a_develop_branch_that_is_there_is_left_where_it_is() {
    let repo = on_main();
    git_in(repo.workdir(), &["branch", "develop"]);
    let develop = git_text(&repo, &["rev-parse", "develop"]);
    save(&repo, "second", "a.txt", "two\n");
    git_in(repo.workdir(), &["config", "gitflow.prefix.support", "long-term/"]);
    repo.adapter().set_up_flow(&FlowSetup::default()).expect("set up");
    assert_eq!(git_text(&repo, &["rev-parse", "develop"]), develop);
    assert_eq!(git_text(&repo, &["config", "--get", "gitflow.prefix.support"]), "long-term/", "theirs is kept");
    assert_eq!(repo.adapter().flow_setup().expect("read").expect("set up").tag, "", "no tag prefix is the usual");
}

#[test]
fn a_setup_git_could_not_use_writes_nothing() {
    let repo = on_main();
    let adapter = repo.adapter();
    let usual = FlowSetup::default;
    for wrong in [
        FlowSetup { main: "trunk".into(), ..usual() },
        FlowSetup { develop: "main".into(), ..usual() },
        FlowSetup { develop: "-d".into(), ..usual() },
        FlowSetup { feature: String::new(), ..usual() },
        FlowSetup { release: "re lease/".into(), ..usual() },
        FlowSetup { tag: "v ".into(), ..usual() },
    ] {
        adapter.set_up_flow(&wrong).expect_err(&format!("{wrong:?}"));
        assert_eq!(adapter.flow_setup().expect("read"), None, "{wrong:?}");
        assert_eq!(git_text(&repo, &["branch", "--list", "develop"]), "", "{wrong:?}");
    }
}

// ── Start and Finish ──────────────────────────────────────────────────────

/// On `main`, set up with the usual names and tags that start with `v`.
fn set_up() -> (TestRepo, FlowSetup) {
    let repo = on_main();
    let setup = FlowSetup { tag: "v".into(), ..FlowSetup::default() };
    repo.adapter().set_up_flow(&setup).expect("set up");
    (repo, setup)
}

fn finish_of(kind: FlowKind, branch: &str, delete: bool) -> FlowFinish {
    let name = branch.split_once('/').expect("a prefix").1.to_string();
    FlowFinish { kind, branch: branch.to_string(), name, delete }
}

fn head_of(repo: &TestRepo) -> String {
    git_text(repo, &["symbolic-ref", "--short", "HEAD"])
}

/// The subjects of the first-parent history of `branch`, newest first.
fn subjects(repo: &TestRepo, branch: &str) -> Vec<String> {
    git_text(repo, &["log", "--first-parent", "--format=%s", branch]).lines().map(str::to_string).collect()
}

#[test]
fn a_feature_starts_from_develop_and_finishes_into_it_with_a_merge_commit_and_is_kept() {
    let (repo, setup) = set_up();
    let adapter = repo.adapter();
    assert_eq!(start_flow(&adapter, &setup, FlowKind::Feature, "login").expect("start"), "feature/login");
    assert_eq!(head_of(&repo), "feature/login");
    assert_eq!(git_text(&repo, &["rev-parse", "HEAD"]), git_text(&repo, &["rev-parse", "develop"]));
    start_flow(&adapter, &setup, FlowKind::Feature, "login").expect_err("taken");
    save(&repo, "the login", "login.txt", "in\n");
    let main = git_text(&repo, &["rev-parse", "main"]);

    finish_flow(&adapter, &setup, &finish_of(FlowKind::Feature, "feature/login", false)).expect("finish");
    assert_eq!(head_of(&repo), "develop");
    assert_eq!(subjects(&repo, "develop")[0], "Merge branch 'feature/login' into develop");
    assert_eq!(git_text(&repo, &["rev-parse", "main"]), main, "a feature does not reach main");
    assert_eq!(git_text(&repo, &["branch", "--list", "feature/login"]), "feature/login", "kept");
    assert_eq!(git_text(&repo, &["tag", "--list"]), "");
}

#[test]
fn a_release_reaches_main_with_its_tag_then_develop_and_goes_only_when_asked() {
    let (repo, setup) = set_up();
    let adapter = repo.adapter();
    start_flow(&adapter, &setup, FlowKind::Release, "1.2").expect("start");
    save(&repo, "version 1.2", "version.txt", "1.2\n");

    finish_flow(&adapter, &setup, &finish_of(FlowKind::Release, "release/1.2", true)).expect("finish");
    assert_eq!(head_of(&repo), "develop");
    assert_eq!(subjects(&repo, "main")[0], "Merge branch 'release/1.2'");
    assert_eq!(subjects(&repo, "develop")[0], "Merge branch 'release/1.2' into develop");
    assert_eq!(git_text(&repo, &["rev-parse", "v1.2^{commit}"]), git_text(&repo, &["rev-parse", "main"]), "the tag is on main");
    assert_eq!(git_text(&repo, &["tag", "--list", "--format=%(contents:subject)", "v1.2"]), "Release 1.2");
    assert_eq!(git_text(&repo, &["branch", "--list", "release/1.2"]), "", "deleted, as asked");
}

#[test]
fn a_hotfix_starts_from_main() {
    let (repo, setup) = set_up();
    git_in(repo.workdir(), &["switch", "-q", "develop"]);
    save(&repo, "not released yet", "next.txt", "next\n");
    start_flow(&repo.adapter(), &setup, FlowKind::Hotfix, "1.2.1").expect("start");
    assert_eq!(git_text(&repo, &["rev-parse", "HEAD"]), git_text(&repo, &["rev-parse", "main"]));
    save(&repo, "the fix", "a.txt", "mended\n");
    finish_flow(&repo.adapter(), &setup, &finish_of(FlowKind::Hotfix, "hotfix/1.2.1", false)).expect("finish");
    assert_eq!(git_text(&repo, &["tag", "--list"]), "v1.2.1");
    assert_eq!(git_text(&repo, &["show", "develop:a.txt"]), "mended", "develop has the fix too");
    assert_eq!(git_text(&repo, &["ls-tree", "--name-only", "main"]).lines().filter(|name| *name == "next.txt").count(), 0);
}

#[test]
fn finish_does_nothing_with_changes_waiting_or_a_tag_that_is_taken() {
    let (repo, setup) = set_up();
    let adapter = repo.adapter();
    start_flow(&adapter, &setup, FlowKind::Release, "1.2").expect("start");
    save(&repo, "version 1.2", "version.txt", "1.2\n");
    let finish = finish_of(FlowKind::Release, "release/1.2", true);
    let refs = || git_text(&repo, &["for-each-ref"]);
    let before = refs();
    let said = |error: DomainError| match error {
        DomainError::Unknown(text) => text,
        other => format!("{other:?}"),
    };

    repo.write_file("version.txt", "1.3\n");
    assert_eq!(said(finish_flow(&adapter, &setup, &finish).expect_err("dirty")), "Commit or stash your changes first. Nothing was done.");
    git_in(repo.workdir(), &["checkout", "-q", "--", "version.txt"]);

    git_in(repo.workdir(), &["tag", "v1.2", "main"]);
    assert_eq!(said(finish_flow(&adapter, &setup, &finish).expect_err("taken")), "There is already a tag named v1.2. Nothing was done.");
    git_in(repo.workdir(), &["tag", "-d", "v1.2"]);

    let missing = finish_of(FlowKind::Release, "release/9", false);
    assert_eq!(said(finish_flow(&adapter, &setup, &missing).expect_err("missing")), "There is no branch named release/9 here. Nothing was done.");
    assert_eq!((refs(), head_of(&repo)), (before, "release/1.2".to_string()));
}

#[test]
fn a_finish_that_stops_on_a_conflict_says_what_is_done_and_what_is_left() {
    let (repo, setup) = set_up();
    let adapter = repo.adapter();
    start_flow(&adapter, &setup, FlowKind::Release, "1.2").expect("start");
    save(&repo, "version 1.2", "a.txt", "released\n");
    git_in(repo.workdir(), &["switch", "-q", "develop"]);
    save(&repo, "meanwhile", "a.txt", "developed\n");
    git_in(repo.workdir(), &["switch", "-q", "release/1.2"]);

    let error = finish_flow(&adapter, &setup, &finish_of(FlowKind::Release, "release/1.2", true)).expect_err("conflict");
    let DomainError::Unknown(said) = error else { panic!("{error:?}") };
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(
        lines[..4],
        [
            "Finish stopped: it could not merge release/1.2 into develop with a merge commit.",
            "Done: switch to main; merge release/1.2 into main with a merge commit; tag main as v1.2; switch to develop.",
            "Not done: merge release/1.2 into develop with a merge commit; delete release/1.2 here.",
            "The merge is waiting in the changes list: settle it and commit, then do the rest yourself.",
        ],
        "{said}"
    );
    assert_eq!(git_text(&repo, &["tag", "--list"]), "v1.2", "what was done stays done");
    assert_eq!(git_text(&repo, &["branch", "--list", "release/1.2"]), "release/1.2", "the branch is not deleted");
    assert_eq!(adapter.status().expect("status").conflicted_files, ["a.txt"]);
    // And a second Finish does not pile onto the waiting merge.
    finish_flow(&adapter, &setup, &finish_of(FlowKind::Release, "release/1.2", true)).expect_err("waiting");
}

//! Every command the window can give a repository, each on seven awkward repositories. What one
//! command should do is tested beside it; here two rules hold for all of them:
//!
//! - a refusal changes nothing;
//! - a command given names touches no other file.
//!
//! A method added to `GitRepository` without a row here fails [`every_port_method_has_a_row`].

use super::operations::{conflicting_edits, git_text};
use super::*;
use core_domain::{ConflictSide, LineEnds, NewWorktree, RepositoryKey, TidyChoice, TidyPlan, TidyStep, WorktreeBranch};

/// The file every command that takes names is given. As a pattern it also matches `a.txt`.
const NAMED: &str = "[ab].txt";
const LOOKALIKE: &str = "a.txt";
const UNTRACKED: &str = "new.txt";
const LFS_MARKS: &str = "git-lfs marks the config of any repository it is asked about";
/// Well formed, and in no repository.
const NO_COMMIT: &str = "1234567890123456789012345678901234567890";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Changes nothing, whether it answers or not.
    Read,
    Write,
    /// A write that is given [`NAMED`] and may touch no other file.
    Names,
    /// A write that may stop half way for the user to settle conflicts.
    MayStop,
    /// Not run here, and why.
    Elsewhere(&'static str),
}

use Kind::{Elsewhere, MayStop, Names, Read, Write};

/// What a row needs to know about the repository it runs on.
struct Given {
    /// HEAD's commit, or one that is not there before the first commit.
    head: String,
    /// The commit at the tip of `other`.
    other: String,
    /// A folder beside the repository that is not there yet.
    folder: String,
}

type Run = fn(&GitoxideAdapter, &Given) -> Result<(), DomainError>;

struct Row(&'static str, Kind, Run);

fn named() -> Vec<String> {
    vec![NAMED.to_string()]
}

fn done<T>(result: Result<T, DomainError>) -> Result<(), DomainError> {
    result.map(|_| ())
}

fn first_hunk(adapter: &GitoxideAdapter) -> Result<Hunk, DomainError> {
    let patch = adapter.file_patch(NAMED, FileDisposition::Unstaged)?;
    patch.hunks.into_iter().next().ok_or_else(|| DomainError::Unknown("no hunk".into()))
}

fn first_stash(adapter: &GitoxideAdapter) -> Result<String, DomainError> {
    Ok(adapter.stashes()?.first().map_or_else(|| NO_COMMIT.to_string(), |stash| stash.commit_id.clone()))
}

fn wanted(given: &Given) -> NewWorktree {
    NewWorktree { path: given.folder.clone(), branch: WorktreeBranch::New { name: "made".into(), start: None } }
}

const ROWS: &[Row] = &[
    Row("status", Read, |a, _| done(a.status())),
    Row("status_without_tracking", Read, |a, _| done(a.status_without_tracking())),
    Row("log", Read, |a, _| done(a.log(Some(10)))),
    Row("history_roots", Read, |a, _| done(a.history_roots())),
    Row("log_cursor", Read, |a, _| done(a.log_cursor(vec![]).and_then(|mut cursor| cursor.next_page(5)))),
    Row("file_history", Read, |a, _| done(a.file_history(NAMED, None).and_then(|mut history| history.next_page(5)))),
    Row("reflog", Read, |a, _| done(a.reflog(None, 0, 5))),
    Row("blame", Read, |a, _| done(a.blame(NAMED, None))),
    Row("branches", Read, |a, _| done(a.branches())),
    Row("tags", Read, |a, _| done(a.tags())),
    Row("stashes", Read, |a, _| done(a.stashes())),
    Row("unpushed_commits", Read, |a, _| done(a.unpushed_commits())),
    // A switch in the adapter's memory: it touches no file.
    Row("include_upstreams_in_history", Read, |a, _| {
        a.include_upstreams_in_history(true);
        Ok(())
    }),
    // With the switch on, as it is read when there is something to mark.
    Row("incoming_commits", Read, |a, _| {
        a.include_upstreams_in_history(true);
        done(a.incoming_commits())
    }),
    Row("line_counts", Read, |a, _| done(a.line_counts(&[UNTRACKED.to_string()]))),
    Row("worktrees", Read, |a, _| done(a.worktrees())),
    Row("missing_worktrees", Read, |a, _| done(a.missing_worktrees())),
    Row("worktree_choices", Read, |a, _| done(a.worktree_choices())),
    Row("check_worktree", Read, |a, given| done(a.check_worktree(&wanted(given)))),
    Row("add_worktree", Write, |a, given| done(a.add_worktree(&wanted(given)))),
    Row("restore_worktree", Write, |a, given| a.restore_worktree(&given.folder)),
    Row("clear_worktree_record", Write, |a, given| a.clear_worktree_record(&given.folder)),
    Row("unlock_worktree", Write, |a, given| a.unlock_worktree(&given.folder)),
    Row("worktree_losses", Read, |a, given| done(a.worktree_losses(&given.folder))),
    Row("remove_worktree", Write, |a, given| done(a.remove_worktree(&given.folder, false))),
    Row("remove_worktree_folder", Write, |a, given| a.remove_worktree_folder(&given.folder)),
    Row("checkout_branch", Write, |a, _| a.checkout_branch("other")),
    Row("checkout_detached", Write, |a, given| a.checkout_detached(&given.other)),
    Row("create_branch", Write, |a, _| a.create_branch("made", "HEAD", true)),
    Row("rename_branch", Write, |a, _| a.rename_branch("other", "renamed")),
    Row("delete_branch", Write, |a, _| a.delete_branch("other")),
    Row("branch_deletion", Read, |a, _| done(a.branch_deletion("other"))),
    Row("remove_branch", Write, |a, given| done(a.remove_branch("other", &given.other))),
    Row("commits_to_tidy", Read, |a, given| done(a.commits_to_tidy(&given.head))),
    Row("tidy_commits", Write, |a, given| {
        let range = a.commits_to_tidy(&given.head)?;
        let step = TidyStep { id: given.head.clone(), choice: TidyChoice::Keep, message: Some("made".into()) };
        done(a.tidy_commits(&TidyPlan { head: range.head, base: range.base, steps: vec![step] }))
    }),
    Row("undo_tidy", Write, |a, given| a.undo_tidy(&given.other, &given.head)),
    Row("create_tag", Write, |a, given| a.create_tag("made", &given.head, "")),
    Row("delete_tag", Write, |a, _| a.delete_tag("made")),
    Row("push_tag", Write, |a, _| a.push_tag("origin", "made")),
    Row("delete_remote_tag", Write, |a, _| done(a.delete_remote_tag("origin", "made"))),
    Row("cherry_pick", MayStop, |a, given| a.cherry_pick(&given.other)),
    Row("revert", MayStop, |a, given| a.revert(&given.head)),
    Row("reset", Write, |a, given| a.reset(&given.other, ResetMode::Mixed)),
    Row("merge_branch", MayStop, |a, _| a.merge_branch("other", true)),
    Row("rebase_onto", MayStop, |a, _| a.rebase_onto("other")),
    Row("stage_paths", Names, |a, _| a.stage_paths(&named())),
    Row("unstage_paths", Names, |a, _| a.unstage_paths(&named())),
    Row("untrack_paths", Names, |a, _| a.untrack_paths(&named())),
    Row("commit", Write, |a, _| a.commit("made")),
    Row("amend", Write, |a, given| a.amend("made", &given.head)),
    Row("undo_commit", Write, |a, given| done(a.undo_commit(&given.head))),
    Row("commit_message", Read, |a, given| done(a.commit_message(&given.head))),
    Row("fetch", Write, |a, _| done(a.fetch(false, None))),
    Row("cancel_remote", Read, |a, _| {
        a.cancel_remote();
        Ok(())
    }),
    Row("push", Write, |a, _| a.push()),
    Row("push_to_upstream", Write, |a, _| a.push_to_upstream("origin/other")),
    Row("remotes", Read, |a, _| done(a.remotes())),
    Row("last_fetch", Read, |a, _| done(a.last_fetch())),
    Row("remote_branch", Read, |a, _| done(a.remote_branch("other", false))),
    Row("remote_branch_deletion", Read, |a, _| done(a.remote_branch_deletion("origin/other"))),
    Row("delete_remote_branch", Write, |a, given| a.delete_remote_branch("origin", "other", &given.other)),
    Row("remote_info", Read, |a, _| done(a.remote_info("origin"))),
    Row("add_remote", Write, |a, given| a.add_remote("made", &given.folder)),
    Row("edit_remote", Write, |a, given| a.edit_remote("origin", "renamed", Some(&given.folder))),
    Row("remove_remote", Write, |a, _| a.remove_remote("origin")),
    Row("repository_config", Read, |a, _| done(a.repository_config())),
    Row("set_repository_config", Write, |a, _| a.set_repository_config(RepositoryKey::Name, Some("Made"))),
    Row("fetch_remote", Write, |a, _| a.fetch_remote("origin", false)),
    Row("fetch_all", Write, |a, _| a.fetch_all(false)),
    Row("fetch_branch", Write, |a, _| a.fetch_branch("other")),
    Row("pull_branch", Write, |a, _| done(a.pull_branch("other"))),
    Row("clean_up_found", Read, |a, _| done(a.clean_up_found())),
    Row("collect_garbage", Write, |a, _| done(a.collect_garbage())),
    Row("drop_stale_branches", Write, |a, given| {
        a.drop_stale_branches(&[core_domain::StaleBranch { name: "origin/other".into(), tip: given.head.clone() }])
    }),
    Row("flow_setup", Read, |a, _| done(a.flow_setup())),
    Row("set_up_flow", Write, |a, _| a.set_up_flow(&core_domain::FlowSetup::default())),
    // git-lfs writes its one-line mark, `lfs.repositoryformatversion`, into the repository's
    // config on any command, a listing included. What each of these may change is in `lfs.rs`.
    Row("lfs_found", Elsewhere(LFS_MARKS), |_, _| Ok(())),
    Row("lfs_set_up", Elsewhere(LFS_MARKS), |_, _| Ok(())),
    Row("lfs_track", Elsewhere(LFS_MARKS), |_, _| Ok(())),
    Row("lfs_untrack", Elsewhere(LFS_MARKS), |_, _| Ok(())),
    Row("lfs_download", Elsewhere(LFS_MARKS), |_, _| Ok(())),
    Row("bisect_state", Read, |a, _| done(a.bisect_state())),
    Row("bisect_start", Write, |a, given| a.bisect_start("HEAD", &given.other)),
    Row("bisect_mark", Write, |a, _| a.bisect_mark(core_domain::BisectMark::Good)),
    Row("bisect_stop", Write, |a, _| done(a.bisect_stop())),
    Row("publish", Write, |a, _| a.publish("origin")),
    Row("publish_as", Write, |a, _| a.publish_as("other", "origin", "other")),
    Row("unset_upstream", Write, |a, _| a.unset_upstream("other")),
    Row("set_upstream", Write, |a, _| a.set_upstream("other", "origin/other")),
    Row("force_push", Write, |a, _| done(a.force_push("origin/other"))),
    Row("pull", MayStop, |a, _| a.pull(PullMode::Merge)),
    Row("commit_patch_as", Read, |a, given| done(a.commit_patch_as(&given.head, LineEnds::Ignore))),
    Row("commit_patch", Read, |a, given| done(a.commit_patch(&given.head))),
    Row("file_patch_as", Read, |a, _| done(a.file_patch_as(NAMED, FileDisposition::Unstaged, LineEnds::Ignore))),
    Row("file_patch", Read, |a, _| done(a.file_patch(NAMED, FileDisposition::Unstaged))),
    Row("diff_texts", Read, |a, _| {
        done(a.diff_texts(&DiffSource::File { path: NAMED.into(), place: FileDisposition::Unstaged }))
    }),
    Row("discard_path", Names, |a, _| a.discard_path(NAMED, FileDisposition::Unstaged)),
    Row("stage_hunk", Names, |a, _| a.stage_hunk(NAMED, &first_hunk(a)?)),
    Row("discard_hunk", Names, |a, _| a.discard_hunk(NAMED, &first_hunk(a)?, FileDisposition::Unstaged)),
    Row("stash_push", Write, |a, _| a.stash_push("made", false)),
    Row("stash_push_paths", Names, |a, _| a.stash_push_paths("made", &named())),
    Row("append_gitignore", Write, |a, _| a.append_gitignore(&["*.log".to_string()])),
    Row("stash_apply", MayStop, |a, _| a.stash_apply(&first_stash(a)?)),
    Row("stash_pop", MayStop, |a, _| a.stash_pop(&first_stash(a)?)),
    Row("stash_drop", Write, |a, _| a.stash_drop(&first_stash(a)?)),
    Row("lost_stashes", Read, |a, _| done(a.lost_stashes())),
    Row("apply_stash_commit", MayStop, |a, _| a.apply_stash_commit(&first_stash(a)?)),
    Row("abort_operation", Write, |a, _| a.abort_operation(RepoOperation::Merge)),
    Row("continue_operation", Write, |a, _| a.continue_operation(RepoOperation::Merge)),
    Row("skip_operation", Write, |a, _| a.skip_operation(RepoOperation::CherryPick)),
    Row("resolve_conflict", Names, |a, _| a.resolve_conflict(NAMED, ConflictSide::Theirs)),
    Row("merge_preview", Read, |a, _| done(a.merge_preview("other"))),
    Row("merge_tool", Read, |a, _| done(a.merge_tool())),
    Row("run_merge_tool", Elsewhere("it opens a window"), |_, _| Ok(())),
    Row("compare_file_as", Read, |a, _| done(a.compare_file_as(NAMED, "HEAD", None, LineEnds::Ignore))),
    Row("compare_file", Read, |a, _| done(a.compare_file(NAMED, "HEAD", None))),
    Row("compared_text", Read, |a, _| done(a.compared_text(NAMED, None))),
];

/// The methods of the `GitRepository` trait, read from its source.
fn port_methods() -> Vec<&'static str> {
    let source = include_str!("../../../core_domain/src/ports.rs");
    let start = source.find("pub trait GitRepository").expect("the port");
    let body = &source[start..];
    let body = &body[..body.find("\n}").expect("its end")];
    body.lines()
        .filter_map(|line| line.strip_prefix("    fn "))
        .filter_map(|line| line.split(['(', '<']).next())
        .collect()
}

#[test]
fn every_port_method_has_a_row() {
    let rows: Vec<&str> = ROWS.iter().map(|row| row.0).collect();
    assert_eq!(rows, port_methods(), "add a row, in the order of the trait");
    for Row(name, kind, _) in ROWS {
        assert!(!matches!(kind, Elsewhere(why) if why.is_empty()), "{name}: say why it is not run here");
    }
}

// ── The seven repositories ────────────────────────────────────────────────

/// A repository, and the folders that go with it.
struct Shape {
    repo: TestRepo,
    beside: Option<tempfile::TempDir>,
    origin: Option<TestRepo>,
}

fn alone(repo: TestRepo) -> Shape {
    Shape { repo, beside: None, origin: None }
}

/// Copies of a shape's folders. Putting them back is many times quicker than building it again,
/// and at the same paths, which linked worktrees and remotes are recorded by.
struct Kept(Vec<(std::path::PathBuf, tempfile::TempDir)>);

impl Kept {
    fn of(shape: &Shape) -> Self {
        let mut folders = vec![shape.repo.workdir().to_path_buf()];
        folders.extend(shape.origin.iter().map(|origin| origin.workdir().to_path_buf()));
        folders.extend(shape.beside.iter().map(|beside| beside.path().to_path_buf()));
        Self(
            folders
                .into_iter()
                .map(|folder| {
                    let copy = tempfile::tempdir().expect("folder");
                    copy_into(&folder, copy.path());
                    (folder, copy)
                })
                .collect(),
        )
    }

    fn put_back(&self) {
        for (folder, copy) in &self.0 {
            for entry in std::fs::read_dir(folder).expect("folder").flatten() {
                let gone = if entry.path().is_dir() { std::fs::remove_dir_all(entry.path()) } else { std::fs::remove_file(entry.path()) };
                gone.expect("clear");
            }
            copy_into(copy.path(), folder);
        }
    }
}

fn copy_into(from: &std::path::Path, to: &std::path::Path) {
    for entry in std::fs::read_dir(from).expect("folder").flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            std::fs::create_dir_all(&target).expect("make folder");
            copy_into(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("copy");
        }
    }
}

/// Both files edited, and one untracked.
fn dirty(repo: &TestRepo) {
    repo.write_file(NAMED, "odd edited\n");
    repo.write_file(LOOKALIKE, "plain edited\n");
    repo.write_file(UNTRACKED, "new\n");
}

/// Two commits on `main`, one more on `other`, a stash, and the files of [`dirty`].
fn with_history() -> TestRepo {
    let repo = TestRepo::new();
    let git = |args: &[&str]| git_in(repo.workdir(), args);
    let commit = |message: &str| {
        git(&["add", "--all"]);
        git(&["commit", "-q", "-m", message]);
    };
    repo.write_file(NAMED, "odd\n");
    repo.write_file(LOOKALIKE, "plain\n");
    commit("first");
    git(&["branch", "-M", "main"]);
    git(&["switch", "-q", "-c", "other"]);
    repo.write_file("other.txt", "other\n");
    commit("other");
    git(&["switch", "-q", "main"]);
    repo.write_file("main.txt", "main\n");
    commit("second");
    repo.write_file("main.txt", "stashed\n");
    git(&["stash", "push", "-q", "-m", "kept"]);
    dirty(&repo);
    repo
}

fn no_commits() -> Shape {
    let repo = TestRepo::new();
    dirty(&repo);
    git_in(repo.workdir(), &["add", "--all"]);
    alone(repo)
}

fn odd_names() -> Shape {
    let repo = with_history();
    repo.write_file("-dash.txt", "dash\n");
    repo.write_file("caf\u{e9} \u{65e5}.txt", "accent\n");
    alone(repo)
}

fn conflicts() -> Shape {
    alone(conflicting_edits(&[NAMED, LOOKALIKE]))
}

fn detached() -> Shape {
    let repo = with_history();
    git_in(repo.workdir(), &["checkout", "-q", "--detach"]);
    alone(repo)
}

fn several_worktrees() -> Shape {
    let repo = with_history();
    let beside = tempfile::tempdir().expect("folder");
    let at = |name: &str| beside.path().join(name).to_string_lossy().into_owned();
    git_in(repo.workdir(), &["worktree", "add", "-q", &at("other"), "other"]);
    git_in(repo.workdir(), &["worktree", "add", "-q", "--detach", &at("loose")]);
    git_in(repo.workdir(), &["worktree", "lock", &at("loose")]);
    Shape { repo, beside: Some(beside), origin: None }
}

/// With a remote that has `main` and `other`.
fn with_origin() -> Shape {
    let origin = TestRepo::new();
    git_in(origin.workdir(), &["config", "receive.denyCurrentBranch", "ignore"]);
    let repo = with_history();
    git_in(repo.workdir(), &["remote", "add", "origin", origin.workdir().to_str().expect("utf-8")]);
    git_in(repo.workdir(), &["push", "-q", "origin", "main:main", "other:other"]);
    git_in(repo.workdir(), &["fetch", "-q"]);
    Shape { repo, beside: None, origin: Some(origin) }
}

fn follows_another_name() -> Shape {
    let shape = with_origin();
    git_in(shape.repo.workdir(), &["branch", "-q", "--set-upstream-to=origin/other", "main"]);
    shape
}

// ── The two rules ─────────────────────────────────────────────────────────

/// Every file under a folder by its path, with what it holds.
type Files = std::collections::BTreeMap<String, Vec<u8>>;

/// What is under `folder`, `.git` left out.
fn files_in(folder: &std::path::Path, under: &str, found: &mut Files) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{under}{name}");
        if entry.path().is_dir() {
            if name != ".git" {
                files_in(&entry.path(), &format!("{path}/"), found);
            }
        } else {
            found.insert(path, std::fs::read(entry.path()).expect("read"));
        }
    }
}

/// All that a refusal must leave as it was. Read from the files where that says as much: a git
/// command for each part would make this the slowest test here by far.
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    /// HEAD, the refs, the stashes, the linked worktrees and the configuration.
    records: Files,
    /// A line for each file in the index. The index itself is rewritten by a mere `git status`.
    index: Vec<String>,
    disk: Files,
}

impl Seen {
    fn of(repo: &TestRepo) -> Self {
        let git = repo.workdir().join(".git");
        let mut records = Files::new();
        for name in ["HEAD", "packed-refs", "config", "logs/refs/stash"] {
            if let Ok(text) = std::fs::read(git.join(name)) {
                records.insert(name.to_string(), text);
            }
        }
        files_in(&git.join("refs"), "refs/", &mut records);
        files_in(&git.join("worktrees"), "worktrees/", &mut records);
        records.retain(|name, _| !name.starts_with("worktrees/") || !name.ends_with("/index"));
        let mut disk = Files::new();
        files_in(repo.workdir(), "", &mut disk);
        Self { records, index: git_text(repo, &["ls-files", "--stage"]).lines().map(str::to_string).collect(), disk }
    }

    /// What there is of the files that were not named.
    fn others(&self) -> (Vec<&String>, Vec<(&String, &Vec<u8>)>) {
        (
            self.index.iter().filter(|line| !line.ends_with(&format!("\t{NAMED}"))).collect(),
            self.disk.iter().filter(|(name, _)| *name != NAMED).collect(),
        )
    }
}

/// Whether a merge, rebase, cherry-pick or revert waits for the user.
fn is_stopped(repo: &TestRepo) -> bool {
    let git = repo.workdir().join(".git");
    ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply"].iter().any(|name| git.join(name).exists())
}

fn hold(name: &str, build: fn() -> Shape) {
    let shape = build();
    let repo = &shape.repo;
    let kept = Kept::of(&shape);
    let before = Seen::of(repo);
    let was_stopped = is_stopped(repo);
    let id = |name: &str| {
        let id = git_text(repo, &["rev-parse", "--verify", "--quiet", name]);
        if id.is_empty() { NO_COMMIT.to_string() } else { id }
    };
    let (head, other) = (id("HEAD"), id("other"));
    let beside = tempfile::tempdir().expect("folder");
    let mut worked = Vec::new();
    for Row(method, kind, run) in ROWS {
        if matches!(kind, Elsewhere(_)) {
            continue;
        }
        let folder = beside.path().join(method).to_string_lossy().into_owned();
        let given = Given { head: head.clone(), other: other.clone(), folder };
        let result = run(&repo.adapter(), &given);
        let after = Seen::of(repo);
        let stopped = *kind == MayStop && !was_stopped && is_stopped(repo);
        if *kind == Read || (result.is_err() && !stopped) {
            assert_eq!(after, before, "{method} on {name} said {result:?} and changed something");
        }
        if *kind == Names {
            assert_eq!(after.others(), before.others(), "{method} on {name} touched a file it was not given");
        }
        if result.is_ok() && *kind != Read {
            worked.push(*method);
        }
        if after != before || stopped {
            kept.put_back();
        }
    }
    // Were every command refused, the first rule would hold and say nothing.
    assert!(worked.contains(&"stage_paths") && worked.len() >= 8, "{name}: only these worked: {worked:?}");
}

#[test]
fn the_rules_hold_before_the_first_commit() {
    hold("no commits", no_commits);
}

#[test]
fn the_rules_hold_with_odd_names() {
    hold("odd names", odd_names);
}

#[test]
fn the_rules_hold_with_conflicts() {
    hold("conflicts", conflicts);
}

#[test]
fn the_rules_hold_on_a_detached_head() {
    hold("detached HEAD", detached);
}

#[test]
fn the_rules_hold_with_several_worktrees() {
    hold("several worktrees", several_worktrees);
}

#[test]
fn the_rules_hold_without_an_upstream() {
    hold("no upstream", with_origin);
}

#[test]
fn the_rules_hold_with_an_upstream_of_another_name() {
    hold("other-named upstream", follows_another_name);
}

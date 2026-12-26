//! What each command does on awkward repositories. Two rules hold throughout: a refusal changes
//! nothing, and a file that was not named is not touched.
//! Design: `docs/superpowers/specs/2026-12-21-git-operations-and-worktrees-design.md`.

use super::*;

/// As a pattern it matches `a.txt`; as a name it is only itself.
const BRACKETS: &str = "[ab].txt";

fn paths(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

/// `git status --porcelain`, one entry per line: git's own word on what changed.
fn porcelain(repo: &TestRepo) -> Vec<String> {
    let output = fixture_git(repo.workdir(), &["status", "--porcelain", "--untracked-files=all"])
        .output()
        .expect("git status");
    String::from_utf8_lossy(&output.stdout).lines().map(str::to_string).collect()
}

/// The text the index holds for `path`.
fn staged_text(repo: &TestRepo, path: &str) -> String {
    let output = fixture_git(repo.workdir(), &["show", &format!(":{path}")]).output().expect("git show");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn message_of(result: Result<(), DomainError>) -> String {
    match result {
        Err(DomainError::Unknown(message)) => message,
        other => panic!("expected a refusal with a message, got {other:?}"),
    }
}

/// `[ab].txt` and `a.txt`, both committed, both edited since.
fn odd_names() -> TestRepo {
    let repo = TestRepo::new();
    let files = [(BRACKETS, "odd\n"), ("a.txt", "plain\n")];
    repo.commit("first", &files, 0);
    repo.stage_and_write(&files);
    repo.write_file(BRACKETS, "odd edited\n");
    repo.write_file("a.txt", "plain edited\n");
    repo
}

// ── Names are names, not patterns ─────────────────────────────────────────

#[test]
fn staging_and_unstaging_a_name_with_brackets_leaves_its_lookalike() {
    let repo = odd_names();
    let adapter = repo.adapter();

    adapter.stage_paths(&paths(&[BRACKETS])).expect("stage");
    assert_eq!(porcelain(&repo), ["M  [ab].txt", " M a.txt"]);

    adapter.stage_paths(&paths(&["a.txt"])).expect("stage the other");
    adapter.unstage_paths(&paths(&[BRACKETS])).expect("unstage");
    assert_eq!(porcelain(&repo), [" M [ab].txt", "M  a.txt"]);
}

#[test]
fn untracking_a_name_with_brackets_leaves_its_lookalike() {
    let repo = odd_names();
    repo.adapter().untrack_paths(&paths(&[BRACKETS])).expect("untrack");
    assert_eq!(porcelain(&repo), ["D  [ab].txt", " M a.txt", "?? [ab].txt"]);
}

#[test]
fn stashing_a_name_with_brackets_leaves_its_lookalike() {
    let repo = odd_names();
    repo.adapter().stash_push_paths("odd", &paths(&[BRACKETS])).expect("stash");
    assert_eq!(porcelain(&repo), [" M a.txt"]);
}

#[test]
fn stashing_chosen_files_takes_an_untracked_one_and_no_other() {
    let repo = odd_names();
    repo.write_file("new.txt", "new\n");
    repo.write_file("other.txt", "other\n");
    repo.adapter().stash_push_paths("two", &paths(&["a.txt", "new.txt"])).expect("stash");
    assert_eq!(porcelain(&repo), [" M [ab].txt", "?? other.txt"]);
}

#[test]
fn a_diff_of_a_name_with_brackets_is_of_that_file() {
    let repo = odd_names();
    let patch = repo.adapter().file_patch(BRACKETS, FileDisposition::Unstaged).expect("patch");
    assert_eq!(patch.path, BRACKETS);
    let texts: Vec<_> = patch.hunks.iter().flat_map(|hunk| &hunk.lines).map(|line| line.text.as_str()).collect();
    assert_eq!(texts, ["odd", "odd edited"]);
}

/// Stopped in a merge of `other`, with each of `names` in conflict.
pub(super) fn conflicting_edits(names: &[&str]) -> TestRepo {
    let repo = TestRepo::new();
    let commit_as = |text: &str| {
        for name in names {
            repo.write_file(name, &format!("{text}\n"));
        }
        git_in(repo.workdir(), &["add", "--all"]);
        git_in(repo.workdir(), &["commit", "-qm", text]);
    };
    commit_as("base");
    git_in(repo.workdir(), &["checkout", "-q", "-b", "other"]);
    commit_as("theirs");
    git_in(repo.workdir(), &["checkout", "-q", "-"]);
    commit_as("yours");
    assert!(repo.adapter().merge_branch("other", false).is_err(), "every file conflicts");
    repo
}

#[test]
fn taking_a_side_of_a_name_with_brackets_leaves_the_other_conflict() {
    let repo = conflicting_edits(&[BRACKETS, "a.txt"]);
    let adapter = repo.adapter();

    adapter.resolve_conflict(BRACKETS, core_domain::ConflictSide::Theirs).expect("take theirs");

    assert_eq!(repo.read_file(BRACKETS).as_deref(), Some("theirs\n"));
    assert_eq!(adapter.status().expect("status").conflicted_files, ["a.txt"]);
}

// ── Long lists ────────────────────────────────────────────────────────────

/// More names than Windows takes on one command line.
fn many_files() -> (TestRepo, Vec<String>) {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "a\n")], 0);
    repo.stage_and_write(&[("a.txt", "a\n")]);
    let names: Vec<String> = (0..900).map(|n| format!("a-long-enough-file-name-to-fill-the-line-{n:04}.txt")).collect();
    for name in &names {
        repo.write_file(name, "x\n");
    }
    (repo, names)
}

#[test]
fn a_long_list_is_staged_unstaged_and_stashed_whole() {
    let (repo, names) = many_files();
    let adapter = repo.adapter();
    adapter.stage_paths(&names).expect("stage");
    assert_eq!(adapter.status().expect("status").staged_files.len(), names.len());
    adapter.unstage_paths(&names).expect("unstage");
    assert_eq!(adapter.status().expect("status").untracked_files.len(), names.len());
    adapter.stash_push_paths("all of it", &names).expect("every change is a plain stash");
    assert!(porcelain(&repo).is_empty());
}

/// git's own `--pathspec-from-file` fails half way here, leaving a stash and every change.
#[cfg(windows)]
#[test]
fn a_stash_of_too_many_chosen_files_is_refused_before_it_starts() {
    let (repo, names) = many_files();
    let adapter = repo.adapter();
    let before = porcelain(&repo);
    let message = message_of(adapter.stash_push_paths("most", &names[1..]));
    assert!(message.contains("too many files"), "{message}");
    assert_eq!(porcelain(&repo), before);
    assert!(adapter.stashes().expect("stashes").is_empty());
}

// ── Discard ───────────────────────────────────────────────────────────────

#[test]
fn discarding_an_unstaged_change_goes_back_to_the_staged_version() {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "one\n")], 0);
    repo.stage_and_write(&[("a.txt", "staged\n")]);
    repo.write_file("a.txt", "later\n");

    repo.adapter().discard_path("a.txt", FileDisposition::Unstaged).expect("discard");

    assert_eq!(repo.read_file("a.txt").as_deref(), Some("staged\n"));
    assert_eq!(staged_text(&repo, "a.txt"), "staged\n");
}

#[test]
fn discarding_later_edits_to_a_new_file_keeps_the_file() {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "one\n")], 0);
    repo.stage_and_write(&[("a.txt", "one\n"), ("new.txt", "staged\n")]);
    repo.write_file("new.txt", "later\n");

    repo.adapter().discard_path("new.txt", FileDisposition::Unstaged).expect("discard");

    assert_eq!(repo.read_file("new.txt").as_deref(), Some("staged\n"));
    assert_eq!(porcelain(&repo), ["A  new.txt"]);
}

#[test]
fn discarding_a_deletion_that_is_not_staged_brings_the_file_back() {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "one\n")], 0);
    repo.stage_and_write(&[("a.txt", "one\n")]);
    std::fs::remove_file(repo.workdir().join("a.txt")).expect("delete");
    repo.adapter().discard_path("a.txt", FileDisposition::Unstaged).expect("discard");
    assert_eq!(repo.read_file("a.txt").as_deref(), Some("one\n"));
}

/// `git add -N`: the index has the name and no text, so there is no version to go back to.
#[test]
fn discarding_a_file_only_meant_to_be_added_deletes_it() {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "one\n")], 0);
    repo.stage_and_write(&[("a.txt", "one\n")]);
    repo.write_file("new.txt", "new\n");
    git_in(repo.workdir(), &["add", "-N", "new.txt"]);
    let status = repo.adapter().status().expect("status");
    assert_eq!(status.kinds.unstaged.get("new.txt"), Some(&core_domain::ChangeKind::Added), "{status:?}");

    repo.adapter().discard_path("new.txt", FileDisposition::Unstaged).expect("discard");

    assert_eq!(repo.read_file("new.txt"), None);
    assert!(porcelain(&repo).is_empty(), "{:?}", porcelain(&repo));
}

#[test]
fn discarding_a_staged_change_takes_the_later_edits_too() {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "one\n")], 0);
    repo.stage_and_write(&[("a.txt", "staged\n")]);
    repo.write_file("a.txt", "later\n");
    repo.adapter().discard_path("a.txt", FileDisposition::Staged).expect("discard");
    assert_eq!(repo.read_file("a.txt").as_deref(), Some("one\n"));
    assert!(porcelain(&repo).is_empty());
}

#[test]
fn discarding_a_name_with_brackets_leaves_its_lookalike() {
    for place in [FileDisposition::Unstaged, FileDisposition::Staged] {
        let repo = odd_names();
        repo.adapter().discard_path(BRACKETS, place).expect("discard");
        assert_eq!(repo.read_file(BRACKETS).as_deref(), Some("odd\n"));
        assert_eq!(repo.read_file("a.txt").as_deref(), Some("plain edited\n"), "{place:?}");
    }
}

#[test]
fn discarding_a_new_file_with_brackets_never_deletes_its_lookalike() {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "plain\n")], 0);
    repo.stage_and_write(&[(BRACKETS, "odd\n"), ("a.txt", "plain\n")]);
    repo.adapter().discard_path(BRACKETS, FileDisposition::Staged).expect("discard");
    assert_eq!(repo.read_file(BRACKETS), None);
    assert_eq!(repo.read_file("a.txt").as_deref(), Some("plain\n"));
}

// ── Stashes ───────────────────────────────────────────────────────────────

/// Two stashes of `a.txt`, "mine" and then "theirs", the second made since the list was read.
fn a_stash_that_moved() -> (TestRepo, core_domain::Stash) {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "one\n")], 0);
    repo.stage_and_write(&[("a.txt", "one\n")]);
    let adapter = repo.adapter();
    repo.write_file("a.txt", "mine\n");
    adapter.stash_push("mine", false).expect("stash");
    let mine = adapter.stashes().expect("stashes").remove(0);
    repo.write_file("a.txt", "theirs\n");
    adapter.stash_push("theirs", false).expect("stash");
    (repo, mine)
}

fn stash_messages(repo: &TestRepo) -> Vec<String> {
    repo.adapter().stashes().expect("stashes").into_iter().map(|stash| stash.message).collect()
}

#[test]
fn a_stash_whose_position_moved_is_still_the_one_applied_popped_and_dropped() {
    let (repo, mine) = a_stash_that_moved();
    repo.adapter().stash_apply(&mine.commit_id).expect("apply");
    assert_eq!(repo.read_file("a.txt").as_deref(), Some("mine\n"));

    let (repo, mine) = a_stash_that_moved();
    repo.adapter().stash_pop(&mine.commit_id).expect("pop");
    assert_eq!(repo.read_file("a.txt").as_deref(), Some("mine\n"));
    assert_eq!(stash_messages(&repo), ["On main: theirs"]);

    let (repo, mine) = a_stash_that_moved();
    repo.adapter().stash_drop(&mine.commit_id).expect("drop");
    assert_eq!(stash_messages(&repo), ["On main: theirs"]);
}

#[test]
fn a_stash_that_is_gone_is_refused_and_no_other_is_touched() {
    let (repo, mine) = a_stash_that_moved();
    let adapter = repo.adapter();
    adapter.stash_drop(&mine.commit_id).expect("drop");
    for refused in [adapter.stash_apply(&mine.commit_id), adapter.stash_pop(&mine.commit_id), adapter.stash_drop(&mine.commit_id)] {
        let message = message_of(refused);
        assert!(message.contains("no longer in the list"), "{message}");
    }
    assert_eq!(stash_messages(&repo), ["On main: theirs"]);
    assert_eq!(repo.read_file("a.txt").as_deref(), Some("one\n"));
}

#[test]
fn stashing_a_folder_leaves_its_untracked_files() {
    let repo = TestRepo::new();
    std::fs::create_dir(repo.workdir().join("src")).expect("folder");
    commit_file(repo.workdir(), "src/a.txt", "one\n", "first");
    repo.write_file("src/a.txt", "two\n");
    repo.write_file("src/new.txt", "new\n");
    repo.write_file("top.txt", "top\n");
    repo.adapter().stash_push_paths("folder", &paths(&["src"])).expect("stash");
    assert_eq!(porcelain(&repo), ["?? src/new.txt", "?? top.txt"]);
}

// ── Who is who in a rebase ────────────────────────────────────────────────

/// `feature` and the first branch both change `a.txt`; HEAD is on `feature`.
fn about_to_rebase() -> (TestRepo, String) {
    let repo = conflicting_branches();
    let onto = repo.head_branch();
    git_in(repo.workdir(), &["checkout", "-q", "feature"]);
    (repo, onto)
}

fn sides(onto: &str, branch: &str) -> Option<core_domain::RebaseSides> {
    Some(core_domain::RebaseSides { onto: onto.to_string(), branch: branch.to_string(), step: Some((1, 1)) })
}

#[test]
fn a_stopped_rebase_names_both_sides_and_each_keeps_its_own_text() {
    use core_domain::ConflictSide::{Theirs, Yours};
    for (side, text) in [(Yours, "yours\n"), (Theirs, "theirs\n")] {
        let (repo, onto) = about_to_rebase();
        let adapter = repo.adapter();
        assert_eq!(adapter.status().expect("status").rebase, None);
        assert!(adapter.rebase_onto(&onto).is_err(), "it stops on the conflict");
        let named = adapter.status().expect("status").rebase;
        assert_eq!(named, sides(&onto, "feature"));
        // `conflicting_branches` wrote "theirs" on feature and "yours" on the branch rebased onto.
        adapter.resolve_conflict("a.txt", side).expect("take a side");
        assert_eq!(repo.read_file("a.txt").as_deref(), Some(text), "{}", named.expect("named").name(side));
    }
}

#[test]
fn a_rebase_names_the_branch_it_was_given_when_two_are_at_that_commit() {
    let (repo, onto) = about_to_rebase();
    git_in(repo.workdir(), &["branch", "aaa", &onto]);
    assert!(repo.adapter().rebase_onto(&onto).is_err());
    assert_eq!(repo.adapter().status().expect("status").rebase, sides(&onto, "feature"));
}

#[test]
fn a_rebase_started_by_a_pull_names_the_remote_branch() {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    let clone = cloned_from(&origin);
    origin.commit("from origin", &[("a.txt", "origin\n")], 60);
    commit_file(clone.path(), "a.txt", "clone\n", "from the clone");
    let adapter = GitoxideAdapter::new(clone.path().to_str().expect("utf-8 temp path"));
    assert!(adapter.pull(PullMode::Rebase).is_err(), "it stops on the conflict");
    assert_eq!(adapter.status().expect("status").rebase, sides("origin/main", "main"));
}

#[test]
fn a_rebase_between_bare_commits_names_them_by_short_id() {
    let (repo, onto) = about_to_rebase();
    let id = |name: &str| {
        let output = fixture_git(repo.workdir(), &["rev-parse", name]).output().expect("rev-parse");
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };
    let (onto_id, own_id) = (id(&onto), id("feature"));
    git_in(repo.workdir(), &["checkout", "-q", "--detach", "feature"]);
    git_in(repo.workdir(), &["branch", "-D", &onto]);
    assert!(repo.adapter().rebase_onto(&onto_id).is_err());
    assert_eq!(repo.adapter().status().expect("status").rebase, sides(&onto_id[..8], &own_id[..8]));
}

#[test]
fn a_merge_has_no_rebase_sides() {
    let repo = conflicting_branches();
    assert!(repo.adapter().merge_branch("feature", false).is_err());
    assert_eq!(repo.adapter().status().expect("status").rebase, None);
}

// ── What removing a worktree deletes ──────────────────────────────────────

use core_domain::{WorktreeLosses, WorktreeRemoval};

/// A repository with a worktree on `feature`, and the worktree's path.
fn with_linked_worktree() -> (TestRepo, tempfile::TempDir, String) {
    let repo = TestRepo::with_feature_branch();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "linked");
    repo.adapter().add_worktree(&NewWorktree::existing(&path, "feature")).expect("add worktree");
    (repo, parent, path)
}

fn write_in(dir: &str, name: &str, text: &str) {
    let path = std::path::Path::new(dir).join(name);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("make folder");
    std::fs::write(path, text).expect("write");
}

#[test]
fn a_clean_worktree_loses_nothing_when_removed() {
    let (repo, _parent, path) = with_linked_worktree();
    assert_eq!(repo.adapter().worktree_losses(&path), Ok(WorktreeLosses::default()));
}

#[test]
fn removing_a_worktree_would_lose_its_edits_new_files_and_ignored_files() {
    let (repo, _parent, path) = with_linked_worktree();
    write_in(&path, ".gitignore", ".env\nnode_modules/\n");
    write_in(&path, "a.txt", "edited\n");
    write_in(&path, "name with [brackets].txt", "new\n");
    write_in(&path, ".env", "KEY=1\n");
    write_in(&path, "node_modules/a/one.js", "1\n");
    write_in(&path, "node_modules/b/two.js", "2\n");

    let losses = repo.adapter().worktree_losses(&path).expect("losses");
    assert_eq!(losses.uncommitted, [".gitignore", "a.txt", "name with [brackets].txt"]);
    assert_eq!(losses.ignored, [".env", "node_modules/"], "a wholly ignored folder is one line");
    assert_eq!(losses.commits, []);
}

#[test]
fn a_renamed_file_is_one_loss_under_its_new_name() {
    let (repo, _parent, path) = with_linked_worktree();
    let dir = std::path::Path::new(&path);
    git_in(dir, &["mv", "a.txt", "moved.txt"]);
    assert_eq!(repo.adapter().worktree_losses(&path).expect("losses").uncommitted, ["moved.txt"]);
}

#[test]
fn commits_on_no_branch_are_lost_newest_first_until_a_branch_holds_them() {
    let (repo, _parent, path) = with_linked_worktree();
    let dir = std::path::Path::new(&path);
    commit_file(dir, "on-branch.txt", "1\n", "on the branch");
    git_in(dir, &["checkout", "-q", "--detach"]);
    commit_file(dir, "x.txt", "1\n", "first loose");
    commit_file(dir, "x.txt", "2\n", "second loose");
    let adapter = repo.adapter();

    let commits = adapter.worktree_losses(&path).expect("losses").commits;
    let subjects: Vec<_> = commits.iter().map(|commit| commit.subject.as_str()).collect();
    assert_eq!(subjects, ["second loose", "first loose"]);

    adapter.create_branch("kept", &commits[0].id, false).expect("branch");
    assert_eq!(adapter.worktree_losses(&path).expect("losses").commits, []);
}

#[test]
fn a_worktree_whose_folder_is_gone_has_nothing_left_to_lose() {
    let (repo, _parent, path) = with_linked_worktree();
    std::fs::remove_dir_all(&path).expect("remove folder");
    let adapter = repo.adapter();
    assert_eq!(adapter.worktree_losses(&path), Ok(WorktreeLosses::default()));
    assert_eq!(adapter.remove_worktree(&path, false), Ok(WorktreeRemoval::Done));
}

#[test]
fn a_locked_worktree_is_refused_and_keeps_its_files() {
    let (repo, _parent, path) = with_linked_worktree();
    write_in(&path, "new.txt", "new\n");
    git_in(repo.workdir(), &["worktree", "lock", &path]);
    let adapter = repo.adapter();
    assert!(adapter.remove_worktree(&path, true).is_err());
    assert!(std::path::Path::new(&path).join("new.txt").exists());
    assert_eq!(adapter.worktrees().expect("list").len(), 2);
}

/// Windows refuses to delete a file another program holds open. Git then forgets the worktree
/// all the same and leaves the folder.
#[cfg(windows)]
#[test]
fn a_folder_left_by_a_held_file_is_reported_and_can_be_finished() {
    use std::os::windows::fs::OpenOptionsExt;
    let (repo, _parent, path) = with_linked_worktree();
    let adapter = repo.adapter();
    // Others may read the file, as git's own check does, but not delete it.
    const FILE_SHARE_READ: u32 = 1;
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(std::path::Path::new(&path).join("a.txt"))
        .expect("hold a file");

    let removed = adapter.remove_worktree(&path, false).expect("git's record is gone");
    assert_eq!(removed, WorktreeRemoval::FolderLeft);
    assert!(std::path::Path::new(&path).exists());
    assert_eq!(adapter.worktrees().expect("list").len(), 1);
    assert!(adapter.remove_worktree_folder(&path).is_err(), "still held");

    drop(held);
    adapter.remove_worktree_folder(&path).expect("finish");
    assert!(!std::path::Path::new(&path).exists());
}

#[test]
fn finishing_never_deletes_a_folder_git_still_uses() {
    let (repo, parent, path) = with_linked_worktree();
    let adapter = repo.adapter();
    let other = TestRepo::new();
    let main = repo.workdir().to_str().expect("utf-8").to_string();
    let holds_the_worktree = parent.path().to_str().expect("utf-8").to_string();
    let another_repository = other.workdir().to_str().expect("utf-8").to_string();
    let inside = std::path::Path::new(&main).join(".git").to_str().expect("utf-8").to_string();
    for folder in [&path, &main, &holds_the_worktree, &another_repository, &inside, &"relative".to_string(), &String::new()] {
        assert!(adapter.remove_worktree_folder(folder).is_err(), "{folder}");
    }
    assert!(std::path::Path::new(&path).join("a.txt").exists());
    assert!(other.workdir().join(".git").exists());
}

// ── Making a worktree ─────────────────────────────────────────────────────

use core_domain::{WorktreeBranch, WorktreeFault};

pub(super) fn git_text(repo: &TestRepo, args: &[&str]) -> String {
    let output = fixture_git(repo.workdir(), args).output().expect("run git");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn has_branch(repo: &TestRepo, name: &str) -> bool {
    !git_text(repo, &["branch", "--list", name]).is_empty()
}

fn faults(repo: &TestRepo, wanted: &NewWorktree) -> Vec<WorktreeFault> {
    repo.adapter().check_worktree(wanted).expect("check")
}

/// Checked, refused with the same words, and nothing changed.
fn assert_refused(repo: &TestRepo, wanted: &NewWorktree, fault: WorktreeFault) {
    let before = (git_text(repo, &["for-each-ref"]), git_text(repo, &["worktree", "list"]));
    assert_eq!(faults(repo, wanted), std::slice::from_ref(&fault));
    assert_eq!(repo.adapter().add_worktree(wanted), Err(DomainError::Unknown(fault.message())));
    assert_eq!((git_text(repo, &["for-each-ref"]), git_text(repo, &["worktree", "list"])), before);
}

#[test]
fn a_worktree_that_can_be_made_has_no_faults_and_checking_makes_nothing() {
    let repo = TestRepo::with_feature_branch();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "deep/er/linked");
    let wanted = NewWorktree::existing(&path, "feature");
    assert_eq!(faults(&repo, &wanted), []);
    assert!(!std::path::Path::new(&path).exists());
    assert_eq!(repo.adapter().add_worktree(&wanted), Ok(None));
    assert!(std::path::Path::new(&path).join(".git").exists());
}

#[test]
fn a_branch_that_is_not_there_is_refused() {
    let repo = TestRepo::with_feature_branch();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "linked");
    assert_refused(&repo, &NewWorktree::existing(&path, "nope"), WorktreeFault::NoSuchBranch("nope".into()));
    // A commit is not a branch: git would check it out on no branch at all.
    let id = git_text(&repo, &["rev-parse", "HEAD"]);
    assert_refused(&repo, &NewWorktree::existing(&path, &id), WorktreeFault::NoSuchBranch(id.clone()));
    assert_refused(&repo, &NewWorktree::existing(&path, ""), WorktreeFault::NoBranch);
}

#[test]
fn a_new_branch_is_refused_when_its_name_cannot_be_used() {
    let repo = TestRepo::with_feature_branch();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "linked");
    let named = |name: &str| NewWorktree::new_branch(&path, name, None);
    assert_refused(&repo, &named("feature"), WorktreeFault::BranchExists("feature".into()));
    assert_refused(&repo, &named("bad name"), WorktreeFault::BadBranchName("bad name".into()));
    assert_refused(&repo, &named("a\\b"), WorktreeFault::BadBranchName("a\\b".into()));
    let clash = |name: &str, other: &str| WorktreeFault::BranchClash { name: name.into(), other: other.into() };
    assert_refused(&repo, &named("feature/x"), clash("feature/x", "feature"));
    assert!(fixture_git(repo.workdir(), &["branch", "team/one"]).status().expect("git").success());
    assert_refused(&repo, &named("team"), clash("team", "team/one"));
}

#[cfg(windows)]
#[test]
fn a_name_that_differs_only_in_case_is_the_same_branch_on_windows() {
    let repo = TestRepo::with_feature_branch();
    let parent = tempfile::tempdir().expect("temp dir");
    let wanted = NewWorktree::new_branch(&linked_path(&parent, "linked"), "Feature", None);
    assert_refused(&repo, &wanted, WorktreeFault::BranchExists("feature".into()));
}

#[test]
fn a_start_that_is_not_there_and_a_repository_with_no_commits_are_refused() {
    let repo = TestRepo::with_feature_branch();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "linked");
    let wanted = NewWorktree::new_branch(&path, "topic", Some("--nope"));
    assert_refused(&repo, &wanted, WorktreeFault::NoSuchStart("--nope".into()));
    let empty = TestRepo::new();
    assert_refused(&empty, &NewWorktree::new_branch(&path, "topic", None), WorktreeFault::NoCommits);
}

#[test]
fn a_branch_open_in_another_worktree_says_where() {
    let (repo, parent, linked) = with_linked_worktree();
    let second = linked_path(&parent, "second");
    let found = faults(&repo, &NewWorktree::existing(&second, "feature"));
    let [WorktreeFault::OpenAt { branch, path }] = found.as_slice() else { panic!("got {found:?}") };
    assert_eq!(branch, "feature");
    assert_eq!(std::fs::canonicalize(path).unwrap(), std::fs::canonicalize(&linked).unwrap());
    assert!(repo.adapter().add_worktree(&NewWorktree::existing(&second, "feature")).is_err());
}

#[test]
fn a_folder_must_be_whole_and_new_or_empty() {
    let repo = TestRepo::with_feature_branch();
    let parent = tempfile::tempdir().expect("temp dir");
    let at = |path: &str| NewWorktree::existing(path, "feature");
    assert_refused(&repo, &at(""), WorktreeFault::NoFolder);
    assert_refused(&repo, &at("relative/linked"), WorktreeFault::FolderNotFull("relative/linked".into()));

    let taken = linked_path(&parent, "taken");
    write_in(&taken, "keep.txt", "keep");
    write_in(&linked_path(&parent, "taken-2"), "keep.txt", "keep");
    let free = Some(format!("{taken}-3"));
    assert_refused(&repo, &at(&taken), WorktreeFault::FolderTaken { path: taken.clone(), free });
    assert!(std::path::Path::new(&taken).join("keep.txt").exists());

    let file = linked_path(&parent, "taken/keep.txt");
    assert_refused(&repo, &at(&file), WorktreeFault::NotAFolder(file.clone()));
    let below = format!("{file}/linked");
    assert_refused(&repo, &at(&below), WorktreeFault::NotAFolder(file.clone()));

    let empty = linked_path(&parent, "empty");
    std::fs::create_dir(&empty).expect("make folder");
    assert_eq!(repo.adapter().add_worktree(&at(&empty)), Ok(None));
}

/// `origin/main` and `origin/feature/x`, with `origin` set up as a clone has it.
fn with_remote_branches() -> TestRepo {
    let repo = TestRepo::with_feature_branch();
    let url = repo.workdir().to_string_lossy().into_owned();
    for args in [
        vec!["remote", "add", "origin", url.as_str()],
        vec!["update-ref", "refs/remotes/origin/main", "HEAD"],
        vec!["update-ref", "refs/remotes/origin/team/x", "feature"],
        vec!["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main"],
    ] {
        assert!(fixture_git(repo.workdir(), &args).status().expect("git").success(), "{args:?}");
    }
    repo
}

#[test]
fn a_remote_branch_is_tracked_and_a_new_branch_from_one_is_not() {
    let repo = with_remote_branches();
    let parent = tempfile::tempdir().expect("temp dir");
    let track = |remote: &str| NewWorktree {
        path: linked_path(&parent, "tracked"),
        branch: WorktreeBranch::Track { name: "team/x".into(), remote_branch: remote.into() },
    };
    assert_refused(&repo, &track("origin/gone"), WorktreeFault::NoSuchStart("origin/gone".into()));
    assert_eq!(repo.adapter().add_worktree(&track("origin/team/x")), Ok(None));
    assert_eq!(git_text(&repo, &["config", "branch.team/x.merge"]), "refs/heads/team/x");

    let fresh = NewWorktree::new_branch(&linked_path(&parent, "fresh"), "fresh", Some("origin/main"));
    assert_eq!(repo.adapter().add_worktree(&fresh), Ok(None));
    assert_eq!(git_text(&repo, &["config", "branch.fresh.merge"]), "");
}

#[test]
fn the_choices_name_the_remotes_default_branch() {
    let repo = with_remote_branches();
    let choices = repo.adapter().worktree_choices().expect("choices");
    assert_eq!(choices.default_start.as_deref(), Some("origin/main"));
    assert!(choices.branches.iter().any(|branch| branch.name == "origin/team/x"));
    assert_eq!(TestRepo::with_feature_branch().adapter().worktree_choices().expect("choices").default_start, None);
}

fn hook(repo: &TestRepo, name: &str, script: &str) {
    write_in(&repo.workdir().to_string_lossy(), &format!(".git/hooks/{name}"), &format!("#!/bin/sh\n{script}\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = std::path::Path::new(repo.workdir()).join(".git/hooks").join(name);
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("make it run");
    }
}

#[test]
fn a_hook_that_fails_after_the_worktree_is_made_is_a_warning() {
    let repo = TestRepo::with_feature_branch();
    hook(&repo, "post-checkout", "echo no packages >&2; exit 1");
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "linked");
    let warning = repo.adapter().add_worktree(&NewWorktree::new_branch(&path, "topic", None)).expect("made");
    assert!(warning.expect("a warning").contains("no packages"));
    assert!(has_branch(&repo, "topic"));
    assert_eq!(repo.adapter().worktrees().expect("list").len(), 2);
}

#[test]
fn a_failed_attempt_takes_back_the_branch_it_made() {
    let repo = TestRepo::with_feature_branch();
    // Lets the branch be made, and stops git at the new worktree's own HEAD.
    hook(&repo, "reference-transaction", "[ \"$1\" = prepared ] && grep -q ' HEAD$' && exit 1; exit 0");
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "linked");
    let result = repo.adapter().add_worktree(&NewWorktree::new_branch(&path, "topic", None));
    assert!(result.is_err(), "{result:?}");
    assert!(!has_branch(&repo, "topic"));
    // One that was there before stays.
    assert!(repo.adapter().add_worktree(&NewWorktree::existing(&path, "feature")).is_err());
    assert!(has_branch(&repo, "feature"));
}

// ── Missing and locked worktrees ──────────────────────────────────────────

fn with_missing_worktree() -> (TestRepo, tempfile::TempDir, String) {
    let (repo, parent, path) = with_linked_worktree();
    std::fs::remove_dir_all(&path).expect("delete by hand");
    (repo, parent, path)
}

#[test]
fn a_worktree_deleted_by_hand_is_missing_and_still_holds_its_branch_and_folder() {
    let (repo, parent, path) = with_missing_worktree();
    let adapter = repo.adapter();
    assert_eq!(adapter.worktrees().expect("list").len(), 1);
    let missing = adapter.missing_worktrees().expect("missing");
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].branch.as_deref(), Some("feature"));
    assert_eq!(missing[0].locked, None);

    let elsewhere = faults(&repo, &NewWorktree::existing(&linked_path(&parent, "other"), "feature"));
    assert!(matches!(elsewhere.as_slice(), [WorktreeFault::HeldByMissing { .. }]), "{elsewhere:?}");
    let same = faults(&repo, &NewWorktree::new_branch(&path, "topic", None));
    assert!(matches!(same.as_slice(), [WorktreeFault::FolderRecorded(_)]), "{same:?}");
}

#[test]
fn a_locked_worktree_on_an_unplugged_drive_is_missing_too() {
    let (repo, _parent, path) = with_linked_worktree();
    assert!(fixture_git(repo.workdir(), &["worktree", "lock", "--reason", "on the USB drive", &path]).status().expect("git").success());
    let listed = repo.adapter().worktrees().expect("list");
    assert_eq!(listed[1].locked.as_deref(), Some("on the USB drive"));
    std::fs::remove_dir_all(&path).expect("unplug");
    let adapter = repo.adapter();
    assert_eq!(adapter.worktrees().expect("list").len(), 1);
    assert_eq!(adapter.missing_worktrees().expect("missing")[0].locked.as_deref(), Some("on the USB drive"));
    // Locked means keep: neither way out works until it is unlocked.
    assert!(adapter.clear_worktree_record(&path).is_err());
    assert!(adapter.restore_worktree(&path).is_err());
    adapter.unlock_worktree(&path).expect("unlock");
    adapter.clear_worktree_record(&path).expect("clear");
}

#[test]
fn a_missing_worktree_can_be_made_again() {
    let (repo, _parent, path) = with_missing_worktree();
    let adapter = repo.adapter();
    adapter.restore_worktree(&path).expect("restore");
    assert!(adapter.missing_worktrees().expect("missing").is_empty());
    let listed = adapter.worktrees().expect("list");
    assert_eq!((listed.len(), listed[1].branch.as_str()), (2, "feature"));
    // There is nothing missing now.
    assert!(adapter.restore_worktree(&path).is_err());
}

#[test]
fn clearing_a_record_frees_the_branch_and_never_touches_a_folder_that_is_back() {
    let (repo, _parent, path) = with_missing_worktree();
    let adapter = repo.adapter();
    std::fs::create_dir(&path).expect("back");
    write_in(&path, "keep.txt", "keep");
    assert!(adapter.clear_worktree_record(&path).is_err());
    assert!(std::path::Path::new(&path).join("keep.txt").exists());
    std::fs::remove_dir_all(&path).expect("gone again");
    adapter.clear_worktree_record(&path).expect("clear");
    assert!(adapter.missing_worktrees().expect("missing").is_empty());
    assert!(has_branch(&repo, "feature"));
    assert_eq!(faults(&repo, &NewWorktree::existing(&path, "feature")), []);
}

#[test]
fn a_record_that_alone_holds_commits_is_not_cleared_but_can_be_made_again() {
    let (repo, _parent, path) = with_linked_worktree();
    for args in [vec!["checkout", "-q", "--detach"], vec!["commit", "-q", "--allow-empty", "-m", "loose"]] {
        assert!(fixture_git(path.as_ref(), &args).status().expect("git").success());
    }
    std::fs::remove_dir_all(&path).expect("delete by hand");
    let adapter = repo.adapter();
    let head = adapter.missing_worktrees().expect("missing")[0].head.clone();
    assert!(message_of(adapter.clear_worktree_record(&path)).contains("1 commit"));
    adapter.restore_worktree(&path).expect("restore");
    let now = fixture_git(path.as_ref(), &["rev-parse", "HEAD"]).output().expect("git");
    assert_eq!(String::from_utf8_lossy(&now.stdout).trim(), head);
}

// ── Merge, rebase and conflicts ───────────────────────────────────────────

const NUMBERED: &str = "subject\n\n#23542 the ticket\nbody";

fn commit_all(repo: &TestRepo, message: &str) {
    git_in(repo.workdir(), &["add", "--all"]);
    git_in(repo.workdir(), &["commit", "-q", "--cleanup=whitespace", "-m", message]);
}

/// On `main` with `a.txt` changed there and on `feature`, whose commit is `NUMBERED`.
/// `theirs` and `yours` are the file on each side; `None` deletes it.
fn about_to_conflict(yours: Option<&str>, theirs: Option<&str>) -> TestRepo {
    let repo = TestRepo::new();
    repo.write_file("a.txt", "base\n");
    repo.write_file("keep.txt", "keep\n");
    commit_all(&repo, "base");
    git_in(repo.workdir(), &["branch", "-M", "main"]);
    let set = |text: Option<&str>| match text {
        Some(text) => repo.write_file("a.txt", text),
        None => std::fs::remove_file(repo.workdir().join("a.txt")).expect("delete"),
    };
    git_in(repo.workdir(), &["switch", "-q", "-c", "feature"]);
    set(theirs);
    commit_all(&repo, NUMBERED);
    git_in(repo.workdir(), &["switch", "-q", "main"]);
    set(yours);
    commit_all(&repo, "yours");
    repo
}

fn tip(repo: &TestRepo, name: &str) -> String {
    git_text(repo, &["rev-parse", name])
}

fn operation(repo: &TestRepo) -> Option<RepoOperation> {
    repo.adapter().status().expect("status").operation
}

#[test]
fn continuing_keeps_message_lines_that_start_with_a_hash() {
    for operation in [RepoOperation::CherryPick, RepoOperation::Rebase, RepoOperation::Merge] {
        let repo = about_to_conflict(Some("yours\n"), Some("theirs\n"));
        let adapter = repo.adapter();
        let stopped = match operation {
            RepoOperation::Rebase => {
                git_in(repo.workdir(), &["switch", "-q", "feature"]);
                adapter.rebase_onto("main")
            }
            RepoOperation::Merge => {
                let merge = fixture_git(repo.workdir(), &["merge", "-m", NUMBERED, "feature"]).output().expect("merge");
                if merge.status.success() { Ok(()) } else { Err(DomainError::Unknown(String::new())) }
            }
            _ => adapter.cherry_pick(&tip(&repo, "feature")),
        };
        assert!(stopped.is_err(), "{operation:?} conflicts");
        repo.write_file("a.txt", "both\n");
        adapter.stage_paths(&paths(&["a.txt"])).expect("resolve");
        adapter.continue_operation(operation).expect("continue");
        assert_eq!(git_text(&repo, &["log", "-1", "--format=%B"]), NUMBERED, "{operation:?}");
    }
}

#[test]
fn a_rebase_that_stops_again_leaves_a_message_the_terminal_can_finish() {
    let repo = about_to_conflict(Some("yours\n"), Some("theirs\n"));
    git_in(repo.workdir(), &["switch", "-q", "feature"]);
    repo.write_file("a.txt", "theirs again\n");
    commit_all(&repo, "second");
    let adapter = repo.adapter();
    assert!(adapter.rebase_onto("main").is_err());
    repo.write_file("a.txt", "both\n");
    adapter.stage_paths(&paths(&["a.txt"])).expect("resolve");
    assert!(adapter.continue_operation(RepoOperation::Rebase).is_err(), "the second conflicts too");
    let message = std::fs::read_to_string(repo.workdir().join(".git/MERGE_MSG")).expect("message");
    assert_eq!(message.trim_end(), "second\n\n# Conflicts:\n#\ta.txt");
}

/// Commits to `a.txt` that all conflict when moved, and a rebase from a terminal that combines the
/// last one or two into the first and stops there. The first one's message is `NUMBERED`.
fn stopped_while_combining(steps: &[(&str, &str)]) -> TestRepo {
    let repo = TestRepo::new();
    for (text, message) in [("base", "base"), ("one", NUMBERED), ("two", "two"), ("three", "#8 three"), ("four", "four")] {
        repo.write_file("a.txt", &format!("{text}\n"));
        commit_all(&repo, message);
    }
    let plan: String = steps.iter().map(|(verb, at)| format!("{verb} {}\n", tip(&repo, at))).collect();
    repo.write_file(".git/plan", &plan);
    let rebase = fixture_git(repo.workdir(), &["rebase", "-i", "HEAD~4"])
        .env("GIT_SEQUENCE_EDITOR", "cp .git/plan")
        .output()
        .expect("rebase");
    assert!(!rebase.status.success(), "it conflicts");
    repo
}

/// Resolve and continue until the rebase is over.
fn resolve_all(repo: &TestRepo) {
    for step in 0..5 {
        if operation(repo).is_none() {
            return;
        }
        repo.write_file("a.txt", &format!("resolved {step}\n"));
        repo.adapter().stage_paths(&paths(&["a.txt"])).expect("resolve");
        let _ = repo.adapter().continue_operation(RepoOperation::Rebase);
    }
    panic!("the rebase does not end");
}

#[test]
fn continuing_while_commits_are_combined_leaves_gits_own_words_out_of_the_message() {
    let messages = |steps: &[(&str, &str)]| {
        let repo = stopped_while_combining(steps);
        resolve_all(&repo);
        let all = git_text(&repo, &["log", "--format=%B%x00"]);
        all.split('\0').map(|message| message.trim().to_string()).filter(|message| !message.is_empty()).collect::<Vec<_>>()
    };
    let one = [("pick", "HEAD~3"), ("fixup", "HEAD~1"), ("pick", "HEAD~2")];
    assert_eq!(messages(&one), ["two", NUMBERED, "base"]);
    let two = [("pick", "HEAD~3"), ("fixup", "HEAD~1"), ("fixup", "HEAD"), ("pick", "HEAD~2")];
    assert_eq!(messages(&two), ["two", NUMBERED, "base"]);
    let both = format!("{NUMBERED}\n\n#8 three\n\nfour");
    let squash = [("pick", "HEAD~3"), ("squash", "HEAD~1"), ("squash", "HEAD"), ("pick", "HEAD~2")];
    assert_eq!(messages(&squash), ["two", both.as_str(), "base"]);
}

#[test]
fn a_cherry_pick_with_nothing_left_can_be_skipped() {
    let repo = about_to_conflict(Some("yours\n"), Some("theirs\n"));
    let adapter = repo.adapter();
    let before = tip(&repo, "main");
    assert!(adapter.cherry_pick(&tip(&repo, "feature")).is_err());
    adapter.resolve_conflict("a.txt", core_domain::ConflictSide::Yours).expect("yours");
    assert!(adapter.continue_operation(RepoOperation::CherryPick).is_err(), "there is nothing to commit");
    adapter.skip_operation(RepoOperation::CherryPick).expect("skip");
    assert_eq!((operation(&repo), tip(&repo, "main")), (None, before));
    assert!(porcelain(&repo).is_empty());
}

#[test]
fn a_rebase_skips_one_commit_and_replays_the_rest() {
    let repo = about_to_conflict(Some("yours\n"), Some("theirs\n"));
    git_in(repo.workdir(), &["switch", "-q", "feature"]);
    repo.write_file("other.txt", "other\n");
    commit_all(&repo, "other");
    let adapter = repo.adapter();
    assert!(adapter.rebase_onto("main").is_err());
    adapter.skip_operation(RepoOperation::Rebase).expect("skip");
    assert_eq!(operation(&repo), None);
    assert_eq!(git_text(&repo, &["log", "--format=%s"]), "other\nyours\nbase");
}

#[test]
fn a_merge_cannot_be_skipped() {
    let repo = about_to_conflict(Some("yours\n"), Some("theirs\n"));
    let adapter = repo.adapter();
    assert!(adapter.merge_branch("feature", false).is_err());
    assert!(adapter.skip_operation(RepoOperation::Merge).is_err());
    assert_eq!(operation(&repo), Some(RepoOperation::Merge));
}

#[test]
fn taking_the_side_that_deleted_a_file_deletes_it() {
    use core_domain::ConflictSide::{Theirs, Yours};
    for (yours, theirs, side, left) in [
        (None, Some("theirs\n"), Yours, None),
        (None, Some("theirs\n"), Theirs, Some("theirs\n")),
        (Some("yours\n"), None, Theirs, None),
        (Some("yours\n"), None, Yours, Some("yours\n")),
    ] {
        let repo = about_to_conflict(yours, theirs);
        let adapter = repo.adapter();
        assert!(adapter.merge_branch("feature", false).is_err());
        adapter.resolve_conflict("a.txt", side).expect("take a side");
        assert_eq!(repo.read_file("a.txt").as_deref(), left, "{yours:?} {theirs:?} {side:?}");
        assert!(adapter.status().expect("status").conflicted_files.is_empty());
        assert_eq!(repo.read_file("keep.txt").as_deref(), Some("keep\n"));
    }
}

#[test]
fn the_merge_tool_is_not_opened_for_a_file_deleted_on_one_side() {
    let repo = about_to_conflict(None, Some("theirs\n"));
    let adapter = repo.adapter();
    assert!(adapter.merge_branch("feature", false).is_err());
    let before = porcelain(&repo);
    let refusal = message_of(adapter.run_merge_tool("a.txt", "no-such-tool", &Default::default()));
    assert!(refusal.contains("a.txt was deleted on one side"), "{refusal}");
    assert_eq!(porcelain(&repo), before);
}

// ── Before the first commit ───────────────────────────────────────────────

#[test]
fn unstaging_before_the_first_commit_keeps_the_file() {
    let repo = TestRepo::new();
    repo.write_file(BRACKETS, "odd\n");
    repo.write_file("a.txt", "plain\n");
    let adapter = repo.adapter();
    adapter.stage_paths(&paths(&[BRACKETS, "a.txt"])).expect("stage");
    repo.write_file(BRACKETS, "odd edited\n");
    adapter.unstage_paths(&paths(&[BRACKETS])).expect("unstage");
    assert_eq!(porcelain(&repo), ["A  a.txt", "?? [ab].txt"]);
    assert_eq!(repo.read_file(BRACKETS).as_deref(), Some("odd edited\n"));
}

// ── Stop tracking ─────────────────────────────────────────────────────────

#[test]
fn stop_tracking_passes_over_what_is_not_tracked() {
    let repo = odd_names();
    repo.write_file("new.txt", "new\n");
    repo.adapter().untrack_paths(&paths(&["a.txt", "new.txt"])).expect("untrack");
    assert_eq!(porcelain(&repo), [" M [ab].txt", "D  a.txt", "?? a.txt", "?? new.txt"]);
}

#[test]
fn stop_tracking_says_so_when_nothing_is_tracked() {
    let repo = odd_names();
    std::fs::create_dir(repo.workdir().join("bin")).expect("folder");
    repo.write_file("bin/x.txt", "x\n");
    let before = porcelain(&repo);
    assert_eq!(message_of(repo.adapter().untrack_paths(&paths(&["bin"]))), core_domain::NOTHING_TRACKED);
    assert_eq!(porcelain(&repo), before);
}

// ── Switching ─────────────────────────────────────────────────────────────

#[test]
fn a_switch_whose_hook_fails_says_the_switch_was_made() {
    let repo = about_to_conflict(Some("yours\n"), Some("theirs\n"));
    hook(&repo, "post-checkout", "echo hook says no >&2\nexit 1");
    let error = repo.adapter().checkout_branch("feature").expect_err("the hook failed");
    assert_eq!(error, DomainError::SwitchedWithWarning("hook says no".into()));
    assert_eq!(git_text(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]), "feature");
    // Asked again from there, nothing moves, and it is no different.
    let refused = repo.adapter().checkout_branch("no-such-branch").expect_err("not there");
    assert!(matches!(refused, DomainError::Unknown(_)), "{refused:?}");
}

// ── Tracking and Push ─────────────────────────────────────────────────────

fn config(dir: &std::path::Path, key: &str) -> Option<String> {
    let output = fixture_git(dir, &["config", "--get", key]).output().expect("config");
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[test]
fn a_new_branch_tracks_a_remote_branch_only_of_its_own_name() {
    let (origin, dest) = origin_and_clone();
    git_in(origin.workdir(), &["branch", "release"]);
    git_in(dest.path(), &["fetch", "-q"]);
    let base = format!("origin/{}", origin.head_branch());
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8"));
    adapter.create_branch("fix", &base, true).expect("from another name");
    adapter.create_branch("release", "origin/release", true).expect("same name");
    assert_eq!(config(dest.path(), "branch.fix.merge"), None);
    assert_eq!(config(dest.path(), "branch.release.merge").as_deref(), Some("refs/heads/release"));

    git_in(dest.path(), &["branch", "-q", "-D", "release"]);
    adapter.create_branch("release", "origin/release", false).expect("asked not to follow");
    assert_eq!(config(dest.path(), "branch.release.merge"), None);

    // Asked to follow, it does, whatever git is set to do by itself.
    git_in(dest.path(), &["branch", "-q", "-D", "release"]);
    git_in(dest.path(), &["config", "branch.autoSetupMerge", "false"]);
    adapter.create_branch("release", "origin/release", true).expect("asked to follow");
    assert_eq!(config(dest.path(), "branch.release.merge").as_deref(), Some("refs/heads/release"));
}

/// A clone on `fix`, which follows the remote's default branch, with a commit to push.
fn follows_another_name() -> (TestRepo, tempfile::TempDir, String) {
    let (origin, dest) = origin_and_clone();
    let base = format!("origin/{}", origin.head_branch());
    git_in(dest.path(), &["switch", "-q", "-c", "fix", "--track", &base]);
    commit_file(dest.path(), "b.txt", "b\n", "fix");
    (origin, dest, base)
}

#[test]
fn pushing_a_branch_that_follows_another_name_asks_and_can_go_either_way() {
    let (origin, dest, base) = follows_another_name();
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8"));
    let refs = git_text(&origin, &["for-each-ref"]);
    assert_eq!(
        adapter.push(),
        Err(DomainError::UpstreamHasAnotherName { branch: "fix".into(), remote: "origin".into(), upstream: base.clone() })
    );
    assert_eq!(git_text(&origin, &["for-each-ref"]), refs);

    adapter.push_to_upstream(&base).expect("to the followed branch");
    let sent = head_at(dest.path()).to_string();
    assert_eq!(tip(&origin, &origin.head_branch()), sent);
    assert!(!has_branch(&origin, "fix"));

    assert!(adapter.push_to_upstream("origin/elsewhere").is_err(), "not the one the question named");
    adapter.publish("origin").expect("to its own name");
    assert_eq!(tip(&origin, "fix"), sent);
    assert_eq!(config(dest.path(), "branch.fix.merge").as_deref(), Some("refs/heads/fix"));
}

#[test]
fn a_push_default_of_the_users_own_is_followed() {
    let (origin, dest, _) = follows_another_name();
    git_in(dest.path(), &["config", "push.default", "upstream"]);
    GitoxideAdapter::new(dest.path().to_str().expect("utf-8")).push().expect("push");
    assert_eq!(tip(&origin, &origin.head_branch()), head_at(dest.path()).to_string());
}

// ── Stopping a fetch, pull or push ────────────────────────────────────────

const STALL: &str = "sleep 30";
/// Far under the stall, far over what stopping takes.
const SOON: std::time::Duration = std::time::Duration::from_secs(15);

/// A clone whose server never answers a fetch, one commit behind and one ahead.
fn stalled() -> (TestRepo, tempfile::TempDir) {
    let (origin, dest) = origin_and_clone();
    origin.commit("second", &[("a.txt", "two\n")], 1);
    git_in(dest.path(), &["config", "remote.origin.uploadpack", &format!("{STALL}; git-upload-pack")]);
    commit_file(dest.path(), "b.txt", "b\n", "mine");
    (origin, dest)
}

/// Run `work`, ask for it to be cancelled until it ends, and return its error.
fn cancelled<T: Send>(dir: &std::path::Path, work: impl Fn(&GitoxideAdapter) -> Result<T, DomainError> + Sync) -> String {
    let adapter = GitoxideAdapter::new(dir.to_str().expect("utf-8"));
    let started = std::time::Instant::now();
    let result = std::thread::scope(|scope| {
        let run = scope.spawn(|| work(&adapter).map(|_| ()));
        while !run.is_finished() {
            std::thread::sleep(std::time::Duration::from_millis(300));
            adapter.cancel_remote();
        }
        run.join().expect("no panic")
    });
    assert!(started.elapsed() < SOON, "took {:?}", started.elapsed());
    message_of(result)
}

fn refs_of(dir: &std::path::Path) -> String {
    let output = fixture_git(dir, &["for-each-ref"]).output().expect("refs");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn a_stalled_fetch_and_pull_can_be_cancelled_and_change_nothing() {
    let (_origin, dest) = stalled();
    let before = refs_of(dest.path());
    assert_eq!(cancelled(dest.path(), |adapter| adapter.fetch(false, None)), "Fetch cancelled.");
    assert_eq!(cancelled(dest.path(), |adapter| adapter.pull(PullMode::Merge)), "Pull cancelled. Nothing was changed.");
    assert_eq!(refs_of(dest.path()), before);
}

#[test]
fn every_push_can_be_cancelled() {
    let (origin, dest) = origin_and_clone();
    commit_file(dest.path(), "b.txt", "b\n", "mine");
    write_in(&dest.path().to_string_lossy(), ".git/hooks/pre-push", &format!("#!/bin/sh\n{STALL}\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dest.path().join(".git/hooks/pre-push"), std::fs::Permissions::from_mode(0o755)).expect("make it run");
    }
    let upstream = format!("origin/{}", origin.head_branch());
    let before = refs_of(origin.workdir());
    let said = "Push cancelled. If it had already reached the server, the next fetch shows it.";
    assert_eq!(cancelled(dest.path(), |adapter| adapter.push()), said);
    assert_eq!(cancelled(dest.path(), |adapter| adapter.publish("origin")), said);
    assert_eq!(cancelled(dest.path(), |adapter| adapter.push_to_upstream(&upstream)), said);
    assert_eq!(cancelled(dest.path(), |adapter| adapter.force_push(&upstream)), said);
    assert_eq!(refs_of(origin.workdir()), before);
}

#[test]
fn a_fetch_nobody_watches_gives_up_after_its_limit() {
    let (_origin, dest) = stalled();
    let started = std::time::Instant::now();
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8"));
    let said = message_of(adapter.fetch(false, Some(std::time::Duration::from_secs(1))).map(|_| ()));
    assert_eq!(said, "Fetch stopped: the server did not finish in 1 s.");
    assert!(started.elapsed() < SOON);
}

#[test]
fn a_cancel_with_nothing_running_does_not_stop_the_next_one() {
    let (_origin, dest) = origin_and_clone();
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8"));
    adapter.cancel_remote();
    adapter.fetch(false, None).expect("fetch");
}

#[test]
fn a_pull_says_why_there_is_nothing_to_pull() {
    let (origin, dest) = origin_and_clone();
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8"));
    let main = origin.head_branch();
    git_in(dest.path(), &["switch", "-q", "-c", "loose"]);
    assert_eq!(message_of(adapter.pull(PullMode::Merge)), "loose does not follow a remote branch, so there is nothing to pull.");

    git_in(origin.workdir(), &["branch", "gone"]);
    git_in(dest.path(), &["fetch", "-q"]);
    git_in(dest.path(), &["switch", "-q", "gone"]);
    git_in(origin.workdir(), &["branch", "-D", "gone"]);
    for mode in [PullMode::Merge, PullMode::Rebase, PullMode::FastForwardOnly] {
        assert_eq!(message_of(adapter.pull(mode)), "origin no longer has the branch gone follows, so there is nothing to pull.");
    }
    git_in(dest.path(), &["switch", "-q", &main]);
    adapter.pull(PullMode::FastForwardOnly).expect("up to date");
}

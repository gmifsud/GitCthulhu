use super::command::{BLANK_COMMIT_MESSAGE, INVALID_PATH, NO_PATHS};
use super::*;
use core_domain::NewWorktree;

mod blame;
mod branch_sync;
mod branch_deletion;
mod bisect;
mod cleanup;
mod commit_span;
mod file_history;
mod gitflow;
mod lfs;
mod glance;
mod hunks;
mod incoming;
mod lines;
pub(crate) mod links;
mod every_operation;
mod operations;
mod outgoing;
mod push_refusal;
mod reflog;
mod refs;
mod repository_config;
mod tidy;
#[cfg(windows)]
mod packs;

#[test]
fn test_open_local_repo_and_get_head() {
    let temp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    // Initialize a bare repository using gitoxide
    let _repo = gix::init_bare(temp_dir.path()).expect("Failed to initialize gitoxide repository");

    let adapter = GitoxideAdapter::new(temp_dir.path().to_str().unwrap());

    // 1. Open the repository
    let opened_repo = adapter.open_repo().expect("Adapter failed to open repo");

    // 2. Try to get HEAD commit hash (will be un-born in a fresh repo, but should not panic)
    let head_result = opened_repo.head();

    assert!(
        head_result.is_ok(),
        "Should successfully read HEAD reference"
    );
}

#[test]
fn discover_opens_a_repository() {
    let repo = TestRepo::new();
    assert!(GitoxideAdapter::discover(repo.workdir().to_str().expect("utf-8 temp path")).is_ok());
}
/// A repository that names its objects by SHA-256, with `a.txt` committed, made by git itself.
fn sha256_repo() -> (tempfile::TempDir, GitoxideAdapter) {
    let dir = tempfile::tempdir().expect("create temp dir");
    git_in(dir.path(), &["init", "-q", "--object-format=sha256"]);
    git_in(dir.path(), &["config", "core.autocrlf", "false"]);
    std::fs::write(dir.path().join("a.txt"), "one\n").expect("write file");
    git_in(dir.path(), &["add", "a.txt"]);
    let adapter = GitoxideAdapter::discover(dir.path().to_str().expect("utf-8 temp path")).expect("it opens");
    (dir, adapter)
}

#[test]
fn a_sha256_repository_opens_and_reads() {
    let (dir, adapter) = sha256_repo();
    git_in(dir.path(), &["-c", "commit.gpgsign=false", "commit", "-qm", "first"]);
    std::fs::write(dir.path().join("a.txt"), "two\n").expect("write file");
    std::fs::write(dir.path().join("new.txt"), "new\n").expect("write file");

    let status = adapter.status().expect("status");
    assert_eq!((status.unstaged_files, status.untracked_files), (vec!["a.txt".to_string()], vec!["new.txt".to_string()]));
    assert!(status.staged_files.is_empty(), "{:?}", status.staged_files);
    let commits = adapter.log(None).expect("log");
    assert_eq!(commits.len(), 1);
    let id = &commits[0].id;
    assert_eq!(id.len(), 64, "{id}");
    // The whole id is a name to ask git for.
    assert_eq!(adapter.commit_message(id).expect("message"), "first");
    assert_eq!(adapter.commit_patch(id).expect("patch").len(), 1);
}

/// The empty tree has another id in such a repository.
#[test]
fn an_unborn_sha256_branch_counts_its_staged_lines() {
    let (_dir, adapter) = sha256_repo();
    assert_eq!(adapter.status().expect("status").staged_files, ["a.txt"]);
    assert_eq!(adapter.line_counts(&[]).expect("line counts").staged.get("a.txt"), Some(&Some((1, 0))));
}

#[test]
fn a_configuration_fault_keeps_its_reason() {
    let repo = TestRepo::new();
    std::fs::write(repo.repo.git_dir().join("config"), "[core\n").expect("write repo config");
    let error = GitoxideAdapter::discover(repo.workdir().to_str().expect("utf-8 temp path")).err();
    let Some(DomainError::Unknown(message)) = error else { panic!("expected a message, got {error:?}") };
    assert!(message.contains("line 1"), "the cause is kept: {message}");
}
// ── Fixture ───────────────────────────────────────────────────────────────
//
// Repositories are built with gix itself (no `git` binary), with fixed
// signatures and timestamps, so results are identical on every machine.

use gix::objs::tree::{Entry, EntryKind};
use gix::refs::transaction::{Change, LogChange, PreviousValue, RefEdit, RefLog};
use gix::refs::Target;

const BASE_TIME: i64 = 1_700_000_000;

struct TestRepo {
    _dir: tempfile::TempDir,
    repo: gix::Repository,
}

impl TestRepo {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("create temp dir");
        let repo = gix::init(dir.path()).expect("init repository");
        // Pin line endings, identity, and signing so a global git config can't change results.
        let config = repo.git_dir().join("config");
        let mut contents = std::fs::read_to_string(&config).expect("read repo config");
        contents.push_str(
            "[core]\n\tautocrlf = false\n\
                 [user]\n\tname = Test Author\n\temail = author@example.com\n\
                 [commit]\n\tgpgsign = false\n",
        );
        std::fs::write(&config, contents).expect("write repo config");
        // The first branch too: `init.defaultBranch` is `master` on some machines, GitHub's among them.
        std::fs::write(repo.git_dir().join("HEAD"), "ref: refs/heads/main\n").expect("write HEAD");
        let repo = gix::open(dir.path()).expect("reopen with pinned config");
        Self { _dir: dir, repo }
    }

    fn workdir(&self) -> &std::path::Path {
        self.repo.workdir().expect("non-bare repository")
    }

    fn adapter(&self) -> GitoxideAdapter {
        GitoxideAdapter::new(self.workdir().to_str().expect("utf-8 temp path"))
    }

    /// Short name of the branch HEAD points at (`main` at first).
    fn head_branch(&self) -> String {
        self.repo
            .head_name()
            .unwrap()
            .expect("HEAD is a branch")
            .shorten()
            .to_string()
    }

    fn write_tree(&self, files: &[(&str, &str)]) -> gix::ObjectId {
        let mut entries: Vec<Entry> = files
            .iter()
            .map(|(name, content)| Entry {
                mode: EntryKind::Blob.into(),
                filename: (*name).into(),
                oid: self.repo.write_blob(content).expect("write blob").detach(),
            })
            .collect();
        entries.sort_by(|a, b| a.filename.cmp(&b.filename));
        self.repo
            .write_object(gix::objs::Tree { entries })
            .expect("write tree")
            .detach()
    }

    /// Commit `files` as the full tree on top of HEAD, at `BASE_TIME + offset` seconds.
    fn commit(&self, message: &str, files: &[(&str, &str)], offset: i64) -> gix::ObjectId {
        let tree = self.write_tree(files);
        let signature = gix::actor::Signature {
            name: "Test Author".into(),
            email: "author@example.com".into(),
            time: gix::date::Time::new(BASE_TIME + offset, 0),
        };
        let parents: Vec<gix::ObjectId> = self
            .repo
            .head_id()
            .ok()
            .map(|id| id.detach())
            .into_iter()
            .collect();
        self.repo
            .commit_as(
                signature.to_ref(&mut Default::default()),
                signature.to_ref(&mut Default::default()),
                "HEAD",
                message,
                tree,
                parents,
            )
            .expect("commit")
            .detach()
    }

    /// Make the index and worktree hold exactly `files`, without touching HEAD.
    fn stage_and_write(&self, files: &[(&str, &str)]) {
        let tree = self.write_tree(files);
        let mut index = self.repo.index_from_tree(&tree).expect("index from tree");
        index.write(Default::default(), Default::default()).expect("write index");
        for (name, content) in files {
            self.write_file(name, content);
        }
    }

    fn write_file(&self, name: &str, content: &str) {
        std::fs::write(self.workdir().join(name), content).expect("write worktree file");
    }

    /// Commit `files` onto `reference` (not HEAD) with an explicit parent.
    fn commit_to(
        &self,
        reference: &str,
        message: &str,
        files: &[(&str, &str)],
        parent: gix::ObjectId,
        offset: i64,
    ) -> gix::ObjectId {
        let tree = self.write_tree(files);
        let signature = gix::actor::Signature {
            name: "Test Author".into(),
            email: "author@example.com".into(),
            time: gix::date::Time::new(BASE_TIME + offset, 0),
        };
        self.repo
            .commit_as(
                signature.to_ref(&mut Default::default()),
                signature.to_ref(&mut Default::default()),
                reference,
                message,
                tree,
                [parent],
            )
            .expect("commit to reference")
            .detach()
    }

    /// The commit HEAD points at, read fresh from disk (git may have added one).
    fn head_commit(&self) -> gix::ObjectId {
        gix::open(self.workdir())
            .expect("reopen")
            .head_id()
            .expect("born HEAD")
            .detach()
    }

    /// The branch HEAD points at, read fresh from disk (git may have changed it).
    fn current_branch(&self) -> String {
        gix::open(self.workdir())
            .expect("reopen")
            .head_name()
            .unwrap()
            .expect("on a branch")
            .shorten()
            .to_string()
    }

    fn read_file(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.workdir().join(name)).ok()
    }

    /// A repository on its default branch with `a.txt`, plus a `feature` branch that
    /// changes `a.txt` and adds `b.txt`; the worktree is a clean checkout of HEAD.
    fn with_feature_branch() -> Self {
        let fixture = Self::new();
        let files = [("a.txt", "a on main\n")];
        let base = fixture.commit("initial", &files, 0);
        fixture.stage_and_write(&files);
        fixture.commit_to(
            "refs/heads/feature",
            "feature work",
            &[("a.txt", "a on feature\n"), ("b.txt", "b\n")],
            base,
            3600,
        );
        fixture
    }

    fn reference(&self, name: &str, target: gix::ObjectId) {
        self.repo
            .reference(name, target, PreviousValue::Any, "test")
            .expect("create reference");
    }

    fn symbolic_reference(&self, name: &str, target: &str) {
        self.repo
            .edit_reference(RefEdit {
                change: Change::Update {
                    log: LogChange::default(),
                    expected: PreviousValue::Any,
                    new: Target::Symbolic(target.try_into().expect("valid ref name")),
                },
                name: name.try_into().expect("valid ref name"),
                deref: false,
            })
            .expect("create symbolic reference");
    }

    fn delete_reference(&self, name: &str) {
        self.repo
            .edit_reference(RefEdit {
                change: Change::Delete {
                    expected: PreviousValue::Any,
                    log: RefLog::AndReference,
                },
                name: name.try_into().expect("valid ref name"),
                deref: false,
            })
            .expect("delete reference");
    }
}

// ── log ───────────────────────────────────────────────────────────────────

#[test]
fn log_of_unborn_repository_is_empty() {
    let fixture = TestRepo::new();
    assert_eq!(fixture.adapter().log(None), Ok(vec![]));
}

#[test]
fn log_lists_commits_newest_first_with_parents() {
    let fixture = TestRepo::new();
    let first = fixture.commit("first commit", &[("a.txt", "one\n")], 0);
    let second = fixture.commit("second commit\n\nWith a body.", &[("a.txt", "two\n")], 60);

    let log = fixture.adapter().log(None).expect("log");

    assert_eq!(log.len(), 2);
    assert_eq!(log[0].id, second.to_string());
    assert_eq!(log[0].message, "second commit");
    assert_eq!(log[0].author, "Test Author");
    assert_eq!(log[0].timestamp, BASE_TIME + 60);
    assert_eq!(log[0].parent_ids, vec![first.to_string()]);
    assert_eq!(log[1].id, first.to_string());
    assert!(log[1].parent_ids.is_empty());
}

#[test]
fn log_respects_max_count() {
    let fixture = TestRepo::new();
    for n in 0..3 {
        fixture.commit(
            &format!("commit {n}"),
            &[("a.txt", &format!("{n}\n"))],
            n * 60,
        );
    }

    let log = fixture.adapter().log(Some(2)).expect("log");

    assert_eq!(log.len(), 2);
    assert_eq!(log[0].message, "commit 2");
}

#[test]
fn log_includes_every_local_branch_once() {
    let fixture = TestRepo::new();
    let base = fixture.commit("base", &[("a.txt", "a\n")], 0);
    fixture.commit_to(
        "refs/heads/feature",
        "feature work",
        &[("b.txt", "b\n")],
        base,
        60,
    );

    let log = fixture.adapter().log(None).expect("log");
    let messages: Vec<_> = log.iter().map(|commit| commit.message.as_str()).collect();

    assert_eq!(messages, vec!["feature work", "base"]);
}

#[test]
fn log_keeps_the_newest_commits_across_local_branches() {
    let fixture = TestRepo::new();
    let base = fixture.commit("base", &[("a.txt", "a\n")], 0);
    fixture.commit("main tip", &[("a.txt", "main\n")], 60);
    fixture.commit_to(
        "refs/heads/feature",
        "newest feature",
        &[("b.txt", "b\n")],
        base,
        120,
    );

    let log = fixture.adapter().log(Some(1)).expect("log");

    assert_eq!(log.len(), 1);
    assert_eq!(log[0].message, "newest feature");
}

#[test]
fn log_cursor_continues_past_the_loaded_commits_in_pages_and_then_ends() {
    let fixture = TestRepo::new();
    for n in 0..7 {
        fixture.commit(&format!("commit {n}"), &[("a.txt", &format!("{n}\n"))], n * 60);
    }
    let adapter = fixture.adapter();
    let first_page = adapter.log(Some(2)).expect("first page");
    let loaded: Vec<String> = first_page.iter().map(|commit| commit.id.clone()).collect();
    let messages = |page: &[Commit]| page.iter().map(|commit| commit.message.clone()).collect::<Vec<_>>();

    let mut cursor = adapter.log_cursor(loaded).expect("cursor");
    assert_eq!(messages(&cursor.next_page(3).expect("page")), ["commit 4", "commit 3", "commit 2"]);
    // Short: the start of history. Later pages are empty and ask git for nothing.
    assert_eq!(messages(&cursor.next_page(3).expect("last page")), ["commit 1", "commit 0"]);
    assert_eq!(cursor.next_page(3), Ok(vec![]));
}

#[test]
fn log_cursor_of_an_unborn_repository_is_empty() {
    let fixture = TestRepo::new();
    let mut cursor = fixture.adapter().log_cursor(vec![]).expect("cursor");
    assert_eq!(cursor.next_page(5), Ok(vec![]));
}

#[test]
fn log_cursor_walks_every_local_branch_like_log_does() {
    let fixture = TestRepo::new();
    let base = fixture.commit("base", &[("a.txt", "a\n")], 0);
    fixture.commit("main tip", &[("a.txt", "main\n")], 60);
    fixture.commit_to("refs/heads/feature", "newest feature", &[("b.txt", "b\n")], base, 120);
    let adapter = fixture.adapter();

    let mut cursor = adapter.log_cursor(vec![]).expect("cursor");
    let page = cursor.next_page(10).expect("page");

    assert_eq!(page, adapter.log(None).expect("log"));
}

/// What streaming the first 5,000 commits costs git, chunk by chunk, re-reading from the top
/// (how it was) against one walk continued (how it is), on a real repository:
///
/// ```text
/// GITCTHULHU_BIG_REPO=D:/Repos/Backend cargo test --release -p git_adapter stream_timing -- --ignored --nocapture
/// ```
#[test]
#[ignore = "a timing report on a real repository named by GITCTHULHU_BIG_REPO"]
fn stream_timing_re_read_from_the_top_versus_one_walk() {
    use std::time::{Duration, Instant};
    const FIRST: usize = 100;
    const CHUNK: usize = 300;
    const CAP: usize = 5_000;
    let Some(path) = std::env::var_os("GITCTHULHU_BIG_REPO") else {
        eprintln!("GITCTHULHU_BIG_REPO is not set; nothing measured");
        return;
    };
    let adapter = GitoxideAdapter::new(path.to_str().expect("utf-8 path"));
    let first = adapter.log(Some(FIRST)).expect("first page");

    let mut limit = FIRST;
    let mut re_read = Duration::ZERO;
    let mut chunks = 0;
    let mut worst = Duration::ZERO;
    while limit < CAP {
        limit += CHUNK;
        let started = Instant::now();
        let page = adapter.log(Some(limit)).expect("re-read");
        let cost = started.elapsed();
        re_read += cost;
        worst = worst.max(cost);
        chunks += 1;
        if page.len() < limit {
            break;
        }
    }

    let loaded: Vec<String> = first.iter().map(|commit| commit.id.clone()).collect();
    let started = Instant::now();
    let mut cursor = adapter.log_cursor(loaded).expect("cursor");
    let mut one_walk = Duration::ZERO;
    let mut worst_page = Duration::ZERO;
    for _ in 0..chunks {
        let started = Instant::now();
        let page = cursor.next_page(CHUNK).expect("page");
        let cost = started.elapsed();
        one_walk += cost;
        worst_page = worst_page.max(cost);
        if page.len() < CHUNK {
            break;
        }
    }
    let one_walk_total = started.elapsed();

    eprintln!("stream_timing: {chunks} chunks of {CHUNK} after a first page of {FIRST}");
    eprintln!(
        "  re-read from the top: {:.0} ms in all, worst chunk {:.0} ms",
        re_read.as_secs_f64() * 1_000.0,
        worst.as_secs_f64() * 1_000.0
    );
    eprintln!(
        "  one walk continued:   {:.0} ms in all ({:.0} ms with the walk's start), worst page {:.0} ms",
        one_walk.as_secs_f64() * 1_000.0,
        one_walk_total.as_secs_f64() * 1_000.0,
        worst_page.as_secs_f64() * 1_000.0
    );
}

#[test]
fn log_ignores_commits_that_are_only_on_a_remote() {
    let fixture = TestRepo::new();
    let base = fixture.commit("base", &[("a.txt", "a\n")], 0);
    fixture.commit_to(
        "refs/remotes/origin/topic",
        "remote only",
        &[("c.txt", "c\n")],
        base,
        120,
    );

    let log = fixture.adapter().log(None).expect("log");
    let messages: Vec<_> = log.iter().map(|commit| commit.message.as_str()).collect();

    assert_eq!(messages, vec!["base"]);
}

#[test]
fn log_includes_a_detached_head() {
    let fixture = TestRepo::new();
    let base = fixture.commit("base", &[("a.txt", "a\n")], 0);
    let loose = fixture.commit_to(
        "refs/heads/loose",
        "detached work",
        &[("a.txt", "d\n")],
        base,
        60,
    );
    fixture.reference("HEAD", loose);
    fixture.delete_reference("refs/heads/loose");

    let log = fixture.adapter().log(None).expect("log");
    let messages: Vec<_> = log.iter().map(|commit| commit.message.as_str()).collect();

    assert_eq!(messages, vec!["detached work", "base"]);
}

// ── branches ──────────────────────────────────────────────────────────────

#[test]
fn branches_lists_local_and_remote_and_marks_head() {
    let fixture = TestRepo::new();
    let tip = fixture.commit("initial", &[("a.txt", "a\n")], 0);
    fixture.reference("refs/heads/feature/x", tip);
    fixture.reference("refs/remotes/origin/main", tip);
    fixture.symbolic_reference("refs/remotes/origin/HEAD", "refs/remotes/origin/main");

    let branches = fixture.adapter().branches().expect("branches");

    let head = fixture.head_branch();
    let find = |name: &str| branches.iter().find(|b| b.name == name);
    let tip_id = tip.to_string();
    assert_eq!(
        find(&head),
        Some(&Branch {
            name: head.clone(),
            is_remote: false,
            is_head: true,
            tip: tip_id.clone(),
        ahead: 0,
        behind: 0,
        })
    );
    assert_eq!(
        find("feature/x"),
        Some(&Branch {
            name: "feature/x".to_string(),
            is_remote: false,
            is_head: false,
            tip: tip_id.clone(),
        ahead: 0,
        behind: 0,
        })
    );
    assert_eq!(
        find("origin/main"),
        Some(&Branch {
            name: "origin/main".to_string(),
            is_remote: true,
            is_head: false,
            tip: tip_id,
        ahead: 0,
        behind: 0,
        })
    );
    assert!(
        find("origin/HEAD").is_none(),
        "symbolic refs are not branches"
    );
    assert_eq!(branches.len(), 3);
}

// ── status ────────────────────────────────────────────────────────────────

#[test]
fn status_of_clean_checkout_is_empty() {
    let fixture = TestRepo::new();
    let files = [("a.txt", "a\n"), ("b.txt", "b\n")];
    fixture.commit("initial", &files, 0);
    fixture.stage_and_write(&files);

    let status = fixture.adapter().status().expect("status");

    assert!(status.staged_files.is_empty());
    assert!(status.unstaged_files.is_empty());
    assert!(status.untracked_files.is_empty());
    assert!(status.tracking.is_none());
    assert_eq!(
        status.head_commit_id.as_deref(),
        Some(fixture.head_commit().to_string().as_str())
    );
}

#[test]
fn status_reports_unstaged_and_untracked_files() {
    let fixture = TestRepo::new();
    let files = [("a.txt", "a\n"), ("b.txt", "b\n")];
    fixture.commit("initial", &files, 0);
    fixture.stage_and_write(&files);
    fixture.write_file("a.txt", "a changed\n");
    fixture.write_file("new.txt", "new\n");

    let status = fixture.adapter().status().expect("status");

    assert_eq!(status.staged_files, Vec::<String>::new());
    assert_eq!(status.unstaged_files, vec!["a.txt".to_string()]);
    assert_eq!(status.untracked_files, vec!["new.txt".to_string()]);
    use core_domain::{ChangeKind, FileDisposition};
    assert_eq!(status.kinds.of(FileDisposition::Unstaged, "a.txt"), ChangeKind::Modified);
    assert_eq!(status.kinds.of(FileDisposition::Untracked, "new.txt"), ChangeKind::Untracked);
}

#[test]
fn a_deleted_worktree_file_is_reported_as_deleted() {
    let fixture = TestRepo::new();
    let files = [("a.txt", "a\n"), ("b.txt", "b\n")];
    fixture.commit("initial", &files, 0);
    fixture.stage_and_write(&files);
    std::fs::remove_file(fixture.workdir().join("b.txt")).expect("remove");

    let status = fixture.adapter().status().expect("status");

    assert_eq!(status.unstaged_files, vec!["b.txt".to_string()]);
    assert_eq!(
        status.kinds.of(core_domain::FileDisposition::Unstaged, "b.txt"),
        core_domain::ChangeKind::Deleted
    );
}

#[test]
fn status_reports_staged_changes_against_head() {
    let fixture = TestRepo::new();
    fixture.commit("initial", &[("a.txt", "a\n"), ("gone.txt", "gone\n")], 0);
    // Index: a.txt modified, gone.txt removed, b.txt added — worktree matches the index.
    fixture.stage_and_write(&[("a.txt", "a staged\n"), ("b.txt", "b\n")]);

    let status = fixture.adapter().status().expect("status");

    assert_eq!(status.staged_files, vec!["a.txt", "b.txt", "gone.txt"]);
    assert_eq!(status.unstaged_files, Vec::<String>::new());
    assert_eq!(status.untracked_files, Vec::<String>::new());
    use core_domain::{ChangeKind, FileDisposition::Staged};
    assert_eq!(status.kinds.of(Staged, "a.txt"), ChangeKind::Modified);
    assert_eq!(status.kinds.of(Staged, "b.txt"), ChangeKind::Added);
    assert_eq!(status.kinds.of(Staged, "gone.txt"), ChangeKind::Deleted);
}

#[test]
fn status_of_unborn_repository_lists_untracked_files() {
    let fixture = TestRepo::new();
    fixture.write_file("b.txt", "b\n");
    fixture.write_file("a.txt", "a\n");

    let status = fixture.adapter().status().expect("status");

    assert_eq!(status.staged_files, Vec::<String>::new());
    assert_eq!(status.untracked_files, vec!["a.txt", "b.txt"]);
}

#[test]
fn status_of_unborn_repository_reports_staged_then_edited_files() {
    let fixture = TestRepo::new();
    fixture.stage_and_write(&[("a.txt", "a\n")]);
    fixture.write_file("a.txt", "a edited after staging\n");
    fixture.write_file("new.txt", "new\n");

    let status = fixture.adapter().status().expect("status");

    assert_eq!(status.staged_files, vec!["a.txt"]);
    assert_eq!(status.unstaged_files, vec!["a.txt"]);
    assert_eq!(status.untracked_files, vec!["new.txt"]);
}

// ── fetch ─────────────────────────────────────────────────────────────────
//
// `git fetch` against a local repository, so the test stays off the network.

fn remote_tip(repo_path: &std::path::Path, branch: &str) -> gix::ObjectId {
    gix::open(repo_path)
        .expect("open clone")
        .find_reference(format!("refs/remotes/origin/{branch}").as_str())
        .expect("remote-tracking ref")
        .id()
        .detach()
}

#[test]
fn fetch_brings_new_commits_from_a_local_remote() {
    let origin = TestRepo::new();
    let first = origin.commit("first", &[("a.txt", "one\n")], 0);
    let branch = origin.head_branch();
    let dest = tempfile::tempdir().expect("clone dir");
    let cloned = fixture_git(
        std::env::temp_dir().as_path(),
        &[
            "clone",
            origin.workdir().to_str().expect("utf-8 origin"),
            dest.path().to_str().expect("utf-8 clone"),
        ],
    )
    .status()
    .expect("run git clone");
    assert!(cloned.success(), "git clone failed");
    assert_eq!(remote_tip(dest.path(), &branch), first);

    let second = origin.commit("second", &[("a.txt", "two\n")], 60);
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    assert!(adapter.fetch(false, None).expect("fetch"), "a fetch that moved a ref reports a change");

    assert_eq!(remote_tip(dest.path(), &branch), second);
    assert!(!adapter.fetch(false, None).expect("fetch again"), "nothing new is no change");
}

#[test]
fn fetch_prunes_a_deleted_remote_branch_only_when_asked() {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    git_in(origin.workdir(), &["branch", "gone"]);
    let dest = cloned_from(&origin);
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    let has_gone = || {
        gix::open(dest.path())
            .expect("open clone")
            .try_find_reference("refs/remotes/origin/gone")
            .expect("lookup")
            .is_some()
    };
    assert!(has_gone(), "the clone tracks the branch");
    git_in(origin.workdir(), &["branch", "-D", "gone"]);

    assert!(!adapter.fetch(false, None).expect("plain fetch"), "a plain fetch prunes nothing and fetches nothing");
    assert!(has_gone(), "without --prune the stale remote branch stays");

    assert!(adapter.fetch(true, None).expect("fetch --prune"), "a pruned ref is a change");
    assert!(!has_gone(), "--prune drops it");
}

#[test]
fn fetch_of_a_missing_remote_reports_git_message() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("a.txt", "one\n")], 0);
    let missing = fixture.workdir().join("missing-remote");
    let added = fixture_git(
        fixture.workdir(),
        &["remote", "add", "origin", missing.to_str().expect("utf-8 missing path")],
    )
    .status()
    .expect("git remote add");
    assert!(added.success(), "git remote add failed");

    let error = fixture.adapter().fetch(false, None).expect_err("missing remote");

    match error {
        DomainError::Unknown(message) => {
            assert!(
                message.contains("does not appear to be a git repository"),
                "{message}"
            );
        }
        other => panic!("expected git's message, got {other:?}"),
    }
}

/// The values a command sets for `name`, if any.
fn env_of(command: &std::process::Command, name: &str) -> Option<String> {
    command
        .get_envs()
        .find(|(key, _)| *key == name)
        .and_then(|(_, value)| value.map(|value| value.to_string_lossy().to_string()))
}

#[test]
fn git_under_test_reads_no_global_or_system_config() {
    let fixture = TestRepo::new();
    let dir = fixture.workdir();
    let null_device = if cfg!(windows) { "NUL" } else { "/dev/null" };
    for command in [
        super::command::git_program(dir.to_str().expect("utf-8 path"), &["status"]),
        fixture_git(dir, &["status"]),
    ] {
        assert_eq!(env_of(&command, "GIT_CONFIG_GLOBAL").as_deref(), Some(null_device));
        assert_eq!(env_of(&command, "GIT_CONFIG_NOSYSTEM").as_deref(), Some("1"));
    }
    let global = run_git_stdout(dir.to_str().expect("utf-8 path"), &["config", "--global", "--list"]);
    assert_eq!(global.unwrap_or_default(), "", "git sees no global config");
}

/// A git command for fixture set-up in `dir`, with a fixed identity.
fn fixture_git(dir: &std::path::Path, args: &[&str]) -> std::process::Command {
    let mut command = std::process::Command::new("git");
    command
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_AUTHOR_NAME", "Test Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_COMMITTER_NAME", "Test Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.com")
        .stdin(std::process::Stdio::null());
    super::command::isolate_from_user_config(&mut command);
    command
}

fn git_in(dir: &std::path::Path, args: &[&str]) {
    let status = fixture_git(dir, args).status().expect("run git");
    assert!(status.success(), "git {args:?} failed");
}

#[test]
fn push_sends_a_new_commit_to_the_upstream() {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    let before = origin.head_commit();
    // A non-bare checkout refuses a push onto the branch it has checked out.
    git_in(
        origin.workdir(),
        &["config", "receive.denyCurrentBranch", "ignore"],
    );
    let dest = cloned_from(&origin);
    std::fs::write(dest.path().join("a.txt"), "two\n").expect("edit clone");
    git_in(dest.path(), &["-c", "commit.gpgsign=false", "add", "a.txt"]);
    git_in(
        dest.path(),
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "from the clone",
        ],
    );

    GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"))
        .push()
        .expect("push");

    assert_ne!(origin.head_commit(), before);
    let pushed = gix::open(dest.path())
        .expect("open clone")
        .head_id()
        .expect("clone head")
        .detach();
    assert_eq!(origin.head_commit(), pushed);
}

#[test]
fn push_without_an_upstream_reports_git_message() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("a.txt", "one\n")], 0);
    let elsewhere = tempfile::tempdir().expect("bare remote");
    git_in(elsewhere.path(), &["init", "--bare"]);
    git_in(
        fixture.workdir(),
        &[
            "remote",
            "add",
            "origin",
            elsewhere.path().to_str().expect("utf-8 remote"),
        ],
    );

    let error = fixture.adapter().push().expect_err("no upstream");

    match error {
        DomainError::Unknown(message) => {
            assert!(
                message.to_ascii_lowercase().contains("no upstream"),
                "{message}"
            );
        }
        other => panic!("expected git's message, got {other:?}"),
    }
}

fn cloned_from(origin: &TestRepo) -> tempfile::TempDir {
    let dest = tempfile::tempdir().expect("clone dir");
    git_in(
        std::env::temp_dir().as_path(),
        &[
            "clone",
            origin.workdir().to_str().expect("utf-8 origin"),
            dest.path().to_str().expect("utf-8 clone"),
        ],
    );
    pin_local_config(dest.path());
    dest
}

/// Pin line endings, identity and signing in a clone, as `TestRepo::new` does, so the adapter's
/// own commands there need nothing from a global config.
fn pin_local_config(dir: &std::path::Path) {
    for (key, value) in [
        ("core.autocrlf", "false"),
        ("user.name", "Test Author"),
        ("user.email", "author@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        git_in(dir, &["config", key, value]);
    }
}

fn commit_file(dir: &std::path::Path, name: &str, content: &str, message: &str) {
    std::fs::write(dir.join(name), content).expect("write file");
    git_in(dir, &["-c", "commit.gpgsign=false", "add", name]);
    git_in(
        dir,
        &["-c", "commit.gpgsign=false", "commit", "-m", message],
    );
}

fn head_at(dir: &std::path::Path) -> gix::ObjectId {
    gix::open(dir)
        .expect("open repository")
        .head_id()
        .expect("born HEAD")
        .detach()
}

#[test]
fn pull_fast_forwards_and_updates_the_worktree() {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    let dest = cloned_from(&origin);
    // A configured rebase must not change a fast-forward into something else.
    git_in(dest.path(), &["config", "pull.rebase", "true"]);
    origin.commit("second", &[("a.txt", "two\n")], 60);

    GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"))
        .pull(PullMode::FastForwardOnly)
        .expect("pull");

    assert_eq!(head_at(dest.path()), origin.head_commit());
    let worktree = std::fs::read_to_string(dest.path().join("a.txt"))
        .expect("read worktree")
        .replace("\r\n", "\n");
    assert_eq!(worktree, "two\n");
}

#[test]
fn pull_of_diverged_history_does_not_start_a_merge() {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    let dest = cloned_from(&origin);
    git_in(dest.path(), &["config", "pull.rebase", "true"]);
    origin.commit("from origin", &[("a.txt", "origin\n")], 60);
    commit_file(dest.path(), "a.txt", "clone\n", "from the clone");
    let before = head_at(dest.path());

    let error = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"))
        .pull(PullMode::FastForwardOnly)
        .expect_err("diverged");

    match error {
        DomainError::Unknown(message) => {
            assert!(
                message.to_ascii_lowercase().contains("fast-forward"),
                "{message}"
            );
        }
        other => panic!("expected git's message, got {other:?}"),
    }
    assert_eq!(head_at(dest.path()), before);
    let git_dir = dest.path().join(".git");
    assert!(!git_dir.join("MERGE_HEAD").exists());
    assert!(!git_dir.join("rebase-merge").exists());
    assert!(!git_dir.join("rebase-apply").exists());
}

/// A clone whose branch and its upstream have each gained a commit, touching different files.
fn diverged_clone() -> (TestRepo, tempfile::TempDir, gix::ObjectId) {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    let dest = cloned_from(&origin);
    let theirs = origin.commit("from origin", &[("b.txt", "origin\n")], 60);
    commit_file(dest.path(), "c.txt", "clone\n", "from the clone");
    (origin, dest, theirs)
}

fn parents_of(dir: &std::path::Path, id: gix::ObjectId) -> Vec<gix::ObjectId> {
    let repo = gix::open(dir).expect("open repository");
    let commit = repo.find_object(id).expect("commit").try_into_commit().expect("a commit");
    commit.parent_ids().map(|parent| parent.detach()).collect()
}

#[test]
fn pull_in_merge_mode_records_a_merge_commit_whatever_pull_ff_says() {
    let (_origin, dest, theirs) = diverged_clone();
    git_in(dest.path(), &["config", "pull.ff", "only"]);
    git_in(dest.path(), &["config", "pull.rebase", "true"]);
    let ours = head_at(dest.path());

    GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"))
        .pull(PullMode::Merge)
        .expect("merge pull");

    let head = head_at(dest.path());
    assert_eq!(parents_of(dest.path(), head), vec![ours, theirs], "a merge of the upstream into the branch");
    assert!(dest.path().join("b.txt").exists() && dest.path().join("c.txt").exists());
}

#[test]
fn pull_in_rebase_mode_replays_the_branch_onto_the_upstream_whatever_pull_rebase_says() {
    let (_origin, dest, theirs) = diverged_clone();
    git_in(dest.path(), &["config", "pull.rebase", "false"]);

    GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"))
        .pull(PullMode::Rebase)
        .expect("rebase pull");

    let head = head_at(dest.path());
    assert_eq!(parents_of(dest.path(), head), vec![theirs], "the clone's commit now sits on the upstream's");
    assert!(dest.path().join("b.txt").exists() && dest.path().join("c.txt").exists());
}

#[test]
fn status_reports_ahead_and_behind_the_upstream() {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    let branch = origin.head_branch();
    let dest = cloned_from(&origin);
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));

    let tracking = adapter
        .status()
        .expect("status")
        .tracking
        .expect("upstream");
    assert_eq!(tracking.upstream, format!("origin/{branch}"));
    assert_eq!((tracking.ahead, tracking.behind), (0, 0));

    origin.commit("second", &[("b.txt", "b\n")], 60);
    adapter.fetch(false, None).expect("fetch");
    let tracking = adapter
        .status()
        .expect("status")
        .tracking
        .expect("upstream");
    assert_eq!((tracking.ahead, tracking.behind), (0, 1));

    commit_file(dest.path(), "c.txt", "c\n", "local");
    let tracking = adapter
        .status()
        .expect("status")
        .tracking
        .expect("upstream");
    assert_eq!((tracking.ahead, tracking.behind), (1, 1));
}

#[test]
fn status_without_tracking_is_the_same_status_with_no_upstream_read() {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    let dest = cloned_from(&origin);
    std::fs::write(dest.path().join("a.txt"), "edited\n").expect("edit");
    std::fs::write(dest.path().join("new.txt"), "new\n").expect("untracked");
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));

    let full = adapter.status().expect("status");
    let light = adapter.status_without_tracking().expect("status without tracking");

    assert!(full.tracking.is_some(), "the clone has an upstream");
    assert_eq!(light.tracking, None);
    assert_eq!(light, core_domain::RepoStatus { tracking: None, ..full });
}

/// The upstream is still named in the configuration, but fetch pruned its branch.
#[test]
fn status_with_an_upstream_that_is_gone_has_no_tracking() {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "a")], 0);
    let clone = cloned_from(&origin);
    git_in(clone.path(), &["update-ref", "-d", &format!("refs/remotes/origin/{}", origin.head_branch())]);
    let adapter = GitoxideAdapter::new(clone.path().to_str().expect("utf-8"));
    assert_eq!(adapter.status().expect("status").tracking, None);
}

#[test]
fn status_without_an_upstream_has_no_tracking() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("a.txt", "one\n")], 0);
    assert_eq!(fixture.adapter().status().expect("status").tracking, None);
}

// ── checkout_branch ───────────────────────────────────────────────────────
//
// These run the real `git switch`, so they need git on PATH.

#[test]
fn checkout_switches_branch_and_updates_the_worktree() {
    let fixture = TestRepo::with_feature_branch();
    let adapter = fixture.adapter();

    adapter.checkout_branch("feature").expect("checkout");

    assert_eq!(fixture.current_branch(), "feature");
    assert_eq!(
        fixture.read_file("a.txt").as_deref(),
        Some("a on feature\n")
    );
    assert_eq!(fixture.read_file("b.txt").as_deref(), Some("b\n"));
    let status = adapter.status().expect("status");
    assert!(status.staged_files.is_empty());
    assert!(status.unstaged_files.is_empty());
    assert!(status.untracked_files.is_empty());
    assert!(status.tracking.is_none());
    assert!(status.head_commit_id.is_some());
}

#[test]
fn checkout_refuses_to_overwrite_local_changes() {
    let fixture = TestRepo::with_feature_branch();
    let main = fixture.head_branch();
    fixture.write_file("a.txt", "uncommitted edit\n");

    let result = fixture.adapter().checkout_branch("feature");

    assert!(
        matches!(result, Err(DomainError::Unknown(ref message)) if !message.is_empty()),
        "{result:?}"
    );
    assert_eq!(fixture.current_branch(), main);
    assert_eq!(
        fixture.read_file("a.txt").as_deref(),
        Some("uncommitted edit\n")
    );
}

#[test]
fn checkout_of_unknown_branch_fails() {
    let fixture = TestRepo::with_feature_branch();
    assert!(fixture.adapter().checkout_branch("no-such-branch").is_err());
}

#[test]
fn checkout_rejects_names_that_look_like_options() {
    let fixture = TestRepo::with_feature_branch();
    let main = fixture.head_branch();

    for name in ["", "-f", "--orphan=x"] {
        assert!(
            fixture.adapter().checkout_branch(name).is_err(),
            "{name:?} should be rejected"
        );
    }
    assert_eq!(fixture.current_branch(), main);
}

#[test]
fn checkout_never_creates_a_branch_from_a_remote() {
    let fixture = TestRepo::with_feature_branch();
    let tip = fixture.repo.head_id().unwrap().detach();
    fixture.reference("refs/remotes/origin/topic", tip);

    assert!(fixture.adapter().checkout_branch("topic").is_err());
    let reopened = gix::open(fixture.workdir()).expect("reopen");
    assert!(reopened
        .try_find_reference("refs/heads/topic")
        .unwrap()
        .is_none());
}

#[test]
fn directory_that_is_not_a_repository_is_reported_as_not_found() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let adapter = GitoxideAdapter::new(dir.path().to_str().expect("utf-8 temp path"));

    assert_eq!(adapter.status(), Err(DomainError::RepositoryNotFound));
    assert_eq!(
        GitoxideAdapter::discover(dir.path().to_str().expect("utf-8 temp path")).err(),
        Some(DomainError::RepositoryNotFound)
    );
    assert_eq!(adapter.log(None), Err(DomainError::RepositoryNotFound));
    assert_eq!(adapter.branches(), Err(DomainError::RepositoryNotFound));
    assert_eq!(
        adapter.stage_paths(&[]),
        Err(DomainError::RepositoryNotFound)
    );
    assert_eq!(
        adapter.stage_paths(&["a.txt".to_string()]),
        Err(DomainError::RepositoryNotFound)
    );
    assert_eq!(
        adapter.commit("hello"),
        Err(DomainError::RepositoryNotFound)
    );
    assert_eq!(adapter.fetch(false, None), Err(DomainError::RepositoryNotFound));
    assert_eq!(adapter.push(), Err(DomainError::RepositoryNotFound));
    assert_eq!(adapter.pull(PullMode::FastForwardOnly), Err(DomainError::RepositoryNotFound));
}

// ── stage, unstage, commit ─────────────────────────────────────────
//
// These run real `git add`, `git restore`, and `git commit`, so they need git on PATH.

#[test]
fn stage_unstage_and_commit_a_modification_and_an_untracked_file() {
    let fixture = TestRepo::new();
    fixture.commit("initial", &[("a.txt", "a\n")], 0);
    fixture.stage_and_write(&[("a.txt", "a\n")]);
    fixture.write_file("a.txt", "a changed\n");
    fixture.write_file("new.txt", "new\n");
    let adapter = fixture.adapter();

    adapter
        .stage_paths(&["a.txt".to_string(), "new.txt".to_string()])
        .expect("stage");
    let status = adapter.status().expect("status");
    assert_eq!(
        status.staged_files,
        vec!["a.txt".to_string(), "new.txt".to_string()]
    );
    assert!(status.unstaged_files.is_empty());
    assert!(status.untracked_files.is_empty());
    assert!(status.tracking.is_none());

    adapter
        .unstage_paths(&["new.txt".to_string()])
        .expect("unstage new file");
    let status = adapter.status().expect("status");
    assert_eq!(status.staged_files, vec!["a.txt".to_string()]);
    assert_eq!(status.untracked_files, vec!["new.txt".to_string()]);

    adapter
        .unstage_paths(&["a.txt".to_string()])
        .expect("unstage modification");
    let status = adapter.status().expect("status");
    assert_eq!(status.unstaged_files, vec!["a.txt".to_string()]);
    assert_eq!(status.untracked_files, vec!["new.txt".to_string()]);

    adapter
        .stage_paths(&["a.txt".to_string(), "new.txt".to_string()])
        .expect("stage again");
    adapter.commit("record the change").expect("commit");

    let log = adapter.log(Some(1)).expect("log");
    assert_eq!(log[0].message, "record the change");
    let status = adapter.status().expect("status");
    assert!(status.staged_files.is_empty());
    assert!(status.unstaged_files.is_empty());
    assert!(status.untracked_files.is_empty());
    assert!(status.tracking.is_none());
}

#[test]
fn blank_commit_message_does_not_move_head() {
    let fixture = TestRepo::with_feature_branch();
    let head = fixture.head_commit();

    let result = fixture.adapter().commit("  \n\t");

    assert_eq!(
        result,
        Err(DomainError::Unknown(BLANK_COMMIT_MESSAGE.to_string()))
    );
    assert_eq!(fixture.head_commit(), head);
}

#[test]
fn empty_or_invalid_paths_do_not_move_head() {
    let fixture = TestRepo::with_feature_branch();
    let head = fixture.head_commit();
    let adapter = fixture.adapter();

    assert_eq!(
        adapter.stage_paths(&[]),
        Err(DomainError::Unknown(NO_PATHS.to_string()))
    );
    assert_eq!(
        adapter.unstage_paths(&[]),
        Err(DomainError::Unknown(NO_PATHS.to_string()))
    );
    for paths in [vec![String::new()], vec!["a\0b".to_string()]] {
        assert_eq!(
            adapter.stage_paths(&paths),
            Err(DomainError::Unknown(INVALID_PATH.to_string())),
            "{paths:?}"
        );
        assert_eq!(
            adapter.unstage_paths(&paths),
            Err(DomainError::Unknown(INVALID_PATH.to_string())),
            "{paths:?}"
        );
    }
    assert_eq!(fixture.head_commit(), head);
}

#[test]
fn commit_of_a_clean_index_does_not_move_head() {
    let fixture = TestRepo::with_feature_branch();
    let head = fixture.head_commit();

    let result = fixture.adapter().commit("nothing to record");

    assert!(
        matches!(result, Err(DomainError::Unknown(ref message)) if !message.is_empty()),
        "{result:?}"
    );
    assert_eq!(fixture.head_commit(), head);
}

#[test]
fn commit_patch_is_the_diff_of_that_commit() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("a.txt", "one\n")], 0);
    let second = fixture.commit("second", &[("a.txt", "one\ntwo\n")], 1);

    let patches = fixture
        .adapter()
        .commit_patch(&second.to_string())
        .expect("patch");

    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].path, "a.txt");
    assert!(patches[0].hunks[0]
        .lines
        .iter()
        .any(|line| { line.kind == core_domain::DiffLineKind::Added && line.text == "two" }));
    assert!(fixture.adapter().commit_patch("-rf").is_err());
}

#[test]
fn untrack_keeps_the_file_on_disk_and_stages_its_removal() {
    let fixture = TestRepo::new();
    let files = [("keep.txt", "k\n"), ("secret.env", "token\n")];
    fixture.commit("first", &files, 0);
    fixture.stage_and_write(&files);
    let adapter = fixture.adapter();

    adapter.untrack_paths(&["secret.env".to_string()]).expect("untrack");

    let status = adapter.status().expect("status");
    assert!(status.staged_files.iter().any(|path| path == "secret.env"), "removal staged: {status:?}");
    assert!(status.untracked_files.iter().any(|path| path == "secret.env"), "now unversioned: {status:?}");
    assert!(fixture.workdir().join("secret.env").exists(), "the file stays on disk");
    assert!(adapter.untrack_paths(&["../outside".to_string()]).is_err());
}

#[test]
fn compare_file_diffs_the_disk_against_a_revision_and_two_revisions() {
    let fixture = TestRepo::new();
    let first = fixture.commit("first", &[("a.txt", "one\n")], 0);
    let second = fixture.commit("second", &[("a.txt", "one\ntwo\n")], 1);
    fixture.write_file("a.txt", "one\ntwo\nthree\n");
    let adapter = fixture.adapter();
    let added = |patch: &core_domain::Patch| -> Vec<String> {
        patch
            .hunks
            .iter()
            .flat_map(|hunk| hunk.lines.iter())
            .filter(|line| line.kind == core_domain::DiffLineKind::Added)
            .map(|line| line.text.clone())
            .collect()
    };

    let disk = adapter
        .compare_file("a.txt", &first.to_string(), None)
        .expect("disk vs first");
    assert_eq!(disk.path, "a.txt");
    assert_eq!(added(&disk), vec!["two", "three"]);

    let revisions = adapter
        .compare_file("a.txt", &first.to_string(), Some(&second.to_string()))
        .expect("first vs second");
    assert_eq!(added(&revisions), vec!["two"]);
    assert_eq!(adapter.compared_text("a.txt", None).as_deref(), Ok("one\ntwo\nthree\n"));
    assert_eq!(adapter.compared_text("a.txt", Some(&second.to_string())).as_deref(), Ok("one\ntwo\n"));
    assert!(adapter.compared_text("a.txt", Some("--output=x")).is_err());

    let same = adapter
        .compare_file("a.txt", &second.to_string(), Some(&second.to_string()))
        .expect("same");
    assert!(same.hunks.is_empty());

    // A file the revision lacks reads as empty, so every line is added.
    fixture.write_file("new.txt", "fresh\n");
    let missing = adapter
        .compare_file("new.txt", &first.to_string(), None)
        .expect("missing side");
    assert_eq!(added(&missing), vec!["fresh"]);

    assert!(adapter.compare_file("a.txt", "no-such-branch", None).is_err());
    assert!(adapter.compare_file("a.txt", "--output=x", None).is_err());
    assert!(adapter.compare_file("a.txt", "HEAD..HEAD~1", None).is_err());
}

#[test]
fn file_patch_stage_hunk_and_discard_hunk_round_trip() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("a.txt", "one\n")], 0);
    fixture.stage_and_write(&[("a.txt", "one\n")]);
    fixture.write_file("a.txt", "one\ntwo\n");
    let adapter = fixture.adapter();

    let patch = adapter
        .file_patch("a.txt", core_domain::FileDisposition::Unstaged)
        .expect("diff");
    let hunk = patch.hunks.first().expect("hunk").clone();
    adapter.stage_hunk("a.txt", &hunk).expect("stage hunk");
    let status = adapter.status().expect("status");
    assert!(
        status.staged_files.iter().any(|path| path == "a.txt"),
        "{status:?}"
    );

    adapter
        .discard_hunk("a.txt", &hunk, core_domain::FileDisposition::Staged)
        .expect("discard hunk");
    let status = adapter.status().expect("status after discard");
    assert!(
        !status.staged_files.iter().any(|path| path == "a.txt"),
        "{status:?}"
    );
}

#[test]
fn discard_path_deletes_an_untracked_file_and_restores_a_tracked_one() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("a.txt", "one\n")], 0);
    fixture.stage_and_write(&[("a.txt", "one\n")]);
    fixture.write_file("a.txt", "changed\n");
    fixture.write_file("extra.txt", "new\n");
    let adapter = fixture.adapter();

    adapter
        .discard_path("extra.txt", core_domain::FileDisposition::Untracked)
        .expect("discard untracked");
    assert!(!fixture.workdir().join("extra.txt").exists());
    assert!(fixture.workdir().join("a.txt").exists());

    adapter
        .discard_path("a.txt", core_domain::FileDisposition::Unstaged)
        .expect("restore tracked");
    let restored = std::fs::read_to_string(fixture.workdir().join("a.txt")).expect("read");
    assert_eq!(restored.replace("\r\n", "\n"), "one\n");
    assert!(adapter
        .discard_path("../a.txt", core_domain::FileDisposition::Untracked)
        .is_err());
}

#[test]
fn init_creates_a_repository_and_refuses_a_second_time() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().to_str().expect("utf-8 temp path");

    GitoxideAdapter::init(path).expect("init");
    assert!(GitoxideAdapter::discover(path).is_ok());

    let again = GitoxideAdapter::init(path);
    assert!(
        matches!(again, Err(DomainError::Unknown(ref message)) if message == "Already a Git repository."),
        "{again:?}"
    );
    assert!(GitoxideAdapter::init("-not-a-path").is_err());
}

#[test]
fn clone_repository_copies_a_local_repository_under_the_parent() {
    let source = TestRepo::new();
    source.commit("first", &[("a.txt", "one\n")], 0);
    let parent = tempfile::tempdir().expect("clone parent");
    let parent_path = parent.path().to_str().expect("utf-8 parent");
    let source_path = source.workdir().to_str().expect("utf-8 source");

    let created = GitoxideAdapter::clone_repository(source_path, parent_path).expect("clone");

    assert!(GitoxideAdapter::discover(&created).is_ok());
    let read = std::fs::read_to_string(std::path::Path::new(&created).join("a.txt")).expect("file");
    assert_eq!(read.replace("\r\n", "\n"), "one\n");
    assert!(GitoxideAdapter::clone_repository("-rf", parent_path).is_err());
    assert!(GitoxideAdapter::clone_repository(source_path, parent_path).is_err());
}

#[test]
fn a_clone_reports_progress_and_can_name_its_folder_and_branch() {
    let source = TestRepo::new();
    source.commit("first", &[("a.txt", "one\n")], 0);
    git_in(source.workdir(), &["branch", "release"]);
    let parent = tempfile::tempdir().expect("clone parent");
    let request = core_domain::CloneRequest {
        url: source.workdir().to_str().expect("utf-8").to_string(),
        parent: parent.path().to_str().expect("utf-8").to_string(),
        name: "my copy".to_string(),
        branch: Some("release".to_string()),
    };
    let mut lines = Vec::new();

    let created = GitoxideAdapter::clone_with_progress(&request, &mut |line| lines.push(line.to_string()), &std::sync::atomic::AtomicBool::new(false))
        .expect("clone");

    assert!(created.ends_with("my copy"));
    assert!(lines.iter().any(|line| line.starts_with("Cloning into")), "{lines:?}");
    let head = std::fs::read_to_string(std::path::Path::new(&created).join(".git").join("HEAD")).expect("HEAD");
    assert_eq!(head.trim(), "ref: refs/heads/release");
}

#[test]
fn a_cancelled_clone_leaves_no_folder_behind() {
    let source = TestRepo::new();
    source.commit("first", &[("a.txt", "one\n")], 0);
    let parent = tempfile::tempdir().expect("clone parent");
    let request = core_domain::CloneRequest {
        url: source.workdir().to_str().expect("utf-8").to_string(),
        parent: parent.path().to_str().expect("utf-8").to_string(),
        name: "copy".to_string(),
        branch: None,
    };

    let result = GitoxideAdapter::clone_with_progress(&request, &mut |_| {}, &std::sync::atomic::AtomicBool::new(true));

    assert!(matches!(&result, Err(DomainError::Unknown(message)) if message.starts_with("Clone cancelled")), "{result:?}");
    assert!(!parent.path().join("copy").exists());
}

#[test]
fn a_failed_clone_says_why_and_bad_names_are_refused_before_git_runs() {
    let parent = tempfile::tempdir().expect("clone parent");
    let mut request = core_domain::CloneRequest {
        url: parent.path().join("no such repository").to_str().expect("utf-8").to_string(),
        parent: parent.path().to_str().expect("utf-8").to_string(),
        name: "copy".to_string(),
        branch: None,
    };
    let none = std::sync::atomic::AtomicBool::new(false);
    let failed = GitoxideAdapter::clone_with_progress(&request, &mut |_| {}, &none);
    assert!(matches!(&failed, Err(DomainError::Unknown(message)) if message.contains("does not appear to be a git repository")), "{failed:?}");
    assert!(!parent.path().join("copy").exists());

    for bad in ["", "..", "-x", "a/b", r"a\b", "c:"] {
        request.name = bad.to_string();
        assert!(GitoxideAdapter::clone_with_progress(&request, &mut |_| {}, &none).is_err(), "{bad:?}");
    }
    request.name = "copy".to_string();
    request.branch = Some("--upload-pack=evil".to_string());
    assert!(GitoxideAdapter::clone_with_progress(&request, &mut |_| {}, &none).is_err());
}

#[test]
fn a_stash_lists_its_commit_and_its_patch_is_the_stashed_change() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("a.txt", "one\n")], 0);
    fixture.stage_and_write(&[("a.txt", "one\n")]);
    fixture.write_file("a.txt", "one\ntwo\n");
    let adapter = fixture.adapter();
    adapter.stash_push("wip: colon: in subject", false).expect("stash");

    let stash = adapter.stashes().expect("list").remove(0);
    assert_eq!(stash.message, format!("On {}: wip: colon: in subject", fixture.head_branch()));
    assert_eq!(stash.commit_id.len(), 40);

    // A stash is a merge commit; its first-parent diff is `git stash show -p`.
    let patches = adapter.commit_patch(&stash.commit_id).expect("stash patch");
    let patch = patches.iter().find(|patch| patch.path == "a.txt").expect("a.txt in stash");
    assert!(
        patch
            .hunks
            .iter()
            .flat_map(|hunk| &hunk.lines)
            .any(|line| line.kind == core_domain::DiffLineKind::Added && line.text == "two"),
        "{patches:?}"
    );
}

#[test]
fn a_merge_commit_patch_is_its_first_parent_diff() {
    let fixture = TestRepo::new();
    fixture.commit("base", &[("a.txt", "one\n")], 0);
    let trunk = fixture.head_branch();
    git_in(fixture.workdir(), &["checkout", "-q", "-b", "side"]);
    fixture.write_file("b.txt", "side\n");
    git_in(fixture.workdir(), &["add", "b.txt"]);
    git_in(fixture.workdir(), &["commit", "-q", "-m", "side"]);
    git_in(fixture.workdir(), &["checkout", "-q", &trunk]);
    git_in(fixture.workdir(), &["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    let merge = head_at(fixture.workdir());

    let patches = fixture.adapter().commit_patch(&merge.to_string()).expect("merge patch");
    assert_eq!(patches.iter().map(|patch| patch.path.as_str()).collect::<Vec<_>>(), ["b.txt"]);
}

fn newest_stash(adapter: &GitoxideAdapter) -> String {
    adapter.stashes().expect("stashes")[0].commit_id.clone()
}

#[test]
fn a_dropped_stash_is_found_and_restored_without_dropping_anything() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("a.txt", "one\n")], 0);
    fixture.stage_and_write(&[("a.txt", "one\n")]);
    fixture.write_file("a.txt", "one\ntwo\n");
    fixture.write_file("extra.txt", "new\n");
    let adapter = fixture.adapter();
    assert!(adapter.lost_stashes().expect("nothing lost yet").is_empty());

    adapter.stash_push("keep me", true).expect("stash");
    adapter.stash_drop(&newest_stash(&adapter)).expect("drop");
    assert!(!fixture.workdir().join("extra.txt").exists());

    let lost = adapter.lost_stashes().expect("find lost stashes");
    assert_eq!(lost.len(), 1, "{lost:?}");
    assert!(lost[0].message.contains("keep me"), "{}", lost[0].message);
    assert_eq!(lost[0].commit_id.len(), 40);
    assert!(lost[0].timestamp > 0);

    adapter.apply_stash_commit(&lost[0].commit_id).expect("apply");
    let restored = std::fs::read_to_string(fixture.workdir().join("a.txt")).expect("read");
    assert_eq!(restored.replace("\r\n", "\n"), "one\ntwo\n");
    assert!(fixture.workdir().join("extra.txt").exists());
    assert!(adapter.stashes().expect("list").is_empty());
    assert!(adapter.apply_stash_commit("--oops").is_err());
}

#[test]
fn ordinary_dangling_commits_are_not_stashes() {
    let fixture = TestRepo::new();
    commit_file(fixture.workdir(), "a.txt", "one\n", "first");
    commit_file(fixture.workdir(), "a.txt", "two\n", "second");
    git_in(
        fixture.workdir(),
        &["-c", "commit.gpgsign=false", "commit", "--amend", "-m", "second, reworded"],
    );
    let adapter = fixture.adapter();
    assert!(adapter.lost_stashes().expect("search").is_empty());
}

#[test]
fn among_several_unreachable_commits_only_the_dropped_stash_is_listed() {
    let fixture = TestRepo::new();
    commit_file(fixture.workdir(), "a.txt", "one\n", "first");
    commit_file(fixture.workdir(), "a.txt", "two\n", "second");
    for reworded in ["second, reworded", "second, reworded again"] {
        git_in(
            fixture.workdir(),
            &["-c", "commit.gpgsign=false", "commit", "--amend", "-m", reworded],
        );
    }
    fixture.write_file("a.txt", "three\n");
    let adapter = fixture.adapter();
    adapter.stash_push("only me", false).expect("stash");
    adapter.stash_drop(&newest_stash(&adapter)).expect("drop");

    let lost = adapter.lost_stashes().expect("search");
    assert_eq!(lost.len(), 1, "{lost:?}");
    assert!(lost[0].message.contains("only me"), "{}", lost[0].message);
}

#[test]
fn a_stash_that_is_still_listed_is_not_lost() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("a.txt", "one\n")], 0);
    fixture.stage_and_write(&[("a.txt", "one\n")]);
    fixture.write_file("a.txt", "one\ntwo\n");
    let adapter = fixture.adapter();
    adapter.stash_push("still here", false).expect("stash");
    assert!(adapter.lost_stashes().expect("search").is_empty());
}

#[test]
fn stash_push_apply_pop_and_drop_round_trip() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("a.txt", "one\n")], 0);
    fixture.stage_and_write(&[("a.txt", "one\n")]);
    fixture.write_file("a.txt", "one\ntwo\n");
    fixture.write_file("extra.txt", "new\n");
    let adapter = fixture.adapter();

    adapter.stash_push("wip", false).expect("stash");
    let stashes = adapter.stashes().expect("list");
    assert_eq!(stashes.len(), 1);
    assert_eq!(stashes[0].index, 0);
    assert!(stashes[0].message.contains("wip"), "{}", stashes[0].message);
    let stashed = std::fs::read_to_string(fixture.workdir().join("a.txt")).expect("read");
    assert_eq!(stashed.replace("\r\n", "\n"), "one\n");
    assert!(fixture.workdir().join("extra.txt").exists());

    adapter.stash_apply(&newest_stash(&adapter)).expect("apply");
    let applied = std::fs::read_to_string(fixture.workdir().join("a.txt")).expect("read");
    assert_eq!(applied.replace("\r\n", "\n"), "one\ntwo\n");
    assert_eq!(adapter.stashes().expect("list after apply").len(), 1);

    adapter
        .discard_path("a.txt", core_domain::FileDisposition::Unstaged)
        .expect("clean the applied edit so pop can replay it");
    adapter.stash_pop(&newest_stash(&adapter)).expect("pop");
    assert!(adapter.stashes().expect("list after pop").is_empty());
    let popped = std::fs::read_to_string(fixture.workdir().join("a.txt")).expect("read");
    assert_eq!(popped.replace("\r\n", "\n"), "one\ntwo\n");

    adapter
        .stash_push("", false)
        .expect("stash with git's own subject");
    assert_eq!(adapter.stashes().expect("list before drop").len(), 1);
    adapter.stash_drop(&newest_stash(&adapter)).expect("drop");
    assert!(adapter.stashes().expect("list after drop").is_empty());
    let dropped = std::fs::read_to_string(fixture.workdir().join("a.txt")).expect("read");
    assert_eq!(dropped.replace("\r\n", "\n"), "one\n");
    assert!(adapter.stash_push("\0", false).is_err());
}

#[test]
fn create_rename_and_delete_a_local_branch() {
    let fixture = TestRepo::with_feature_branch();
    let head = fixture.head_branch();
    let adapter = fixture.adapter();

    adapter
        .create_branch("from-feature", "feature", true)
        .expect("create at the selected tip");
    assert_eq!(fixture.current_branch(), head);
    adapter
        .checkout_branch("from-feature")
        .expect("checkout created");
    assert_eq!(
        fixture.read_file("a.txt").as_deref(),
        Some("a on feature\n")
    );
    adapter.checkout_branch(&head).expect("return");

    adapter
        .create_branch("topic", &head, true)
        .expect("create at head");
    adapter.rename_branch("topic", "topic-2").expect("rename");
    let local = local_names(&adapter);
    assert!(local.iter().any(|name| name == "topic-2"));
    assert!(!local.iter().any(|name| name == "topic"));
    adapter
        .delete_branch("topic-2")
        .expect("delete a merged branch");
    assert!(!local_names(&adapter).iter().any(|name| name == "topic-2"));

    let kept = adapter.delete_branch("feature");
    assert!(kept.is_err(), "{kept:?}");
    assert!(local_names(&adapter).iter().any(|name| name == "feature"));

    adapter
        .rename_branch(&head, "renamed")
        .expect("rename current");
    assert_eq!(fixture.current_branch(), "renamed");
    assert!(adapter.delete_branch("renamed").is_err());
    assert_eq!(fixture.current_branch(), "renamed");

    for name in ["", "-d", "foo/../bar", "a@{1}", "has space"] {
        assert!(
            adapter.create_branch(name, "renamed", true).is_err(),
            "{name:?} should be rejected"
        );
    }
    assert!(!local_names(&adapter).iter().any(|name| name == "-d"));
}

#[test]
fn tags_list_commit_tags_by_name_and_skip_a_tag_that_is_not_a_commit() {
    let fixture = TestRepo::new();
    let commit = fixture.commit("first", &[("a.txt", "one\n")], 0);
    assert!(fixture.adapter().tags().expect("no tags yet").is_empty());

    fixture.reference("refs/tags/v1", commit);
    let id = commit.to_string();
    git_in(
        fixture.workdir(),
        &[
            "-c",
            "tag.gpgsign=false",
            "tag",
            "-a",
            "v2",
            "-m",
            "release",
            &id,
        ],
    );
    git_in(
        fixture.workdir(),
        &["-c", "tag.gpgsign=false", "tag", "tree-only", "HEAD^{tree}"],
    );

    let tags = fixture.adapter().tags().expect("tags");
    assert_eq!(
        tags,
        vec![
            core_domain::Tag {
                name: "v1".to_string(),
                commit_id: id.clone(),
            },
            core_domain::Tag {
                name: "v2".to_string(),
                commit_id: id,
            },
        ]
    );
}

#[test]
fn cherry_pick_reset_merge_and_rebase_use_the_selected_commit_or_branch() {
    let fixture = TestRepo::with_feature_branch();
    let adapter = fixture.adapter();
    let main = fixture.head_commit();
    let main_id = main.to_string();
    let feature_id = adapter
        .log(None)
        .expect("log")
        .into_iter()
        .find(|commit| commit.message.contains("feature work"))
        .expect("feature commit")
        .id;
    let branch = fixture.head_branch();

    assert!(adapter.cherry_pick("HEAD").is_err());
    assert!(adapter.reset(&branch, ResetMode::Hard).is_err());

    adapter.cherry_pick(&feature_id).expect("cherry-pick");
    assert_eq!(fixture.current_branch(), branch);
    assert_eq!(fixture.read_file("b.txt").as_deref(), Some("b\n"));
    assert_ne!(fixture.head_commit(), main);

    adapter
        .reset(&main_id, ResetMode::Hard)
        .expect("hard reset");
    assert_eq!(fixture.head_commit(), main);
    assert!(fixture.read_file("b.txt").is_none());

    fixture.write_file("c.txt", "c\n");
    git_in(fixture.workdir(), &["add", "--", "c.txt"]);
    git_in(fixture.workdir(), &["commit", "-m", "extra"]);
    let extra = fixture.head_commit();
    adapter
        .reset(&main_id, ResetMode::Soft)
        .expect("soft reset");
    assert_eq!(fixture.head_commit(), main);
    let staged = adapter.status().expect("status after soft reset");
    assert!(
        staged.staged_files.iter().any(|path| path == "c.txt"),
        "{:?}",
        staged.staged_files
    );

    adapter
        .reset(&extra.to_string(), ResetMode::Mixed)
        .expect("mixed reset");
    assert_eq!(fixture.head_commit(), extra);
    assert!(adapter
        .status()
        .expect("status after mixed reset")
        .staged_files
        .is_empty());

    adapter
        .reset(&main_id, ResetMode::Hard)
        .expect("back to main");
    adapter.merge_branch("feature", true).expect("explicit merge");
    let tip = adapter.log(Some(1)).expect("log after merge");
    assert_eq!(tip[0].parent_ids.len(), 2);
    assert_eq!(fixture.read_file("b.txt").as_deref(), Some("b\n"));
    assert_eq!(fixture.current_branch(), branch);
    assert!(adapter.merge_branch("-feature", false).is_err());

    adapter
        .reset(&main_id, ResetMode::Hard)
        .expect("clean main");
    fixture.write_file("c.txt", "c\n");
    git_in(fixture.workdir(), &["add", "--", "c.txt"]);
    git_in(fixture.workdir(), &["commit", "-m", "extra again"]);
    adapter.rebase_onto("feature").expect("rebase onto feature");
    assert_eq!(fixture.current_branch(), branch);
    assert_eq!(fixture.read_file("b.txt").as_deref(), Some("b\n"));
    assert_eq!(fixture.read_file("c.txt").as_deref(), Some("c\n"));
    assert!(adapter.rebase_onto("").is_err());
}

fn local_names(adapter: &GitoxideAdapter) -> Vec<String> {
    adapter
        .branches()
        .expect("branches")
        .into_iter()
        .filter(|branch| !branch.is_remote)
        .map(|branch| branch.name)
        .collect()
}

// ── Worktrees ─────────────────────────────────────────────────────────────

/// A directory for a linked worktree that git has not created yet.
fn linked_path(parent: &tempfile::TempDir, name: &str) -> String {
    parent
        .path()
        .join(name)
        .to_str()
        .expect("utf-8 temp path")
        .to_string()
}

fn same_path(left: &str, right: &str) -> bool {
    let normalise = |path: &str| {
        path.replace('\\', "/")
            .trim_end_matches('/')
            .to_ascii_lowercase()
    };
    normalise(left) == normalise(right)
}

#[test]
fn worktrees_lists_main_after_init() {
    let fixture = TestRepo::with_feature_branch();
    let list = fixture.adapter().worktrees().expect("list worktrees");
    assert_eq!(list.len(), 1, "{list:?}");
    assert!(list[0].is_main);
    assert!(list[0].locked.is_none());
    assert_eq!(list[0].branch, fixture.head_branch());
}

#[test]
fn add_worktree_checks_out_branch_and_lists() {
    let fixture = TestRepo::with_feature_branch();
    let adapter = fixture.adapter();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "linked");

    adapter
        .add_worktree(&NewWorktree::existing(&path, "feature"))
        .expect("add worktree on an existing branch");

    let list = adapter.worktrees().expect("list worktrees");
    assert_eq!(list.len(), 2, "{list:?}");
    assert!(list[0].is_main);
    let linked = &list[1];
    assert!(!linked.is_main);
    assert_eq!(linked.branch, "feature");
    assert!(same_path(&linked.path, &path), "{} vs {path}", linked.path);
    let head = gix::open(&path)
        .expect("open linked worktree")
        .head_name()
        .unwrap()
        .expect("on a branch")
        .shorten()
        .to_string();
    assert_eq!(head, "feature");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(&path).join("a.txt"))
            .ok()
            .as_deref(),
        Some("a on feature\n")
    );
}

#[test]
fn add_worktree_can_create_a_new_branch() {
    let fixture = TestRepo::with_feature_branch();
    let adapter = fixture.adapter();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "topic-tree");

    adapter
        .add_worktree(&NewWorktree::new_branch(&path, "topic", None))
        .expect("add worktree with a new branch");

    let list = adapter.worktrees().expect("list worktrees");
    assert_eq!(list.len(), 2, "{list:?}");
    assert_eq!(list[1].branch, "topic");
    assert!(adapter.add_worktree(&NewWorktree::new_branch(&path, "other", None)).is_err());
    assert!(adapter.add_worktree(&NewWorktree::new_branch("-bad", "topic-2", None)).is_err());
    assert!(adapter.add_worktree(&NewWorktree::new_branch(&path, "bad name", None)).is_err());
}

#[test]
fn add_worktree_can_create_a_branch_at_a_commit() {
    let fixture = TestRepo::with_feature_branch();
    let adapter = fixture.adapter();
    let base = fixture.head_commit().to_string();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "from-commit");

    adapter
        .add_worktree(&NewWorktree::new_branch(&path, "from-base", Some(&base)))
        .expect("add worktree at commit");

    let list = adapter.worktrees().expect("list");
    assert_eq!(list.len(), 2, "{list:?}");
    assert_eq!(list[1].branch, "from-base");
}

#[test]
fn checkout_detached_points_head_at_the_commit() {
    let fixture = TestRepo::with_feature_branch();
    let adapter = fixture.adapter();
    let main = fixture.head_branch();
    adapter.checkout_branch(&main).expect("on main");
    let tip = fixture.head_commit().to_string();
    adapter.checkout_branch("feature").expect("on feature");

    adapter
        .checkout_detached(&tip)
        .expect("detach at main tip");

    let status = adapter.status().expect("status");
    assert_eq!(status.head_commit_id.as_deref(), Some(tip.as_str()));
    assert!(
        !adapter
            .branches()
            .expect("branches")
            .iter()
            .any(|branch| branch.is_head && !branch.is_remote)
    );
    assert!(adapter.checkout_detached("").is_err());
    assert!(adapter.checkout_detached("-oops").is_err());
}

#[test]
fn remove_worktree_drops_linked() {
    let fixture = TestRepo::with_feature_branch();
    let adapter = fixture.adapter();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "linked");
    adapter
        .add_worktree(&NewWorktree::existing(&path, "feature"))
        .expect("add worktree");
    assert_eq!(adapter.worktrees().unwrap().len(), 2);

    adapter
        .remove_worktree(&path, false)
        .expect("remove clean worktree");

    let list = adapter.worktrees().expect("list worktrees");
    assert_eq!(list.len(), 1, "{list:?}");
    assert!(list[0].is_main);
    assert!(!std::path::Path::new(&path).exists());
}

#[test]
fn force_remove_dirty_linked_worktree() {
    let fixture = TestRepo::with_feature_branch();
    let adapter = fixture.adapter();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "linked");
    adapter
        .add_worktree(&NewWorktree::existing(&path, "feature"))
        .expect("add worktree");
    std::fs::write(std::path::Path::new(&path).join("a.txt"), "dirty\n").expect("dirty a file");

    let refused = adapter.remove_worktree(&path, false);
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(adapter.worktrees().unwrap().len(), 2);

    adapter
        .remove_worktree(&path, true)
        .expect("force remove dirty worktree");
    assert_eq!(adapter.worktrees().unwrap().len(), 1);
}

#[test]
fn remove_worktree_refuses_main_and_bad_paths() {
    let fixture = TestRepo::with_feature_branch();
    let adapter = fixture.adapter();
    let main = fixture
        .workdir()
        .to_str()
        .expect("utf-8 temp path")
        .to_string();
    assert!(adapter.remove_worktree(&main, true).is_err());
    assert!(adapter.remove_worktree("", false).is_err());
    assert!(adapter.remove_worktree("-f", false).is_err());
}

/// `main` and `feature` both change `a.txt` from the same base, so merging conflicts.
fn conflicting_branches() -> TestRepo {
    let fixture = TestRepo::new();
    fixture.commit("base", &[("a.txt", "base\n"), ("b.txt", "b\n")], 0);
    fixture.stage_and_write(&[("a.txt", "base\n"), ("b.txt", "b\n")]);
    let main = fixture.current_branch();
    git_in(fixture.workdir(), &["checkout", "-q", "-b", "feature"]);
    fixture.write_file("a.txt", "theirs\n");
    git_in(fixture.workdir(), &["commit", "-qam", "feature edit"]);
    git_in(fixture.workdir(), &["checkout", "-q", &main]);
    fixture.write_file("a.txt", "yours\n");
    git_in(fixture.workdir(), &["commit", "-qam", "main edit"]);
    fixture
}

#[test]
fn a_conflicting_merge_stays_in_progress_with_the_path_listed_once() {
    let fixture = conflicting_branches();
    let adapter = fixture.adapter();

    assert!(adapter.merge_branch("feature", false).is_err(), "git reports the conflict");
    let status = adapter.status().expect("status");

    assert_eq!(status.operation, Some(core_domain::RepoOperation::Merge));
    assert_eq!(status.conflicted_files, vec!["a.txt".to_string()]);
    assert!(!status.staged_files.contains(&"a.txt".to_string()), "not a staged deletion: {:?}", status.staged_files);
    assert!(!status.unstaged_files.contains(&"a.txt".to_string()));
}

#[test]
fn taking_their_side_then_continuing_commits_the_merge() {
    let fixture = conflicting_branches();
    let adapter = fixture.adapter();
    let _ = adapter.merge_branch("feature", false);

    adapter.resolve_conflict("a.txt", core_domain::ConflictSide::Theirs).expect("theirs");
    assert_eq!(fixture.read_file("a.txt").as_deref(), Some("theirs\n"));
    assert!(adapter.status().expect("status").conflicted_files.is_empty());

    adapter.continue_operation(core_domain::RepoOperation::Merge).expect("commit merge");
    let status = adapter.status().expect("status after");
    assert_eq!(status.operation, None);
    assert_eq!(adapter.log(Some(1)).expect("log")[0].parent_ids.len(), 2);
}

#[test]
fn the_merge_tool_is_the_chosen_one_or_the_only_one_defined_never_a_guess() {
    assert_eq!(pick_merge_tool("p4merge", "", false), Some("p4merge".into()));
    let one = "mergetool.p4merge.cmd\nmergetool.p4merge.cmd\n";
    assert_eq!(pick_merge_tool("", one, false), Some("p4merge".into()), "defined twice (global and local) is one tool");
    let two = "mergetool.p4merge.cmd\nmergetool.cthulhu.cmd\n";
    assert_eq!(pick_merge_tool("", two, false), None, "two tools and no choice: ask the user to choose");
    assert_eq!(pick_merge_tool("cthulhu", two, false), Some("cthulhu".into()));
    assert_eq!(pick_merge_tool("", "", false), None);
    assert_eq!(pick_merge_tool("--evil", "mergetool.-x.cmd\n", false), None, "never an option-like name");
}

#[test]
fn the_built_in_resolver_outranks_a_tool_that_is_only_defined_but_not_one_the_user_chose() {
    let one = "mergetool.p4merge.cmd
";
    assert_eq!(pick_merge_tool("", one, true), Some(BUILTIN_MERGE_TOOL.into()));
    assert_eq!(pick_merge_tool("", "", true), Some(BUILTIN_MERGE_TOOL.into()));
    assert_eq!(pick_merge_tool("p4merge", one, true), Some("p4merge".into()), "merge.tool is the user's choice");
}

#[test]
fn a_merge_preview_names_the_conflicts_and_changes_nothing() {
    let fixture = conflicting_branches();
    let adapter = fixture.adapter();
    let before = adapter.status().expect("status before");
    let head = adapter.log(Some(1)).expect("log")[0].id.clone();

    let preview = adapter.merge_preview("feature").expect("preview");

    assert_eq!(preview.commits, 1);
    assert!(!preview.fast_forward);
    assert_eq!(preview.files, vec!["a.txt"]);
    assert_eq!(preview.conflicts, vec!["a.txt"]);
    assert_eq!(adapter.status().expect("status after"), before, "nothing staged, nothing in progress");
    assert_eq!(adapter.log(Some(1)).expect("log")[0].id, head);
    assert!(adapter.merge_preview("--evil").is_err(), "an option-like name is refused");
}

#[test]
fn a_commit_merges_by_its_hex_id() {
    let fixture = TestRepo::new();
    fixture.commit("base", &[("a.txt", "a\n")], 0);
    fixture.stage_and_write(&[("a.txt", "a\n")]);
    let main = fixture.current_branch();
    git_in(fixture.workdir(), &["checkout", "-q", "-b", "side"]);
    fixture.write_file("b.txt", "b\n");
    git_in(fixture.workdir(), &["add", "--", "b.txt"]);
    git_in(fixture.workdir(), &["commit", "-qm", "side edit"]);
    let side = fixture.head_commit().to_string();
    git_in(fixture.workdir(), &["checkout", "-q", &main]);
    fixture.write_file("c.txt", "c\n");
    git_in(fixture.workdir(), &["add", "--", "c.txt"]);
    git_in(fixture.workdir(), &["commit", "-qm", "main edit"]);
    let adapter = fixture.adapter();

    assert_eq!(adapter.merge_preview(&side).expect("preview").commits, 1);
    adapter.merge_branch(&side, false).expect("merge by id");

    let tip = adapter.log(Some(1)).expect("log after merge");
    assert_eq!(tip[0].parent_ids.len(), 2, "a merge commit");
    assert!(tip[0].parent_ids.contains(&side));
    assert_eq!(fixture.read_file("b.txt").as_deref(), Some("b\n"));
    assert_eq!(fixture.current_branch(), main);
}

#[test]
fn a_merge_preview_of_a_branch_already_merged_is_empty() {
    let fixture = conflicting_branches();
    let adapter = fixture.adapter();
    let head = adapter.log(Some(1)).expect("log")[0].id.clone();
    assert_eq!(adapter.merge_preview(&head), Ok(MergePreview::default()));
}

#[test]
fn the_repositorys_own_merge_tool_setting_is_read() {
    let fixture = TestRepo::new();
    fixture.commit("base", &[("a.txt", "a\n")], 0);
    git_in(fixture.workdir(), &["config", "merge.tool", "fixture-tool"]);
    assert_eq!(fixture.adapter().merge_tool(), Ok(Some("fixture-tool".into())));
}

#[test]
fn a_merge_tool_that_saves_the_file_resolves_and_stages_it() {
    let fixture = conflicting_branches();
    let adapter = fixture.adapter();
    let _ = adapter.merge_branch("feature", false);
    // A tool that keeps their side and says so through its exit code, as a real tool would.
    git_in(fixture.workdir(), &["config", "mergetool.fixture.cmd", r#"cp "$REMOTE" "$MERGED""#]);
    git_in(fixture.workdir(), &["config", "mergetool.fixture.trustExitCode", "true"]);
    git_in(fixture.workdir(), &["config", "mergetool.keepBackup", "false"]);

    adapter.run_merge_tool("a.txt", "fixture", &Default::default()).expect("the tool saved the merge");

    assert_eq!(fixture.read_file("a.txt").as_deref(), Some("theirs\n"));
    assert!(adapter.status().expect("status").conflicted_files.is_empty(), "git staged the result");
}

#[test]
fn the_built_in_resolver_runs_with_nothing_in_git_config() {
    let fixture = conflicting_branches();
    let adapter = fixture.adapter();
    let _ = adapter.merge_branch("feature", false);
    // A stand-in for Cthulhu Resolve that takes the same arguments and keeps their side.
    let tools = tempfile::tempdir().expect("tools");
    let stand_in = tools.path().join("stand in.sh");
    std::fs::write(
        &stand_in,
        "#!/bin/sh
[ \"$1\" = merge ] || exit 2
shift
for word in \"$@\"; do printf '%s\\n' \"$word\"; done > \"$(dirname \"$0\")/words\"
while [ $# -gt 1 ]; do case \"$1\" in --remote) remote=\"$2\";; --merged) merged=\"$2\";; esac; shift 2; done
cp \"$remote\" \"$merged\"
",
    )
    .expect("write the stand-in");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755)).expect("executable");
    }
    std::env::set_var("GITCTHULHU_RESOLVER", &stand_in);

    assert_eq!(adapter.merge_tool(), Ok(Some(BUILTIN_MERGE_TOOL.into())), "no merge.tool: the built-in one");
    // A font may be called anything: its name reaches the window as one word, and runs nothing.
    let look = core_domain::MergeToolLook {
        ui_size: 15,
        ui_font: "Segoe UI".into(),
        code_size: 11,
        code_font: "O'Mono $(touch pwned) \"x\"".into(),
        wrap: true,
    };
    let ran = adapter.run_merge_tool("a.txt", BUILTIN_MERGE_TOOL, &look);
    std::env::remove_var("GITCTHULHU_RESOLVER");
    let words = std::fs::read_to_string(tools.path().join("words")).expect("the stand-in's words");
    let look_words: Vec<&str> = words.lines().skip(8).collect();
    assert_eq!(look_words, ["--ui-size", "15", "--code-size", "11", "--ui-font=Segoe UI", "--code-font=O'Mono $(touch pwned) \"x\"", "--wrap"]);
    assert!(!fixture.workdir().join("pwned").exists(), "nothing in a font's name is run");

    ran.expect("the resolver saved the merge");
    assert_eq!(fixture.read_file("a.txt").as_deref(), Some("theirs
"));
    assert!(adapter.status().expect("status").conflicted_files.is_empty(), "git staged the result");
    assert!(fixture.read_file("a.txt.orig").is_none(), "no backup file is left behind");
}

#[test]
fn a_merge_tool_that_exits_unresolved_leaves_the_conflict() {
    let fixture = conflicting_branches();
    let adapter = fixture.adapter();
    let _ = adapter.merge_branch("feature", false);
    git_in(fixture.workdir(), &["config", "mergetool.quitter.cmd", "exit 1"]);
    git_in(fixture.workdir(), &["config", "mergetool.quitter.trustExitCode", "true"]);
    git_in(fixture.workdir(), &["config", "mergetool.keepBackup", "false"]);

    assert!(adapter.run_merge_tool("a.txt", "quitter", &Default::default()).is_err());
    assert_eq!(adapter.status().expect("status").conflicted_files, vec!["a.txt".to_string()]);
    assert!(adapter.run_merge_tool("a.txt", "--tool=x", &Default::default()).is_err(), "an option-like name is refused");
}

#[test]
fn aborting_a_merge_restores_your_side() {
    let fixture = conflicting_branches();
    let adapter = fixture.adapter();
    let _ = adapter.merge_branch("feature", false);

    adapter.abort_operation(core_domain::RepoOperation::Merge).expect("abort");
    let status = adapter.status().expect("status");
    assert_eq!(status.operation, None);
    assert!(status.conflicted_files.is_empty());
    assert_eq!(fixture.read_file("a.txt").as_deref(), Some("yours\n"));
}

#[test]
fn a_stash_can_take_untracked_files() {
    let fixture = TestRepo::new();
    fixture.commit("base", &[("a.txt", "a\n")], 0);
    fixture.stage_and_write(&[("a.txt", "a\n")]);
    fixture.write_file("new.txt", "new\n");
    let adapter = fixture.adapter();

    adapter.stash_push("with new", true).expect("stash -u");
    assert!(adapter.status().expect("status").untracked_files.is_empty());
    assert_eq!(adapter.stashes().expect("stashes").len(), 1);
}


// ── Opening: the reads the window does first, on awkward repositories ─────────

/// Discover, then every read the window's first load makes. Panics with the failing read.
fn open_like_the_window(path: &str) -> GitoxideAdapter {
    let adapter = GitoxideAdapter::discover(path).expect("discover");
    adapter.status().expect("status");
    adapter.log(Some(50)).expect("log");
    adapter.branches().expect("branches");
    adapter.stashes().expect("stashes");
    adapter.tags().expect("tags");
    adapter
}

#[test]
fn opening_an_empty_unborn_repository_reads_cleanly() {
    let fixture = TestRepo::new();
    let adapter = open_like_the_window(fixture.workdir().to_str().expect("utf-8"));
    let status = adapter.status().expect("status");
    assert_eq!(status.tracking, None);
    assert!(adapter.log(None).expect("log").is_empty());
}

#[test]
fn opening_a_detached_head_reads_cleanly_with_no_upstream() {
    let fixture = TestRepo::new();
    let base = fixture.commit("base", &[("a.txt", "a\n")], 0);
    fixture.reference("HEAD", base);
    let adapter = open_like_the_window(fixture.workdir().to_str().expect("utf-8"));
    assert_eq!(adapter.status().expect("status").tracking, None);
}

#[test]
fn opening_a_branch_without_an_upstream_reports_none_not_zero() {
    let fixture = TestRepo::new();
    fixture.commit("base", &[("a.txt", "a\n")], 0);
    let adapter = open_like_the_window(fixture.workdir().to_str().expect("utf-8"));
    assert_eq!(adapter.status().expect("status").tracking, None);
}

#[test]
fn opening_a_linked_worktree_reads_its_own_branch() {
    let fixture = TestRepo::with_feature_branch();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "linked");
    fixture
        .adapter()
        .add_worktree(&NewWorktree::existing(&path, "feature"))
        .expect("add worktree");

    let adapter = open_like_the_window(&path);
    let branches = adapter.branches().expect("branches");
    let head = branches.iter().find(|branch| branch.is_head).expect("a head branch");
    assert_eq!(head.name, "feature");
}

#[test]
fn opening_a_removed_worktree_folder_fails_without_panicking() {
    let fixture = TestRepo::with_feature_branch();
    let parent = tempfile::tempdir().expect("temp dir");
    let path = linked_path(&parent, "gone");
    fixture
        .adapter()
        .add_worktree(&NewWorktree::existing(&path, "feature"))
        .expect("add worktree");
    std::fs::remove_dir_all(&path).expect("remove the worktree folder");

    assert!(GitoxideAdapter::discover(&path).is_err());
    // The main worktree still lists it (git calls it prunable) instead of failing.
    let list = fixture.adapter().worktrees().expect("list after removal");
    assert!(!list.is_empty());
}

#[test]
fn opening_a_repository_under_a_non_ascii_path_reads_cleanly() {
    let parent = tempfile::tempdir().expect("temp dir");
    let folder = parent.path().join("répo-日本-ü");
    std::fs::create_dir(&folder).expect("create non-ASCII folder");
    git_in(&folder, &["init", "-q"]);
    std::fs::write(folder.join("fïle.txt"), "a\n").expect("write file");
    git_in(&folder, &["add", "-A"]);
    git_in(&folder, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "base"]);
    std::fs::write(folder.join("ñew.txt"), "b\n").expect("write untracked");

    let adapter = open_like_the_window(folder.to_str().expect("utf-8"));
    assert_eq!(adapter.log(None).expect("log").len(), 1);
    assert_eq!(adapter.status().expect("status").untracked_files.len(), 1);
}

#[test]
fn init_fails_for_a_missing_folder_and_for_an_existing_repository() {
    let parent = tempfile::tempdir().expect("temp dir");
    let missing = parent.path().join("missing");
    assert!(GitoxideAdapter::init(missing.to_str().expect("utf-8")).is_err());

    let fixture = TestRepo::new();
    assert!(GitoxideAdapter::init(fixture.workdir().to_str().expect("utf-8")).is_err());
}

#[test]
fn discover_of_a_plain_folder_is_not_found() {
    let parent = tempfile::tempdir().expect("temp dir");
    assert!(matches!(
        GitoxideAdapter::discover(parent.path().to_str().expect("utf-8")),
        Err(DomainError::RepositoryNotFound)
    ));
}

#[test]
fn unpushed_lists_commits_on_no_remote_newest_first() {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    let dest = cloned_from(&origin);
    commit_file(dest.path(), "a.txt", "two\n", "second");
    let second = head_at(dest.path());
    commit_file(dest.path(), "a.txt", "three\n", "third");
    let third = head_at(dest.path());

    let unpushed = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"))
        .unpushed_commits()
        .expect("unpushed commits");

    assert_eq!(unpushed, vec![third.to_string(), second.to_string()]);
}

#[test]
fn unpushed_is_empty_in_a_repository_without_remotes() {
    let fixture = TestRepo::new();
    assert_eq!(fixture.adapter().unpushed_commits().expect("unborn, no remote"), Vec::<String>::new());

    fixture.commit("first", &[("a.txt", "one
")], 0);
    assert_eq!(fixture.adapter().unpushed_commits().expect("born, no remote"), Vec::<String>::new());
}

#[test]
fn unpushed_is_empty_on_an_unborn_branch_that_has_a_remote() {
    let fixture = TestRepo::new();
    let elsewhere = tempfile::tempdir().expect("bare remote");
    git_in(elsewhere.path(), &["init", "--bare"]);
    git_in(
        fixture.workdir(),
        &["remote", "add", "origin", elsewhere.path().to_str().expect("utf-8 remote")],
    );

    assert_eq!(fixture.adapter().unpushed_commits().expect("unborn, with remote"), Vec::<String>::new());
}

/// The full message of HEAD, as git stores it.
fn head_message(dir: &std::path::Path) -> String {
    let output = fixture_git(dir, &["log", "-1", "--format=%B"]).output().expect("run git log");
    assert!(output.status.success(), "git log failed");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn undo_moves_head_back_keeps_the_change_staged_and_returns_the_message() {
    let fixture = TestRepo::new();
    let dir = fixture.workdir();
    commit_file(dir, "a.txt", "one\n", "first");
    let first = head_at(dir);
    commit_file(dir, "a.txt", "two\n", "second\n\nbody");
    let second = head_at(dir);
    let adapter = fixture.adapter();

    let message = adapter.undo_commit(&second.to_string()).expect("undo");

    assert_eq!(message, "second\n\nbody");
    assert_eq!(head_at(dir), first);
    let status = adapter.status().expect("status");
    assert_eq!(status.staged_files, vec!["a.txt".to_string()]);
    assert!(status.unstaged_files.is_empty());
    assert_eq!(std::fs::read_to_string(dir.join("a.txt")).expect("read a.txt"), "two\n");
}

#[test]
fn undo_moves_the_branch_and_leaves_an_added_file_staged() {
    let fixture = TestRepo::new();
    let dir = fixture.workdir();
    commit_file(dir, "a.txt", "one\n", "first");
    let first = head_at(dir);
    let branch = fixture.current_branch();
    commit_file(dir, "b.txt", "new\n", "add b");
    let adapter = fixture.adapter();

    adapter.undo_commit(&head_at(dir).to_string()).expect("undo");

    assert_eq!(fixture.current_branch(), branch, "HEAD still names the branch");
    assert_eq!(head_at(dir), first, "the branch moved back");
    let status = adapter.status().expect("status");
    assert_eq!(status.staged_files, vec!["b.txt".to_string()], "the index still holds the undone change");
    assert!(status.untracked_files.is_empty());
    assert_eq!(std::fs::read_to_string(dir.join("b.txt")).expect("read b.txt"), "new\n");
}

#[test]
fn a_commit_message_round_trips_every_paragraph() {
    let fixture = TestRepo::new();
    let dir = fixture.workdir();
    commit_file(dir, "a.txt", "one\n", "Fix the parser\n\nIt dropped the last line.\n\nSee #12.");
    let adapter = fixture.adapter();

    assert_eq!(
        adapter.commit_message(&head_at(dir).to_string()),
        Ok("Fix the parser\n\nIt dropped the last line.\n\nSee #12.".to_string())
    );
    assert!(matches!(adapter.commit_message("--all"), Err(DomainError::Unknown(_))));
}

/// `main` gets "main change" and `topic` "topic change" to a.txt, both on top of "first".
/// Returns the branch HEAD is on (`main` here), checked out at its tip.
fn diverged_on_a_txt(dir: &std::path::Path) -> String {
    commit_file(dir, "a.txt", "one\n", "first");
    let main = gix::open(dir).expect("open").head_name().unwrap().expect("on a branch").shorten().to_string();
    git_in(dir, &["checkout", "-b", "topic"]);
    commit_file(dir, "a.txt", "topic\n", "topic change");
    git_in(dir, &["checkout", &main]);
    commit_file(dir, "a.txt", "main\n", "main change");
    main
}

#[test]
fn undo_is_refused_during_a_conflicted_merge_and_with_unmerged_entries() {
    let fixture = TestRepo::new();
    let dir = fixture.workdir();
    diverged_on_a_txt(dir);
    let head = head_at(dir);
    // Conflicts, so git exits non-zero and leaves the merge in progress.
    let merged = fixture_git(dir, &["merge", "topic"]).output().expect("run git merge");
    assert!(!merged.status.success(), "the merge conflicts");
    let merge_head = fixture.repo.git_dir().join("MERGE_HEAD");
    assert!(merge_head.exists());
    let adapter = fixture.adapter();

    assert_eq!(
        adapter.undo_commit(&head.to_string()),
        Err(DomainError::Unknown("Finish or abort the merge first.".to_string()))
    );
    assert_eq!(head_at(dir), head, "the branch tip is unchanged");
    assert!(merge_head.exists(), "the merge is still in progress");

    // Without MERGE_HEAD no operation shows, but the index still has unmerged entries.
    std::fs::remove_file(&merge_head).expect("remove MERGE_HEAD");
    assert_eq!(
        adapter.undo_commit(&head.to_string()),
        Err(DomainError::Unknown("Resolve the conflicts first.".to_string()))
    );
    assert_eq!(head_at(dir), head);
}

#[test]
fn undo_of_a_merge_commit_is_refused() {
    let fixture = TestRepo::new();
    let dir = fixture.workdir();
    let main = diverged_on_a_txt(dir);
    // Take topic's side so the merge commits without a conflict.
    git_in(dir, &["-c", "commit.gpgsign=false", "merge", "--no-ff", "-X", "theirs", "-m", "Merge topic", "topic"]);
    let merge = head_at(dir);
    assert_eq!(fixture.current_branch(), main);

    assert_eq!(
        fixture.adapter().undo_commit(&merge.to_string()),
        Err(DomainError::Unknown("HEAD is a merge commit: undo it from the terminal".to_string()))
    );
    assert_eq!(head_at(dir), merge);
}

#[test]
fn undo_of_the_first_commit_is_refused() {
    let fixture = TestRepo::new();
    let dir = fixture.workdir();
    commit_file(dir, "a.txt", "one\n", "first");
    let first = head_at(dir);

    let result = fixture.adapter().undo_commit(&first.to_string());

    assert!(
        matches!(&result, Err(DomainError::Unknown(text)) if text.contains("first commit")),
        "{result:?}"
    );
    assert_eq!(head_at(dir), first);
}

#[test]
fn undo_and_amend_refuse_when_head_is_not_the_one_expected() {
    let fixture = TestRepo::new();
    let dir = fixture.workdir();
    commit_file(dir, "a.txt", "one\n", "first");
    let first = head_at(dir);
    commit_file(dir, "a.txt", "two\n", "second");
    let second = head_at(dir);
    // A staged change an amend would take, had it run.
    std::fs::write(dir.join("b.txt"), "new\n").expect("write b.txt");
    git_in(dir, &["add", "b.txt"]);
    let adapter = fixture.adapter();
    let moved = Err(DomainError::HeadMoved {
        expected: first.to_string(),
        actual: second.to_string(),
    });

    assert_eq!(adapter.undo_commit(&first.to_string()), moved);
    assert_eq!(adapter.amend("rewritten", &first.to_string()), moved.map(|_: String| ()));

    assert_eq!(head_at(dir), second);
    assert_eq!(head_message(dir), "second");
    assert_eq!(adapter.status().expect("status").staged_files, vec!["b.txt".to_string()]);
}

#[test]
fn undo_and_amend_before_the_first_commit_refuse_without_panicking() {
    let fixture = TestRepo::new();
    let adapter = fixture.adapter();
    let moved = Err(DomainError::HeadMoved {
        expected: "abc".to_string(),
        actual: String::new(),
    });

    assert_eq!(adapter.undo_commit("abc"), moved);
    assert_eq!(adapter.amend("first", "abc"), moved.map(|_: String| ()));
}

#[test]
fn amend_rewrites_the_message_and_takes_staged_changes() {
    let fixture = TestRepo::new();
    let dir = fixture.workdir();
    commit_file(dir, "a.txt", "one\n", "first");
    let first = head_at(dir);
    commit_file(dir, "a.txt", "two\n", "second");
    let second = head_at(dir);
    std::fs::write(dir.join("b.txt"), "new\n").expect("write b.txt");
    git_in(dir, &["add", "b.txt"]);
    let adapter = fixture.adapter();

    adapter
        .amend("rewritten\n\nwith a body", &second.to_string())
        .expect("amend");

    let amended = head_at(dir);
    assert_ne!(amended, second);
    let log = adapter.log(Some(1)).expect("log");
    assert_eq!(log[0].id, amended.to_string());
    assert_eq!(log[0].parent_ids, vec![first.to_string()]);
    assert_eq!(head_message(dir), "rewritten\n\nwith a body");
    let status = adapter.status().expect("status");
    assert!(status.staged_files.is_empty(), "b.txt went into the amended commit");
    assert!(status.untracked_files.is_empty());
}

#[test]
fn amend_with_a_blank_message_does_not_move_head() {
    let fixture = TestRepo::new();
    let dir = fixture.workdir();
    commit_file(dir, "a.txt", "one\n", "first");
    let first = head_at(dir);

    let result = fixture.adapter().amend(" \n\t", &first.to_string());

    assert_eq!(
        result,
        Err(DomainError::Unknown(BLANK_COMMIT_MESSAGE.to_string()))
    );
    assert_eq!(head_at(dir), first);
}

#[test]
fn line_counts_cover_staged_unstaged_and_untracked() {
    let fixture = TestRepo::new();
    fixture.commit("initial", &[("a.txt", "a1\na2\n"), ("b.txt", "b1\nb2\n"), ("c.txt", "c1\n")], 0);
    fixture.stage_and_write(&[("a.txt", "a1\na2\n"), ("b.txt", "b1\nb2\n"), ("c.txt", "c1\n")]);
    fixture.write_file("a.txt", "a1\na2\na3\na4\n");
    git_in(fixture.workdir(), &["add", "a.txt"]);
    git_in(fixture.workdir(), &["mv", "c.txt", "d.txt"]);
    fixture.write_file("b.txt", "b1\nb2\nb3\n");
    fixture.write_file("new.txt", "n1\nn2\nn3\nn4\n");
    fixture.write_file("no_final_newline.txt", "x\ny");
    std::fs::write(fixture.workdir().join("blob.bin"), b"ab\0cd").expect("write binary file");
    std::fs::write(fixture.workdir().join("empty.txt"), b"").expect("write empty file");

    let untracked = fixture.adapter().status().expect("status").untracked_files;
    let counts = fixture.adapter().line_counts(&untracked).expect("line counts");

    assert_eq!(counts.staged["a.txt"], Some((2, 0)));
    assert_eq!(counts.staged["d.txt"], Some((0, 0)), "a staged rename counts under its new path");
    assert!(!counts.staged.contains_key("c.txt"));
    assert_eq!(counts.unstaged["b.txt"], Some((1, 0)));
    assert_eq!(counts.untracked["new.txt"], Some((4, 0)));
    assert_eq!(counts.untracked["no_final_newline.txt"], Some((2, 0)));
    assert_eq!(counts.untracked["blob.bin"], None);
    assert_eq!(counts.untracked["empty.txt"], Some((0, 0)));
}

#[test]
fn line_counts_never_write_the_index_of_a_stat_dirty_worktree() {
    let fixture = TestRepo::new();
    fixture.commit("initial", &[("a.txt", "a1\n"), ("b.txt", "b1\n")], 0);
    // The index is written before the files, so its stat data is stale for both: a
    // refreshing diff would rewrite `.git/index` (taking `index.lock`) to record new stat data.
    fixture.stage_and_write(&[("a.txt", "a1\n"), ("b.txt", "b1\n")]);
    fixture.write_file("b.txt", "b1\nb2\n");
    let index = fixture.repo.git_dir().join("index");
    let modified = || std::fs::metadata(&index).and_then(|meta| meta.modified()).expect("index mtime");
    let (mtime, bytes) = (modified(), std::fs::read(&index).expect("read index"));

    let counts = fixture.adapter().line_counts(&[]).expect("line counts");

    assert_eq!(counts.unstaged["b.txt"], Some((1, 0)), "a real edit still counts");
    assert_eq!(modified(), mtime, ".git/index was rewritten");
    let after = std::fs::read(&index).expect("read index");
    assert_eq!(after.len(), bytes.len(), ".git/index changed length");
    assert!(after == bytes, ".git/index changed");
}

#[test]
fn line_counts_of_an_unborn_branch_compare_the_index_with_the_empty_tree() {
    let fixture = TestRepo::new();
    fixture.write_file("a.txt", "a1\na2\n");
    git_in(fixture.workdir(), &["add", "a.txt"]);

    let counts = fixture.adapter().line_counts(&[]).expect("line counts");

    assert_eq!(counts.staged["a.txt"], Some((2, 0)));
}

#[test]
fn line_counts_of_a_repository_with_no_changes_are_empty() {
    let fixture = TestRepo::new();
    fixture.commit("initial", &[("a.txt", "a\n")], 0);
    fixture.stage_and_write(&[("a.txt", "a\n")]);

    assert_eq!(fixture.adapter().line_counts(&[]).expect("line counts"), core_domain::LineCounts::default());
}

// ── Remotes, publish and force push ───────────────────────────────────────

/// The commit `reference` points at in the repository at `dir`.
fn tip_of(dir: &std::path::Path, reference: &str) -> String {
    run_git_stdout(dir.to_str().expect("utf-8 path"), &["rev-parse", reference]).expect("rev-parse")
}

/// A clone of a fresh `origin` with one commit, which may push onto origin's checked-out branch.
fn origin_and_clone() -> (TestRepo, tempfile::TempDir) {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    // A non-bare checkout refuses a push onto the branch it has checked out.
    git_in(origin.workdir(), &["config", "receive.denyCurrentBranch", "ignore"]);
    let dest = cloned_from(&origin);
    (origin, dest)
}

fn amend_head(dir: &std::path::Path, message: &str) {
    git_in(dir, &["-c", "commit.gpgsign=false", "commit", "--amend", "-m", message]);
}

#[test]
fn remotes_lists_each_remote_by_name() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("a.txt", "one\n")], 0);
    assert_eq!(fixture.adapter().remotes().expect("no remotes"), Vec::<String>::new());

    let elsewhere = tempfile::tempdir().expect("bare remote");
    git_in(elsewhere.path(), &["init", "--bare"]);
    let url = elsewhere.path().to_str().expect("utf-8 remote");
    git_in(fixture.workdir(), &["remote", "add", "origin", url]);
    git_in(fixture.workdir(), &["remote", "add", "upstream", url]);

    assert_eq!(fixture.adapter().remotes().expect("remotes"), vec!["origin".to_string(), "upstream".to_string()]);
}

#[test]
fn history_roots_change_with_the_log_and_with_nothing_else() {
    let repo = TestRepo::new();
    repo.commit("first", &[("a.txt", "one\n")], 0);
    let dir = repo.workdir();
    let roots = || repo.adapter().history_roots().expect("roots").expect("known");
    let first = roots();
    let head = head_at(dir).to_string();
    assert_eq!((first.tips.as_slice(), first.head.as_deref()), ([head.clone()].as_slice(), Some(head.as_str())));

    // Another name for the same commit, an edited file and a remote's branch read the same log.
    git_in(dir, &["branch", "twin"]);
    git_in(dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    std::fs::write(dir.join("a.txt"), "two\n").expect("edit");
    assert_eq!(roots(), first);

    commit_file(dir, "b.txt", "b\n", "second");
    let second = roots();
    assert_ne!(second, first, "a commit");
    assert_eq!(second.tips.len(), 2, "and the twin stays behind");

    git_in(dir, &["checkout", "-f", "twin"]);
    let switched = roots();
    assert_eq!(switched.tips, second.tips);
    assert_ne!(switched, second, "the checked-out commit is kept in the log, so it counts");

    git_in(dir, &["branch", "-D", "main"]);
    assert_eq!(roots(), first, "the second commit is on no branch now");
}

#[test]
fn history_roots_of_an_empty_repository_and_of_a_shallow_clone() {
    let origin = TestRepo::new();
    assert_eq!(origin.adapter().history_roots().expect("roots"), Some(Default::default()));

    origin.commit("first", &[("a.txt", "one\n")], 0);
    commit_file(origin.workdir(), "b.txt", "b\n", "second");
    let parent = tempfile::tempdir().expect("temp dir");
    let from = format!("file://{}", origin.workdir().display().to_string().replace('\\', "/"));
    git_in(parent.path(), &["clone", "--depth", "1", &from, "shallow"]);
    let clone = parent.path().join("shallow");
    let adapter = GitoxideAdapter::new(clone.to_str().expect("utf-8 path"));
    let cut = adapter.history_roots().expect("roots").expect("known");
    assert_eq!(cut.shallow, vec![head_at(&clone).to_string()]);

    git_in(&clone, &["fetch", "--unshallow"]);
    let whole = adapter.history_roots().expect("roots").expect("known");
    assert_eq!((whole.tips, whole.shallow), (cut.tips, vec![]), "older commits arrived under the same tips");
}

/// Read without git, so held against what git says: a remote with an address or without, in order.
#[test]
fn remotes_are_the_ones_git_lists() {
    let repo = TestRepo::new();
    for (key, value) in [("remote.zeta.url", "https://example.com/z"), ("remote.alpha.prune", "true"), ("remote.my.fork.url", "../fork")] {
        git_in(repo.workdir(), &["config", key, value]);
    }
    let output = fixture_git(repo.workdir(), &["remote"]).output().expect("git remote");
    let listed: Vec<String> = String::from_utf8_lossy(&output.stdout).lines().map(str::to_string).collect();
    assert_eq!(listed.len(), 3, "{listed:?}");
    assert_eq!(repo.adapter().remotes().expect("remotes"), listed);
}

#[test]
fn publish_pushes_head_and_sets_the_upstream() {
    let (origin, dest) = origin_and_clone();
    git_in(dest.path(), &["checkout", "-b", "topic"]);
    commit_file(dest.path(), "b.txt", "two\n", "on topic");
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    assert_eq!(adapter.status().expect("status").tracking, None);

    adapter.publish("origin").expect("publish");

    let tracking = adapter.status().expect("status").tracking.expect("upstream");
    assert_eq!(tracking.upstream, "origin/topic");
    assert_eq!((tracking.ahead, tracking.behind), (0, 0));
    assert_eq!(tip_of(origin.workdir(), "refs/heads/topic"), head_at(dest.path()).to_string());
}

#[test]
fn publish_as_sends_a_branch_under_another_name_and_tracks_it() {
    let (origin, dest) = origin_and_clone();
    let main = origin.head_branch();
    git_in(dest.path(), &["checkout", "-b", "topic"]);
    commit_file(dest.path(), "b.txt", "two\n", "on topic");
    let topic_tip = head_at(dest.path()).to_string();
    // Not the branch checked out: any local branch can be sent.
    git_in(dest.path(), &["checkout", &main]);
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));

    adapter.publish_as("topic", "origin", "feature/renamed").expect("publish as");

    assert_eq!(tip_of(origin.workdir(), "refs/heads/feature/renamed"), topic_tip);
    git_in(dest.path(), &["checkout", "topic"]);
    let tracking = adapter.status().expect("status").tracking.expect("upstream");
    assert_eq!(tracking.upstream, "origin/feature/renamed");
    assert_eq!((tracking.ahead, tracking.behind), (0, 0));
}

#[test]
fn publish_as_never_replaces_a_remote_branch_that_has_other_commits() {
    let (origin, dest) = origin_and_clone();
    let main = origin.head_branch();
    let was = tip_of(origin.workdir(), &format!("refs/heads/{main}"));
    git_in(dest.path(), &["checkout", "--orphan", "apart"]);
    commit_file(dest.path(), "c.txt", "apart\n", "unrelated");
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));

    assert!(adapter.publish_as("apart", "origin", &main).is_err());

    assert_eq!(tip_of(origin.workdir(), &format!("refs/heads/{main}")), was, "the remote branch is as it was");
    assert_eq!(adapter.status().expect("status").tracking, None);
}

#[test]
fn publish_as_refuses_empty_or_option_like_names() {
    let (_origin, dest) = origin_and_clone();
    git_in(dest.path(), &["checkout", "-b", "topic"]);
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));

    for (branch, remote, name) in [("", "origin", "x"), ("-f", "origin", "x"), ("topic", "--mirror", "x"), ("topic", "origin", ""), ("topic", "origin", "--delete")] {
        assert!(adapter.publish_as(branch, remote, name).is_err(), "{branch:?} {remote:?} {name:?}");
    }
    assert_eq!(adapter.status().expect("status").tracking, None, "nothing was published");
}

#[test]
fn unset_upstream_stops_tracking_and_leaves_the_remote_alone() {
    let (origin, dest) = origin_and_clone();
    let main = origin.head_branch();
    let was = tip_of(origin.workdir(), &format!("refs/heads/{main}"));
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    assert!(adapter.status().expect("status").tracking.is_some());

    adapter.unset_upstream(&main).expect("stop tracking");

    assert_eq!(adapter.status().expect("status").tracking, None);
    assert_eq!(tip_of(origin.workdir(), &format!("refs/heads/{main}")), was);
    assert!(adapter.unset_upstream("").is_err());
    assert!(adapter.unset_upstream("--delete").is_err());
}

#[test]
fn publish_refuses_an_option_like_remote() {
    let (_origin, dest) = origin_and_clone();
    git_in(dest.path(), &["checkout", "-b", "topic"]);
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));

    for remote in ["", "--mirror", "-u"] {
        assert!(adapter.publish(remote).is_err(), "{remote:?}");
    }
    assert_eq!(adapter.status().expect("status").tracking, None, "nothing was published");
}

#[test]
fn publish_and_force_push_refuse_a_detached_head() {
    let (_origin, dest) = origin_and_clone();
    commit_file(dest.path(), "a.txt", "two
", "from the clone");
    git_in(dest.path(), &["checkout", "--detach"]);
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));

    assert_eq!(adapter.publish("origin"), Err(DomainError::Unknown(DETACHED_HEAD_CANNOT_BE_PUSHED.to_string())));
    assert_eq!(adapter.force_push("origin/main"), Err(DomainError::Unknown(DETACHED_HEAD_CANNOT_BE_PUSHED.to_string())));
}

#[test]
fn set_upstream_tracks_an_existing_remote_branch() {
    let (_origin, dest) = origin_and_clone();
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    let remote_head = adapter.status().expect("status").tracking.expect("clone tracks origin").upstream;
    git_in(dest.path(), &["checkout", "-b", "topic"]);
    assert_eq!(adapter.status().expect("status").tracking, None);

    adapter.set_upstream("topic", &remote_head).expect("set upstream");

    let tracking = adapter.status().expect("status").tracking.expect("upstream");
    assert_eq!(tracking.upstream, remote_head);
}

#[test]
fn set_upstream_refuses_empty_or_option_like_names() {
    let (_origin, dest) = origin_and_clone();
    git_in(dest.path(), &["checkout", "-b", "topic"]);
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));

    for (branch, upstream) in [("", "origin/x"), ("-f", "origin/x"), ("topic", ""), ("topic", "--unset-upstream")] {
        assert!(adapter.set_upstream(branch, upstream).is_err(), "{branch:?} {upstream:?}");
    }
    assert_eq!(adapter.status().expect("status").tracking, None, "no upstream was set");
}

#[test]
fn force_push_replaces_a_diverged_remote_branch() {
    let (origin, dest) = origin_and_clone();
    let branch = origin.head_branch();
    commit_file(dest.path(), "a.txt", "two\n", "from the clone");
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    adapter.push().expect("push");
    amend_head(dest.path(), "from the clone, amended");
    let tracking = adapter.status().expect("status").tracking.expect("upstream");
    assert_eq!((tracking.ahead, tracking.behind), (1, 1), "diverged");

    let guard = adapter.force_push(&format!("origin/{branch}")).expect("force push");

    assert_eq!(tip_of(origin.workdir(), &format!("refs/heads/{branch}")), head_at(dest.path()).to_string());
    // The clone has a reflog, so the guard depends only on the installed git.
    let installed = parse_git_version(&run_git_stdout(".", &["version"]).expect("git version"));
    let expected = if installed.is_some_and(|version| version >= (2, 30)) {
        core_domain::ForceGuard::LeaseAndIncludes
    } else {
        core_domain::ForceGuard::LeaseOnly
    };
    assert_eq!(guard, expected);
}

#[test]
fn amending_a_pushed_commit_reads_as_rewritten_locally() {
    let (_origin, dest) = origin_and_clone();
    commit_file(dest.path(), "a.txt", "two\n", "from the clone");
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    adapter.push().expect("push");
    let tracking = adapter.status().expect("status").tracking.expect("upstream");
    assert!(!tracking.rewritten_locally, "level with the upstream: nothing rewritten");

    amend_head(dest.path(), "from the clone, amended");

    let tracking = adapter.status().expect("status").tracking.expect("upstream");
    assert_eq!((tracking.ahead, tracking.behind), (1, 1), "diverged");
    assert!(tracking.rewritten_locally, "the upstream tip is in the branch's reflog");
}

#[test]
fn a_colleagues_push_fetched_under_a_new_commit_is_not_rewritten_locally() {
    let (origin, dest) = origin_and_clone();
    origin.commit("theirs", &[("a.txt", "theirs\n")], 120);
    git_in(dest.path(), &["fetch"]);
    commit_file(dest.path(), "b.txt", "mine\n", "mine");
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));

    let tracking = adapter.status().expect("status").tracking.expect("upstream");

    assert_eq!((tracking.ahead, tracking.behind), (1, 1), "diverged");
    assert!(!tracking.rewritten_locally, "the branch never held the colleague's commit");
}

#[test]
fn force_push_refuses_when_the_remote_moved_since_the_last_fetch() {
    let (origin, dest) = origin_and_clone();
    let branch = origin.head_branch();
    commit_file(dest.path(), "a.txt", "two\n", "A");
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    adapter.push().expect("push A");
    // Someone else pushes B; the clone never fetches it.
    let b = origin.commit("B", &[("a.txt", "three\n")], 120);
    amend_head(dest.path(), "A, amended");

    let error = adapter.force_push(&format!("origin/{branch}")).expect_err("the lease refuses");

    match error {
        DomainError::Unknown(message) => assert!(message.contains("stale info"), "{message}"),
        other => panic!("expected git's message, got {other:?}"),
    }
    assert_eq!(tip_of(origin.workdir(), &format!("refs/heads/{branch}")), b.to_string(), "B is still there");
}

#[test]
fn force_push_sends_only_the_current_branch_whatever_push_default_says() {
    let (origin, dest) = origin_and_clone();
    let branch = origin.head_branch();
    let first = origin.head_commit();
    git_in(origin.workdir(), &["branch", "other"]);
    git_in(dest.path(), &["fetch"]);
    git_in(dest.path(), &["branch", "other", "origin/other"]);
    commit_file(dest.path(), "a.txt", "two\n", "A");
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    adapter.push().expect("push A");
    amend_head(dest.path(), "A, amended");
    // origin's `other` moves on; the clone fetches it, so its own `other` is behind but the
    // lease on `other` would pass.
    let moved = origin.commit_to("refs/heads/other", "other moves on", &[("o.txt", "o\n")], first, 60);
    git_in(dest.path(), &["fetch"]);
    git_in(dest.path(), &["config", "push.default", "matching"]);

    adapter.force_push(&format!("origin/{branch}")).expect("force push");

    assert_eq!(tip_of(origin.workdir(), "refs/heads/other"), moved.to_string(), "other is untouched");
    assert_eq!(tip_of(origin.workdir(), &format!("refs/heads/{branch}")), head_at(dest.path()).to_string());
}

#[test]
fn force_push_refuses_when_the_upstream_is_not_the_one_the_dialog_named() {
    let (origin, dest) = origin_and_clone();
    let branch = origin.head_branch();
    commit_file(dest.path(), "a.txt", "two\n", "A");
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    adapter.push().expect("push A");
    let pushed = tip_of(origin.workdir(), &format!("refs/heads/{branch}"));
    amend_head(dest.path(), "A, amended");

    let refused = adapter.force_push("origin/elsewhere");

    assert_eq!(refused, Err(DomainError::Unknown(UPSTREAM_CHANGED.to_string())));
    assert_eq!(
        UPSTREAM_CHANGED,
        "The branch's upstream changed while this was open, so nothing was pushed."
    );
    assert_eq!(tip_of(origin.workdir(), &format!("refs/heads/{branch}")), pushed, "the remote is unchanged");

    // A branch with no upstream at all is refused the same way.
    git_in(dest.path(), &["checkout", "-b", "topic"]);
    assert_eq!(adapter.force_push("origin/topic"), Err(DomainError::Unknown(UPSTREAM_CHANGED.to_string())));
}

#[test]
fn the_git_version_is_read_from_every_known_form() {
    assert_eq!(parse_git_version("git version 2.47.1.windows.2"), Some((2, 47)));
    assert_eq!(parse_git_version("git version 2.39.3 (Apple Git-146)"), Some((2, 39)));
    assert_eq!(parse_git_version("git version 2.30.0\n"), Some((2, 30)));
    assert_eq!(parse_git_version("git version 3.0"), Some((3, 0)));
    assert_eq!(parse_git_version("not git"), None);
    assert_eq!(parse_git_version("git version two"), None);
    assert_eq!(parse_git_version(""), None);
}

#[test]
fn the_includes_check_needs_git_2_30_and_a_reflog() {
    use core_domain::ForceGuard::{LeaseAndIncludes, LeaseOnly};
    assert_eq!(force_guard(Some((2, 30)), true), LeaseAndIncludes);
    assert_eq!(force_guard(Some((3, 0)), true), LeaseAndIncludes);
    assert_eq!(force_guard(Some((2, 29)), true), LeaseOnly);
    assert_eq!(force_guard(Some((1, 99)), true), LeaseOnly);
    assert_eq!(force_guard(Some((2, 47)), false), LeaseOnly);
    assert_eq!(force_guard(None, true), LeaseOnly, "an unreadable version is not trusted");
}

/// `a.txt` goes one → two → three, one commit each; returns the id of the "two" commit.
fn history_of_three_edits(fixture: &TestRepo) -> String {
    commit_file(fixture.workdir(), "a.txt", "one\n", "one");
    commit_file(fixture.workdir(), "b.txt", "b\n", "add b");
    let middle = head_at(fixture.workdir()).to_string();
    commit_file(fixture.workdir(), "a.txt", "two\n", "two");
    middle
}

#[test]
fn revert_records_the_inverse_commit() {
    let fixture = TestRepo::new();
    let middle = history_of_three_edits(&fixture);
    let before = head_at(fixture.workdir());
    let adapter = fixture.adapter();

    adapter.revert(&middle).expect("revert");

    assert!(!fixture.workdir().join("b.txt").exists(), "the reverted commit's file is gone again");
    assert_eq!(fixture.read_file("a.txt").as_deref(), Some("two\n"), "later work is kept");
    assert_ne!(head_at(fixture.workdir()), before, "a new commit was recorded");
    let log = adapter.log(None).expect("log");
    assert!(log[0].message.starts_with("Revert \""), "subject: {:?}", log[0].message);
    assert_eq!(adapter.status().expect("status").operation, None);
}

#[test]
fn revert_refuses_anything_but_a_hex_commit_id() {
    let fixture = TestRepo::new();
    history_of_three_edits(&fixture);
    let adapter = fixture.adapter();

    assert!(adapter.revert("HEAD").is_err());
    assert!(adapter.revert("--abort").is_err());
}

#[test]
fn a_conflicting_revert_leaves_the_revert_in_progress() {
    let fixture = TestRepo::new();
    commit_file(fixture.workdir(), "a.txt", "one\n", "one");
    commit_file(fixture.workdir(), "a.txt", "two\n", "two");
    let middle = head_at(fixture.workdir()).to_string();
    commit_file(fixture.workdir(), "a.txt", "three\n", "three");
    let adapter = fixture.adapter();

    assert!(adapter.revert(&middle).is_err(), "git reports the conflict");

    let status = adapter.status().expect("status");
    assert_eq!(status.operation, Some(core_domain::RepoOperation::Revert));
    assert_eq!(status.conflicted_files, vec!["a.txt".to_string()]);
}

fn head_id_text(dir: &std::path::Path) -> String {
    head_at(dir).to_string()
}

/// Both texts, an absent side read as empty.
fn text_of(texts: core_domain::DiffTexts) -> (String, String) {
    let (left, right) = sides_of(texts);
    (left.unwrap_or_default(), right.unwrap_or_default())
}

/// Both texts, `None` for a side that does not exist.
fn sides_of(texts: core_domain::DiffTexts) -> (Option<String>, Option<String>) {
    match texts {
        core_domain::DiffTexts::Text { left, right } => (left, right),
        other => panic!("expected text, got {other:?}"),
    }
}

fn commit_source(id: &str, path: &str) -> core_domain::DiffSource {
    core_domain::DiffSource::Commit { id: id.to_string(), path: path.to_string() }
}

fn file_source(path: &str, place: FileDisposition) -> core_domain::DiffSource {
    core_domain::DiffSource::File { path: path.to_string(), place }
}

#[test]
fn diff_texts_cover_new_deleted_and_renamed() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    std::fs::write(dir.join("d.txt"), "gone\n").unwrap();
    commit_file(&dir, "a.txt", "one\ntwo\nthree\nfour\nfive\n", "first");
    git_in(&dir, &["-c", "commit.gpgsign=false", "add", "d.txt"]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-m", "second"]);
    let root = head_id_text(&dir);
    std::fs::write(dir.join("n.txt"), "new\n").unwrap();
    git_in(&dir, &["add", "n.txt"]);
    git_in(&dir, &["rm", "-q", "d.txt"]);
    git_in(&dir, &["mv", "a.txt", "b.txt"]);
    std::fs::write(dir.join("b.txt"), "one\ntwo\nTHREE\nfour\nfive\n").unwrap();
    git_in(&dir, &["add", "b.txt"]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-m", "third"]);
    let id = head_id_text(&dir);
    let adapter = repo.adapter();

    let added = adapter.diff_texts(&commit_source(&id, "n.txt")).unwrap();
    assert_eq!(sides_of(added), (None, Some("new\n".to_string())), "an added file has no left");
    let deleted = adapter.diff_texts(&commit_source(&id, "d.txt")).unwrap();
    assert_eq!(sides_of(deleted), (Some("gone\n".to_string()), None), "a deleted file has no right");
    let renamed = adapter.diff_texts(&commit_source(&id, "b.txt")).unwrap();
    assert_eq!(
        text_of(renamed),
        ("one\ntwo\nthree\nfour\nfive\n".to_string(), "one\ntwo\nTHREE\nfour\nfive\n".to_string())
    );
    // A root commit has no parent: its left side is empty.
    let first_root = String::from_utf8(
        super::command::git_output(dir.to_str().unwrap(), &["rev-list", "--max-parents=0", "HEAD"])
            .unwrap()
            .stdout,
    )
    .unwrap();
    let first_root = first_root.trim();
    assert_ne!(first_root, root);
    let from_root = adapter.diff_texts(&commit_source(first_root, "a.txt")).unwrap();
    assert_eq!(sides_of(from_root), (None, Some("one\ntwo\nthree\nfour\nfive\n".to_string())));
}

#[test]
fn patch_kinds_from_a_commit() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    std::fs::write(dir.join("d.txt"), "gone\n").unwrap();
    std::fs::write(dir.join("m.txt"), "before\n").unwrap();
    git_in(&dir, &["add", "d.txt", "m.txt"]);
    commit_file(&dir, "a.txt", "one\ntwo\nthree\nfour\nfive\n", "first");
    std::fs::write(dir.join("n.txt"), "new\n").unwrap();
    git_in(&dir, &["add", "n.txt"]);
    git_in(&dir, &["rm", "-q", "d.txt"]);
    std::fs::write(dir.join("m.txt"), "after\n").unwrap();
    git_in(&dir, &["add", "m.txt"]);
    git_in(&dir, &["mv", "a.txt", "b.txt"]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-m", "second"]);
    let id = head_id_text(&dir);

    let patches = repo.adapter().commit_patch(&id).unwrap();
    let kind = |path: &str| {
        let patch = patches.iter().find(|patch| patch.path == path).unwrap_or_else(|| panic!("{path} in {patches:?}"));
        (patch.kind, patch.old_path.clone())
    };
    assert_eq!(kind("n.txt"), (core_domain::ChangeKind::Added, None));
    assert_eq!(kind("d.txt"), (core_domain::ChangeKind::Deleted, None));
    assert_eq!(kind("m.txt"), (core_domain::ChangeKind::Modified, None));
    assert_eq!(kind("b.txt"), (core_domain::ChangeKind::Renamed, Some("a.txt".to_string())));
    assert_eq!(patches.len(), 4, "{patches:?}");
}

#[test]
fn an_empty_file_is_not_an_absent_side() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "e.txt", "", "first");
    std::fs::write(dir.join("e.txt"), "now\n").unwrap();
    std::fs::write(dir.join("u.txt"), "").unwrap();
    commit_file(&dir, "s.txt", "staged\n", "second");
    std::fs::write(dir.join("s.txt"), "").unwrap();
    git_in(&dir, &["add", "s.txt"]);
    std::fs::remove_file(dir.join("s.txt")).unwrap();
    let adapter = repo.adapter();

    let empty_left = adapter.diff_texts(&file_source("e.txt", FileDisposition::Unstaged)).unwrap();
    assert_eq!(sides_of(empty_left), (Some(String::new()), Some("now\n".to_string())));
    let untracked = adapter.diff_texts(&file_source("u.txt", FileDisposition::Untracked)).unwrap();
    assert_eq!(sides_of(untracked), (None, Some(String::new())), "an untracked file has no left");
    let gone = adapter.diff_texts(&file_source("s.txt", FileDisposition::Unstaged)).unwrap();
    assert_eq!(sides_of(gone), (Some(String::new()), None), "deleted from the disk: no right");
}

/// Starting git is what a file switch in the Diff window waits for, about 0.1 s each on Windows.
#[test]
fn diff_texts_start_git_once_for_each_side() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "one\n", "first");
    commit_file(&dir, "gone.txt", "gone\n", "second");
    std::fs::write(dir.join("a.txt"), "two\n").unwrap();
    std::fs::write(dir.join("n.txt"), "new\n").unwrap();
    git_in(&dir, &["rm", "-q", "gone.txt"]);
    git_in(&dir, &["add", "."]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-m", "third"]);
    let id = head_id_text(&dir);
    std::fs::write(dir.join("a.txt"), "three\n").unwrap();
    git_in(&dir, &["add", "a.txt"]);
    std::fs::write(dir.join("a.txt"), "four\n").unwrap();
    let adapter = repo.adapter();
    let gits = |source: core_domain::DiffSource| {
        let before = super::command::started_in(&adapter.repo_path);
        let sides = sides_of(adapter.diff_texts(&source).unwrap());
        (sides, super::command::started_in(&adapter.repo_path) - before)
    };
    let text = |text: &str| Some(text.to_string());

    assert_eq!(gits(commit_source(&id, "a.txt")), ((text("one\n"), text("two\n")), 2));
    assert_eq!(gits(commit_source(&id, "gone.txt")), ((text("gone\n"), None), 1));
    // One more for a new file: git says whether it was renamed.
    assert_eq!(gits(commit_source(&id, "n.txt")), ((None, text("new\n")), 2));
    assert_eq!(gits(file_source("a.txt", FileDisposition::Staged)), ((text("two\n"), text("three\n")), 2));
    assert_eq!(gits(file_source("a.txt", FileDisposition::Unstaged)), ((text("three\n"), text("four\n")), 1));
}

#[test]
fn diff_texts_of_a_shallow_clones_oldest_commit_have_no_left() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "one\n", "first");
    commit_file(&dir, "a.txt", "two\n", "second");
    let id = head_id_text(&dir);
    let parent = tempfile::tempdir().unwrap();
    let from = format!("file://{}", dir.to_str().unwrap().replace('\\', "/"));
    git_in(parent.path(), &["clone", "--depth", "1", &from, "shallow"]);
    let adapter = super::GitoxideAdapter::new(parent.path().join("shallow").to_str().unwrap());

    let texts = adapter.diff_texts(&commit_source(&id, "a.txt")).unwrap();
    assert_eq!(sides_of(texts), (None, Some("two\n".to_string())));
}

/// `left` with `patch`'s hunks applied, line for line, as the window aligns them: `None` when a
/// hunk's removed or context lines are not the left text's at its old range.
fn apply_hunks(left: &str, patch: &Patch) -> Option<Vec<String>> {
    let left: Vec<&str> = left.lines().collect();
    let mut out = Vec::new();
    let mut at = 0usize;
    for hunk in &patch.hunks {
        let ranges = hunk.ranges()?;
        // A range of no lines names the line before it.
        let start = if ranges.old_lines == 0 { ranges.old_start as usize } else { ranges.old_start as usize - 1 };
        if start < at || start > left.len() {
            return None;
        }
        out.extend(left[at..start].iter().map(|line| line.to_string()));
        at = start;
        for line in &hunk.lines {
            match line.kind {
                core_domain::DiffLineKind::Added => out.push(line.text.clone()),
                kind => {
                    if left.get(at) != Some(&line.text.as_str()) {
                        return None;
                    }
                    at += 1;
                    if kind == core_domain::DiffLineKind::Context {
                        out.push(line.text.clone());
                    }
                }
            }
        }
    }
    out.extend(left[at..].iter().map(|line| line.to_string()));
    Some(out)
}

/// The window's two texts and the Diff pane's patch for the same file agree: the hunks turn
/// the left text into the right one.
fn assert_texts_fit_patch(texts: core_domain::DiffTexts, patch: &Patch) {
    let (left, right) = text_of(texts);
    let right: Vec<String> = right.lines().map(str::to_string).collect();
    assert_eq!(apply_hunks(&left, patch), Some(right), "{patch:?} on {left:?}");
}

#[test]
fn diff_texts_of_a_staged_rename_fit_its_patch() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "one\ntwo\nthree\nfour\nfive\n", "first");
    git_in(&dir, &["mv", "a.txt", "b.txt"]);
    std::fs::write(dir.join("b.txt"), "one\ntwo\nTHREE\nfour\nfive\n").unwrap();
    git_in(&dir, &["add", "b.txt"]);
    let adapter = repo.adapter();

    let patch = adapter.file_patch("b.txt", FileDisposition::Staged).unwrap();
    let texts = adapter.diff_texts(&file_source("b.txt", FileDisposition::Staged)).unwrap();
    assert_texts_fit_patch(texts, &patch);
}

#[test]
fn diff_texts_of_a_committed_rename_fit_its_patch_whatever_diff_renames_says() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "one\ntwo\nthree\nfour\nfive\n", "first");
    git_in(&dir, &["mv", "a.txt", "b.txt"]);
    std::fs::write(dir.join("b.txt"), "one\ntwo\nTHREE\nfour\nfive\n").unwrap();
    git_in(&dir, &["add", "b.txt"]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-m", "rename"]);
    let id = head_id_text(&dir);
    let adapter = repo.adapter();

    for renames in ["true", "false", "copies"] {
        git_in(&dir, &["config", "diff.renames", renames]);
        let patches = adapter.commit_patch(&id).unwrap();
        let patch = patches.iter().find(|patch| patch.path == "b.txt").expect("b.txt in the commit");
        let texts = adapter.diff_texts(&commit_source(&id, "b.txt")).unwrap();
        assert_texts_fit_patch(texts, patch);
    }
}

#[test]
fn diff_texts_reads_index_and_disk() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "head\n", "first");
    std::fs::write(dir.join("a.txt"), "index\n").unwrap();
    git_in(&dir, &["add", "a.txt"]);
    std::fs::write(dir.join("a.txt"), "disk\n").unwrap();
    std::fs::write(dir.join("u.txt"), "loose\n").unwrap();
    let adapter = repo.adapter();

    let unstaged = adapter.diff_texts(&file_source("a.txt", FileDisposition::Unstaged)).unwrap();
    assert_eq!(text_of(unstaged), ("index\n".to_string(), "disk\n".to_string()));
    let staged = adapter.diff_texts(&file_source("a.txt", FileDisposition::Staged)).unwrap();
    assert_eq!(text_of(staged), ("head\n".to_string(), "index\n".to_string()));
    let untracked = adapter.diff_texts(&file_source("u.txt", FileDisposition::Untracked)).unwrap();
    assert_eq!(text_of(untracked), (String::new(), "loose\n".to_string()));
}

#[test]
fn diff_texts_says_binary_and_too_large() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "text\n", "first");
    std::fs::write(dir.join("bin.dat"), b"ab\0cd").unwrap();
    std::fs::write(dir.join("big.txt"), vec![b'x'; 4 * 1024 * 1024 + 1]).unwrap();
    let adapter = repo.adapter();

    let binary = adapter.diff_texts(&file_source("bin.dat", FileDisposition::Untracked)).unwrap();
    assert_eq!(binary, core_domain::DiffTexts::Binary);
    let big = adapter.diff_texts(&file_source("big.txt", FileDisposition::Untracked)).unwrap();
    assert_eq!(big, core_domain::DiffTexts::TooLarge);
}

#[test]
fn a_committed_blob_over_the_limit_is_too_large_without_being_read() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "text\n", "first");
    std::fs::write(dir.join("big.txt"), vec![b'x'; 4 * 1024 * 1024 + 1]).unwrap();
    git_in(&dir, &["add", "big.txt"]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-m", "big"]);
    let id = head_id_text(&dir);
    let adapter = repo.adapter();

    let big = adapter.diff_texts(&commit_source(&id, "big.txt")).unwrap();
    assert_eq!(big, core_domain::DiffTexts::TooLarge);
    // Its size is asked first: the side comes back as over the limit, not as its bytes.
    assert_eq!(adapter.side(Some(&id), "big.txt").unwrap(), super::Side::TooLarge, "the commit's blob was read");
    assert_eq!(adapter.side(None, "big.txt").unwrap(), super::Side::TooLarge, "the index's blob was read");
    assert_eq!(adapter.side(Some(&id), "a.txt").unwrap(), super::Side::Read(b"text\n".to_vec()));
    assert_eq!(adapter.side(Some(&id), "nowhere.txt").unwrap(), super::Side::Absent);
}

#[test]
fn diff_texts_refuses_option_like_input() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "text\n", "first");
    let id = head_id_text(&dir);
    let adapter = repo.adapter();

    assert!(adapter.diff_texts(&file_source("-x", FileDisposition::Unstaged)).is_err());
    assert!(adapter.diff_texts(&commit_source("--all", "a.txt")).is_err());
    assert!(adapter.diff_texts(&commit_source(&id, "-x")).is_err());
    assert!(adapter.diff_texts(&commit_source("a..b", "a.txt")).is_err());
    assert!(adapter.diff_texts(&commit_source("a b", "a.txt")).is_err());
}

#[test]
fn diff_texts_errors_instead_of_reading_an_unreadable_side_as_empty() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "a.txt", "base\n", "base");
    let main = repo.head_branch();
    git_in(&dir, &["checkout", "-q", "-b", "side"]);
    commit_file(&dir, "a.txt", "side\n", "side");
    git_in(&dir, &["checkout", "-q", &main]);
    commit_file(&dir, "a.txt", "main\n", "main");
    // The merge conflicts on a.txt, which leaves it with stages 1-3 and no stage 0.
    let merge = fixture_git(&dir, &["-c", "commit.gpgsign=false", "merge", "side"])
        .status()
        .expect("run git");
    assert!(!merge.success(), "the merge should conflict");
    let adapter = repo.adapter();

    assert!(adapter.diff_texts(&file_source("a.txt", FileDisposition::Unstaged)).is_err());
    // A file that is simply not there is an empty side, not an error.
    let missing = adapter.diff_texts(&file_source("nope.txt", FileDisposition::Untracked)).unwrap();
    assert_eq!(text_of(missing), (String::new(), String::new()));
}

// ── File names git writes quoted ──────────────────────────────────────────

#[test]
fn a_commit_lists_an_accented_name_as_it_is_and_its_texts_are_found() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "café.txt", "one\n", "first");
    commit_file(&dir, "café.txt", "two\n", "second");
    let id = head_id_text(&dir);
    let adapter = repo.adapter();

    let patches = adapter.commit_patch(&id).expect("patch");

    let paths: Vec<_> = patches.iter().map(|patch| patch.path.as_str()).collect();
    assert_eq!(paths, vec!["café.txt"]);
    let texts = adapter.diff_texts(&commit_source(&id, &patches[0].path)).expect("texts");
    assert_eq!(text_of(texts), ("one\n".to_string(), "two\n".to_string()));
}

#[test]
fn a_rename_between_accented_names_keeps_both() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "café.txt", "one\ntwo\nthree\nfour\nfive\n", "first");
    git_in(&dir, &["mv", "café.txt", "日本 thé.txt"]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-m", "pure rename"]);
    let pure = head_id_text(&dir);
    git_in(&dir, &["mv", "日本 thé.txt", "plain.txt"]);
    std::fs::write(dir.join("plain.txt"), "one\ntwo\nTHREE\nfour\nfive\n").unwrap();
    git_in(&dir, &["add", "plain.txt"]);
    git_in(&dir, &["-c", "commit.gpgsign=false", "commit", "-m", "rename with a change"]);
    let changed = head_id_text(&dir);
    let adapter = repo.adapter();
    let names = |id: &str| -> Vec<_> {
        let patches = adapter.commit_patch(id).expect("patch");
        patches.into_iter().map(|patch| (patch.old_path, patch.path, patch.kind)).collect()
    };

    assert_eq!(
        names(&pure),
        vec![(Some("café.txt".to_string()), "日本 thé.txt".to_string(), core_domain::ChangeKind::Renamed)]
    );
    assert_eq!(
        names(&changed),
        vec![(Some("日本 thé.txt".to_string()), "plain.txt".to_string(), core_domain::ChangeKind::Renamed)]
    );
}

#[test]
fn a_commit_lists_quoted_names_that_have_no_hunks() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("gone é.txt", "")], 0);
    let id = fixture.commit("second", &[("pic é.bin", "a\0b"), ("vide é.txt", "")], 1).to_string();
    // Without rename detection: an empty file would pair with the empty one that went.
    git_in(fixture.workdir(), &["config", "diff.renames", "false"]);

    let patches = fixture.adapter().commit_patch(&id).expect("patch");

    let listed: Vec<_> = patches.iter().map(|patch| (patch.path.as_str(), patch.kind, patch.binary)).collect();
    assert_eq!(
        listed,
        vec![
            ("gone é.txt", core_domain::ChangeKind::Deleted, false),
            ("pic é.bin", core_domain::ChangeKind::Added, true),
            ("vide é.txt", core_domain::ChangeKind::Added, false),
        ]
    );
}

#[test]
fn a_commit_lists_names_with_a_quote_a_tab_or_a_backslash() {
    let fixture = TestRepo::new();
    let files = [("a\ttab.txt", "x\n"), ("back\\slash.txt", "x\n"), ("quo\"te.txt", "x\n")];
    let id = fixture.commit("odd names", &files, 0).to_string();

    let patches = fixture.adapter().commit_patch(&id).expect("patch");

    let paths: Vec<_> = patches.iter().map(|patch| patch.path.as_str()).collect();
    assert_eq!(paths, files.map(|(name, _)| name));
}

#[test]
fn a_hunk_in_an_accented_file_can_be_staged_and_discarded() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("café.txt", "one\n")], 0);
    fixture.stage_and_write(&[("café.txt", "one\n")]);
    fixture.write_file("café.txt", "one\ntwo\n");
    let adapter = fixture.adapter();

    let patch = adapter.file_patch("café.txt", FileDisposition::Unstaged).expect("diff");
    assert_eq!(patch.path, "café.txt");
    let hunk = patch.hunks.first().expect("hunk").clone();
    adapter.stage_hunk(&patch.path, &hunk).expect("stage hunk");
    assert_eq!(adapter.status().expect("status").staged_files, vec!["café.txt"]);

    adapter.discard_hunk(&patch.path, &hunk, FileDisposition::Staged).expect("unstage hunk");
    assert!(adapter.status().expect("status").staged_files.is_empty());
    adapter.discard_hunk(&patch.path, &hunk, FileDisposition::Unstaged).expect("discard hunk");
    assert_eq!(std::fs::read_to_string(fixture.workdir().join("café.txt")).unwrap(), "one\n");
}

#[test]
fn a_hunk_can_be_staged_in_a_file_whose_name_git_always_quotes() {
    // In the index only, so the names need not be ones this platform's disk allows.
    // (gix writes no tree with a newline in a name; the parser's own tests cover that one.)
    for name in ["quo\"te.txt", "a\ttab.txt", "back\\slash.txt"] {
        let fixture = TestRepo::new();
        fixture.commit("first", &[(name, "one\n")], 0);
        // Windows refuses such names in an index unless this is off.
        git_in(fixture.workdir(), &["config", "core.protectNTFS", "false"]);
        git_in(fixture.workdir(), &["read-tree", "HEAD"]);
        let hunk = Hunk {
            header: "@@ -1 +1,2 @@".to_string(),
            lines: vec![
                core_domain::DiffLine::new(core_domain::DiffLineKind::Context, "one"),
                core_domain::DiffLine::new(core_domain::DiffLineKind::Added, "two"),
            ],
        };

        fixture.adapter().stage_hunk(name, &hunk).unwrap_or_else(|error| panic!("{name:?}: {error:?}"));

        let workdir = fixture.workdir().to_str().expect("utf-8 path");
        let staged = run_git_stdout(workdir, &["write-tree"]).expect("write-tree");
        let expected = fixture.write_tree(&[(name, "one\ntwo\n")]).to_string();
        assert_eq!(staged, expected, "{name:?} holds the hunk, and nothing else is in the index");
    }
}

#[test]
fn a_merge_preview_names_accented_files_as_they_are() {
    let fixture = TestRepo::new();
    let dir = fixture.workdir();
    commit_file(dir, "café.txt", "base\n", "base");
    let main = fixture.head_branch();
    git_in(dir, &["checkout", "-q", "-b", "feature"]);
    commit_file(dir, "café.txt", "theirs\n", "theirs");
    git_in(dir, &["checkout", "-q", &main]);
    commit_file(dir, "café.txt", "ours\n", "ours");

    let preview = fixture.adapter().merge_preview("feature").expect("preview");

    assert_eq!(preview.files, vec!["café.txt"]);
    assert_eq!(preview.conflicts, vec!["café.txt"]);
}

// ── Changed lines that look like a patch's file headers ───────────────────

const SQL_BEFORE: &str = "select 1;\n-- old note\nselect 2;\n";
const SQL_AFTER: &str = "select 1;\n++ b/other.sql\nselect 2;\n";

/// The change from [`SQL_BEFORE`] to [`SQL_AFTER`]: git prints it as `--- old note` and
/// `+++ b/other.sql`.
fn assert_sql_change(patch: &Patch) {
    use core_domain::DiffLineKind::{Added, Context, Removed};
    assert_eq!(patch.path, "q.sql");
    let lines: Vec<_> = patch.hunks[0].lines.iter().map(|line| (line.kind, line.text.as_str())).collect();
    assert_eq!(
        lines,
        vec![
            (Context, "select 1;"),
            (Removed, "-- old note"),
            (Added, "++ b/other.sql"),
            (Context, "select 2;"),
        ]
    );
}

#[test]
fn changed_lines_that_look_like_file_headers_stay_in_their_hunk() {
    let repo = TestRepo::new();
    let dir = repo.workdir().to_path_buf();
    commit_file(&dir, "q.sql", SQL_BEFORE, "first");
    commit_file(&dir, "q.sql", SQL_AFTER, "second");

    let patches = repo.adapter().commit_patch(&head_id_text(&dir)).expect("patch");

    assert_eq!(patches.len(), 1);
    assert_sql_change(&patches[0]);
}

#[test]
fn a_hunk_with_lines_that_look_like_file_headers_stages_whole() {
    let fixture = TestRepo::new();
    fixture.commit("first", &[("q.sql", SQL_BEFORE)], 0);
    fixture.stage_and_write(&[("q.sql", SQL_BEFORE)]);
    fixture.write_file("q.sql", SQL_AFTER);
    let adapter = fixture.adapter();

    let patch = adapter.file_patch("q.sql", FileDisposition::Unstaged).expect("diff");
    adapter.stage_hunk("q.sql", &patch.hunks[0]).expect("stage hunk");

    let workdir = fixture.workdir().to_str().expect("utf-8 path");
    let staged = run_git_stdout(workdir, &["write-tree"]).expect("write-tree");
    assert_eq!(staged, fixture.write_tree(&[("q.sql", SQL_AFTER)]).to_string());
}

/// A clone whose `origin` has `main` and `feature/x`, and whose address reads as a hosted one.
fn clone_of_a_hosted_origin() -> (TestRepo, tempfile::TempDir) {
    let origin = TestRepo::new();
    origin.commit("first", &[("a.txt", "one\n")], 0);
    git_in(origin.workdir(), &["branch", "-M", "main"]);
    git_in(origin.workdir(), &["branch", "feature/x"]);
    let dest = cloned_from(&origin);
    git_in(dest.path(), &["remote", "set-url", "origin", HOSTED]);
    (origin, dest)
}

const HOSTED: &str = "https://github.com/acme/tool.git";

#[test]
fn the_last_fetch_is_the_newest_one_made_from_any_worktree() {
    let (origin, dest) = clone_of_a_hosted_origin();
    git_in(dest.path(), &["remote", "set-url", "origin", origin.workdir().to_str().expect("utf-8 path")]);
    let read = |dir: &std::path::Path| GitoxideAdapter::new(dir.to_str().expect("utf-8 path")).last_fetch().expect("read");
    assert_eq!(read(dest.path()), None, "a clone is not a fetch");

    let place = tempfile::tempdir().expect("worktree parent");
    let linked = place.path().join("linked");
    git_in(dest.path(), &["worktree", "add", "-b", "linked", linked.to_str().expect("utf-8 path"), "origin/feature/x"]);
    let before = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("a clock").as_secs() as i64;
    git_in(&linked, &["fetch", "origin"]);
    let fetched = read(dest.path()).expect("fetched from the linked worktree");
    assert!((before - 2..=before + 60).contains(&fetched), "{fetched} against {before}");
    assert_eq!(read(&linked), Some(fetched), "one answer for the whole repository");
}

/// "remote/name" of the branch on a remote that `branch` stands for.
fn stands_for(dir: &std::path::Path, branch: &str, is_remote: bool) -> Option<String> {
    let adapter = GitoxideAdapter::new(dir.to_str().expect("utf-8 clone"));
    adapter.remote_branch(branch, is_remote).expect("remote branch").map(|found| format!("{}/{}", found.remote, found.name))
}

#[test]
fn a_remote_branch_stands_for_itself() {
    let (_origin, dest) = clone_of_a_hosted_origin();
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    assert_eq!(
        adapter.remote_branch("origin/feature/x", true).expect("remote branch"),
        Some(RemoteBranch { name: "feature/x".into(), remote: "origin".into(), address: HOSTED.into() })
    );
    assert_eq!(stands_for(dest.path(), "origin/gone", true), None, "not on the remote at the last fetch");
    assert_eq!(stands_for(dest.path(), "origin/HEAD", true), None, "a pointer, not a branch");
    assert_eq!(stands_for(dest.path(), "elsewhere/main", true), None, "no such remote");
}

#[test]
fn a_remote_whose_name_has_a_slash_is_told_from_the_branch() {
    let (_origin, dest) = clone_of_a_hosted_origin();
    git_in(dest.path(), &["remote", "add", "team/one", "https://github.com/team/one.git"]);
    git_in(dest.path(), &["update-ref", "refs/remotes/team/one/topic", "HEAD"]);
    let adapter = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone"));
    assert_eq!(
        adapter.remote_branch("team/one/topic", true).expect("remote branch"),
        Some(RemoteBranch { name: "topic".into(), remote: "team/one".into(), address: "https://github.com/team/one.git".into() })
    );
}

#[test]
fn a_local_branch_stands_for_the_one_it_was_pushed_to() {
    let (_origin, dest) = clone_of_a_hosted_origin();
    assert_eq!(stands_for(dest.path(), "main", false).as_deref(), Some("origin/main"), "tracked, same name");

    // Never pushed, tracking nothing.
    git_in(dest.path(), &["branch", "--no-track", "only-here"]);
    assert_eq!(stands_for(dest.path(), "only-here", false), None);

    // Pushed without -u: nothing is tracked, but the branch is there.
    git_in(dest.path(), &["branch", "--no-track", "feature/x"]);
    assert_eq!(stands_for(dest.path(), "feature/x", false).as_deref(), Some("origin/feature/x"));

    // Tracks a branch of another name, and has none of its own.
    git_in(dest.path(), &["branch", "--track", "mine", "origin/feature/x"]);
    assert_eq!(stands_for(dest.path(), "mine", false).as_deref(), Some("origin/feature/x"));

    // Started from origin/main, which it still tracks, then pushed under its own name.
    git_in(dest.path(), &["branch", "--track", "topic", "origin/main"]);
    git_in(dest.path(), &["update-ref", "refs/remotes/origin/topic", "HEAD"]);
    assert_eq!(stands_for(dest.path(), "topic", false).as_deref(), Some("origin/topic"));

    // The branch it tracks was deleted on the remote and pruned here.
    git_in(dest.path(), &["branch", "--track", "stale", "origin/topic"]);
    git_in(dest.path(), &["update-ref", "-d", "refs/remotes/origin/topic"]);
    assert_eq!(stands_for(dest.path(), "stale", false), None);

    // Tracks a local branch (its remote is "."), so nothing on a remote.
    git_in(dest.path(), &["branch", "--track", "stacked", "only-here"]);
    assert_eq!(stands_for(dest.path(), "stacked", false), None);
}

#[test]
fn with_several_remotes_the_tracked_one_wins_then_origin_then_the_only_one() {
    let (_origin, dest) = clone_of_a_hosted_origin();
    git_in(dest.path(), &["remote", "add", "fork", "https://github.com/me/tool.git"]);
    git_in(dest.path(), &["remote", "add", "third", "https://github.com/them/tool.git"]);
    git_in(dest.path(), &["update-ref", "refs/remotes/fork/main", "HEAD"]);
    git_in(dest.path(), &["update-ref", "refs/remotes/fork/mine", "HEAD"]);
    assert_eq!(stands_for(dest.path(), "main", false).as_deref(), Some("origin/main"));
    git_in(dest.path(), &["branch", "--set-upstream-to=fork/main", "main"]);
    assert_eq!(stands_for(dest.path(), "main", false).as_deref(), Some("fork/main"));

    git_in(dest.path(), &["branch", "--no-track", "mine"]);
    assert_eq!(stands_for(dest.path(), "mine", false).as_deref(), Some("fork/mine"), "the only remote that has it");
    git_in(dest.path(), &["update-ref", "refs/remotes/third/mine", "HEAD"]);
    assert_eq!(stands_for(dest.path(), "mine", false), None, "two have it and nothing says which");
}

#[test]
fn a_remote_branch_is_read_from_a_linked_worktree_and_keeps_its_address_as_written() {
    let (_origin, dest) = clone_of_a_hosted_origin();
    for address in [
        "https://acme@dev.azure.com/acme/My%20Project/_git/Back%20end",
        "git@ssh.dev.azure.com:v3/acme/My%20Project/Back%20end",
        "git@github.com:acme/tool.git",
        "ssh://git@github.com/acme/tool.git",
    ] {
        git_in(dest.path(), &["remote", "set-url", "origin", address]);
        let found = GitoxideAdapter::new(dest.path().to_str().expect("utf-8 clone")).remote_branch("main", false);
        assert_eq!(found.expect("remote branch").expect("on origin").address, address);
    }

    let place = tempfile::tempdir().expect("worktree parent");
    let linked = place.path().join("linked");
    git_in(dest.path(), &["worktree", "add", "-b", "linked", linked.to_str().expect("utf-8 path"), "origin/feature/x"]);
    assert_eq!(stands_for(&linked, "linked", false).as_deref(), Some("origin/feature/x"));
}

/// Folders under a drive's root are often owned by Administrators on Windows. git accepts that;
/// `gix` then trusts the folder less, and says nothing of the remotes it leaves out.
#[test]
fn a_remote_branch_is_found_in_a_folder_the_user_does_not_own() {
    let (_origin, dest) = clone_of_a_hosted_origin();
    let repo = gix::open_opts(dest.path(), whoever_owns_it().with_enforced_trust(gix::sec::Trust::Reduced)).expect("open");
    assert_eq!(repo.git_dir_trust(), gix::sec::Trust::Reduced);
    for (branch, is_remote) in [("main", false), ("origin/main", true)] {
        assert_eq!(
            remote_branch_in(&repo, branch, is_remote).expect("remote branch"),
            Some(RemoteBranch { name: "main".into(), remote: "origin".into(), address: HOSTED.into() }),
            "{branch}"
        );
    }
}

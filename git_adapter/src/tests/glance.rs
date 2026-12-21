//! The file-only read of a repository that is not open: its branch and its linked worktrees.

use super::*;
use crate::glance::{glance_in, GlanceDisk};
use core_domain::{same_repository_path, GlanceHead, RepositoryGlancer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn glance(path: &Path) -> Option<core_domain::RepositoryGlance> {
    repository_glancer().glance(path.to_str().expect("utf-8 temp path"))
}

#[test]
fn a_plain_repository_has_its_branch_and_one_worktree() {
    let fixture = TestRepo::with_feature_branch();
    let found = glance(fixture.workdir()).expect("a repository");
    assert_eq!(found.head, GlanceHead::Branch(fixture.head_branch()));
    assert_eq!(found.worktrees(), 1);
    assert!(found.linked.is_empty());
}

#[test]
fn linked_worktrees_are_listed_with_their_branches() {
    let fixture = TestRepo::with_feature_branch();
    let adapter = fixture.adapter();
    let parent = tempfile::tempdir().expect("temp dir");
    let first = linked_path(&parent, "first");
    let second = linked_path(&parent, "second");
    adapter.add_worktree(&NewWorktree::existing(&first, "feature")).expect("add on an existing branch");
    adapter.add_worktree(&NewWorktree::new_branch(&second, "topic", None)).expect("add on a new branch");

    let found = glance(fixture.workdir()).expect("a repository");
    assert_eq!(found.worktrees(), 3);
    for (path, branch) in [(&first, "feature"), (&second, "topic")] {
        let one = found.linked.iter().find(|linked| same_repository_path(&linked.path, path));
        let one = one.unwrap_or_else(|| panic!("{path} is listed in {:?}", found.linked));
        assert_eq!(one.head, GlanceHead::Branch(branch.to_string()));
    }
}

#[test]
fn a_detached_head_reads_as_detached() {
    let fixture = TestRepo::with_feature_branch();
    git_in(fixture.workdir(), &["checkout", "-q", "--detach"]);
    let found = glance(fixture.workdir()).expect("a repository");
    assert_eq!(found.head, GlanceHead::Detached);
}

#[test]
fn a_missing_folder_and_a_git_file_read_as_none() {
    let parent = tempfile::tempdir().expect("temp dir");
    assert_eq!(glance(&parent.path().join("nothing-here")), None);

    let fixture = TestRepo::with_feature_branch();
    let linked = linked_path(&parent, "linked");
    fixture.adapter().add_worktree(&NewWorktree::existing(&linked, "feature")).expect("add worktree");
    assert!(Path::new(&linked).join(".git").is_file(), "a linked worktree's .git is a file");
    assert_eq!(glance(Path::new(&linked)), None);
}

#[cfg(windows)]
#[test]
fn a_git_folder_that_is_a_link_is_not_followed() {
    let fixture = TestRepo::with_feature_branch();
    let outside = tempfile::tempdir().expect("temp dir");
    links::junction(&outside.path().join(".git"), &fixture.workdir().join(".git"));
    assert!(glance(fixture.workdir()).is_some(), "the real repository reads");
    assert_eq!(glance(outside.path()), None);
}

/// A disk that is only a list of what is on it, and a note of every question asked.
#[derive(Default)]
struct RecordingDisk {
    dirs: Vec<PathBuf>,
    files: HashMap<PathBuf, Vec<u8>>,
    /// A file this large is claimed to exist, whatever was asked for.
    huge: Vec<PathBuf>,
    entries: usize,
    asked: RefCell<Vec<PathBuf>>,
    caps: RefCell<Vec<usize>>,
    most: RefCell<Vec<usize>>,
    reads: RefCell<usize>,
    /// Every `is_real_dir` and `subdirs` question, in the order asked.
    order: RefCell<Vec<(&'static str, PathBuf)>>,
    /// The names the top folder holds, and every `names` question asked: where, and how many.
    top: Vec<String>,
    listed: RefCell<Vec<(PathBuf, usize)>>,
}

impl GlanceDisk for RecordingDisk {
    fn is_real_dir(&self, path: &Path) -> bool {
        self.asked.borrow_mut().push(path.to_path_buf());
        self.order.borrow_mut().push(("dir", path.to_path_buf()));
        self.dirs.iter().any(|dir| dir == path)
    }

    fn read_capped(&self, path: &Path, cap: usize) -> Option<Vec<u8>> {
        self.asked.borrow_mut().push(path.to_path_buf());
        self.caps.borrow_mut().push(cap);
        *self.reads.borrow_mut() += 1;
        if self.huge.iter().any(|one| one == path) {
            // A file of 50 MB: only as much as was asked for is ever given.
            return Some(vec![b'x'; cap.min(50 * 1024 * 1024)]);
        }
        self.files.get(path).map(|bytes| bytes[..bytes.len().min(cap)].to_vec())
    }

    fn subdirs(&self, path: &Path, most: usize) -> Vec<PathBuf> {
        self.asked.borrow_mut().push(path.to_path_buf());
        self.most.borrow_mut().push(most);
        self.order.borrow_mut().push(("subdirs", path.to_path_buf()));
        (0..self.entries.min(most)).map(|number| path.join(format!("entry{number}"))).collect()
    }

    fn names(&self, path: &Path, most: usize) -> Vec<String> {
        self.listed.borrow_mut().push((path.to_path_buf(), most));
        self.top.iter().take(most).cloned().collect()
    }
}

#[test]
fn a_hostile_git_folder_is_read_within_bounds() {
    let repository = PathBuf::from("R");
    let git = repository.join(".git");
    let worktrees = git.join("worktrees");
    let mut disk =
        RecordingDisk { dirs: vec![git.clone(), worktrees.clone()], entries: 5_000, ..RecordingDisk::default() };

    // A HEAD of 50 MB is unknown, and no more than 4,096 bytes of it were asked for.
    disk.huge.push(git.join("HEAD"));
    let found = glance_in(&repository, &disk).expect("a repository");
    assert_eq!(found.head, GlanceHead::Unknown);
    assert!(disk.caps.borrow().iter().all(|cap| *cap <= 4_096), "{:?}", disk.caps.borrow().iter().max());

    // At most 1,000 of the 5,000 entries are asked for, and read.
    assert!(disk.most.borrow().iter().all(|most| *most <= 1_000), "{:?}", disk.most);
    assert!(*disk.reads.borrow() <= 1 + 2 * 1_000, "{} reads", disk.reads.borrow());

    // Bytes that are not text are unknown too.
    disk.huge.clear();
    disk.files.insert(git.join("HEAD"), vec![0xff, 0xfe, 0x00, 0x80]);
    assert_eq!(glance_in(&repository, &disk).expect("a repository").head, GlanceHead::Unknown);

    // A worktree whose gitdir names a share is listed with that text, and nothing looks at it.
    let mut disk = RecordingDisk { dirs: vec![git.clone(), worktrees.clone()], entries: 1, ..RecordingDisk::default() };
    disk.files.insert(git.join("HEAD"), b"ref: refs/heads/main\n".to_vec());
    disk.files.insert(worktrees.join("entry0").join("gitdir"), b"\\\\server\\share\\x\\.git\n".to_vec());
    disk.files.insert(worktrees.join("entry0").join("HEAD"), b"ref: refs/heads/feature/one\n".to_vec());
    let found = glance_in(&repository, &disk).expect("a repository");
    assert_eq!(found.head, GlanceHead::Branch("main".to_string()));
    assert_eq!(found.linked.len(), 1);
    assert_eq!(found.linked[0].path, "\\\\server\\share\\x");
    assert_eq!(found.linked[0].head, GlanceHead::Branch("feature/one".to_string()));

    // Every path any of this asked about is inside the repository's own .git folder.
    assert!(!disk.asked.borrow().is_empty());
    assert!(disk.asked.borrow().iter().all(|path| path.starts_with(&git)), "{:?}", disk.asked);
}

#[test]
fn a_head_is_read_as_git_writes_it() {
    let git = PathBuf::from("R").join(".git");
    let read = |text: &[u8]| {
        let mut disk = RecordingDisk { dirs: vec![git.clone()], ..RecordingDisk::default() };
        disk.files.insert(git.join("HEAD"), text.to_vec());
        glance_in(Path::new("R"), &disk).expect("a repository").head
    };
    let forty = "a".repeat(40);
    let sixty_four = "0123456789abcdef".repeat(4);
    assert_eq!(read(b"ref: refs/heads/a/b\r\n"), GlanceHead::Branch("a/b".to_string()));
    assert_eq!(read(format!("{forty}\n").as_bytes()), GlanceHead::Detached);
    assert_eq!(read(format!("{sixty_four}\n").as_bytes()), GlanceHead::Detached);
    assert_eq!(read(format!("{}\n", "a".repeat(39)).as_bytes()), GlanceHead::Unknown);
    assert_eq!(read(b"ref: refs/remotes/origin/main\n"), GlanceHead::Unknown);
    assert_eq!(read(b"ref: refs/heads/\n"), GlanceHead::Unknown);
    assert_eq!(read(b""), GlanceHead::Unknown);
}

#[test]
fn a_worktree_entry_with_no_readable_gitdir_is_skipped() {
    let git = PathBuf::from("R").join(".git");
    let mut disk = RecordingDisk {
        dirs: vec![git.clone(), git.join("worktrees")],
        entries: 3,
        ..RecordingDisk::default()
    };
    disk.files.insert(git.join("HEAD"), b"ref: refs/heads/main\n".to_vec());
    // entry0 has no gitdir; entry1's is empty; entry2's is not text.
    disk.files.insert(git.join("worktrees").join("entry1").join("gitdir"), b"  \n".to_vec());
    disk.files.insert(git.join("worktrees").join("entry2").join("gitdir"), vec![0xff, 0xfe]);
    let found = glance_in(Path::new("R"), &disk).expect("a repository");
    assert!(found.linked.is_empty(), "{:?}", found.linked);
}

#[test]
fn the_worktrees_folder_is_checked_before_it_is_listed() {
    let git = PathBuf::from("R").join(".git");
    let worktrees = git.join("worktrees");

    // Not a real folder (a link, say): never listed, though entries would be there.
    let disk = RecordingDisk { dirs: vec![git.clone()], entries: 3, ..RecordingDisk::default() };
    let found = glance_in(Path::new("R"), &disk).expect("a repository");
    assert!(found.linked.is_empty());
    assert!(disk.most.borrow().is_empty(), "subdirs was asked about a folder that failed is_real_dir");

    // A real one: asked about first, then listed.
    let disk = RecordingDisk { dirs: vec![git.clone(), worktrees.clone()], entries: 1, ..RecordingDisk::default() };
    let _ = glance_in(Path::new("R"), &disk);
    let order = disk.order.borrow();
    let checked = order.iter().position(|(kind, path)| *kind == "dir" && *path == worktrees).expect("checked");
    let listed = order.iter().position(|(kind, path)| *kind == "subdirs" && *path == worktrees).expect("listed");
    assert!(checked < listed);
}

#[cfg(windows)]
#[test]
fn a_worktrees_folder_that_is_a_link_lists_nothing() {
    // `other` has a real linked worktree; `closed` has none, but its `.git/worktrees` is a
    // junction to other's.
    let other = TestRepo::with_feature_branch();
    let parent = tempfile::tempdir().expect("temp dir");
    other.adapter().add_worktree(&NewWorktree::existing(&linked_path(&parent, "wt"), "feature")).expect("add worktree");
    assert_eq!(glance(other.workdir()).expect("a repository").linked.len(), 1);

    let closed = TestRepo::with_feature_branch();
    links::junction(&closed.workdir().join(".git").join("worktrees"), &other.workdir().join(".git").join("worktrees"));
    let found = glance(closed.workdir()).expect("a repository");
    assert_eq!(found.head, GlanceHead::Branch(closed.head_branch()));
    assert!(found.linked.is_empty(), "{:?}", found.linked);
}

#[test]
fn a_head_that_is_a_link_reads_as_unknown() {
    let fixture = TestRepo::with_feature_branch();
    let elsewhere = tempfile::tempdir().expect("temp dir");
    let target = elsewhere.path().join("HEAD");
    std::fs::write(&target, "ref: refs/heads/evil\n").expect("a file");
    let head = fixture.workdir().join(".git").join("HEAD");
    std::fs::remove_file(&head).expect("remove HEAD");
    if !links::symlink(&head, target.to_str().expect("utf-8"), false) {
        return;
    }
    assert_eq!(glance(fixture.workdir()).expect("a repository").head, GlanceHead::Unknown);
}

#[test]
fn nothing_is_read_when_the_disk_refuses_the_folders() {
    let git = PathBuf::from("R").join(".git");
    let worktrees = git.join("worktrees");

    // `.git` itself is refused (a link, say): the files in it are never asked for.
    let mut disk = RecordingDisk { dirs: vec![], entries: 3, ..RecordingDisk::default() };
    disk.files.insert(git.join("HEAD"), b"ref: refs/heads/main\n".to_vec());
    assert_eq!(glance_in(Path::new("R"), &disk), None);
    assert_eq!(*disk.reads.borrow(), 0, "read_capped was asked about {:?}", disk.asked);

    // `.git/worktrees` is refused: its entries are not listed, so none of their files are read
    // (only HEAD is).
    let mut disk = RecordingDisk { dirs: vec![git.clone()], entries: 3, ..RecordingDisk::default() };
    disk.files.insert(git.join("HEAD"), b"ref: refs/heads/main\n".to_vec());
    disk.files.insert(worktrees.join("entry0").join("gitdir"), b"C:\\x\\.git\n".to_vec());
    let found = glance_in(Path::new("R"), &disk).expect("a repository");
    assert!(found.linked.is_empty());
    assert_eq!(*disk.reads.borrow(), 1, "only HEAD is read, not {:?}", disk.asked);
}

/// Never run on the machine this was written on (Windows): `mkfifo` is Unix only.
#[cfg(unix)]
#[test]
fn a_head_that_is_a_named_pipe_reads_as_unknown_at_once() {
    let fixture = TestRepo::with_feature_branch();
    let head = fixture.workdir().join(".git").join("HEAD");
    std::fs::remove_file(&head).expect("remove HEAD");
    match std::process::Command::new("mkfifo").arg(&head).status() {
        Ok(status) if status.success() => {}
        other => {
            eprintln!("skipped: mkfifo is not available ({other:?})");
            return;
        }
    }
    // On a thread, so a regression (an open that waits for a writer for ever) fails the test
    // instead of hanging the suite.
    let path = fixture.workdir().to_path_buf();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(glance(&path));
    });
    let found = receiver
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("the glance returned within a second")
        .expect("a repository");
    assert_eq!(found.head, GlanceHead::Unknown);
}

#[test]
fn top_level_names_are_listed() {
    let fixture = TestRepo::with_feature_branch();
    std::fs::write(fixture.workdir().join("Cargo.toml"), "").expect("a file");
    std::fs::create_dir(fixture.workdir().join("src")).expect("a folder");
    let mut names = glance(fixture.workdir()).expect("a repository").top_names;
    names.sort();
    assert!(names.contains(&"Cargo.toml".to_string()) && names.contains(&"src".to_string()), "{names:?}");
    assert!(names.contains(&".git".to_string()), "names only, nothing is left out by kind: {names:?}");
}

#[test]
fn at_most_200_names() {
    let fixture = TestRepo::with_feature_branch();
    for number in 0..250 {
        std::fs::write(fixture.workdir().join(format!("file{number}")), "").expect("a file");
    }
    assert_eq!(glance(fixture.workdir()).expect("a repository").top_names.len(), 200);

    // And the disk is asked for no more than that, whatever it holds.
    let git = PathBuf::from("R").join(".git");
    let disk = RecordingDisk {
        dirs: vec![git],
        top: (0..5_000).map(|number| format!("n{number}")).collect(),
        ..RecordingDisk::default()
    };
    let found = glance_in(Path::new("R"), &disk).expect("a repository");
    assert_eq!(found.top_names.len(), 200);
    assert_eq!(*disk.listed.borrow(), vec![(PathBuf::from("R"), 200)]);
}

#[test]
fn a_name_that_is_a_link_is_listed_but_not_followed() {
    // Through the recording disk: the names come from one question about the top folder, and no
    // question is asked about any entry, so nothing behind a link is touched.
    let git = PathBuf::from("R").join(".git");
    let disk = RecordingDisk {
        dirs: vec![git.clone()],
        top: vec!["linked-out".to_string(), "src".to_string()],
        ..RecordingDisk::default()
    };
    let found = glance_in(Path::new("R"), &disk).expect("a repository");
    assert_eq!(found.top_names, vec!["linked-out".to_string(), "src".to_string()]);
    assert!(
        disk.asked.borrow().iter().all(|path| path.starts_with(&git)),
        "something below the top folder was asked about: {:?}",
        disk.asked
    );
}

#[cfg(windows)]
#[test]
fn a_junction_in_the_top_folder_is_named_and_not_entered() {
    let fixture = TestRepo::with_feature_branch();
    let outside = tempfile::tempdir().expect("temp dir");
    std::fs::write(outside.path().join("secret.txt"), "").expect("a file");
    links::junction(&fixture.workdir().join("elsewhere"), outside.path());
    let names = glance(fixture.workdir()).expect("a repository").top_names;
    assert!(names.contains(&"elsewhere".to_string()), "{names:?}");
    assert!(!names.contains(&"secret.txt".to_string()), "{names:?}");
}

#[test]
fn a_missing_folder_gives_no_names() {
    let parent = tempfile::tempdir().expect("temp dir");
    assert_eq!(glance(&parent.path().join("nothing-here")), None);
    let disk = crate::glance::RealDisk;
    assert!(disk.names(&parent.path().join("nothing-here"), 200).is_empty());
}

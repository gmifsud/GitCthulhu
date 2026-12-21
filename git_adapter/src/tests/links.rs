//! A repository's links are shown as git stores them, their target's text, and never followed
//! out of the working tree: not by the diff window, the Diff pane, Compare or the line counts.

use super::*;
use std::path::Path;

const SECRET: &str = "secret\n";

/// A repository in a folder of its own, with `secret.txt` beside it, outside the working tree.
struct Linked {
    folder: tempfile::TempDir,
}

impl Linked {
    /// `a.txt` (two lines), `same.txt` and `dir/b.txt`, all committed.
    fn new() -> Self {
        Self::named_by("sha1")
    }

    /// The same, its objects named by `format`.
    fn named_by(format: &str) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("secret.txt"), SECRET).expect("a file");
        std::fs::write(folder.path().join("b.txt"), SECRET).expect("a file");
        let linked = Self { folder };
        let root = linked.root();
        std::fs::create_dir(&root).expect("a folder");
        git_in(&root, &["init", "-q", &format!("--object-format={format}")]);
        for (key, value) in
            [("core.autocrlf", "false"), ("core.symlinks", "true"), ("user.name", "a"), ("user.email", "a@example.com")]
        {
            git_in(&root, &["config", key, value]);
        }
        std::fs::create_dir(root.join("dir")).expect("a folder");
        for (name, text) in [("a.txt", "one\ntwo\n"), ("same.txt", "same\n"), ("dir/b.txt", "b\n")] {
            std::fs::write(root.join(name), text).expect("a file");
        }
        git_in(&root, &["add", "-A"]);
        linked.commit();
        linked
    }

    fn root(&self) -> std::path::PathBuf {
        self.folder.path().join("repo")
    }

    fn at(&self, name: &str) -> std::path::PathBuf {
        self.root().join(name)
    }

    fn commit(&self) {
        git_in(&self.root(), &["-c", "commit.gpgsign=false", "commit", "-qm", "c"]);
    }

    fn adapter(&self) -> GitoxideAdapter {
        GitoxideAdapter::new(self.root().to_str().expect("utf-8 temp path"))
    }

    /// `name` replaced by a file link to `target`; `false` where this user may not make one.
    fn link(&self, name: &str, target: &str) -> bool {
        let _ = std::fs::remove_file(self.at(name));
        symlink(&self.at(name), target, false)
    }

    fn texts(&self, path: &str, place: FileDisposition) -> (Option<String>, Option<String>) {
        sides_of(self.adapter().diff_texts(&file_source(path, place)).expect("texts"))
    }
}

/// A link at `link` with `target` as its text; `false`, said in the output, where this user may
/// not make one. Nothing looks at the target.
pub(crate) fn symlink(link: &Path, target: &str, folder: bool) -> bool {
    #[cfg(windows)]
    let made = {
        let target = if target.starts_with("//") { target.to_string() } else { target.replace('/', "\\") };
        if folder {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        }
    };
    #[cfg(unix)]
    let made = {
        let _ = folder;
        std::os::unix::fs::symlink(target, link)
    };
    if let Err(error) = &made {
        eprintln!("SKIPPED: this user cannot make links ({error})");
    }
    made.is_ok()
}

/// A folder link at `link` to `target`: a junction on Windows, which needs no rights.
pub(crate) fn junction(link: &Path, target: &Path) {
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()
            .expect("mklink runs");
        assert!(made.success());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).expect("a link");
}

/// The lines a patch adds.
fn added(patch: &Patch) -> Vec<&str> {
    let lines = patch.hunks.iter().flat_map(|hunk| &hunk.lines);
    lines.filter(|line| line.kind == core_domain::DiffLineKind::Added).map(|line| line.text.as_str()).collect()
}

fn says_secret(patch: &Patch) -> bool {
    patch.hunks.iter().flat_map(|hunk| &hunk.lines).any(|line| line.text.contains("secret") && !line.text.contains("secret.txt"))
}

#[test]
fn a_file_replaced_by_a_link_out_shows_the_links_text() {
    let repo = Linked::new();
    if !repo.link("a.txt", "../secret.txt") {
        return;
    }
    assert_eq!(std::fs::read_to_string(repo.at("a.txt")).expect("the link works"), SECRET);

    let wanted = (Some("one\ntwo\n".to_string()), Some("../secret.txt".to_string()));
    assert_eq!(repo.texts("a.txt", FileDisposition::Unstaged), wanted);

    // The Diff pane's hunks, git's own, turn the same left text into the same right one.
    let patch = repo.adapter().file_patch("a.txt", FileDisposition::Unstaged).expect("patch");
    let texts = repo.adapter().diff_texts(&file_source("a.txt", FileDisposition::Unstaged)).expect("texts");
    assert_texts_fit_patch(texts, &patch);
}

#[test]
fn an_untracked_link_out_shows_its_text_everywhere() {
    let repo = Linked::new();
    if !repo.link("new.txt", "../secret.txt") {
        return;
    }
    assert_eq!(repo.texts("new.txt", FileDisposition::Untracked), (None, Some("../secret.txt".to_string())));
    let patch = repo.adapter().file_patch("new.txt", FileDisposition::Untracked).expect("patch");
    assert_eq!(added(&patch), ["../secret.txt"]);
}

#[test]
fn compare_shows_a_links_text() {
    let repo = Linked::new();
    if !repo.link("a.txt", "../secret.txt") {
        return;
    }
    let patch = repo.adapter().compare_file("a.txt", "HEAD", None).expect("compare");
    assert_eq!(added(&patch), ["../secret.txt"]);
}

#[test]
fn an_empty_or_binary_file_replaced_by_a_link_still_has_one_patch() {
    let repo = Linked::new();
    std::fs::write(repo.at("empty.txt"), "").expect("a file");
    std::fs::write(repo.at("bin.dat"), b"ab\0cd").expect("a file");
    git_in(&repo.root(), &["add", "-A"]);
    repo.commit();
    if !repo.link("empty.txt", "a.txt") {
        return;
    }
    assert!(repo.link("bin.dat", "a.txt"));
    let adapter = repo.adapter();
    let patch = adapter.file_patch("empty.txt", FileDisposition::Unstaged).expect("patch");
    assert_texts_fit_patch(adapter.diff_texts(&file_source("empty.txt", FileDisposition::Unstaged)).unwrap(), &patch);
    assert_eq!(added(&patch), ["a.txt"]);
    let patch = adapter.file_patch("bin.dat", FileDisposition::Unstaged).expect("patch");
    assert!(patch.binary && patch.hunks.is_empty(), "{patch:?}");
    assert_eq!(adapter.diff_texts(&file_source("bin.dat", FileDisposition::Unstaged)), Ok(core_domain::DiffTexts::Binary));
}

/// git's text for each link, whatever form its target takes, so its hunks fit ours.
#[test]
fn a_links_text_is_the_one_git_stores() {
    let repo = Linked::new();
    let secret = repo.folder.path().join("secret.txt").to_string_lossy().into_owned();
    let mut targets = vec!["same.txt", "dir/b.txt", "nowhere.txt", secret.as_str()];
    if cfg!(windows) {
        targets.extend([
            r"\\localhost\no-such-share\x.txt",
            r"\\?\UNC\localhost\no-such-share\x.txt",
            r"\Windows\win.ini",
            r"Q:\x.txt",
        ]);
    } else {
        targets.extend(["/no-such-folder/x.txt", r"back\slash"]);
    }
    for target in targets {
        if !repo.link("a.txt", target) {
            return;
        }
        let adapter = repo.adapter();
        let texts = adapter.diff_texts(&file_source("a.txt", FileDisposition::Unstaged)).expect("texts");
        let patch = adapter.file_patch("a.txt", FileDisposition::Unstaged).expect("patch");
        assert_eq!(added(&patch).len(), 1, "{target}: {patch:?}");
        assert_texts_fit_patch(texts, &patch);
    }
}

#[test]
fn a_link_changed_to_another_shows_both_texts() {
    let repo = Linked::new();
    if !repo.link("l.txt", "same.txt") {
        return;
    }
    git_in(&repo.root(), &["add", "l.txt"]);
    repo.commit();
    assert!(repo.link("l.txt", "a.txt"));
    let wanted = (Some("same.txt".to_string()), Some("a.txt".to_string()));
    assert_eq!(repo.texts("l.txt", FileDisposition::Unstaged), wanted);
}

/// The route a clone alone opens: git checks out one of two names the disk cannot tell apart.
#[cfg(windows)]
#[test]
fn a_link_under_another_case_of_the_name_is_not_followed() {
    let repo = Linked::new();
    std::fs::remove_file(repo.at("a.txt")).expect("removed");
    if !symlink(&repo.at("A.TXT"), "../secret.txt", false) {
        return;
    }
    let wanted = (Some("one\ntwo\n".to_string()), Some("../secret.txt".to_string()));
    assert_eq!(repo.texts("a.txt", FileDisposition::Unstaged), wanted);
}

/// Its patch is made from the empty tree, whose id depends on how the objects are named.
#[test]
fn a_file_behind_a_folder_link_out_of_a_sha256_repository_is_shown_as_deleted() {
    let repo = Linked::named_by("sha256");
    std::fs::remove_dir_all(repo.at("dir")).expect("removed");
    junction(&repo.at("dir"), repo.folder.path());
    let patch = repo.adapter().file_patch("dir/b.txt", FileDisposition::Unstaged).expect("patch");
    assert_eq!((patch.path.as_str(), patch.kind), ("dir/b.txt", core_domain::ChangeKind::Deleted));
}

#[test]
fn a_file_behind_a_folder_link_out_is_shown_as_deleted() {
    for symbolic in [true, false] {
        let repo = Linked::new();
        std::fs::remove_dir_all(repo.at("dir")).expect("removed");
        if !symbolic {
            junction(&repo.at("dir"), repo.folder.path());
        } else if !symlink(&repo.at("dir"), "..", true) {
            continue;
        }
        assert_eq!(std::fs::read_to_string(repo.at("dir/b.txt")).expect("the link works"), SECRET);

        let adapter = repo.adapter();
        let texts = repo.texts("dir/b.txt", FileDisposition::Unstaged);
        assert_eq!(texts, (Some("b\n".to_string()), None), "symbolic: {symbolic}");
        let patch = adapter.file_patch("dir/b.txt", FileDisposition::Unstaged).expect("patch");
        assert!(!says_secret(&patch), "symbolic: {symbolic}, {patch:?}");
        assert_eq!((patch.path.as_str(), patch.kind), ("dir/b.txt", core_domain::ChangeKind::Deleted));
        assert_texts_fit_patch(adapter.diff_texts(&file_source("dir/b.txt", FileDisposition::Unstaged)).unwrap(), &patch);

        let patch = adapter.compare_file("dir/b.txt", "HEAD", None).expect("compare");
        assert!(!says_secret(&patch), "symbolic: {symbolic}, {patch:?}");
        // Not a file of this repository at all.
        assert!(adapter.file_patch("dir/secret.txt", FileDisposition::Untracked).is_err());
        assert!(adapter.diff_texts(&file_source("dir/secret.txt", FileDisposition::Untracked)).is_err());
        let counts = adapter.line_counts(&["dir/secret.txt".to_string()]).expect("counts");
        assert_eq!(counts.untracked["dir/secret.txt"], None, "symbolic: {symbolic}");
    }
}

#[test]
fn folders_linked_inside_the_tree_and_a_linked_repository_still_read() {
    let repo = Linked::new();
    junction(&repo.at("in"), &repo.at("dir"));
    assert_eq!(repo.texts("in/b.txt", FileDisposition::Untracked).1.as_deref(), Some("b\n"));
    let patch = repo.adapter().file_patch("in/b.txt", FileDisposition::Untracked).expect("patch");
    assert_eq!(added(&patch), ["b"]);

    let alias = repo.folder.path().join("alias");
    junction(&alias, &repo.root());
    std::fs::write(repo.at("a.txt"), "one\nTWO\n").expect("a file");
    let adapter = GitoxideAdapter::new(alias.to_str().expect("utf-8 temp path"));
    let texts = adapter.diff_texts(&file_source("a.txt", FileDisposition::Unstaged)).expect("texts");
    assert_eq!(sides_of(texts).1.as_deref(), Some("one\nTWO\n"));
    let patch = adapter.file_patch("a.txt", FileDisposition::Unstaged).expect("patch");
    assert_eq!(added(&patch), ["TWO"]);
}

/// A link's one line has no newline and its own file mode, which a hunk cannot carry: applied, it
/// would stage an ordinary file. The whole file stages as git does it.
#[test]
fn a_links_hunk_is_refused_and_the_whole_link_stages() {
    let repo = Linked::new();
    if !repo.link("a.txt", "../secret.txt") {
        return;
    }
    let adapter = repo.adapter();
    let index = || command::run_git_stdout(repo.root().to_str().unwrap(), &["ls-files", "-s", "a.txt"]).unwrap();
    let before = index();
    let patch = adapter.file_patch("a.txt", FileDisposition::Unstaged).expect("patch");
    for hunk in &patch.hunks {
        assert!(adapter.stage_hunk("a.txt", hunk).is_err());
        assert!(adapter.discard_hunk("a.txt", hunk, FileDisposition::Unstaged).is_err());
    }
    assert_eq!(index(), before, "nothing was staged");

    adapter.stage_paths(&["a.txt".to_string()]).expect("staged");
    assert!(index().starts_with("120000 "), "{}", index());
    let wanted = (Some("one\ntwo\n".to_string()), Some("../secret.txt".to_string()));
    assert_eq!(repo.texts("a.txt", FileDisposition::Staged), wanted);
    let patch = adapter.file_patch("a.txt", FileDisposition::Staged).expect("patch");
    assert_eq!(added(&patch), ["../secret.txt"]);
    let staged = index();
    assert!(adapter.discard_hunk("a.txt", &patch.hunks[0], FileDisposition::Staged).is_err());
    assert_eq!(index(), staged, "nothing was unstaged");

    // And back: a link in the index, a file on the disk.
    std::fs::remove_file(repo.at("a.txt")).expect("removed");
    std::fs::write(repo.at("a.txt"), "file\n").expect("a file");
    let patch = adapter.file_patch("a.txt", FileDisposition::Unstaged).expect("patch");
    assert_eq!(added(&patch), ["file"]);
    assert!(adapter.stage_hunk("a.txt", &patch.hunks[0]).is_err());
    assert_eq!(index(), staged, "nothing was staged");
}

#[test]
fn a_gitignore_that_is_a_link_is_neither_read_nor_written() {
    let repo = Linked::new();
    if !repo.link(".gitignore", "../secret.txt") {
        return;
    }
    assert!(repo.adapter().append_gitignore(&["*.log".to_string()]).is_err());
    assert_eq!(std::fs::read_to_string(repo.folder.path().join("secret.txt")).expect("there"), SECRET);
}

/// What status says of the working tree against the index: each change, then the untracked files.
fn unstaged(repo: &Linked) -> (Vec<(String, core_domain::ChangeKind)>, Vec<String>) {
    let status = repo.adapter().status().expect("status");
    assert_eq!(status.unstaged_files, status.kinds.unstaged.keys().cloned().collect::<Vec<_>>());
    (status.kinds.unstaged.into_iter().collect(), status.untracked_files)
}

fn deleted(path: &str) -> (String, core_domain::ChangeKind) {
    (path.to_string(), core_domain::ChangeKind::Deleted)
}

/// As git has it, wherever the link leads: a tracked file is never behind a symbolic link.
#[test]
fn status_shows_a_file_behind_a_folder_symlink_as_deleted() {
    let mut targets = vec!["..", "../same", "other", "nowhere"];
    if cfg!(windows) {
        targets.extend([r"\\localhost\no-such-share", r"Q:\"]);
    }
    for born in [true, false] {
        for target in &targets {
            let repo = Linked::new();
            if !born {
                git_in(&repo.root(), &["update-ref", "-d", "HEAD"]);
            }
            // The committed text, so only the link tells the file from an unchanged one.
            for folder in [repo.folder.path().join("same"), repo.at("other")] {
                std::fs::create_dir(&folder).expect("a folder");
                std::fs::write(folder.join("b.txt"), "b\n").expect("a file");
            }
            std::fs::remove_dir_all(repo.at("dir")).expect("removed");
            if !symlink(&repo.at("dir"), target, true) {
                return;
            }
            let untracked = vec!["dir".to_string(), "other/b.txt".to_string()];
            assert_eq!(unstaged(&repo), (vec![deleted("dir/b.txt")], untracked), "{target}, born: {born}");
            let counts = repo.adapter().line_counts(&[]).expect("counts");
            assert_eq!(counts.unstaged.get("dir/b.txt"), Some(&Some((0, 1))), "{target}, born: {born}");
        }
    }
}

#[test]
fn status_tells_files_behind_a_deeper_symlink_from_their_neighbours() {
    let repo = Linked::new();
    let files = ["dir/sub-x/e.txt", "dir/sub.txt", "dir/sub/c.txt", "dir/sub/low/d.txt", "dir/subs/f.txt"];
    for name in files {
        std::fs::create_dir_all(repo.at(name).parent().expect("a folder")).expect("folders");
        std::fs::write(repo.at(name), "x\n").expect("a file");
    }
    git_in(&repo.root(), &["add", "-A"]);
    repo.commit();
    std::fs::rename(repo.at("dir/sub"), repo.folder.path().join("moved")).expect("moved");
    if !symlink(&repo.at("dir/sub"), "../../moved", true) {
        return;
    }
    std::fs::write(repo.at("dir/subs/f.txt"), "longer\n").expect("a file");
    let wanted = vec![
        deleted("dir/sub/c.txt"),
        deleted("dir/sub/low/d.txt"),
        ("dir/subs/f.txt".to_string(), core_domain::ChangeKind::Modified),
    ];
    assert_eq!(unstaged(&repo), (wanted, vec!["dir/sub".to_string()]));

    // Told to leave a file alone, git says nothing of it here either.
    git_in(&repo.root(), &["update-index", "--assume-unchanged", "dir/sub/c.txt"]);
    git_in(&repo.root(), &["update-index", "--skip-worktree", "dir/sub/low/d.txt"]);
    assert_eq!(unstaged(&repo).0, [("dir/subs/f.txt".to_string(), core_domain::ChangeKind::Modified)]);
}

/// git takes a junction for an ordinary folder, and would stage what is behind it. It can lead
/// only to this computer's own disks, and no clone brings one.
#[cfg(windows)]
#[test]
fn status_reads_through_a_junction_as_git_does() {
    for (text, wanted) in [("b\n", vec![]), (SECRET, vec![("dir/b.txt".to_string(), core_domain::ChangeKind::Modified)])] {
        let repo = Linked::new();
        std::fs::write(repo.folder.path().join("b.txt"), text).expect("a file");
        std::fs::remove_dir_all(repo.at("dir")).expect("removed");
        junction(&repo.at("dir"), repo.folder.path());
        assert_eq!(unstaged(&repo).0, wanted, "{text:?}");
        let counts = repo.adapter().line_counts(&[]).expect("counts");
        assert_eq!(counts.unstaged.contains_key("dir/b.txt"), !wanted.is_empty(), "{text:?}");
    }
}

/// Before the first commit too, and a file that is gone behind the junction is still deleted.
#[cfg(windows)]
#[test]
fn status_reads_through_a_junction_before_the_first_commit() {
    let changed = ("dir/b.txt".to_string(), core_domain::ChangeKind::Modified);
    for (text, wanted) in [(Some("b\n"), vec![]), (Some(SECRET), vec![changed]), (None, vec![deleted("dir/b.txt")])] {
        let repo = Linked::new();
        git_in(&repo.root(), &["update-ref", "-d", "HEAD"]);
        let outside = repo.folder.path().join("[outside]");
        std::fs::create_dir(&outside).expect("a folder");
        std::fs::write(outside.join("new.txt"), "new\n").expect("a file");
        if let Some(text) = text {
            std::fs::write(outside.join("b.txt"), text).expect("a file");
        }
        std::fs::remove_dir_all(repo.at("dir")).expect("removed");
        junction(&repo.at("dir"), &outside);
        assert_eq!(unstaged(&repo).0, wanted, "{text:?}");
    }
}

/// `.gitignore` and `.gitattributes` as git has them: a link is never read, whoever made it and
/// wherever it leads. git for Windows reads a linked `.gitignore` all the same, by its file cache.
#[test]
fn status_never_reads_an_ignore_file_that_is_a_link() {
    let mut names = vec![".gitignore", "dir/.gitignore"];
    if cfg!(windows) {
        names.push(".GITIGNORE");
    }
    for name in names {
        for (born, tracked) in [(true, true), (true, false), (false, true)] {
            let repo = Linked::new();
            let rules = repo.folder.path().join("rules");
            std::fs::write(&rules, "*.log\n").expect("a file");
            if !repo.link(name, rules.to_str().expect("utf-8 temp path")) {
                return;
            }
            assert_eq!(std::fs::read_to_string(repo.at(name)).expect("the link works"), "*.log\n");
            if tracked {
                git_in(&repo.root(), &["add", name]);
            }
            if tracked && born {
                repo.commit();
            }
            if !born {
                git_in(&repo.root(), &["update-ref", "-d", "HEAD"]);
            }
            std::fs::write(repo.at("dir/new.log"), "x\n").expect("a file");
            let mut untracked = vec!["dir/new.log".to_string()];
            if !tracked {
                untracked.push(name.to_string());
                untracked.sort();
            }
            assert_eq!(unstaged(&repo), (vec![], untracked), "{name}, born: {born}, tracked: {tracked}");
        }
    }
}

#[test]
fn status_never_reads_an_attributes_file_that_is_a_link() {
    for name in [".gitattributes", "dir/.gitattributes"] {
        let repo = Linked::new();
        let rules = repo.folder.path().join("rules");
        std::fs::write(&rules, "*.txt text eol=crlf\n").expect("a file");
        // Staged by the rules, so with other line ends than on the disk. Only a later time there
        // has the text compared, and only the rules tell that it is the same.
        std::fs::copy(&rules, repo.at(name)).expect("copied");
        std::fs::write(repo.at("dir/b.txt"), "b\r\n").expect("a file");
        git_in(&repo.root(), &["add", "dir/b.txt"]);
        let file = std::fs::File::options().write(true).open(repo.at("dir/b.txt")).expect("the file");
        file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60)).expect("a later time");
        drop(file);
        assert_eq!(unstaged(&repo).0, [], "{name}: an ordinary file is read");

        if !repo.link(name, rules.to_str().expect("utf-8 temp path")) {
            return;
        }
        let wanted = vec![("dir/b.txt".to_string(), core_domain::ChangeKind::Modified)];
        assert_eq!(unstaged(&repo), (wanted, vec![name.to_string()]), "{name}");
    }
}

/// What status lists can be staged: git must not find it ignored by a link status never read.
/// The file cache, which makes git for Windows follow one, is on as its installer leaves it.
#[test]
fn staging_never_reads_a_gitignore_that_is_a_link() {
    let repo = Linked::new();
    git_in(&repo.root(), &["config", "core.fscache", "true"]);
    let rules = repo.folder.path().join("rules");
    std::fs::write(&rules, "*.log\n").expect("a file");
    if !repo.link(".gitignore", rules.to_str().expect("utf-8 temp path")) {
        return;
    }
    std::fs::write(repo.at("new.log"), "x\n").expect("a file");
    let adapter = repo.adapter();
    assert_eq!(adapter.status().expect("status").untracked_files, [".gitignore", "new.log"]);
    adapter.stage_paths(&["new.log".to_string()]).expect("staged");
    assert_eq!(adapter.status().expect("status").staged_files, ["new.log"]);
}

/// Where the user keeps ignore rules of their own is their business, a link included, as in git.
#[test]
fn status_reads_the_users_own_ignore_files_through_a_link() {
    let repo = Linked::new();
    let folder = repo.folder.path();
    std::fs::write(folder.join("rules"), "*.log\n").expect("a file");
    std::fs::create_dir_all(repo.at(".git/info")).expect("a folder");
    if !repo.link(".git/info/exclude", folder.join("rules").to_str().expect("utf-8 temp path")) {
        return;
    }
    std::fs::write(folder.join("mine"), "*.tmp\n").expect("a file");
    assert!(symlink(&folder.join("linked"), "mine", false));
    let linked = folder.join("linked").to_str().expect("utf-8 temp path").replace('\\', "/");
    git_in(&repo.root(), &["config", "core.excludesFile", &linked]);
    for name in ["new.log", "new.tmp", "new.txt"] {
        std::fs::write(repo.at(name), "x\n").expect("a file");
    }
    assert_eq!(unstaged(&repo), (vec![], vec!["new.txt".to_string()]));
}

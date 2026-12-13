//! Files of a working tree by repository path, read as git reads them: a link is its target's
//! text, never the file it leads to. Every read of a file the repository names goes through here,
//! because the repository brings its own links and opening one may contact a server it chose.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

use core_domain::links::{self, Way};

/// Where a repository path leads on the disk. Nothing was opened to find out.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Found {
    Missing,
    /// A folder on the way is a link out of the working tree, or may be.
    Outside,
    /// The path itself is a link, with this text.
    Link(Vec<u8>),
    /// Something else, at this full path.
    There(PathBuf),
}

/// What a repository path holds on the disk.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum OnDisk {
    Missing,
    /// See [`Found::Outside`].
    Outside,
    /// Over the limit asked for, and not read.
    TooLarge,
    /// A link's text.
    Link(Vec<u8>),
    File(Vec<u8>),
}

pub(crate) struct WorkingTree<'a> {
    root: PathBuf,
    real_root: PathBuf,
    /// The only call that can follow a link.
    open: &'a dyn Fn(&Path) -> std::io::Result<File>,
}

impl WorkingTree<'static> {
    /// The working tree at `root`, a folder the user opened: it may itself be a link or on a
    /// server.
    pub(crate) fn open(root: &Path) -> std::io::Result<Self> {
        WorkingTree::opening_with(root, &|path| File::open(path))
    }
}

impl<'a> WorkingTree<'a> {
    fn opening_with(root: &Path, open: &'a dyn Fn(&Path) -> std::io::Result<File>) -> std::io::Result<Self> {
        Ok(Self { root: std::path::absolute(root)?, real_root: root.canonicalize()?, open })
    }

    pub(crate) fn find(&self, path: &str) -> std::io::Result<Found> {
        // Built again from its names: a `/` at the end would follow a link.
        let mut names = PathBuf::new();
        for part in Path::new(path).components() {
            match part {
                Component::Normal(name) if links::plain(&name.to_string_lossy()) => names.push(name),
                _ => return Ok(Found::Missing),
            }
        }
        let Some(folder) = names.parent() else {
            return Ok(Found::Missing);
        };
        match links::way(&self.root, &self.real_root, folder) {
            Way::Inside => {}
            Way::Missing => return Ok(Found::Missing),
            Way::Outside => return Ok(Found::Outside),
        }
        let full = self.root.join(names);
        match full.symlink_metadata() {
            Ok(found) if found.is_symlink() => Ok(Found::Link(link_text(&full.read_link()?))),
            Ok(_) => Ok(Found::There(full)),
            // A name this disk cannot hold is not on it: another system may have committed it.
            Err(error) => match error.kind() {
                ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidFilename => Ok(Found::Missing),
                _ => Err(error),
            },
        }
    }

    pub(crate) fn read(&self, path: &str, limit: u64) -> std::io::Result<OnDisk> {
        let full = match self.find(path)? {
            Found::Missing => return Ok(OnDisk::Missing),
            Found::Outside => return Ok(OnDisk::Outside),
            Found::Link(text) => return Ok(OnDisk::Link(text)),
            Found::There(full) => full,
        };
        let mut file = (self.open)(&full)?;
        if file.metadata()?.len() > limit {
            return Ok(OnDisk::TooLarge);
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(OnDisk::File(bytes))
    }
}

/// A link's target as git stores it: on Windows with `/`, and without the `\\?\` the system puts
/// before a full path.
#[cfg(windows)]
fn link_text(target: &Path) -> Vec<u8> {
    let text = target.to_string_lossy();
    let text = match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(&text).to_string(),
    };
    text.replace('\\', "/").into_bytes()
}

#[cfg(not(windows))]
fn link_text(target: &Path) -> Vec<u8> {
    target.as_os_str().as_encoded_bytes().to_vec()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::tests::links::{junction, symlink};

    /// A working tree with `a.txt` and `dir/b.txt` in it, and `secret.txt` beside it.
    fn tree() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path().join("repo");
        std::fs::create_dir_all(root.join("dir")).expect("folders");
        for (name, text) in [("repo/a.txt", "a"), ("repo/dir/b.txt", "b"), ("secret.txt", "s")] {
            std::fs::write(folder.path().join(name), text).expect("a file");
        }
        (folder, root)
    }

    /// What `path` holds, and how many files were opened to say so.
    fn read(root: &Path, path: &str) -> (OnDisk, usize) {
        let opened = RefCell::new(0);
        let open = |path: &Path| {
            *opened.borrow_mut() += 1;
            File::open(path)
        };
        let found = WorkingTree::opening_with(root, &open).expect("a tree").read(path, 100).expect("read");
        let opened = *opened.borrow();
        (found, opened)
    }

    fn file(text: &str) -> (OnDisk, usize) {
        (OnDisk::File(text.into()), 1)
    }

    #[test]
    fn a_link_is_read_as_its_text_with_nothing_opened() {
        let (folder, root) = tree();
        let secret = folder.path().join("secret.txt").to_string_lossy().into_owned();
        let secret_text = if cfg!(windows) { secret.replace('\\', "/") } else { secret.clone() };
        let mut links = vec![("../secret.txt", "../secret.txt"), ("a.txt", "a.txt"), ("gone.txt", "gone.txt")];
        links.push((&secret, &secret_text));
        if cfg!(windows) {
            links.extend([
                (r"\\localhost\no-such-share\x.txt", "//localhost/no-such-share/x.txt"),
                (r"\\?\UNC\localhost\no-such-share\x.txt", "//localhost/no-such-share/x.txt"),
                (r"Q:\x.txt", "Q:/x.txt"),
                (r"\Windows\win.ini", "/Windows/win.ini"),
            ]);
        }
        for (index, (target, text)) in links.into_iter().enumerate() {
            let name = format!("l{index}");
            if !symlink(&root.join(&name), target, false) {
                return;
            }
            assert_eq!(read(&root, &name), (OnDisk::Link(text.into()), 0), "{target}");
            assert_eq!(read(&root, &format!("{name}/")), (OnDisk::Link(text.into()), 0), "{target} with a slash");
        }
    }

    #[test]
    fn nothing_behind_a_folder_link_out_is_opened() {
        let (folder, root) = tree();
        junction(&root.join("out"), folder.path());
        assert_eq!(read(&root, "out/secret.txt"), (OnDisk::Outside, 0));
        assert_eq!(read(&root, "out/gone.txt"), (OnDisk::Outside, 0));
        junction(&root.join("dir").join("out"), folder.path());
        assert_eq!(read(&root, "dir/out/secret.txt"), (OnDisk::Outside, 0));

        let mut targets = vec![".."];
        if cfg!(windows) {
            targets.extend([r"\\localhost\no-such-share", r"\\.\pipe", r"Q:\", r"\Windows"]);
        }
        for (index, target) in targets.into_iter().enumerate() {
            let name = format!("away{index}");
            if !symlink(&root.join(&name), target, true) {
                return;
            }
            assert_eq!(read(&root, &format!("{name}/secret.txt")), (OnDisk::Outside, 0), "{target}");
        }
    }

    #[test]
    fn a_folder_link_inside_and_a_linked_root_are_read_through() {
        let (folder, root) = tree();
        junction(&root.join("in"), &root.join("dir"));
        assert_eq!(read(&root, "in/b.txt"), file("b"));
        junction(&folder.path().join("alias"), &root);
        assert_eq!(read(&folder.path().join("alias"), "a.txt"), file("a"));
        // A link out may sit behind a folder link inside.
        if symlink(&root.join("dir").join("up.txt"), "../../secret.txt", false) {
            assert_eq!(read(&root, "in/up.txt"), (OnDisk::Link("../../secret.txt".into()), 0));
        }
    }

    #[test]
    fn a_path_that_is_no_plain_name_below_the_root_is_missing() {
        let (folder, root) = tree();
        let secret = folder.path().join("secret.txt").to_string_lossy().into_owned();
        let mut paths = vec!["", "gone.txt", "gone/b.txt", "a.txt/b.txt", "../secret.txt", secret.as_str()];
        if cfg!(windows) {
            // The last three name `a.txt`, or a stream in it, to Windows.
            paths.extend(["quo\"te.txt", "quo\"te/b.txt", r"\Windows\win.ini", "C:a.txt", "a.txt.", "a.txt ", "a.txt:stream"]);
        }
        for path in paths {
            assert_eq!(read(&root, path), (OnDisk::Missing, 0), "{path:?}");
        }
    }

    #[test]
    fn a_file_over_the_limit_is_not_read() {
        let (_folder, root) = tree();
        std::fs::write(root.join("big.txt"), [b'x'; 101]).expect("a file");
        assert_eq!(read(&root, "big.txt").0, OnDisk::TooLarge);
        std::fs::write(root.join("big.txt"), [b'x'; 100]).expect("a file");
        assert_eq!(read(&root, "big.txt"), file(&"x".repeat(100)));
    }
}

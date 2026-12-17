//! Links in a working tree, judged by their text before anything follows them.
//!
//! A repository brings its own links. Opening one, even only to ask where it leads
//! (`canonicalize`), makes Windows contact the server in `\\server\share`, and may offer it the
//! user's credentials. Here only the links themselves are read, so nothing outside is touched.
//!
//! Standard library only: the window and the Git adapter both ask this before they open a file.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf, Prefix};

/// Links followed before giving up: a ring of them never ends.
const MAX_LINKS: usize = 16;

/// Whether `name` is one plain name that means itself. On Windows `a.txt:b` is a stream hidden
/// in a file, and a dot or space at the end is dropped, which names the file beside it.
pub fn plain(name: &str) -> bool {
    !(cfg!(windows) && (name.contains(':') || name.ends_with(['.', ' '])))
}

/// Where a path below a folder leads once its links are followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// It exists, and stays below the folder all the way.
    Inside,
    /// Nothing is there; every link read before that was found stays below the folder.
    Missing,
    /// It leaves the folder, or may: anything in doubt is refused.
    Outside,
}

/// Where `relative` (plain names) leads below `root`, by every link on the way to it and in the
/// links those lead to. `real_root` is `root`'s canonical path: a link with a full target may
/// name either.
#[expect(clippy::disallowed_methods, reason = "C2: predates the rule. Reads each link's own text and follows none, for the window and the Git adapter alike; see the module comment.")]
pub fn way(root: &Path, real_root: &Path, relative: &Path) -> Way {
    let Some((0, names)) = names_of(relative) else {
        return Way::Outside;
    };
    let mut ahead = VecDeque::from(names);
    // The way walked so far below `root`: real folders only, since a link is replaced by its target.
    let mut walked: Vec<OsString> = Vec::new();
    let mut links = 0;
    let mut through_a_folder = false;
    while let Some(name) = ahead.pop_front() {
        let here = root.join(walked.iter().collect::<PathBuf>()).join(&name);
        match here.symlink_metadata() {
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::InvalidFilename) => return Way::Missing,
            Err(_) => return Way::Outside,
            Ok(found) if !found.is_symlink() => {
                walked.push(name);
                continue;
            }
            Ok(_) => {}
        }
        links += 1;
        let Ok(target) = here.read_link() else {
            return Way::Outside;
        };
        if links > MAX_LINKS {
            return Way::Outside;
        }
        let names = if let Some((up, names)) = names_of(&target) {
            // Past a folder link, `..` may mean the parent of the link or of its target (a
            // junction and a symbolic link differ), so the text alone does not say.
            if up > walked.len() || (up > 0 && through_a_folder) {
                return Way::Outside;
            }
            walked.truncate(walked.len() - up);
            names
        } else {
            let below = below(root, &target).or_else(|| below(real_root, &target));
            let Some((0, names)) = below.as_deref().and_then(names_of) else {
                return Way::Outside;
            };
            walked.clear();
            names
        };
        through_a_folder |= !ahead.is_empty();
        for name in names.into_iter().rev() {
            ahead.push_front(name);
        }
    }
    Way::Inside
}

/// A relative path as the `..` it starts with and the plain names after them; `None` for any
/// other path (a full one, a drive's or the current drive's root, `..` further on).
fn names_of(path: &Path) -> Option<(usize, Vec<OsString>)> {
    let mut up = 0;
    let mut names = Vec::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if names.is_empty() => up += 1,
            Component::Normal(name) if plain(&name.to_string_lossy()) => names.push(name.to_os_string()),
            _ => return None,
        }
    }
    Some((up, names))
}

/// What is left of the full path `target` below `root`, by their text. Only a path on a drive
/// can be below: never a server's or a device's.
fn below(root: &Path, target: &Path) -> Option<PathBuf> {
    let mut target = target.components();
    for wanted in root.components() {
        let found = target.next()?;
        let same = match (wanted, found) {
            // `\\?\C:` is how Windows gives a junction's target, and a canonical path.
            (Component::Prefix(wanted), Component::Prefix(found)) => {
                drive(wanted.kind()).is_some_and(|wanted| drive(found.kind()) == Some(wanted))
            }
            (Component::Normal(wanted), Component::Normal(found)) if cfg!(windows) => wanted.eq_ignore_ascii_case(found),
            (wanted, found) => wanted == found,
        };
        if !same {
            return None;
        }
    }
    Some(target.as_path().to_path_buf())
}

fn drive(prefix: Prefix<'_>) -> Option<u8> {
    match prefix {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(letter.to_ascii_uppercase()),
        _ => None,
    }
}

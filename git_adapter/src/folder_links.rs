//! Tracked files whose folder has become a link.
//!
//! git takes a file behind a symbolic link for deleted, wherever the link leads, and a Windows
//! junction for an ordinary folder. gix 0.91 takes both for links, and every file behind them for
//! deleted. So these files are found first, by their folders alone, and kept from gix: those behind
//! a symbolic link are deleted, and git is asked about those behind a junction, which are rare.

use std::path::Path;

use gix::bstr::{BStr, ByteSlice};
use gix::index::entry::{Flags, Stage};
use gix::status::index_worktree::iter::Summary;
use gix::worktree::IndexPersistedOrInMemory;

use super::command::run_git_patch;
use super::{unknown, DomainError};

/// The index to compare the working tree with, less the files behind a link, and the changes of
/// those files.
pub(crate) fn index_without_linked(
    repo: &gix::Repository,
    repo_path: &str,
) -> Result<(IndexPersistedOrInMemory, Vec<(Summary, String)>), DomainError> {
    let index = repo.index_or_empty().map_err(unknown)?;
    let Some(root) = repo.workdir() else {
        return Ok((index.into(), vec![]));
    };
    let paths: Vec<&BStr> = index.entries().iter().map(|entry| entry.path(&index)).collect();
    let linked = behind_a_link_in_parts(&paths, part_size(paths.len()), &|folder| {
        gix::path::from_bstr(folder).is_ok_and(|folder| is_link(&root.join(folder)))
    });
    if linked.is_empty() {
        return Ok((index.into(), vec![]));
    }
    let mut links: Vec<&BStr> = linked.iter().map(|&(_, link)| link).collect();
    links.dedup();
    let junctions: Vec<&BStr> = links
        .into_iter()
        .filter(|link| gix::path::from_bstr(*link).is_ok_and(|link| is_junction(&root.join(link))))
        .collect();
    let mut changes = changes_by_git(repo_path, &junctions)?;
    let mut kept = gix::index::File::clone(&index);
    kept.remove_entries(|position, path, entry| {
        let Ok(found) = linked.binary_search_by_key(&position, |&(position, _)| position) else {
            return false;
        };
        // git says nothing of a file it was told to leave alone, and a conflict is listed as one.
        let told_to_skip = entry.flags.intersects(Flags::ASSUME_VALID | Flags::SKIP_WORKTREE);
        if !junctions.contains(&linked[found].1) && !told_to_skip && entry.stage() == Stage::Unconflicted {
            changes.push((Summary::Removed, path.to_string()));
        }
        true
    });
    Ok((kept.into(), changes))
}

/// What git says has changed on disk of the tracked files in `folders`.
fn changes_by_git(repo_path: &str, folders: &[&BStr]) -> Result<Vec<(Summary, String)>, DomainError> {
    if folders.is_empty() {
        return Ok(vec![]);
    }
    let folders: Vec<String> = folders.iter().map(|folder| format!(":(top,literal){folder}")).collect();
    // No optional locks: a refresh in the background is not to write the index.
    let mut args =
        vec!["--no-optional-locks", "status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=no", "--"];
    args.extend(folders.iter().map(String::as_str));
    Ok(parse_status_z(&String::from_utf8_lossy(&run_git_patch(repo_path, &args)?)))
}

/// The changes on disk in `git status --porcelain=v1 -z --no-renames`: `XY path<NUL>`, where `Y`
/// is the disk against the index. A conflict is left out: it is listed from the index.
fn parse_status_z(text: &str) -> Vec<(Summary, String)> {
    let changes = text.split('\0').filter_map(|record| {
        let (state, path) = record.split_at_checked(3)?;
        let summary = match state.as_bytes() {
            b"DD " | b"AA " | [b'U', ..] | [_, b'U', _] => return None,
            [_, b'M', _] => Summary::Modified,
            [_, b'T', _] => Summary::TypeChange,
            [_, b'D', _] => Summary::Removed,
            [_, b'A', _] => Summary::IntentToAdd,
            _ => return None,
        };
        Some((summary, path.to_string()))
    });
    changes.collect()
}

/// Files one thread looks at, at least: as many as git gives a thread when it reads the disk.
const PART_MIN: usize = 500;

/// The files each thread looks at, of `files` in all. Asking the disk about a folder is slow and
/// the status is read on every refresh, so a large repository shares the folders out.
fn part_size(files: usize) -> usize {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    files.div_ceil(threads).max(PART_MIN)
}

/// [`behind_a_link`], a thread to every `size` paths.
fn behind_a_link_in_parts<'a>(
    paths: &[&'a BStr],
    size: usize,
    is_link: &(dyn Fn(&BStr) -> bool + Sync),
) -> Vec<(usize, &'a BStr)> {
    std::thread::scope(|scope| {
        let parts: Vec<_> = paths
            .chunks(size)
            .map(|part| scope.spawn(move || behind_a_link(part.iter().copied(), &mut |folder| is_link(folder))))
            .collect();
        let found = parts.into_iter().enumerate().flat_map(|(part, thread)| {
            let behind = thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            behind.into_iter().map(move |(position, link)| (part * size + position, link))
        });
        found.collect()
    })
}

/// The positions of the `paths`, in index order, with a folder on the way that `is_link` says is
/// one, each with that folder. Every folder is asked about once, and none behind a link.
fn behind_a_link<'a>(
    paths: impl Iterator<Item = &'a BStr>,
    is_link: &mut dyn FnMut(&BStr) -> bool,
) -> Vec<(usize, &'a BStr)> {
    let mut behind = Vec::new();
    // The last folder found to have no link on the way, and the last link. Index order keeps all
    // that is below a folder together, so no earlier one is needed.
    let mut real: &[u8] = b"";
    let mut link: Option<&'a [u8]> = None;
    for (position, path) in paths.enumerate() {
        let Some(end) = path.rfind_byte(b'/') else {
            continue;
        };
        let folder: &'a [u8] = &path[..end];
        if let Some(link) = link.filter(|link| is_or_below(folder, link)) {
            behind.push((position, link.as_bstr()));
            continue;
        }
        let ends = folder.find_iter(b"/").chain([folder.len()]);
        let found = ends.map(|end| &folder[..end]).find(|part| !is_or_below(real, part) && is_link(part.as_bstr()));
        match found {
            Some(at) => {
                link = found;
                behind.push((position, at.as_bstr()));
            }
            None => real = folder,
        }
    }
    behind
}

fn is_or_below(path: &[u8], folder: &[u8]) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest[0] == b'/')
}

/// Whether `path` is itself a link, a junction too. Nothing follows it.
fn is_link(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|found| found.is_symlink())
}

/// Whether the link at `path` is a junction or the like, which git takes for a folder. The
/// standard library calls both links. In doubt it is not one, so nothing looks behind it.
#[cfg(windows)]
fn is_junction(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileAttributeTagInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT,
    };
    use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_SYMLINK;

    // The link itself, not its target, and not to read from.
    let flags = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS;
    let Ok(link) = std::fs::OpenOptions::new().access_mode(0).custom_flags(flags).open(path) else {
        return false;
    };
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    let size = std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32;
    // SAFETY: `link` is open for the whole call, and `info` is a live value of the size given.
    let read = unsafe {
        GetFileInformationByHandleEx(link.as_raw_handle(), FileAttributeTagInfo, (&raw mut info).cast(), size)
    };
    read != 0 && info.ReparseTag != IO_REPARSE_TAG_SYMLINK
}

#[cfg(not(windows))]
fn is_junction(_path: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The paths found behind `links`, and the folders asked about, in order.
    fn look(paths: &[&'static str], links: &[&str]) -> (Vec<&'static str>, Vec<String>) {
        let mut sorted = paths.to_vec();
        sorted.sort_unstable();
        let mut asked = Vec::new();
        let behind = behind_a_link(sorted.iter().map(BStr::new), &mut |folder| {
            asked.push(folder.to_string());
            links.contains(&folder.to_string().as_str())
        });
        (behind.into_iter().map(|(position, _)| sorted[position]).collect(), asked)
    }

    const PATHS: [&str; 8] =
        ["a-b/x", "a.txt", "a/b-c/x", "a/b.txt", "a/b/c/x", "a/b/x", "a/z", "top"];

    #[test]
    fn each_folder_is_asked_about_once() {
        assert_eq!(look(&PATHS, &[]), (vec![], ["a-b", "a", "a/b-c", "a/b", "a/b/c"].map(String::from).to_vec()));
    }

    #[test]
    fn the_parts_together_find_what_one_look_finds() {
        let mut paths = PATHS.map(BStr::new);
        paths.sort_unstable();
        let is_link = |folder: &BStr| folder == "a/b" || folder == "a-b";
        for size in 1..=paths.len() {
            let found = behind_a_link_in_parts(&paths, size, &is_link);
            assert_eq!(found.iter().map(|&(at, _)| paths[at]).collect::<Vec<_>>(), ["a-b/x", "a/b/c/x", "a/b/x"], "{size}");
        }
        let links: Vec<_> = behind_a_link_in_parts(&paths, 2, &is_link).iter().map(|&(_, link)| link).collect();
        assert_eq!(links, ["a-b", "a/b", "a/b"]);
        assert!(behind_a_link_in_parts(&[], PART_MIN, &is_link).is_empty());
    }

    #[test]
    fn a_status_line_gives_the_change_on_disk() {
        let text = " M a b.txt\0M  staged\0MD gone\0 T kind\0 A new\0UU x\0AA x\0DD x\0DU x\0";
        let wanted = [
            (Summary::Modified, "a b.txt"),
            (Summary::Removed, "gone"),
            (Summary::TypeChange, "kind"),
            (Summary::IntentToAdd, "new"),
        ];
        assert_eq!(parse_status_z(text), wanted.map(|(summary, path)| (summary, path.to_string())));
        assert_eq!(parse_status_z(""), []);
    }

    #[test]
    fn nothing_behind_a_link_is_asked_about() {
        assert_eq!(look(&PATHS, &["a"]).1, ["a-b", "a"]);
        assert_eq!(look(&PATHS, &["a"]).0, ["a/b-c/x", "a/b.txt", "a/b/c/x", "a/b/x", "a/z"]);
        let (behind, asked) = look(&PATHS, &["a/b"]);
        assert_eq!(behind, ["a/b/c/x", "a/b/x"]);
        assert!(!asked.contains(&"a/b/c".to_string()), "{asked:?}");
    }
}

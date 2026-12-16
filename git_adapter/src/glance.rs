//! A repository's branch, linked worktrees and top-level names, read from files alone.
//!
//! The repositories listed in the sidebar may be other people's clones, so nothing here is steered
//! by what their files say: no git process is started, only the listed repository's own `.git`
//! folder is read (and the names, never the contents, of its top folder), a `gitdir:` pointer is never followed, and the folder a worktree's `gitdir`
//! file names is taken as text and never statted, opened or canonicalised (it may be a network
//! share). Every read is capped, and so is the number of worktrees looked at.
//!
//! The count of worktrees may include one whose folder has gone, which `git worktree list` would
//! leave out: nothing looks at the folder, so nothing can tell. That is accepted.
//!
//! A `.git`, or anything under it, that carries any reparse point (a link, a junction, a cloud
//! placeholder such as OneDrive's) reads as nothing, on purpose.

use std::io::Read;
use std::path::{Path, PathBuf};

use core_domain::{GlanceHead, RepositoryGlance, RepositoryGlancer, WorktreeGlance};

/// The most of a `HEAD` or `gitdir` file that is read. A real one is a line; a file that fills
/// this is not one, and is not looked at further.
const FILE_CAP: usize = 4_096;
/// The most entries of `.git/worktrees` that are read.
const MOST_WORKTREES: usize = 1_000;
/// The most names of the repository's top folder that are read.
const MOST_TOP_NAMES: usize = 200;

/// The one way the disk is touched, so that tests can see every question asked of it.
pub(crate) trait GlanceDisk {
    /// A folder, not a link, a junction or any other reparse point.
    fn is_real_dir(&self, path: &Path) -> bool;
    /// The first `cap` bytes of a plain file (not a link), or `None` when there is none.
    fn read_capped(&self, path: &Path, cap: usize) -> Option<Vec<u8>>;
    /// Real folders directly under `path` (none when `path` is not one itself): of its first
    /// `most` entries in listing order, those that are real folders, sorted by name.
    fn subdirs(&self, path: &Path, most: usize) -> Vec<PathBuf>;
    /// The first `most` entry names of the folder `path`, in listing order. Names only: no entry
    /// is opened, statted, read or followed, so a link is listed by its name and nothing behind it
    /// is touched. A link at `path` itself is followed, as the rest of the read follows the
    /// repository folder, so this must only be called on the listed repository folder. Empty when
    /// the folder cannot be listed.
    fn names(&self, path: &Path, most: usize) -> Vec<String>;
}

/// The real disk.
pub(crate) struct RealDisk;

/// Whether `meta` is a link of any kind, or on Windows any reparse point (a junction, a mount
/// point, a cloud placeholder): the standard library calls the first two links and not the rest.
fn is_link_of_any_kind(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_type().is_symlink() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

impl GlanceDisk for RealDisk {
    fn is_real_dir(&self, path: &Path) -> bool {
        path.symlink_metadata().is_ok_and(|meta| meta.is_dir() && !is_link_of_any_kind(&meta))
    }

    fn read_capped(&self, path: &Path, cap: usize) -> Option<Vec<u8>> {
        // On Windows the file is opened without following a reparse point, then the handle
        // itself is checked, so a link swapped in for the file after a look cannot be followed.
        // That holds for the file only: a parent folder (`.git`, `.git/worktrees`, an entry)
        // swapped for a link after its own check is still followed. On Unix `O_NOFOLLOW` needs
        // `libc`, which this crate does not use: the file is looked at (it must be a plain file,
        // so a named pipe, whose open would wait for a writer, is never opened) and then opened,
        // and a swap between the two is not guarded against there.
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
            std::fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).ok()?
        };
        #[cfg(not(windows))]
        let file = {
            let meta = path.symlink_metadata().ok()?;
            if !meta.is_file() || is_link_of_any_kind(&meta) {
                return None;
            }
            std::fs::File::open(path).ok()?
        };
        let meta = file.metadata().ok()?;
        if !meta.is_file() || is_link_of_any_kind(&meta) {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(cap as u64).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    fn subdirs(&self, path: &Path, most: usize) -> Vec<PathBuf> {
        // `read_dir` follows a link, so a link is refused before it is listed.
        if !self.is_real_dir(path) {
            return Vec::new();
        }
        let Ok(entries) = std::fs::read_dir(path) else {
            return Vec::new();
        };
        // The entries looked at are capped, not only those kept, so a folder of a million files
        // costs no more than one of a thousand.
        let mut found: Vec<PathBuf> =
            entries.take(most).filter_map(Result::ok).map(|entry| entry.path()).filter(|one| self.is_real_dir(one)).collect();
        found.sort();
        found
    }

    fn names(&self, path: &Path, most: usize) -> Vec<String> {
        // `DirEntry::file_name` is the name the listing gave: it asks the disk nothing more.
        let Ok(entries) = std::fs::read_dir(path) else {
            return Vec::new();
        };
        entries.take(most).filter_map(Result::ok).map(|entry| entry.file_name().to_string_lossy().into_owned()).collect()
    }
}

/// The port, on the real disk.
pub(crate) struct FileGlancer;

impl RepositoryGlancer for FileGlancer {
    fn glance(&self, repository: &str) -> Option<RepositoryGlance> {
        glance_in(Path::new(repository), &RealDisk)
    }
}

/// What `disk` holds of the repository at `repository`; `None` unless `.git` in it is a real
/// folder (so not a worktree's own folder, whose `.git` is a file, and not a link).
pub(crate) fn glance_in(repository: &Path, disk: &dyn GlanceDisk) -> Option<RepositoryGlance> {
    let git = repository.join(".git");
    if !disk.is_real_dir(&git) {
        return None;
    }
    let head = read_head(disk, &git.join("HEAD"));
    let mut linked = Vec::new();
    // `worktrees` is checked itself: a link there would lead the listing out of `.git`.
    let worktrees = git.join("worktrees");
    let entries = if disk.is_real_dir(&worktrees) { disk.subdirs(&worktrees, MOST_WORKTREES) } else { Vec::new() };
    for entry in entries.into_iter().take(MOST_WORKTREES) {
        let Some(path) = read_text(disk, &entry.join("gitdir")).and_then(|text| worktree_folder(&text)) else {
            continue;
        };
        linked.push(WorktreeGlance { path, head: read_head(disk, &entry.join("HEAD")) });
    }
    let top_names = disk.names(repository, MOST_TOP_NAMES);
    Some(RepositoryGlance { head, linked, top_names })
}

/// The file at `path` as text, capped; `None` when it is missing, as long as the cap (so not a
/// line) or not UTF-8.
fn read_text(disk: &dyn GlanceDisk, path: &Path) -> Option<String> {
    let bytes = disk.read_capped(path, FILE_CAP)?;
    if bytes.len() >= FILE_CAP {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn read_head(disk: &dyn GlanceDisk, path: &Path) -> GlanceHead {
    read_text(disk, path).map_or(GlanceHead::Unknown, |text| parse_head(&text))
}

/// `ref: refs/heads/NAME` is a branch; a bare object name of 40 or 64 hex digits is detached.
fn parse_head(text: &str) -> GlanceHead {
    let text = text.trim();
    if let Some(name) = text.strip_prefix("ref:").map(str::trim).and_then(|target| target.strip_prefix("refs/heads/")) {
        return if name.is_empty() { GlanceHead::Unknown } else { GlanceHead::Branch(name.to_string()) };
    }
    if matches!(text.len(), 40 | 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return GlanceHead::Detached;
    }
    GlanceHead::Unknown
}

/// The worktree's folder from the text of its `gitdir` file: trimmed, less one trailing `/.git`
/// or `\.git`. Text only; `None` when nothing is left.
fn worktree_folder(text: &str) -> Option<String> {
    let text = text.trim();
    let folder = text.strip_suffix("/.git").or_else(|| text.strip_suffix("\\.git")).unwrap_or(text);
    (!folder.is_empty()).then(|| folder.to_string())
}

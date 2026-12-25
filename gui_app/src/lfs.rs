//! Git LFS on the dock: what its dialog holds and says. It is asked and run in `ref_admin`.
//! Design: `docs/superpowers/specs/2026-12-25-git-lfs-design.md`.

use crate::ref_admin::{counted, size_words};
use core_domain::LfsFound;

const BYTES_IN_A_KIB: u64 = 1024;
const REVIEW: &str = ".gitattributes is in the changes list to review and commit.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LfsMessage {
    /// The pattern being typed.
    Typed(String),
    SetUp,
    /// Stop tracking this pattern.
    Stop(String),
    Download,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LfsPrompt {
    pub(crate) found: LfsFound,
    /// The pattern to track, as typed.
    pub(crate) pattern: String,
}

impl LfsPrompt {
    pub(crate) fn new(found: LfsFound) -> Self {
        Self { found, pattern: String::new() }
    }

    pub(crate) fn installed(&self) -> bool {
        self.found.version.is_some()
    }

    /// Why the pattern typed is not taken.
    pub(crate) fn fault(&self) -> Option<String> {
        let typed = self.pattern.trim();
        let tracked = self.found.patterns.iter().any(|known| known.at_the_top() && known.pattern == typed);
        tracked.then(|| format!("{typed} is already tracked."))
    }

    /// Whether Track does anything.
    pub(crate) fn ready(&self) -> bool {
        self.installed() && !self.pattern.trim().is_empty()
    }
}

/// "3 files in LFS, 38.2 MB. 1 is still to download."
pub(crate) fn files_words(found: &LfsFound) -> String {
    if found.files == 0 {
        return "No file of the commit checked out is in LFS.".to_string();
    }
    let held = format!("{} in LFS, {}.", counted(found.files, "file", "files"), size_words(found.bytes.div_ceil(BYTES_IN_A_KIB)));
    match found.waiting {
        0 => format!("{held} All of them are here."),
        1 => format!("{held} 1 is still to download."),
        waiting => format!("{held} {waiting} are still to download."),
    }
}

pub(crate) fn tracked_note(pattern: &str) -> String {
    format!("Tracking {pattern} with Git LFS.\n{REVIEW}\nFiles already committed stay as they are; new and changed ones go to LFS.")
}

pub(crate) fn stopped_note(pattern: &str) -> String {
    format!("Stopped tracking {pattern}.\n{REVIEW}\nFiles already in LFS stay there.")
}

/// `before` and `after` are how many files were waiting.
pub(crate) fn downloaded_note(before: u64, after: u64) -> String {
    let arrived = counted(before.saturating_sub(after), "LFS file", "LFS files");
    match after {
        0 => format!("Downloaded {arrived}. None is waiting."),
        left => format!("Downloaded {arrived}. {} still waiting.", counted(left, "is", "are")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::LfsPattern;

    fn found() -> LfsFound {
        LfsFound {
            version: Some("3.8.1".into()),
            set_up: true,
            patterns: vec![
                LfsPattern { pattern: "*.psd".into(), source: ".gitattributes".into() },
                LfsPattern { pattern: "art/*.bin".into(), source: "art/.gitattributes".into() },
            ],
            files: 3,
            bytes: 40_055_603,
            waiting: 1,
        }
    }

    #[test]
    fn track_needs_git_lfs_and_a_pattern_that_is_not_tracked_at_the_top() {
        let mut prompt = LfsPrompt::new(found());
        assert!(!prompt.ready(), "nothing is typed");
        prompt.pattern = " *.psd ".into();
        assert_eq!(prompt.fault().as_deref(), Some("*.psd is already tracked."));
        prompt.pattern = "art/*.bin".into();
        assert_eq!(prompt.fault(), None, "a folder's own file does not stop the top one naming it");
        assert!(prompt.ready());

        let mut without = LfsPrompt::new(LfsFound::default());
        without.pattern = "*.zip".into();
        assert!(!without.ready(), "git-lfs is not installed");
    }

    #[test]
    fn the_files_are_said_with_their_size_and_how_many_wait() {
        assert_eq!(files_words(&found()), "3 files in LFS, 38.2 MB. 1 is still to download.");
        assert_eq!(files_words(&LfsFound { waiting: 0, files: 1, ..found() }), "1 file in LFS, 38.2 MB. All of them are here.");
        assert_eq!(files_words(&LfsFound::default()), "No file of the commit checked out is in LFS.");
    }

    #[test]
    fn the_note_after_a_download_says_what_came_and_what_waits() {
        assert_eq!(downloaded_note(3, 0), "Downloaded 3 LFS files. None is waiting.");
        assert_eq!(downloaded_note(3, 2), "Downloaded 1 LFS file. 2 are still waiting.");
        assert_eq!(downloaded_note(1, 1), "Downloaded 0 LFS files. 1 is still waiting.");
    }
}

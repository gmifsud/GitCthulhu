//! The Initialise window: the folder that would become a repository, the name it would have,
//! and what git would do there. All of it is shown before anything is created.

use std::path::Path;

/// The title of the system's folder picker.
pub(crate) const PICK_TITLE: &str = "Folder to initialise as a repository";
/// The folder field, so it can be given the caret.
pub(crate) const INIT_FOLDER_ID: &str = "init-folder";

/// What was found at the folder typed or picked. Read when the folder changes, never while
/// drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FolderCheck {
    /// Nothing typed yet.
    Blank,
    /// No such folder. This window never makes one: it is for a folder that exists.
    Missing,
    /// A file, not a folder.
    NotAFolder,
    /// It has a `.git` of its own: there is nothing to initialise, only to open.
    AlreadyRepository,
    /// A folder git can initialise.
    Ready {
        /// How many files and folders are directly in it.
        entries: usize,
        /// The repository this folder is inside, if any: initialising makes one within another.
        inside: Option<String>,
    },
}

/// Look at `folder` on disk.
pub(crate) fn check_folder(folder: &str) -> FolderCheck {
    let folder = folder.trim();
    if folder.is_empty() {
        return FolderCheck::Blank;
    }
    let path = Path::new(folder);
    if !path.exists() {
        return FolderCheck::Missing;
    }
    if !path.is_dir() {
        return FolderCheck::NotAFolder;
    }
    if path.join(".git").exists() {
        return FolderCheck::AlreadyRepository;
    }
    // A folder that cannot be listed counts as empty here; git says why if it cannot write.
    let entries = std::fs::read_dir(path).map_or(0, Iterator::count);
    let inside = path
        .ancestors()
        .skip(1)
        .find(|above| above.join(".git").exists())
        .map(|above| above.to_string_lossy().into_owned());
    FolderCheck::Ready { entries, inside }
}

/// The Initialise window's state.
#[derive(Debug, Clone)]
pub(crate) struct InitDialog {
    pub folder: String,
    pub check: FolderCheck,
    /// `git init` is running: the fields and buttons wait for it.
    pub running: bool,
    pub error: Option<String>,
}

impl InitDialog {
    pub(crate) fn new(folder: String) -> Self {
        let check = check_folder(&folder);
        Self { folder, check, running: false, error: None }
    }

    /// Another folder, typed or picked: look at it again and forget the last error.
    pub(crate) fn set_folder(&mut self, folder: String) {
        self.check = check_folder(&folder);
        self.folder = folder;
        self.error = None;
    }

    /// Look at the folder again: it may have changed on disk since it was typed.
    pub(crate) fn refresh(&mut self) {
        self.check = check_folder(&self.folder);
    }

    /// The folder as it is handed to git and to Open.
    pub(crate) fn target(&self) -> &str {
        self.folder.trim()
    }

    /// The name the repository will go by: its folder's name.
    pub(crate) fn name(&self) -> &str {
        crate::session::basename(self.target())
    }

    pub(crate) fn can_start(&self) -> bool {
        !self.running && matches!(self.check, FolderCheck::Ready { .. })
    }

    /// The folder is a repository already, so the window offers to open it instead.
    pub(crate) fn can_open(&self) -> bool {
        !self.running && self.check == FolderCheck::AlreadyRepository
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn nothing_typed_is_blank_and_cannot_start() {
        let dialog = InitDialog::new("   ".to_string());
        assert_eq!(dialog.check, FolderCheck::Blank);
        assert!(!dialog.can_start());
    }

    #[test]
    fn a_folder_that_is_not_there_is_never_made() {
        let root = tempfile::tempdir().expect("temp folder");
        let dialog = InitDialog::new(shown(&root.path().join("absent")));
        assert_eq!(dialog.check, FolderCheck::Missing);
        assert!(!dialog.can_start());
    }

    #[test]
    fn a_file_is_not_a_folder() {
        let root = tempfile::tempdir().expect("temp folder");
        let file = root.path().join("notes.txt");
        std::fs::write(&file, "x").expect("file");
        assert_eq!(check_folder(&shown(&file)), FolderCheck::NotAFolder);
    }

    #[test]
    fn a_plain_folder_is_ready_and_says_how_much_it_holds() {
        let root = tempfile::tempdir().expect("temp folder");
        let folder = root.path().join("billing-api");
        std::fs::create_dir_all(folder.join("src")).expect("folder");
        std::fs::write(folder.join("readme.md"), "x").expect("file");
        let dialog = InitDialog::new(format!("  {}  ", shown(&folder)));
        assert_eq!(dialog.check, FolderCheck::Ready { entries: 2, inside: None });
        assert!(dialog.can_start());
        assert_eq!(dialog.name(), "billing-api");
        assert_eq!(dialog.target(), shown(&folder));
    }

    #[test]
    fn a_repository_is_offered_to_open_not_to_initialise() {
        let root = tempfile::tempdir().expect("temp folder");
        std::fs::create_dir(root.path().join(".git")).expect("git folder");
        let dialog = InitDialog::new(shown(root.path()));
        assert_eq!(dialog.check, FolderCheck::AlreadyRepository);
        assert!(!dialog.can_start());
        assert!(dialog.can_open());
    }

    #[test]
    fn a_folder_inside_a_repository_names_the_one_around_it() {
        let root = tempfile::tempdir().expect("temp folder");
        std::fs::create_dir(root.path().join(".git")).expect("git folder");
        let inner = root.path().join("tools").join("scripts");
        std::fs::create_dir_all(&inner).expect("folder");
        assert_eq!(
            check_folder(&shown(&inner)),
            FolderCheck::Ready { entries: 0, inside: Some(shown(root.path())) }
        );
    }

    #[test]
    fn another_folder_is_looked_at_again_and_the_error_goes() {
        let root = tempfile::tempdir().expect("temp folder");
        let mut dialog = InitDialog::new(shown(&root.path().join("absent")));
        dialog.error = Some("git said no".to_string());
        dialog.set_folder(shown(root.path()));
        assert!(dialog.can_start());
        assert_eq!(dialog.error, None);
    }

    #[test]
    fn nothing_starts_twice() {
        let root = tempfile::tempdir().expect("temp folder");
        let mut dialog = InitDialog::new(shown(root.path()));
        dialog.running = true;
        assert!(!dialog.can_start());
    }
}

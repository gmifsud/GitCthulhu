//! Which git is run: the first on PATH, or the one chosen in Settings.

use core_domain::{DomainError, GitProgram, GitPrograms};
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

/// Found on PATH, as a shell finds it.
const GIT: &str = "git";
const GIT_FILE: &str = if cfg!(windows) { "git.exe" } else { GIT };
const VERSION_PREFIX: &str = "git version ";
/// Where git for Windows installs itself: for everyone, or for one user.
#[cfg(windows)]
const INSTALLED: [(&str, &str); 3] =
    [("ProgramFiles", r"Git\cmd"), ("ProgramW6432", r"Git\cmd"), ("LOCALAPPDATA", r"Programs\Git\cmd")];

/// `None` is the first on PATH.
static CHOSEN: RwLock<Option<PathBuf>> = RwLock::new(None);

fn chosen() -> Option<PathBuf> {
    CHOSEN.read().unwrap_or_else(PoisonError::into_inner).clone()
}

fn set_chosen(program: Option<PathBuf>) {
    *CHOSEN.write().unwrap_or_else(PoisonError::into_inner) = program;
}

fn unknown(why: String) -> DomainError {
    DomainError::Unknown(why)
}

fn found_here() -> Vec<PathBuf> {
    let folders: Vec<PathBuf> =
        std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
    // A new binding, not `mut`: nothing is added off Windows, where clippy would call `mut` unused.
    #[cfg(windows)]
    let folders: Vec<PathBuf> = folders
        .into_iter()
        .chain(INSTALLED.iter().filter_map(|(variable, inside)| Some(PathBuf::from(std::env::var_os(variable)?).join(inside))))
        .collect();
    let mut found: Vec<PathBuf> = Vec::new();
    // A relative entry would find a git in whatever folder the app runs in.
    for git in folders.into_iter().filter(|folder| folder.is_absolute()).map(|folder| folder.join(GIT_FILE)) {
        if git.is_file() && !found.iter().any(|known| known.as_os_str().eq_ignore_ascii_case(&git)) {
            found.push(git);
        }
    }
    found
}

/// What the git at `path` says it is.
fn ask(path: &Path) -> Result<GitProgram, DomainError> {
    let mut command = std::process::Command::new(path);
    command.arg("--version").stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let not_git = || unknown(format!("{} is not git", path.display()));
    let output = command.output().map_err(|_| not_git())?;
    let said = String::from_utf8_lossy(&output.stdout);
    let version = said.trim().strip_prefix(VERSION_PREFIX).ok_or_else(not_git)?;
    Ok(GitProgram { path: path.display().to_string(), version: version.to_string() })
}

/// The program every git command starts.
pub(crate) fn program() -> PathBuf {
    chosen().unwrap_or_else(|| PathBuf::from(GIT))
}

/// Use the saved choice from the start. One that is gone is passed over: git still works, and
/// Settings says so.
pub fn use_git_at_start(path: &str) {
    set_chosen(Some(PathBuf::from(path)).filter(|path| path.is_absolute() && path.is_file()));
}

/// PATH with the folder of a chosen git first, for a program that finds git by itself.
pub(crate) fn path_with_chosen() -> Option<std::ffi::OsString> {
    let folder = chosen()?.parent()?.to_path_buf();
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(folder).chain(std::env::split_paths(&path))).ok()
}

pub struct ChosenGit;

impl GitPrograms for ChosenGit {
    fn here(&self) -> Vec<String> {
        found_here().iter().map(|path| path.display().to_string()).collect()
    }

    fn in_use(&self) -> Result<GitProgram, DomainError> {
        let path = chosen().or_else(|| found_here().into_iter().next());
        ask(&path.ok_or_else(|| unknown("There is no git on PATH".to_string()))?)
    }

    fn choose(&self, path: &str) -> Result<GitProgram, DomainError> {
        if path.is_empty() {
            set_chosen(None);
            return self.in_use();
        }
        let program = Path::new(path);
        if !program.is_absolute() || !program.is_file() {
            return Err(unknown(format!("{path} is not there")));
        }
        // Before it is started: a program with a window would open it and never answer.
        if !program.file_name().is_some_and(|name| name.eq_ignore_ascii_case(GIT_FILE)) {
            return Err(unknown(format!("{path} is not git")));
        }
        let git = ask(program)?;
        set_chosen(Some(program.to_path_buf()));
        Ok(git)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(path: &Path) -> String {
        match ChosenGit.choose(path.to_str().expect("utf-8")) {
            Err(DomainError::Unknown(why)) => why,
            other => panic!("refused: {other:?}"),
        }
    }

    /// One test: the choice is one for the whole program. Every git it chooses is a real one, so
    /// the tests beside it go on.
    #[test]
    fn another_git_is_used_once_it_says_it_is_one() {
        let first = ChosenGit.here().into_iter().next().expect("git is on PATH");
        let version = ChosenGit.in_use().expect("git runs").version;
        assert!(version.starts_with(|digit: char| digit.is_ascii_digit()), "{version}");
        assert_eq!(program(), Path::new("git"));
        assert_eq!(path_with_chosen(), None);

        let chosen = ChosenGit.choose(&first).expect("a git");
        assert_eq!((chosen.path.as_str(), chosen.version.as_str()), (first.as_str(), version.as_str()));
        assert_eq!(program(), Path::new(&first));
        assert_eq!(ChosenGit.in_use(), Ok(chosen));
        let path = path_with_chosen().expect("another PATH");
        assert_eq!(std::env::split_paths(&path).next().as_deref(), Path::new(&first).parent());

        let folder = tempfile::tempdir().expect("a folder");
        let gone = folder.path().join("git.exe");
        assert!(refusal(&gone).contains("is not there"));
        std::fs::write(&gone, "not a program").expect("written");
        assert!(refusal(&gone).contains("is not git"));
        // By its name: started, a program with a window would open it and never answer.
        let other = std::env::current_exe().expect("this test");
        assert!(refusal(&other).contains("is not git"));
        assert_eq!(program(), Path::new(&first), "a refusal changes nothing");

        use_git_at_start(folder.path().join("gone").to_str().expect("utf-8"));
        assert_eq!(program(), Path::new("git"), "one that is gone is passed over");
        use_git_at_start(&first);
        assert_eq!(program(), Path::new(&first));
        assert_eq!(ChosenGit.choose("").expect("git runs").path, first, "back to the first found");
        assert_eq!(program(), Path::new("git"));
    }
}

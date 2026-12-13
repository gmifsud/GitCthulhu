//! Starts the user's editor for Jump to Source.
//!
//! The file comes from a repository the user may not control, so nothing here goes through a
//! shell: the program and its arguments are handed to the system one by one. A batch file
//! (VS Code's `code` is `code.cmd`) is the exception Windows forces: the standard library runs
//! it with its own escaping, and refuses arguments it cannot escape.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use core_domain::{editor_invocation, DomainError, EditorLauncher};

/// What to do about a file the default program cannot be trusted with.
const SET_AN_EDITOR: &str = "set Editor command under Settings → Git";

/// Extensions whose default program commonly runs the file. Windows is asked as well
/// ([`windows::runs`]), but it knows only its own: these belong to programs installed later.
const RUN_BY_DEFAULT: &[&str] = &[
    "ahk", "appimage", "au3", "bash", "command", "desktop", "fish", "jar", "jnlp", "lua", "php", "pl", "ps1", "py", "pyc",
    "pyw", "pyz", "pyzw", "rb", "rbw", "run", "scpt", "sh", "tcl", "terminal", "tool", "workflow", "zsh",
];

/// Runs the command under Settings → Git, or the file's default program when there is none.
pub struct ProcessEditor;

impl EditorLauncher for ProcessEditor {
    fn open(&self, command: &str, file: &Path, line: u32) -> Result<(), DomainError> {
        match editor_invocation(command, file, line) {
            Some((program, arguments)) => start(&program, &arguments),
            None => {
                refuse_to_run(file)?;
                open_by_default(file)
            }
        }
    }
}

fn unknown(text: String) -> DomainError {
    DomainError::Unknown(text)
}

/// Starts `program` with no console and no input or output of ours, and leaves it: it lives on
/// when GitCthulhu closes.
fn start(program: &str, arguments: &[String]) -> Result<(), DomainError> {
    let mut command = Command::new(find(program)?);
    command.args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    detach(&mut command);
    let child = command.spawn().map_err(|error| unknown(format!("{program}: {error}")))?;
    leave(child);
    Ok(())
}

/// The program to start: a full path, or a name on PATH. A path relative to the current folder
/// is refused, since that folder may be the repository.
fn find(program: &str) -> Result<PathBuf, DomainError> {
    let path = Path::new(program);
    let bare = !program.contains(std::path::is_separator) && !(cfg!(windows) && program.contains(':'));
    if !path.is_absolute() && !bare {
        return Err(unknown(format!("{program} is neither a full path nor a name on PATH")));
    }
    #[cfg(windows)]
    {
        let variable = |name: &str| std::env::var_os(name).unwrap_or_default();
        let folders: Vec<PathBuf> = std::env::split_paths(&variable("PATH")).collect();
        windows::find(path, &folders, &variable("PATHEXT").to_string_lossy())
            .ok_or_else(|| unknown(format!("{program} was not found")))
    }
    #[cfg(not(windows))]
    Ok(path.to_path_buf())
}

/// Refuses a file that its default program would run instead of showing: opening the source of a
/// `.bat` or `.py` from someone's repository must never execute it. A name with no extension is
/// refused too, since the system then guesses (Windows may even try `name.exe` beside it).
fn refuse_to_run(file: &Path) -> Result<(), DomainError> {
    let name = file.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    // Windows drops dots and spaces at the end of a name, and reads `.gitignore` as an extension.
    let extension = match name.trim_end_matches(['.', ' ']).rsplit_once('.') {
        Some((_, extension)) => extension.to_ascii_lowercase(),
        None => return Err(unknown(format!("a file with no extension has no default program: {SET_AN_EDITOR}"))),
    };
    #[cfg(windows)]
    let runs = windows::runs(&extension);
    #[cfg(not(windows))]
    let runs = false;
    if runs || RUN_BY_DEFAULT.contains(&extension.as_str()) {
        return Err(unknown(format!("the default program for .{extension} files may run them: {SET_AN_EDITOR}")));
    }
    Ok(())
}

#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    /// No console flashes up for a batch file.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    /// Ctrl+C in a console GitCthulhu was started from is not the editor's.
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    // `cmd` looks for programs in its folder first, so a batch file must not start in ours: it
    // may be the repository.
    if let Some(folder) = Path::new(command.get_program()).parent().map(Path::to_path_buf) {
        command.current_dir(folder);
    }
    command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
}

#[cfg(not(windows))]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    // Ctrl+C in the terminal GitCthulhu was started from is not the editor's.
    command.process_group(0);
}

/// Windows needs nothing more: a process outlives the handle to it.
#[cfg(windows)]
fn leave(child: std::process::Child) {
    drop(child);
}

/// Elsewhere a finished child stays listed until its parent has asked how it ended.
#[cfg(not(windows))]
fn leave(mut child: std::process::Child) {
    std::thread::spawn(move || child.wait());
}

#[cfg(windows)]
use windows::open_by_default;

#[cfg(not(windows))]
fn open_by_default(file: &Path) -> Result<(), DomainError> {
    const OPENER: &str = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    start(OPENER, &[file.to_string_lossy().into_owned()])
}

#[cfg(windows)]
mod windows {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};

    use core_domain::DomainError;
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::UI::Shell::{AssocIsDangerous, ShellExecuteW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    /// What `CreateProcess` and the standard library can start, in PATHEXT's usual order.
    const RUNNABLE: [&str; 4] = ["com", "exe", "bat", "cmd"];

    /// `program` as a shell would find it. The standard library finds only `.exe` files on PATH,
    /// and VS Code's `code` is `code.cmd`, beside a `code` that is a shell script: a name is
    /// taken as it is only when it has an extension. PATH entries that are not full paths are
    /// skipped, as they would be looked up from the current folder.
    pub(super) fn find(program: &Path, folders: &[PathBuf], path_ext: &str) -> Option<PathBuf> {
        let mut extensions: Vec<String> = path_ext
            .split(';')
            .map(|extension| extension.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|extension| RUNNABLE.contains(&extension.as_str()))
            .collect();
        if extensions.is_empty() {
            extensions = RUNNABLE.map(str::to_string).to_vec();
        }
        let in_folder = |base: PathBuf| {
            let as_it_is = base.extension().is_some().then(|| base.clone());
            let extended = extensions.iter().map(|extension| {
                let mut name = base.clone().into_os_string();
                name.push(".");
                name.push(extension);
                PathBuf::from(name)
            });
            as_it_is.into_iter().chain(extended).find(|candidate| is_program(candidate))
        };
        if program.is_absolute() {
            return in_folder(program.to_path_buf());
        }
        folders.iter().filter(|folder| folder.is_absolute()).find_map(|folder| in_folder(folder.join(program)))
    }

    /// A file there, not followed: a Store app's alias (`wt.exe`) is a link that cannot be read.
    fn is_program(path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|found| !found.is_dir())
    }

    fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
        text.as_ref().encode_wide().chain(std::iter::once(0)).collect()
    }

    /// Whether Windows itself counts files with `extension` (no dot) as dangerous to open.
    pub(super) fn runs(extension: &str) -> bool {
        let dotted = wide(format!(".{extension}"));
        // SAFETY: a zero-terminated string that outlives the call.
        RUNNABLE.contains(&extension) || unsafe { AssocIsDangerous(dotted.as_ptr()) } != 0
    }

    /// The file's default program. `ShellExecuteW` takes the file as a value of its own, where
    /// `explorer.exe` would read commas and switches out of a command line.
    pub(super) fn open_by_default(file: &Path) -> Result<(), DomainError> {
        let path = wide(file);
        // SAFETY: zero-terminated strings that outlive the call, and null where it is allowed.
        // COM is left as it was found: uninitialised only if this call initialised it.
        let result = unsafe {
            let com = CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
            let result = ShellExecuteW(null_mut(), null(), path.as_ptr(), null(), null(), SW_SHOWNORMAL);
            let error = std::io::Error::last_os_error();
            if com >= 0 {
                CoUninitialize();
            }
            // Above 32 it worked: the value is a relic, not a handle.
            if result as usize > 32 { Ok(()) } else { Err(error) }
        };
        result.map_err(|error| DomainError::Unknown(format!("no program opened the file: {error}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(result: Result<(), DomainError>) -> String {
        match result {
            Err(DomainError::Unknown(reason)) => reason,
            other => panic!("an error, not {other:?}"),
        }
    }

    #[test]
    fn a_program_that_is_not_there_is_an_error() {
        let file = std::env::temp_dir().join("a.txt");
        let missing = reason(ProcessEditor.open("no-such-editor-gitcthulhu {file}", &file, 1));
        assert!(missing.contains("no-such-editor-gitcthulhu"), "{missing}");
        let folder = tempfile::tempdir().expect("a folder");
        let full = folder.path().join("my editor.exe");
        let missing = reason(ProcessEditor.open(&format!("\"{}\" {{file}}", full.display()), &file, 1));
        assert!(missing.contains("my editor.exe"), "{missing}");
    }

    #[test]
    fn a_program_relative_to_the_current_folder_is_refused() {
        let file = std::env::temp_dir().join("a.txt");
        for command in ["./ed", "tools/ed {file}", if cfg!(windows) { r"C:ed.exe" } else { "../ed" }] {
            let refused = reason(ProcessEditor.open(command, &file, 1));
            assert!(refused.contains("neither a full path nor a name on PATH"), "{refused}");
        }
    }

    #[test]
    fn the_default_program_never_gets_a_file_it_may_run() {
        for name in ["evil.sh", "EVIL.PY", "x.tar.jar", "evil.ps1", "Makefile", "evil.py.", "name."] {
            let refused = reason(ProcessEditor.open("", Path::new(name), 1));
            assert!(refused.contains("Settings → Git"), "{name}: {refused}");
        }
        for name in ["a.txt", "a.cs", "a.rs", ".gitignore", "a.b.md"] {
            assert_eq!(refuse_to_run(Path::new(name)), Ok(()), "{name}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_says_which_files_it_runs() {
        for name in ["a.exe", "a.BAT", "a.cmd", "a.com", "a.js", "a.vbs", "a.lnk", "a.hta", "a.reg", "a.msi", "a.bat. ."] {
            assert!(refuse_to_run(Path::new(name)).is_err(), "{name}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_name_is_found_on_path_with_its_extension() {
        let root = tempfile::tempdir().expect("a folder");
        let folder = |name: &str, files: &[&str]| {
            let folder = root.path().join(name);
            std::fs::create_dir(&folder).expect("a folder");
            for file in files {
                std::fs::write(folder.join(file), "").expect("a file");
            }
            folder
        };
        // As VS Code installs itself: a shell script, and the batch file Windows runs.
        let code = folder("code", &["code", "code.cmd"]);
        let both = folder("both", &["code.exe", "code.cmd", "tool1.2.exe"]);
        let find = |program: &str, folders: &[PathBuf]| windows::find(Path::new(program), folders, ".COM;.EXE;.BAT;.CMD;.JS");
        assert_eq!(find("code", std::slice::from_ref(&code)), Some(code.join("code.cmd")));
        assert_eq!(find("code", &[code.clone(), both.clone()]), Some(code.join("code.cmd")), "the first folder wins");
        assert_eq!(find("code", std::slice::from_ref(&both)), Some(both.join("code.exe")), "then PATHEXT's order");
        assert_eq!(find("code.cmd", std::slice::from_ref(&both)), Some(both.join("code.cmd")));
        assert_eq!(find("tool1.2", std::slice::from_ref(&both)), Some(both.join("tool1.2.exe")));
        assert_eq!(find("code", &[PathBuf::from("."), PathBuf::new()]), None, "never the current folder");
        // A full path needs no PATH, and may leave its extension out.
        let full = both.join("code");
        assert_eq!(find(&full.to_string_lossy(), &[]), Some(both.join("code.exe")));
        assert_eq!(windows::find(Path::new("code"), std::slice::from_ref(&code), ""), Some(code.join("code.cmd")), "no PATHEXT");
    }

    /// Where [`the_editor_started`] writes the arguments it was given.
    const RECORD: &str = "GITCTHULHU_TEST_EDITOR_RECORD";

    /// Not a test: what the batch file below runs, as `code.cmd` runs `Code.exe`. It writes down
    /// its arguments after `--`, one per line.
    #[test]
    #[ignore = "started by a_hostile_name_reaches_a_batch_file_whole_or_not_at_all"]
    fn the_editor_started() {
        let Some(record) = std::env::var_os(RECORD) else { return };
        let given: Vec<String> =
            std::env::args().skip_while(|argument| argument != "--").skip(1).map(|argument| format!("{argument:?}")).collect();
        let draft = PathBuf::from(&record).with_extension("draft");
        std::fs::write(&draft, given.join("\n")).expect("written");
        std::fs::rename(&draft, record).expect("in place, whole");
    }

    #[cfg(windows)]
    #[test]
    fn a_hostile_name_reaches_a_batch_file_whole_or_not_at_all() {
        let folder = tempfile::tempdir().expect("a folder");
        let tools = folder.path().join("my tools");
        std::fs::create_dir(&tools).expect("a folder");
        let record = folder.path().join("record.txt");
        let batch = tools.join("code.cmd");
        let this = std::env::current_exe().expect("this test");
        std::fs::write(
            &batch,
            format!(
                "@echo off\r\nsetlocal\r\nset {RECORD}={}\r\n\"{}\" --ignored --exact editor::tests::the_editor_started -- %*\r\n",
                record.display(),
                this.display()
            ),
        )
        .expect("a batch file");
        // What a name would run if it got out: it leaves this behind, wherever it runs.
        let canary = folder.path().join("canary");
        let out = canary.display();

        let names = [
            "plain.cs".to_string(),
            "my file.cs".to_string(),
            "-x.cs".to_string(),
            "a&b.cs".to_string(),
            format!("a&echo x>{out}&b.cs"),
            format!("a\"&echo x>{out}&\".cs"),
            format!("a\" & echo x>{out} & \"b c.cs"),
            format!("a|echo x>{out}.cs"),
            "%PATH%.cs".to_string(),
            "%CMDCMDLINE:~-1%&b.cs".to_string(),
            "a^b!c!.cs".to_string(),
            "a;b,c=d.cs".to_string(),
            "a(b)'c`.cs".to_string(),
            "caf\u{e9} \u{65e5}\u{672c}.cs".to_string(),
            format!("a\r\necho x>{out}\r\n.cs"),
            "ends in\\".to_string(),
        ];
        let command = format!("\"{}\" -g \"{{file}}:{{line}}\"", tools.join("code").display());
        let mut whole = 0;
        for name in &names {
            let _ = std::fs::remove_file(&record);
            match ProcessEditor.open(&command, Path::new(name), 7) {
                Ok(()) => {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
                    while !record.exists() && std::time::Instant::now() < deadline {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    let given = std::fs::read_to_string(&record).expect("the batch file ran its program");
                    assert_eq!(given, format!("{:?}\n{:?}", "-g", format!("{name}:7")), "{name:?}");
                    whole += 1;
                }
                // Refused before anything started: the standard library could not escape it.
                Err(DomainError::Unknown(reason)) => {
                    assert!(name.contains(['"', '\r', '\n']), "{name:?} is a name Windows allows: {reason}");
                }
                Err(other) => panic!("{other:?}"),
            }
            assert!(!canary.exists(), "{name:?} ran a command");
        }
        assert!(whole >= 12, "{whole}");
    }
}

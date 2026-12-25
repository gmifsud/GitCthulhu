//! Starts the user's editor for Jump to Source.
//!
//! The file comes from a repository the user may not control, so nothing here goes through a
//! shell: the program and its arguments are handed to the system one by one. A batch file
//! (VS Code's `code` is `code.cmd`) is the exception Windows forces: the standard library runs
//! it with its own escaping, and refuses arguments it cannot escape.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use core_domain::{editor_invocation, DomainError, EditorLauncher};

/// What to do about a file that is not opened in its default program.
const SET_AN_EDITOR: &str = "set Editor command under Settings → Git";

/// What the default program may be given when no editor is set: plain text and source that
/// Windows neither runs nor draws with scripts in it. A list of what is allowed, not of what is
/// refused: the file is from a repository the user may not control, any program installed later
/// can claim an extension and run its files, and a type nobody thought of must be refused. So
/// scripts, web pages, XML (a browser follows its stylesheets) and project files (an IDE may run
/// the build on load) are left out on purpose; when in doubt, leave it out.
const SHOWN_BY_DEFAULT: &[&str] = &[
    "c", "cc", "cpp", "cs", "css", "diff", "editorconfig", "fs", "gitattributes", "gitignore", "go", "h", "hpp", "ini", "java",
    "json", "kt", "less", "log", "markdown", "md", "patch", "proto", "rs", "rst", "scss", "sql", "swift", "toml", "ts", "tsx",
    "txt", "yaml", "yml",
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
pub(crate) fn find(program: &str) -> Result<PathBuf, DomainError> {
    let path = Path::new(program);
    let bare = !program.contains(std::path::is_separator) && !(cfg!(windows) && program.contains(':'));
    if !path.is_absolute() && !bare {
        return Err(unknown(format!("{program} is neither a full path nor a name on PATH")));
    }
    let variable = |name: &str| std::env::var_os(name).unwrap_or_default();
    let folders: Vec<PathBuf> = std::env::split_paths(&variable("PATH")).collect();
    #[cfg(windows)]
    let found = windows::find(path, &folders, &variable("PATHEXT").to_string_lossy());
    #[cfg(not(windows))]
    let found = unix::find(path, &folders);
    found.ok_or_else(|| unknown(format!("{program} was not found")))
}

#[cfg(not(windows))]
mod unix {
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    /// `program` as a shell would find it, but never from the current folder: PATH entries that
    /// are not full paths (`.`, or an empty one) are skipped.
    pub(super) fn find(program: &Path, folders: &[PathBuf]) -> Option<PathBuf> {
        let runs = |path: &PathBuf| std::fs::metadata(path).is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0);
        if program.is_absolute() {
            return Some(program.to_path_buf()).filter(runs);
        }
        folders.iter().filter(|folder| folder.is_absolute()).map(|folder| folder.join(program)).find(runs)
    }
}

/// Refuses a file that its default program might run instead of showing: opening the source of a
/// `.bat` or `.py` from someone's repository must never execute it. Both the name given, which
/// picks the program, and the name of the file itself, at the end of any link, must be allowed.
fn refuse_to_run(file: &Path) -> Result<(), DomainError> {
    let real = file.canonicalize().map_err(|error| unknown(error.to_string()))?;
    refuse_name(file)?;
    refuse_name(&real)
}

/// The check on one name, as it is written: Windows drops dots and spaces at the end of a name,
/// and reads what follows a `:` as a stream in the file, so no such name has an allowed end. With
/// no extension the system guesses, and Windows may even try `name.exe` beside the file.
fn refuse_name(file: &Path) -> Result<(), DomainError> {
    let name = file.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    // `.gitignore` is all extension, as Windows reads it.
    let Some((_, extension)) = name.rsplit_once('.') else {
        return Err(unknown(format!("a file with no extension is not opened in its default program: {SET_AN_EDITOR}")));
    };
    if name.contains(':') || !SHOWN_BY_DEFAULT.contains(&extension.to_ascii_lowercase().as_str()) {
        return Err(unknown(format!("a .{extension} file is not opened in its default program: {SET_AN_EDITOR}")));
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn detach(command: &mut Command) {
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
pub(crate) fn detach(command: &mut Command) {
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

/// Open `address`, which the caller has checked is a web address, in the browser.
pub(crate) fn open_address(address: &str) -> Result<(), DomainError> {
    #[cfg(windows)]
    return windows::open_by_default(Path::new(address));
    #[cfg(not(windows))]
    open_by_default(Path::new(address))
}

#[cfg(not(windows))]
fn open_by_default(file: &Path) -> Result<(), DomainError> {
    const OPENER: &str = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    start(OPENER, &[file.to_string_lossy().into_owned()])
}

#[cfg(windows)]
mod windows {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};

    use core_domain::DomainError;
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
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

    /// Windows' own folder (`C:\Windows\System32`): no repository's files are in it.
    pub(super) fn system_folder() -> std::io::Result<PathBuf> {
        let mut folder = [0_u16; 260];
        // SAFETY: the buffer is as long as it is said to be, and outlives the call.
        let length = unsafe { GetSystemDirectoryW(folder.as_mut_ptr(), folder.len() as u32) } as usize;
        match folder.get(..length) {
            Some(folder) if length > 0 => Ok(PathBuf::from(std::ffi::OsString::from_wide(folder))),
            _ => Err(std::io::Error::last_os_error()),
        }
    }

    /// The file's default program. `ShellExecuteW` takes the file as a value of its own, where
    /// `explorer.exe` would read commas and switches out of a command line. The program starts in
    /// the system folder: ours may be the repository, whose files it could load as its own.
    pub(super) fn open_by_default(file: &Path) -> Result<(), DomainError> {
        let path = wide(file);
        let folder = wide(system_folder().map_err(|error| DomainError::Unknown(error.to_string()))?);
        // SAFETY: zero-terminated strings that outlive the call, and null where it is allowed.
        // COM is left as it was found: uninitialised only if this call initialised it.
        let result = unsafe {
            let com = CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
            let result = ShellExecuteW(null_mut(), null(), path.as_ptr(), null(), folder.as_ptr(), SW_SHOWNORMAL);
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

    /// `name` as a real file in `folder`, refused or not when no editor is set.
    fn allowed(folder: &Path, name: &str) -> bool {
        let file = folder.join(name);
        std::fs::write(&file, "").expect("a file");
        refuse_to_run(&file).is_ok()
    }

    #[test]
    fn the_default_program_gets_plain_text_and_source() {
        let folder = tempfile::tempdir().expect("a folder");
        for name in ["a.txt", "a.md", "a.cs", "a.rs", "a.b.json", ".gitignore", "UPPER.CS", "Mixed.Md", "my file.txt"] {
            assert!(allowed(folder.path(), name), "{name}");
        }
    }

    #[test]
    fn the_default_program_gets_nothing_else() {
        let folder = tempfile::tempdir().expect("a folder");
        let names = [
            // Run by Windows or by an interpreter.
            "a.py", "a.pyw", "a.js", "a.jse", "a.vbs", "a.ps1", "a.bat", "a.cmd", "a.sh", "a.reg", "a.hta", "a.exe", "a.lnk",
            "a.jar", "EVIL.PY", "Evil.Bat",
            // Drawn by a browser, script and all.
            "a.html", "a.htm", "a.xhtml", "a.svg", "a.xml",
            // Opened by an IDE that may run the build on load.
            "a.sln", "a.csproj",
            // Nobody knows.
            "a.unheardof", "a.txt.unheardof", "Makefile", "txt",
        ];
        for name in names {
            assert!(!allowed(folder.path(), name), "{name}");
            let refused = reason(ProcessEditor.open("", &folder.path().join(name), 1));
            assert!(refused.ends_with("opened in its default program: set Editor command under Settings → Git"), "{name}: {refused}");
        }
        assert!(refuse_to_run(&folder.path().join("gone.txt")).is_err(), "no such file");
    }

    #[test]
    fn a_name_windows_rewrites_is_refused() {
        let folder = tempfile::tempdir().expect("a folder");
        assert!(allowed(folder.path(), "a.txt"));
        for name in ["a.txt.", "a.txt ", "a.txt. .", "a.bat.", "a.txt:b.exe", "a.bat:b.txt", "a.txt::$DATA", "a."] {
            assert!(refuse_to_run(&folder.path().join(name)).is_err(), "{name:?}");
        }
    }

    /// The link's name picks the program and its target holds the text: both must be allowed.
    #[test]
    fn a_link_is_judged_by_both_its_names() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = |name: &str| folder.path().join(name);
        let link = |target: &str, link: &str| {
            #[cfg(windows)]
            return std::os::windows::fs::symlink_file(at(target), at(link));
            #[cfg(unix)]
            return std::os::unix::fs::symlink(at(target), at(link));
        };
        std::fs::write(at("run.bat"), "").expect("a file");
        std::fs::write(at("text.txt"), "").expect("a file");
        // Windows lets only some users make file links.
        if link("run.bat", "notes.txt").is_err() {
            eprintln!("skipped: no right to make a link");
            return;
        }
        assert!(refuse_to_run(&at("notes.txt")).is_err());
        link("text.txt", "text.bat").expect("a link");
        assert!(refuse_to_run(&at("text.bat")).is_err());
        link("text.txt", "also.txt").expect("a link");
        assert!(refuse_to_run(&at("also.txt")).is_ok());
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
        // As JetBrains Toolbox installs Rider, and as Zed installs itself.
        let toolbox = folder("toolbox", &["Rider", "Rider.cmd"]);
        let zed = folder("zed", &["Zed.exe"]);
        let same = |found: Option<PathBuf>, wanted: PathBuf| {
            let found = found.expect("found").canonicalize().expect("there");
            assert_eq!(found, wanted.canonicalize().expect("there"));
        };
        same(find("rider", &[zed.clone(), toolbox.clone()]), toolbox.join("Rider.cmd"));
        same(find("zed", &[toolbox, zed.clone()]), zed.join("Zed.exe"));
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
    #[ignore = "started by opens_hostile_names"]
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
    fn the_default_program_starts_in_the_system_folder() {
        let folder = windows::system_folder().expect("a folder");
        assert!(folder.is_absolute() && folder.join("cmd.exe").is_file(), "{folder:?}");
    }

    #[cfg(not(windows))]
    #[test]
    fn a_name_is_never_found_from_the_current_folder() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().expect("a folder");
        let program = folder.path().join("ed");
        std::fs::write(&program, "").expect("a file");
        let here = std::env::current_dir().expect("a folder");
        let up: PathBuf = here.components().skip(1).map(|_| "..").collect();
        let relative = up.join(folder.path().strip_prefix("/").expect("a full path"));
        let full = [folder.path().to_path_buf()];
        assert_eq!(unix::find(Path::new("ed"), &full), None, "it cannot be run");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("set");
        assert_eq!(unix::find(Path::new("ed"), &full), Some(program.clone()));
        assert!(relative.join("ed").is_file(), "the relative folder is the same one");
        assert_eq!(unix::find(Path::new("ed"), &[relative, PathBuf::new(), PathBuf::from(".")]), None);
        assert_eq!(unix::find(&program, &[]), Some(program.clone()));
    }

    /// Opens hostile names with `batch` (its text, given the line that runs this program as
    /// [`the_editor_started`] with `%*`): each must arrive whole as one argument, or be refused,
    /// and none may run the command in it.
    #[cfg(windows)]
    fn opens_hostile_names(name_of_batch: &str, command: &str, batch: impl Fn(&str) -> String) {
        let folder = tempfile::tempdir().expect("a folder");
        let tools = folder.path().join("my tools");
        std::fs::create_dir(&tools).expect("a folder");
        let record = folder.path().join("record.txt");
        let this = std::env::current_exe().expect("this test");
        let run = format!("\"{}\" --ignored --exact editor::tests::the_editor_started -- %*", this.display());
        let text = format!("@echo off\r\nset {RECORD}={}\r\n{}", record.display(), batch(&run));
        std::fs::write(tools.join(format!("{name_of_batch}.cmd")), text).expect("a batch file");
        // What a name would run if it got out: it leaves this behind, wherever it runs.
        let canary = folder.path().join("canary");
        let out = canary.display();

        let names = [
            "plain.cs".to_string(),
            "my file.cs".to_string(),
            "-x.cs".to_string(),
            "a&b.cs".to_string(),
            format!("a&echo x>{out}&b.cs"),
            format!("a b&echo x>{out}&c d.cs"),
            format!("a\"&echo x>{out}&\".cs"),
            format!("a\" & echo x>{out} & \"b c.cs"),
            format!("a|echo x>{out}.cs"),
            "%PATH%.cs".to_string(),
            "%CMDCMDLINE:~-1%&b.cs".to_string(),
            "a^b!c!.cs".to_string(),
            "!PATH!^&a.cs".to_string(),
            "--wait.cs".to_string(),
            "a;b,c=d.cs".to_string(),
            "a(b)'c`.cs".to_string(),
            "caf\u{e9} \u{65e5}\u{672c}.cs".to_string(),
            format!("a\r\necho x>{out}\r\n.cs"),
            "ends in\\".to_string(),
        ];
        let command = command.replace("PROGRAM", &format!("\"{}\"", tools.join(name_of_batch).display()));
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
                    let (_, wanted) = editor_invocation(&command, Path::new(name), 7).expect("a command");
                    let wanted: Vec<String> = wanted.iter().map(|argument| format!("{argument:?}")).collect();
                    assert_eq!(given, wanted.join("\n"), "{name:?}");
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
        assert!(whole >= 15, "{whole}");
    }

    #[cfg(windows)]
    #[test]
    fn a_hostile_name_reaches_a_batch_file_whole_or_not_at_all() {
        opens_hostile_names("code", r#"PROGRAM -g "{file}:{line}""#, |run| format!("setlocal\r\n{run}\r\n"));
    }

    /// The same through JetBrains Toolbox's `Rider.cmd`, line for line: it reads its arguments
    /// three times over, once with delayed expansion. Only `/b` is added, so that the recorder,
    /// a console program where Rider is not, opens no console.
    #[cfg(windows)]
    #[test]
    fn a_hostile_name_reaches_rider_whole_or_not_at_all() {
        opens_hostile_names("rider", r#"PROGRAM --line {line} "{file}""#, |run| {
            [
                "setlocal DisableDelayedExpansion",
                "set toolbox_args=%* ",
                "set \"toolbox_wait=\"",
                "setlocal EnableDelayedExpansion",
                "for %%a in (!toolbox_args!) do if \"%%~a\"==\"--wait\" set \"toolbox_wait=/wait\"",
                "endlocal & set \"toolbox_wait=%toolbox_wait%\"",
                &format!("set \"toolbox_args=\" & set \"toolbox_wait=\" & start \"\" /b %toolbox_wait% {run} & exit /b"),
                "",
            ]
            .join("\r\n")
        });
    }
}

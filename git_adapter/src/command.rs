use core_domain::DomainError;

/// What the program is called when it could not be run; [`crate::git_programs`] says which it is.
const GIT_EXECUTABLE: &str = "git";

pub(crate) const NO_PATHS: &str = "no paths to update";
pub(crate) const INVALID_PATH: &str = "a path is empty or contains a null byte";
pub(crate) const BLANK_COMMIT_MESSAGE: &str = "commit message is blank";

/// Run `git -C <repo_path> <args>`, returning git's own error text on failure.
pub(crate) fn run_git(repo_path: &str, args: &[&str]) -> Result<(), DomainError> {
    let output = git_command(repo_path, args).output().map_err(|error| {
        DomainError::Unknown(format!("could not run {GIT_EXECUTABLE}: {error}"))
    })?;
    if output.status.success() {
        Ok(())
    } else {
        Err(DomainError::Unknown(git_failure_text(&output)))
    }
}

/// Like [`run_git`], returning trimmed stdout when git exits successfully.
pub(crate) fn run_git_stdout(repo_path: &str, args: &[&str]) -> Result<String, DomainError> {
    run_git_patch(repo_path, args).map(|text| String::from_utf8_lossy(&text).trim().to_string())
}

/// Like [`run_git_stdout`], as git wrote it. For patches: the last line's blanks and line
/// end are the file's own, and its text need not be UTF-8.
pub(crate) fn run_git_patch(repo_path: &str, args: &[&str]) -> Result<Vec<u8>, DomainError> {
    let output = git_command(repo_path, args).output().map_err(|error| {
        DomainError::Unknown(format!("could not run {GIT_EXECUTABLE}: {error}"))
    })?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(DomainError::Unknown(git_failure_text(&output)))
    }
}

/// Run git and hand back its raw output whatever the exit code. For commands whose exit code
/// is not a failure signal (`diff --no-index` exits 1 when files differ) or whose stdout is bytes.
pub(crate) fn git_output(repo_path: &str, args: &[&str]) -> Result<std::process::Output, DomainError> {
    git_command(repo_path, args)
        .output()
        .map_err(|error| DomainError::Unknown(format!("could not run {GIT_EXECUTABLE}: {error}")))
}

/// How many times git was made ready to run in each repository, for tests that say how often it may be.
#[cfg(test)]
static STARTED: std::sync::Mutex<std::collections::BTreeMap<String, usize>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(test)]
pub(crate) fn started_in(repo_path: &str) -> usize {
    STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(repo_path).copied().unwrap_or(0)
}

pub(crate) fn git_program(repo_path: &str, args: &[&str]) -> std::process::Command {
    #[cfg(test)]
    {
        *STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(repo_path.to_string()).or_default() += 1;
    }
    let mut command = std::process::Command::new(crate::git_programs::program());
    // With its file cache on, as it is installed, git for Windows follows a `.gitignore` that is a
    // link, which may lead to a server; without, it refuses as git does elsewhere. `diff-files`
    // never reads ignore files, runs on every refresh and takes twice as long without the cache.
    if args.first() != Some(&"diff-files") {
        command.args(["-c", "core.fscache=false"]);
    }
    command
        .arg("-C")
        .arg(repo_path)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(test)]
    isolate_from_user_config(&mut command);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// The null device, which git reads as an empty config file.
#[cfg(test)]
const NULL_DEVICE: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// Under test, git reads no global or system config, so a developer's settings (hooks,
/// `push.default`, signing) cannot change results. Fixtures pin what they need locally.
#[cfg(test)]
pub(crate) fn isolate_from_user_config(command: &mut std::process::Command) {
    command
        .env("GIT_CONFIG_GLOBAL", NULL_DEVICE)
        .env("GIT_CONFIG_NOSYSTEM", "1");
}

fn git_command(repo_path: &str, args: &[&str]) -> std::process::Command {
    let mut command = git_program(repo_path, args);
    command.stdin(std::process::Stdio::null());
    command
}

/// Run git with `stdin` as the patch body. Used by `git apply`.
pub(crate) fn run_git_stdin(
    repo_path: &str,
    args: &[&str],
    stdin: &[u8],
) -> Result<(), DomainError> {
    use std::io::Write;
    let mut child = git_program(repo_path, args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| {
            DomainError::Unknown(format!("could not run {GIT_EXECUTABLE}: {error}"))
        })?;
    if let Some(mut pipe) = child.stdin.take() {
        pipe.write_all(stdin).map_err(|error| {
            DomainError::Unknown(format!("could not write to {GIT_EXECUTABLE}: {error}"))
        })?;
    }
    let output = child.wait_with_output().map_err(|error| {
        DomainError::Unknown(format!("could not run {GIT_EXECUTABLE}: {error}"))
    })?;
    if output.status.success() {
        Ok(())
    } else {
        Err(DomainError::Unknown(git_failure_text(&output)))
    }
}

/// Run git with `stdin` fed to it and return trimmed stdout. The input is written on its own
/// thread while stdout is drained, so a long reply cannot fill the pipe and stall both sides.
pub(crate) fn run_git_stdin_stdout(repo_path: &str, args: &[&str], stdin: Vec<u8>) -> Result<String, DomainError> {
    use std::io::Write;
    let run_error = |error: std::io::Error| DomainError::Unknown(format!("could not run {GIT_EXECUTABLE}: {error}"));
    let mut child = git_program(repo_path, args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(run_error)?;
    let mut pipe = child.stdin.take();
    let writer = std::thread::spawn(move || {
        if let Some(pipe) = pipe.as_mut() {
            // A git that exits early closes the pipe; its exit status says why.
            let _ = pipe.write_all(&stdin);
        }
        // Dropping the pipe sends end-of-input.
    });
    let output = child.wait_with_output().map_err(run_error)?;
    let _ = writer.join();
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(DomainError::Unknown(git_failure_text(&output)))
    }
}

/// Both streams, stderr first: `git merge` prints `CONFLICT (…)` on stdout while stderr may hold
/// only a warning, and `git commit` with a clean index writes its reason to stdout alone.
pub(crate) fn git_failure_text(output: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    [stderr.trim(), stdout.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Reject an empty list, an empty path, or a path containing NUL before git sees it.
fn validate_paths(paths: &[String]) -> Result<(), DomainError> {
    if paths.is_empty() {
        return Err(DomainError::Unknown(NO_PATHS.to_string()));
    }
    if paths
        .iter()
        .any(|path| path.is_empty() || path.contains('\0'))
    {
        return Err(DomainError::Unknown(INVALID_PATH.to_string()));
    }
    Ok(())
}

/// Makes git take a path as a name. Without it `[ab].txt` is a pattern that also matches `a.txt`.
pub(crate) const LITERAL: &str = "--literal-pathspecs";

/// `git -C <repo> <prefix>` on exactly `paths`. They go in through git's input: a list of any
/// length fits, where Windows allows a command line about 32,000 characters, and no path can be
/// read as a flag. `prefix` must be a command that takes `--pathspec-from-file`.
pub(crate) fn run_git_paths(
    repo_path: &str,
    prefix: &[&str],
    paths: &[String],
) -> Result<(), DomainError> {
    validate_paths(paths)?;
    let mut args = vec![LITERAL];
    args.extend_from_slice(prefix);
    args.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
    run_git_stdin_stdout(repo_path, &args, paths.join("\0").into_bytes()).map(|_| ())
}

#[cfg(test)]
mod failure_text_tests {
    use super::git_failure_text;

    fn output(stderr: &str, stdout: &str) -> std::process::Output {
        std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    #[test]
    fn a_failure_keeps_stderr_and_stdout() {
        let text = git_failure_text(&output("warning: x\n", "CONFLICT (content): Merge conflict in a.txt\n"));
        assert_eq!(text, "warning: x\nCONFLICT (content): Merge conflict in a.txt");
    }

    #[test]
    fn an_empty_stream_adds_nothing() {
        assert_eq!(git_failure_text(&output("", "nothing to commit\n")), "nothing to commit");
        assert_eq!(git_failure_text(&output("fatal: boom\n", "  \n")), "fatal: boom");
    }
}

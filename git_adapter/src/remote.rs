//! Running the commands that talk to a server, so that they can be stopped: a server that never
//! answers would otherwise hold the window for good.

use std::io::Read;
use std::process::{Child, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use core_domain::DomainError;

use crate::command::{git_failure_text, git_program};
use crate::unknown;

/// How often a running command is looked at.
const POLL: Duration = Duration::from_millis(50);

/// Why a command was stopped before its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stopped {
    Cancelled,
    OutOfTime(Duration),
}

/// Set from the window while a worker thread waits on git.
#[derive(Default)]
pub(crate) struct Stopper(AtomicBool);

impl Stopper {
    pub(crate) fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Run git to its end, or until it is stopped or out of time.
    pub(crate) fn output(&self, repo_path: &str, args: &[&str], limit: Option<Duration>) -> Result<Result<Output, Stopped>, DomainError> {
        // A stop asked for when nothing ran is not for this one.
        self.0.store(false, Ordering::Relaxed);
        let mut command = git_program(repo_path, args);
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // A group of its own, so the programs git starts are stopped with it.
            command.process_group(0);
        }
        let run_error = |error: std::io::Error| unknown(format!("could not run git: {error}"));
        let mut child = command.spawn().map_err(run_error)?;
        // Drained while it runs: a full pipe would stall git.
        let stdout = drain(child.stdout.take());
        let stderr = drain(child.stderr.take());
        let started = Instant::now();
        let mut stopped = None;
        let status = loop {
            if let Some(status) = child.try_wait().map_err(run_error)? {
                break status;
            }
            if stopped.is_none() {
                stopped = if self.0.load(Ordering::Relaxed) {
                    Some(Stopped::Cancelled)
                } else {
                    limit.filter(|limit| started.elapsed() >= *limit).map(Stopped::OutOfTime)
                };
                if stopped.is_some() {
                    kill_all(&mut child);
                }
            }
            std::thread::sleep(POLL);
        };
        // One that ended well just before the stop did its work.
        if let (Some(stopped), false) = (stopped, status.success()) {
            return Ok(Err(stopped));
        }
        Ok(Ok(Output { status, stdout: stdout.join().unwrap_or_default(), stderr: stderr.join().unwrap_or_default() }))
    }

    /// Like [`crate::command::run_git`], for a push in any of its forms.
    pub(crate) fn push(&self, repo_path: &str, args: &[&str]) -> Result<(), DomainError> {
        match self.output(repo_path, args, None)? {
            Ok(output) if output.status.success() => Ok(()),
            Ok(output) => Err(push_failure(repo_path, git_failure_text(&output))),
            Err(_) => Err(unknown("Push cancelled. If it had already reached the server, the next fetch shows it.")),
        }
    }
}

/// A failed push, by name when GitHub refused it over a workflow file. Which program signs git
/// in to that address is read from `credential.helper`, the last value git would use; no
/// credential is asked for or read.
pub(crate) fn push_failure(repo_path: &str, text: String) -> DomainError {
    let Some(mut refusal) = core_domain::workflow_refusal(&text) else {
        return DomainError::Unknown(text);
    };
    let address = core_domain::pushed_to(&text).unwrap_or_else(|| core_domain::GITHUB.to_string());
    let helper = crate::command::run_git_stdout(repo_path, &["config", "--get-urlmatch", "credential.helper", &address]).unwrap_or_default();
    refusal.source = core_domain::credential_source(&helper);
    DomainError::WorkflowRefused(refusal)
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut read = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut read);
        }
        read
    })
}

/// End git and what it started: `ssh` or `git-remote-https` is the one that waits on the server.
fn kill_all(child: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill").args(["-KILL", "--", &format!("-{}", child.id())]).status();
    }
    // Whatever became of the above, git itself ends.
    let _ = child.kill();
}

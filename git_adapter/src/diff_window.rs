//! Starts `cthulhu-resolve diff-window` and talks to it in JSON lines over its stdin and stdout.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use core_domain::{
    DiffWindowLauncher, DiffWindowReceiver, DiffWindowSender, DomainError, FromWindow, ToWindow,
    DIFF_WINDOW_PROTOCOL,
};

/// Said when the window speaks another protocol than this build.
pub(crate) const WINDOW_OUT_OF_DATE: &str = "Cthulhu Resolve is out of date: rebuild it";
/// How long a closed window gets to exit before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(2);

/// Runs the resolver at `resolver` in its `diff-window` mode; with no path, nothing is found.
pub(crate) struct ProcessLauncher {
    resolver: Option<PathBuf>,
    #[cfg(test)]
    env: Vec<(String, String)>,
}

impl ProcessLauncher {
    pub(crate) fn new(resolver: Option<PathBuf>) -> Self {
        Self {
            resolver,
            #[cfg(test)]
            env: Vec::new(),
        }
    }
}

impl DiffWindowLauncher for ProcessLauncher {
    fn found(&self) -> bool {
        self.resolver.as_ref().is_some_and(|path| path.is_file())
    }

    fn launch(&self) -> Result<(Box<dyn DiffWindowSender>, Box<dyn DiffWindowReceiver>), DomainError> {
        let resolver = self.resolver.as_ref().ok_or_else(|| unknown("Cthulhu Resolve is not built".to_string()))?;
        let mut command = Command::new(resolver);
        command
            .arg("diff-window")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        #[cfg(test)]
        command.envs(self.env.iter().map(|(key, value)| (key, value)));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            // The window makes its own; this only stops a console flashing up beside it.
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .map_err(|error| unknown(format!("could not start {}: {error}", resolver.display())))?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(unknown("could not connect to the diff window".to_string()));
        };
        // From here the sender owns the child, so every early return stops and reaps it.
        let mut sender = ProcessSender { child, stdin: Some(stdin) };
        let mut receiver = ProcessReceiver { reader: BufReader::new(stdout), finished: false };
        match receiver.receive() {
            Some(Ok(FromWindow::Hello { protocol })) if protocol == DIFF_WINDOW_PROTOCOL => {
                Ok((Box::new(sender), Box::new(receiver)))
            }
            Some(Ok(FromWindow::Hello { .. })) => Err(unknown(WINDOW_OUT_OF_DATE.to_string())),
            Some(Ok(other)) => Err(unknown(format!("The diff window did not say hello: {other:?}"))),
            Some(Err(error)) => Err(error),
            None => Err(unknown(format!("The diff window stopped: {}", sender.exit_reason()))),
        }
    }
}

fn unknown(text: String) -> DomainError {
    DomainError::Unknown(text)
}

/// The launcher for the resolver installed beside the app or built in this checkout.
pub(crate) fn launcher_for(resolver: Option<PathBuf>) -> ProcessLauncher {
    ProcessLauncher::new(resolver)
}

struct ProcessSender {
    child: Child,
    stdin: Option<ChildStdin>,
}

impl ProcessSender {
    /// Why the window is gone, for a message; waits for it, so call only once its output ended.
    fn exit_reason(&mut self) -> String {
        drop(self.stdin.take());
        match self.child.wait() {
            Ok(status) => format!("it exited with {status} before saying hello"),
            Err(error) => format!("could not tell how it ended: {error}"),
        }
    }
}

impl DiffWindowSender for ProcessSender {
    fn send(&mut self, message: &ToWindow) -> Result<(), DomainError> {
        let stdin = self.stdin.as_mut().ok_or_else(|| unknown("The diff window stopped: its input is closed".to_string()))?;
        let mut line = serde_json::to_string(message).map_err(|error| unknown(format!("could not encode the message: {error}")))?;
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|error| unknown(format!("The diff window stopped: {error}")))
    }
}

impl Drop for ProcessSender {
    fn drop(&mut self) {
        // End of input is the window's cue to exit; kill it only if it does not.
        drop(self.stdin.take());
        let deadline = Instant::now() + EXIT_GRACE;
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                _ => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct ProcessReceiver {
    reader: BufReader<ChildStdout>,
    finished: bool,
}

impl DiffWindowReceiver for ProcessReceiver {
    fn receive(&mut self) -> Option<Result<FromWindow, DomainError>> {
        loop {
            if self.finished {
                return None;
            }
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) => {
                    self.finished = true;
                    return None;
                }
                Ok(_) => {
                    let text = line.trim();
                    if text.is_empty() {
                        continue;
                    }
                    return Some(
                        serde_json::from_str(text)
                            .map_err(|error| unknown(format!("The diff window sent something unreadable: {error}"))),
                    );
                }
                Err(error) => {
                    self.finished = true;
                    return Some(Err(unknown(format!("The diff window stopped: {error}"))));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_window() -> PathBuf {
        let exe = std::env::current_exe().expect("test exe");
        let name = if cfg!(windows) { "fake_diff_window.exe" } else { "fake_diff_window" };
        let path = exe.parent().and_then(|deps| deps.parent()).expect("target dir").join("examples").join(name);
        assert!(path.is_file(), "build the example first: {}", path.display());
        path
    }

    fn launcher(protocol: Option<&str>) -> ProcessLauncher {
        let mut launcher = ProcessLauncher::new(Some(fake_window()));
        if let Some(protocol) = protocol {
            launcher.env.push(("FAKE_PROTOCOL".to_string(), protocol.to_string()));
        }
        launcher
    }

    #[test]
    fn launch_reads_hello_and_round_trips() {
        let launcher = launcher(None);
        assert!(launcher.found());
        let (mut sender, mut receiver) = launcher.launch().expect("launches");
        sender.send(&ToWindow::Close).expect("sends");
        assert_eq!(receiver.receive().expect("a line").expect("parses"), FromWindow::Closed);
        drop(sender);
        assert!(receiver.receive().is_none());
    }

    #[test]
    fn a_newer_window_is_refused() {
        let error = launcher(Some("2")).launch().err().expect("refused");
        assert_eq!(error, DomainError::Unknown(WINDOW_OUT_OF_DATE.to_string()));
        assert_eq!(WINDOW_OUT_OF_DATE, "Cthulhu Resolve is out of date: rebuild it");
    }

    #[test]
    fn not_found_is_reported() {
        let launcher = ProcessLauncher::new(Some(PathBuf::from("definitely/not/here/cthulhu-resolve")));
        assert!(!launcher.found());
        assert!(launcher.launch().is_err());
        assert!(!ProcessLauncher::new(None).found());
    }
}

//! Starts `cthulhu-resolve diff-window` and talks to it in JSON lines over its stdin and stdout.
//!
//! The process code (start, hello within a time, lines in and out, a bounded exit) is shared
//! with the Outgoing window (`outgoing_window.rs`): it takes the window's [`WindowKind`] and
//! functions that turn its messages into lines and back.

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
/// How long a window gets to say hello before it is given up on.
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// The diff window's mode on the resolver's command line, and its name in messages.
const DIFF_WINDOW: WindowKind = WindowKind { mode: "diff-window", name: "diff window" };
/// How long a closed window gets to exit before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(2);

/// Which of Cthulhu Resolve's windows a process is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WindowKind {
    /// The first argument the resolver is started with.
    pub mode: &'static str,
    /// What messages call the window, after "the".
    pub name: &'static str,
}

/// Turns one line the window wrote into its message. A plain function pointer, written
/// `|text| serde_json::from_str(text)` where the message type is known, so this file needs to
/// name neither the type nor serde's traits.
pub(crate) type Decode<F> = fn(&str) -> serde_json::Result<F>;

/// A started window: what writes to it, what reads from it, and the first thing it said
/// (`None`: its output ended before it said anything).
pub(crate) type Started<F> = (ProcessSender, ProcessReceiver, Option<Result<F, DomainError>>);

/// Runs the resolver at `resolver` as one of its windows; with no path, nothing is found.
/// As a [`DiffWindowLauncher`] it starts the `diff-window` mode.
pub(crate) struct ProcessLauncher {
    resolver: Option<PathBuf>,
    pub(crate) hello_timeout: Duration,
    #[cfg(test)]
    pub(crate) env: Vec<(String, String)>,
}

impl ProcessLauncher {
    pub(crate) fn new(resolver: Option<PathBuf>) -> Self {
        Self {
            resolver,
            hello_timeout: HELLO_TIMEOUT,
            #[cfg(test)]
            env: Vec::new(),
        }
    }
}

impl ProcessLauncher {
    /// Whether the resolver is there to start.
    pub(crate) fn resolver_found(&self) -> bool {
        self.resolver.as_ref().is_some_and(|path| path.is_file())
    }

    /// Starts the resolver as `kind` and waits, for a bounded time, for the first line it
    /// writes, which the caller checks is the hello it expects. `F` is the type of what that
    /// window says (generic, so both windows share this); `decode` reads one line of it.
    pub(crate) fn start<F: Send + 'static>(&self, kind: WindowKind, decode: Decode<F>) -> Result<Started<F>, DomainError> {
        let name = kind.name;
        let resolver = self.resolver.as_ref().ok_or_else(|| unknown("Cthulhu Resolve is not built".to_string()))?;
        let mut command = Command::new(resolver);
        command
            .arg(kind.mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        // It finds git by itself, and should run the same one.
        if let Some(path) = crate::git_programs::path_with_chosen() {
            command.env("PATH", path);
        }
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
            return Err(unknown(format!("could not connect to the {name}")));
        };
        // From here the sender owns the child, so every early return stops and reaps it.
        let mut sender = ProcessSender { child, stdin: Some(stdin), name };
        let mut receiver = ProcessReceiver { reader: BufReader::new(stdout), finished: false, name };
        // The hello is read on a helper thread so a window that never speaks cannot block us.
        // The thread hands the receiver back, so the same line stream carries on afterwards.
        let (hand_back, hello) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let first = receiver.read(decode);
            let _ = hand_back.send((receiver, first));
        });
        let Ok((receiver, first)) = hello.recv_timeout(self.hello_timeout) else {
            // Killing the child ends its output, which lets the helper thread finish.
            sender.kill();
            return Err(unknown(format!("The {name} did not start")));
        };
        Ok((sender, receiver, first))
    }
}

impl DiffWindowLauncher for ProcessLauncher {
    fn found(&self) -> bool {
        self.resolver_found()
    }

    fn launch(&self) -> Result<(Box<dyn DiffWindowSender>, Box<dyn DiffWindowReceiver>), DomainError> {
        let (mut sender, receiver, first) = self.start::<FromWindow>(DIFF_WINDOW, |text| serde_json::from_str(text))?;
        match first {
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

pub(crate) fn unknown(text: String) -> DomainError {
    DomainError::Unknown(text)
}

/// The launcher for the resolver installed beside the app or built in this checkout.
pub(crate) fn launcher_for(resolver: Option<PathBuf>) -> ProcessLauncher {
    ProcessLauncher::new(resolver)
}

/// The window's process and its input. Dropping it closes the window.
pub(crate) struct ProcessSender {
    child: Child,
    stdin: Option<ChildStdin>,
    name: &'static str,
}

impl ProcessSender {
    /// Writes one message as a line. `line` is the message already encoded
    /// (`serde_json::to_string(message)`), or why it could not be.
    pub(crate) fn write_line(&mut self, line: serde_json::Result<String>) -> Result<(), DomainError> {
        let name = self.name;
        let stdin = self.stdin.as_mut().ok_or_else(|| unknown(format!("The {name} stopped: its input is closed")))?;
        let mut line = line.map_err(|error| unknown(format!("could not encode the message: {error}")))?;
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|error| unknown(format!("The {name} stopped: {error}")))
    }

    /// Why the window is gone, for a message. Its output ended, but it may still run: it gets
    /// the usual grace to exit and is killed after that.
    pub(crate) fn exit_reason(&mut self) -> String {
        match self.stop() {
            Some(status) => format!("it exited with {status} before saying hello"),
            None => "it did not exit and was killed".to_string(),
        }
    }

    fn kill(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Closes the window's input and waits a bounded time for it to exit, killing it if it
    /// does not. The status is `None` when it had to be killed.
    fn stop(&mut self) -> Option<std::process::ExitStatus> {
        drop(self.stdin.take());
        let deadline = Instant::now() + EXIT_GRACE;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                _ => break,
            }
        }
        self.kill();
        None
    }
}

impl DiffWindowSender for ProcessSender {
    fn send(&mut self, message: &ToWindow) -> Result<(), DomainError> {
        self.write_line(serde_json::to_string(message))
    }
}

impl Drop for ProcessSender {
    fn drop(&mut self) {
        // End of input is the window's cue to exit; kill it only if it does not.
        self.stop();
    }
}

/// The window's output, read a line at a time.
pub(crate) struct ProcessReceiver {
    reader: BufReader<ChildStdout>,
    finished: bool,
    name: &'static str,
}

impl DiffWindowReceiver for ProcessReceiver {
    fn receive(&mut self) -> Option<Result<FromWindow, DomainError>> {
        self.read(|text| serde_json::from_str(text))
    }
}

impl ProcessReceiver {
    /// Blocks for the next line and reads it with `decode`; `None` at the end of the output.
    pub(crate) fn read<F>(&mut self, decode: Decode<F>) -> Option<Result<F, DomainError>> {
        let name = self.name;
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
                        decode(text).map_err(|error| unknown(format!("The {name} sent something unreadable: {error}"))),
                    );
                }
                Err(error) => {
                    self.finished = true;
                    return Some(Err(unknown(format!("The {name} stopped: {error}"))));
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
        let error = launcher(Some(&(DIFF_WINDOW_PROTOCOL + 1).to_string())).launch().err().expect("refused");
        assert_eq!(error, DomainError::Unknown(WINDOW_OUT_OF_DATE.to_string()));
        assert_eq!(WINDOW_OUT_OF_DATE, "Cthulhu Resolve is out of date: rebuild it");
    }

    #[test]
    fn an_older_window_is_refused() {
        let error = launcher(Some(&(DIFF_WINDOW_PROTOCOL - 1).to_string())).launch().err().expect("refused");
        assert_eq!(error, DomainError::Unknown(WINDOW_OUT_OF_DATE.to_string()));
    }

    #[test]
    fn a_window_that_never_says_hello_is_given_up_on() {
        let mut launcher = launcher(Some("silent"));
        launcher.hello_timeout = Duration::from_millis(300);
        let started = Instant::now();
        let error = launcher.launch().err().expect("gives up");
        assert_eq!(error, DomainError::Unknown("The diff window did not start".to_string()));
        assert!(started.elapsed() < Duration::from_secs(15), "{:?}", started.elapsed());
    }

    #[test]
    fn not_found_is_reported() {
        let launcher = ProcessLauncher::new(Some(PathBuf::from("definitely/not/here/cthulhu-resolve")));
        assert!(!launcher.found());
        assert!(launcher.launch().is_err());
        assert!(!ProcessLauncher::new(None).found());
    }
}

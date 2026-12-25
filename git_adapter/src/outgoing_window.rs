//! Starts `cthulhu-resolve outgoing-window` and talks to it in JSON lines, as `diff_window.rs`
//! does with the diff window. The process code is that file's; only the mode, the protocol
//! version and the message types differ.

use std::path::PathBuf;

use core_domain::{
    DomainError, FromOutgoing, OutgoingWindowLauncher, OutgoingWindowLink, OutgoingWindowReceiver, OutgoingWindowSender,
    ToOutgoing, OUTGOING_WINDOW_PROTOCOL,
};

use crate::diff_window::{unknown, ProcessLauncher, ProcessReceiver, ProcessSender, WindowKind};

/// Said when the resolver does not know this window, or speaks another version of its protocol.
/// It names the build, since a copy from before the window existed is the usual cause.
pub(crate) const OUT_OF_DATE: &str = "Cthulhu Resolve is out of date: dotnet build resolver/src/Resolve.App -c Release";

const OUTGOING_WINDOW: WindowKind = WindowKind { mode: "outgoing-window", name: "Outgoing window" };

/// Runs the resolver in its `outgoing-window` mode.
pub(crate) struct OutgoingLauncher(ProcessLauncher);

/// The launcher for the resolver at `resolver`; with no path, nothing is found.
pub(crate) fn launcher_for(resolver: Option<PathBuf>) -> OutgoingLauncher {
    OutgoingLauncher(ProcessLauncher::new(resolver))
}

impl OutgoingWindowLauncher for OutgoingLauncher {
    fn found(&self) -> bool {
        self.0.resolver_found()
    }

    fn launch(&self) -> Result<OutgoingWindowLink, DomainError> {
        let (sender, receiver, first) = self.0.start::<FromOutgoing>(OUTGOING_WINDOW, |text| serde_json::from_str(text))?;
        match first {
            Some(Ok(FromOutgoing::Hello { protocol })) if protocol == OUTGOING_WINDOW_PROTOCOL => {
                Ok((Box::new(Sender(sender)), Box::new(Receiver(receiver))))
            }
            Some(Ok(FromOutgoing::Hello { .. })) => Err(unknown(OUT_OF_DATE.to_string())),
            Some(Ok(other)) => Err(unknown(format!("The Outgoing window did not say hello: {other:?}"))),
            Some(Err(error)) => Err(error),
            // It exited without a word: a resolver from before this window refuses the mode.
            // Returning drops `sender`, which reaps the process.
            None => Err(unknown(OUT_OF_DATE.to_string())),
        }
    }
}

// Wrappers rather than more impls on the shared types, so a diff window's ends can never be
// handed over as an Outgoing window's.
struct Sender(ProcessSender);

impl OutgoingWindowSender for Sender {
    fn send(&mut self, message: &ToOutgoing) -> Result<(), DomainError> {
        self.0.write_line(serde_json::to_string(message))
    }
}

struct Receiver(ProcessReceiver);

impl OutgoingWindowReceiver for Receiver {
    fn receive(&mut self) -> Option<Result<FromOutgoing, DomainError>> {
        self.0.read(|text| serde_json::from_str(text))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn fake_window() -> PathBuf {
        let exe = std::env::current_exe().expect("test exe");
        let name = if cfg!(windows) { "fake_outgoing_window.exe" } else { "fake_outgoing_window" };
        let path = exe.parent().and_then(|deps| deps.parent()).expect("target dir").join("examples").join(name);
        assert!(path.is_file(), "build the example first: {}", path.display());
        path
    }

    fn launcher(protocol: Option<&str>) -> OutgoingLauncher {
        let mut launcher = launcher_for(Some(fake_window()));
        if let Some(protocol) = protocol {
            launcher.0.env.push(("FAKE_PROTOCOL".to_string(), protocol.to_string()));
        }
        launcher
    }

    #[test]
    fn outgoing_window_launch_reads_hello_and_round_trips() {
        let launcher = launcher(None);
        assert!(launcher.found());
        let (mut sender, mut receiver) = launcher.launch().expect("launches");
        sender.send(&ToOutgoing::Status { text: "hello".into() }).expect("sends");
        sender.send(&ToOutgoing::Close).expect("sends");
        assert_eq!(receiver.receive().expect("a line").expect("parses"), FromOutgoing::Closed);
        drop(sender);
        assert!(receiver.receive().is_none());
    }

    #[test]
    fn outgoing_window_of_another_version_is_refused() {
        for protocol in [OUTGOING_WINDOW_PROTOCOL + 1, OUTGOING_WINDOW_PROTOCOL - 1] {
            let error = launcher(Some(&protocol.to_string())).launch().err().expect("refused");
            assert_eq!(error, DomainError::Unknown(OUT_OF_DATE.to_string()), "{protocol}");
        }
        assert_eq!(OUT_OF_DATE, "Cthulhu Resolve is out of date: dotnet build resolver/src/Resolve.App -c Release");
    }

    #[test]
    fn outgoing_window_that_never_says_hello_is_given_up_on() {
        let mut launcher = launcher(Some("silent"));
        launcher.0.hello_timeout = Duration::from_millis(300);
        let started = Instant::now();
        let error = launcher.launch().err().expect("gives up");
        assert_eq!(error, DomainError::Unknown("The Outgoing window did not start".to_string()));
        assert!(started.elapsed() < Duration::from_secs(15), "{:?}", started.elapsed());
    }

    #[test]
    fn outgoing_window_from_an_older_resolver_exits_early_and_is_out_of_date() {
        // A resolver from before the window prints its usage and exits without a hello.
        let error = launcher(Some("exit")).launch().err().expect("refused");
        assert_eq!(error, DomainError::Unknown(OUT_OF_DATE.to_string()));
    }

    #[test]
    fn outgoing_window_not_found_is_reported() {
        let launcher = launcher_for(Some(PathBuf::from("definitely/not/here/cthulhu-resolve")));
        assert!(!launcher.found());
        assert!(launcher.launch().is_err());
        assert!(!launcher_for(None).found());
    }
}

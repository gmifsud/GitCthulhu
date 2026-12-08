//! A scripted stand-in for `cthulhu-resolve diff-window`, for the launcher's tests.
//! It says hello with `FAKE_PROTOCOL` (default 1), echoes each line it is sent to stderr,
//! answers a `close` with `closed`, and exits when its input ends.

use std::io::{BufRead, Write};

fn main() {
    let protocol = std::env::var("FAKE_PROTOCOL").ok().and_then(|value| value.parse::<u32>().ok()).unwrap_or(1);
    let stdout = std::io::stdout();
    let say = |line: &str| {
        let mut out = stdout.lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    };
    say(&format!("{{\"type\":\"hello\",\"protocol\":{protocol}}}"));
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        eprintln!("{line}");
        if line.contains("\"type\":\"close\"") {
            say("{\"type\":\"closed\"}");
        }
    }
}

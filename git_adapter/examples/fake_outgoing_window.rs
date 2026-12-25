//! A scripted stand-in for `cthulhu-resolve outgoing-window`, for the launcher's tests.
//! It says hello with `FAKE_PROTOCOL` (default: this build's), answers a `close` with `closed`,
//! and exits when its input ends. `FAKE_PROTOCOL=silent` never says hello; `FAKE_PROTOCOL=exit`
//! exits at once without one, as a resolver too old to know the mode does.

use std::io::{BufRead, Write};

fn main() {
    match std::env::var("FAKE_PROTOCOL").as_deref() {
        Ok("silent") => {
            // Never says hello, and ignores its input, as a stalled start-up would.
            std::thread::sleep(std::time::Duration::from_secs(60));
            return;
        }
        Ok("exit") => {
            eprintln!("usage: cthulhu-resolve <mode>");
            std::process::exit(2);
        }
        _ => {}
    }
    let protocol = std::env::var("FAKE_PROTOCOL")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(core_domain::OUTGOING_WINDOW_PROTOCOL);
    let stdout = std::io::stdout();
    let say = |line: &str| {
        let mut out = stdout.lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    };
    say(&format!("{{\"type\":\"hello\",\"protocol\":{protocol}}}"));
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.contains("\"type\":\"close\"") {
            say("{\"type\":\"closed\"}");
        }
    }
}

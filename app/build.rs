use std::process::Command;

/// What git answers in this checkout; none outside one, or without git.
fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Gives the program the commit it is built on, as `GITCTHULHU_COMMIT`.
fn name_the_commit() {
    // Git adds a line here whenever HEAD moves: a commit, an amend, a checkout, a pull, a reset.
    if let Some(log) = git(&["rev-parse", "--git-path", "logs/HEAD"]) {
        println!("cargo:rerun-if-changed={log}");
    }
    if let Some(commit) = git(&["rev-parse", "--short", "HEAD"]) {
        println!("cargo:rustc-env=GITCTHULHU_COMMIT={commit}");
    }
}

fn main() {
    println!("cargo:rerun-if-changed=assets/git_cthulhu.ico");
    name_the_commit();
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/git_cthulhu.ico");
    // The version comes from the package by itself; its name there is "app".
    res.set("ProductName", "GitCthulhu").set("FileDescription", "GitCthulhu");
    res.compile().expect("embed the Cthulhu icon");
}

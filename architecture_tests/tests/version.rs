//! One version for the whole program: `[workspace.package]` in the root `Cargo.toml`.

use std::path::{Path, PathBuf};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("this crate sits in the workspace root")
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()))
}

/// A member with a version of its own would leave the window, the crash report and the exe free to
/// name different ones.
#[test]
fn every_member_takes_the_workspace_version() {
    let own: Vec<String> = architecture_tests::load()
        .packages
        .into_iter()
        .map(|package| package.name)
        // Each member's folder has the member's name.
        .filter(|name| !read(root().join(name).join("Cargo.toml")).lines().any(|line| line.trim() == "version.workspace = true"))
        .collect();
    assert!(own.is_empty(), "these need `version.workspace = true`: {}", own.join(", "));
}

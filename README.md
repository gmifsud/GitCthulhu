# GitCthulhu

Desktop Git client. The window is iced. Repository operations go through the `GitRepository` port in `core_domain`, and `git_adapter` implements that port.

## Run

Rust, and `git` on `PATH`.

```
cargo run -p app -- <path-to-repo>
```

With no path, the window reopens the last repository when that folder is still a repository. Otherwise it opens on the welcome screen.

## Version

One semver number, in the root `Cargo.toml` under `[workspace.package]`. Every crate, the exe's properties, Settings → About, crash reports and Cthulhu Resolve take it from there.

```
.\build.ps1 version          # show it
.\build.ps1 version 0.2.0    # change it, Cargo.lock included
```

Commit the change, then tag that commit `v0.2.0`.

Settings → About and crash reports also name the commit the program was built on, such as `0.2.0 (3e9f84b)`. A build with uncommitted changes names the commit under them.

## Test

```
cargo test --workspace
```

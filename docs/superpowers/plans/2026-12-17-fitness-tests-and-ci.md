# Fitness Tests and Rust CI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make ADR 0001 and ADR 0002 fail the build when broken, and run tests and clippy on every push that touches the Rust workspace.

**Architecture:** Dependency rules are ordinary tests in a new `architecture_tests` crate that reads `cargo metadata`. Call rules are clippy `disallowed-methods` in a `clippy.toml` beside the crate they govern, with `#[expect]` on the functions that break them today. One workflow, `rust.yml`, runs both.

**Tech Stack:** Rust 1.97.0 (pinned), clippy, `serde_json`, GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-17-fitness-tests-and-ci-design.md`

## Global Constraints

- Toolchain: exactly `1.97.0`, components `clippy` and `rustfmt`.
- Every cargo command in CI carries `--locked`.
- No rustfmt gate. Do not run `cargo fmt` on existing files; new files are formatted by hand to match their neighbours.
- No existing boundary leak is moved or rewritten. The only product-code edits are the 23 clippy fixes and `#[expect]` attributes.
- Each task ends green and is one commit. Never skip, ignore or `#[cfg]`-out a test to get green.
- British English in prose, comments and test names.
- Failure text for a dependency rule contains the rule id and the ADR, e.g. `D1 (ADR 0001)`.

## Settled before planning

Two items the spec left "to verify" were checked on 2026-12-17:

- A `clippy.toml` beside `gui_app/Cargo.toml` applies to `gui_app` alone (`core_domain` and `git_adapter` reported nothing). Approach A stands.
- **Clippy sees only the code the current platform compiles.** On Linux it flagged 3 of the 8 `Command::new` sites; the Windows and macOS arms are invisible to it. So the lint job runs on **both** `ubuntu-latest` and `windows-latest`. This amends the spec's Decision 2, which had lint on Linux only.

## Review Focus

1. A forbidden dependency declared under `[target.'cfg(windows)'.dependencies]` must still fail D1. (Task 2, `a_target_specific_dependency_counts`.)
2. A forbidden dependency marked `optional = true` must still fail D1. (Task 2, `an_optional_dependency_counts`.)
3. A dependency renamed with `package = "…"` is judged by its real package name. (Task 2, `a_renamed_dependency_is_judged_by_its_package`.)
4. `test_support` under `[build-dependencies]` fails D4, as it would under `[dependencies]`. (Task 2, `test_support_as_a_build_dependency_fails`.)
5. An `#[expect]` on a function whose only spawn is Windows-only is unfulfilled on Linux and fails lint there. (Task 4, step 3: `cfg_attr`.)

---

### Task 1: Pin the toolchain and run the tests in CI

**Files:**
- Create: `rust-toolchain.toml`
- Create: `.github/workflows/rust.yml`

**Interfaces:**
- Produces: a workflow named `rust` with a job `test`. Task 3 adds a job `lint` to the same file.

- [ ] **Step 1: Create `rust-toolchain.toml`**

```toml
[toolchain]
channel = "1.97.0"
components = ["clippy", "rustfmt"]
```

- [ ] **Step 2: Check the pin is what cargo uses**

Run: `cargo --version && cargo clippy --version`
Expected: both print `1.97.0`.

- [ ] **Step 3: Create `.github/workflows/rust.yml`**

```yaml
name: rust

# The Rust workspace only. Cthulhu Resolve (.NET) is built by resolver.yml.
on:
  push:
    paths-ignore: ["resolver/**", "docs/**", "design/**", "**.md", ".github/workflows/resolver.yml"]
  pull_request:
    paths-ignore: ["resolver/**", "docs/**", "design/**", "**.md", ".github/workflows/resolver.yml"]

permissions:
  contents: read

concurrency:
  group: rust-${{ github.ref }}
  cancel-in-progress: true

env:
  CARGO_TERM_COLOR: always

jobs:
  test:
    # The application is Windows-first, and some tests assert Windows path rules.
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v4
      # Installs the toolchain rust-toolchain.toml names.
      - run: rustup toolchain install
      - uses: Swatinem/rust-cache@v2
      - run: git --version
      - run: cargo test --workspace --locked
```

- [ ] **Step 4: Check the local suite is no worse than the baseline**

Run: `cargo test --workspace --locked --no-fail-fast 2>&1 | grep -E 'FAILED|^test result'`
Expected on Linux: exactly the three known failures from the spec's baseline table, no others.

- [ ] **Step 5: Commit and push, then read the first run**

```bash
git add rust-toolchain.toml .github/workflows/rust.yml
git commit -m "ci: pin the toolchain and run the workspace tests on Windows"
git push
```

Read the run with `gh api repos/gmifsud/gitcthulhu/actions/runs?branch=<branch>&per_page=5`.
Expected: job `test` succeeds.

If `rustup toolchain install` is rejected for taking no argument, replace it with `rustup show`. If a test fails on Windows: a test-only fix is made in this task and listed in the commit message; anything needing product code stops the plan and is reported (spec, "Open at sign-off" 2).

---

### Task 2: Dependency rules D1–D5

**Files:**
- Modify: `Cargo.toml` (add `"architecture_tests"` to `members`)
- Create: `architecture_tests/Cargo.toml`
- Create: `architecture_tests/src/lib.rs`
- Create: `architecture_tests/tests/layering.rs`

**Interfaces:**
- Produces, in `architecture_tests/src/lib.rs`:

```rust
/// One workspace member and the packages it declares, by real package name.
pub struct Package { pub name: String, pub normal: Vec<String>, pub dev: Vec<String>, pub build: Vec<String> }
pub struct Workspace { pub packages: Vec<Package> }
pub struct Violation { pub rule: &'static str, pub adr: &'static str, pub message: String }

/// From the JSON `cargo metadata --format-version 1 --no-deps` prints.
pub fn parse(metadata_json: &str) -> Workspace;
/// Runs cargo (the `CARGO` variable, else `cargo`) in the workspace root.
pub fn load() -> Workspace;
/// Every broken rule; empty when the layering holds.
pub fn check(workspace: &Workspace) -> Vec<Violation>;
```

The rules, as `check` applies them. "Adapter" means a member whose name ends in `_adapter`.

| Rule | `rule` | `adr` | Broken when |
|---|---|---|---|
| D1 | `"D1"` | `"ADR 0001"` | `gui_app.normal` holds an adapter, or any of `gix`, `confy`, `redb`, `keyring`, `ureq` |
| D2 | `"D2"` | `"ADR 0002"` | `core_domain.normal` is anything but exactly `["serde"]` |
| D3 | `"D3"` | `"ADR 0001"` | an adapter's `normal` holds a workspace member other than `core_domain` |
| D4 | `"D4"` | `"ADR 0001"` | any member's `normal` or `build` holds `test_support` |
| D5 | `"D5"` | `"ADR 0001"` | a member other than `app` has `git_adapter` or `config_adapter` in `normal` |

`Display` for `Violation` prints `"{rule} ({adr}): {message}"`. The message names the offending crate and dependency, and for D1 ends with "The window speaks to a port in core_domain; the app crate wires the adapter."

- [ ] **Step 1: Scaffold the crate**

`architecture_tests/Cargo.toml`: package `architecture_tests`, version `0.1.0`, edition `2021`, `publish = false`, description "Fitness tests: the workspace's layering rules, checked against cargo metadata", one dependency `serde_json = "1"`. Add the member to the root `Cargo.toml`. `src/lib.rs` starts with the three structs and `todo!()` bodies.

- [ ] **Step 2: Write the failing rule tests in `src/lib.rs`**

A test helper `workspace(&[(&str, &[&str])])` builds a `Workspace` from `(name, normal deps)` pairs; `sound()` returns the real graph as measured on 2026-12-17 (spec baseline). Tests, each asserting on the `rule` of the single violation returned:

```rust
#[test] fn the_sound_workspace_has_no_violations()            // check(&sound()).is_empty()
#[test] fn the_window_naming_the_git_adapter_fails_d1()       // gui_app + "git_adapter" -> ["D1", "D5"]
#[test] fn the_window_naming_gix_fails_d1()                   // gui_app + "gix" -> ["D1"]
#[test] fn the_domain_gaining_a_dependency_fails_d2()         // core_domain ["serde","gix"] -> ["D2"]
#[test] fn the_domain_losing_serde_still_fails_d2()           // core_domain [] -> ["D2"]
#[test] fn an_adapter_naming_another_adapter_fails_d3()       // git_adapter + "config_adapter" -> ["D3","D5"]
#[test] fn an_adapter_naming_the_window_fails_d3()            // cache_adapter + "gui_app" -> ["D3"]
#[test] fn test_support_as_a_normal_dependency_fails_d4()     // app + "test_support" -> ["D4"]
#[test] fn test_support_as_a_build_dependency_fails_d4()      // app.build = ["test_support"] -> ["D4"]
#[test] fn test_support_as_a_dev_dependency_is_allowed()      // gui_app.dev = ["test_support"] -> []
#[test] fn design_sync_naming_the_git_adapter_fails_d5()      // design_sync + "git_adapter" -> ["D5"]
#[test] fn a_violation_reads_with_its_rule_and_adr()          // to_string() starts "D1 (ADR 0001): "
```

- [ ] **Step 3: Write the failing parse tests in `src/lib.rs`**

Each feeds `parse` a small hand-written metadata JSON string:

```rust
#[test] fn kinds_are_sorted_into_normal_dev_and_build()       // "kind": null / "dev" / "build"
#[test] fn a_target_specific_dependency_counts()              // "target": "cfg(windows)", kind null -> in normal
#[test] fn an_optional_dependency_counts()                    // "optional": true -> in normal
#[test] fn a_renamed_dependency_is_judged_by_its_package()    // "name":"gix","rename":"g" -> normal == ["gix"]
```

- [ ] **Step 4: Run to see them fail**

Run: `cargo test -p architecture_tests --lib`
Expected: every test panics at `todo!()`.

- [ ] **Step 5: Implement `parse`, `check` and `Display`**

`parse` reads `packages[].name` and `packages[].dependencies[].{name, kind}` with `serde_json::Value`. `check` applies the table above in order D1 to D5.

- [ ] **Step 6: Run to see them pass**

Run: `cargo test -p architecture_tests --lib`
Expected: 16 passed.

- [ ] **Step 7: Write the real-workspace test in `tests/layering.rs`**

```rust
#[test]
fn the_workspace_keeps_its_layers() {
    let broken = architecture_tests::check(&architecture_tests::load());
    let report: Vec<String> = broken.iter().map(ToString::to_string).collect();
    assert!(broken.is_empty(), "layering rules broken:\n{}", report.join("\n"));
}
```

Implement `load`: run `cargo metadata --format-version 1 --no-deps` with the current directory set to the parent of `env!("CARGO_MANIFEST_DIR")`; panic with cargo's stderr if it fails.

- [ ] **Step 8: Run it, then prove it bites**

Run: `cargo test -p architecture_tests`
Expected: 17 passed.

Then add `git_adapter = { path = "../git_adapter" }` to `gui_app/Cargo.toml`, run again.
Expected: `the_workspace_keeps_its_layers` fails and its output contains `D1 (ADR 0001)`. Revert with `git checkout -- gui_app/Cargo.toml Cargo.lock` and confirm `git status --short` shows only this task's files.

- [ ] **Step 9: Commit**

```bash
git add Cargo.toml Cargo.lock architecture_tests
git commit -m "test: the layering of ADR 0001 and 0002 as tests over cargo metadata"
```

---

### Task 3: A clean clippy, then the lint job

**Files:**
- Modify: the files in the table below
- Modify: `.github/workflows/rust.yml`

**Interfaces:**
- Consumes: job `test` in `rust.yml` (Task 1); crate `architecture_tests` (Task 2).
- Produces: job `lint`, which Task 4's rules run inside.

The 23 warnings, measured on Linux. Line numbers are from commit `a2bf7a6`.

| Location | Lint | Fix |
|---|---|---|
| `auth_adapter/src/lib.rs:12`, `ssh_adapter/src/lib.rs:12` | `new_without_default` | `impl Default` calling `new()` |
| `core_domain/src/model.rs:444` | `derivable_impls` | derive `Default` |
| `core_domain/src/kind.rs:736`, `terminal_widget/src/view.rs:958,994,1020` | `field_reassign_with_default` | struct-update syntax |
| `core_domain/src/state.rs:5` | `large_enum_variant` on `ViewEvent` | `#[expect(clippy::large_enum_variant, reason = "…")]`. Boxing the variant changes every construction site across three crates; that is outside this work. |
| `core_domain/src/diff_window.rs:142`, `git_adapter/src/tests/hunks.rs:378`, `gui_app/src/commit_graph.rs:199`, `test_support/src/lib.rs:431,499` | `type_complexity` | a named `type` alias beside the use |
| `git_adapter/src/folder_links.rs:150` | `redundant_closure` | `BStr::new` |
| `gui_app/src/app.rs:2464,2469` | `needless_return` | drop `return` |
| `gui_app/src/clone_source.rs:126` | `question_mark` | `?` |
| `gui_app/src/text_measure.rs:119,182` | `manual_repeat_n`, `manual_div_ceil` | `repeat_n`, `.div_ceil(2)` |
| `gui_app/src/app.rs:17123` | `assertions_on_constants` | `const { assert!(…) }` |
| `gui_app/src/app.rs:630` | `dead_code`: `TerminalEdited`, `FocusShell` (and in the lib build `ShellInputChanged`, `ShellSubmit`) | see step 2 |
| `gui_app/src/terminal.rs:119` | `dead_code`: methods `kinds`, `clear` | see step 2 |

- [ ] **Step 1: Fix every row except the two `dead_code` rows**

Behaviour must not change. Run `cargo test --workspace --locked --no-fail-fast` after: the same three baseline failures, nothing new.

- [ ] **Step 2: Settle the dead code**

For each named variant and method, search every use, including inside `#[cfg(windows)]` and `#[cfg(test)]`: `grep -rn 'TerminalEdited\|FocusShell\|ShellInputChanged\|ShellSubmit' gui_app/src` and `grep -n '\.kinds()\|\.clear()' gui_app/src/terminal.rs gui_app/src/app.rs`.

- No use anywhere but its own definition and `match` arms: delete it and its arms.
- Used only in tests: `#[cfg(test)]` on the item and on its arms.
- Used under another platform's `cfg`: `#[cfg_attr(not(<that cfg>), expect(dead_code, reason = "…"))]`.

- [ ] **Step 3: Check clippy is clean**

Run: `cargo clippy --workspace --all-targets --locked -- -D warnings`
Expected: `Finished`, no warnings.

- [ ] **Step 4: Add the `lint` job to `rust.yml`**

```yaml
  lint:
    strategy:
      fail-fast: false
      matrix:
        # Clippy checks only the code this platform compiles, so each cfg arm needs its own run.
        os: [ubuntu-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - run: rustup toolchain install
      - uses: Swatinem/rust-cache@v2
      - run: cargo clippy --workspace --all-targets --locked -- -D warnings
      # The layering rules need no window or git, so they also run here, for the faster answer.
      - run: cargo test -p architecture_tests --locked
```

- [ ] **Step 5: Commit, push, read the run**

```bash
git add -A auth_adapter ssh_adapter core_domain terminal_widget git_adapter gui_app test_support .github/workflows/rust.yml
git commit -m "ci: clippy with warnings denied on Linux and Windows; the 23 it had are fixed"
git push
```

Expected: `lint (ubuntu-latest)`, `lint (windows-latest)` and `test` succeed. Windows may report warnings Linux could not see; fix them the same way, in this task.

---

### Task 4: Call rules C1 and C2

**Files:**
- Create: `gui_app/clippy.toml`
- Create: `core_domain/clippy.toml`
- Modify: `gui_app/src/app.rs` (`open_in_file_manager`), `gui_app/src/jobs.rs` (`shell_command`, `stop_shell`), `gui_app/src/diff_window.rs` (test helper `link_folder`)

**Interfaces:**
- Consumes: job `lint` (Task 3).

- [ ] **Step 1: Write `gui_app/clippy.toml`, the failing rule**

```toml
# C1 (ADR 0001): the window starts no process itself. Work outside the program goes through a
# port in core_domain, as EditorLauncher and DiffWindowLauncher do; the app crate wires it.
disallowed-methods = [
    { path = "std::process::Command::new", reason = "C1 (ADR 0001): the window starts no process. Add a port in core_domain and implement it in an adapter or the app crate." },
]
```

- [ ] **Step 2: Run to see it fail**

Run: `cargo clippy -p gui_app --all-targets --locked -- -D warnings`
Expected on Linux: errors at `open_in_file_manager`, `shell_command` and `stop_shell`, each quoting the reason.

- [ ] **Step 3: Annotate the four functions**

On `open_in_file_manager`, `shell_command` and `stop_shell`, which spawn on every platform:

```rust
#[expect(clippy::disallowed_methods, reason = "C1: predates the rule. To move behind a port; see the fitness-tests spec, Non-goals.")]
```

`link_folder` in `diff_window.rs` is a test helper. Read it: if its non-Windows arm starts no process, use `#[cfg_attr(windows, expect(clippy::disallowed_methods, reason = "C1: a test makes a junction with cmd; there is no std call for one."))]`; if every arm spawns, use the plain `#[expect]`.

- [ ] **Step 4: Write `core_domain/clippy.toml`**

```toml
# C2 (ADR 0002): the domain is rules and ports. It reads no file, starts no process or thread,
# and opens no connection; an adapter does that behind a port.
disallowed-methods = [
    { path = "std::process::Command::new", reason = "C2 (ADR 0002): no I/O in core_domain." },
    { path = "std::thread::spawn", reason = "C2 (ADR 0002): no threads in core_domain." },
    { path = "std::fs::read", reason = "C2 (ADR 0002): no I/O in core_domain." },
    { path = "std::fs::read_to_string", reason = "C2 (ADR 0002): no I/O in core_domain." },
    { path = "std::fs::write", reason = "C2 (ADR 0002): no I/O in core_domain." },
    { path = "std::fs::read_dir", reason = "C2 (ADR 0002): no I/O in core_domain." },
    { path = "std::fs::metadata", reason = "C2 (ADR 0002): no I/O in core_domain." },
]
disallowed-types = [
    { path = "std::fs::File", reason = "C2 (ADR 0002): no I/O in core_domain." },
    { path = "std::net::TcpStream", reason = "C2 (ADR 0002): no I/O in core_domain." },
    { path = "std::process::Command", reason = "C2 (ADR 0002): no I/O in core_domain." },
]
```

- [ ] **Step 5: Run to see both pass, then prove each bites**

Run: `cargo clippy --workspace --all-targets --locked -- -D warnings`
Expected: clean. If `core_domain` reports a use, stop and report it: the spec's search found none.

Then, one at a time and reverted after each:
- add `let _ = std::process::Command::new("git");` to any function in `gui_app/src/dates.rs`. Expected: lint fails quoting C1.
- add `let _ = std::fs::read("x");` to `core_domain/src/state.rs`. Expected: lint fails quoting C2.
- delete the body of `open_in_file_manager` but keep its `#[expect]`. Expected: lint fails with `unfulfilled_lint_expectations`.

Confirm `git status --short` shows only this task's files.

- [ ] **Step 6: Commit, push, read the run**

```bash
git add gui_app/clippy.toml core_domain/clippy.toml gui_app/src/app.rs gui_app/src/jobs.rs gui_app/src/diff_window.rs
git commit -m "ci: the window starts no new process and the domain does no I/O, as clippy rules"
git push
```

Expected: all three jobs succeed. A Windows-only site the Linux run could not see gets the same annotation, in this task.

---

### Task 5: Say where the rules live

**Files:**
- Modify: `CLAUDE.md` (§3 Map, §4 Build & Run)
- Modify: `docs/adr/0001-window-does-not-name-the-git-adapter.md`
- Modify: `docs/adr/0002-app-state-stays-a-reducer.md`
- Modify: `docs/superpowers/specs/2026-12-17-fitness-tests-and-ci-design.md`

- [ ] **Step 1: `CLAUDE.md` §4**, replacing the three placeholders:

```bash
cargo run -p app -- <path-to-repo>
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings   # includes the call rules (clippy.toml)
cargo test -p architecture_tests                        # the layering rules, D1–D5
```

- [ ] **Step 2: `CLAUDE.md` §3**: replace the placeholder entry point, config, types and tests lines with the real ones (`app/src/main.rs`; `config_adapter/`; `core_domain/src/`; tests beside the code, fakes in `test_support/`), set Build/CI to `.github/workflows/rust.yml` and `resolver.yml`, and add one line: "**Layering rules:** `architecture_tests/` (who may depend on whom) and `*/clippy.toml` (what may be called)". Keep the file under 200 lines.

- [ ] **Step 3: ADR 0001 and ADR 0002**: add a final section "## Enforced by" naming the tests and rule ids (0001: D1, D3, D4, D5, C1; 0002: D2, C2). In ADR 0001's "What shipped", correct "depends on `core_domain` and `iced` only" to the present list.

- [ ] **Step 4: Spec**: set front matter `status: built`, and amend Decision 2 to say lint runs on Linux and Windows, with the reason from "Settled before planning".

- [ ] **Step 5: Commit and push**

```bash
git add CLAUDE.md docs/adr/0001-window-does-not-name-the-git-adapter.md docs/adr/0002-app-state-stays-a-reducer.md docs/superpowers/specs/2026-12-17-fitness-tests-and-ci-design.md
git commit -m "docs: where the layering rules live and how to run them"
git push
```

Docs are ignored by `rust.yml`, so no run is expected.

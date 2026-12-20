---
status: built
type: prd
date: 2026-12-17
language: en
related: [ADR 0001, ADR 0002, ADR 0007]
---
# Fitness tests and Rust CI

**Status:** Approved 2026-12-17 and built the same day. Plan: `docs/superpowers/plans/2026-12-17-fitness-tests-and-ci.md`.

## Problem

The layering this codebase teaches is held in place by three things: the Cargo dependency graph
(ADR 0001), a function signature (ADR 0002) and habit. Only the first is checked, and only on the
machine of whoever builds. `.github/workflows/resolver.yml` covers `resolver/**`; nothing runs
`cargo test`, clippy or rustfmt on the Rust workspace.

For a developer new to Rust this is the wrong way round. The rules they most need to feel
("the window never names an adapter", "the domain does no I/O") live in ADR prose, while the code
they read contains exceptions to them (`gui_app/src/jobs.rs` spawns shells; `gui_app/src/app.rs`
spawns `explorer`). A rule that fails the build, with a message naming the ADR, teaches faster
than a document.

## Baseline, measured 2026-12-17

Linux container, rustc 1.97.0, git 2.43.0, commit `a2bf7a6`.

| Check | Result |
|---|---|
| `cargo clippy --workspace --all-targets` | 0 errors, 23 distinct warnings (gui_app 10, core_domain 4, terminal_widget 3, git_adapter 2, test_support 2, auth_adapter 1, ssh_adapter 1) |
| `cargo fmt --all -- --check` | 3,497 diff hunks; 2,803 in `gui_app` |
| `cargo test --workspace` | 1,491 pass, 3 fail, 3 ignored |

The three failures on Linux:

| Test | Cause |
|---|---|
| `core_domain` `kind::tests::a_choice_wins_and_automatic_drops_it` | Asserts `D:\Repos\Backend` equals `d:/repos/backend/`. Case is folded only under `cfg!(windows)`. |
| `gui_app` `app::tests::the_repository_is_its_folder_not_the_first_tab` | Same Windows path assumption. |
| `git_adapter` `tests::a_failed_clone_says_why_and_bad_names_are_refused_before_git_runs` | Asserts git's wording "does not appear to be a git repository"; git 2.43 says "does not exist". |

Not measured: whether the suite passes on Windows. It is assumed to, since that is where it is
developed. The first CI run is what settles it.

## Goals

1. Every push to this repository that touches the Rust workspace runs the tests and clippy.
2. ADR 0001 and ADR 0002 are executable: breaking either fails a named test whose message cites
   the ADR.
3. I/O in the window crate and the domain crate is a ratchet: the sites that exist today are
   listed and justified in place; a new one fails the build.
4. The toolchain is pinned, so a lint result is the same on every machine.

## Non-goals

- Fixing the existing boundary leaks (shell spawning, `explorer`). They are recorded, not moved.
- Splitting `app.rs`, typing `DomainError`, or segregating `GitRepository`. Separate PRDs.
- A rustfmt gate. See Decision 3.
- A performance gate for ADR 0007. Wall-clock time on a shared runner is not deterministic.
- Release builds, packaging, or coverage.

## Anti-goals

- A gate that is red on day one. Each check is switched on only once the tree passes it.
- A rule with a blanket opt-out. Every exception names its line and its reason.

## Tourist map

```
push ──> .github/workflows/rust.yml
           ├─ changes  (ubuntu)            since the merge base with main, did anything the Rust jobs read change? (rust-paths.sh)
           ├─ test     (windows-latest)    cargo test --workspace --locked              } skipped when
           ├─ lint     (ubuntu + windows)  cargo clippy … -D warnings; architecture_tests } nothing changed
           └─ gate     (ubuntu)            passes when test and lint passed, or were skipped because nothing changed (rust-gate.sh): the check to require

rust-toolchain.toml ─ one compiler and clippy for every machine

architecture_tests/ (new workspace crate, tests only)
   reads `cargo metadata`  ──>  rules D1–D5 on who may depend on whom

gui_app/clippy.toml, core_domain/clippy.toml
   disallowed-methods / disallowed-types ──> rules C1–C2 on what may be called
   existing sites carry #[expect(clippy::disallowed_methods, reason = "...")]
```

## The rules

Dependency rules, checked against normal dependencies, and for D1 the window's dev-dependencies
too, and for D4 build-dependencies too:

| Id | Rule | Source |
|---|---|---|
| D1 | `gui_app` depends on no `*_adapter` crate, nor on `gix`, `confy`, `redb`, `keyring` or `ureq`, itself or through another workspace crate that is not an adapter. Its dev-dependencies count too. | ADR 0001 §2, §5 |
| D2 | `core_domain` depends on `serde` and nothing else. | ADR 0002; crate doc "no UI framework and no Git implementation" |
| D3 | An adapter crate depends on `core_domain` and on no other workspace crate. | Ports and adapters (no ADR): adapters do not know each other |
| D4 | `test_support` appears only under `[dev-dependencies]`. | ADR 0001 §5 |
| D5 | Only `app` depends on `git_adapter` or `config_adapter`. | ADR 0001 §3, composition root |

Call rules:

| Id | Rule | Existing exceptions to annotate |
|---|---|---|
| C1 | `gui_app` does not call `std::process::Command::new`. | `shell_command` and `stop_shell` in `jobs.rs`; `open_in_file_manager` in `app.rs`; the test helper `link_folder` in `diff_window.rs` (Windows only). |
| C2 | `core_domain` does not use `std::process`, `std::net`, threads, or the file system (`std::fs` and the `Path` methods that touch the disk). Clippy matches paths one by one, so `core_domain/clippy.toml` lists each call. | `links::way`, which reads each link's own text (`symlink_metadata`, `read_link`). The first search missed it; the widened rule found it. |

D1 forbids by name instead of allowing by name, so adding an ordinary UI dependency needs no
edit to the test.

## Approaches considered

| | Approach | Trade-off |
|---|---|---|
| **A (chosen)** | Dependency rules as tests over `cargo metadata`; call rules as clippy `disallowed-methods` with `#[expect]` at existing sites. | Two mechanisms. Each is the native one for its job: Cargo resolves the graph, clippy resolves paths through `use` and aliases. `#[expect]` warns when a site is removed, so the list of exceptions shrinks itself. |
| B | Everything as tests that scan source text. | One mechanism, no clippy configuration. Text matching misses `use std::process::Command as C` and flags comments and tests; the allow-list is a second file to keep in step. |
| C | `cargo-deny` for the graph plus clippy for calls. | Mature tool, but its bans are workspace-wide; "crate X may not depend on crate Y" needs wrappers. Adds an installed tool to CI and to every developer machine. |

## Decisions

1. **Fitness tests live in a new crate, `architecture_tests`.** A rule about the whole workspace
   has no natural home inside one member. The rules are its library (`src/lib.rs`), tested on
   made-up graphs; one test holds them against the real workspace. One dependency,
   `serde_json`, already in `Cargo.lock`.
2. **Tests gate on Windows; lint gates on Linux and Windows.** The application is Windows-first
   and three tests encode that. Amended while planning: clippy checks only the code the current
   platform compiles (on Linux it saw 3 of the 8 `Command::new` sites in `gui_app`), so a
   Linux-only lint would pass a new Windows-only process spawn.
   The Linux test failures are listed above as a follow-up, not fixed here.
3. **No format gate yet.** 3,497 hunks means one commit that rewrites most of `gui_app`, which
   breaks `git blame` and collides with every branch in flight. Revisit as its own change, with
   a `rustfmt.toml` chosen to minimise the diff and the commit listed in `.git-blame-ignore-revs`.
4. **Clippy is gated at `-D warnings` after the 23 are fixed.** They are small (a missing
   `Default`, a redundant closure). Four `Message` variants of the old line console are never
   sent; they are marked `#[expect(dead_code)]`, not removed, since removing them orphans that
   console. Fixing the warnings is in scope; it is the only product code this work touches besides `#[expect]` attributes.
5. **The toolchain is pinned to an exact stable version** in `rust-toolchain.toml`, with
   `clippy` and `rustfmt` components. Clippy gains lints each release; an unpinned gate goes red
   without a code change. Assumed version: 1.97.0, the one measured here. Change it at sign-off
   if the development machine differs.
6. **The Rust jobs skip changes to `resolver/**`, `docs/**` and `resolver.yml`**, mirroring how
   `resolver.yml` ignores Rust. Amended after the branch review: every push runs the workflow,
   and a `changes` job decides whether test and lint run, so a docs-only commit still gets a
   passing `gate` check. A branch is compared with its merge base on `main`, not with the previous
   push, so a docs-only push cannot hide an earlier untested one; renames count as a delete plus
   an add, so moving a Rust file into `docs/` still runs the jobs. `main` always runs, and each
   commit there has its own concurrency group, so no run on `main` is cancelled. There is no
   `pull_request` trigger, so a pull request from a branch here runs nothing twice. Two gaps
   follow, accepted: a pull request from a fork gets no run, and the merge of a branch into a
   newer `main` is not tested before it lands. Turn on "require branches to be up to date
   before merging" with `gate` as the required check to close the second. A branch with no
   Rust change of its own (one just cut from `main`, or docs only) passes `gate` without running
   the jobs, whatever `main`'s own run of that code says. Actions are pinned by commit.

## Build order

Each step leaves the tree green and is its own commit.

1. `rust-toolchain.toml`.
2. `rust.yml` with the test job only. Read the first Windows run; anything red there is fixed
   or reported before going on.
3. `architecture_tests` with D1–D5, written test-first: each rule is seen to fail against a
   deliberately broken manifest in a scratch copy, then to pass on the real one.
4. Fix the 23 clippy warnings; add the lint job at `-D warnings`.
5. `clippy.toml` for `gui_app` and `core_domain` with C1–C2; annotate existing sites.
6. One paragraph in `CLAUDE.md` §4 (build, test, lint commands, replacing the placeholders) and
   a line under ADR 0001 naming the tests that now enforce it.

## Success criteria

- A push to a branch here that adds `git_adapter` to `gui_app/Cargo.toml` fails on a test
  named for D1, and the failure text contains "ADR 0001".
- A push that adds `std::process::Command::new` to a new place in `gui_app` fails lint.
- Removing an annotated call site without removing its `#[expect]` fails lint, for code compiled
  on Linux or Windows. The macOS arm of `open_in_file_manager` is linted by no job.
- `gate` is green on `main`.
- Lint finishes in under ten minutes with a warm cache.

## Open at sign-off

1. The toolchain version to pin (Decision 5).
2. Whether a step-2 failure on Windows is fixed inside this work or raised separately. Default:
   fixed here if it is a test-only change, raised separately otherwise.

## To verify during the build

- That clippy reads a `clippy.toml` beside a member crate's manifest, so C1 applies to `gui_app`
  alone. If it reads only the workspace root, C1 and C2 fall back to approach B for those two
  rules.
- That `#[expect(clippy::disallowed_methods)]` is honoured on the pinned toolchain.

## Later

- Linux test parity: the three failures above.
- The format gate (Decision 3).
- ADR 0007 as a count, not a time: assert that no `Message` variant carries a pointer position.

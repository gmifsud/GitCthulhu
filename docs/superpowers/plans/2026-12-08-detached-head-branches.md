---
status: pending
type: note
word_count: 1752
language: en
---
# Detached HEAD Branches Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A worktree on a detached HEAD gets a clear way to create a branch, publish it with an upstream, and set an upstream on the current branch.

**Architecture:**
- On a detached HEAD, Push's slot offers "Create branch…", which opens the existing Create dialog at `HEAD`.
- The dialog gains a "Publish to <remote>" box. After the existing create-then-checkout chain, it publishes.
- "Set upstream…" is a new port method behind a palette purpose that lists remote branches.

**Tech Stack:** Rust, iced 0.13; git CLI through `git_adapter`; `test_support::FakeGitRepository`.

**Spec:** `docs/superpowers/specs/2026-12-08-detached-head-branches-design.md`

## Global Constraints

- **Copy, verbatim:**
  - the branch line on a detached HEAD: `Detached HEAD: create a branch to push`;
  - Push on a detached HEAD: `Create branch…`;
  - Rename's reason: `No branch to rename here: Create makes one at this commit.`;
  - the box: `Publish to <remote>` (the remote from `tracking::publish_remote`).
- **The publish box:**
  - shown only when the repository has a remote and "Checkout branch" is ticked;
  - off by default.
- **Upstream changes are limited:**
  - no unsetting, and no changing an upstream a branch already has;
  - "Set upstream…" is offered only on the current branch, and only when it has no upstream (`status.tracking == None`).
- **The git command:** `git branch --set-upstream-to=<upstream> -- <branch>`. An empty or `-`-leading branch or upstream is refused, and nothing runs.
- **House style:**
  - British English;
  - edit with the Edit tool or newline-preserving scripts, never `sed -i`;
  - commit straight to `main`, no branches, no push.

## Rulings made while planning

- **"Set upstream…" is current-branch only.** `core_domain::Branch` carries no upstream, so "without an upstream" is only known for the current branch (from `RepoStatus.tracking`). Adding upstreams to `Branch` would widen the adapter for no case grego raised.
- **`PalettePurpose::Upstream` carries no data** (the enum is `Copy`). The branch is the current branch at pick time.

## Review Focus

1. **Publish ticked, then Checkout unticked.** The box disappears, and no publish runs after create. Test: Task 3, `the_publish_box_needs_the_checkout`.
2. **The publish after create fails** (offline, rejected). The branch stays created and checked out, the error shows, and nothing is rolled back. Test: Task 3, `a_failed_publish_keeps_the_new_branch_and_says_why`.
3. **The remote list includes `origin/HEAD`.** It is never offered as an upstream. Test: Task 4, `upstream_choices_are_remote_branches_without_head`.
4. **A repository with no remote.** No publish box. "Create branch…" is still offered, and "Set upstream…" is disabled. Tests: Task 3, `no_remote_no_publish_box`; Task 4, `set_upstream_needs_a_remote_branch`.
5. **Git busy on a detached HEAD.** "Create branch…" is disabled with the busy reason. Test: Task 2, `create_branch_waits_while_git_runs`.

---

### Task 1: `set_upstream` in the port, the adapter and the fake

**Files:**
- Modify:
  - `core_domain/src/ports.rs`: after `publish`, a default method returning `Err`, as `publish` does;
  - `git_adapter/src/lib.rs`: beside `publish`;
  - `git_adapter/src/tests.rs`;
  - `test_support/src/lib.rs`.

**Interfaces:**
- Produces:
  - `fn set_upstream(&self, branch: &str, upstream: &str) -> Result<(), DomainError>`;
  - in the fake:
    - `pub set_upstream_result: Result<(), DomainError>` (`Ok(())` in `ok()`);
    - `pub set_upstreams: std::sync::Mutex<Vec<(String, String)>>`, recording each call.

- [ ] **Step 1: Write the failing tests** in `git_adapter/src/tests.rs`, using `origin_and_clone`, `git_in` and `GitoxideAdapter::new` as the publish tests do.
  - `set_upstream_tracks_an_existing_remote_branch`:
    - checkout `-b topic` in the clone;
    - `set_upstream("topic", "origin/<head branch>")` succeeds;
    - `status().tracking.upstream == "origin/<head branch>"`.
  - `set_upstream_refuses_empty_or_option_like_names`:
    - each of `("", "origin/x")`, `("-f", "origin/x")`, `("topic", "")` and `("topic", "--unset-upstream")` is `Err`;
    - tracking stays `None`.
- [ ] **Step 2: Run** `cargo test --offline -p git_adapter set_upstream`. Expected: compile failure (no method).
- [ ] **Step 3: Implement.**
  - **Adapter:** `open_repo`, then validate both names as `require_remote_name` does (a sibling `require_ref_name`), then `run_git(&["branch", &format!("--set-upstream-to={upstream}"), "--", branch])`.
  - **Port:** doc comment as Global Constraints says.
  - **Fake:** records the call and returns `set_upstream_result`.
- [ ] **Step 4: Run** the same command. Expected: both tests pass. Then `cargo test --workspace --offline`: all pass.
- [ ] **Step 5: Commit** `feat(git): set a branch's upstream`.

### Task 2: A detached HEAD offers "Create branch…"; Rename says why not

**Files:**
- Modify:
  - `gui_app/src/tracking.rs`: `tracking_summary`, `sync_buttons`, `SyncAction`, and the tests;
  - `gui_app/src/view/top_bar.rs`: the callers at `:105` and `:163`, and `sync_message`;
  - `gui_app/src/actions.rs:671`;
  - `gui_app/src/selection.rs`: `RibbonItem` and `item`;
  - `gui_app/src/view/commands.rs`: `labelled_command_buttons`;
  - `gui_app/src/view/chrome.rs`: a new tip helper.

**Interfaces:**
- Produces:
  - `pub(crate) fn tracking_summary(status: Option<&RepoStatus>, reading: bool, on_branch: bool) -> String`;
  - `pub(crate) fn sync_buttons(status: Option<&RepoStatus>, remotes: &[String], running: Option<&str>, on_branch: bool) -> [SyncButton; 3]`;
  - `SyncAction::CreateBranch`, which `sync_message` maps to `Message::AskCreateBranchFrom("HEAD".to_string())`;
  - `RibbonItem.reason: Option<&'static str>`;
  - `pub(super) fn with_reason<'a>(drawn: Element<'a, Message>, reason: Option<&'static str>, enabled: bool, tokens: DesignTokens, reading: Reading) -> Element<'a, Message>` in `chrome.rs`. This is the tooltip `sync_button` draws today; `sync_button` then uses it.
  - Callers compute `on_branch` as `branches.iter().any(|b| b.is_head && !b.is_remote)`.

- [ ] **Step 1: Write the failing tests** in `tracking.rs`.
  - `a_detached_head_offers_create_branch_in_place_of_push`:
    - status loaded, `tracking: None`, remotes `["origin"]`, `on_branch: false`;
    - push is `label == "Create branch…"`, `enabled`, `action == SyncAction::CreateBranch`;
    - with `on_branch: true` the same status still gives `"Publish to origin"`.
  - `create_branch_waits_while_git_runs`: the same, with `running: Some("Fetch")`. Push is not enabled and its `reason == Some(BUSY_REASON)`.
  - `the_branch_line_says_what_to_do_on_a_detached_head`: `tracking_summary(Some(&status(None)), false, false) == "Detached HEAD: create a branch to push"`.
- [ ] **Step 2: Write the failing test** in `selection.rs` tests: `rename_on_a_detached_head_says_create_instead`. The Rename item for `Selection::Branch { name: "Detached HEAD", current: true }` is disabled with `reason == Some("No branch to rename here: Create makes one at this commit.")`. Every other item has `reason == None`.
- [ ] **Step 3: Run** `cargo test --offline -p gui_app --lib`. Expected: compile failures (arity, missing variant and field).
- [ ] **Step 4: Implement.**
  - Thread `on_branch` through the callers.
  - On `!on_branch` with a loaded status, Push becomes `Create branch…`. Busy still disables it with `BUSY_REASON`.
  - `labelled_command_buttons` wraps each button in `with_reason`.
- [ ] **Step 5: Run** `cargo test --workspace --offline`. Expected: all pass.
- [ ] **Step 6: Commit** `feat(gui): a detached HEAD offers Create branch… and says why Rename is off`.

### Task 3: The Create dialog can publish the new branch

**Files:**
- Modify:
  - `gui_app/src/app.rs`:
    - `BranchPrompt::Create` (add `publish: bool`, `false` wherever it is built);
    - `confirm_branch`;
    - the handlers of `CancelBranch`, `BranchFinished`, `CheckoutFinished` and `Publish`;
  - `gui_app/src/session.rs`: `pending_publish: Option<String>`, beside `pending_checkout`;
  - `gui_app/src/view/branch.rs:83-88`: the box under "Checkout branch".

**Interfaces:**
- Consumes: `tracking::publish_remote(&[String]) -> Option<&str>`.
- Produces:
  - `Message::BranchPublishToggled(bool)`;
  - `fn start_publish(&mut self, key: &SessionKey, remote: String) -> Task<Message>`. This is the body of `Message::Publish` after its loading check, which `Message::Publish` then calls.

- [ ] **Step 1: Write the failing tests** in `app.rs` tests, using `FakeGitRepository` with a remote `origin` in state, the way the existing branch tests set up sessions.
  - `creating_with_publish_ticked_publishes_after_the_checkout`:
    - `AskCreateBranchFrom("HEAD")`, then a name, then `BranchPublishToggled(true)`, then `ConfirmBranch`;
    - `pending_publish == Some("origin")`;
    - feed `BranchFinished(key, Ok(()))`, then `CheckoutFinished(key, Ok(()))`;
    - `pending_publish` is `None`, the session is loading, and the activity's newest title is `Publish`.
  - `the_publish_box_needs_the_checkout`: tick publish, untick checkout, confirm. `pending_publish == None`.
  - `a_failed_publish_keeps_the_new_branch_and_says_why`: after the chain, `PushFinished(key, Err(Unknown("rejected")))`. `app.error` contains `rejected`, and no branch-delete action was started.
  - `no_remote_no_publish_box`: with `remotes` empty, `BranchPublishToggled(true)` leaves `publish == false`. The view test, if `branch.rs` has a builder test, asserts no "Publish to" text.
- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib`. Expected: compile failures.
- [ ] **Step 3: Implement.**
  - `confirm_branch` sets `pending_publish` only when `checkout && publish` and a remote exists.
  - `CancelBranch` clears it, and so do an `Err` from `BranchFinished` or `CheckoutFinished`.
  - On `Ok`, `CheckoutFinished` takes it and returns `Task::batch([self.start_publish(&path, remote), self.load_catalogue_for(&path)])` instead of `finish_reload`.
  - The box is drawn as `checkbox(format!("Publish to {remote}"), publish)`.
- [ ] **Step 4: Run** `cargo test --workspace --offline`. Expected: all pass.
- [ ] **Step 5: Commit** `feat(gui): Create can publish the new branch with its upstream`.

### Task 4: "Set upstream…" on a current branch without one

**Files:**
- Modify:
  - `gui_app/src/jobs.rs:1144` (`BranchAction::SetUpstream { branch: String, upstream: String }`) and `branch_in_background`;
  - `gui_app/src/activity.rs` (`branch_action` arm: title `Set upstream`, command `git branch --set-upstream-to=<upstream> <branch>`);
  - `gui_app/src/palette.rs`:
    - `PalettePurpose::Upstream`, with placeholder `Track which remote branch?` and an empty hint;
    - `PaletteTarget::Upstream { name: String }`;
    - `pub(crate) fn upstream_items(branches: &[Branch]) -> Vec<PaletteItem>`;
  - `gui_app/src/app.rs`:
    - the items match near `:7653`, so `Upstream` is handled before the compare branch;
    - the target-to-message map near `:7546`;
    - `Message::OpenUpstreamPicker` and `Message::SetUpstream { upstream: String }`;
  - `gui_app/src/context_menu.rs`:
    - `ContextActionKind::SetUpstream`;
    - `context_actions` gains `current_lacks_upstream: bool` and `has_remote_branches: bool`;
    - its callers, including `view/context_overlay.rs`.

**Interfaces:**
- Consumes: `GitRepository::set_upstream` (Task 1), and `run_branch_then(action, false)`.

- [ ] **Step 1: Write the failing tests.**
  - In `palette.rs`, `upstream_choices_are_remote_branches_without_head`: branches `main` (local), `origin/main`, `origin/HEAD` and `origin/topic`. The labels are exactly `["origin/main", "origin/topic"]`, each with target `Upstream`.
  - In `context_menu.rs`:
    - `set_upstream_is_offered_on_the_current_branch_without_one`: on a `LocalBranch` that is current, with `current_lacks_upstream: true` and `has_remote_branches: true`, the menu has an enabled `"Set upstream…"`. It is absent on a non-current branch, and absent when `current_lacks_upstream` is false.
    - `set_upstream_needs_a_remote_branch`: present but disabled when `has_remote_branches` is false.
  - In `app.rs`, `picking_an_upstream_sets_it_on_the_current_branch`:
    - current local branch `topic`; `OpenUpstreamPicker`, then `SetUpstream { upstream: "origin/topic" }`;
    - the session is loading, and the newest activity title is `Set upstream`;
    - `block_on` the job: the fake's `set_upstreams == [("topic", "origin/topic")]`. Alternatively, assert the `BranchAction` handed to the job.
- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib`. Expected: compile failures.
- [ ] **Step 3: Implement.**
  - `SetUpstream` with no current local branch sets error `No branch is checked out.` and runs nothing.
  - Choosing the menu item sends `OpenUpstreamPicker`.
- [ ] **Step 4: Run** `cargo test --workspace --offline` and `cargo clippy --workspace --offline`. Expected: all pass, and no new warnings in touched files.
- [ ] **Step 5: Commit** `feat(gui): set the current branch's upstream from its menu`.

### Task 5: See it, record it

**Files:**
- Modify:
  - `docs/analysis/2026-11-24-usability-triage.md` (the detached-HEAD row);
  - memory `requested-items-status.md`.

- [ ] **Step 1: Render off-screen** at 1282×832 with the harness from memory `offscreen-render-check`. The fixture uses branches with no `is_head` local branch and a remote `origin`. Shoot:
  - the top bar showing `Create branch…` and the branch line;
  - the Create dialog with `Publish to origin`;
  - the Inspector head, hovering the disabled Rename to show its tip.

  Remove the harness, and restore `Cargo.toml`, `Cargo.lock` and `lib.rs`.
- [ ] **Step 2: Update** the triage row (✅, commits, what was rendered) and the memory note.
- [ ] **Step 3: Commit** `docs(triage): detached HEAD branches built`.

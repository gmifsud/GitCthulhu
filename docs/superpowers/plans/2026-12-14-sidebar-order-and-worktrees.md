---
status: pending
type: note
word_count: 5520
language: en
---
# Sidebar Order and Worktrees Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **This file holds Rust generics** (`Option<String>`). An editor that round-trips Markdown as rich text strips them as if they were HTML tags (it happened once, minutes after this file was written). If a signature below reads `Option` or `Vec` with nothing after it, restore the file from git before using it.

**Goal:** Let grego drag repositories, pinned worktrees, a repository's worktrees and tabs into his own order, and give the sidebar a Worktrees section (Pinned from any repository, Open, Other, Hidden), as in his mock-up.

**Architecture:** The rules (order, pin, hide, forget) are pure functions on one new `AppSettings::sidebar` value in `core_domain`. `GitApp` keeps the worktree list and the tabs in that order and rebuilds one `SidebarModel` after each message; every view (sidebar, Explorer, tabs, `+` list) only draws that model. One drag mechanism, the existing "rows report the pointer entering them while a drag is on", serves all lists. A new file-only port reads the branch and worktree count of repositories that are not open.

**Tech Stack:** Rust, iced 0.13 (`advanced` already on), the existing `core_domain`, `git_adapter`, `config_adapter`, `gui_app` and `app` crates. No new crates.

**Spec:** `docs/superpowers/specs/2026-12-13-sidebar-order-and-worktrees-design.md` (approved by grego 2026-12-14). Read it first: "What grego sees", "Pinned and hidden" and "Order" are requirements and are not repeated here. Audit: `docs/analysis/2026-12-13-sidebar-visual-audit.md`.

## Global Constraints

- `gui_app` depends on `core_domain` and iced only (ADR 0001). Every state change goes through `GitApp::update` (ADR 0002).
- No message per pointer move, and no new subscription to pointer moves (ADR 0007). A drag sends one message at the press, one per row entered, one when the pointer leaves a list, and the existing `PointerReleased`.
- `view` draws `SidebarModel` and scans nothing: no row may walk `sessions` or `worktree_catalogue` to learn about itself, and `WorktreeInks` is never built inside `view`.
- The read for closed repositories starts no git process, reads only inside the listed repository's own `.git` folder, never follows a `gitdir:` pointer, never stats a path a repository's file names, and runs off the window's thread.
- Hiding and unpinning change settings only. Nothing on disk is touched except by the existing "Remove worktree…".
- Paths are compared with `core_domain::same_repository_path`; keys are `core_domain::repository_key`.
- Sizes: column 236 px (unchanged), row 40 px, badge 24 px, grip 12 px, one 8 px left inset for header, filter and rows, landing line 6 px high with round ends. Colours, radii and gaps come from `DesignTokens`.
- Exact copy, British English, sentence case: "Drag to reorder", "Sorted A–Z: switch to Manual to reorder", "Clear the filter to reorder", "Manual", "A–Z", "Pinned", "Open in {repository}", "Other", "Hidden", "Default", "missing", "(detached)", "{n} worktrees", "{shown} · {n} hidden", "Pin", "Unpin", "Hide", "Show", "Move up", "Move down", "Move to top", "Forget", "Forget {name}?", "Nothing on disk changes."
- Keep each file's own line endings (`core.autocrlf=true`; never `sed -i`). Commit straight to `main`, by path, only files you changed; never push, stash, reset or switch branch. **Other sessions edit `gui_app/src/app.rs`, `core_domain/src/model.rs` and the settings code:** run `git status` and re-read before each edit.
- Test first. The crate's tests pass before every commit (`cargo test --offline -p <crate>`, `--lib` for `gui_app`); run `cargo test --offline --workspace` at Tasks 3, 8 and 11.

## Review Focus

1. **One folder spelt two ways** (`D:\Repos\wt\x` and `d:/repos/wt/x/`) pinned, hidden or ordered twice: it is one worktree, with one pin and one place (Task 2: `a_folder_spelt_two_ways_is_one_worktree`).
2. **A settings file edited by hand:** a pin whose repository is not listed, two arrangements for one repository, a folder twice in an order, a folder both pinned and hidden. It loads, the stray entries do nothing, and the next save writes them tidy (Task 2: `a_hand_edited_sidebar_is_tidied`).
3. **The list changes under a drag** (an auto-fetch reloads the worktrees, or the carried repository is forgotten, between press and release): the drop moves nothing and nothing panics (Task 5: `a_drop_on_a_row_that_has_gone_moves_nothing`).
4. **A hostile or broken `.git`:** a `HEAD` of 50 MB or of bytes that are not text, a `worktrees` entry whose `gitdir` names `\\server\share\x`, 5,000 entries. The read is bounded, names the folder as text only, and never touches the network (Task 4: `a_hostile_git_folder_is_read_within_bounds`).
5. **A pin of another repository clicked when it cannot be honoured** (another open is in flight, or that repository no longer has the worktree): nothing is left pending; the repository opens without a forced tab and the pin reads "missing" (Task 8: `a_pin_that_cannot_be_opened_leaves_nothing_pending`).

## Files

| File | Responsibility |
|---|---|
| `core_domain/src/sidebar.rs` (new) | `SidebarSettings` and its rules; `ListSort`, `ListMove`; the `RepositoryGlancer` port and its types |
| `core_domain/src/model.rs` | `AppSettings::sidebar`; `move_repository_to`; `forget_recent` also forgets the arrangement |
| `config_adapter/src/lib.rs`, `app/src/startup.rs` | Carrying `sidebar` to and from disk |
| `git_adapter/src/glance.rs` (new), `git_adapter/src/tests/glance.rs` (new) | The file-only read of a repository's branch and linked worktrees |
| `app/src/main.rs`, `gui_app/src/lib.rs` | Handing the glancer to the window |
| `gui_app/src/sidebar.rs` (new) | `ListId`, `ListDrag`, `SidebarModel` and how it is built, `badge_letters`, and the app-level tests for the sidebar |
| `gui_app/src/view/hover_row.rs` (new) | The `HoverRow` widget and its tests |
| `gui_app/src/view/repositories.rs` | The column, the Repositories section and its rows |
| `gui_app/src/view/sidebar_worktrees.rs` (new) | The Worktrees section and its rows |
| `gui_app/src/view/tabs.rs`, `gui_app/src/view/explorer.rs` | Draw from the model; draggable; W3, W5, W6, W7 |
| `gui_app/src/view/worktrees.rs` | Dialogs only: the dead `worktrees_section`, `worktree_row` and `tag` go |
| `gui_app/src/context_menu.rs`, `gui_app/src/view/confirm.rs` | Menu additions; the Forget confirmation |
| `gui_app/src/app.rs` | Messages, handlers, the root found by folder, tab order, carrying state across a repository switch |
| `gui_app/src/icons.rs`, `gui_app/src/worktree_ink.rs` | Five icons; the lighter purple |

---

### Task 1: The repository is found by its folder, not by the first tab

**Files:** Modify `gui_app/src/app.rs`, `gui_app/src/view/repositories.rs`, `gui_app/src/view/mod.rs` (only if `perf_harness` needs a path).

**Interfaces:**
- Produces: `GitApp::repository_root(&self) -> Option<String>` now returns `workspace_path`, falling back to the first session's path only when `workspace_path` is `None` (the test constructors). `GitApp::root_index(&self) -> Option<usize>`: the session whose path is the repository's folder. `GitApp::is_current_repository(&self, path: &str) -> bool`.

- [ ] **Step 1: Record the "before" timings.** Run `cargo test --release --offline -p gui_app perf_harness -- --ignored --nocapture` and keep the printed lines for Task 11's commit message.

- [ ] **Step 2: Write the failing tests** in `app.rs`'s test module, beside `two_session_app`:

  - `the_repository_is_its_folder_not_the_first_tab`: an app opened from `FIRST` with sessions reordered to `[SECOND, FIRST]`; `repository_root()` is `FIRST`, `root_index()` is `Some(1)`, `is_current_repository(FIRST)` is true and `is_current_repository(SECOND)` false.
  - `a_parked_repository_comes_back_with_each_tab_on_its_own_adapter`: open A (tabs `[A-linked, A]`, in that order), open B, open A again. The session at A's own folder holds the adapter just opened (compare `Arc::ptr_eq`), the linked tab keeps its own, and only the linked tab has `load_on_show`.
  - `a_parked_repository_whose_own_tab_was_closed_gets_it_back`: as above after `CloseWorktreeTab` on A's own tab; on return a session on A's folder exists and holds the new adapter.
  - `closing_the_repositorys_own_tab_keeps_the_activity_key`: after `CloseWorktreeTab` on the root tab, `repository_root()` is still the repository's folder.

- [ ] **Step 3: Run them** (`cargo test --offline -p gui_app --lib the_repository_is parked_repository closing_the_repositorys`). Expected: FAIL (`root_index` missing; the adapter assertion fails).

- [ ] **Step 4: Implement.** Every reader of `sessions.first()` that means "the repository" goes through `repository_root()` / `root_index()` / `is_current_repository()`: `park_current` (the key), `take_back` (adapter and first status to the root session, `load_on_show` on the others; a missing root session is created with the adapter), `drop_repository`, and `panel` and `rail` in `view/repositories.rs`. Leave readers that mean "any session" alone. `grep -n "sessions.first()\|sessions\[0\]" gui_app/src` afterwards: each remaining use has a one-line comment saying why position is right.

- [ ] **Step 5: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS, the whole suite.

- [ ] **Step 6: Commit** `fix(gui): the repository is found by its folder, not by the first tab` (`gui_app/src/app.rs`, `gui_app/src/view/repositories.rs`).

---

### Task 2: The rules, and saving them

**Files:** Create `core_domain/src/sidebar.rs`. Modify `core_domain/src/lib.rs` (`mod sidebar; pub use sidebar::*;`), `core_domain/src/model.rs`, `config_adapter/src/lib.rs`, `app/src/startup.rs`.

**Interfaces (Produces):**

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListSort { #[default] Manual, Name }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListMove { Up, Down, Top }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedWorktree { pub repository: String, pub path: String }

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorktreeArrangement {
    pub repository: String,
    #[serde(default)] pub order: Vec<String>,
    #[serde(default)] pub hidden: Vec<String>,
}

/// Which parts of the sidebar are folded. Every `false` is the starting state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarFolds {
    pub repositories_folded: bool, pub worktrees_folded: bool,
    pub pinned_folded: bool, pub open_folded: bool,
    pub other_open: bool, pub hidden_open: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarSettings {
    pub repository_sort: ListSort,
    pub worktree_sort: ListSort,
    pub pinned: Vec<PinnedWorktree>,
    pub arrangements: Vec<WorktreeArrangement>,
    pub folds: SidebarFolds,
}

/// What Forget would lose for a repository; `None` when nothing was arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arranged { pub ordered: bool, pub hidden: usize, pub pinned: usize }

impl SidebarSettings {
    /// `listed` in the saved order, unknown folders after it in the order given. With
    /// `ListSort::Name`, by folder name ignoring case, then by path.
    pub fn arranged(&self, repository: &str, listed: &[Worktree]) -> Vec<Worktree>;
    /// Take `onto`'s place (before it coming from below, after it from above), as
    /// `AppSettings::move_repository` does. Saves the whole order as shown.
    pub fn move_worktree(&mut self, repository: &str, listed: &[Worktree], from: &str, onto: &str) -> bool;
    pub fn move_worktree_to(&mut self, repository: &str, listed: &[Worktree], path: &str, to: ListMove) -> bool;
    /// Drop from the order and the hidden marks what `listed` no longer has. Pins stay.
    pub fn prune(&mut self, repository: &str, listed: &[Worktree]) -> bool;
    pub fn pin(&mut self, repository: &str, path: &str) -> bool;      // also shows it
    pub fn unpin(&mut self, path: &str) -> bool;
    pub fn is_pinned(&self, path: &str) -> bool;
    pub fn move_pin(&mut self, from: &str, onto: &str) -> bool;
    pub fn move_pin_to(&mut self, path: &str, to: ListMove) -> bool;
    pub fn hide(&mut self, repository: &str, path: &str) -> bool;     // also unpins it
    pub fn show(&mut self, repository: &str, path: &str) -> bool;
    pub fn is_hidden(&self, repository: &str, path: &str) -> bool;
    pub fn arranged_summary(&self, repository: &str) -> Option<Arranged>;
    pub fn forget(&mut self, repository: &str) -> bool;
    /// One arrangement per repository, each folder once, never both pinned and hidden
    /// (the pin wins), no pin or arrangement for a repository not in `listed_repositories`.
    pub fn tidy(&mut self, listed_repositories: &[String]) -> bool;
}

/// Last folder name of a path.
pub fn folder_name(path: &str) -> &str;
```

In `model.rs`: `pub sidebar: SidebarSettings` on `AppSettings` (default `SidebarSettings::default()`); `pub fn move_repository_to(&mut self, path: &str, to: ListMove) -> bool`; `forget_recent` also calls `self.sidebar.forget(path)`.

- [ ] **Step 1: Write the failing tests** in `core_domain/src/sidebar.rs` (`wt(path, branch, is_main)` builds a `Worktree`):

  - `unknown_worktrees_follow_the_saved_order_in_gits_order`: saved order `[c, a]`, listed `[a, b, c, d]` → `[c, a, b, d]`.
  - `a_vanished_worktree_leaves_no_gap_and_is_pruned`: saved `[c, gone, a]`, hidden `[gone]`, listed `[a, c]` → `arranged` is `[c, a]`; `prune` returns true and leaves order `[c, a]`, hidden empty; a second `prune` returns false.
  - `moving_takes_the_place_of_the_row_dropped_on`: listed `[a, b, c, d]`, no saved order; `move_worktree(a, c)` → `[b, c, a, d]`; `move_worktree(d, b)` → `[d, b, c, a]`; moving onto itself or an unknown folder returns false.
  - `move_up_down_and_top`: from `[a, b, c]`: `c` Top → `[c, a, b]`; `a` Down → `[c, b, a]`; `b` Up → `[b, c, a]`; `b` Up again returns false.
  - `sorting_by_name_leaves_the_manual_order_alone`: saved `[c, a, b]`; with `worktree_sort = Name`, `arranged` is by folder name ignoring case (`Alpha`, `beta`, `Gamma`); the saved `order` is unchanged, and back in Manual `arranged` is `[c, a, b]`.
  - `pinning_shows_and_hiding_unpins`: hide then pin → pinned, not hidden; pin then hide → hidden, not pinned.
  - `pins_keep_their_own_order`: pin `x` (repo A), `y` (repo B), `z` (repo A); `move_pin(z, x)` → `[z, x, y]`; `move_pin_to(y, Top)` → `[y, z, x]`.
  - `forgetting_a_repository_drops_what_was_arranged_for_it`: repo A with an order, 2 hidden and 1 pin, repo B with 1 pin; `arranged_summary(A)` is `Some(Arranged { ordered: true, hidden: 2, pinned: 1 })`; after `forget(A)` it is `None`, and B's pin is still there. `arranged_summary` of a repository with nothing is `None`.
  - `a_folder_spelt_two_ways_is_one_worktree` (Review Focus 1): `pin(r, r"D:\Repos\wt\x")` then `pin(r, "d:/repos/wt/x/")` → one pin on Windows (`cfg!(windows)`; elsewhere use two spellings that differ only by separator and trailing slash); the same for `hide`, and `move_worktree` finds either spelling.
  - `a_hand_edited_sidebar_is_tidied` (Review Focus 2): a `SidebarSettings` built with a pin for an unlisted repository, two arrangements for one repository, `order: [a, a, b]`, and `a` both pinned and hidden; `tidy(&[repo])` returns true and leaves one arrangement with order `[a, b]`, `a` pinned and not hidden, and no stray pin; `tidy` again returns false.

  In `model.rs`: `forget_recent_forgets_the_arrangement` and `move_repository_to_top_up_and_down`. In `config_adapter/src/lib.rs`'s tests: `the_sidebar_survives_save_and_load` (a non-default `SidebarSettings` round-trips through the DTO) and `a_settings_file_from_before_the_sidebar_loads` (the existing old-file TOML string → `sidebar == SidebarSettings::default()`). In `app/src/startup.rs`'s tests: `the_windows_sidebar_reaches_the_disk` (`merge_window_settings` copies `incoming.sidebar`).

- [ ] **Step 2: Run** `cargo test --offline -p core_domain -p config_adapter -p app`. Expected: FAIL to compile (`SidebarSettings` not found).

- [ ] **Step 3: Implement** the types and functions above; add `sidebar` to `AppSettingsDto` (`#[serde(default)]`), its `Default`, both `From` impls, and `merge_window_settings`.

- [ ] **Step 4: Run** the same command. Expected: PASS.

- [ ] **Step 5: Commit** `feat(domain): the sidebar's order, pins and hidden worktrees, saved with the settings`.

---

### Task 3: The worktree list and the tabs follow the order; views draw one model

**Files:** Create `gui_app/src/sidebar.rs` (`mod sidebar;` in `gui_app/src/lib.rs`). Modify `gui_app/src/app.rs`, `gui_app/src/view/tabs.rs`, `gui_app/src/view/explorer.rs`, `gui_app/src/view/worktrees.rs`, `gui_app/src/view/mod.rs` (`perf_harness`).

**Interfaces:**
- Consumes: Task 1's `repository_root`, `root_index`; Task 2's `SidebarSettings`.
- Produces, in `gui_app/src/sidebar.rs`:

```rust
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct WorktreeRow {
    pub path: String,
    pub name: String,            // GitApp::worktree_folder's label for the open repository; folder_name otherwise
    pub branch: String,          // "(detached)" when none; "" when unknown
    pub colour: Option<iced::Color>, // None for a worktree of another repository
    pub repository: String,      // the repository it belongs to
    pub badge: String,           // that repository's badge letters
    pub is_default: bool,        // Worktree::is_main
    pub locked: bool,
    pub has_tab: bool,
    pub in_front: bool,
    pub pinned: bool,
    pub foreign: bool,           // belongs to a repository that is not open
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TabFacts { pub branch: String, pub colour: iced::Color, pub is_default: bool }

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct SidebarModel {
    pub pinned: Vec<WorktreeRow>,   // every pin, any repository, in pin order
    pub shown: Vec<WorktreeRow>,    // the open repository's worktrees that are not hidden, in order
    pub hidden: Vec<WorktreeRow>,   // the open repository's hidden worktrees, in order
    pub tabs: Vec<TabFacts>,        // one per session, same index
    pub inks: crate::worktree_ink::WorktreeInks,
}

impl SidebarModel {
    pub(crate) fn open(&self) -> impl Iterator<Item = &WorktreeRow>;     // shown, has_tab, not pinned
    pub(crate) fn other(&self) -> impl Iterator<Item = &WorktreeRow>;    // shown, no tab, not pinned
    pub(crate) fn unopened(&self) -> impl Iterator<Item = &WorktreeRow>; // shown, no tab (the `+` list)
}

pub(crate) fn badge_letters(name: &str) -> String;
```

- `GitApp` gains `pub(crate) sidebar: SidebarModel`, `fn rebuild_sidebar(&mut self)` (called in `update`'s tail beside `remember_open_tabs`), `fn arrange_worktrees(&mut self)` (puts `worktree_catalogue` in `settings.sidebar.arranged` order, prunes, then calls `order_tabs`) and `fn order_tabs(&mut self)` (stable sort of `sessions` by place in `worktree_catalogue`, unknown folders last, `active` kept by `SessionId`).

- [ ] **Step 1: Write the failing tests** in `gui_app/src/sidebar.rs` (helpers build an app with a catalogue and sessions as `catalogued_app` in `app.rs` does; make that helper `pub(crate)` under `#[cfg(test)]`):

  - `badges_take_two_letters_from_the_names_parts`: `ISL-Backend` → `IB`, `gd-forkbridge` → `GF`, `ISL.Azure.Infrastructure` → `IA`, `Backend` → `BA`, `t3code` → `T3`, `gd-obsidian-codespace` → `GO`, `x` → `X`, `""` → `""`, `--` → `""`.
  - `the_worktree_list_arrives_in_his_order`: saved order `[THIRD, FIRST]`; after `WorktreesLoaded` with git's `[FIRST, SECOND, THIRD]`, `worktree_catalogue` paths are `[THIRD, FIRST, SECOND]`.
  - `tabs_follow_the_order_and_the_front_tab_stays_in_front`: sessions `[FIRST, SECOND]`, `active` on SECOND, saved order `[SECOND, FIRST]` → sessions `[SECOND, FIRST]`, `active == 0`, `repository_root()` still FIRST.
  - `a_newly_opened_tab_lands_at_its_worktrees_place`: order `[THIRD, FIRST, SECOND]`, tabs on FIRST and SECOND; landing THIRD's tab gives `[THIRD, FIRST, SECOND]` with THIRD in front.
  - `restored_tabs_end_in_the_order_not_the_order_saved_with_them`: `app_remembering(&[FIRST, THIRD, SECOND], SECOND)` with saved order `[SECOND, THIRD, FIRST]`; after the restore finishes the tabs are `[SECOND, THIRD, FIRST]` and SECOND is in front.
  - `the_model_sorts_worktrees_into_groups`: catalogue FIRST (main, tab, in front), SECOND (tab), THIRD (no tab), FOURTH (hidden), THIRD pinned → `pinned` is `[THIRD]` (`pinned`, not `has_tab`, not `foreign`); `open()` is `[FIRST, SECOND]`; `other()` is empty; `unopened()` is `[THIRD]`; `hidden` is `[FOURTH]`; `shown` does not contain FOURTH; FIRST has `is_default` and `in_front`; `tabs.len() == sessions.len()` and `tabs[0].is_default`.
  - `a_worktree_git_no_longer_lists_is_pruned_but_its_pin_stays`: order and hidden name a folder absent from `WorktreesLoaded`; afterwards the arrangement has neither, and a pin on it is still in `sidebar.pinned` with `missing == true`.
  - `a_hand_edited_sidebar_is_tidy_in_the_window`: an app built from settings with a pin for an unlisted repository has no such pin in `settings.sidebar` after construction.
  - `no_view_builds_inks`: a source check in the style of the existing ADR 0007 guards (search `view/` for `WorktreeInks::for_catalogue`): none in `gui_app/src/view/`.

- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib sidebar::`. Expected: FAIL to compile.

- [ ] **Step 3: Implement.** `GitApp::new` calls `settings.sidebar.tidy(&settings.recent_repositories)`. `arrange_worktrees` runs in `WorktreesLoaded`'s `Ok` arm before `begin_tab_restore`, and wherever the arrangement or `worktree_sort` changes; `order_tabs` also runs when a session lands (`land_worktree`) and in `take_back`. Before relying on it, `grep -n "worktree_catalogue" gui_app/src` for any code that assumes the main worktree is first, and switch it to `is_main`. `tabs.rs` reads `app.sidebar.tabs[index]` (no catalogue scan, no `WorktreeInks`); the `+` list draws `app.sidebar.unopened()`; `explorer.rs`'s Worktrees group draws `app.sidebar.shown` filtered by the Explorer's filter, tags `is_default` rows "Default", and its header count reads `{shown}` or `{shown} · {n} hidden`. Delete `worktrees_section`, `worktree_row`, `tag` and their constants from `view/worktrees.rs`. Give `perf_harness`'s `big_app` a `rebuild_sidebar()` call and add one timing line for `rebuild_sidebar` itself on its 51-worktree scene; if that line is above 0.1 ms, guard the rebuild with a dirty flag set where its inputs change.

- [ ] **Step 4: Run** `cargo test --offline --workspace`. Expected: PASS.

- [ ] **Step 5: Commit** `feat(gui): worktrees and tabs follow his order; one sidebar model feeds every list`.

---

### Task 4: Reading closed repositories from their `.git` folder

**Files:** Modify `core_domain/src/sidebar.rs`. Create `git_adapter/src/glance.rs`, `git_adapter/src/tests/glance.rs` (wired in `git_adapter/src/lib.rs` and `tests.rs`). Modify `gui_app/src/lib.rs`, `gui_app/src/app.rs`, `gui_app/src/jobs.rs`, `app/src/main.rs`.

**Interfaces (Produces):**

```rust
// core_domain/src/sidebar.rs
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GlanceHead { Branch(String), Detached, #[default] Unknown }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeGlance { pub path: String, pub head: GlanceHead }

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepositoryGlance { pub head: GlanceHead, pub linked: Vec<WorktreeGlance> }
impl RepositoryGlance { pub fn worktrees(&self) -> usize { 1 + self.linked.len() } }

/// Port: what can be read of a repository without opening it. `None` when the folder,
/// or a `.git` that is a real folder inside it, is not there.
pub trait RepositoryGlancer: Send + Sync {
    fn glance(&self, repository: &str) -> Option<RepositoryGlance>;
}

// git_adapter/src/lib.rs
pub fn repository_glancer() -> impl core_domain::RepositoryGlancer;

// gui_app/src/lib.rs
pub type GlanceKeeper = Arc<dyn core_domain::RepositoryGlancer>;
```

`gui_app::run` and `run_welcome` take a trailing `glancer: GlanceKeeper`. `GitApp` gains `pub(crate) glancer: crate::GlanceKeeper` (default: one that answers `None`), `pub(crate) glances: Vec<(String, Option<RepositoryGlance>)>` keyed by `repository_key`, `Message::GlanceSidebar`, `Message::SidebarGlanced(Vec<(String, Option<RepositoryGlance>)>)`, and `fn glance_of(&self, repository: &str) -> Option<&RepositoryGlance>`.

- [ ] **Step 1: Write the failing tests** in `git_adapter/src/tests/glance.rs`, on real repositories made with the helpers `tests.rs` already has:

  - `a_plain_repository_has_its_branch_and_one_worktree`: `head` is `Branch` of the helper's default branch, `worktrees() == 1`.
  - `linked_worktrees_are_listed_with_their_branches`: after two `git worktree add`, `linked` has both folders (compare with `same_repository_path`) and their branches.
  - `a_detached_head_reads_as_detached`.
  - `a_missing_folder_and_a_git_file_read_as_none`: a folder that does not exist → `None`; a linked worktree's own folder (its `.git` is a file) → `None`.
  - `a_git_folder_that_is_a_link_is_not_followed` (`#[cfg(windows)]` with a junction, as `tests/links.rs` makes them): → `None`.
  - `a_hostile_git_folder_is_read_within_bounds` (Review Focus 4): a 50 MB `HEAD` → `Unknown`, and no more than 4,096 bytes of it were asked for; a `HEAD` of bytes that are not UTF-8 → `Unknown`; a `worktrees/evil/gitdir` naming `\\server\share\x\.git` → listed with `\\server\share\x` as its path; 5,000 entries under `worktrees/` → at most 1,000 are read. The test runs `glance_in` (below) through a recording `GlanceDisk` and asserts that every path it was asked about starts with the repository's own `.git` folder.

  In `app.rs`'s tests: `the_sidebar_read_runs_at_start_and_after_the_worktrees_load` (a fake glancer counts calls; it is asked for every listed repository but the open one), `a_glance_never_blocks_the_window` (the task is a background job: `update` returns before the fake glancer's 200 ms sleep ends), `glances_survive_a_repository_switch` (`glances` and `glancer` are the same after `RepositoryOpened`).

- [ ] **Step 2: Run** `cargo test --offline -p git_adapter glance` and the three `gui_app` tests. Expected: FAIL to compile.

- [ ] **Step 3: Implement** `git_adapter/src/glance.rs`. Every touch of the disk goes through one private trait, so the bounds can be tested:

  ```rust
  trait GlanceDisk {
      fn is_real_dir(&self, path: &Path) -> bool;                    // a folder, not a link or junction
      fn read_capped(&self, path: &Path, cap: usize) -> Option<Vec<u8>>;
      fn subdirs(&self, path: &Path, most: usize) -> Vec<PathBuf>;   // real folders only
  }
  fn glance_in(repository: &Path, disk: &dyn GlanceDisk) -> Option<RepositoryGlance>;
  ```

  The repository's `.git` must pass `is_real_dir` (`symlink_metadata`, and not a reparse point: reuse `folder_links.rs`). `HEAD` is read through `read_capped` (4,096 bytes): `ref: refs/heads/NAME` → `Branch(NAME)`, 40 or 64 hex → `Detached`, anything else → `Unknown`. For each folder under `.git/worktrees` (`subdirs`, 1,000 at most): the worktree's folder is the text of that entry's `gitdir` file with a trailing `/.git` or `\.git` removed, and its head is that entry's `HEAD`. The worktree's folder is never statted, opened or canonicalised. A count may therefore include a worktree whose folder has gone, which `git worktree list` would leave out: accepted, and noted in the doc comment.

- [ ] **Step 4: Wire it.** `app/src/main.rs` builds `Arc::new(git_adapter::repository_glancer())` and passes it to both run functions. `GitApp::glance_sidebar(&self) -> Task<Message>` runs the reads with `jobs::in_background` for `recent_repositories` except the open one, and answers with one `SidebarGlanced`. It is started by `Message::GlanceSidebar` (sent once from both run functions' first task), in `RepositoryOpened`'s `Ok` arm, and in `WorktreesLoaded`'s `Ok` arm. Check that creating a worktree, removing one and Refresh each end in `WorktreesLoaded`; where one does not, send `GlanceSidebar` from it. `glancer` and `glances` are carried across `*self = Self::new(…)` in `RepositoryOpened` like `editor`.

- [ ] **Step 5: Run** `cargo test --offline -p git_adapter -p gui_app --lib -p app`. Expected: PASS.

- [ ] **Step 6: Commit** `feat(git): a file-only read of a closed repository's branch and worktrees`.

---

### Task 5: One drag for every list

**Files:** Modify `gui_app/src/sidebar.rs`, `gui_app/src/app.rs`, `gui_app/src/view/repositories.rs` (only to keep it compiling on the new messages; its redraw is Task 7).

**Interfaces (Produces):**

```rust
// gui_app/src/sidebar.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListId { Repositories, Pinned, Worktrees }

/// What a press that never left its row does: the same drag serves rows that click differently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ListClick {
    OpenRepository,                       // a repository row
    OpenWorktree { repository: String },  // a sidebar worktree row
    SelectTab,                            // a tab
    InspectWorktree,                      // an Explorer worktree row (Message::WorktreeClicked)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ListDrag {
    pub list: ListId, pub item: String, pub click: ListClick,
    pub over: Option<String>, pub moved: bool,
}

/// Which side of `row` the carried item will land on, when `row` is the one under the pointer.
pub(crate) enum Landing { Before, After }
pub(crate) fn landing_side(order: &[&str], drag: &ListDrag, row: &str) -> Option<Landing>;
```

`GitApp::list_drag: Option<ListDrag>` replaces `repository_drag`. Messages replace the three `RepositoryDrag*`: `ListPressed { list: ListId, item: String, click: ListClick }`, `ListDragOver(String)`, `ListDragLeft`, plus `ListMoved { list: ListId, item: String, to: core_domain::ListMove }`, `RepositorySortToggled`, `WorktreeSortToggled`. `GitApp::can_drag(&self, list: ListId) -> bool`: Repositories needs `repository_sort == Manual` and an empty `repository_filter`; Worktrees needs `worktree_sort == Manual`; Pinned is always true.

`ListClick::OpenRepository` runs `OpenRepository` unless the row is the open repository or `opening` is true. `ListClick::OpenWorktree` runs `Message::SidebarWorktreeClicked { repository, path }`, which Task 8 handles; until then it falls back to `Message::OpenWorktree(path)`. Sidebar rows, tabs and Explorer rows of the open repository all drag in `ListId::Worktrees`: there is one order, so a tab dropped on a sidebar row is as good as a tab dropped on a tab.

- [ ] **Step 1: Write the failing tests** in `gui_app/src/sidebar.rs`. Move the three existing repository-drag tests from `app.rs` here, on the new messages, then add:

  - `a_worktree_dragged_onto_another_takes_its_place_everywhere`: catalogue `[FIRST, SECOND, THIRD]`, tabs on all three; `ListPressed(Worktrees, FIRST)`, `ListDragOver(THIRD)`, `PointerReleased` → catalogue, sessions and `sidebar.shown` are all `[SECOND, THIRD, FIRST]`, the tab that was in front is still in front, and the settings were saved once.
  - `a_pin_dragged_onto_another_moves_only_the_pins`: pins `[x, y, z]`; drag `z` onto `x` → pins `[z, x, y]`; the repository's worktree order is unchanged.
  - `a_drag_never_crosses_lists`: a `Pinned` drag with `ListDragOver` of a path that is not a pin drops nothing.
  - `leaving_the_list_drops_nothing`, `a_press_and_release_on_one_row_is_a_click` (one per `ListClick`: the right message runs, nothing moves).
  - `no_drag_while_sorted_or_filtered`: with `repository_sort = Name`, or a filter typed, `can_drag(Repositories)` is false, and a `ListPressed` followed by `ListDragOver` and a release only clicks; the same for `Worktrees` with `worktree_sort = Name`.
  - `the_menus_moves_do_what_a_drag_would`: `ListMoved` Up, Down and Top for each list; a move while sorted A–Z does nothing.
  - `toggling_the_sort_redraws_in_name_order_and_back`: `WorktreeSortToggled` twice → `Name` then `Manual`; catalogue and tabs are by name, then back in the saved order; saved each time.
  - `a_drop_on_a_row_that_has_gone_moves_nothing` (Review Focus 3): press on SECOND, `ListDragOver(THIRD)`, then a `WorktreesLoaded` without THIRD, then release → no change, no panic, `list_drag` is `None`; and the same with the carried repository forgotten mid-drag.
  - `the_landing_line_goes_on_the_side_the_row_will_land` (the existing `landing_side` test, moved from `view/repositories.rs`).

- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib sidebar::`. Expected: FAIL to compile.

- [ ] **Step 3: Implement.** `PointerReleased` takes `list_drag` and calls `drop_list`, which replaces `drop_repository`. A drop saves through `persist_settings` once. Repository rows keep working by sending `ListPressed { list: Repositories, item, click: OpenRepository }` from the badge, as today, until Task 7.

- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS.

- [ ] **Step 5: Commit** `refactor(gui): one drag for repositories, pins and worktrees`.

---

### Task 6: The row widget and the icons

**Files:** Create `gui_app/src/view/hover_row.rs` (`mod hover_row;` in `view/mod.rs`). Modify `gui_app/src/icons.rs`.

**Interfaces (Produces):**

```rust
// view/hover_row.rs
/// A row that lights when the pointer is over it and shows `hover` (laid out over the same
/// bounds) only then. No message and no state: it reads the cursor when drawing and when an
/// event arrives, as a button does. Events go to `hover` first while the pointer is over
/// the row, then to `base`.
pub(super) struct HoverRow<'a, Message> { /* base, hover, fill, radius */ }
pub(super) fn hover_row<'a, Message: 'a>(base: impl Into<Element<'a, Message>>) -> HoverRow<'a, Message>;
impl<'a, Message> HoverRow<'a, Message> {
    pub(super) fn hover(self, layer: impl Into<Element<'a, Message>>) -> Self;
    pub(super) fn fill(self, colour: iced::Color, radius: f32) -> Self;
    /// Never lights or shows `hover`: for every row while a drag is on.
    pub(super) fn still(self, still: bool) -> Self;
}
```

Icons, with the codepoints checked against the bundled font: `Icon::Gripper` `'\u{EB04}'`, `Icon::StarFull` `'\u{EB59}'`, `Icon::StarEmpty` `'\u{EA6A}'`, `Icon::Eye` `'\u{EA70}'`, `Icon::EyeClosed` `'\u{EAE7}'`.

- [ ] **Step 1: Write the failing tests** in `hover_row.rs`, driving a real `UserInterface` as `view/gate.rs`'s tests do:

  - `the_hover_layer_takes_presses_only_under_the_pointer`: base and hover each hold a button over the same spot; a press with the cursor on the row publishes the hover button's message; `still(true)` publishes the base's.
  - `a_press_outside_reaches_neither_layer`.
  - `the_row_is_as_big_as_its_base`: the hover layer's size never changes the layout.
  - `widget_state_survives_the_pointer_leaving`: a `text_input` in the base keeps its cursor after the pointer moves off and on.

  The existing icon test (every icon is in `codicon.ttf`) covers the five new variants once they are in its list.

- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib hover_row icons`. Expected: FAIL to compile.

- [ ] **Step 3: Implement** `HoverRow` as an `iced::advanced::Widget` with two children, both always in the tree (iced keeps widget state by position). Draw: the fill when hovered, then `base`, then `hover` when hovered.

- [ ] **Step 4: Run** the same command. Expected: PASS.

- [ ] **Step 5: Commit** `feat(gui): a row that lights and shows its actions under the pointer; five icons`.

---

### Task 7: The Repositories section, redrawn

**Files:** Modify `gui_app/src/view/repositories.rs`, `gui_app/src/sidebar.rs`, `gui_app/src/app.rs`.

**Interfaces:**
- Consumes: `ListPressed`, `ListDragOver`, `ListDragLeft`, `can_drag`, `landing_side` (Task 5); `hover_row` and the icons (Task 6); `glance_of` (Task 4); `badge_letters` (Task 3).
- Produces: `SidebarModel::repositories: Vec<RepositoryRow>`, built in `rebuild_sidebar`:

```rust
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RepositoryRow {
    pub path: String, pub name: String, pub badge: String,
    pub second_line: String,   // branch, "(detached)", or the parent folder when unknown
    pub worktrees: usize,      // 0 when unknown; drawn only above 1
    pub current: bool,
}
```

in the drawn order (the saved order, or by name ignoring case when `repository_sort == Name`), not yet filtered. Messages `SidebarFoldToggled(SidebarFold)` with `enum SidebarFold { Repositories, Worktrees, Pinned, Open, Other, Hidden }`, saved.

- [ ] **Step 1: Write the failing tests** in `gui_app/src/sidebar.rs`:

  - `the_open_repositorys_row_comes_from_what_is_loaded`: the open repository's `second_line` is its HEAD branch from the session's branches and `worktrees` is the catalogue's length, with no glance for it.
  - `a_closed_repositorys_row_comes_from_its_glance`: `Branch("feature-ui")` and two linked → `second_line == "feature-ui"`, `worktrees == 3`; `Detached` → `(detached)`; no glance → the parent folder and `worktrees == 0`.
  - `repositories_sorted_by_name_ignore_case_and_keep_the_saved_order`.
  - `folding_a_section_is_saved`.

- [ ] **Step 2: Run** them. Expected: FAIL to compile.

- [ ] **Step 3: Implement the model, then the view.** In `repositories.rs`: the header band (`section_header_band_style`) folds the list; the filter box and a `Manual` / `A–Z` button sit on one line; each row is `mouse_area(hover_row(base).hover(layer))` where `base` is grip, badge (`badge_letters`, two letters), name over `second_line`, and the worktree mark with the count at the right of the second line when above 1, and `layer` holds the `×` at the right (not on the current row). The whole row sends `ListPressed { list: Repositories, item, click: OpenRepository }` when `can_drag`, else `OpenRepository` directly; a dimmed grip carries the tip that says why. While a drag is on: rows are `still`, each reports `on_enter`, the carried row's badge, name and second line are drawn in `text_muted` by passing the colour to each text (not through the container), the landing line is 6 px with round ends, and the list shows the grabbing hand (Tasks 8 and 9 do the same for their lists). One 8 px left inset for header, filter and rows. The rail draws `badge_letters` in its tiles. The row's tip is the full path.

- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS.

- [ ] **Step 5: Render** with the harness (memory note `offscreen-render-check`; stage the scene as the note `requested-items-status` says) at 1282×832: the panel at rest, hover on a row, mid-drag, dropped, A–Z, a filter typed, the rail. Look at each shot; fix what is off before committing.

- [ ] **Step 6: Commit** `feat(gui): repository rows with a grip, two-letter badge, branch and worktree count`.

---

### Task 8: The Worktrees section

**Files:** Create `gui_app/src/view/sidebar_worktrees.rs` (`mod sidebar_worktrees;`). Modify `gui_app/src/view/repositories.rs` (the column hosts both sections), `gui_app/src/sidebar.rs`, `gui_app/src/app.rs`.

**Interfaces:**
- Consumes: `SidebarModel` (Task 3), `ListPressed` and `ListClick::OpenWorktree` (Task 5), `hover_row` and icons (Task 6), `glance_of` (Task 4), `SidebarFoldToggled` (Task 7).
- Produces: `Message::WorktreePinToggled { repository: String, path: String }`, `Message::WorktreeHiddenToggled { path: String }` (the open repository's), `Message::SidebarWorktreeClicked { repository: String, path: String }`; `GitApp::front_after_open: Option<(String, String)>` (repository, worktree), carried across `RepositoryOpened`.

- [ ] **Step 1: Write the failing tests** in `gui_app/src/sidebar.rs`:

  - `pinning_moves_a_row_to_pinned_and_unpinning_puts_it_back`; `hiding_moves_a_row_to_hidden_and_closes_no_tab`; `hiding_a_pinned_worktree_unpins_it` (each also asserts the settings were saved).
  - `a_click_on_a_worktree_of_this_repository_opens_or_fronts_its_tab`: no tab → a tab opens at its place and is in front; a tab behind → it comes to the front; nothing else changes.
  - `a_click_on_a_pin_of_another_repository_opens_it_with_that_tab_in_front`: twice, once for a repository never opened this run (the tab restore ends with the pin's tab in front, added to the remembered tabs if it was not among them) and once for a parked one (`take_back`, then the pin's tab in front).
  - `a_pin_of_another_repository_shows_its_branch_from_the_glance`: `foreign`, `colour == None`, branch from `linked`; the repository's own folder reads from `head` and has `is_default`; a glance without that folder → `missing`; no glance at all → not missing, branch `""`.
  - `a_pin_that_cannot_be_opened_leaves_nothing_pending` (Review Focus 5): clicked while `opening` is true → ignored, `front_after_open` is `None`; clicked when that repository's worktree list no longer has it → the repository opens, no tab is forced, `front_after_open` is `None` after the restore, and the row is `missing`.

- [ ] **Step 2: Run** them. Expected: FAIL to compile.

- [ ] **Step 3: Implement the handlers, then the view.** The column is the Repositories section over the Worktrees section, each scrolling on its own: the repository list is as tall as its rows, at least four rows and at most half the column while the Worktrees section is open. `sidebar_worktrees.rs` draws the header (count of the open repository's worktrees, the existing "New worktree…" button, the `Manual` / `A–Z` button) and the four groups from `app.sidebar` (`pinned`, `open()`, `other()`, `hidden`), each with a band header that folds it and is drawn only when it has rows. A row: grip; filled star when pinned (in `base`) or an outline star in the same place on hover (in the hover layer); the repository badge in Pinned only; a dot when `has_tab`; name over branch (the row's `colour`, or `text_secondary` when `None`; "missing" in `text_muted`); "Default" when `is_default`; the eye in the hover layer at the right (`Icon::EyeClosed` hides, `Icon::Eye` shows in Hidden). The row in front has the accent outline. Pinned rows drag in `ListId::Pinned`; the other groups in `ListId::Worktrees`, with the grip dimmed and its tip "Sorted A–Z: switch to Manual to reorder" when `can_drag` is false. The flyout from the rail shows the same column.

- [ ] **Step 4: Run** `cargo test --offline --workspace`. Expected: PASS.

- [ ] **Step 5: Render** at 1282×832 and 1000×600: every group open and folded, hover, a drag in Pinned and in Open, a missing pin, a pin of another repository, the flyout. Fix what is off.

- [ ] **Step 6: Commit** `feat(gui): a Worktrees section in the sidebar: pinned, open, other and hidden`.

---

### Task 9: Tabs and the Explorer's group: draggable, and the audit's faults

**Files:** Modify `gui_app/src/view/tabs.rs`, `gui_app/src/view/explorer.rs`, `gui_app/src/worktree_ink.rs`, `gui_app/src/app.rs`.

**Interfaces:** Consumes `ListPressed` with `ListClick::SelectTab` and `ListClick::InspectWorktree`, `hover_row`, `SidebarModel`.

- [ ] **Step 1: Write the failing tests:**

  - `gui_app/src/sidebar.rs`: `a_tab_dragged_onto_another_moves_the_worktree` (the catalogue, the tabs and `sidebar.shown` all change); `a_click_on_a_tab_selects_it`; `a_click_on_an_explorer_row_inspects_and_a_second_opens` (the double-click still opens, timed from the releases).
  - `gui_app/src/worktree_ink.rs`: `every_ink_passes_as_text_on_every_fill_it_is_drawn_on`: for each of `WORKTREE_COLOURS`, the WCAG contrast against `bg_sidebar` (#111214) and `bg_raised` (#1A1B1E) is at least 4.5; write the ratio function in the test module.
  - `gui_app/src/view/tabs.rs`: `a_tab_has_no_tip_while_a_menu_or_a_drag_is_on` (a small `fn shows_tip(app: &GitApp) -> bool`).

- [ ] **Step 2: Run** them. Expected: the ink test FAILS on purple at about 4.3; the others fail to compile.

- [ ] **Step 3: Implement.** Purple becomes `0xB46CF8`. A tab is `mouse_area(hover_row(…).fill(bg_raised))` sending `ListPressed { list: Worktrees, item: path, click: SelectTab }` when `can_drag(Worktrees)`; its `×` stays a button; an inactive tab's fill is `bg_sidebar`; the carried tab is drawn muted and the landing place is a 6 px upright line with round ends. The tip is wrapped only when `shows_tip`. The Explorer's worktree rows get the same press (`click: InspectWorktree`) when its filter is empty and `can_drag`, and a dot before the name when `has_tab` (audit W6). For the scroll bar (W5): find why iced draws it when the tabs fit (render with three tabs and with fourteen) and draw it only when they do not.

- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`, then `cargo run --offline -p design_sync` and check that only the purple changed in `design/system/tokens.json`. Expected: PASS.

- [ ] **Step 5: Render** at 1282×832: three tabs (no bar), fourteen tabs (a bar), a tab mid-drag and dropped, the right-click menu on a tab with no tip over it, an Explorer row dragged. Fix what is off.

- [ ] **Step 6: Commit** `feat(gui): tabs and Explorer worktrees drag in his order; tip, scroll bar and contrast fixed`.

---

### Task 10: The menus and the Forget question

**Files:** Modify `gui_app/src/context_menu.rs`, `gui_app/src/view/confirm.rs`, `gui_app/src/view/mod.rs`, `gui_app/src/view/repositories.rs`, `gui_app/src/view/sidebar_worktrees.rs`, `gui_app/src/view/tabs.rs`, `gui_app/src/view/explorer.rs`, `gui_app/src/app.rs`.

**Interfaces (Produces):**

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct WorktreeMarks { pub pinned: bool, pub hidden: bool, pub in_pinned_list: bool, pub foreign: bool }

// ContextTarget
Worktree { path: String, branch: String, is_main: bool, repository: String, marks: WorktreeMarks },
Repository { path: String, current: bool },

// ContextActionKind
PinWorktree { repository: String, path: String }, UnpinWorktree { path: String },
HideWorktree { path: String }, ShowWorktree { path: String },
MoveInList { list: crate::sidebar::ListId, item: String, to: core_domain::ListMove },
ForgetRepository { path: String },
```

`context_actions` gains a last parameter `lists: ListFacts` (`struct ListFacts { repositories_manual: bool, worktrees_manual: bool }`). `GitApp::confirm_forget: Option<String>`; `Message::ConfirmForgetRepository`, `Message::CancelForgetRepository`.

- [ ] **Step 1: Write the failing tests:**

  - `context_menu.rs`: `a_worktrees_menu_offers_pin_hide_and_moves` (labels in order after the existing items: "Pin", "Hide", "Move up", "Move down", "Move to top"; pinned → "Unpin"; hidden → "Show"; moves disabled when `worktrees_manual` is false, except in the pinned list); `a_pin_of_another_repository_offers_only_what_can_be_done_from_here` ("Unpin", the three moves, "Open folder", "Copy path"; no "New worktree…", no "Remove worktree…"); `a_repositorys_menu_moves_and_forgets` ("Move up", "Move down", "Move to top", "Forget"; Forget disabled on the current one; moves disabled when `repositories_manual` is false).
  - `gui_app/src/sidebar.rs`: `forget_asks_only_when_there_is_something_to_lose` (`ForgetRepository` on a repository with an order, 2 hidden and 1 pin sets `confirm_forget` and forgets nothing; `ConfirmForgetRepository` forgets it with its arrangement and pins; `CancelForgetRepository` changes nothing; a repository with nothing arranged is forgotten at once); `escape_closes_the_forget_question`; `the_forget_question_says_what_goes` (a pure `fn forget_question(name: &str, arranged: Arranged) -> (String, String)`: `("Forget ISL-Backend?", "Its worktree order, 2 hidden marks and 1 pin go with it. Nothing on disk changes.")`; only the parts that exist are named, singular for 1: "Its 1 pin goes with it. Nothing on disk changes.").

- [ ] **Step 2: Run** them. Expected: FAIL to compile.

- [ ] **Step 3: Implement.** Every place that builds `ContextTarget::Worktree` (tabs, Explorer, the sidebar) fills `marks` from its model row. Repository rows and worktree rows open the menu on a right press. The Forget question is a dialog in `view/confirm.rs` in the style of `confirm_drop_stash`, with "Forget" and "Cancel".

- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS.

- [ ] **Step 5: Render** the three menus and the Forget question at 1282×832.

- [ ] **Step 6: Commit** `feat(gui): pin, hide and move from the menus; Forget asks when there is something to lose`.

---

### Task 11: The checks, and what is written down

**Files:** Modify `design/system/layout.md`, `design/system/components/Tab/README.md`; create `design/system/components/Sidebar/README.md`; modify `docs/analysis/2026-11-24-usability-triage.md`; the memory note `requested-items-status`.

- [ ] **Step 1: The whole workspace.** `cargo test --offline --workspace` and `cargo clippy --offline --workspace --all-targets`. Expected: PASS, no new warnings.

- [ ] **Step 2: `perf_harness` after.** Same command as Task 1 Step 1, plus the `rebuild_sidebar` line. `view` must not be slower than "before" beyond the run-to-run noise of three runs; if it is, find the row that scans.

- [ ] **Step 3: The full render pass** the spec's Checks section lists: 1282×832 and 1000×600; text size 12, 14 and 18; the audit's scene and a 51-worktree one; each group open and folded; hover; a drag mid-way and dropped in each list; a tab dragged; the menus; A–Z; a filter; a missing pin; the rail and its flyout. Look at every shot. Then delete the scratch folder (its target folder is over 2 GB) and confirm `git status` shows no harness file in the checkout.

- [ ] **Step 4: A fresh reviewer** reads the whole change against the spec (superpowers:requesting-code-review); fix what it finds, with a test first for each behaviour fault.

- [ ] **Step 5: Write it down.** The design-system pages (the sidebar's two sections and rows, the tab strip's drag and inactive fill, the worktree colours' contrast note); the triage row (what was built, the commits, what was rendered, what was not checked by hand); the memory note.

- [ ] **Step 6: Commit** `docs: the sidebar's order and worktrees, built` with the before and after `perf_harness` lines in the message.

- [ ] **Step 7: Ask grego** for his leave to try the feel of the drag on his screen (memory note `offscreen-render-check`, "Hand checks"). That feel decides whether the spec's approach 2 is needed; say so when asking.

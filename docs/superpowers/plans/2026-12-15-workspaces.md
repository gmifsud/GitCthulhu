---
status: pending
type: reference
word_count: 4168
language: en
---
# Workspaces Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **This file holds Rust generics** (`Option<String>`). An editor that round-trips Markdown as rich text strips them as if they were HTML tags. If a signature below reads `Option` or `Vec` with nothing after it, restore the file from git before using it.

**Goal:** Let grego name sets of repositories and single worktrees ("workspaces"), see only the picked one's rows in the sidebar, and switch between them with coloured chips in the title row.

**Architecture:** The rules are pure functions on `core_domain::SidebarSettings`, which already travels to disk whole. `gui_app/src/sidebar.rs` builds the first section's rows either from every listed repository or from the picked set, and also the chips and the window's title; views only draw them. A row opens through the paths a repository row and a pin already use (`OpenRepository`, `SidebarWorktreeClicked`).

**Tech Stack:** Rust, iced 0.13, the existing `core_domain`, `config_adapter`, `gui_app` and `app` crates. No new crates.

**Spec:** `docs/superpowers/specs/2026-12-15-workspaces-design.md` (approved by grego 2026-12-15). Read it first: "What grego sees" is the requirement and is not repeated here.

## Before Task 1

Other sessions work in this folder (the draggable sidebar column was committed to these same files on 2026-12-15, while this plan was written). **Start each task only when `git status --short` shows the files it touches clean:** a commit by path would take another session's half-done work with it. If one is changed and not by you, say so and stop.

This file was stripped of its generics in the working folder within minutes of its first commit. Read it with `git show HEAD:docs/superpowers/plans/2026-12-15-workspaces.md`, not from disk.

## Global Constraints

- `gui_app` depends on `core_domain` and iced only (ADR 0001). Every state change goes through `GitApp::update` (ADR 0002).
- No message per pointer move. `view` draws `SidebarModel` and scans nothing. Every new input of `sidebar::build` is hashed in `fingerprint`, or named `_` there with the reason (ADR 0007).
- In code a workspace is a **working set** (`WorkingSet`, `set`). On screen it is always "workspace". Nothing existing is renamed.
- Paths are compared with `core_domain::same_repository_path`; keys are `core_domain::repository_key`.
- Removing a row, deleting a workspace and renaming a row change settings only: never a repository, worktree, tab, pin, order or hidden mark.
- `accent_primary` means "selected" and is never a workspace's colour. Only a chip's icon is coloured.
- Row widths come from `GitApp::shown_sidebar_width`, never from 236. Sizes, radii and gaps come from `DesignTokens` and the constants already in `view/repositories.rs`.
- Exact copy, British English, sentence case: "All", "New workspace", "New workspace…", "Edit workspace", "Name", "Colour", "Icon", "Create", "Save", "Cancel", "Edit…", "Move left", "Move right", "Delete…", "Delete {name}?", "Add to {name}…", "Add to workspace…", "Open another folder…", "Rename in {name}…", "Remove from {name}", "Filter {name}", "Nothing here yet. Add a repository or a worktree with +.", "Switch to workspace: {name}", "Switch to workspace: All", "missing", "(detached)".
- Keep each file's own line endings (`core.autocrlf=true`; never `sed -i`). Commit straight to `main`, by path, only files you changed; never push, stash, reset or switch branch. Other sessions edit the same files: run `git status` and re-read before each edit.
- Test first. The crate's tests pass before every commit (`cargo test --offline -p <crate>`, `--lib` for `gui_app`). Run `cargo test --offline --workspace` at Tasks 2, 4 and 8.

## Review Focus

1. **Chips pressed in quick succession**, the second while the first one's repository is still opening: the second press does nothing, and no half-done switch is left behind (Task 4: `a_pick_while_a_repository_opens_is_ignored`).
2. **A workspace whose last row cannot be opened** (a drive that is not plugged in, a folder moved away): the error shows as today, the workspace stays picked, nothing stays pending, and a pick of another one works at once (Task 4: `a_failed_open_leaves_the_set_picked_and_nothing_pending`).
3. **Awkward names:** spaces only, 200 characters, emoji, "all", a name that differs from another only by case. Refused with the reason or cut with an ellipsis; the title row never overflows (Task 1: `a_name_is_checked`; Task 6: `a_long_name_never_pushes_the_buttons_out`).
4. **A settings file edited by hand or written by a newer version:** an unknown colour or icon, two sets with one identifier, the same folder twice, a picked set that is not there, a row of a repository not listed. The file loads and the rest of the settings are kept (Task 2: `a_hand_edited_set_is_tidied`, `an_unknown_colour_or_icon_loads`).
5. **A worktree in a workspace removed with "Remove worktree…"**, or from outside while it was the row last in front: its row reads "missing", a click on it and a pick of the workspace open nothing, and × still takes it out (Task 4: `a_removed_worktree_stays_as_a_missing_row`).

## Files

| File | Responsibility |
|---|---|
| `core_domain/src/working_set.rs` (new) | `WorkingSet`, `WorkingSetItem`, `SetColour`, `SetIcon`, and their rules on `SidebarSettings` |
| `core_domain/src/sidebar.rs` | The two new fields; `forget`, `arranged_summary` and `tidy` know the sets |
| `config_adapter/src/lib.rs`, `app/src/startup.rs` | Tests only: the block already travels whole |
| `gui_app/src/sidebar.rs` | Rows, chips and title in `SidebarModel`; `ListId::Set`; the places the Add window offers; app-level tests |
| `gui_app/src/app.rs` | Messages and handlers: pick, click, add, the prompts, "last in front" |
| `gui_app/src/view/working_sets.rs` (new) | The title row's chips, the arrow's list, the New/Edit and Rename dialogs, `fit_chips` |
| `gui_app/src/view/repositories.rs` | The first section draws a set's rows, header, filter hint and empty note |
| `gui_app/src/view/top_bar.rs`, `gui_app/src/view/mod.rs`, `gui_app/src/view/confirm.rs` | Chips in the title row; the new layers; the Delete question |
| `gui_app/src/palette.rs` | Two purposes and their items; "Switch to workspace" commands |
| `gui_app/src/context_menu.rs` | Two targets and the new actions |
| `gui_app/src/icons.rs`, `gui_app/src/theme.rs`, `gui_app/src/lib.rs` | Three icons; the seven colours; the window's title |

---

### Task 1: The rules of a working set

**Files:** Create `core_domain/src/working_set.rs`; modify `core_domain/src/lib.rs` (module and `pub use`), `core_domain/src/sidebar.rs` (fields; `move_onto` and `move_step` become `pub(crate)`).

**Interfaces — produces:**

```rust
/// Loads an unknown name as `Violet`; saved as its snake_case name.
pub enum SetColour { Violet, Gold, Teal, Blue, Green, Pink, Coral }
/// Loads an unknown name as `Bolt`.
pub enum SetIcon { Bolt, Star, Folder, Cloud, Tag, Terminal, Target, Beaker, Globe, Repo }
// Both: Copy, `const ALL`, Default = the first, `#[serde(from = "String", into = "String")]`.

pub struct WorkingSetItem { pub repository: String, pub worktree: Option<String>, pub name: Option<String> }
impl WorkingSetItem {
    /// `folder` inside `repository`; the repository's own folder gives `worktree: None`.
    pub fn new(repository: &str, folder: &str) -> Self;
    /// The worktree's folder, or the repository's: what identifies the row in its set.
    pub fn folder(&self) -> &str;
    /// His name for it, else `folder_name(self.folder())`.
    pub fn shown_name(&self) -> &str;
}
pub struct WorkingSet { pub id: u32, pub name: String, pub colour: SetColour, pub icon: SetIcon, pub last: Option<String>, pub items: Vec<WorkingSetItem> }
impl WorkingSet {
    pub fn item(&self, folder: &str) -> Option<&WorkingSetItem>;
    /// The one row the window is on: the row whose folder is `front`, else the whole-repository row of `repository`.
    pub fn outlined(&self, repository: Option<&str>, front: Option<&str>) -> Option<&WorkingSetItem>;
    /// What picking this set opens: nothing when a row is outlined; else `last`, else the first row.
    pub fn to_open(&self, repository: Option<&str>, front: Option<&str>) -> Option<&WorkingSetItem>;
    /// A whole-repository row with a worktree of the same repository also in the set: it means its own folder.
    pub fn means_own_folder(&self, item: &WorkingSetItem) -> bool;
}
pub enum SetNameFault { Empty, Taken, Reserved }
pub const MAX_SET_NAME: usize = 40; // characters, as is a row's own name

// on SidebarSettings, which gains `pub picked: Option<u32>` and `pub sets: Vec<WorkingSet>`
pub fn check_set_name(&self, name: &str, except: Option<u32>) -> Result<String, SetNameFault>; // trimmed, cut to MAX_SET_NAME
pub fn create_set(&mut self, name: &str, colour: SetColour, icon: SetIcon) -> Result<u32, SetNameFault>; // does not pick it
pub fn edit_set(&mut self, id: u32, name: &str, colour: SetColour, icon: SetIcon) -> Result<bool, SetNameFault>;
pub fn delete_set(&mut self, id: u32) -> bool; // picked falls back to None
pub fn move_set(&mut self, id: u32, to: ListMove) -> bool; // Up is left
pub fn unused_look(&self) -> (SetColour, SetIcon); // first of each no set uses; the first of all when none is free
pub fn set(&self, id: u32) -> Option<&WorkingSet>;
pub fn picked_set(&self) -> Option<&WorkingSet>; // None when `picked` names no set
pub fn pick_set(&mut self, id: Option<u32>) -> bool;
pub fn add_to_set(&mut self, id: u32, item: WorkingSetItem) -> bool; // false when its folder is there
pub fn remove_from_set(&mut self, id: u32, folder: &str) -> bool; // clears `last` when it was that row
pub fn name_in_set(&mut self, id: u32, folder: &str, name: &str) -> bool; // blank or the folder's own name gives None
pub fn move_in_set(&mut self, id: u32, from: &str, onto: &str) -> bool;
pub fn move_in_set_to(&mut self, id: u32, folder: &str, to: ListMove) -> bool;
pub fn note_last(&mut self, id: u32, folder: &str) -> bool;
```

Field order matters for TOML: in every struct the plain values come before the lists of tables, and `picked` before `pinned`. `None` fields are skipped on save. `SidebarSettings` is already `#[serde(default)]`; give both new structs the same.

- [ ] **Step 1: Write the failing tests** in `working_set.rs`, with `REPO = "/r/back"`, `WT = "/r/back.worktrees/wip"`, `OTHER = "/r/front"`:

  - `a_name_is_checked`: `"  "` → `Empty`; `"all"` and `" All "` → `Reserved`; `"cim wolt"` when "CIM Wolt" exists → `Taken`, but `Ok` with `except` naming that set; `" CIM 🐙 "` → `Ok("CIM 🐙")`; 200 letters → `Ok` of 40.
  - `a_folder_is_in_a_set_once`: add `new(REPO, WT)`, then the same folder with a trailing slash, then `new(WT, WT)`: one item, whose repository is still `REPO`. `new(REPO, "/r/back/")` has `worktree: None`. The same folder goes into a second set.
  - `one_row_is_outlined`: set `[whole REPO, WT]`. `outlined(Some(REPO), Some(WT))` is the WT row; `(Some(REPO), Some(REPO))` the whole row; `(Some(REPO), Some("/r/back.worktrees/other"))` the whole row; `(Some(OTHER), Some(OTHER))` none. Set `[WT]` alone with another worktree of REPO in front: none.
  - `picking_opens_the_last_row_else_the_first`: nothing outlined and no `last` → the first item; after `note_last(WT)` → WT; a row outlined → `None`; an empty set → `None`; after `remove_from_set(WT)` → the first item again.
  - `a_repository_beside_its_worktree_means_its_own_folder`: true for the whole row in `[whole REPO, WT]`, false in `[whole REPO, whole OTHER]`, false for the WT row.
  - `moving_stays_inside_one_set`: two sets with the same three items; `move_in_set` and `move_in_set_to` on one leave the other as it was.
  - `sets_touch_nothing_else`: with a pin, an order and a hidden mark for REPO: create, add, name, remove and delete leave `pinned` and `arrangements` equal to before.
  - `deleting_the_picked_set_picks_all`; `a_new_set_takes_the_first_free_look` (first set Violet and Bolt, second Gold and Star); `a_blank_row_name_goes_back_to_the_folders`.

- [ ] **Step 2: Run** `cargo test --offline -p core_domain working_set`. Expected: FAIL to compile.
- [ ] **Step 3: Implement** the interfaces. A new identifier is one more than the highest in use.
- [ ] **Step 4: Run** `cargo test --offline -p core_domain`. Expected: PASS. `gui_app` will not compile yet, because `fingerprint` destructures `SidebarSettings`: name the fields there as `sets: _, picked: _` with the comment "Task 3 hashes these", and run `cargo check --offline --workspace --all-targets` (tests that spell out a whole `SidebarSettings` need the new fields or `..Default::default()`).
- [ ] **Step 5: Commit** `feat(domain): working sets: named sets of repositories and worktrees`.

---

### Task 2: Forget, tidy and the settings file

**Files:** Modify `core_domain/src/sidebar.rs`, `gui_app/src/sidebar.rs` (`forget_question`); tests also in `config_adapter/src/lib.rs` and `app/src/startup.rs`.

**Interfaces:**
- Consumes: Task 1.
- Produces: `Arranged` gains `pub rows: usize` (rows of that repository over all sets). `forget(repository)` also removes every item whose `repository` is it, and a `last` that named one. `tidy(listed)` also: drops items of repositories not in `listed`, as it does pins; keeps each folder once per set; turns an item whose worktree is its own repository into the whole repository; gives a repeated identifier a new one (the later set); clears a `picked` or `last` that names nothing.

- [ ] **Step 1: Write the failing tests.**

  - `core_domain/src/sidebar.rs`: `forgetting_a_repository_takes_its_rows_out_of_every_set` (two sets; the other repository's rows and both sets stay; `arranged_summary` counted `rows: 3`; a repository with only rows gives `Some`); `a_hand_edited_set_is_tidied` (one case for each rule above; a second `tidy` returns false).
  - `config_adapter`: extend `the_sidebar_survives_save_and_load` with two sets, one with a named row and a `last`, and a `picked`; add `an_unknown_colour_or_icon_loads` (a file with `colour = "ultraviolet"`, `icon = "unicorn"` loads as Violet and Bolt, and `ui_size` in the same file is kept); extend `a_settings_file_from_before_the_sidebar_loads` with "no sets, nothing picked".
  - `app/src/startup.rs`: extend `the_windows_sidebar_reaches_the_disk` with a set.
  - `gui_app/src/sidebar.rs`: extend `the_forget_question_says_what_goes`: worktree order, 1 pin and 2 rows → "Its worktree order, 1 pin and 2 workspace rows go with it. Nothing on disk changes."; one row alone → "Its 1 workspace row goes with it. Nothing on disk changes."

- [ ] **Step 2: Run** them in the four crates. Expected: FAIL.
- [ ] **Step 3: Implement.** In `forget_question`, count the parts to choose "goes" or "go" rather than adding a fourth case to the present condition.
- [ ] **Step 4: Run** `cargo test --offline --workspace`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(domain): forgetting a repository takes its workspace rows with it`.

---

### Task 3: The model: rows, chips and the window's title

**Files:** Modify `gui_app/src/sidebar.rs`, `gui_app/src/icons.rs`, `gui_app/src/theme.rs`, `gui_app/src/lib.rs`, `gui_app/src/app.rs` (`window_title` only).

**Interfaces — produces:**

```rust
// RepositoryRow: `path` is the row's folder (a worktree's for a worktree row); new fields
pub repository: String,      // the repository it belongs to; equal to `path` on a repository's row
pub is_worktree: bool,
pub missing: bool,
// `current` now means "outlined". Under All that is the open repository, as before.

pub(crate) struct ChipRow { pub id: Option<u32>, pub name: String, pub icon: Icon, pub colour: Option<SetColour>, pub rows: usize, pub picked: bool }

// SidebarModel gains
pub picked_set: Option<(u32, String)>,
pub chips: Vec<ChipRow>,     // empty when there is no set; else All first (`id: None`, Icon::ListFlat), then the sets in order
pub title: String,

// ListId gains
Set(u32),

impl DesignTokens { pub(crate) fn set_colour(&self, colour: SetColour) -> Color }
pub(crate) fn set_icon(icon: SetIcon) -> Icon          // icons.rs
impl GitApp { pub(crate) fn window_title(&self) -> String }
```

Colours: Violet `#c4a1ff`, Gold `#e5b94b`, Teal `#6bc1c1`, Blue `#70aeff`, Green `#7ee787`, Pink `#f472b6`, Coral `#ffa198`. New icons: `Zap` `\u{EA86}`, `Beaker` `\u{EA79}`, `Globe` `\u{EB01}` (add to `Icon::ALL`, whose test proves the bundled font has them); the rest map to `StarFull`, `Folder`, `Cloud`, `Tag`, `Terminal`, `Target`, `Repo`.

- [ ] **Step 1: Write the failing tests** in `gui_app/src/sidebar.rs`, on `first_open_with_a_pin_of_elsewhere` (`FIRST` open with `SECOND` and `THIRD` as worktrees, `ELSEWHERE` closed):

  - `a_picked_sets_rows_replace_the_repositories`: a set of whole `ELSEWHERE`, `SECOND` named "CIM Backend", `ELSEWHERE_WT`. With a glance for `ELSEWHERE`: names in order; second lines are the glance's branch, `feature`, and the linked worktree's branch; `worktrees` is the count on the first and 0 on the others; badges are the letters of `ELSEWHERE`, `FIRST`, `ELSEWHERE`; `repository` is right on each.
  - `a_rows_second_line_before_anything_is_read`: no glance: the whole row shows the parent folder, the worktree row an empty line, and neither is `missing`.
  - `a_gone_worktree_is_missing`: a glance or a loaded worktree list without it gives `missing: true`; an empty worktree list does not.
  - `only_the_row_in_front_is_outlined`: the four cases of Task 1's `one_row_is_outlined`, read from `current`.
  - `sorted_by_name_a_set_goes_by_the_names_shown`; `all_is_drawn_as_before_when_a_set_exists` (equal to the rows with no set).
  - `the_chips`: none without sets; with two, three chips, All first with `rows` equal to the listed repositories; `picked` follows the settings.
  - `the_windows_title`: no session → "GitCthulhu"; All, on `SECOND` → "GitCthulhu | second"; the set picked → "GitCthulhu | CIM Wolt | CIM Backend"; `THIRD` in front, not a row → "GitCthulhu | CIM Wolt | third".
  - `every_change_to_a_set_rebuilds_the_model`: name, colour, icon, order of sets, an item added, moved and named, and `picked` each change `fingerprint`; `last` does not.
  - `theme.rs`: `workspace_colours_read_on_a_chip`: each of the seven is at least 3:1 on `chip` and on `bg_raised`, and none is `accent_primary`.

- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib`. Expected: FAIL to compile.
- [ ] **Step 3: Implement.** `repository_rows` keeps the All case; a new `set_rows(source, set)` makes the other, and the two share one function for "branch, count and missing of this folder" so `foreign_pin` and the rows cannot disagree. `fingerprint` destructures `WorkingSet` and `WorkingSetItem` in full (`last: _`, "decides what a pick opens, drawn nowhere"). Pass `GitApp::window_title` to both `iced::application` calls in place of the fixed text.
- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(gui): the sidebar's model knows workspaces; the window's title says what is open`.

---

### Task 4: Picking a workspace, and its rows in the sidebar

**Files:** Modify `gui_app/src/app.rs`, `gui_app/src/sidebar.rs` (`ListClick`, tests), `gui_app/src/view/repositories.rs`.

**Interfaces — produces:**

```rust
Message::WorkingSetPicked(Option<u32>)
Message::SetRowClicked { folder: String }          // a row of the picked set
Message::RemoveFromSet { set: u32, folder: String }
ListClick::OpenSetRow
```

Behaviour the tests pin:
- `WorkingSetPicked`: ignored while `opening`. Otherwise sets `picked`, clears `repository_filter`, saves, then opens the item `to_open` gives, as a click on its row would.
- `SetRowClicked`: nothing when the row is `current` or `missing`. A worktree row, a whole row that `means_own_folder`, and a whole row of the open repository go through `SidebarWorktreeClicked { repository, path: folder }`. Any other whole row goes through `OpenRepository`.
- "Last in front": in `update`, just before `remember_open_tabs`, and in the pick handler before it saves, `note_last` records the outlined row of the picked set. Only when `tab_restore` is `Done` and nothing is `opening`, so a tab shown for a moment during a restore is not recorded. It saves nothing by itself.

- [ ] **Step 1: Write the failing tests** in `gui_app/src/sidebar.rs`:

  - `a_pick_opens_the_row_last_in_front`: on `FIRST`; a set `[whole ELSEWHERE, ELSEWHERE_WT]` with `last` the worktree: `opening`, `front_after_open` is the pair, and after `open_elsewhere`, the list and `land`, that tab is in front and the model outlines its row. With no `last`, the first row's own folder is in front.
  - `a_pick_of_where_he_already_is_opens_nothing`; `picking_all_opens_nothing_and_shows_every_repository_in_order`; `an_empty_set_opens_nothing`.
  - `a_pick_while_a_repository_opens_is_ignored`: `picked`, `front_after_open` and the filter are unchanged.
  - `a_failed_open_leaves_the_set_picked_and_nothing_pending`: after `RepositoryOpened(_, Err(open_failure(..)))`: picked still, `front_after_open` none, `open_failure` some; a pick of another set then opens.
  - `a_click_on_each_kind_of_row`: whole, closed, alone in the set → `OpenRepository` with no `front_after_open`; whole, closed, beside its worktree → `front_after_open` is `(repo, repo)`; whole, open, its worktree in front and also a row → the own folder's tab comes forward; worktree, open repository → its tab; the outlined row → nothing.
  - `a_removed_worktree_stays_as_a_missing_row`: the worktree list arrives without it: `missing`; a click and a pick open nothing; `RemoveFromSet` takes it out.
  - `what_was_last_in_front_is_kept`: selecting another tab that is a row changes `last`; going to a pin outside the set does not, and keeps the set picked with no row `current`; during a tab restore nothing is recorded.
  - `a_draft_survives_a_switch_there_and_back`: a commit subject typed on `FIRST`, pick the set (opens `ELSEWHERE`), then a set that holds `FIRST`: the subject is there.
  - `the_picked_set_is_shown_at_start_and_opens_nothing`: a window opened on `FIRST` from settings with a picked set that does not hold it: the set's rows, none `current`, `opening` false.
  - `a_drag_in_a_set_moves_only_that_set`: `ListId::Set(id)`: the set's order changes and is saved once; `recent_repositories` and the other set do not. Sorted or filtered, no drag starts, as for the repositories.
  - In `view/repositories.rs`: `a_sets_filter_matches_name_branch_and_folder`; `the_repositories_filter_is_unchanged`.

- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib`. Expected: FAIL to compile.
- [ ] **Step 3: Implement the handlers** (`drop_list`, `can_drag` and `move_listed` gain the `Set` case, with the repositories' sort and filter rules).
- [ ] **Step 4: Draw it** in `view/repositories.rs`. With a set picked: the header's title is the name in capitals, cut with an ellipsis to the room it has, and its count the set's rows; the filter's hint is "Filter {name}"; an empty set shows the note; a row uses `ListId::Set(id)` and `ListClick::OpenSetRow`; its `×` sends `RemoveFromSet` and is there on the outlined row too; a missing row is drawn as a missing pin is in `view/sidebar_worktrees.rs`; the rail's badges send `SetRowClicked`. The header's `+` stays as it is until Task 7, and a set's rows have no right-click menu until then (the repository menu's Forget must not be offered on them).
- [ ] **Step 5: Run** `cargo test --offline --workspace`. Expected: PASS.
- [ ] **Step 6: Render** (memory note `offscreen-render-check`) at 1282×832 with a set of three in the probe's settings: at rest, hover on the outlined and another row, a drag mid-way and dropped, a missing row, an empty set, the rail and its flyout. Look at every shot.
- [ ] **Step 7: Commit** `feat(gui): a picked workspace shows its own rows in the sidebar`.

---

### Task 5: Making, editing, deleting and renaming

**Files:** Create `gui_app/src/view/working_sets.rs`; modify `gui_app/src/app.rs`, `gui_app/src/view/mod.rs`, `gui_app/src/view/confirm.rs`.

**Interfaces — produces:**

```rust
pub(crate) enum SetPrompt {
    /// `id: None` makes one. `filing` is the row that goes in first ("Add to workspace… → New workspace…").
    Edit { id: Option<u32>, name: String, colour: SetColour, icon: SetIcon, filing: Option<WorkingSetItem> },
    RenameRow { set: u32, folder: String, name: String },
    Delete { id: u32 },
}
GitApp::set_prompt: Option<SetPrompt>
Message::AskNewSet { filing: Option<WorkingSetItem> }
Message::AskEditSet(u32)
Message::AskDeleteSet(u32)
Message::AskRenameSetRow { set: u32, folder: String }
Message::SetPromptName(String)
Message::SetPromptColour(SetColour)
Message::SetPromptIcon(SetIcon)
Message::SetPromptSubmitted
Message::SetPromptCancelled
Message::SetMoved { id: u32, to: ListMove }
pub(crate) fn name_fault_text(fault: SetNameFault, name: &str) -> String
pub(crate) fn delete_set_question(name: &str, rows: usize) -> (String, String)
```

Copy: `Empty` → "Give it a name."; `Reserved` → "\"All\" is the whole list. Choose another name."; `Taken` → "There is already a workspace called {name}." The Delete question: "Delete CIM Wolt?" and "Its list of 3 goes with it. Nothing on disk changes, and the repositories stay under All."

- [ ] **Step 1: Write the failing tests** in `gui_app/src/sidebar.rs`:

  - `making_a_set_picks_it_and_opens_nothing`: the prompt starts with the unused look; after a name and submit the set exists, is picked, is empty and was saved once.
  - `making_one_from_a_rows_menu_files_the_row_and_stays_put`: with `filing`: the set holds it, `picked` and the open repository are as before, and `opening` is false.
  - `a_bad_name_keeps_the_dialog_open`: submit with `"all"`: nothing is made and the prompt stays; the three texts, from `name_fault_text`.
  - `editing_keeps_the_rows_and_the_id`; `cancel_changes_nothing`.
  - `deleting_asks_only_when_there_are_rows`: an empty set goes at once; with rows `SetPrompt::Delete` opens and submit deletes; deleting the picked one shows All and opens nothing.
  - `renaming_a_row`: the name shows in the model; blank goes back to the folder's name.
  - `escape_closes_the_prompt_and_the_list_keys_wait`: Escape closes it; `modal_open()` is true while it is open.
  - `a_prompt_survives_a_repository_opening_behind_it`: `RepositoryOpened` keeps `set_prompt` with what was typed.

- [ ] **Step 2: Run** them. Expected: FAIL to compile.
- [ ] **Step 3: Implement.** `set_prompt` joins `modal_open`, the Escape chain, `dialog()` in `view/mod.rs`, and the values carried across in `RepositoryOpened`. A prompt about a set that has gone is dropped on submit. The dialogs use `modal`, `heading`, `accent_button` and `command_button` of `view/confirm.rs` (make them `pub(super)`) and `field_style`; a colour is a round 18 px button and an icon a 24 px one, the chosen one with a 2 px `text_primary` edge, each with its name as its tip. The name field has the focus when a prompt opens, and Enter submits.
- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS.
- [ ] **Step 5: Render** both dialogs at text size 12 and 18, with an error showing, and the Delete question.
- [ ] **Step 6: Commit** `feat(gui): make, edit, delete and rename in workspaces`.

---

### Task 6: The chips in the title row

**Files:** Modify `gui_app/src/view/working_sets.rs`, `gui_app/src/view/top_bar.rs`, `gui_app/src/view/mod.rs`, `gui_app/src/app.rs`, `gui_app/src/context_menu.rs`.

**Interfaces — produces:**

```rust
/// Which chips are drawn, by index, in order. 0 ("All") and `picked` always are; the picked one takes the place of
/// the last that would fit. `widths` are whole chips; `room` is what the arrow and the + leave.
pub(crate) fn fit_chips(widths: &[f32], picked: usize, room: f32, gap: f32) -> Vec<usize>
GitApp::set_list: Option<(f32, f32)>               // the arrow's list is open, at this pointer position
Message::SetListToggled
ContextTarget::Set { id: u32 }
ContextActionKind::EditSet { id: u32 }, MoveSet { id: u32, to: ListMove }, DeleteSet { id: u32 }
```

- [ ] **Step 1: Write the failing tests.**

  - `view/working_sets.rs`: `the_chips_that_fit`: widths `[50, 100, 100, 100]`, gap 10: room 400 → all; room 270, picked 1 → `[0, 1, 2]`; room 270, picked 3 → `[0, 1, 3]`; room 60, picked 2 → `[0, 2]`; picked 0, room 60 → `[0]`. `a_long_name_never_pushes_the_buttons_out`: a chip's width for a 40-character name is at most `MAX_CHIP` (180.0).
  - `context_menu.rs`: `a_chips_menu`: "Edit…", "Move left", "Move right", "Delete…", with the moves on as everywhere else.
  - `gui_app/src/sidebar.rs`: `the_arrows_list_closes_on_a_pick_and_on_escape`; `moving_a_chip_saves_the_order`.

- [ ] **Step 2: Run** them. Expected: FAIL to compile.
- [ ] **Step 3: Implement.** In `title_row`: with no chips in the model, today's row plus a quiet "New workspace" button before "Recent"; with chips, the name and folder give way to an `iced::widget::responsive` as high as a chip (24 px) that measures with `text_measure`, calls `fit_chips` and draws the chips, the arrow and the +. (`responsive` is how `view/history.rs` gets its width; the wordmark and the buttons then need no measuring.) If "All" and the picked chip do not fit together, the picked one's name is cut further. Chips, the arrow's rows and "New workspace" are disabled while `app.opening`. The arrow's list is a layer in `view/mod.rs` beside `branch_popup`, placed with `menu_origin` at `set_list`, in the branch popup's panel style; the pencil is a button of its own in each row. A press outside closes it. All has no right-click menu and no pencil.
- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS.
- [ ] **Step 5: Render** at 1282×832 and 1000×600, text size 12, 14 and 18: no workspace; three; fifteen with long names, the last one picked; the arrow's list; a chip's menu and a chip's tip. Nothing wraps, nothing overlaps "Recent", and the branch row has not moved.
- [ ] **Step 6: Commit** `feat(gui): workspaces as chips in the title row`.

---

### Task 7: Adding rows, and switching by keyboard

**Files:** Modify `gui_app/src/palette.rs`, `gui_app/src/view/palette.rs`, `gui_app/src/sidebar.rs`, `gui_app/src/app.rs`, `gui_app/src/context_menu.rs`, `gui_app/src/view/repositories.rs`; the places that build `ContextTarget::Worktree` need no change.

**Interfaces — produces:**

```rust
PalettePurpose::AddToSet(u32)            // "Add a repository or a worktree"
PalettePurpose::FileInSet                // "Add to which workspace?"; the row is PaletteState::filing
PaletteState::filing: Option<WorkingSetItem>
PaletteKind::WorkingSet                  // badge "workspace"
PaletteTarget::AddItem { set: u32, item: WorkingSetItem }
PaletteTarget::OtherFolder { set: u32 }
PaletteTarget::FileIn { set: Option<u32>, item: WorkingSetItem }   // None: make one first
PaletteTarget::PickSet(Option<u32>)
Message::AskAddToSet(u32)
Message::AskFileInSet(WorkingSetItem)
Message::AddToSet { set: u32, item: WorkingSetItem }
Message::ChooseFolderForSet(u32), Message::FolderForSetChosen(u32, Option<String>)
GitApp::add_after_open: Option<(u32, String)>
ContextTarget::SetRow { set: u32, set_name: String, item: WorkingSetItem }
ContextActionKind::AddToSet { item: WorkingSetItem }, RenameInSet { set: u32, folder: String }, RemoveFromSet { set: u32, folder: String }
pub(crate) struct Place { pub item: WorkingSetItem, pub branch: String }
pub(crate) fn places(source: &ModelSource) -> Vec<Place>          // sidebar.rs
pub(crate) fn rank_with_last(items: &[PaletteItem], query: &str) -> Vec<usize>   // the last item stays last, whatever is typed
```

`places`, for each listed repository in order: the repository itself, then its worktrees. The open repository's come from `catalogue` and a closed one's from its glance. Two rules keep a folder from showing twice:
1. When the open repository is itself a linked worktree whose main worktree (`is_main`) is also listed, its whole list is offered as that main repository's.
2. A folder that is a linked worktree of a listed repository is offered only as that, even when it is listed itself. Otherwise the first mention of a folder wins.

- [ ] **Step 1: Write the failing tests.**

  - `gui_app/src/sidebar.rs`: `every_place_is_offered_once` (the open repository's worktrees, a closed one's from its glance, one not read yet offering itself alone; and both rules above, with a listed linked worktree, closed and open); `a_pick_in_the_add_window_adds_and_opens_nothing` (at the end, saved, palette closed, `opening` false); `what_is_in_the_set_is_left_out`; `another_folder_joins_once_it_has_opened` (after `FolderForSetChosen` nothing is added and `add_after_open` is set; after `RepositoryOpened` `Ok` the whole repository is in the set and in `recent_repositories`; after `Err` neither the row nor the pending pair is left; chosen while another open runs, nothing is pending); `add_to_workspace_lists_those_without_it` (a set that has the folder is not listed; "New workspace…" is last and opens the prompt with `filing`).
  - `palette.rs`: `the_last_entry_stays_last` (query "zzz" gives the last index alone); `switching_is_offered_under_commands_once_there_is_a_set` ("Switch to workspace: All" and one for each set under `>`, none without sets).
  - `context_menu.rs`: `a_set_rows_menu`: "Move up", "Move down", "Move to top", "Rename in CIM Wolt…", "Remove from CIM Wolt", "Add to workspace…", "Open folder", "Copy path"; `every_place_can_be_filed`: a repository's menu, a worktree's and a foreign pin's each have "Add to workspace…", with the item made from the target's `repository` and `path`.

- [ ] **Step 2: Run** them. Expected: FAIL to compile.
- [ ] **Step 3: Implement.** The sidebar header's `+` sends `AskAddToSet` with the tip "Add to {name}…" when a set is picked. An item's label is its folder's name and its detail "{repository} · {branch}". `PickSet` sends `WorkingSetPicked`. Rows of a set open `ContextTarget::SetRow` on a right press. `add_after_open` is carried into the rebuilt window and used there once, as `front_after_open` is.
- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS.
- [ ] **Step 5: Render** the Add window, with and without a query; "Add to workspace…" from a repository row, a tab and an Explorer row; a set row's menu.
- [ ] **Step 6: Commit** `feat(gui): add repositories and worktrees to a workspace`.

---

### Task 8: The checks, and what is written down

**Files:** Modify `design/system/components/Sidebar/README.md`, `design/system/layout.md`, `design/system/icons.md`; create `design/system/components/WorkspaceChips/README.md`; modify `docs/analysis/2026-11-24-usability-triage.md`; the memory note `requested-items-status`.

- [ ] **Step 1: The whole workspace.** `cargo test --offline --workspace` and `cargo clippy --offline --workspace --all-targets`. Expected: PASS, no new warnings.
- [ ] **Step 2: `perf_harness`.** `cargo test --release --offline -p gui_app perf_harness -- --ignored --nocapture`, three runs at the commit before Task 1 (in a copy under the scratch folder, never by switching branch here) and three now, with twelve sets of three rows in the scene and one picked. The whole window must not be slower beyond the noise between runs.
- [ ] **Step 3: The full render pass** the spec's Checks section lists, with real pointer events. Look at every shot. Then delete the scratch folder and confirm `git status` shows no harness file.
- [ ] **Step 4: A fresh reviewer** reads the whole change against the spec (superpowers:requesting-code-review). Fix what it finds, with a test first for each behaviour fault.
- [ ] **Step 5: Write it down:** the design-system pages, the triage row (what was built, the commits, what was rendered, what was not checked by hand) and the memory note.
- [ ] **Step 6: Commit** `docs: workspaces, built`, with the before and after `perf_harness` lines in the message.
- [ ] **Step 7: Ask grego** for his leave to try it on his own three places: `D:\Repos\Integration`, and the Eyesel CIM / Wolt worktrees of ISL-Backend and ISL-Frontend.

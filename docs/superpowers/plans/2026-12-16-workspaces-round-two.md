---
status: pending
type: reference
word_count: 2404
language: en
---
# Workspaces Round Two Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **This file holds Rust generics** (`Option<String>`). Something on this machine strips angle-bracketed words from Markdown files on disk. Read this plan with `git show HEAD:docs/superpowers/plans/2026-12-16-workspaces-round-two.md`, never from disk.

**Goal:** Name the repository on every tab and in the window, make the tab strip follow the picked workspace across repositories with visited repositories kept warm, and group the Repositories list by a fixed set of kinds.

**Architecture:** Classification is a pure `core_domain` function over names, fed by the existing file-only read (`RepositoryGlancer`), which now also lists a repository's top-level names. The strip, the groups and the badges are built in `sidebar::build` and drawn by the views. A warm switch reuses a parked repository's sessions and git connections instead of running the opener, and refreshes quietly.

**Tech Stack:** Rust, iced 0.13, the existing crates. No new crates.

**Spec:** `docs/superpowers/specs/2026-12-16-workspaces-round-two-design.md` (approved by grego 2026-12-16). Read it first; "What a press on a tab does", "Kept warm" and "How a repository is classified" are requirements not repeated here. Round one: `docs/superpowers/specs/2026-12-15-workspaces-design.md`.

## Global Constraints

- `gui_app` depends on `core_domain` and iced only (ADR 0001). Every state change goes through `GitApp::update` (ADR 0002).
- `view` draws the model and scans nothing; every new input of `sidebar::build` is hashed in `fingerprint`, which destructures its inputs in full (ADR 0007).
- One repository is open at a time. A tab never shows another repository's history, changes or branches.
- Nothing is started for a parked repository: no auto-fetch, no probes, no reload.
- The closed-repository read stays file-only, inside the repository's own folder, no link followed; top-level names at most 200.
- The kinds, in this order, with these names: Backend, Frontend, Mobile, Integration, Infrastructure, Analytics, Harness, Tools, Vaults, Other.
- Exact copy, British English, sentence case: "Kind…", "Automatic", "Group by kind", "Add to {workspace}", "Remove from {workspace}", "missing", "In {repository}: {error}", window title `GitCthulhu | {workspace} | {repository} › {place}` (`GitCthulhu | {repository} › {place}` under All; the `› {place}` part dropped for an unnamed own-folder tab).
- Paths are compared with `core_domain::same_repository_path`; keys are `core_domain::repository_key`.
- Keep each file's own line endings (`core.autocrlf=true`; never `sed -i`). Commit straight to `main`, by path, only files you changed; never push, stash, reset or switch branch. Other sessions edit the same files: `git status` and re-read before each edit.
- Test first. The crate's tests pass before every commit (`cargo test --offline -p <crate>`, `--lib` for `gui_app`); `cargo test --offline --workspace` at Tasks 2, 5 and 7.

## Review Focus

1. **Leaving a repository while a git action runs on its tab** (a commit, a push), then coming back: the result is there, no error lands over the other repository, nothing reloaded while parked (Task 6: `an_action_left_running_lands_on_its_parked_tab`).
2. **A workspace naming more than eight repositories:** none of its repositories is dropped from the warm set; others are dropped oldest first (Task 5: `the_picked_workspaces_repositories_are_never_dropped`).
3. **A parked repository forgotten under All, or its folder gone:** forgetting drops its parked state; a gone folder falls back to the full open and its failure screen (Task 5: `forgetting_drops_a_warm_repository`, `a_gone_folder_falls_back_to_the_full_open`).
4. **A whole-repository row with one of its other worktrees in front as an extra tab:** no row is outlined, the extra tab is the one in front, the title names that folder (Task 4: `an_extra_tab_in_front_outlines_no_row`).
5. **Odd folder names:** a drive root, a name of digits only, non-Latin letters, a name naming two kinds (`api-tools` is Backend, the first in order): no panic, the table's order decides (Task 1: `odd_names_classify_without_panic`).

## Files

| File | Responsibility |
|---|---|
| `core_domain/src/kind.rs` (new) | `RepoKind`, `words`, `classify`; the kind settings rules |
| `core_domain/src/sidebar.rs`, `core_domain/src/working_set.rs` | New settings fields; `forget`/`tidy`; a whole row always means its own folder |
| `git_adapter/src/glance.rs` | Top-level names in the read |
| `gui_app/src/sidebar.rs` | Kind groups, strip tabs, badges and title in the model |
| `gui_app/src/view/repositories.rs`, `gui_app/src/view/tabs.rs`, `gui_app/src/view/top_bar.rs` | Drawing them |
| `gui_app/src/app.rs` | Warm switch, parked landings, messages |
| `gui_app/src/palette.rs`, `gui_app/src/context_menu.rs` | "Kind…" list; tab menus |

---

### Task 1: Kinds and classification

**Files:** Create `core_domain/src/kind.rs`; modify `core_domain/src/lib.rs`, `core_domain/src/sidebar.rs`.

**Interfaces — produces:**

```rust
pub enum RepoKind { Backend, Frontend, Mobile, Integration, Infrastructure, Analytics, Harness, Tools, Vaults, Other }
// Copy, Ord in that order, `const ALL: [RepoKind; 10]`, `fn label(self) -> &'static str`,
// `#[serde(from = "String", into = "String")]` snake_case; an unknown string loads as `Other` and is then dropped as a choice by `tidy`.
pub fn words(name: &str) -> Vec<String>;                      // lower case
pub fn classify(repository: &str, top_names: &[String]) -> RepoKind;
pub struct KindChoice { pub repository: String, pub kind: RepoKind }
// SidebarSettings gains (plain values before tables for TOML):
pub group_by_kind_off: bool,          // default false: grouping on
pub kinds: Vec<KindChoice>,
pub folded_kinds: Vec<RepoKind>,
// and methods
pub fn chosen_kind(&self, repository: &str) -> Option<RepoKind>;
pub fn choose_kind(&mut self, repository: &str, kind: Option<RepoKind>) -> bool;   // None = Automatic
pub fn kind_of(&self, repository: &str, top_names: &[String]) -> RepoKind;      // chosen, else classify
pub fn toggle_kind_fold(&mut self, kind: RepoKind) -> bool;
```

The word lists and the order of the rules are the spec's ("How a repository is classified"), verbatim. `words` splits at non-alphanumerics, at a lower-to-upper change, and before the last capital of a run of capitals followed by a small letter. Step 2's `.obsidian` gives Vaults and `Cargo.toml` gives Tools; a top-level name otherwise gives its words.

- [ ] **Step 1: Write the failing tests** in `kind.rs`:
  - `words_split_as_the_spec_says`: `SFAPlusReactNative` → `["sfa","plus","react","native"]`; `ISL.Azure.Infrastructure` → `["isl","azure","infrastructure"]`; `gd-azurecloudide` → `["gd","azurecloudide"]`; `Dundas.BI.slnx` → `["dundas","bi","slnx"]`.
  - `his_fifteen_repositories`: each path in the spec's table, with these top-level names where the name gives nothing: GitCthulhu `["Cargo.toml","AGENTS.md"]`, Knowledge `[".obsidian"]`; all others `[]`. Expected kinds exactly as the table (gd-azurecloudide Tools).
  - `the_parent_folder_counts`: `D:\Repos\Tools\gd-azurecloudide` → Tools; `D:\Repos\gd-azurecloudide` with no names → Other.
  - `top_level_names_only_when_the_name_gives_nothing`: `D:\Repos\Backend` with `[".obsidian"]` → Backend.
  - `odd_names_classify_without_panic`: `D:\`, `D:\123`, `D:\Repos\Проект`, `""` → Other; `D:\api-tools` → Backend.
  - `a_choice_wins_and_automatic_drops_it`; `an_unknown_saved_kind_is_dropped_by_tidy`; `forgetting_drops_the_choice`; `folds_toggle`.
- [ ] **Step 2: Run** `cargo test --offline -p core_domain kind`. Expected: FAIL to compile.
- [ ] **Step 3: Implement**; `forget` and `tidy` in `sidebar.rs` drop choices of forgotten or unlisted repositories, keep one choice per repository and drop `Other` choices that came from unknown strings (a deliberate `Other` choice is kept: store the source of the value in the serde conversion, or keep unknown strings out with a wrapper; builder's call). In `gui_app/src/sidebar.rs::fingerprint` name the three new fields `_` with the comment "Task 3 hashes these".
- [ ] **Step 4: Run** `cargo test --offline -p core_domain` and `cargo check --offline --workspace --all-targets`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(domain): repositories by kind, from their names`.

---

### Task 2: Top-level names in the read, and settings on disk

**Files:** Modify `core_domain/src/sidebar.rs` (`RepositoryGlance`), `git_adapter/src/glance.rs` and its tests, `gui_app/src/app.rs` (`glance_sidebar` targets), `config_adapter/src/lib.rs` and `app/src/startup.rs` (tests).

**Interfaces — produces:** `RepositoryGlance` gains `pub top_names: Vec<String>`; `GlanceDisk` gains `fn names(&self, path: &Path, most: usize) -> Vec<String>` (the first `most` entry names in listing order, names only, nothing opened or followed); `const MOST_TOP_NAMES: usize = 200`. `glance_sidebar` reads every listed repository, the open one included.

- [ ] **Step 1: Write the failing tests.** git_adapter: `top_level_names_are_listed`, `at_most_200_names`, `a_name_that_is_a_link_is_listed_but_not_followed` (through the recording `GlanceDisk`: no question asked below the top folder), `a_missing_folder_gives_no_names`. gui_app: `the_open_repository_is_read_for_its_names` (the fake glancer is asked for the open one too). config_adapter: kinds, folds and the switch survive save and load; an old file loads as grouping on, nothing chosen; an unknown kind string in a file loads, and the rest of the file is kept. startup: `merge_window_settings` carries them.
- [ ] **Step 2: Run** them. Expected: FAIL.
- [ ] **Step 3: Implement.** The open repository's row still draws its branch and count from what is loaded; only its names come from the read.
- [ ] **Step 4: Run** `cargo test --offline --workspace`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(git): the closed-repository read lists top-level names`.

---

### Task 3: The Repositories list grouped by kind

**Files:** Modify `gui_app/src/sidebar.rs`, `gui_app/src/view/repositories.rs`, `gui_app/src/app.rs`, `gui_app/src/palette.rs`, `gui_app/src/context_menu.rs`.

**Interfaces — produces:**

```rust
// SidebarModel gains
pub kind_groups: Vec<KindGroup>,   // empty when grouping is off or a workspace is picked
pub(crate) struct KindGroup { pub kind: RepoKind, pub rows: std::ops::Range<usize>, pub folded: bool } // ranges into `repositories`, in kind order
Message::KindFoldToggled(RepoKind)
Message::GroupByKindToggled
Message::AskKind(String)                       // repository folder; opens the list
Message::KindChosen { repository: String, kind: Option<RepoKind> }
PalettePurpose::Kind                           // the repository is `PaletteState::kind_of`
ContextActionKind::AskKind { repository: String }   // label "Kind…", on a repository row's menu, after "Add to workspace…"
```

Under All, `repositories` is ordered by kind (the table's order), then within a kind by his order, or A–Z when sorted. A drag lands only on a row of the same kind; `ListDragOver` on a row of another kind records nothing. The sort control's choices gain "Group by kind" (ticked when on). The Kind list shows "Automatic (‹the classified kind›)" first, then the ten, the current one marked.

- [ ] **Step 1: Write the failing tests** (gui_app/src/sidebar.rs): `under_all_rows_are_grouped_by_kind_in_order`; `a_group_folds_and_its_fold_is_saved`; `the_filter_hides_empty_groups`; `a_drag_stays_in_its_group` (the dropped order of `recent_repositories` changes only among that kind's repositories); `grouping_off_gives_the_old_list`; `a_workspace_is_never_grouped`; `choosing_a_kind_moves_the_row_and_automatic_moves_it_back`; `every_kind_input_rebuilds_the_model` (a choice, a fold, the switch, a glance's names). context_menu: `a_repository_menu_offers_kind`.
- [ ] **Step 2: Run** them. Expected: FAIL to compile.
- [ ] **Step 3: Implement**; hash the new inputs in `fingerprint`. Group headers use `fold_toggle` with the kind's label in capitals and the group's count.
- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS.
- [ ] **Step 5: Render** (memory note `offscreen-render-check`; probe staged as in round one) at 1282×832, text size 12 and 18: grouped, one group folded, filtered, the Kind list, grouping off.
- [ ] **Step 6: Commit** `feat(gui): the repositories in groups by kind`.

---

### Task 4: Which repository it is, and the strip's model

**Files:** Modify `core_domain/src/working_set.rs`, `gui_app/src/sidebar.rs`, `gui_app/src/view/tabs.rs`, `gui_app/src/view/top_bar.rs`, `gui_app/src/app.rs` (`window_title` only).

**Interfaces — produces:**

```rust
// TabFacts gains
pub badge: String,                 // the tab's repository's two letters
// SidebarModel gains
pub strip: Strip,
pub repository_name: String,       // the open repository's folder name, for the branch row
pub(crate) enum Strip {
    /// Under All: every session, in order, as today.
    All,
    /// A workspace picked: its rows, then the open repository's sessions that are not rows.
    Set { rows: Vec<RowTab>, extras: Vec<usize> },
}
pub(crate) struct RowTab {
    pub folder: String, pub repository: String, pub name: String, pub badge: String,
    pub branch: String, pub colour: Option<Color>, pub session: Option<usize>,
    pub in_front: bool, pub missing: bool,
}
```

`WorkingSet::means_own_folder` returns true for every whole-repository row; `outlined` outlines a row only when its own folder is in front (drop the "whole repository of the open repository" fallback). `row.colour` is the worktree colour for a row of the open repository, `None` otherwise. Round one's tests that assert the old meanings change with them; name each in the report.

- [ ] **Step 1: Write the failing tests:** core_domain `a_whole_row_always_means_its_own_folder`, `only_a_row_whose_folder_is_in_front_is_outlined`. gui_app: `every_tab_carries_its_repositorys_badge`; `the_strip_follows_the_picked_workspace` (three rows from three repositories, in order, names and badges, the open repository's session index on its row, `None` on the others); `extras_are_the_open_repositorys_other_tabs`; `a_missing_row_is_a_missing_tab`; `an_extra_tab_in_front_outlines_no_row`; `the_windows_title_names_the_repository` (All on `SECOND`: `GitCthulhu | first › second`; a workspace on an unnamed own folder: `GitCthulhu | CIM Wolt | first`; a named own folder shows the name); `the_branch_row_names_the_repository`.
- [ ] **Step 2: Run** them. Expected: FAIL.
- [ ] **Step 3: Implement** the model and draw: a badge on every tab (24 px, `badge_letters`); under `Strip::Set` the row tabs, a 1 px `border` divider, then the extras muted with their `×`. A row tab has no `×`; a press on it sends `SetRowClicked { folder }`; it drags with `ListId::Set(id)`. A missing row tab is muted, reads "missing" and has no press. The branch row starts with `repository_name` in `text_secondary`. Tab menus: a row tab offers "Remove from ‹workspace›" (`RemoveFromSet`); an extra offers "Add to ‹workspace›" (`AddToSet`). The strip's `+` list leaves out the open repository's worktrees that are rows of the picked workspace (test `the_plus_list_leaves_out_rows`, added to Step 1).
- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib` and `cargo test --offline -p core_domain`. Expected: PASS.
- [ ] **Step 5: Render** at 1282×832 and 1000×600: All with badges; a workspace of three rows (one of another repository, one missing) plus an extra; a row tab's and an extra's menu; the branch row.
- [ ] **Step 6: Commit** `feat(gui): every tab names its repository; the strip follows the workspace`.

---

### Task 5: The warm switch

**Files:** Modify `gui_app/src/app.rs`.

**Interfaces — produces:**

```rust
WorktreeSession::quiet_on_show: bool    // in session.rs; the next load_on_show reload is quiet
GitApp::warm_check: Option<(String, u64)>   // (repository, session id) whose first quiet refresh decides the fallback
fn switch_to_parked(&mut self, path: String) -> Task<Message>
```

`OpenRepository(path)` for a repository in `parked` runs `switch_to_parked` instead of the opener: the current repository is parked as today; the window is rebuilt with `Self::new`, carrying exactly what `RepositoryOpened(Ok)` carries, with the repository's own tab's kept adapter as `repo` and no events; `take_back` then keeps every session's own adapter; `front_after_open` puts its tab in front; the front tab refreshes with `quiet_load`, and every other tab gets `load_on_show` with `quiet_on_show`. While `warm_check` names the front session, its refresh failing drops that repository from `parked` and runs `OpenRepository` again, which then runs the opener (its own failure is the open-failure screen, as today). Parked trimming skips the picked workspace's repositories. `forget_repository` drops a parked entry.

- [ ] **Step 1: Write the failing tests:** `a_warm_return_runs_no_opener` (an opener that counts calls: A → B → A calls it twice, not three times); `a_warm_return_keeps_the_draft_selection_and_connections` (`Arc::ptr_eq` on every session's adapter); `the_front_tab_refreshes_quietly_after_a_warm_return` (`quiet_load` true, `holding_label()` none); `other_tabs_reload_quietly_when_shown`; `a_gone_folder_falls_back_to_the_full_open` (the quiet refresh fails → the opener runs; that failing → `open_failure` set); `the_picked_workspaces_repositories_are_never_dropped` (nine repositories in a workspace, plus two others: the nine stay parked); `forgetting_drops_a_warm_repository`; `a_press_on_another_repositorys_row_tab_switches_with_that_tab_in_front` (warm and cold); `nothing_runs_for_a_parked_repository` (an auto-fetch tick fetches the open repository only).
- [ ] **Step 2: Run** them. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --offline --workspace`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(gui): coming back to a repository is a warm switch`.

---

### Task 6: An action that lands on a parked repository

**Files:** Modify `gui_app/src/app.rs`.

**Interfaces — produces:** `fn parked_session_mut_for(&mut self, key: &SessionKey) -> Option<(&str, &mut WorktreeSession)>` (repository key and session, searched in `parked`). Every finish that today drops a result when `session_mut_for` finds nothing tries it next.

On a parked session a finish keeps its result in the session's state as it would in front (the loaded state, the branch list, the draft cleared after a commit), sets `load_on_show` and `quiet_on_show`, runs no reload and no chained next step, and on failure sets `self.error` to `In {repository}: {error}`.

- [ ] **Step 1: Write the failing tests:** `an_action_left_running_lands_on_its_parked_tab` (start a commit on A's tab, open B, land the commit's finish: A's parked session holds the new state and is marked to reload; no `RefreshSession` for it is returned; B is untouched); `a_failure_on_a_parked_repository_names_it` (`self.error` is `In A: …`); `a_chain_stops_on_a_parked_repository` (a create-checkout-publish whose create lands parked starts no checkout).
- [ ] **Step 2: Run** them. Expected: FAIL.
- [ ] **Step 3: Implement**; list in the report every finish handler you routed through it.
- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(gui): a git action that lands on a parked repository keeps its result`.

---

### Task 7: The checks, and what is written down

**Files:** Modify `design/system/components/Sidebar/README.md`, `design/system/components/Tab/README.md`, `design/system/components/WorkspaceChips/README.md`, `design/system/layout.md`; `docs/analysis/2026-11-24-usability-triage.md`; the memory note `requested-items-status`.

- [ ] **Step 1:** `cargo test --offline --workspace` and `cargo clippy --offline --workspace --all-targets`. Expected: PASS, no new warnings in the files this work touched.
- [ ] **Step 2: `perf_harness`** before (`git archive` of the commit before Task 1, in the scratchpad) and after, in one process per build with the runs alternated, with a workspace of three repositories picked and grouping on.
- [ ] **Step 3: The full render pass** the spec's Checks section lists. Look at every shot.
- [ ] **Step 4: A fresh reviewer** reads the whole change against the spec (superpowers:requesting-code-review). One fix wave.
- [ ] **Step 5: Write it down:** the design-system pages, the triage row, the memory note.
- [ ] **Step 6: Commit** `docs: workspaces round two, built`.
- [ ] **Step 7: Ask grego** to try his CIM Wolt workspace by hand, back and forth between its three places.

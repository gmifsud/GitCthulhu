# Tab Strip Round Three Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **This file holds Rust generics** (`Option<String>`). Something on this machine strips angle-bracketed words from Markdown files on disk. Read this plan with `git show HEAD:docs/superpowers/plans/2026-12-17-tab-strip-round-three.md`, never from disk.

**Goal:** One-line tabs that show the branch, grouped by kind and (for Backend and Frontend) organisation, wrapped onto several rows under a pinned row, with option A deciding which tabs a workspace shows.

**Architecture:** Organisation detection and choices are `core_domain` rules beside the kinds. `sidebar::build` works out the strip as a pinned row plus groups of tabs; `view/tabs.rs` draws it with iced's `Row::wrap`. A session remembers whether he opened it by hand, which decides what a workspace shows.

**Tech Stack:** Rust, iced 0.13, the existing crates. No new crates.

**Spec:** `docs/superpowers/specs/2026-12-17-tab-strip-round-three-design.md` (approved by grego 2026-12-17). Read it first: "What grego sees" is the requirement and is not repeated here.

## Global Constraints

- `gui_app` depends on `core_domain` and iced only (ADR 0001). Every state change goes through `GitApp::update` (ADR 0002).
- `view` draws the model and scans nothing; every new input of `sidebar::build` is hashed in `fingerprint`, which destructures its inputs in full (ADR 0007).
- Organisations only for the kinds Backend and Frontend. Detection from the repository's own folder name only: a leading run of two to five capital letters (or digits after the first letter) followed by `-` or `.`. Names kept as typed, compared ignoring case, at most 12 characters.
- A tab never runs past the strip's edge: a long branch is cut with an ellipsis at 280 px.
- A tab is never drawn twice; the tab in front is always drawn.
- Exact copy, British English, sentence case: "Organisation…", "Which organisation is {name}?", "Automatic ({detected})", "None", "New: {typed}", "Kind…", "(detached)", "missing", "open" (the `+` list's mark), group labels `{KIND} · {ORG}` and `{KIND}` in capitals.
- Keep each file's own line endings (`core.autocrlf=true`; never `sed -i`). Commit straight to `main`, by path, only files you changed; never push, stash, reset or switch branch. Other sessions edit the same files: `git status` and re-read before each edit.
- Test first. The crate's tests pass before every commit (`cargo test --offline -p <crate>`, `--lib` for `gui_app`); `cargo test --offline --workspace` at Tasks 1 and 4.

## Review Focus

1. **The last shown tab closed in a workspace** while only hidden tabs remain: the tab now in front is drawn; nothing in the panes belongs to a tab that is not on screen (Task 2: `the_tab_in_front_is_always_drawn`).
2. **A pinned worktree that is also a workspace row and open as a tab:** one tab, in the pinned row, with its `×` (Task 2: `a_pinned_row_tab_is_drawn_once`).
3. **Twenty tabs at 1000×600, text size 18:** every tab on screen, rows wrapping, nothing past the edge (Task 3: render; `a_long_branch_is_cut`).
4. **An organisation typed with spaces, mixed case, or 30 characters:** trimmed, compared ignoring case, cut to 12; "isl" and "ISL" are one group (Task 1: `organisation_names_are_checked`).
5. **Tagging Backend QWK then changing its kind to Tools:** the organisation stops showing, is kept, and shows again if he sets it back to Backend (Task 1: `an_organisation_only_shows_for_backend_and_frontend`).

## Files

| File | Responsibility |
|---|---|
| `core_domain/src/kind.rs` | `detect_organisation`, `OrgChoice`, the organisation rules on `SidebarSettings` |
| `core_domain/src/sidebar.rs` | `orgs` field; `forget`/`tidy`; split folds |
| `gui_app/src/session.rs` | `WorktreeSession::opened_by_hand` |
| `gui_app/src/sidebar.rs` | `Strip` rebuilt: pinned row, groups, labels, option A; the sidebar's organisation split |
| `gui_app/src/view/tabs.rs` | One-line tabs, wrapped rows, pinned row, `+` list |
| `gui_app/src/app.rs` | Marking tabs opened by hand; the Organisation list; removing the sideways scroll |
| `gui_app/src/palette.rs`, `gui_app/src/context_menu.rs` | `PalettePurpose::Organisation`; "Kind…" and "Organisation…" on tabs |

---

### Task 1: Organisations in the domain and on disk

**Files:** Modify `core_domain/src/kind.rs`, `core_domain/src/sidebar.rs`, `gui_app/src/sidebar.rs` (`fingerprint` only); tests in `config_adapter/src/lib.rs`, `app/src/startup.rs`.

**Interfaces — produces:**

```rust
pub const MAX_ORG_NAME: usize = 12;
/// Only for Backend and Frontend repositories: the leading capitals of the folder's own name.
pub fn detect_organisation(repository: &str, kind: RepoKind) -> Option<String>;
pub struct OrgChoice { pub repository: String, pub org: Option<String> }  // org: None is a deliberate "None"
// SidebarSettings gains `pub orgs: Vec<OrgChoice>` (with the other lists of tables) and
// `pub folded_orgs: Vec<(RepoKind, Option<String>)>`-shaped folds for split groups (builder's shape; unknown kinds dropped on load).
pub fn chosen_org(&self, repository: &str) -> Option<&OrgChoice>;
pub fn choose_org(&mut self, repository: &str, choice: Option<Option<String>>) -> bool; // None = Automatic
pub fn org_of(&self, repository: &str, kind: RepoKind) -> Option<String>;   // None unless kind is Backend or Frontend
pub fn known_orgs(&self) -> Vec<String>;   // every organisation already chosen, sorted ignoring case, once each
```

- [ ] **Step 1: Write the failing tests** (`kind.rs`): `detection_reads_the_name_prefix` (`D:\Repos\ISL\ISL-Backend` and `…\ISL-Frontend` → `ISL`; `D:\Repos\Backend` → None; `D:\Repos\LLM\x-backend` → None; `D:\Repos\isl-backend` → None; `D:\Repos\3D-backend` → None; `D:\Repos\ISL\ISL.Azure.Infrastructure` with kind Infrastructure → None); `organisation_names_are_checked` (`"  qwk "` saved as `"qwk"`; `"isl"` and `"ISL"` one in `known_orgs`; 30 letters cut to 12); `an_organisation_only_shows_for_backend_and_frontend`; `a_choice_wins_none_is_kept_automatic_drops_it`; `forgetting_drops_the_organisation`. Config: `organisations_survive_save_and_load`, an old file loads as all automatic, an unknown kind in a fold is dropped. Startup: `merge_window_settings` carries them.
- [ ] **Step 2: Run** them. Expected: FAIL.
- [ ] **Step 3: Implement.** In `fingerprint` name the new fields `_` with "Task 2 hashes these".
- [ ] **Step 4: Run** `cargo test --offline --workspace`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(domain): an organisation for backend and frontend repositories`.

---

### Task 2: The strip's model, option A and the sidebar's split

**Files:** Modify `gui_app/src/session.rs`, `gui_app/src/sidebar.rs`, `gui_app/src/app.rs`.

**Interfaces — produces:**

```rust
WorktreeSession::opened_by_hand: bool
// SessionFacts gains `pub opened_by_hand: bool`, hashed in fingerprint.
pub(crate) struct Strip { pub pinned: Vec<StripTab>, pub groups: Vec<TabGroup>, pub labels: bool }
pub(crate) struct TabGroup { pub kind: RepoKind, pub org: Option<String>, pub label: String, pub tabs: Vec<StripTab> }
pub(crate) struct StripTab {
    pub folder: String, pub repository: String, pub badge: String,
    pub label: String,              // the branch, "(detached)", "(detached) abc1234" or "missing"
    pub tip: String,                // his row name if any, the folder's name, the path, the branch
    pub colour: Option<Color>, pub session: Option<usize>, pub in_front: bool, pub missing: bool,
    pub org_prefix: Option<String>, // pinned row only
    pub closable: bool, pub drag: ListId,
}
```

Marking: `Message::OpenWorktree` and the pin and row paths that put a tab in front for him mark the session `opened_by_hand`; `continue_tab_restore`, `take_back` and the own folder's tab made on open do not. Hidden in a workspace: a session of the open repository that is neither a workspace row nor `opened_by_hand`, unless it is in front. `StripTab::drag` is `ListId::Pinned`, `ListId::Set(id)` or `ListId::Worktrees`; a drop lands only within its group (as Task 3 of round two did for kind groups). Under `group_by_kind_off` the strip is one group without a label. The round-two `Strip` enum, `RowTab` and the reveal-front-tab logic (`reveal_front_tab`, `tab_strip_front`, `tab_strip_view`, `tab_strip_reveal`, `TabStripScrolled`) go.

The sidebar under All: a Backend or Frontend kind group whose repositories do not share one organisation (none counts as a value) splits into groups labelled `BACKEND · ISL`, `BACKEND · QWK`, `BACKEND` (none last); their folds are the split folds of Task 1.

- [ ] **Step 1: Write the failing tests** (`gui_app/src/sidebar.rs`): `a_tab_label_is_the_branch` (and `(detached) abc1234` for an open detached tab, `(detached)` for a closed repository's row, `missing`); `the_tip_names_the_row_folder_and_path`; `the_pinned_row` (pin order, org prefix `ISL`, a pin of another repository's press switches with that tab in front); `a_pinned_row_tab_is_drawn_once`; `a_pinned_tab_closes_its_tab_and_keeps_the_pin`; `groups_in_order_with_labels_only_above_one` (Backend·ISL, Backend·QWK, Backend, Frontend·QWK, Tools); `group_by_kind_off_gives_one_group`; `option_a_hides_what_the_app_opened` (own folder and restored tabs hidden in a workspace, shown under All); `a_tab_opened_by_hand_is_shown_in_every_workspace`; `the_tab_in_front_is_always_drawn`; `a_new_worktrees_tab_is_shown`; `a_drag_stays_in_its_group`; `the_sidebar_splits_backend_by_organisation_and_only_then`; `every_strip_input_rebuilds_the_model` (an organisation choice, a split fold, `opened_by_hand`).
- [ ] **Step 2: Run** them. Expected: FAIL to compile.
- [ ] **Step 3: Implement**; remove the round-two strip code listed above and its tests, naming each removed test in the report.
- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(gui): the strip's model: a pinned row, groups by kind and organisation, only what he opened`.

---

### Task 3: Drawing the strip, the menus and the Organisation list

**Files:** Modify `gui_app/src/view/tabs.rs`, `gui_app/src/view/repositories.rs` (split group headers), `gui_app/src/app.rs`, `gui_app/src/palette.rs`, `gui_app/src/context_menu.rs`.

**Interfaces — produces:** `PalettePurpose::Organisation` (the repository in `PaletteState::kind_of`, as round two's Kind list); `ContextActionKind::AskOrganisation { repository: String }`; `Message::AskOrganisation(String)`, `Message::OrganisationChosen { repository: String, choice: Option<Option<String>> }`; `pub(crate) const MAX_TAB: f32 = 280.0`.

- [ ] **Step 1: Write the failing tests:** `a_long_branch_is_cut` (`view/tabs.rs`: a tab's measured width ≤ `MAX_TAB` for a 120-character branch, and the label ends in `…`); context_menu: `every_tab_menu_offers_kind_and_organisation_for_backend_and_frontend` (Organisation absent for Tools); palette: `the_organisation_list` ("Automatic (ISL)" first when detected, known organisations, "None", "New: qwk" for a typed new one, the current one marked); app: `choosing_an_organisation_regroups_the_strip`; `the_plus_list_offers_hidden_tabs_marked_open` (picking one marks it by hand and brings it forward).
- [ ] **Step 2: Run** them. Expected: FAIL.
- [ ] **Step 3: Implement.** The strip is a column: the pinned row (a `★` glyph first), then one `row![label, tabs…].wrap()` per group; no scrollable. A tab is one line, 24 px badge, branch cut with `text_measure::ellipsize`, tip as the model gives it. Labels in `text_muted`, body − 2 (floor 10), semibold.
- [ ] **Step 4: Run** `cargo test --offline -p gui_app --lib`. Expected: PASS.
- [ ] **Step 5: Render** (memory note `offscreen-render-check`; probe staged as in round two) at 1282×832 and 1000×600, text size 12, 14 and 18: the QISL scene with two pins, Backend tagged QWK and ISL-Backend detected; twenty tabs wrapping; under All; the Organisation list; the `+` list with a hidden tab. Look at every shot.
- [ ] **Step 6: Commit** `feat(gui): one-line tabs in groups on wrapped rows; tag a tab's organisation`.

---

### Task 4: The checks, and what is written down

**Files:** Modify `design/system/components/Tab/README.md`, `design/system/components/Sidebar/README.md`, `design/system/layout.md`; `docs/analysis/2026-11-24-usability-triage.md`; the memory note `requested-items-status`.

- [ ] **Step 1:** `cargo test --offline --workspace` and `cargo clippy --offline --workspace --all-targets`. Expected: PASS, no new warning in a file this work touched.
- [ ] **Step 2: `perf_harness`** before (the commit before Task 1, from `git archive` in the scratchpad) and after, alternated, with the QISL scene and twenty tabs.
- [ ] **Step 3: The full render pass** the spec's Checks section lists. Look at every shot.
- [ ] **Step 4: A fresh reviewer** reads the whole change against the spec. One fix wave.
- [ ] **Step 5: Write it down:** the design-system pages, the triage row, the memory note, a rulings file beside this plan.
- [ ] **Step 6: Commit** `docs: the tab strip round three, built`.
- [ ] **Step 7: Ask grego** to try it on QISL, tagging Backend and Frontend as QWK.

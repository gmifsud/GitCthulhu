# Tab groups by repository Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Below the pinned row the strip holds one group per repository, labelled with the repository's name; a pinned tab carries its repository's name.

**Architecture:** `strip_of` in `gui_app/src/sidebar.rs` keys groups on the repository (matched with `same_repository_path`) instead of kind and organisation, which become the sort key. The label slot and the pinned prefix slot already exist; the prefix changes from the organisation to the repository's name, cut in the view.

**Tech Stack:** Rust, iced 0.13.

**Spec:** `docs/superpowers/specs/2026-12-18-tab-groups-by-repository-design.md` (read it from git: `git show HEAD:`).

## Global Constraints

- `gui_app` depends on `core_domain` and iced only (ADR 0001); every state change through `GitApp::update` (ADR 0002).
- `view` draws the model and scans nothing; every new input of `sidebar::build` is hashed in `fingerprint`, which destructures its inputs in full (ADR 0007).
- A tab is never drawn twice and never nowhere; a drag stays within its group; option A, the 280 px tab cap, wrapping and the 40 percent height cap stay as built.
- Group label: the name of the repository's own row (`WorkingSetItem` with `worktree: None`) in the picked workspace when it has one, else `folder_name(repository)`; as typed, never upper-cased; always drawn when there is a group.
- Group order: kind (fixed order), then organisation (by name ignoring case, none last), then label ignoring case. "Group by kind" off: first-seen order, still one group per repository.
- Pinned tab: the repository's `folder_name`, muted, before the badge, cut with an ellipsis to at most `0.4 × MAX_TAB`; it replaces the organisation prefix.
- British English. Commit straight to `main` by path; never `git add -A`, push, stash, reset or switch branch; files keep their line endings; never touch `%APPDATA%\git_cthulhu`.

## Review Focus

- Backend and ISL-Backend open in one workspace, both on `main`: two groups, two different labels; a reasonable person reads which is which without hovering.
- A worktree row kept under another root (its linked worktree opened as a repository of its own) joins its repository's group, not a group of its own.
- A long repository name (`QISL.Platform.Integration`) in the pinned row leaves the branch readable.
- A workspace whose only group is one repository still shows that repository's name.
- Renaming a worktree row does not rename its repository's group.

---

### Task 1: Groups by repository, and the name on pinned tabs

**Files:**
- Modify: `gui_app/src/sidebar.rs` (`TabGroup`, `Strip::labels`, `StripTab::org_prefix`, `strip_of`, `group_label`, tests)
- Modify: `gui_app/src/view/tabs.rs` (`tab_chrome`, `tab_label`, `tab_cell`, `strip_tab`)
- Modify: `gui_app/src/app.rs` only where a test or a menu reads `org_prefix` or a group's `kind`/`org`

**Interfaces:**
- Produces: `TabGroup { repository: String, kind: RepoKind, org: Option<String>, label: String, tabs: Vec<StripTab> }`; `Strip::labels` true whenever `groups` is not empty; `StripTab::repository_prefix: Option<String>` (renamed from `org_prefix`), set for pinned tabs only, to `folder_name(repository)`.
- Produces: `fn group_name(source: &ModelSource, repository: &str) -> String` in `sidebar.rs`.

- [ ] **Step 1: Write the failing tests** in `sidebar.rs`'s tests, using the existing workspace and session helpers:
  - `tabs_of_two_repositories_of_one_kind_are_two_groups`: Backend and ISL-Backend rows in a picked workspace, both on `main` → two groups; ISL-Backend has organisation ISL and Backend none, and none comes last, so the labels are `["ISL-Backend", "Backend"]`.
  - `a_renamed_repository_row_names_its_group`: the whole-repository row named `"Platform"` → label `"Platform"`; a worktree row named `"wip"` of another repository → that group's label is its folder name.
  - `one_group_is_labelled`: one repository → `strip.labels` is true and the label is its folder name.
  - `groups_follow_kind_then_organisation_then_name`: a Frontend, a Tools and two Backend repositories → Backend ones first (organisation by name, none last), then Frontend, then Tools.
  - `group_by_kind_off_still_splits_by_repository`: off → one group per repository, in workspace row order, labelled.
  - `a_worktree_under_another_root_joins_its_repository`: a row whose `repository` string differs from the open root but `same_repository_path` → same group.
  - `a_pinned_tab_carries_its_repository_name`: `repository_prefix == Some("ISL-Backend")` and no organisation shown.
  - Round three's tests that assert kind labels (`BACKEND · ISL`, `labels` false with one group, the pinned `QWK` prefix) change to the rules above; say which in the report.
- [ ] **Step 2: Run them to see them fail:** `cargo test --offline -p gui_app --lib sidebar` — the new tests fail on labels and grouping.
- [ ] **Step 3: Implement** in `strip_of`: group on `same_repository_path(group.repository, tab.repository)`; `label = group_name(source, repository)`; sort with `(kind, org.is_none(), org lowercase, label lowercase)` unless "Group by kind" is off; `labels = !groups.is_empty()`; pinned tabs get `repository_prefix = Some(folder_name(&pin.repository))`. `group_label` goes if unused. `group_name` reads the picked set's items; the set is already hashed in `fingerprint` (check; add if not).
- [ ] **Step 4: The view:** `tab_chrome`/`tab_label`/`tab_cell` take `repository_prefix` in place of `org_prefix`; draw the name without the `·`, muted, at the label size, cut with `text_measure::ellipsize` to at most `0.4 * MAX_TAB` before the badge; the branch is cut to what remains. Group labels drawn as now (no upper-casing in the view).
- [ ] **Step 5: Run** `cargo test --offline -p gui_app --lib` — all pass.
- [ ] **Step 6: Render** (off-screen probe, memory note `offscreen-render-check`): the QISL workspace with Backend and ISL-Backend both on `main`, with two pins (one of `QISL.Platform.Integration`), at 1282×832 text 14 and 1000×600 text 18; under All at 1282×832 text 14. Look at every shot: each group's name beside its first tab, pinned names cut and branches readable, no tab twice.
- [ ] **Step 7: Commit** `feat(gui): the strip groups tabs by repository and names each group; a pinned tab names its repository` by path.

### Task 2: Checks and what is written down

**Files:** `design/system/components/Tab/README.md`, `design/system/layout.md`, `docs/analysis/2026-11-24-usability-triage.md`, the memory note `requested-items-status`.

- [ ] **Step 1:** `cargo test --offline --workspace` and `cargo clippy --offline --workspace --all-targets`: pass, no new warning in a touched file.
- [ ] **Step 2:** `perf_harness` before (the commit before Task 1) and after, from `git archive` copies, alternated, with the QISL scene: level.
- [ ] **Step 3:** a fresh reviewer reads Task 1 against the spec; one fix wave.
- [ ] **Step 4:** the design pages and the triage row describe groups by repository; commit `docs: tab groups by repository, built` by path.

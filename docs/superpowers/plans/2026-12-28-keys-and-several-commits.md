# Keys in code areas, several commits, keyboard settings: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A key a code area uses reaches only that area; several commits can be selected in the history and show as one set of files and one net diff per file; Settings has a Keyboard section.

**Architecture:** The Diff pane reports the keys it uses as captured, so the global listener (which hears only ignored keys) no longer acts on them; one function says which keys a code area owns. Several commits are a list of marks beside the one selected commit, and the Outgoing window's comparison rules serve the main window too. Key overrides are a table in the settings file, read through one lookup.

**Tech stack:** Rust 1.97, iced 0.13, the user's git through `git_adapter`.

**Specs:** `docs/superpowers/specs/2026-12-28-keys-in-code-areas-and-keyboard-settings-design.md`, `docs/superpowers/specs/2026-12-28-select-several-commits-design.md`. Read both.

Type names below are written in words, not with angle brackets: something outside git strips bracketed text from files under `docs/`.

## Global constraints

- Commit to `main`, by path. Never push. Never stage `.idea/`, `.vscode/`, `.handbook-data/`, `docs/2026-12-20-handover.md`.
- Source files are CRLF. Keep each file's endings. `sed -i` in Git Bash turns a file to LF: do not use it on sources.
- Test first. Before a task is called done: `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo test --workspace --locked`, one after the other.
- ADR 0001: `gui_app` does not name the git adapter; new reads go through a port in `core_domain`. ADR 0002: state changes in `update`. ADR 0007: no message per pointer move, no scan of the history per frame.
- Nothing is dropped in silence: a clash, an unselected commit inside a diff, a selected commit left out, an unknown key name are all shown or kept.
- British English in prose and identifiers. Comments explain why, briefly; G is new to Rust.
- `app.rs` is edited by one hand at a time (tasks 1, 4 and 6). Tasks 2, 3 and 5 do not touch it.

## Review focus

1. Ctrl+C with the caret in the diff while text is also selected in the commit details panel, or while the terminal is busy: only the diff's text is copied, nothing is interrupted. Test in task 1.
2. Shift+click when the anchor commit is no longer drawn (filtered out, or gone after a refresh): the clicked commit becomes the only one and the new anchor. Test in task 2.
3. A selection whose span holds more than 1000 commits: files and diffs are still right; the notice says the unselected commits could not all be listed. Test in task 3.
4. A settings file with `[keys]` holding a name this build does not know, or text that is not a chord: the entry is kept on save, the action keeps its default, and the row says the text was not understood. Test in task 5.
5. Two actions given the same keys by hand in the file: the first in catalogue order wins, and both rows show the clash. Test in task 5.

---

### Task 1: a key the Diff pane uses goes only to it

**Files:** modify `gui_app/src/view/diff_overlay.rs`, `gui_app/src/app.rs` (tests, and only what the tests force).

**Produces:** `pub(crate) fn code_area_owns(key: &Key, modifiers: Modifiers) -> bool` in `diff_overlay.rs`: true for arrows, Home, End, Page Up, Page Down (any Shift, any Ctrl), Ctrl+A, Ctrl+C, Ctrl+F, F3 (any Shift), Ctrl with `+`, `=` or `-`. `DiffOverlay::key` and `zoom_key` must agree with it: a test walks the list and asserts both.

- [ ] Test `a_key_the_focused_diff_uses_is_captured`: build the overlay as the existing key tests do, with `focused: true`; call `update` with `KeyPressed` Shift+ArrowUp; assert the status is `Captured` and the message is `DiffKey(Move(Up, true))`. With `focused: false`: `Ignored`, no message. With Ctrl+P focused: `Ignored`, no message.
- [ ] Run it; it fails on `Ignored`.
- [ ] In the `KeyPressed` arm return `Captured` exactly when a message is produced.
- [ ] Test in `app.rs`, `ctrl_c_in_the_diff_copies_only_the_diff`: the captured-key listener calls `typing_shortcut`, which turns Ctrl+C into `CtrlCPressed`. With `diff_focus` set, `CtrlCPressed` must do nothing (the pane's own `DiffKey::Copy` has the clipboard). Assert no terminal interrupt and that the details panel's selection is not copied. Make it pass.
- [ ] Test `code_area_owns_agrees_with_the_pane`.
- [ ] Render the real window off-screen (harness: `offscreen-render-check.md` in the project memory folder): caret in the Diff pane, Shift+Up three times; the selected commit and file are unchanged and the selection grew. Say what was not checked.
- [ ] Commit: `fix(diff): a key the Diff pane uses no longer also walks the lists`.

### Task 2: the rules of selecting several commits (pure)

**Files:** create `gui_app/src/commit_marks.rs`; add `mod commit_marks;` in `gui_app/src/lib.rs`; add to `gui_app/src/history_index.rs` a function `ids_between(index, a: &str, b: &str)` returning the ids of the rows from `a` to `b` inclusive as drawn, in drawn order, or `None` when either is not drawn.

**Produces:**
- `pub(crate) struct CommitMarks { pub marked: Vec of String, pub anchor: Option of String }` (derive `Debug, Clone, Default, PartialEq, Eq`). `marked` is empty or holds two or more ids; one commit alone is the plain selection.
- `pub(crate) enum Pick { Plain, Toggle, Range }`.
- `pub(crate) fn pick(marks: &CommitMarks, primary: Option of &str, clicked: &str, how: Pick, between: a closure from (&str, &str) to Option of Vec of String) -> (CommitMarks, Option of String)`: the new marks and the new primary. `None` primary only when a Toggle removed the last commit.
- `pub(crate) fn retain(marks: &mut CommitMarks, exists: a closure from &str to bool)`.
- `pub(crate) fn is_marked(marks: &CommitMarks, primary: Option of &str, id: &str) -> bool`.

Tests, each by name: `a_plain_pick_selects_one_and_sets_the_anchor`; `ctrl_adds_then_removes` (removing the primary makes the most recently added remaining one primary); `shift_takes_the_rows_between_as_drawn`; `shift_twice_from_one_anchor_replaces_the_range` (anchor a, Shift to d, Shift to b gives a..b); `shift_with_no_drawn_anchor_is_a_plain_pick`; `a_refresh_drops_what_is_gone_and_collapses_to_one`.

- [ ] Tests, fail, implement, pass, commit `feat(history): the rules of selecting several commits`.

### Task 3: files and comparisons for a selection

**Files:** modify `core_domain/src/outgoing_compare.rs` only if a name needs widening (the functions already take a slice of `OutgoingCommit` and a slice of selected ids: use them as they are); modify `core_domain/src/ports.rs`, `git_adapter/src/lib.rs` (and its tests), `test_support/`.

**Produces:**
- Port method on the repository reads trait, with a default that returns an empty span: `fn commit_span(&self, selected: &[String]) -> Result of CommitSpan, DomainError`.
- `pub struct CommitSpan { pub commits: Vec of OutgoingCommit, pub complete: bool }`: the selected commits and every commit between them, newest first, each with its files against its first parent, renames detected; `complete` is false when the span was cut at `SPAN_LIMIT = 1000`. The selected commits are always in it.
- Git: one call, `git log --topo-order --name-status -M --first-parent-diff`-equivalent for merges (use `--diff-merges=first-parent`), the selected ids as tips, `--not` the parents of the selected commit that is oldest in the list, at most 1000; when cut, a second `--no-walk` call reads any selected commit that is missing. Same output parsing as the Outgoing window's read: share it, do not copy it.
- The files and the two sides then come from `outgoing_files(&span.commits, selected)` and `outgoing_comparison(&span.commits, selected, path)`. The text of a comparison is read by the same port method the Outgoing window uses for an `OutgoingComparison`.

Tests in `git_adapter` on a temp repository (and one read on `D:\Repos\Backend`, read only, to catch the unowned-folder trap): neighbours; a gap whose middle commit touches the same file (`unselected_included` names it); a rename inside; a merge selected alone (files against first parent); a selected commit on the merged-in line (`selected_left_out`); a span of 1001 with `complete == false` and both selected commits present.

- [ ] Tests, fail, implement, pass, commit `feat(history): files and comparisons for several commits`.

### Task 4: several commits in the window

**Files:** modify `gui_app/src/session.rs` (field `commit_marks: CommitMarks`, kept per tab, cleared when the selection becomes anything but a commit), `gui_app/src/app.rs`, `gui_app/src/view/history.rs`, `gui_app/src/jobs.rs`, `gui_app/src/view/patch.rs`, the commit details view, `gui_app/src/context_menu.rs`, `gui_app/src/selection.rs`.

**Consumes:** tasks 2 and 3.

- [ ] A press on a history row sends `Message::CommitPressed(id)`; `update` reads `self.modifiers` (Ctrl is `command()`), calls `pick`, stores the marks and selects the primary. `walk_graph` takes `shift`: Shift+Up/Down is `Pick::Range` to the next row from the primary. Escape with marks collapses to the primary before it does anything else. App tests: `ctrl_click_marks_two`, `shift_down_twice_marks_three`, `escape_keeps_the_last_clicked`, `a_plain_arrow_collapses`.
- [ ] `history.rs`: a marked row has the selected wash; the primary keeps today's stronger edge. Built for visible rows only.
- [ ] With marks: a job reads `commit_span`, off the UI thread, keyed by the sorted ids so a stale answer is dropped. The tree shows `outgoing_files`; its header reads "N files in M commits". The Diff pane shows each file's comparison. Without marks nothing changes.
- [ ] Above a file's diff, when not empty: "Includes N commits you did not select: " and the short ids, each a button that adds it to the marks; "Not shown: N selected commits on another line: " and the short ids. When `complete` is false: "The selection spans more than 1000 commits; unselected commits inside it are not all listed."
- [ ] Details panel with marks: "M commits", first and last date, authors, and the list (short id, subject), selectable text as the panel has today.
- [ ] Right click with marks: "Copy ids", "Copy subjects"; one-commit actions greyed with the reason "Select one commit". The Diff window keeps following the primary.
- [ ] Render off-screen: Ctrl+click two commits apart with a commit between that touches the same file; the notice names it. Say what was not checked.
- [ ] Commit `feat(history): select several commits; the tree and the Diff pane show them as one`.

### Task 5: chords and the keys table

**Files:** modify `gui_app/src/actions.rs`, `core_domain/src/model.rs` (`AppSettings`), `config_adapter/src/lib.rs`.

**Produces:**
- `Chord` gains `alt: bool`. `ChordKey` gains `F(u8)` for 1 to 12 (the existing `F5` becomes `F(5)`), `Delete`, `Insert`, `Tab`, `Space`.
- `Chord::parse(text: &str) -> Option of Chord` and `Chord::label`, each the other's inverse: "Ctrl+Shift+S", "Alt+F7", "F5". Case and spaces around `+` are ignored on reading.
- `ActionId::name(self) -> &'static str` (snake case, `stage_marked`) and `ActionId::from_name(&str) -> Option of ActionId`. A test asserts every action has a unique name and round-trips.
- `AppSettings.keys: BTreeMap of String to String`, saved as the `[keys]` table, holding only overrides; `""` means none. Entries are carried through load and save untouched, known or not.
- `pub(crate) struct KeyMap` built by `KeyMap::new(keys: &BTreeMap of String to String)`, with `chord_of(&self, id: ActionId) -> Option of Chord`, `action_for(&self, key: &Key, modifiers: Modifiers) -> Option of ActionId` (first in catalogue order wins), `clashes(&self) -> Vec of (ActionId, ActionId)`, `not_understood(&self) -> Vec of (String, String)`.
- `pub(crate) enum Refusal { CodeAreaKey, TypingKey }` and `pub(crate) fn refusal(chord: &Chord) -> Option of Refusal`: `CodeAreaKey` when `code_area_owns` (task 1) is true for it; `TypingKey` for a letter, digit, Space, Tab or Enter with neither Ctrl nor Alt.
- The free function `action_for(key, modifiers)` stays, answering from the defaults, until task 6 switches its callers.

Tests: parse and label round trip for every default chord and for "Alt+F7"; `the_keys_table_round_trips_and_keeps_unknown_names`; `an_empty_entry_unbinds`; `text_that_is_no_chord_keeps_the_default_and_is_reported`; `the_first_action_wins_a_clash_and_both_are_reported`; `arrows_and_ctrl_c_are_refused`; `todays_keys_still_resolve` keeps passing.

- [ ] Tests, fail, implement, pass, commit `feat(keys): chords with Alt and function keys; a keys table in the settings file`.

### Task 6: Keyboard in Settings

**Files:** modify `gui_app/src/settings_panel.rs`, `gui_app/src/view/settings.rs`, `gui_app/src/app.rs`, the shortcuts sheet and `gui_app/src/palette.rs` where they print a chord.

**Consumes:** task 5.

- [ ] `GitApp` holds a `KeyMap`, rebuilt when settings change; `shortcut_message` and `typing_shortcut` cannot reach `self`, so they send `Message::KeyPressed { key, modifiers, typing: bool }` for anything that is not Escape or an arrow, and `update` resolves it through the map. The sheet, the palette and tips print `chord_of`.
- [ ] Section "Keyboard": a filter box; rows by category: label, keys or "none", "Clear", and "Reset" on a changed row; "Reset all" on top.
- [ ] A click on a row's keys starts capture: the row reads "Press keys… Esc cancels"; while capturing, a subscription takes every key press whatever its status and no shortcut runs. A bare modifier is ignored. Escape cancels.
- [ ] A refused chord leaves the row unchanged and says why: "Arrows, Home, End, Page Up, Page Down, Ctrl+A, Ctrl+C, Ctrl+F and F3 belong to code and text" or "A plain key would be typed, not run". A chord another action has shows "Used by: (label)" with "Replace" and "Cancel"; Replace writes `""` for the other and its row shows "none".
- [ ] Below the list, read only, two groups: "In code and text" (the fixed keys) and "Diff window and Outgoing window" (F7, F8, F4, Alt+S, Alt+D, Ctrl+F, F3).
- [ ] Rows for entries of `not_understood`: the name, the text, "not understood", and "Remove".
- [ ] App tests: `capturing_a_free_chord_sets_it`, `a_clash_asks_and_replace_unbinds_the_other`, `a_code_area_key_is_refused`, `reset_all_empties_the_table_but_keeps_unknown_names`, `a_rebound_key_runs_its_action_and_the_old_key_does_not`.
- [ ] Render off-screen: the section, a capture, a clash. Say what was not checked.
- [ ] Commit `feat(settings): Keyboard, to see and change the keys`. Update both rows of the status table.

## Who builds what

Task 1 first, alone. Then tasks 2, 3 and 5 by three subagents at once: they share no file (2 is `gui_app/src/commit_marks.rs` and `history_index.rs`; 3 is `core_domain/src/ports.rs`, `git_adapter`, `test_support`; 5 is `actions.rs`, `core_domain/src/model.rs`, `config_adapter`). Each runs only its own crate's tests while the others work, and the full clippy and tests run once all three are in. Then 4, then 6, by the main session, each reviewed by a fresh reviewer before the next.

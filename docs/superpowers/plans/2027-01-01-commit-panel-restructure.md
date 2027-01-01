# Commit panel restructure: implementation plan

**Goal:** In the right-hand panel of a commit, tag or stash: files on top, details pinned below and foldable, a
folder row that selects (chevron alone folds), and a double click that opens the Diff window on the folder.

**Architecture:** The folder narrowing lives in the session as a path plus the range of `patches` it covers, and
`pane_patches()` returns that sub-slice. Everything that draws or reads "what the pane shows" already goes through
`pane_patches()`, so the head, the stepping, the folds and the Diff window narrow without knowing about folders.
The panel's layout changes only in `view/files_nav.rs`.

**Tech stack:** Rust, iced 0.13. **Spec:** `docs/superpowers/specs/2027-01-01-commit-panel-restructure-design.md`.
Executed in this session, task by task, tests first.

## Global constraints

- CRLF source files. No new dependency. `view` stays O(visible): nothing scans the patches per frame (ADR 0007).
- Nothing is removed from the panel; folding only hides.
- Several commits selected: new order and chevron-only fold; a folder there cannot be selected.

## Review focus

1. Patches that are not in path order: a folder's files must still be one range (sort once on selection).
2. The patches are replaced or cleared while a folder is selected: the range must not point at other files.
3. A folder whose name is the start of another's (`src` and `src2`): only `src/…` counts.
4. Folds, colours and text selection kept by patch index must not carry over when the shown range changes.
5. A double click on a folder that is already selected must leave it selected.

## Tasks

### 1. Session: the selected folder

Files: `gui_app/src/session.rs`, `gui_app/src/commit_span.rs`.

- `pub(crate) struct DiffFolder { pub path: String, pub range: std::ops::Range<usize> }`
- `WorktreeSession.focused_diff_folder: Option<DiffFolder>`, cleared in `clear_selection`.
- `fn select_diff_folder(&mut self, folder: &str) -> bool`: finds the files under `folder/`; if they are not one
  range, sorts `patches` by path first; stores the folder; clears `focused_diff_path`; resets the per-diff state
  as `show_span_file` does and bumps `span_serial`. False when no file is under it.
- `fn clear_diff_folder(&mut self)`: same resets.
- `fn diff_folder(&self) -> Option<&DiffFolder>`: `None` unless the range's first and last paths are under it.
- `pane_patches()` returns the range when `diff_folder()` is some and one commit is selected.
- `diff_step` walks `pane_patches()`.

Tests: the five review lines above as session tests, plus stepping stays inside the folder.

### 2. App: messages

File: `gui_app/src/app.rs`.

- `Message::DiffFolderClicked(String)`: second press within `DOUBLE_CLICK` on the same folder selects it (if it is
  not) and opens the Diff window when it is off and found; otherwise a press toggles the selection.
- `FocusDiffPath(path)`: keeps the folder when `path` is under it, else clears it.
- `ClearDiffFocus`: with a file focused inside a folder, back to the folder; else clears the folder too.
- Escape (`close_topmost`) also answers a selected folder.
- `Message::ToggleCommitDetails`, saved as `AppSettings.details_folded` (`core_domain`, `config_adapter`).

Tests: toggle, double click keeps the selection and starts the window, Escape, a file outside the folder clears it,
the setting survives a round trip through the settings file.

### 3. Diff window

File: `gui_app/src/diff_window.rs`. `show_for` lists `pane_patches()`; `diff_source` falls back to the first of
`pane_patches()`. Test: with a folder selected the `Show` message lists only its files.

### 4. View

Files: `gui_app/src/view/files_nav.rs`, `gui_app/src/view/explorer.rs`, `gui_app/src/view/workspace.rs`.

- `explorer::tree_row_with(.., on_press: Option<Message>, ..)`; `tree_row` delegates to it.
- Folder rows: the chevron is a button (`ToggleRefFolder`) with a hover state; the row sends `DiffFolderClicked`
  for one commit and nothing for several.
- Panel: the tree in its own scroll on top; a "Details" header band (chevron, short id, summary on one line)
  that sends `ToggleCommitDetails`; the details in their own scroll, at most 40% of the panel's height.
- Diff head: `Diff · <folder>/ · N` while a folder is selected.

### 5. See it

Render the real window off-screen with pointer events: chevron folds and does not select; row selects and does
not fold; second press deselects; double click leaves it selected; details fold; folded state after a restart.

### 6. Folder menu (own commit)

Read what a file's right-click menu offers in the working tree and in a commit, then offer the same for a folder
where it applies. Design choices that come up go back to grego before building.

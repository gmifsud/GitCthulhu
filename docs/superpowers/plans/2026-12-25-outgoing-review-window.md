---
summary: "Outgoing commits review window — implementation plan"
status: in progress
type: note
language: en
---
# Outgoing commits review window: implementation plan

**Goal:** a second Cthulhu Resolve window that lists the commits a branch would push, the files of the selected commits
as one folder tree, and the selected file's comparison in the Diff window's code view, read-only.

**Architecture:** GitCthulhu (Rust) reads git and decides everything; the window (.NET, Avalonia) draws and asks. They
speak JSON lines over the window's stdin and stdout, as the Diff window does, with a protocol of its own (version 1).
The contract is one file, `core_domain/src/outgoing.rs`, already written and compiling: every part builds against it.

**Tech:** Rust 1.97 (iced 0.13, gix 0.91, serde), .NET 10 + Avalonia 12.1.4.

**Spec:** `docs/superpowers/specs/2026-12-25-outgoing-review-window-design.md`. This plan corrects it in five places,
all found by reading the code:

1. The Diff window's protocol is version 4, not 3. It is still left untouched.
2. `compare_file_as` and `diff_texts` cannot supply a comparison of two revisions with two paths. A new read does.
3. The list and its files come from one `git log --name-status` (porcelain, so `diff.renames` is honoured as in the
   rest of the app), not from `diff-tree` per commit.
4. A repository with no remote lists its commits as "on no remote"; it does not say "Nothing outgoing".
5. "Refreshes itself when the branch moves": there is no file watcher. The list is read again after every git action
   GitCthulhu finishes in that repository, when the window comes to the front, and on its Refresh button.

## Global constraints

- Root is `D:\Repos\GitCthulhu`. Never `C:\Repos`.
- Another agent works in this checkout on Git LFS (`core_domain/src/lfs.rs`, `git_adapter/src/lfs.rs`, and edits in
  `ports.rs`, `git_adapter/src/lib.rs`, `test_support/src/lib.rs`, `every_operation.rs`). Do not touch, revert or
  format its changes. **Do not run `git add`, `git commit`, `git stash`, `git checkout` or `git reset`.** The
  coordinator of this plan commits.
- Stay inside the files your part owns. If you need a change elsewhere, say so in your report.
- Match each file's existing line endings (most Rust files are CRLF; check before editing). New Rust and C# files: CRLF.
- Tests first. Git behaviour is tested on real temporary repositories.
- British English in prose and identifiers. No angle brackets in Markdown.
- The window changes nothing in the repository. Only GitCthulhu runs git (`gui_app` may not start a process).
- `gui_app` may not name an adapter (ADR 0001); state stays a reducer (ADR 0002); nothing blocks the UI thread;
  no message per pointer move (ADR 0007).
- Leave `DiffWindowTests.EnterInTheFindBoxIsNotSwallowed` alone.
- Lint and test your own crates only while you work (`-p`), as three builds share one `target` folder:
  `cargo clippy -p NAME --all-targets --locked -- -D warnings`, `cargo test -p NAME --locked`.

## Review focus

1. Commits picked with gaps: the note and the marked commits must name exactly the unselected commits inside the comparison.
2. A file renamed inside the range: one tree entry, under its newest name, compared against its oldest name.
3. A file added and then deleted inside the selection: it is not in the tree at all.
4. A late answer for an earlier selection or file must never replace what is on show.
5. A merge inside the range: its files are those against its first parent, and a selected commit on the merged-in line
   is reported as left out, not silently dropped.

---

## Part A: the git reads

**Owns:** `core_domain/src/outgoing_compare.rs` (new), `git_adapter/src/outgoing.rs` (new),
`git_adapter/src/tests/outgoing.rs` (new), `test_support/src/outgoing.rs` (new). One `mod` line each in
`core_domain/src/lib.rs`, `git_adapter/src/lib.rs`, `git_adapter/src/tests.rs`, `test_support/src/lib.rs`, and one
public constructor function in `git_adapter/src/lib.rs` beside the diff window's launchers.

**Produces**

In `core_domain/src/outgoing_compare.rs`, pure functions, exported from the crate:

```rust
/// The files of `selected` (ids), each once, sorted by path: what the tree shows.
pub fn outgoing_files(commits: &[OutgoingCommit], selected: &[String]) -> Vec<WindowFile>;
/// The two sides `selected` compares for the file now called `path`; `None` when no selected commit touches it.
pub fn outgoing_comparison(commits: &[OutgoingCommit], selected: &[String], path: &str) -> Option<OutgoingComparison>;
/// The rows of the window's list, with lanes from `build_dag`, and the widest row's lane count.
pub fn outgoing_rows(commits: &[OutgoingCommit]) -> (Vec<OutgoingRow>, u32);
```

Rules for `outgoing_comparison`, walking `commits` in list order (newest first):
- Follow the file's name downwards: start at `path`; at a selected or unselected commit that renamed it, carry on with
  `old_path`. "Touches" means the commit has an entry whose `path` is the name current at that point.
- `right` is the newest selected commit that touches it: `None` if that commit deleted it, else that commit and name.
- `left` is the first parent of the oldest selected commit that touches it, with the name before that commit: `None` if
  that commit added it or has no parent.
- `unselected_included`: commits that touch it, are not selected, lie between those two in the list, and are ancestors
  of `right`'s commit (reachability through `parent_ids` inside the list).
- `selected_left_out`: selected commits that touch it and are not ancestors of (or equal to) `right`'s commit.
- `outgoing_files` gives each file under its newest name with: `Added` when `left` is `None`, `Deleted` when `right`
  is `None`, `Renamed` (with `old_path`) when the names differ, else `Modified`. Both `None`: the file is left out.

In `git_adapter/src/outgoing.rs`: `impl OutgoingReads` for the adapter's repository type, and
`pub fn outgoing_opener() -> impl OutgoingOpener` (re-exported from `lib.rs`).
- `outgoing(branch)`: the upstream by `for-each-ref --format=%(upstream:short)%00%(upstream:track)` for the branch
  (`HEAD`'s branch for `None`); `[gone]`, none or detached gives `NoRemote`. The range is `UPSTREAM..TIP` or
  `TIP --not --remotes`. One process: `git log --topo-order --max-count=1001 -z --name-status
  --diff-merges=first-parent --format=RECORD RANGE`, with a record like `file_history.rs`'s (`%H %P %an %at %s`).
  1001 rows means `cut`, and the last is dropped. An unborn `HEAD` is an empty list. A branch name is validated as
  `require_compare_revision` does before it reaches a command line.
- `outgoing_diff(left, right)`: read each side with the private `side()` helper (so an absent side is absent, not empty,
  and the 4 MiB and binary rules hold), and the hunks by the same `diff --no-index` path `compare_file_as` uses.

In `test_support/src/outgoing.rs`: `FakeOutgoingReads` and `FakeOutgoingOpener` with public result fields, in the style
of `FakeGitRepository`.

**Tests** (`git_adapter/src/tests/outgoing.rs`, real repositories; and unit tests beside the pure functions):
- `lists_what_the_upstream_lacks`, `no_upstream_lists_commits_on_no_remote`, `a_repository_without_remotes_lists_its_commits`,
  `a_gone_upstream_falls_back_to_no_remote`, `another_branch_is_listed_without_checking_it_out`,
  `an_unborn_head_has_nothing_outgoing`, `the_list_is_cut_at_the_limit` (use a small injected limit),
  `a_merge_lists_its_files_against_its_first_parent`, `a_root_commit_lists_its_files_as_added`,
  `a_rename_carries_its_old_path`, `names_with_spaces_and_accents_survive`.
- `one_commit_compares_against_its_parent`, `a_run_compares_end_to_end`, `gaps_name_the_unselected_commits_inside`,
  `a_rename_in_the_range_compares_old_name_to_new`, `added_then_deleted_is_not_a_file`,
  `a_selected_commit_on_a_merged_line_is_left_out_and_said`, `a_file_added_by_the_selection_has_no_left`.
- `diff_of_two_revisions_gives_texts_and_hunks`, `an_absent_side_is_absent_not_empty`, `crlf_and_non_utf8_text_keep_their_hunks`,
  `a_binary_file_is_binary`.
- `rows_put_a_merge_on_two_lanes` for `outgoing_rows`.

## Part B: the window's plumbing in Rust, and where it opens from

**Owns:** `git_adapter/src/outgoing_window.rs` (new), `git_adapter/examples/fake_outgoing_window.rs` (new),
`gui_app/src/outgoing_window.rs` (new), and the smallest edits needed in `git_adapter/src/diff_window.rs` (to share the
process code), `git_adapter/src/lib.rs` (one constructor), `gui_app/src/lib.rs`, `app/src/main.rs`, `gui_app/src/app.rs`,
`actions.rs`, `context_menu.rs`, `tracking.rs`, `view/top_bar.rs`, and `test_support/src/outgoing_window.rs` (new).

**Consumes:** everything in `core_domain/src/outgoing.rs`, and Part A's three pure functions by the signatures above.
Until Part A lands, write against the signatures; its fakes are `test_support::FakeOutgoingReads` and
`FakeOutgoingOpener`.

**Produces**
- `git_adapter`: `OutgoingWindowLauncher` implemented by starting `cthulhu-resolve outgoing-window`, hello within 10 s,
  version checked against `OUTGOING_WINDOW_PROTOCOL`. A resolver that exits before hello (an older copy) gives
  "Cthulhu Resolve is out of date: dotnet build resolver/src/Resolve.App -c Release".
- `gui_app/src/outgoing_window.rs`: the state (`Off`, `Starting`, `On { outbox, list, target, reads, outgoing, selected, .. }`),
  where `target` is the worktree path, the repository's name and the branch asked for. It keeps its own
  `Box<dyn OutgoingReads>` from the opener, so it survives a tab being parked or the repository being switched (carry
  the state across the `GitApp` rebuild at `app.rs` near 8432 and 8513).
- Messages and arms in `app.rs`: open for (worktree path, branch option); started; event from the window; list read;
  diff read. Reads run through `jobs::in_background`, stale answers dropped by `list` and `selection`.
  - `SelectCommits` is answered with `Files`, from `outgoing_files`, without a read.
  - `PickFile` is answered with `Show` or `Placeholder` after `outgoing_diff`. Revisions shown are short ids
    (`a1b2c3d`), `(none)` for an absent side. `note`: "Includes N commit(s) not selected" and/or "N selected commit(s)
    on another line are not in this comparison"; `marked` holds both sets.
  - `Refresh`, and every finished git action in that repository, read the list again; an identical list sends nothing.
  - `OpenFile` opens the working copy as the Diff window does; `can_open` is false with a reason when the worktree
    has no such file.
  - `Settings` are sent on start and whenever the Diff window's are (`tell_diff_window_settings`).
- Three ways in, all sending the same open message:
  - the ahead count beside Push becomes its own small button (header and dock share `top_bar::sync_group`), tip
    "Review outgoing commits", shown whenever the branch has commits ahead or no upstream;
  - `ActionId::ReviewOutgoing`, "Review outgoing commits", in Ctrl+P; it reads only, so it is not blocked while busy;
  - "Review outgoing commits" in the menus of a worktree (tabs included) and a local branch. For a branch not checked
    out it passes the branch name and does not switch.
- Opening while the window is on points it at the new target; the window process is reused.

**Tests:** adapter tests with `fake_outgoing_window` (hello, silent, wrong version, exits early); `gui_app` tests with
a `FakeOutgoingWindow` in the style of `diff_window_tests`: `opening_sends_the_list`, `selecting_sends_the_files`,
`picking_a_file_sends_its_comparison`, `a_late_answer_for_an_old_selection_is_dropped`, `gaps_are_said_in_the_note`,
`an_unchanged_list_is_not_sent_again`, `a_second_open_retargets_the_same_window`,
`the_window_survives_a_switch_of_repository`, `the_action_is_offered_while_git_is_busy`, and one per menu.

## Part C: the window in Cthulhu Resolve

**Owns:** everything under `resolver/`. Nothing outside it.

**Consumes:** the JSON of `ToOutgoing` and `FromOutgoing` in `core_domain/src/outgoing.rs` (serde: `"type"` tag,
snake_case names and fields, optional fields left out when empty). Read that file; it is the contract.

**Produces**
- `cthulhu-resolve outgoing-window` (`CommandLine.cs`, `Program.cs`): hello with protocol 1, then the window.
- `Resolve.Core/OutgoingWindow/Protocol.cs`: records and a parser for the messages, sharing `WindowFile`,
  `WindowHunk` and `FileStatus` with the Diff window. `DiffWindowLink` made generic over parser and name.
- `Shell/CodePane.cs`: the Diff window's code view (find bar, headers, `DiffView`, change marks, folds, font) taken out
  of the `DiffWindow` partials into one control that both windows host. The Diff window must behave exactly as before;
  its existing tests are the proof.
- `Shell/OutgoingWindow*.cs`: title line (repository, branch, basis, count, "list cut at 1000" when cut, Refresh);
  left top, a multi-select list of commits, each row a small drawn lane control (dot, lines from `lanes`, a hollow dot
  for a `marked` commit) plus short id and summary, author and date in the tip; left bottom, a `TreeView` of folders
  and files with status letters and a count on a folded folder; right, `CodePane` with a persistent note line above
  the code. All three splits drag, and are kept in `outgoing-window.json` beside `diff-window.json`.
- Behaviour: on `outgoing`, keep the selection of ids still present, or select all the first time, then send
  `select_commits`. On a selection change send `select_commits` with the next `selection`. On `files`, rebuild the tree,
  keep the picked file if still there, else pick the first, then send `pick_file`. Drop `files`, `show` and
  `placeholder` whose `list` or `selection` is not current, or whose `path` is not the picked one. An empty list shows
  "Nothing outgoing: BRANCH is level with UPSTREAM" (or "has no commits that are on no remote") in place of the panes.
  Send `refresh` when the window is activated, at most once a second.
- Keys: Ctrl+A and Ctrl+C go to whichever of list, tree or code has the focus; F7 and F8 as in the Diff window, F8
  walking files in tree order through folded folders; F4 sends `open_file`; Ctrl+F finds in the code.
- Theme, fonts and the icon as the Diff window; no system accent anywhere (copy `NothingTakesTheSystemAccent`).

**Tests** (headless, helpers moved to `tests/Resolve.App.Tests/Support/`): parser round trips for every message;
`EverythingIsSelectedOnTheFirstList`, `ASelectionSurvivesANewList`, `ChangingTheSelectionAsksForItsFiles`,
`TheTreeGroupsFilesByFolder`, `AFoldedFolderShowsItsCount`, `ThePickedFileSurvivesANewSelection`,
`ALateShowIsDropped`, `TheNoteStaysWhileTheFileIsOnShow`, `MarkedCommitsHaveAHollowDot`, `NoHunkGlyphsAreShown`,
`AnEmptyListSaysNothingOutgoing`, `CtrlAInTheListSelectsCommitsNotCode`, `F8WalksFilesThroughFoldedFolders`,
`PaneSizesAreKept`, `ActivationAsksForARefresh`. All existing resolver tests still pass.

## Joining (the coordinator)

1. Review each part's diff against this plan and the review focus.
2. `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`,
   `dotnet test resolver`, `dotnet build resolver/src/Resolve.App -c Release`.
3. Start the real window against a real repository on a hidden desktop, at two sizes, and look at the picture.
4. Update the status table and the handover's feature list; commit by path; ask before pushing.

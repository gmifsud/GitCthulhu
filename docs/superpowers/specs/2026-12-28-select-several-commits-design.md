# Select several commits in the history

Status: approved by G 2026-12-28 ("Recommended one combined diff per file"; on the Diff window following
only the last clicked commit for now: "Sure go with recommendation"). Rows are selected as drawn, as
proposed; G did not object. Nothing built yet.

G asked: "I need to be able to select multiple commit by holding shift select with mouse or arrow
keys or control and click to select specific commits. This should reflect the files involved in the
file tree and also in the diff panel."

I think this is for reviewing a piece of work that spans several commits as one change, without
leaving the main window.

## What happens today

One commit is selected at a time (`Selection::Commit`). Its files show in the tree and its change in
the Diff pane. The Outgoing window (2026-12-25) already lets several commits be selected and has
rules for what the files and the diff then are (`core_domain/src/outgoing_compare.rs`). The changes
list already has Shift and Ctrl selection for files.

## Selecting

- Click: that commit alone, as today.
- Ctrl+click: adds the commit, or takes it out.
- Shift+click: every row from the last plainly clicked commit to this one, **as the list draws
  them** (filters included). What is highlighted is what is selected.
- Shift+Up and Shift+Down: grow or shrink the same range by a row. Plain Up and Down: one commit.
- Escape: back to the one commit last clicked.
- The history's arrows work when no code area or box holds the caret (the keys design).
- Selected rows share one highlight; the last clicked one has the stronger edge.
- A refresh keeps the selection; a commit that no longer exists drops out of it. Each tab keeps its
  own.

## The file tree

Every file that any selected commit changed, once, under its newest name, with one status for the
whole selection (added, modified, deleted, renamed). A file the selection both added and deleted is
left out, as in the Outgoing window. The header says "N files in M commits".

## The diff: the question that matters

For each file: **from just before the oldest selected commit that changed it, to just after the
newest selected commit that changed it.** One diff per file, the net result.

- **Commits next to each other:** exactly their combined change.
- **Commits not next to each other:** if an unselected commit between them changed the same file, its
  change is inside that diff and cannot be taken out without inventing text. So a line above the
  diff says so and names it: "Includes 2 commits you did not select: 3f9a1c2, 77b0e41". Clicking a
  name selects it. Files that no unselected commit touched need no line.
- **A merge among them:** a merge counts by what it changed against its first parent, as when it is
  selected alone today. A selected commit on the other side of a merge from the newest one is not
  part of what the newest holds, so the line says "Not shown: 1 selected commit on another line,
  a41c0de" and never drops it in silence.

This is the Outgoing window's rule, used again, so both places agree.

## Details panel and actions

- Details: "M commits", their dates from first to last, authors, and the list of them (short id and
  subject), each selectable and copyable.
- Right click with several selected: "Copy ids" and "Copy subjects". Actions for one commit
  (cherry-pick, revert, reset, tag) are greyed with "Select one commit".

## Not in this round

- Acting on several commits at once (cherry-pick or revert a set, squash). Squash belongs to the
  interactive rebase design.
- The separate Diff window: it keeps following the last clicked commit. Teaching it several needs a
  protocol change on both programs; proposed as the next round.
- Selecting across tabs.

## Approaches considered

- **A. One net diff per file, with the two notices (chosen).** Reads like a review, reuses rules that
  are built and tested, and says plainly when it shows more or less than was selected.
- B. Each selected commit's own change to the file, one under the other. Never includes an unselected
  commit, but the same lines can appear several times and there is no result to read. Could be a
  later toggle beside A.
- C. Only allow commits next to each other. Simple, but it refuses what G asked for (Ctrl+click).

## How it is built

- The one selected commit stays what it is; a list of marked commits and an anchor are added beside
  it on the tab, the same shape the changes list uses for files (`marked_files`,
  `selection_anchor`). The many places that read the selected commit keep working.
- The rules of `outgoing_compare.rs` are made to serve both windows, not copied.
- The files of the selected commits are read in one git call, off the UI thread, and only for the
  selection. Speed stays a rule (ADR 0007): no scan of the history per frame.

## For G to decide

1. Is the net diff with notices (A) what you want for commits that are not next to each other?
2. Should Shift select rows as drawn (proposed), or only commits on the same line of history?
3. Is the Diff window following only the last clicked commit acceptable until the next round?

## Build order and tests

1. Pure rules first, with tests: range by rows, Ctrl toggle, Escape, what survives a refresh.
2. Files and comparison for a selection: neighbours, a gap, a rename inside, a merge, a commit on
   another line.
3. The window: highlight, tree, notices, details, menus. Checked in the real window off-screen.

Steps 1 and 2 are in `core_domain` and can be built by separate hands; step 3 is `app.rs` and the
views, by one.

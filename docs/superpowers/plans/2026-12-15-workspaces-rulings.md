---
status: pending
type: note
word_count: 1312
language: en
---
# Workspaces: rulings and deferred notes

Plan: `2026-12-15-workspaces.md`. Spec: `../specs/2026-12-15-workspaces-design.md`. Built 2026-12-15,
subagent-driven (grego's choice): a fresh implementer per task, a review after each, one whole-change review on the
strongest model with one fix wave and one scoped re-review. Commits `6fcf020`..`cc782e6` on `main`, not pushed.

Every decision taken on grego's behalf while the plan ran is below, in the order it was taken, each with what it costs
if it was wrong. Then every finding the reviews judged minor and left.

## For grego to decide or try

- **Where the arrow's list opens.** It opens at the pointer, so it covers the arrow, the + and part of "Recent" while
  open. Anchoring it under the arrow would be kinder.
- **Create in the New workspace dialog stays pressable** with a bad name; pressing it shows why and makes nothing.
  The reason disappears at the next keystroke even if the name is still wrong. A disabled Create with the reason shown
  while typing is the other reading of the spec.
- **Copy he has not seen:** the Rename dialog's hint "Left empty, the row goes back to its folder's name. Nothing on
  disk is renamed."; the button "Delete"; the tips "Workspaces" (the arrow) and "New workspace" (the +).
- **A dialog's backdrop is not dimmed in the off-screen renders**, the same as the Forget question from 2026-12-14.
  Both use the shared scrim, so the real window may differ.
- **At text size 18 the filter hint and the "WORKTREES" header are cut**, under All as well: not from this work.
- **The Add window's right-hand detail is cut mid-word**, without an ellipsis: the shared palette row, not this work.
- **Not tried by hand**, and not on his own three places (`D:\Repos\Integration` and the Eyesel CIM / Wolt worktrees
  of ISL-Backend and ISL-Frontend).

## Timings

`perf_harness`, release build. The whole window is 1.25 ms before and after with no workspace. The checks run saw
1.67 ms with twelve workspaces and one picked; the final review could not reproduce it (1.20–1.25 ms in one process,
500-run means; the first figure of a fresh process runs about 0.1 ms slow). Chip fitting runs at layout, not in
`view`. The one real cost found, the Add window's list being rebuilt every frame (0.75 ms at his scale), was fixed in
`cc782e6`: it is built once when the window opens.

## Rulings, in the order they were made

1. Ruling: work on `main`, no branch — grego's standing rule ("commit straight to main, never push", "switch no
   branch") — cost if wrong: nothing; it is his rule.
2. Ruling: implementers and task reviewers on `sonnet`, a single-file re-review on `haiku`, the final whole-change
   review on `opus` — CLAUDE.md says Sonnet by default; most tasks edit the 17k-line `gui_app/src/app.rs` — cost if
   wrong: more tokens than needed.
3. Ruling: other sessions edit this checkout; implementers commit by path only, never `git add -A`, stash, reset or
   switch; reviewers judge only the task's commits — cost if wrong: none seen.
4. Ruling: the plan file is stripped of angle-bracketed words on disk (it happened minutes after its first commit);
   every task brief was made from the copy in git — cost if wrong: none.
5. Ruling: scripts written during the run go in a fresh temporary folder, never `%TEMP%\fix.py`. A stray script
   left there on 2026-12-14 ran by mistake on 2026-12-15, pasted an old block of tests into `gui_app/src/sidebar.rs`,
   and was undone exactly (the file matched its commit again before anything was committed) — cost if wrong: none.
6. Ruling P1: Task 1 named the new settings fields `_` in `fingerprint` until Task 3 hashed them — the plan said so —
   cost if wrong: none.
7. Ruling P2: every app-level test lists each repository a test workspace names in `recent_repositories` first,
   because `tidy` drops rows of unlisted repositories when a window is made — the spec's own rule — cost if wrong:
   tests passing for the wrong reason.
8. Ruling P3: `chip_width` in `view/working_sets.rs`, capped at 180 px (`MAX_CHIP`) — the plan named the cap but no
   function — cost if wrong: a rename.
9. Ruling: a row click needs no `opening` guard of its own; `OpenRepository` and `SidebarWorktreeClicked` already
   refuse while a repository opens — cost if wrong: one guard line.
10. Ruling: picking a workspace notes "last in front" for the workspace being left before it switches — it records
    where he was — cost if wrong: none; "last in front" is drawn nowhere.
11. Ruling: the dialogs keep the app's shared scrim although the off-screen shot looks undimmed — consistent with
    the Forget question — cost if wrong: one shared look to adjust later.
12. Ruling: the Rename hint line and the "Delete" label stay, reported above — cost if wrong: a string.
13. Ruling: Task 8 was split: the checks by a subagent, then the whole-change review and its one fix wave, then these
    documents — the plan's order kept — cost if wrong: none.
14. Ruling: the checks' +0.42 ms went to the final review to explain rather than being fixed blind — the "before"
    scene could not hold workspaces — cost if wrong: a slower window with many workspaces. The review found no cost
    in `view`; see Timings.
15. Ruling: "Create waits until it is right" is met by refusing the submit and showing why, not by disabling the
    button — the spec's wording allows either — cost if wrong: one line.
16. Ruling: the final fix wave took the review's three Important findings plus five small ones (the Add window's list
    built once; a whole-name tip on chips, the arrow and the +; the name field focused again after a repository opens
    behind a dialog; the whole name as the sidebar header's tip; Move left and Move right disabled at the ends) — each
    cheap and met every day — cost if wrong: a slightly larger fix wave.

## Deferred minors

Judged minor by the reviews; the final review read every one and said to leave them.

- Task 1: `edit_set` on an unknown identifier reports a name fault before `Ok(false)` (unreachable: the dialog checks
  the set exists first); "ignoring case" uses `to_lowercase`, not a full Unicode case fold.
- Task 2: the stale-`last` check is written twice (`forget`, `tidy`); the save-and-load cases went into new tests
  rather than extending `the_sidebar_survives_save_and_load`; trailing-slash equality is relied on, not shown in a test
  of its own.
- Task 3: `FolderFacts.is_main` is read only by `foreign_pin`.
- Task 4: a missing row's tip is reused as the filter's text; × on the outlined row has no test (shots only).
- Task 5: a colour or icon change keeps a shown name fault; the edit test does not read the chip.
- Task 6: the picked chip's squeeze is inline and untested, and "All" plus the picked chip's minimum can still
  overflow a very narrow window; `chip_height` uses a literal 1.3; `header_fixed` is a hand-summed estimate with no
  test; no test for `dialog()` falling through; one assertion still holds by the clamp alone (harmless); one long
  import line.
- Task 7: no end-to-end test of a "Switch to workspace" row through the palette (both halves are tested); `r:` and
  `w:` in the Add window untested; `add_to_set` runs inside an `is_some_and`; `GitApp::places` builds a second model
  source with a stub; one weak save-count assertion.
- Final review: `note_last_in_front` runs after every message (cheap); Retry after a failed "Open another folder…"
  lists the folder under All but does not add it to the workspace.
- Fix wave: the focus after a repository opens and the header's tip are checked by reading and shots only; the
  whole-name tip may be up to 720 px wide on a narrow window; the header tip is not suppressed while the arrow's list
  is open (as other sidebar tips before it).

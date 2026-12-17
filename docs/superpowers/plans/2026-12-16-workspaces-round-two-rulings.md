---
status: pending
type: note
word_count: 1080
language: en
---
# Workspaces round two: rulings and deferred notes

Plan: `2026-12-16-workspaces-round-two.md`. Spec: `../specs/2026-12-16-workspaces-round-two-design.md`. Built
2026-12-16 and 2026-12-17, subagent-driven (grego's choice): a fresh implementer per task, a review after each (the
security-sensitive read and the warm switch on the strongest model), one whole-change review on the strongest model
with one fix wave and one scoped re-review. Commits `a469d01`..`92572ed` on `main`, not pushed.

Every decision taken on grego's behalf is below, in the order it was taken, with what it costs if it was wrong. Then
every finding the reviews judged minor and left.

## For grego to decide or try

- **A failed warm return keeps the tabs.** The spec's fallback said the kept tabs are dropped; that would lose
  half-written commit messages, which the spec's own anti-goal forbids, so they stay and the full open runs; if it
  also fails, its failure notice shows over the kept tabs (stale tabs of a gone repository stay visible).
- **A tab with a git action still running looks idle after a quick warm return** (older: the cold return did the
  same). A second action started on it is refused by git's own lock with a confusing message.
- **GitCthulhu sits under Other for a moment at launch**, until the first read of its names lands, then moves to
  Tools.
- **A parked failure while a worktree dialog is open** is held until the dialog closes, then shown as
  "In ‹repository›: …", replacing whatever error that dialog left.
- **At 1000×600 and text size 18** a workspace's extra tabs sit past the right edge; the strip now scrolls the tab in
  front into view.
- **`iced_runtime` is a test-only dependency of gui_app** (iced's own runtime, already in Cargo.lock), so a test can
  check that a handler started nothing.
- **Not tried by hand**, and not on his own CIM Wolt workspace.

## Timings

`perf_harness`, release builds from copies, alternated: the whole window 1.23–1.72 ms before (the first run of a
fresh process is slow), 1.19–1.35 ms after with the same scene, 1.27–1.37 ms after with a picked workspace of three
repositories, grouping on and fifteen listed repositories. Every other line level.

## Rulings, in the order they were made

1. Ruling: work on `main`, no branch — his standing rule — cost if wrong: nothing.
2. Ruling: implementers and task reviewers on `sonnet`, single-file re-reviews on `haiku`, the closed-repository read's
   review, the warm switch (build and reviews) and the final review on `opus` — cost if wrong: more tokens.
3. Ruling: other sessions edit this checkout; commits by path only; reviewers judge only their task's commits.
4. Ruling: the plan file is stripped on disk; every brief was made from the copy in git.
5. Ruling: scripts go in a fresh temporary folder, never `%TEMP%\fix.py`.
6. Ruling P1: a saved kind this version does not know loads as automatic and is never saved back; a deliberate
   "other" is kept — cost if wrong: a choice of Other lost on load.
7. Ruling P2: one function carries state across a repository switch, for the full open and the warm switch alike —
   cost if wrong: a larger diff.
8. Ruling: the name listing does not refuse a repository folder that is itself a link — the read already went
   through that folder, the path is his own, and a repository opened through a link must keep working — cost if
   wrong: a linked repository's top-level names read from where it points.
9. Ruling: the sort control opens a small menu (Manual, A–Z, Group by kind) built on the context-menu overlay.
10. Ruling: a drag over another kind's row drops nothing and never opens the repository (a deviation from the plan's
    "records nothing").
11. Ruling: another repository's row tab presses the set row's message, so it opens through the same path as a
    sidebar row; menus: an open repository's row tab = worktree menu + "Remove from ‹workspace›", another
    repository's row tab = the set row's menu, an extra tab = worktree menu + "Add to ‹workspace›".
12. Ruling: on a failed quiet refresh after a warm return the kept tabs stay and the full open runs (see above) — the
    spec's anti-goal outranks its fallback bullet — cost if wrong: a gone repository's stale tabs stay visible.
13. Ruling: a `RepositoryRememberer` port (in `app/`) writes the last repository on a warm return; the window's copy
    and `merge_window_settings` unchanged — cost if wrong: one more port.
14. Ruling: background reads that are not git actions may still be dropped for a parked tab; it reloads when shown.
15. Ruling: `iced_runtime` accepted as a gui_app dev-dependency — cost if wrong: one line to remove.
16. Ruling: the final fix wave took the three Important findings (one lock around every settings write; groups open
    under a filter; tests for the parked paths), both clippy warnings, and eight small fixes — cost if wrong: a
    larger fix wave.
17. Ruling: a busy tab looking idle after a quick warm return, and GitCthulhu's moment under Other at launch, are
    deferred and reported above — cost if wrong: a confusing git lock error.

## Deferred minors

- Kinds: `words` does not split between a digit and a letter (`ISL2Backend` is Other, as the spec's rule says);
  `choose_kind`'s early return wants a comment; `KindChoice`'s own serialiser would write an unknown kind as "other"
  (the settings path is guarded); an older build erases a kind it does not know.
- The read: past 200 entries, which names are kept depends on the file system's order.
- Groups: a drop shifts other kinds' saved positions (nothing visible); the header height is an estimate; a header
  press under a filter changes the saved fold with no visible change.
- Strip: an extra tab's menu entry is dropped silently if the target is not a worktree (unreachable);
  `repository_label` has no direct test; tab widths are estimates, so the front tab can be clipped slightly.
- Warm switch: any Changes-part error, line counts included, counts as a failed connection (costs a needless reopen
  with nothing lost); the cold half of the remember test depends on timing; the history's graph part still has no
  load generation (older).
- Parked landings: a held error keeps only the last of several and overwrites an error set in the same update; it
  is not carried across a repository open; `lost_stash_applying` stays set if the open tab is closed mid-apply
  (closing is disabled while loading); a repeated lookup in the hunk finish.

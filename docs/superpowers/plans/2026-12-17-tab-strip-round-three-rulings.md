# The tab strip, round three: rulings and deferred notes

Plan: `2026-12-17-tab-strip-round-three.md`. Spec: `../specs/2026-12-17-tab-strip-round-three-design.md`. Built
2026-12-17, subagent-driven (grego's choice): a fresh implementer per task, a review after each (Task 2, which rebuilds
the strip's model and option A, on the strongest model), closing checks, one whole-change review on the strongest model
with one fix wave and one scoped re-review. Commits `758188e`..`62b8a7d` on `main`, not pushed.

Every decision taken on grego's behalf is below, in the order it was taken, with what it costs if it was wrong. Then
every finding the reviews judged minor and left, then what is open for him.

## What was built

| Commit | What |
|---|---|
| `758188e` | `core_domain`: an organisation for Backend and Frontend repositories (detection from the folder's own name, his choice per repository, 12 characters, saved choices and split folds) |
| `f97889f` | The strip's model in `sidebar::build`: a pinned row, groups by kind and organisation, only what he opened (option A) |
| `476966c` | Fix round: only his own presses mark a tab by hand; a tab is always drawn somewhere |
| `ef4d1dc` | The view: one-line tabs in groups on wrapped rows; the `Kind…` and `Organisation…` menus and the Organisation list |
| `28442ae` | Fix round: the busy chip takes its place in the strip; a label stays with its first tab |
| `62b8a7d` | Final fix wave: detected organisations are offered, the busy chip keeps its room, a pin's prefix is in capitals, a tab with a job stays in a workspace, one clippy warning |
| `7c10748` | grego's call on (a) below: the strip is at most 40 percent of the window's height, scrolls up and down beyond it and snaps to the front tab when that changes; reviewed, approved |

(`a2bf7a6`, the IDE project files, is another session's commit between the last two.)

## What changed while building

- **Task 2 had to keep the view compiling** while it replaced round two's model (Ruling P1), so the first view of the
  new model was plain; Task 3 drew it as the spec says.
- **A closed row or pin with nothing read yet is labelled with its folder's name**, not left blank.
- **A new `ListClick::OpenRowTab`** keeps a sidebar workspace drag apart from the strip's group rule.
- **Two Important findings in Task 2's review:** "by hand" was marked from two paths that are the app's own (a failed
  warm check's reopen; a workspace pick's automatic open of its last row), and a session could be drawn nowhere when a
  pin's repository path differed from the open root. The by-hand bit now travels with the opening, a tab is attached
  by folder, and a real new-worktree path is tested.
- **The busy chip first floated over the first line** (Task 3's review): it hid a tab's `×`, a click on it fell
  through and could close a tab, and toggling it rebuilt the strip. It now sits in flow after `+`, in a slot of fixed
  width (240 px), empty when idle.
- **A group's label now stays on the line of its first tab.**
- **The final fix wave** took four minors (the Organisation list offers detected names; the busy chip's width is
  reserved; a pin's organisation prefix is in capitals; a tab with a job running stays shown in a workspace) and the
  one clippy warning. A busy tab counts only for a non-quiet load, since an automatic fetch is not his job.
- **An outside tool added YAML front matter to 70 Markdown files under `docs/`** at 05:52 on 2026-12-17 (in two files
  it replaced existing front matter, for example `status: approved` became `pending`). It is not ours and was
  uncommitted; it was left alone and reported (see the ruling below).

## Timings

`perf_harness`, release builds from two copies (before = `git archive` of `ee65c03`, after = `28442ae`), run as the
built test binary with `--ignored --nocapture --test-threads=1`, alternated before/after four times, nothing else
running, the median of four runs reported. The harness has no QISL scene, so the same text was added to both copies
(and to neither tree): 12 more sessions (20 tabs in all), two pins, a set `QISL` of six items picked, then
`rebuild_sidebar` timed twenty times. The before copy has no strip model, so that line times the sidebar model both
builds have.

| Line | Before | After |
|---|---|---|
| Whole window (history pane excluded) | 1.27 ms | 1.28 ms |
| Sidebar model, 51 worktrees and 8 tabs, built | 0.684 ms | 0.694 ms |
| QISL scene, 20 tabs, 2 pins, built | 0.866 ms | 0.943 ms |
| Nothing changed (sidebar model, QISL) | 0.012–0.022 ms | 0.012–0.018 ms |

The whole window and the sidebar model are level within noise. The QISL scene's rebuild is about 9 percent slower
(0.08 ms), far under a frame, and runs only when the model's inputs change (ADR 0007). Every other line was level. The
fix wave (`62b8a7d`) was not timed again: it adds one field to the hashed facts and one list merge that runs while the
Organisation list is open.

## Rulings, in the order they were made

1. Ruling: work on `main`, no branch (his standing rule) — cost if wrong: nothing.
2. Ruling: implementers and task reviewers on `sonnet` (Task 2, which rebuilds the strip's model and option A, on
   `opus`); re-reviews of small fixes on `haiku`; the final review on `opus` — cost if wrong: more tokens.
3. Ruling: commits by path only; reviewers judge only their task's commits; the files a task touches are checked clean
   first — cost if wrong: another session's edits land in our commit.
4. Ruling: the plan file is stripped of angle-bracketed words on disk; every brief was made from the copy in git, and
   its eleven generics counted — cost if wrong: a brief with a type missing its parameter.
5. Ruling: scripts go in a fresh `mktemp -d` folder; the probe is copied into the build's own workspace — cost if
   wrong: a stale script from an earlier run is run.
6. Ruling P1: Task 2 replaces the model and makes `view/tabs.rs` compile against it with the smallest change (drawing
   the new model plainly); Task 3 then draws it as the spec says — cost if wrong: a little throwaway view code.
7. Ruling P2: split folds are saved as a list of `{ kind, org }` (org absent for none), unknown kinds dropped on load
   like `folded_kinds` — cost if wrong: a rename.
8. Ruling: an outside tool added YAML front matter to 70 Markdown files under `docs/` (see above); not ours,
   uncommitted, left alone and reported to grego; every brief is made from git, and every doc commit of this run is
   checked by `git diff` so only our own change goes in — cost if wrong: none to the code; his docs stay changed on
   disk until he decides.
9. Ruling (Task 2): a closed row or pin with nothing read yet is labelled with its folder's name rather than a blank
   (the spec's anti-goal "a tab that shows nothing readable") — cost if wrong: a label that is not a branch until the
   read lands.
10. Ruling (Task 2 review): a workspace pick's automatic open is the app's, not by hand (the row is shown anyway,
    being a row) — cost if wrong: a tab he did not open stays hidden in other workspaces until he opens it.
11. Ruling (Task 2 review): the fix round also takes the minors on matching pinned tabs to menus by position (carry
    facts or assert lengths) and on testing the real new-worktree path (a created worktree has its tab marked) — cheap
    and on the same code — cost if wrong: a few lines to revert.
12. Ruling (Task 3 review): the fix round also keeps a group's label on the same line as its first tab (a minor) —
    cheap, same code — cost if wrong: a few lines to revert.
13. Ruling (Task 4): the final whole-change review (opus, `ee65c03`..`28442ae`) runs alongside the closing checks, both
    read-only; one fix wave takes both sets of findings — cost if wrong: a check failure the reviewer did not see goes
    into the same wave anyway.
14. Ruling (final review): the height cap stays out of the fix wave until grego answers (it bends his own "wrap,
    never scroll" request; asked twice) — cost if wrong: one more small change after he answers.
15. Ruling (final review): the fix wave takes minors 1 to 4 (detected organisations offered in the list, worked out in
    `update`; reserve the busy chip's width; upper-case the pinned prefix; keep a tab with a job running shown), all
    cheap and on code he will use first on QISL; the fifth minor goes in this file as a note — cost if wrong: a few
    lines to revert.
16. Ruling (closing checks): the clippy warning at `kind.rs:736` joins the fix wave — cost if wrong: none.
17. Ruling (fix-wave re-review): the detected-organisation merge sits in `palette_results`, which the palette's view
    also calls, so it re-runs each frame while the Organisation list is open; it stands. It is one lookup per recent
    repository, only while that list is open, beside `known_orgs()` which already ran there; it is not a per-row scan —
    cost if wrong: moving it into `update` later.

The dispatch notes of Task 2 (minimal view; "opened by hand" on the worktree session and not saved; the front tab
always drawn; a pinned worktree drawn once; the `+` list left to Task 3; a drag within its group as in round two) and of
Task 3 (a column of the pinned row and wrapped group rows, no scrollable; a tab at most 280 px by `ellipsize`, its tip
by `hover_tip_whole`; the Organisation list's rows with `New:` last; the `+` list offering hidden tabs marked `open`)
are the spec's own, kept here for the record.

## Deferred minors

- **Task 1:** organisation names are cleaned only in `choose_org` (a hand-edited 30-character, padded or empty name
  loads as it is: clean it in `tidy_orgs`); `IS-backend` and `I2C-backend` are not pinned by a test.
- **Task 2:** the restore's by-hand mark applies only to the active tab (intended); a hand open during a restore is
  dropped by the `worktree_opening` guard (older); a missing row's tip says `missing` in the branch line; two promises
  are untested (opened-by-hand survives parking; a sidebar workspace-row drag still crosses kinds).
- **Task 3:** the width test checks against the same measuring it uses (the shots are the independent evidence); the
  strip has no height cap (for grego, below); `place_of` per picker row is O(n²) while the picker is open;
  `repository_kind` rebuilds names on menu open.
- **Task 3:** `head = tab_line();` after `line.push(head)` are dead stores (possibly an unused-assignment warning);
  the label-plus-first-tab head row does not wrap inside itself (a very long label and a wide tab can exceed a narrow
  window); the idle `Space` adds one spacing gap at the last line's end.
- **Closing checks, for grego:** a cut branch loses its distinguishing tail at text size 18 (`feature/ES03-topic-numb…`
  on several tabs; the spec says cut at the end).
- **Fix wave:** the idle 240 px chip slot can add an empty last line when less than 240 px is free after `+`.
- **Final review, a note:** an older build that loads the settings file and saves it again drops the organisation
  choices (as an older build erases a kind it does not know, in round two). Noted, not fixed.

## Open for grego

- **(a) Decided: "Cap at 40%".** Built in `7c10748`: the strip stops at 40 percent of the window's height and
  scrolls up and down beyond it, snapping to the tab in front when that changes; below the cap it is as before. At
  1000×600 the commit column's Rebase button still touches the Terminal bar: that comes from the column's own minimum
  height, not the strip.
  Deferred minors from its review: the snap follows a change of front tab only, so the same tab moved by a reflow,
  a pin or the group toggle can leave the view; the check for a changed front tab clones a string on every update
  (cheap, not gated by the fingerprint); the position is estimated by tab count, not lines, so in a very low window
  the front tab can land a line out of view; the open tab picker can push the strip past 40 percent.
- **(b) A cut branch loses its tail at text size 18.** Several tabs read `feature/ES03-topic-numb…` and differ only by
  colour and the tip. Cut the middle of a branch instead of its end?
- **(c) Not tried by hand yet**, and not on his own QISL workspace. The off-screen render pass (24 shots at 1282×832
  and 1000×600, text size 12, 14 and 18: QISL, many tabs, All, the Organisation list) found no tab drawn twice,
  clipped or overlapping, and no sideways scroll. Tagging Backend and Frontend as QWK is his to do once each.

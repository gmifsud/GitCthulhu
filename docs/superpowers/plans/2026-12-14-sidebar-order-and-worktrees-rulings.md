---
summary: "Sidebar order and worktrees: rulings and deferred notes"
status: pending
type: note
word_count: 3930
language: en
---
# Sidebar order and worktrees: rulings and deferred notes

Plan: `2026-12-14-sidebar-order-and-worktrees.md`. Spec: `../specs/2026-12-13-sidebar-order-and-worktrees-design.md`.
Built 2026-12-14, subagent-driven (grego's choice): a fresh implementer per task, a task review after each, one
whole-change review at the end with one fix wave and one scoped re-review. Commits `f47c040`..`cf21bee` on `main`,
not pushed.

Every decision the controller took on grego's behalf while the plan ran is below, in the order it was taken, each
with what it costs if it was wrong. Then every finding the reviews judged minor and left. Nothing here is hidden
elsewhere: if something reads wrong, it is rework that can be seen and undone.

Pictures of the result, drawn off-screen from the real window: the whole window
(`../../analysis/img/2026-12-14-sidebar-built-window.png`), the sidebar at rest, unfolded, mid-drag and sorted A–Z
(`…-built-states.png`), and the menus with the Forget question (`…-built-menus.png`).

Timings on the `perf_harness` scene (1,100 branches, 5,000 commits, 16 worktrees), before the work and after it:
whole window 2.01 ms → 1.29 ms; Explorer pane 2.54 ms → 1.03 ms; history table cold 92.0 → 90–95 ms, rebuilt
5.10 → 4.6–5.0 ms, cached 0.97 → 0.92 ms. New: the sidebar's model is built in 0.81 ms on 51 worktrees and 8
tabs, and the check that skips the build when nothing changed costs 0.013 ms per message.

## For grego to decide or try

- **How wide the column should be: decided.** grego chose a column he can drag (2026-12-14), over names that wrap.
  Built 2026-12-15: a 5 px strip at the column's right edge, 200 to 480 px and at most two fifths of the window,
  a double click for the standard 236, remembered between launches. Rows stay one height. Two limits: the Explorer
  holds its width only between 16% and 36% of what is right of the column, as it did before, so on a very narrow or
  very wide window it gives way a little; and under 500 px of window the 200 px minimum wins. Rendered off-screen
  with real pointer events, not yet tried by hand. At text size 18 the "WORKTREES" header and the filter's
  placeholder are still cut at 236 px.
- **The feel of the drag.** Nothing follows the pointer: the carried row goes grey and an orange line shows where it
  will land. If it feels dead in the hand, the spec's approach 2 (follow the pointer while dragging) is the next
  step.
- **A repository row's second line** shows the parent folder when the branch cannot be read (ruling R20); the spec
  said "the folder path".
- **One Manual / A–Z choice for the worktrees of every repository** (ruling R21), not one per repository.
- **An inspected Explorer worktree row** now has the same fill as a hovered row; only the row of the tab in front
  has the orange outline.
- **The tab strip is about 6 px shorter** than before, so the workspace sits 6 px higher.
- **After a wheel scroll with the pointer at rest** the off-screen harness showed a tip naming another row; in the
  real window the right row lit but no tip showed at all (see the hand check below).
- **One listed repository on an unreachable share** delays every row's branch and count until it answers.
- **A drag from a tab or an Explorer row can be dropped on a sidebar row**, and the reverse: they are one order.
- **Not looked at:** history ref pills and working-copy rows in worktree colours on the history's selected-row fill
  (the contrast rule was applied to tabs, the sidebar and the Explorer).
- **A new lint warning left alone:** `ViewEvent` in `core_domain/src/state.rs` is now a large enum because
  `AppSettings` grew. Boxing it changes a type other crates and sessions use.
- **The design-system export** (`cargo run -p design_sync`) shows colour differences that are not from this work
  (`incoming`, `outgoing`, `lane-0` to `lane-5`, and seven tokens that exist only in the authored file). Only the
  purple was changed.

## Not run, not checked

- The `#[cfg(unix)]` test for a `HEAD` that is a named pipe: written, never run (the build machine is Windows).
- The window losing focus mid-drag: the handler is tested, the real window delivering the event is not.
- The grab and grabbing-hand cursors: not visible in off-screen renders.
- Not tried on `D:\Repos\Backend` (51 worktrees), nor on any of grego's own repositories.

## Checked by hand, 2026-12-14

With grego's leave, in the real window on four scratch repositories, his settings backed up and put back byte for
byte (12 files, SHA-256 compared; the line was read in the Terminal panel). Input only ever went to GitCthulhu's
own window; the window was moved to the right-hand monitor (150%) when Teams covered it. The full account is
`2026-12-14-sidebar-hand-check.md`. Sixteen of eighteen things worked, none failed: the rows and counts at start;
a drag by the name and a short drag that stays a click; switching repository by a click; opening worktrees from
Other; pin, unpin and a drag among pins; hide and show with the tab staying open; a drag in Open and a drag of a
tab, with every list following; a pin of another repository switching to it with its tab in front; the menus and
Move to top; Forget at once and Forget with its question (Cancel and Forget), the folders untouched on disk; A–Z
and the filter; folding; losing focus mid-drag (the drag ends, the release does nothing, twice); and a restart
keeping the order, pins, hidden marks, tabs, folds and sort.

Faults it found, most serious first, with what became of each (fixed 2026-12-14 in `bb357f2`, on grego's yes; reviewed
twice by a fresh reviewer, and rendered off-screen at text size 12, 14 and 18, but not tried again by hand):

1. On hover the eye was drawn over the end of a long name and branch. Fixed: it sits on a patch, on the branch line.
2. Folding the Worktrees section sent its header away, so a second click in the same place missed it. Fixed: the
   layout holds until the pointer leaves the header, then the repositories take the room their rows need. No empty
   band is left under a short list.
3. No grab hand on Windows. Fixed at rest and on a press: the pointing hand. While a row is carried Windows still
   shows the four-way arrow, the only drag cursor the windowing library gives there.
4. A repository row's tip appeared only over the name. Fixed: over both lines, with the branch in it.
5. The Forget question broke the path badly. Fixed: it breaks between folders, as the Remove worktree question does.
6. At 150% the landing line covered the branch text above. Fixed: it is drawn on the gap between rows.
7. Long names were cut with no ellipsis. They now end in "…"; the column's width is still grego's to choose.
8. Mixed slashes. Fixed wherever the window shows a path; the filters and Ctrl+P take either kind.

Also seen: after a wheel scroll the right row lit but no tip showed, not even after a 1 px move. The line of a
drag was at the new row within the first screenshot (0 to 100 ms) and gone 50 ms after the release; whether a
grey row and a line feel right in the hand is still grego's to say.

## Rulings, in the order they were made

1. Ruling: work on `main`, no branch — grego's standing rule in so many words ("commit straight to main, never push", "switch no branch"; memory note commit-directly-to-main) — nothing: it is his rule.
2. Ruling: implementers and task reviewers run on `sonnet`; `haiku` only for single-file mechanical fix rounds; the final whole-change review on `opus` — CLAUDE.md says Sonnet by default, and most tasks edit the 16.8k-line `gui_app/src/app.rs` — cost if wrong: more tokens than haiku would use.
3. Ruling: other sessions edit this checkout (resolver/, diff_window.rs, sometimes app.rs / model.rs). Implementers commit by path only, never `git add -A`, never stash/reset/switch; reviewers judge only the task's commits.
4. Ruling: the plan file was once rewritten on disk by something that strips angle-bracketed words (generics). Briefs are generated from the plan: before each `task-brief`, check `git diff --quiet -- the plan file`; if dirty, restore from git first (`git show HEAD:the plan file` to the brief source), never trust the working copy.
5. Ruling R1: in Task 3 a pin of a repository that is not open gets `foreign: true`, `missing: false`, `branch: ""`, `colour: None`, `is_default: false`; Task 8 fills branch / default / missing from the glance — Task 8's tests own that behaviour — cost if wrong: none, Task 8 rewrites those fields.
6. Ruling R2: Task 3's `no_view_builds_inks` is dropped as a test (there is no precedent for tests that grep the source); the rule stays a requirement and the reviewer checks it by `grep WorktreeInks::for_ gui_app/src/view` — cost if wrong: a later view could rebuild inks unnoticed; the final review greps again.
7. Ruling R3: Task 9's commit includes `design/system/tokens.json` when `design_sync` changes only the purple; any other drift it shows is reported, not committed — cost if wrong: tokens.json lags until Task 11.
8. Ruling R4: test helpers in `app.rs`'s test module (`catalogued_app`, `app_remembering`, `two_session_app`, `linked`, `FIRST`…) may be made `pub(crate)` for `sidebar.rs`'s tests, or the sidebar's app-level tests may live in a `#[cfg(test)] mod` that `app.rs`'s test module includes — whichever compiles cleanly; names of the tests stay as the plan gives them.
9. Ruling R5: the harness's scene has 16 worktrees (constant `WORKTREES`), not the 51 the plan says. Task 3 keeps the harness scene for the view figures (so before/after compare like with like) and times `rebuild_sidebar` on a 51-worktree catalogue as its own line — the plan's intent is "the Backend-sized case is measured" — cost if wrong: one more timing line.
10. Ruling R6 (carried in Task 2's dispatch): `move_worktree(_to)` are pure and ignore the sort (refusing a move while sorted A–Z is the window's job, Task 5); `tidy` merges duplicate arrangements into the first; `Arranged.ordered` = non-empty `order`; `forget` drops the arrangement and every pin of that repository — the plan's signatures left these open — cost if wrong: small edits in core_domain/src/sidebar.rs.
11. Ruling R7: the plan fixed `WorktreeRow`'s fields and so made this unfixable inside the brief; the spec's constraint wins. `WorktreeRow` gains `ahead: usize` and `behind: usize`, filled in `build` from the same data `tracking_for_worktree` reads, added to `fingerprint`; the Explorer row reads them and `tracking_for_worktree` goes — cost if wrong: two fields nobody else reads.
12. Ruling R8 (carried in Task 4's dispatch): the 50 MB `HEAD` case is proved through the recording `GlanceDisk` (no 50 MB file written); `ref:` to anything not under refs/heads/ is `Unknown`; an unreadable/empty `gitdir` entry is skipped; `glances` is keyed by repository_key, later answers replace earlier, and an answer arriving after a repository switch still applies; glances are not yet a model input (no `fingerprint` change in Task 4) — the plan left these open — cost if wrong: small edits in glance.rs / app.rs.
13. Ruling R9: Task 4's review runs on `opus` — the read is the security-sensitive part of the plan (a listed repository must not steer it) — cost if wrong: one dearer review.
14. Ruling R10: three Minor findings are ruled into fix round 1 because they belong to the same security rule or cost a few lines: (2) TOCTOU on the files read → open without following links, check the handle (std only; Unix keeps check-then-open if `libc` is not already a dependency); (3) overlapping reads → `glance_in_flight` + `glance_again`; (4) the `subdirs` doc comment and a module-doc line on reparse points/OneDrive — cost if wrong: a slightly larger fix round.
15. Ruling R11 (carried in Task 5's dispatch): a menu move (`ListMoved`) is blocked by the A–Z sort only, not by a typed filter (the filter rule guards drags landing out of sight; Task 10's `ListFacts` has only the two `*_manual` flags, which agrees); `can_drag` is decided at the press; a drop looks `over` up in its own list only (that is what stops cross-list drops and drops on vanished rows); `ListDrag` is not carried across a repository switch — the plan left these open — cost if wrong: small edits in `drop_list`.
16. Ruling R12 (carried in Task 6's dispatch): HoverRow's node is exactly its base's size and the hover layer is laid out inside it; hovered = cursor over the row's bounds and not `still`; events go to the hover layer first when hovered, and releases are forwarded so a pressed button can let go; overlays of both children are kept; the new icons carry `#[allow(dead_code)]` until Tasks 7–9 use them; a drawn-fill test only if gate.rs's headless renderer can observe a quad — the plan gave only the signatures — cost if wrong: edits in hover_row.rs before any view depends on it.
17. Ruling R13: fix in `on_event`: a hidden hover layer receives every event with `Cursor::Unavailable`, its status ignored; `ends_a_press` goes — the robust of the reviewer's two options — cost if wrong: a hidden layer's widget reacting to keyboard events (none planned there).
18. Ruling R14 (carried in Task 7's dispatch): the Repositories section still fills the column in Task 7 (height-sharing arrives with the Worktrees section in Task 8); `SidebarFold`/`SidebarFoldToggled` handle all six folds now; the landing line, grabbing hand and `on_enter` are drawn only when a drag is on AND `can_drag`; a new test `a_glance_arriving_redraws_the_repository_rows` proves the model's new inputs are in `fingerprint`; grip at ~40% with the reason as its tip when not draggable (sort's message wins over the filter's); welcome screen and palette lists untouched — the plan left these open — cost if wrong: view edits in repositories.rs.
19. Task 7: parked — hover layer holds a passive glyph and a Space — Ruling R15: the code stands. The "buttons and tooltips only" note was the controller's own overstatement of "nothing that takes keys or focus" (a hidden layer still hears keyboard events); the brighter grip and the empty space are inert and are what the dispatch asked for. reviewer-rules.md corrected. Cost if wrong: none seen; the final review sees both sides.
20. Ruling R16 (carried in Task 8's dispatch): `SidebarWorktreeClicked` for another repository is ignored while `opening`; otherwise it sets `front_after_open` and runs `OpenRepository`; the pending pair is consumed in `begin_tab_restore` (fresh open) or after `take_back` (parked), is dropped when that repository's list lacks the worktree, and is cleared when the open fails; a missing pin's click does nothing; group headers show counts as the Explorer's do; with no repository open only Pinned is drawn; Open/Other/Hidden rows compute their landing side against the repository's whole order; right-click menus wait for Task 10 — the plan left these open — cost if wrong: edits in app.rs handlers and the new view file.
21. Ruling R17: fix round 1 also (2) checks and corrects the four cases repository open/not × Worktrees folded/not (folded → header only; no repository → header and Pinned), with two shots if the welcome screen shows the column; (3) deletes the dead `GitApp::glance_of` — both sit in the files the fix touches — cost if wrong: a slightly larger round.
22. Ruling R18 (carried in Task 9's dispatch): tabs are horizontal, so `Landing::Before` is the target tab's left edge and `After` its right; the landing order for tabs and Explorer rows is the repository's whole order; when `can_drag(Worktrees)` is false a tab's press selects it directly; the existing right-click menu and the × on tabs stay as they are (Task 10 extends the menu); the `+` picker is untouched — the plan left these open — cost if wrong: view edits in tabs.rs / explorer.rs.
23. Ruling R19 (carried in Task 10's dispatch): the new kinds run existing messages (`MoveInList` → `ListMoved`; `PinWorktree`/`UnpinWorktree`/`HideWorktree`/`ShowWorktree` → the sidebar rules directly, saved, then `arrange_worktrees`); a worktree row's moves act on the list it was right-clicked in (`in_pinned_list`); the row's × and the menu's Forget both go through the same question; Escape and Cancel close it; the question is layered like the other confirms — the plan left these open — cost if wrong: edits in context_menu.rs / app.rs.
24. Ruling R20: the repository row's second line falls back to the PARENT folder when the branch cannot be read (the plan's `RepositoryRow.second_line`), though the spec says "the folder path" — it is what the row showed before this work, and the name line already gives the last part — cost if wrong: one line in `repository_rows`. For grego to confirm.
25. Ruling R21: one worktree sort (Manual / A–Z) for every repository, as `SidebarSettings::worktree_sort` has it — the spec says "the worktrees' sort", singular — cost if wrong: the sort moves into `WorktreeArrangement`.
26. Ruling R22: the final fix wave is F1–F7 in one dispatch, after the checks report is in, so its render faults join the same wave — one fix wave is the rule — cost if wrong: none.
27. Ruling R23: render faults (a) and (b) are not fixed in this change: iced 0.13 has no ellipsis, the column is a fixed 236 px, and text size 18 is the maximum; widening the column or wrapping names is grego's design call (he has complained of cut-off names before) — reported to him with the shots — cost if wrong: he waits one more round for readable long names. (c) is left for the hand check.
28. Ruling R24: F8 added to the fix wave: fix three of the four new clippy warnings; `ViewEvent`'s `large_enum_variant` is left and reported (boxing it changes a type other crates and sessions use).

## Deferred minors

Judged minor by the task reviews; the final review read every one and said to leave them, except the three it had fixed
(the comment in `glance.rs`, the Explorer's selected-row contrast, the misplaced doc comment).

- Task 1: minor (deferred): `a_parked_repository_whose_own_tab_was_closed_gets_it_back` asserts only `active < len`; add the linked tab still in front + its `load_on_show`.
- Task 1: minor (deferred): `a_parked_repository_comes_back_with_each_tab_on_its_own_adapter` never asserts `active` after the return.
- Task 1: minor (deferred): `repository_root_path` is `None` with no sessions even when `workspace_path` is set (old behaviour kept).
- Task 2: minor (deferred): sidebar.rs dedupe-by-key written twice (`without_repeats` and the pin dedupe in `tidy`).
- Task 2: minor (deferred): non-Windows branch of `a_folder_spelt_two_ways_is_one_worktree` differs only by trailing slash.
- Task 2: minor (deferred): `tidy` leaves emptied arrangements in the settings file.
- Task 2: minor (deferred): `forget_recent` discards `sidebar.forget`'s result (returns only "was listed").
- Task 2: minor (deferred): leftover setup in `sorting_by_name…` test; `SidebarSettings` import order in config_adapter.
- Task 3: minor (deferred): no test that an unloaded (empty) list leaves an own-repository pin not missing and prunes nothing; no test that `tidy` in `new` saves nothing; no test for an empty saved order.
- Task 3: minor (deferred): Explorer filter now matches the text "(detached)".
- Task 3: minor (deferred): `rebuild_sidebar` body could live beside `build` in sidebar.rs; `app.rs` test module widened to pub(crate).
- Task 3: minor (deferred): explorer.rs Local branch tree leaves still read `worktree_catalogue` per leaf for the worktree mark and colour (pre-existing; not a row the spec lists).
- Task 3: minor (deferred): `fingerprint` hashes every local branch of every session after each message (linear in branches; measure in Task 11's perf pass, narrow to catalogue branch names if it shows).
- Task 4: minor (deferred): two reads on every first-time open (RepositoryOpened starts one and WorktreesLoaded another; plan-mandated triggers; the in-flight guard now folds them).
- Task 4: minor (deferred): no RED run recorded for the gui_app glance tests.
- Task 4: minor (deferred): glance.rs comment "a link swapped in after a look cannot be followed" holds for the file only; a parent folder swapped after its check is still followed (race only). Narrow the wording.
- Task 4: minor (deferred): `only_one_sidebar_read_runs_at_a_time` proves "no extra read" by sleeping 100 ms.
- Task 5: minor (deferred → carry into Task 7): `drag.over` is recorded and the landing line drawn even when `can_drag` is false (e.g. a filter typed): the view must draw the line and the grabbing hand only when `can_drag`.
- Task 5: minor (deferred): `save_settings` and `worktree_opening` widened to pub(crate) for tests only.
- Task 5: minor (deferred): no test that a click does nothing while `opening`; `saves()` test helper sleeps 100 ms per call.
- Task 6: minor (deferred): `widget_state_survives_the_pointer_leaving` asserts only that typing still arrives, not the cursor/text; no RED recorded for the widget's first tests.
- Task 6: minor (deferred): the first event after a rebuild that turns `still` on can leave a tip for one frame.
- Task 7: minor (deferred): no test covers the view-level press rules (can_drag false → OpenRepository; open row / opening → nothing).
- Task 7: minor (deferred): `glance_of` keeps `#[allow(dead_code)]` until Task 8 uses it.
- Task 7: minor (deferred): a long branch name is clipped at the count without an ellipsis.
- Task 7: minor (deferred): the fix report shows only a one-line test summary, not cargo's output.
- Task 8: minor (deferred): the landing line on the top edge of the row in front merges with its accent outline (inset it 1 px or draw it outside the border).
- Task 8: minor (deferred): `STATUS_BAR` (24) and `SECTION_CHROME` (82) in repositories.rs `panel` are hard-coded stand-ins for real heights; at 1000×600 the half-column cap beats the 4-row floor.
- Task 8: minor (deferred): no test hides/pins the tab in front or the repository's own folder; no test of a carried `front_after_open` naming a different repository; per-row tip strings and message clones built every view; import order; no RED recorded.
- Task 9: minor (deferred, for the final review to triage against the spec's "every fill it is drawn on"): the Explorer's selected/inspected row is filled with `tokens.border` (#2D2D30), where blue and rose are 3.84:1, pink 4.0:1 and the new purple 4.33:1; the contrast test checks only bg_sidebar and bg_raised. Either add that fill to the test and fix (e.g. select with bg_raised), or narrow the test's name.
- Task 9: minor (deferred): the tab strip is ~6 px shorter than before (the report's "unchanged" was wrong); the workspace moves up 6 px.
- Task 9: minor (deferred): with the Explorer's filter typed, a drag begun elsewhere still draws landing lines on filtered Explorer rows; the Explorer worktree row duplicates `tree_row`'s indent/mark block; the Explorer's landing line covers ~4 px of the target row's branch text.
- Task 10: minor (deferred): `move_listed`'s doc comment now sits above `forget_repository` (app.rs); move it back.
- Task 10: minor (deferred): if the arrangement vanishes while `confirm_forget` is Some, `forget_prompt()` is None: no dialog is drawn but `modal_open` stays true until Escape. Clear `confirm_forget` when the prompt is None.
- Task 10: minor (deferred): the history WIP row and each tab call `repository_root()` (a String copy) in `view`, and history.rs does one `is_pinned` scan; use a copy-free accessor / the model.
- Task 10: minor (deferred): no RED recorded for the context_menu.rs tests.
- Fix wave: minor (deferred): F3 residual: `Sessions` is a newtype in the same module as `build`, so `source.sessions.0` still compiles there (guard by convention); move `Sessions`/`SessionFacts::of` into a nested private module to close it.
- Fix wave: minor (deferred): an inspected-only Explorer row now has the same fill as a hovered row (only the front row has the outline): for grego's eye.
- Fix wave: minor (deferred): the contrast test checks only the DeepFocus token set.

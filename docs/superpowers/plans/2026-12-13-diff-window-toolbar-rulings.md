---
summary: "Diff window toolbar, branch headers, Jump to Source: rulings and deferred notes"
status: pending
type: reference
word_count: 700
language: en
---
# Diff window toolbar, branch headers, Jump to Source: rulings and deferred notes

Built 2026-12-13 from `docs/superpowers/plans/2026-12-13-diff-window-toolbar.md` (spec `docs/superpowers/specs/2026-12-13-diff-window-toolbar-design.md`), commits `3107d70`..`8d11bcb` on main, interleaved with the Settings panel's. What the build's working ledger held: each decision made on grego's behalf while the plan ran, and each minor note left unfixed.

## Rulings (in the order made)

- Ruling: 1 — protocol 3 lands on the two sides in consecutive commits (Tasks 1, 2); between them the window refuses to start — cost: one unusable commit pair, nothing pushed.
- Ruling: the filter step names the filter branch only if it reaches the commit in the loaded history — the spec's anti-goal (never name a branch the code is not on) outranks the literal order in the plan — cost if wrong: some commits show no branch when the filter's tip is not loaded.
- Ruling: changing the filter alone does not re-send the show (the header updates at the next selection or refresh); two local branches on one commit take branch order — accepted, cosmetic.
- Ruling: detached HEAD sends the branch string "detached " — the spec asks for the id and the plan's protocol had no field for it — cost if wrong: a string change.
- Ruling: lock tips for Index ("the staged version") and (none) ("there is no version on this side"); header hover shows the full text — the design's wording was wrong for those two cases — cost: strings.
- Ruling: the three Task 3 minors (menu accelerator names for screen readers; Alt+S/F7 with the menu open must not reach the diff; switch IsSelected assertion) ride in Task 4, which edits the same tests — Alt+S behind a menu is a staging-safety pin — cost: none.
- Ruling: toggles that are on stay palette blue, not the reference's grey — matches the selection colour; grego told and can overrule.
- Ruling: with no editor command, the Windows default program opens only an ALLOWLIST of plain text/source types it cannot run (fail closed), not "everything except a list of known runnable types" — a repository's file could otherwise be executed by F4 through a type nobody listed — cost if wrong: some harmless file types ask for an editor command first.
- Ruling: F4 just after a tab switch opens the file still on show from its own tab — it is what the user sees; opening is not destructive — accepted.
- Ruling: the fix wave is split: .NET + docs now; Rust items 4 (stop sending labels), 6, 7 after the Settings session finishes with app.rs — avoids two writers in one file — cost: labels sent unused for a while.
- Ruling: Collapse and the view switch are disabled with a reason where they cannot change the file on show (mismatch note; Collapse on a one-sided file) — spec anti-goal — cost: the choice can't be changed from such a file.

## Deferred minors

- Task 1: minor (deferred): one extra text read per refresh when changes land before the graph; a None status gives plain "detached"; if the graph lands and the status read then fails the header keeps the old branch until the next selection; no test for the front-tab guard.
- Task 2: minor (deferred): a trimmed one-column rename loses the old file name before the branch; one column with only a left branch reads as both sides (cannot happen today).
- Follow-up to raise with grego: git_adapter disk_bytes (older code) follows repository links the same way for working-tree diffs.
- Task 4: minor (deferred): a full-UNC-path link inside a repository opened by its UNC path is refused; a refused link's reason says "not in the working tree"; can_open is worked out in series with the texts; check-to-open race needs a hostile local process; Unix launcher code never compiled here.
- Fix wave: minor (deferred): the held-F4 lost-focus test reaches a private Avalonia method by reflection.
- Fix wave: minor (deferred): F4 released while the gear menu is open swallows the next F4 (clear _heldJumpKey in menu.Closed); no test for a one-sided file that also has a note; Collapse stays enabled on a two-sided file with nothing to fold.

---
summary: "Row-based diff component: rulings and deferred notes"
status: pending
type: note
word_count: 1725
language: en
---
# Row-based diff component: rulings and deferred notes

Built 2026-12-12 from `docs/superpowers/plans/2026-12-12-diff-component.md` (spec `docs/superpowers/specs/2026-12-11-diff-component-design.md`), commits `b17d953`..`204f7df` on main. This file keeps what the build's working ledger held: every decision made on grego's behalf while the plan ran, and every minor note a reviewer raised that was left unfixed. Rework whatever is wrong.

## Rulings (in the order made)

- Ruling: 1 — Task 8 stores Mode/CollapseUnchanged/Wrap in the state file but the window applies them only once Tasks 9/10 wire them (until then side by side, no collapse, no wrap) — RowBuilder refuses them before Task 9 — cost if wrong: none, defaults differ for a few commits.
- Ruling: commit trailers name the model that wrote the commit (implementers use their own harness line) — accurate attribution — no cost.
- Ruling: the current row must be visible on tinted rows — draw it as a thin outline over the row (not only under the tints) — the spec says "a quiet highlight" for the current row and Alt+S acts on it, so the user must see it — cost if wrong: a cosmetic revert.
- Ruling: removal of EnterInTheSearchBoxIsNotSwallowed accepted (AvaloniaEdit's search panel is gone); Task 12 must add the equivalent for the find bar.
- Ruling: Alt+S/Alt+D do nothing while no row is current — safer than acting on line 0 — pinned by a test — cost if wrong: one extra click for the user.
- Ruling: fix the O(n²) file-list build now (ADR 0007, runs per show) with the rename-with-changes parser test and the Note assert — follow-up sent to the Task 6 implementer.
- Ruling: conflicted working-tree files are sent with whatever kinds.of gives (not "conflicted") this round — the window is not the place conflicts are resolved; a later round can look in conflicted_files — cost: a conflicted file shows M in the list.
- Ruling: set the window's MinWidth/MinHeight to the state's 400×300 minimum (so a saved size is never one Load rejects) and widen Save's catch to every exception — carried into Task 9's dispatch as a one-line rider since Task 9 edits DiffWindow.cs anyway — cost if wrong: none.
- Ruling: add a collapse-on reload test (current row and top row kept by line when fold shapes move) as a rider in Task 10, which reworks the view's anchoring anyway — Review Focus 4 on the default path.
- Ruling: PageUp/PageDown with wrap on must page by the viewport through the height index (one PageDown jumping many screens is a bug a user hits at once) — rider in Task 11, which edits DiffView input anyway.
- Ruling: flake KeysAndClicksFindWrappedRows — best-supported cause is a TEST defect: Avalonia's keyboard device is global, so a key press goes to whatever holds focus in any open window; DiffViewTests leave their windows open, so a leftover focused element from another test can swallow this test's ArrowDown (mechanism confirmed by a probe; the specific culprit not caught). Fix in Task 13 as test hygiene: DiffViewTests (and DiffWindowTests where missing) close their windows after each test, the view is focused immediately before key presses, and a focus assertion with a clear message precedes the press so a recurrence names its cause. Cost if wrong: the flake recurs, now with a diagnostic message. Parked for the final review to see.
- grego (2026-12-12): "put the hunk buttons in the gutter". Decision recorded. Controller calls on the details: small glyph buttons in the number gutter at each hunk's first row (two columns: the new side's gutter in the middle; one column: after the numbers), "+" Stage hunk, "−" Unstage hunk, "↶" Discard hunk, tool tips with the full label and key, sized with the font, gutter widened by the buttons' width only when the diff offers actions. Queued behind the flake investigator (it is looping the suite in this checkout; a rebuild would break its runs).
- Flake ROOT CAUSE (investigator, commit 3e24e4b): DiffWindowLink's reader thread, the status timer and the find debounce timer asked for Dispatcher.UIThread off the UI thread; between tests Avalonia clears the UI dispatcher, so a late call created a new dispatcher on the wrong thread and the next test failed at headless start-up ("calling thread cannot access this object"). Reproduced on demand (synthetic: 64/222; real link code: 5, 4, 11 of 400; with the fix 0 and 0 of 400). Predates 17a33cc (link from a9f3e7c, 2026-12-08). Fix: take the dispatcher on the UI thread and post to it. No natural failure caught in 35 loop runs; no regression test (statistical). The earlier ruling's "stolen keyboard focus" cause was wrong; the window-closing hygiene stays as hygiene.

## Deferred minors

- Task 1: minor (deferred): no test pins a lone trailing "\r" at end of text ("a\r" → ["a"]).
- Task 2: minor (deferred): RowList constructor precondition (difference/hunk indexes contiguous ascending) undocumented, hand-built gaps break NextDifference.
- Task 2: minor (deferred): RowBuilder walks runs with a shared cursor; reading runs by their own starts would be sturdier.
- Task 2: minor (deferred): LookupsAreLogarithmic uses a 50 ms wall-clock bound and a weak NotEqual guard.
- Task 3: minor (deferred): RowHighlighter.cs:90 comment says "text colour" but sets Foreground null; Diff↔Editor namespace cycle via DiffPalette; highlighter not disposable; tex Retune failure not cached (do not call For per redraw).
- Task 4: minor (deferred): font change rescans every line for longest column (font-independent) — make Show-only.
- Task 4: minor (deferred): no ClearLayouts on detach from visual tree.
- Task 4: minor (deferred): fold label FormattedText rebuilt per frame.
- Task 4: minor (deferred): layout cache key lacks width — Task 10 must add width or clear on width change (carry into Task 10 dispatch).
- Task 4: minor (deferred): right/middle press does not take focus; no test pins layout disposal; ColourBrushes static Dictionary (UI thread only).
- Task 5: minor (deferred): AShowLoadsTheView no longer checks texts; DiffView.cs 600 lines (hunk buttons could be a partial); RowChangeMarks duplicates ChangeMarks until Task 13 deletes it; a using out of order in DiffWindowTests.cs:11.
- Task 5: minor (deferred): outline-after-tints order not test-pinned; HunkKeysDoNothingWithoutACurrentRow has no yield before asserts and depends on ShowLine() offering stage+discard; a current fold row gets no outline.
- Task 6: minor (deferred): git-quoted paths (C-escapes) not decoded in old_path (pre-existing for ---/+++); JsonStringEnumConverter accepts integer enum values (pre-existing for HunkAction); ~170-char Patch literals.
- Task 7: minor (deferred): Ctrl+Shift+= ("+" on US layout) unbound; touchpad smooth-scroll steps one size per wheel event (no delta accumulation); stored size sent unclamped at launch (window clamps); send_settings runs even when the slider value is unchanged; set_font_size test does not assert persist was called.
- Task 8: minor (deferred): state Number has no upper cap (1e9 width accepted); screen check mixes pixels and DIPs on scaled displays; Maximised untested; conflicted "!" uses plain text colour (no red in palette); a using out of order (DiffWindowTests.cs:778).
- Task 9: minor (deferred): "Unified" stays enabled under a Note though it does nothing; fold keys (Old.Start) can match another stretch after a stage shifts old lines (spec's keying; "where the lines still exist").
- Task 10: minor (deferred): RowChangeMarks placed by row index with wrap on (drifts); _tallRows worst case near O(rows log n) per divider move after scrolling a wrapped file end to end (doc line); no test for a split change with wrap on; HeightIndex TopOf/HeightOf do not guard their index; wrap toggle rebuilds the index twice.
- Task 11: minor (deferred): no test for a caret at column 0 on a filler row (trailing "\n"); no test that a press on a hunk button starts no selection; triple-click clears instead of selecting the line; hit just before the "…" maps to the cut point not the line end; SelectAll caret is int.MaxValue.
- Task 12: minor (deferred): matches re-sorted three times per ShowRows (O(m log m), big transient allocations at ~10^6 matches); IndexOf(current) O(m) per F3; DiffWindow.cs ~1,086 lines (a DiffWindow.Find.cs partial); app tests written after the code (mutation-checked); F3 with the bar closed opens it without taking focus.
- Task 12: minor (deferred): find-mark culling assumes every drawn column is _charWidth wide (wide/fallback glyphs could skip a mark at the left edge); a closure allocated per drawn row per side per frame in DrawFindMarks; no tests for a tab-expanded line, a match straddling the cut, or a multi-char match entering from the left; wrap-on lines still hit-test up to 10,000 matches per side per frame.
- Task 13: minor (deferred): find-colour test repeats DiffPalette's private ink hex values as literals; LabelKeepingTrimming allocated per header per show.
- Final review minor (deferred): RowColumn (Core) and DiffSide (App) are two enums for one idea; "which side a one-column row shows" written out ~5 times; platform-modifier check copied twice in DiffView; in-app Diff pane still guesses file kind from hunk headers (patch.rs:426) though Patch.kind now exists; no app test sends a hunk request in unified mode or after a fold opens (Core tests cover the indexes).
- Fix wave: minor (deferred): DrawnColumnsInView walks a wrapped row's TextLines linearly to the view's bottom (no binary search); a single wheel delta ≥ 2 now steps that many sizes; key-up reset of the wheel remainder untested; LookupsAreLogarithmic's 2 s bound is a coarse guard; a FAILING test using TempState leaves a folder under %TEMP%; SetHeaders still ignores show.Status (spec says status is used for the headers; only the old path is).
- Gutter buttons: minor (deferred): the "inside the strip" half of HunkButtonsSitInTheGutterNotOverTheText compares against the same geometry that places the buttons; ButtonStripWidth is derived per Geometry() call (O(1)) though the doc says "computed once"; a viewport narrower than gutters + strip clips the buttons (degenerate, untested).

## After the hand check (2026-12-12)

- Hand-check fixes `f4bba89`, `082d864`, `a710624` reviewed clean. Deferred: the Discard confirmation (`ConfirmDialog`, its own window) still takes the system accent; the accent test walks the Fluent theme's own resources, not per-control-theme resources; its window is closed only on the success path; the report's "78 brushes" is the count that turned red, not the list's size.
- Gutter buttons review deferred: the "inside the strip" half of `HunkButtonsSitInTheGutterNotOverTheText` compares against the geometry that places the buttons; a viewport narrower than gutters + strip clips the buttons.
- Retracted by grego 2026-12-12: the "top-right buttons ignore clicks" bug (Claude's activity panel was probably in the way).

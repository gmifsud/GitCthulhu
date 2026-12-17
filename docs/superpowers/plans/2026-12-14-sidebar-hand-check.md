---
summary: "Hand check: sidebar order and worktrees, in the real window"
status: pending
type: note
word_count: 2082
language: en
---
# Hand check: sidebar order and worktrees, in the real window

2026-12-14, 08:38–08:59. Debug build of `main` at `620a104` (binary 08:34:58, newer than the last commit at 08:33:19),
on scratch repositories and a scratch settings file, driven with real mouse and keyboard input on grego's desktop.

## Settings: where, backup, restore

- Settings folder, as the Terminal panel sees it: `C:\Users\grego\AppData\Roaming\git_cthulhu` (12 files:
  `config\default-config.toml` and 11 activity logs in `config\activity\`).
- Backup: `C:\Users\grego\AppData\Local\Temp\claude\s\355450130606\scratchpad\hand\backup\git_cthulhu`, SHA-256 list in
  `…\hand\backup\hashes.csv`, folder list in `…\hand\backup\dirs.txt`.
- Script: `…\hand\run.ps1` (backup, scratch settings, start app, wait, restart while `again.flag` exists, restore in
  `finally`). Stand-alone restore: `…\hand\restore.ps1` (keeps a copy of anything that differs before putting the
  backup back). Both were run from the Terminal panel only.
- Restore output, exactly as printed in the Terminal panel:

```
EXITED pid 21584 code 0 at 08:59:27
Restoring...
kept pre-restore copy: config\default-config.toml
RESTORE VERIFIED: all 12 files in C:\Users\grego\AppData\Roaming\git_cthulhu match their backed-up SHA-256; no extra files.
restore.ps1 exit code 0
```

- Only the settings file had changed; no activity log was added or touched. grego's own release GitCthulhu (pid
  67476, started 05:48) was running throughout. It does not watch the settings file, and the pre-restore copy holds no
  path of his, so it did not write during the check.

## How it was driven

`…\hand\Hand.cs` (per-monitor DPI aware): finds the process's window, saves PNGs of that window only (PrintWindow), and
before every press, release, click, wheel and key checks with `WindowFromPoint` and the root owner that the point
belongs to the scratch GitCthulhu. Keys only when GitCthulhu is in front. Drags are checked at every step. Every burst
waited first until mouse and keyboard had been idle for 2.5 s, and stopped if the pointer moved by hand.

What happened on the way:
- At 08:44 Microsoft Teams came to the front over the window on the primary monitor. The check refused the next
  move. Only GitCthulhu's own window was then moved, to the right-hand monitor (2560×1600 at 150%). It passed at
  all four corners and stayed uncovered. From there on, shots are 1920×1200 physical.
- grego used his mouse during two bursts. The interference check stopped both. One left the button pressed. The
  helper was changed to release any button it had pressed (the release goes to GitCthulhu, which holds the capture).
  A check right after showed the button already up. Nothing was clicked outside GitCthulhu.
- Once, a history row (commit 3) became selected when no burst had clicked there. That was most likely grego's own
  click. It changes nothing.

Shots are in `.superpowers/sdd/2026-12-14-sidebar-order-and-worktrees/shots/`, named `hand-s<item><letter>-….png`.

## Items

1. **At start — worked.** There are four rows, each with a grip and the badges AS, BW, GT and DI. Each shows its
   branch underneath: main, develop, main, main. The count reads ⑂6 on alpha and ⑂3 on beta, and gamma and delta
   show none. alpha has the outline and the filled badge. The Worktrees section shows "Open in alpha-service 1" and a
   folded "Other 5". `hand-s00-start.png`.
2. **Drag a repository by its name — worked.** While gamma was carried it went grey, and an orange line showed
   between alpha and beta. On release gamma landed before beta. A short drag of 4–6 px, released on gamma's own row,
   opened gamma and moved nothing. `hand-s02a-middrag.png`, `hand-s02b-after.png`, `hand-s02c-shortdrag-held.png`,
   `hand-s02d-shortdrag-released.png`. The row greys as soon as it is pressed, before the pointer leaves it.
3. **Plain click opens a repository — worked.** beta opened. alpha's closed row read "main ⑂6" from the files on disk.
   Clicking alpha brought it back. `hand-s03a-beta-open.png`.
4. **Open from Other — worked.** hotfix-login, then orders-intake, then docs-refresh. Each tab opened at its place
   in git's order: docs-refresh landed between alpha-service and hotfix-login, not at the end. Each came to the
   front, and each row moved to "Open in alpha-service". `hand-s04a-other-unfolded.png`,
   `hand-s04b-hotfix-opened.png`, `hand-s04c-docs-opened.png`, `hand-s04d-docs-opened.png`.
5. **Star, pin and pin order — worked.** On hover the outline star and the crossed eye appear, with one tip giving the
   path and branch. A click on the star moved the row to Pinned, with a filled star and the AS badge. Two rows were
   pinned. Dragging spike-cache onto hotfix-login swapped them: the line was drawn above hotfix and the carried row
   went grey. `hand-s05a-hover.png`, `hand-s05b-pinned-one.png`, `hand-s05c-pinned-two.png`,
   `hand-s05d-pin-middrag.png`, `hand-s05e-pin-reordered.png`.
6. **Hide and show — worked.** The eye on orders-intake (in Open) moved it to "Hidden 1" and its tab stayed open. The
   Explorer header read "Worktrees 5 · 1 hidden". After unfolding Hidden, the open eye showed. Clicking it brought the
   row back, and the empty Hidden group went away. `hand-s06b-hidden.png`, `hand-s06c-hidden-unfolded-hover.png`,
   `hand-s06d-shown-again.png`.
7. **One order everywhere — worked.** Dragging orders-intake onto alpha-service in Open reordered the sidebar, the
   tabs and the Explorer together. While the drag was on, the line and the greyed row were drawn in all three lists
   at once, with an upright line in the tab strip. Dragging the hotfix-login tab onto orders-intake moved it first in
   the strip and in the Explorer. The tab in front did not change. `hand-s07a-open-middrag.png`,
   `hand-s07b-open-reordered.png`, `hand-s07c-tab-middrag.png`, `hand-s07d-tab-reordered.png`.
8. **Pins of another repository — worked.** With beta open, Pinned still showed alpha's two pins, each with the AS
   badge and its branch in the secondary grey, and no tab dot. A click on spike-cache switched to alpha with a new
   spike-cache tab in front. The other tabs kept their order. `hand-s08a-beta-with-alpha-pins.png`,
   `hand-s08b-pin-opens-alpha.png`.
9. **Menus — worked.** delta's menu held Move up, Move down, Move to top and Forget. Move to top put delta first. The
   pinned row's menu held the usual worktree menu plus Unpin, Hide, Move up, Move down and Move to top. Escape closed
   it, and no tip was drawn over either menu. `hand-s09a-repo-menu.png`, `hand-s09b-moved-to-top.png`,
   `hand-s09c-pin-menu.png`, `hand-s09d-after-escape.png`.
10. **Forget — worked.** delta went at once, with no question. Next, a11y-pass was pinned while beta was open. Back
    on alpha, Forget on beta asked "Forget beta-web?", followed by the path and "Its 1 pin goes with it. Nothing on
    disk changes." Cancel left everything as it was. Asked again and answered Forget, beta left the list and its pin
    left Pinned. On disk afterwards, `git worktree list` in beta-web still showed its 3 worktrees and its 3 commits.
    `hand-s10b-delta-forgotten.png`, `hand-s10f-forget-question.png`, `hand-s10g-cancelled.png`,
    `hand-s10i-beta-forgotten.png`.
11. **Manual / A–Z and filter — worked.** In A–Z the rows were drawn alpha then gamma, against the manual gamma then
    alpha, and the grips were dimmed. A press on gamma opened it on the press and did not start a drag. Switching back
    to Manual restored gamma then alpha. Typing "alp" narrowed the list to alpha and dimmed its grip.
    `hand-s11a-manual-gamma-first.png`, `hand-s11b-az-hover-grip.png`, `hand-s11c-az-drag-held.png`,
    `hand-s11e-back-to-manual.png`, `hand-s11f-filter.png`.
12. **Fold and unfold — worked, with a jump.** The Repositories, Worktrees, Pinned, Open, Other and Hidden headers
    each fold and unfold. Folding the Worktrees section sends its header to the bottom of the column (y≈1149 of 1200),
    because Repositories then fills the column. A second click at the same place does not unfold it. See Faults.
    `hand-s12a-repos-folded.png`, `hand-s12c-worktrees-folded.png`, `hand-s12d-worktrees-unfolded.png` (still folded:
    the second click missed), `hand-s12e-worktrees-unfolded.png`, `hand-s12f-pinned-folded.png`,
    `hand-s12g-open-folded.png`, `hand-s12h-other-folded.png`.
13. **Long names — worked, cut hard.** In Other, at 150% scale, the row shows "billing-export-with-a-very-long" over
    "feature/billing-export-with-a-very-lo": 31 and 37 characters, cut with no ellipsis. In Pinned it shows
    "billing-export-with-a-very" over "feature/billing-export-with-a-v": 26 and 31 characters. The tip gives the whole
    path and the whole branch on two lines. On hover, the eye is drawn over the end of the name and the branch (see
    Faults). `hand-s04a-other-unfolded.png`, `hand-s13a-long-other-tip.png`, `hand-s13b-long-pinned.png`,
    `hand-s13c-long-pinned-hover.png`.
14. **The feel of the drag — judged as far as a script can.** In shots taken 0 ms and 100 ms after the pointer entered
    a row, the line was already at the new place every time. It never lagged a row behind or flickered. It was gone
    50 ms after release, and it was gone when the pointer came back to the row's own place. The row's tip pops up
    straight after the release. On Windows the cursor is `IDC_SIZEALL`, the four-way "move" arrow: over a draggable
    row at rest and for the whole drag (winit 0.30 maps both Grab and Grabbing to it). It is never a hand. In A–Z and
    on other controls it is the plain arrow. `hand-s14a-0ms.png` … `hand-s14g-released-350ms.png`.
15. **Losing focus mid-drag — worked.** A press on gamma, moved onto alpha, showed the line. `SetForegroundWindow` on
    the shell's desktop window took the focus (GitCthulhu no longer in front), and the drag ended on screen at once:
    no line, no grey. Releasing over GitCthulhu reordered nothing and opened nothing. Afterwards, hover lighting, the
    ×, the tips and a new drag all worked. This was repeated after the restart with the same result. (At first it
    looked as if repository tips had stopped. They had not: a repository row's tip comes only over its name line,
    not over its branch line. See Faults.) `hand-s15a-before-focus-loss.png`, `hand-s15b-after-focus-loss.png`,
    `hand-s15c-after-release.png`, `hand-s15k-drag-again-held.png`, `hand-s15l-after-drag-again.png`,
    `hand-s18a-tip-name-line.png`, `hand-s18b-tip-branch-line.png`.
16. **Wheel with the pointer at rest — partly answered.** The window was made short so the Worktrees list scrolls.
    The pointer rested on hotfix-login with its tip showing. One notch of the wheel moved the list. Afterwards the row
    now under the pointer (billing-export) was lit, with its eye, and that was the right row. No tip was shown at all,
    neither the old one nor a wrong one, for 1.5 s and still not after a 1 px move. The real window does not name the
    wrong row as the off-screen harness did. Whether the tip comes back without leaving the row is not settled.
    `hand-s16b-before-wheel.png`, `hand-s16c-after-wheel.png`, `hand-s16d-after-1px.png`.
17. **Restart — worked.** The state before closing: repositories gamma then alpha (Manual), pins spike, hotfix and
    billing, docs-refresh hidden, Open folded, Hidden unfolded, worktrees sorted A–Z, five tabs with spike-cache in
    front. All of it came back exactly. Switching worktrees back to Manual restored the manual order underneath in
    the tabs and the Explorer: hotfix, orders, alpha, billing, docs, spike. The saved file held all of it under
    `[sidebar]` and `[[workspace_tabs]]`. `hand-s17c-before-restart.png`, `hand-s17d-after-restart.png`,
    `hand-s17e-worktrees-manual-after-restart.png`.
18. **Other things a user would notice** — listed under Faults.

Count: 16 worked; 1 partly answered (16); 1 is the list of findings (18). None could not be tried.

## Faults, most serious first

1. **The hover eye is drawn on top of long text.** On a worktree row whose name or branch reaches the right edge, the
   eye sits over the last characters of both lines. It happens in Other and in Pinned. No space is kept for it.
   `hand-s13a-long-other-tip.png`, `hand-s13c-long-pinned-hover.png`.
2. **Folding the Worktrees section moves its header away from the pointer.** The header drops to the bottom of the
   column, so a second click where it was does nothing, and the same goes for unfolding. The reverse is also true:
   with few repositories, the Repositories box keeps its height and leaves an empty band above Worktrees.
   `hand-s12c-worktrees-folded.png`, `hand-s12e-worktrees-unfolded.png`.
3. **No grab hand on Windows.** The spec's grab and grabbing hand show as the four-way move arrow, both at rest and
   while dragging. That reads as "move the window" more than "pick this up". It comes from winit's mapping, not from
   GitCthulhu.
4. **A repository row's tip comes only over the name line.** Over the branch line there is no tip, though the row
   lights. Worktree rows show their tip from the middle of the row.
5. **The Forget question breaks the path badly.** "C:" stands alone on the first line and "web" alone on the last.
   `hand-s10f-forget-question.png`.
6. **The landing line overlaps the row above.** At 150%, the 6 px line covers the bottom of the branch text of the
   row above it (Pinned, `hand-s14a-0ms.png`). In other places it sits in the gap.
7. **Long names are cut with no ellipsis** (known; item 13).
8. **The title bar mixes slashes.** It shows a linked worktree's path with forward slashes
   (`C:/Users/…/wt/docs-refresh`) and the repository's own path with backslashes. The same mix appears in tips.

## What grego should try himself

- How the drag feels in the hand: whether the grey row plus line is enough without anything following the pointer,
  and whether the four-way arrow cursor is acceptable.
- Whether the Worktrees header dropping to the bottom when folded is what he wants.
- How long names read at his own scale (100% on the primary monitor) and at text size 18.
- The wheel tip case on his 51-worktree repository: whether the tip returns while resting on a row after scrolling.
- Everything on `D:\Repos\Backend` (51 worktrees): scrolling Other during a drag, the "Open in…" group with many tabs,
  and how fast the counts arrive for repositories on slow drives.
- Keyboard: Escape and Cancel were tried, but Tab or arrow-key navigation through the sidebar was not.

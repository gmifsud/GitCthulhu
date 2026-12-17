---
summary: "Visual audit: the Repositories area and the worktree area (2026-12-13)"
status: pending
type: note
word_count: 2066
language: en
---
# Visual audit: the Repositories area and the worktree area (2026-12-13)

Asked for by grego on 2026-12-13, with a mock-up of where the sidebar should arrive
([`img/2026-12-13-sidebar-mockup.png`](img/2026-12-13-sidebar-mockup.png)). This audit covers two areas of the
main window only: the Repositories panel, and every place a worktree is listed (the tab strip, the Explorer's
Worktrees group, and the `+` picker).

**How it was looked at.** The real window was drawn off-screen at 1282×832 with real pointer events, on a made-up
scene shaped like grego's: eleven repositories with his names, three worktree tabs, eight worktrees. His desktop
and his settings were not touched. Colours are the theme's own values; contrast ratios are computed from them.

![The main window as drawn off-screen](img/2026-12-13-sidebar-main.png)

## Overall

**Score: 6 / 10.** Both areas are tidy and readable: the type scale, the colours and the selected state hold
together. What lets them down is not the look but what the look fails to say. Repositories can already be
dragged into order, and nothing on screen says so. Worktrees are listed in three places, in three shapes, and none
of them can be ordered, pinned or hidden.

**Squint test.**

- *Loudest element:* the selected repository's orange outline and badge. Right.
- *Second loudest:* the pin button in the Repositories header, filled orange. Wrong: it is a setting, not where
  the eye should go.
- *Reading order:* clear in the Repositories panel (top to bottom). Unclear for worktrees: the tabs, the
  Explorer group and the picker each tell part of the story.
- *Visual noise:* low in the panel, medium in the Explorer's Worktrees group (eight colours, uneven row heights).

## The Repositories panel

![The Repositories panel, twice its size](img/2026-12-13-sidebar-repositories.png)

### R1 [CRITICAL] Reordering exists, and nothing shows it

**Now:** pressing the letter badge and dragging moves a repository, and the new order is saved (built 2026-11-09,
`0d5f3a1`). In the render, `Integration` was dragged below `gd-obsidian-codespace` and stayed there. A drag that
starts on the name, the folder line or the empty part of the row does nothing at all. The only hint is the
pointer turning into a hand over a 24 px square.

**Problem:** a control that cannot be found is a control that is not there. grego asked for this feature a month
after it was built.

**Fix:** a grip mark (Codicons `gripper`) at the left edge of every row, in the muted grey, brighter on hover,
with the tip "Drag to reorder". Let the whole row start a drag once the pointer has moved 4 px, so a plain click
still opens the repository.

### R2 [CRITICAL] The row being carried does not change

![Mid-drag: only the orange line shows anything is happening](img/2026-12-13-sidebar-repository-drag.png)

**Now:** during a drag the only sign is a 2 px orange line where the row will land. The row being carried looks
exactly as before. The code means to dim it (`text_color` on the row's container, `view/repositories.rs`), but
every text in the row sets its own colour, so the dimming never reaches the screen.

**Problem:** with no change at the source and nothing following the pointer, a drag reads as a stuck click.

**Fix:** dim the carried row's badge, name and folder to the muted grey, and give the landing line round ends and
6 px of height to stand in for the gap. A row that follows the pointer would need a message per pointer move,
which ADR 0007 rules out for the whole window; it can be done for the length of a drag only (the terminal edge
and the history columns already do this), and is a design choice, not a quick fix.

### R3 [IMPROVEMENT] The badges do not tell repositories apart

**Now:** eleven repositories, and the badges read I, I, I, B, F, G, G, I, P, G, T. Four are "I" and three are
"G". Folded to a rail, the badge is the only label, so the rail shows four identical squares.

**Fix:** two letters taken from the name's parts (`ISL-Backend` → IB, `ISL-Frontend` → IF, `gd-forkbridge` → GF),
or a colour per repository from the ten inks the worktrees already use.

### R4 [IMPROVEMENT] The second line says little

**Now:** the second line is the parent folder. Five of the eleven rows say `D:\Repos`.

**Fix:** as in the mock-up: the branch checked out there, with the folder in the hover tip, and the number of
worktrees at the right. For a repository that is not open, both can be read straight from its `.git` folder
without starting git (a git process costs 90–150 ms each on this machine).

### R5 [IMPROVEMENT] Hover and selection have different shapes

**Now:** the selected row is outlined across its whole width. A hovered row is lit only behind its name: the
badge and the `×` stay outside the lit part.

**Fix:** light the whole 40 px row on hover (`bg_raised`), the same shape as the selection.

### R6 [IMPROVEMENT] Ten `×` marks, always on

**Now:** every row but the open one shows a `×`, which forgets the repository at once.

**Fix:** show the `×` only on the hovered row. Forgetting loses nothing on disk (only the list of tabs it had
open) and Open… brings the repository back, so no confirmation is needed; it only needs to stop being a column of marks beside the names.

### R7 [IMPROVEMENT] The pin button outshouts the header

**Now:** while the column is pinned, the pin is a filled orange square, the same weight as the selected
repository's badge.

**Fix:** an orange glyph on the ordinary chip fill, no orange fill. (The mock-up keeps it orange: grego's call.)

### R8 [IMPROVEMENT] Three left edges

**Now:** the header text and the filter box start 8 px from the panel's edge, the rows' outline at 6 px, the
badges at 12 px.

**Fix:** one inset of 8 px for the header, the filter and the rows; the grip mark then takes the first 12 px of
each row and the badge follows it.

## The worktree area

![The tab strip, twice its size](img/2026-12-13-sidebar-tabs.png)

### W1 [CRITICAL] No order of his own, anywhere

**Now:** tabs sit in the order they were opened. The Explorer's Worktrees group and the `+` picker follow git's
order. A drag on a tab does nothing (tried in the render).

**Worth knowing:** the order of the open tabs is already saved for each repository and put back at the next
start (`workspace_tabs` in the settings). Only the drag is missing. One thing in the way: the code takes the
first tab to be "the repository" (`repository_root()` in `gui_app/src/app.rs`), so moving the first tab needs
that untangled first.

**Fix:** part of the design that follows this audit.

### W2 [CRITICAL] One worktree, three shapes, no way to thin the list

![The Explorer's Worktrees group](img/2026-12-13-sidebar-explorer-worktrees.png)

**Now:** a worktree is a chip in the tab strip (name over branch), a row in the Explorer (name, then the branch
wrapped over as many lines as it needs, with a "main" tag), and a single line in the `+` picker (name, branch,
path). None can be pinned, hidden or ordered. `D:\Repos\Backend` has 51 worktrees: the Explorer group is then a
list several screens long, and the picker a 200 px box with no filter.

**Problem:** the worktrees he is working in this week are lost among the ones he is not.

**Fix:** the mock-up's answer: one Worktrees section in the sidebar, with the pinned and open ones on top in his
own order, and the rest hidden until asked for. Part of the design.

### W3 [BUG] A tab's hover tip covers its right-click menu

![The tip drawn over the menu](img/2026-12-13-sidebar-tab-menu.png)

**Now:** right-click a tab and the tip with its path and branch is drawn on top of the menu, hiding the second
item.

**Fix:** no tip on a tab while a menu is open, the rule the Settings panel got on 2026-12-13.

### W4 [IMPROVEMENT] The `+` picker pushes the window down

![The picker open: everything below has moved 129 px](img/2026-12-13-sidebar-tab-picker.png)

**Now:** the list of worktrees without a tab opens inside the strip, so the Explorer, the graph and the changes
all jump down by its height, and jump back when it closes.

**Fix:** draw it over the window, as the branch pop-up is, with a box to type in.

### W5 [IMPROVEMENT] A grey bar under the tabs that is always there

**Now:** the strip's sideways scroll bar is drawn even when every tab fits (in the render, and in grego's own
screenshot of 2026-12-13).

**Fix:** draw it only when the tabs do not fit.

### W6 [IMPROVEMENT] Open and closed worktrees look the same in the Explorer

**Now:** a worktree with a tab has its name in #F4F4F5, one without in #C8C8CC: 1.5:1 between them. In the
render, the three open ones cannot be picked out.

**Fix:** a mark that does not rely on a shade: the mock-up's pin star and crossed-out eye, or a dot for "has a
tab".

### W7 [IMPROVEMENT] Four of the ten worktree colours are too dim on a tab

**Now:** a branch name is 12 px text in its worktree's colour. On an inactive tab's fill (#232429) the purple,
blue, red and pink fall under the 4.5:1 that small text needs (table below). All ten pass on the sidebar.

**Fix:** lighten those four for text (purple #A855F7 → #C084FC gives 5.9:1), or draw inactive tabs on the strip's
own background with only an outline.

### W8 [IMPROVEMENT] Uneven rows in the Explorer group

**Now:** a long branch wraps, so rows are 34 px or 46 px tall. That was chosen on purpose (names are never cut),
and it stays right for reading. It makes a dragged list harder to follow.

**Fix:** keep the wrapping; mark the landing place with a line between rows, never by moving rows apart.

## Contrast

| Element | Text | On | Ratio | Passes AA |
|---|---|---|---|---|
| Repository name | #F4F4F5 | #111214 sidebar | 17.1:1 | Yes |
| Folder line, count, `×` | #8A8A8A | #111214 sidebar | 5.4:1 | Yes |
| Folder line on the selected row | #8A8A8A | #1A1B1E | 5.0:1 | Yes |
| Selected repository's name | #F27D26 | #1A1B1E | 6.3:1 | Yes |
| Letter on the selected badge | #000000 | #F27D26 | 7.7:1 | Yes |
| Letter on an ordinary badge | #F4F4F5 | #232429 | 14.1:1 | Yes |
| Inactive tab's name | #C8C8CC | #232429 | 9.3:1 | Yes |
| Branch on an inactive tab, purple | #A855F7 | #232429 | 3.9:1 | **No** |
| Branch on an inactive tab, blue | #3B82F6 | #232429 | 4.2:1 | **No** |
| Branch on an inactive tab, red | #F43F5E | #232429 | 4.2:1 | **No** |
| Branch on an inactive tab, pink | #EC4899 | #232429 | 4.4:1 | **No** |
| Branch in the Explorer, dimmest (purple) | #A855F7 | #111214 | 4.7:1 | Yes |
| Inactive tab's edge against the strip | #3A3B40 | #151619 | 1.6:1 | No (3:1 for an edge) |
| Active tab's edge against the strip | #F27D26 | #151619 | 6.7:1 | Yes |
| Badge and filter-box edge | #3A3B40 | #111214 | 1.7:1 | No (3:1 for an edge) |

The two faint edges are a dark theme's usual trade: the text inside carries the shape. They are listed for
completeness, not as faults to fix first.

## Quick wins

1. **Show the reordering that is already there** (R1, R2): a grip mark on each repository row, the whole row as
   the handle, the carried row dimmed. Small, and it answers half of the request.
2. **Stop the tab's tip covering its menu** (W3). A few lines.
3. **One hover shape and `×` on hover only** (R5, R6). Small, and the panel calms down at once.
4. **Scroll bar under the tabs only when needed** (W5).

## What goes to the design

W1 and W2 are not fixes but the design question itself: where worktrees live, how they are ordered by hand, and
which of them are shown. R3 and R4 (badges, second line, worktree counts) belong with it, because the mock-up
redraws the rows. The mock-up's workspace drop-down and group chips are a larger feature; whether they are part
of this round is grego's call.

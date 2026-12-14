# Tab

A worktree session in the strip under the header: the folder name over its branch, with a close button and, at the end, an add button that opens the picker. Hand-written from `gui_app/src/view/tabs.rs`.

**Anatomy.** A `worktree` glyph in the worktree's own colour (`worktree-0` to `worktree-9`), then two lines 1 px apart: the folder's basename in `body` and the branch in `compact` (body − 2) in that same colour. A `close` glyph at `2px 6px`, `radius-row`. The cell is `5px 8px`, `radius-tab`, `hairline` border; tabs sit `pane-gap` apart in a `bg-chrome` bar padded `6px 8px` with a hairline under it. The bar scrolls sideways when the tabs do not fit, and its 4 px scroll bar is drawn only then.

**Order.** Tabs follow the repository's worktree order, the one the Sidebar's Open group, the Explorer's Worktrees group and the `+` list follow, so a newly opened tab appears at its worktree's place and not at the end. The repository's own folder has no special place. A tab can be dragged to a new place in that order (Manual sort only; in A–Z the strip follows the names). The carried tab dims: its name and branch go to `text-muted`. The landing line is upright, `accent-primary`, 6 px wide with round ends, on the left edge of the tab under the pointer when the drag came from the right and on its right edge when it came from the left; tabs do not move during the drag, and nothing follows the pointer. Letting go outside the strip, or on the tab's own place, moves nothing; a press and release without leaving the tab selects it. Hovering shows no tab's tip while a drag or a menu is on.

**States.** Inactive: `bg-sidebar` fill, `chip-border` edge, name `text-secondary`, branch in the worktree's colour; hover lifts the fill to `bg-raised`. Active: `bg-raised` fill, `accent-primary` edge, name `text-primary`, branch in the worktree's colour. The inactive fill is the sidebar's ground, not `chip`, so that every worktree colour reads as branch text at 4.5:1 or better on both fills a tab takes: on `bg-sidebar` and on `bg-raised` (the lowest pairing is `worktree-0` blue on `bg-raised`, 4.7:1; `worktree-2` was lightened to `#b46cf8` for this, as the old purple was 4.3:1 there). The close button is `text-muted` and inert on the last tab or while that session has a job running; hover fills it with `border`. The add button is a bordered `add` glyph at `6px 10px`; open, it takes `chip` fill, `accent-primary` edge and glyph.

Hover on a tab shows its full path and branch in a `mono-caption` tooltip, unless a menu or a drag is on. The right-click menu is the worktree menu described in Sidebar.

**What the consumer provides.** The sessions (path, branch, colour, loading), in the repository's worktree order, which is active, whether the picker is open.

**Don't** show a tab without its branch line, or let the strip wrap.

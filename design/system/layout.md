# Layout

The window is a column: header (two chrome rows and a hairline), then a row of the left column (Repositories and Worktrees) beside the tab strip, banners, workspace and terminal, then the status bar. The root is always one stack of three: that column, the Settings layer, and a layer for dialogs, menus and popups. A layer with nothing in it is still there, so scroll offsets and text cursors survive anything opening.

## The workspace

Four panes in a pane grid: **Files** (staging and explorer), **Graph** (history), **Diff**, **Inspector**. Four presets, cycled with Ctrl+Shift+L from the top bar:

| Preset | Arrangement |
|---|---|
| `Log` (default) | Files \| (Graph \| Inspector) over a full-width Diff, as in the JetBrains Git log |
| `Columns` | Files \| Graph \| Diff \| Inspector |
| `InspectorOverDiff` | Files \| (Graph / Diff) \| Inspector |
| `Stacked` | Files / Graph / Diff / Inspector |

## Ratios and bounds

Three splitters, each a ratio of its parent:

- `files` — the staging column against everything else: default 0.22, dragged within 0.16 to 0.36. Before a drag the Explorer is pinned at `explorer-width` (280 px) and the ratio is derived from the window width inside those bounds.
- `graph` — history (or history + diff) against the Inspector: default 0.68, within 0.50 to 0.82.
- `middle` — Graph against Diff: `Log` 0.64, `Columns` 0.50, the stacked presets 0.62; dragged within 0.25 to 0.75.

The Diff has three hunk modes. `Beside` is the default; `Wide` clamps `graph` to at least 0.78 and `middle` to at most 0.36 so the diff gets the room; `Focus` is explicit only.

## Fixed chrome

- Header: `title-row` 36 over `branch-row` 34, both `bg-chrome`, `bar-inset` 12 horizontal, clusters `cluster-gap` apart, commands `control-gap` apart. A 1 × 16 px `border` separator sits between the mark and what follows. In the title row that is the workspace chips (see WorkspaceChips: All, one chip per workspace, the arrow and the +), or, with no workspace made, the repository name and its folder and a quiet `New workspace` button before `Recent`. The window title is `GitCthulhu | ‹workspace› | ‹repository› › ‹place›`: the picked workspace, the open repository, then the tab in front by the user's name for its row or else its folder's name; under All `GitCthulhu | ‹repository› › ‹place›`; `› ‹place›` is dropped for the repository's own folder when the user has not named its row; with nothing open `GitCthulhu`. The branch row starts with the open repository's name in `text-secondary`, then the branch button, so a branch is never read without its repository.
- Left column (see Sidebar): `repositories-column` 236 pinned, dragged between 200 and 480 (two fifths of the window at most) by a 5 px strip, or a 40 px rail of 24 px two-letter badges, which does not resize. Two sections, each scrolling on its own: Repositories, then Worktrees in four foldable groups (Pinned, Open in ‹repository›, Other, Hidden). Rows are `repository-row` 40 with a 12 px grip, an 8 px inset and, while dragging, a 6 px landing line.
- Tab strip: a full-width `bg-chrome` bar padded `6px 8px`, a hairline under it, holding a column of rows: the pinned row (one tab per starred worktree, from any repository), then one wrapping row of boxes, one box per repository, each titled with the repository's name as a small muted label (`ISL-Backend`, `Backend`), always drawn, over its tabs, on one neutral tint (lighter than the bar, unlike a tab's fill) with a hairline border and the tab radius, 4 px apart, a box wrapping to the next line whole; boxes go by kind, organisation, then name; a pinned tab carries its repository's name before the badge. A tab is one line, its repository's badge and its branch, at most 280 px wide (a long branch ends in an ellipsis; the tip has the whole), tabs 4 px apart; inactive tabs are filled `bg-sidebar`. Rows wrap and the strip grows downward; it never scrolls sideways, and it stops at 40 percent of the window's height, scrolling up and down beyond that and snapping to the front tab when that changes. With a workspace picked the strip shows its rows plus the tabs he opened himself, the front tab and any tab with a job running; the rest stay open and show under All. After the last tab come `+` and the busy chip's slot (240 px, empty when idle). Tabs drag within their group (see Tab).
- Explorer worktree rows: in the Worktrees group, in the repository's worktree order, hidden worktrees left out and counted in the header (`{shown} · {n} hidden`). A row is a dot in a fixed slot (a `circle-filled` in `text-muted` when the worktree has a tab), the `worktree` glyph and name in its colour, the branch under the name, a `Default` tag on the repository's main worktree, then the ahead and behind counts. The worktree in front, or the one being inspected, sits on `bg-raised`; the one in front also has the `accent-primary` outline. A press inspects, a double press opens; rows drag.
- Terminal: `terminal-height` 240 by default, dragged between 110 and 900 by a 4 px grip.
- Status bar: 24, or 72 with an error open; `bar-inset` horizontal, items `tree-indent` 14 apart.
- Floating: the branch popup is 420 wide, 44 px from the top, list 460 tall; the command palette 640 wide, 56 px from the top, list 380 tall, rows 22; both carry the `popup` shadow at `radius-popup`. Dialogs are a 460 card centred on the scrim, at `radius-dialog` with the same shadow. Settings is a 720 × 520 panel with no scrim, dragged by its title bar and always inside the window (see SettingsPanel).

## History row

`graph-row` 24 tall: the graph column (24 to 160 px, lanes `lane-pitch` 16 apart), hash 64, subject with the ref-pill strip (pills 16 tall, 3 apart, strip clipped at 180), when 112, author 120; columns `column-gap` 10 apart under an 11 px, 20 px-tall header.

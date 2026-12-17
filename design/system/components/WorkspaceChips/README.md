# WorkspaceChips

The title row's workspaces: one chip for All and one for each workspace the user made, the arrow's list, the + and its dialogs. In the code a workspace is a "working set"; on screen it is always a workspace. Hand-written from `gui_app/src/view/working_sets.rs`, `gui_app/src/view/top_bar.rs`, `gui_app/src/view/confirm.rs` (the Delete question), `gui_app/src/context_menu.rs` (`ContextTarget::Set`), `gui_app/src/theme.rs` (`set_colour`) and `gui_app/src/icons.rs` (`set_icon`).

**Anatomy.** In the title row, after the wordmark and its separator and before `Recent`, a line as high as a quiet button: `size × 1.3 + 4`, so the row does not grow and the branch row does not move. Left to right, `6px` apart: a chip for All, a chip for each workspace in the user's order, the arrow (`chevron-down`, tip `Workspaces`) and the + (`add`, tip `New workspace`). The arrow and the + are always drawn. With no workspace made there are no chips: the row keeps the repository's name and folder and gains one quiet button, `New workspace`, before `Recent`.

**A chip.** `chip` fill, `chip-border` edge at `hairline` (1 px), `radius-capsule`, padded `8px` each side; an icon, `6px`, then the name at `body`, one line, `text-primary`. Only the icon is coloured: the workspace's colour (see Colours), or `text-secondary` on All, whose icon is `list-flat`. The name is never wider than the chip allows: a chip is at most `MAX_CHIP` 180 wide and a longer name ends in `…`. Its width is what its icon, padding, edge and (cut) name take.

- **Picked.** `bg-raised` fill and an `accent-primary` edge, as the open repository has in the Sidebar. The name does not change colour.
- **Hover.** `bg-raised` fill; the edge stays.
- **Greyed.** While a repository is opening, every chip, the arrow and the + are disabled: icon and name go to `text-muted`, hover does nothing and a press does nothing. The picked chip keeps its fill and edge.
- **Tip.** `Switch to workspace: ‹name›` with the whole name (a tip that wraps rather than cuts, at most the whole-tip width). None is drawn while a menu, the arrow's list or a drag is open. The arrow and the + have their own tips under the same rule.

**How chips are fitted** (`fit_chips`). The room is the row's width less two controls and two gaps. Chips are drawn in order while they fit. All (the first) and the picked one are always drawn: when the picked one would not fit it takes the place of the last chip that would, and appears after the others. If All and the picked one do not fit together, the picked one's name is cut further, down to its icon and padding at the least. Nothing wraps and nothing is cut off at the row's end. The widths come from cached text measures, never from scanning rows.

## Colours

Seven, for the icon only. `accent-primary` is not one of them: orange means selected. Every one reads at 3:1 or better on `chip` and on `bg-raised` (the code tests it); the ratios below are measured on `chip` `#232429` and `bg-raised` `#1A1B1E`.

| Name | Hex | On `chip` | On `bg-raised` |
|---|---|---|---|
| Violet | `#C4A1FF` | 7.29:1 | 8.11:1 |
| Gold | `#E5B94B` | 8.39:1 | 9.33:1 |
| Teal | `#6BC1C1` | 7.39:1 | 8.22:1 |
| Blue | `#70AEFF` | 6.78:1 | 7.53:1 |
| Green | `#7EE787` | 10.08:1 | 11.21:1 |
| Pink | `#F472B6` | 5.85:1 | 6.50:1 |
| Coral | `#FFA198` | 7.97:1 | 8.86:1 |

## Icons

Ten, from the bundled icon font, listed in the dialog in this order, each with its name as a tip:

| Name | Glyph |
|---|---|
| Bolt | `zap` |
| Star | `star-full` |
| Folder | `folder` |
| Cloud | `cloud` |
| Tag | `tag` |
| Terminal | `terminal` |
| Target | `target` |
| Beaker | `beaker` |
| Globe | `globe` |
| Repository | `repo` |

## The arrow's list

A press on the arrow opens a panel at the pointer (and only while a repository is open and none is opening), moved to stay inside the window: `300` wide, `bg-chrome` fill, `chip-border` edge, `radius-popup`, the `popup` shadow, padded `6px`. Over it a backdrop takes any press, right press or scroll and closes the panel. Rows are `1px` apart:

- All, then every workspace in order. A row: its icon (the workspace's colour, or `text-secondary` on All), its name at `body` in `text-primary` on one line ending in `…`, then its number of rows at body − 2 (floor 10) in `text-muted`. The row is `radius-row`, padded `4px 8px`; hover fills it `bg-raised`; the picked one has the `bg-raised` fill and an `accent-primary` edge. A press picks it and closes the list.
- At the right of every row but All, a pencil (`edit`, `text-secondary`, padded `4px`, same hover): a press opens Edit workspace. All keeps the pencil's space empty so the counts line up. The pencil is the one control here that works while a repository opens.
- Rows scroll when they pass `460` tall; the last line does not scroll: `New workspace…` with an `add` glyph, which opens New workspace.
- While a repository opens the rows and `New workspace…` are disabled, hover and press do nothing.

## New workspace and Edit workspace

One dialog for both: a `460` card (`bg-sidebar`, `border` edge, `radius-dialog`, the `popup` shadow, `dialog-inset` padding, rows `12px` apart) centred on `scrim-dialog`. The heading is `New workspace` or `Edit workspace` at body + 2.

- `Name`: a labelled field (label `text-secondary`, 4.5 × the text size wide, `8px` before the field; the field is the TextField, padded `6px`, focused when the dialog opens, Enter submits). It takes at most 40 characters: more is dropped as it is typed.
- A line under the field when a name is refused, in `vcs-conflicted`: `Give it a name.`, `"All" is the whole list. Choose another name.` or `There is already a workspace called ‹name›.` It appears when the main button is pressed and goes with the next keystroke. The refusal keeps the dialog open.
- `Colour`: seven round buttons, 18 px, `6px` apart, filled with their colour. The chosen one has a 2 px `text-primary` ring; a hovered one a 1 px `text-secondary` ring. Tip: the colour's name (`Violet`, `Gold`, `Teal`, `Blue`, `Green`, `Pink`, `Coral`).
- `Icon`: ten square buttons, 24 px, `6px` apart, `chip` fill, `chip-border` edge, `radius-control`, the glyph at body + 1 in the colour chosen above, so it looks as the chip will. Hover fills `bg-raised`. The chosen one has a 2 px `text-primary` edge. Tip: the icon's name.
- Buttons, `8px` apart: the accent `Create` (`Save` when editing) then `Cancel`.
- A new workspace starts with the first colour and icon no other workspace uses.

## Rename row

Opened from a workspace row's menu (see Sidebar). Same card. Heading `Rename in ‹workspace›`, a `Name` field (40 characters at most), the note `Left empty, the row goes back to its folder's name. Nothing on disk is renamed.` in `text-secondary`, then accent `Save` and `Cancel`. The name belongs to that workspace only.

## Delete

Asked only when the workspace has rows; an empty one goes at once. The Dialog: heading `Delete ‹name›?`, no detail line, the note `Its list of ‹n› goes with it. Nothing on disk changes, and the repositories stay under All.`, then the accent `Delete` and `Cancel`. This is the confirm dialog's own card, 420 wide. Deleting the picked workspace picks All.

## Right-click menu on a chip

On a workspace's chip only; All has no menu. In this order: `Edit…`, `Move left` (greyed on the first workspace), `Move right` (greyed on the last), `Delete…`. It is the same context menu every other right-click opens.

## The tab strip follows the workspace

Picking a workspace makes the tab strip show its rows, whichever repositories they belong to, and a press on another repository's tab switches to it (see Tab). Picking one opens the row last in front. Coming back to a repository visited earlier in the session is a warm switch: its tabs, history, selections and half-written messages are put back as they were, nothing is reopened, and the tab in front is refreshed quietly, with no cover drawn. The repositories of the picked workspace are kept warm while it is picked. Only the first visit opens a repository in full.

## The window's title

`GitCthulhu | ‹workspace› | ‹repository› › ‹place›`: the picked workspace, the open repository, then the tab in front, by the user's own name for it when its folder is a row of the workspace, else by its folder's name. Under All it is `GitCthulhu | ‹repository› › ‹place›`; with nothing open, `GitCthulhu`. For the repository's own folder with no name of his the part after `›` is dropped. The chips take the place of the folder name and path that the title row showed, so the title, the tab's badge and the branch row say which repository is open, and the whole folder is in the tips of the sidebar row and the tab.

## Tokens

Grounds `chip` (chip, icon button), `bg-raised` (picked, hover), `bg-chrome` (the list), `bg-sidebar` (dialog card); edges `chip-border`, `accent-primary` (picked), `border`, `text-primary` (the chosen colour and icon); text `text-primary`, `text-secondary`, `text-muted` (greyed, counts), `vcs-conflicted` (the refusal); the seven workspace colours above; radii `radius-capsule` (chip, arrow, +), `radius-row` (list row), `radius-popup` (list), `radius-dialog` (card), `radius-control` (icon button), `radius-tooltip` (picker tips); sizes `MAX_CHIP` 180, list 300 by at most 460, swatch 18, icon button 24, chip gap 6, chip padding 8; shadow `popup`; glyphs as listed, plus `chevron-down`, `add`, `edit`, `list-flat`.

**What the consumer provides.** `app.sidebar.chips` (a `ChipRow` for All and each workspace: name, icon, colour, number of rows, picked), already ordered; whether a repository is opening; the window width, from `responsive`. The view draws and fits them: it never reads the workspaces' rows.

**Text.** Names are kept to 40 characters, trimmed; a workspace may not be called `All` (ignoring case) or share a name with another. A name too long for its place ends in `…` and its tip has the whole of it.

**Don't** colour a name, or use `accent-primary` as a workspace colour. Don't wrap a chip or let one push the arrow or the + out of the row. Don't give All a menu, a pencil or a Delete. Don't draw a tip over an open menu or list. Don't let the Delete question touch a repository, worktree, tab or pin: it only drops the list.

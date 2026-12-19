# Sidebar

The left column: the repositories the user has opened, and the worktrees he cares about, each in his own order. Hand-written from `gui_app/src/view/repositories.rs`, `gui_app/src/view/sidebar_worktrees.rs`, `gui_app/src/view/hover_row.rs` and the model in `gui_app/src/sidebar.rs`.

**Anatomy.** A column `repositories-column` wide (236 until it is dragged), full height, of two panes one above the other, `6px` apart, each on `bg-sidebar` with its own `hairline` `border` edge at `radius-pane` and its own scroll: **Repositories**, then **Worktrees**. The Repositories list is as tall as its rows, so a short one leaves no empty band. While Worktrees is open it is held to half the column, or to four rows where half is less; in a low window the Worktrees header and one of its rows come first. Folded, Worktrees is its header alone and a list that was held back grows as far as its rows need. That waits until the pointer leaves the header, as a browser's tabs wait before they resize: a second press in the same place always unfolds the section, and never lands on a repository that slid under the pointer. Unfolding waits the same way, unless the list would leave the section no row to show. Folded, Repositories is its header alone and Worktrees takes the height. A filter changes neither height. Rows, header and filter share one `8px` inset. Unpinned, the column folds to a 40 px rail of badges (24 px, no grips, no counts, a press opens) and the rail's button shows the same column over the window with the `drawer` shadow and an `accent-primary` edge on each pane.

**Width.** The pinned column ends in a 5 px strip. At rest the strip is empty; under the pointer it fills with `chip-border` and the pointer is the sideways resize arrow; held, it is `accent-primary`. Dragging it sizes the column between 200 and 480 px, and never to more than two fifths of the window. The Explorer keeps its width, so the graph gives or takes the room, for as long as the Explorer is between 16% and 36% of what is right of the column (its own bounds, see Layout); at a bound it gives or takes too. While the strip is held no row or tab lights and none shows its tip. Below a 500 px window the 200 px minimum wins over the two fifths. A window too narrow for the chosen width draws the column smaller and gives the width back when it grows. A double click restores 236. The width is remembered; the flyout uses it too. Rows stay one height at every width: a wider column shows more of a name, it never wraps one.

**Section header.** A band at `radius-row`, two fifths of the way from `bg-raised` to `border` (`#222225`; the Explorer's groups and the Changes sections have the same one): a fold button (`chevron-right` closed, `chevron-down` open in `text-muted`, the title in semibold `text-primary`, its count in `text-muted`, title and count at body − 2, floor 10), then the section's buttons `4px` apart. The whole band folds the section; hover fills the fold button with `border`.

**Group header.** A group inside a section (a kind, Pinned, Open in ‹repository›, Other, Hidden) has no band, so the two levels are never alike: the same fold button `6px` in from the section's edge, its title in `text-secondary`, hover fills it with `bg-raised`. Its rows hang from a `hairline` guide line in `chip-border` under the middle of its chevron, `2px` to the right of the line: the line shows the level, so the step is small. Repositories has `add` (Open a repository…) and `pin` or `pinned` (Pin as a column, Unpin: fold to a rail). Worktrees has `add` (New worktree…) and the sort control. The Worktrees count is the open repository's shown and hidden worktrees together. With no repository open, Worktrees has no header and shows Pinned alone.

## Repositories

A filter field under the header (`bg-app` fill, `chip-border` edge, `radius-control`, a `search` glyph in `text-muted`) with the sort control beside it, then the rows `2px` apart.

**A repository row.** `repository-row` 40 tall, `radius-item`, padded `6px`; left to right, `6px` apart:

- the grip: `gripper` in a 12 px slot, `text-muted`, `text-secondary` while the pointer is on the row; tip `Drag to reorder`;
- the badge, 24 px (`repository-tile`), `radius-tile`, `chip` fill, `chip-border` edge, two letters in bold at body − 2 (floor 9), `text-primary`. The letters are the first letters of the first two parts of the name, a part being a run of letters and digits (`ISL-Backend` is IB, `gd-forkbridge` GF, `ISL.Azure.Infrastructure` IA); a one-part name gives its first two letters (`Backend` is BA, `t3code` T3). Capitals. Two names may give the same letters: they are told apart by their names;
- the labels, `8px` after the badge. The name at `body`, one line, `text-primary`. Under it the second line in `mono` at body − 2 (floor 10), `text-muted`: the branch checked out in the repository's own folder, `(detached)`, or, when its branch cannot be read (not yet read, missing folder, a `.git` that is a file), the folder it lives in. The tip on the badge and on both lines is the whole path and, under it, the whole branch;
- the worktree count at the right of the second line: `worktree` glyph and a number, `text-muted`, body − 2. Shown only above one; tip `8 worktrees`.

**The open repository** has a `bg-raised` fill and an `accent-primary` edge, its badge filled `accent-primary` with `on-accent` letters, its name semibold in `accent-primary`. It has no `×`, and a click on it does nothing.

**Hover** fills any other row with `bg-raised`, brightens the grip, and shows `×` (`close`, body − 2 at least 10, `text-muted`, `2px 4px`; its own hover fills it with `border`) at the right of the name line. A press on `×` forgets the repository, after a question when something would be lost (see below). Nothing on disk changes either way. A press anywhere else on the row opens the repository.

**Tips.** Every tip is the Tooltip, under its target. None is drawn while a menu or a drag is on.

**The sort control.** A quiet button, `Manual` or `A–Z`, saved. In A–Z the rows are drawn by name, ignoring case, and the saved manual order is kept for when he switches back. Rows drag in Manual only, and only while the filter is empty; otherwise the grips are drawn at 40 % and their tip says why: `Sorted A–Z: switch to Manual to reorder` or `Clear the filter to reorder`. A press on a row then only opens it. An empty list says `Repositories you open appear here.`; a filter with no match says `No repository matches.` The filter matches every typed term anywhere in the path, ignoring case.

## Groups by kind

Under All, with grouping on (it starts on), and in a workspace he has grouped (it starts off), the list is in groups, one per kind that has a repository, in this fixed order: Backend, Frontend, Mobile, Integration, Infrastructure, Analytics, Harness, Tools, Vaults, Other. A group is a group header (above), as in Worktrees: the kind in capitals in semibold and the number of its rows after it, so `BACKEND  2`. **Backend and Frontend split by organisation.** A Backend or Frontend group whose repositories do not all have the same organisation (no organisation counts as one value) is drawn as one group per organisation, `BACKEND · ISL`, `BACKEND · QWK`, and `BACKEND` alone for those with none, last; each is foldable and its fold is saved with the kind folds. Other kinds never split, and a group of one organisation keeps its plain kind title. The tab strip's groups use the same labels (see Tab). Each group folds, and the folds are saved. Within a group the rows keep his order, or A–Z when sorted. A drag lands within its own group: letting go on a row of another group moves nothing, and the way to move a row to another group is to change its kind. `Move up`, `Move down` and `Move to top` step among the rows of the same kind. While the filter has text every group with a match is drawn open, whatever was saved, and a group with no match is not drawn; the counts are of the rows shown. **A workspace** has its own choice and its own folds, saved with it: grouping QISL changes neither All nor another workspace, and a kind folded under All is open there. Its rows group by the kind and organisation of the repository each belongs to, with the same titles, order, split and drag rules.

- **Group by kind.** The sort control is a quiet button whose face says the order in force (`Manual` or `A–Z`); a press opens a menu of `Manual`, `A–Z` and `Group by kind`, the choices in force ticked. Grouping turns off and on with its item and is saved, for the list on screen: All's, or the picked workspace's.
- **Kind…** in the menu of a repository row, a workspace row or a tab opens the Ctrl+P window titled `Which kind is ‹name›?`: `Automatic (‹kind›)` first, naming what the names say, then the ten kinds in order; the current one is marked. A choice moves the row to its group at once and is saved for that repository; `Automatic` drops the choice. Forgetting the repository drops it too.
- **Organisation…** is offered in the menu of a Backend or Frontend repository's row, of a workspace's row of it and of every tab of it, and nowhere else. It opens the Ctrl+P window titled `Which organisation is ‹name›?`: `Automatic (‹detected›)` first when one is detected, then every organisation in use, then `None`; a typed name not listed offers `New: ‹typed›`. A choice (a name, or none) is saved for the repository and regroups the sidebar and the strip at once; `Automatic` drops it. An organisation is detected from the repository's own folder name only (`ISL-Backend` and `ISL-Frontend` give ISL; `Backend` gives none, and is tagged QWK by hand once). An older build that loads the settings file and saves it again drops the organisation choices.

**How a repository is classified**, from names alone, so it never reads a file: the words of its folder's name and of the folder it sits in (split at anything but a letter or digit, at a change from lower to upper case, and before the last capital of a run of capitals, so `SFAPlusReactNative` is sfa, plus, react, native) are matched whole, ignoring case, against each kind's own words, and the first kind in the order above that one of them names wins (`Tools\gd-sql-prompt` is Tools by `tools` and `prompt`). Failing that, the names at the repository's top level (at most 200, only the names): `.obsidian` is Vaults, `Cargo.toml` is Tools, and a file name's words count as above (`Dundas.BI.slnx` is Analytics). Failing that, Other. A kind he chose always wins over this.

## A picked workspace

With a workspace picked (see WorkspaceChips; in the code a "working set") the first section shows that workspace's rows in place of the repositories. Everything else is the Repositories section above: the same band, filter, sort control, row height, grip, tips, rail and flyout (their rows are the workspace's, and a press opens one as a click does). The Worktrees section does not change, and Pinned stays whichever workspace is picked.

- **Header.** The workspace's name in capitals stands where `REPOSITORIES` does, semibold, with the number of rows after it, cut with `…` to the room the band leaves; when it is cut, the tip has the whole name. `add` has the tip `Add to ‹name›…` and opens the Ctrl+P window titled `Add a repository or a worktree`, on every listed repository and every worktree of each, without what is already in the workspace (`Open another folder…` is its last entry); a pick adds the row at the end and opens nothing. The pin button is the same.
- **Filter.** The hint is `Filter ‹name›`, cut to fit. It matches every typed term against the name shown, the folder and the branch, ignoring case. The sort control is the same one, shared by All and every workspace: A–Z goes by the names shown.
- **Empty.** `Nothing here yet. Add a repository or a worktree with +.` in `text-muted` at body − 2. A filter with no match says `No repository matches.`
- **Two kinds of row**, one row height, badge and grip as a repository row. Both show the user's own name for the row, or else the folder's; the badge is the letters of the repository the row belongs to, not of its name.

| | A whole repository | One worktree |
|---|---|---|
| Second line | the branch of its own folder, `(detached)`, or the folder it lives in when the branch cannot be read | the worktree's branch, or nothing when it cannot be read |
| Count | `worktree` and a number above one, as under All | none |
| Tip | the whole path and the branch | the same |

- **Outline.** At most one row has the `bg-raised` fill, the `accent-primary` edge, the accent badge and the semibold accent name: the row whose folder is the tab in front, else the whole-repository row of the open repository. A click on it does nothing. It has the `×` too.
- **A missing row** (a worktree git no longer lists) is drawn as a missing pin is: badge, name and line `text-muted`, `missing` in place of the branch, the tip its folder and `missing`. A click does nothing; `×` and the menu still work.
- **Hover** fills the row with `bg-raised`, brightens the grip and shows `×` at the right of the name line. Here `×` takes the row out of this workspace at once, without asking, and changes nothing on disk. It is shown on the outlined row as well. Forget exists only under All.
- **Order.** Each workspace has its own order, dragged by the grip as the repositories are, with the same rules: no drag while sorted A–Z or filtered (the grips are drawn at 40 % and say why), the same landing line, a drop within the list. Nothing dragged here changes the order under All.

## Worktrees

Four groups, each under a group header (title in semibold, the group's count after it), drawn only when it has rows:

| Group | Holds | Starts |
|---|---|---|
| `Pinned` | Worktrees he starred, from any repository, in his order | open |
| `Open in ‹repository›` | The open repository's worktrees that have a tab and are not pinned | open |
| `Other` | The open repository's worktrees with no tab, not pinned, not hidden | folded |
| `Hidden` | The open repository's hidden worktrees | folded |

Folding is saved, and a fold never moves the scroll offset.

**A worktree row.** `repository-row` 40 tall, `radius-item`, padded `6px`; left to right, `6px` apart:

- the grip, as on a repository row;
- in Pinned only, the star's 20 px slot: `star-full` in `accent-primary`, a press unpins (tip `Unpin`). Any other row keeps no slot for it, so its name starts right after the grip;
- in Pinned only, the badge of the worktree's repository, as on its repository row, with that repository's folder as its tip;
- the labels. The name line: a `circle-filled` dot in `text-muted` when the worktree has a tab (so open does not rest on a shade), the folder's name at `body` (`text-primary` with a tab or in front, `text-secondary` without), and a `Default` tag at the right (body − 3, floor 10, `text-muted` on a `chip-border` edge, `radius-tag`) on a repository's main worktree, the one git calls main, which is not always the folder the repository was opened from. Under it the branch at body − 2 (floor 10). For a worktree of the open repository the branch takes the worktree's own colour (`worktree-0` to `worktree-9`, the same as its tab and Explorer row); for a pinned worktree of another repository it is `text-secondary`, because the colours tell one repository's worktrees apart and mean nothing across repositories. The tip is the whole folder and the branch;
- under the pointer, at the right of the branch's line, clear of `Default`: on a row that is not pinned the star, `star-empty` in `text-muted`, a press pins (tip `Pin`); then the eye: `eye-closed` hides the worktree (tip `Hide`); in Hidden it is `eye` and shows it again (tip `Show`). A pinned worktree of another repository has no eye: hiding belongs to the open repository.

**The worktree in front** (the one whose tab is selected) has the `bg-raised` fill and the `accent-primary` edge, as the open repository has; hover fills any other row with `bg-raised`. A pinned worktree whose folder is gone is drawn with name and branch line `text-muted`, `missing` in place of the branch; its star still unpins it.

**A press** on a row opens that worktree's tab, or brings it to the front; for a pinned worktree of another repository it opens that repository first, with that tab in front. The star and the eye take their own presses. Pinned and hidden exclude each other: pinning shows, hiding unpins. Hiding closes no tab and changes nothing on disk, and a hidden worktree is left out of Other, the Explorer's Worktrees group and the tab picker, but stays in the history graph. A worktree sort control (`Manual` or `A–Z`) sits in the header beside `add` and sorts the open repository's three groups; Pinned is always manual. In A–Z their grips are drawn at 40 % with the tip `Sorted A–Z: switch to Manual to reorder`.

## Dragging

The grip says a row can be dragged; the whole row is the handle. A press anywhere but the star, the eye or `×` takes the row. The pointer is the pointing hand at rest and on a press, since most presses are a click that opens the row, and the grabbing hand over its list once the row is carried off its place. Windows has no grab hand of its own: the windowing library shows the four-way move arrow there, which is why it is not used at rest.

- **The carried row** dims: badge fill and letters, name and second line all go to `text-muted`. It stays where it is; nothing follows the pointer.
- **The landing line** is `accent-primary`, 6 px high with round ends, centred on the gap under the row under the pointer when it came from above, over it when it came from below. It takes the gap and the rows' bare edges, clear of their text at every size but the largest. Between the Explorer's worktree rows, which touch, it is 4 px. In the tab strip it is upright, 6 px wide, on the tab's left or right edge, and a tab lands within its own group (a pinned tab reorders the pins). Rows never move during a drag.
- **Drop** by letting go on a row: the carried row takes that row's place and the order is saved. Letting go outside the list, or on its own place, moves nothing. A press and release without leaving the row is a click and does what a click does.
- **What a list is.** Four kinds of list drag: the repositories; each workspace's rows; Pinned; and a repository's worktrees, which one order serves in Open, Other and Hidden, the tab strip and the Explorer's Worktrees group. A row lands within its own group: leaving the group drops nothing, and under All a repository stays within its kind (see Repositories by kind). While a drag is on, no row lights, shows its hover layer or its tip.
- **Long lists.** The list does not scroll itself during a drag; the wheel works, and `Move up`, `Move down` and `Move to top` in the right-click menu cover the long hauls.

## Right-click menus

- A **repository** row, under All: `Move up`, `Move down`, `Move to top` (greyed unless the list can reorder), `Add to workspace…`, `Kind…`, `Organisation…` (Backend and Frontend only), `Forget` (greyed on the open repository).
- A **workspace** row, in the sidebar or as a tab of a repository that is not in front: `Pin` or `Unpin` (a pin is of any repository, and the tab moves to the pinned row), the three moves (greyed as above), `Rename in ‹workspace›…`, `Remove from ‹workspace›`, `Add to workspace…`, `Open folder`, `Copy path`, `Kind…`, `Organisation…` (Backend and Frontend only). No Forget. Rename opens a one-field dialog (see WorkspaceChips); left empty, the row goes back to its folder's name.
- A **worktree** row, in the sidebar, a tab or the Explorer: `Open in tab`, `New worktree…`, `Open folder`, `Copy path`, `Copy branch '‹name›'`, `Remove worktree…` (greyed on the main worktree), `Pin` or `Unpin`, `Hide` or `Show`, the three moves, then `Add to workspace…`. The moves reorder the pins on a Pinned row and the repository's order anywhere else. A pinned worktree of another repository gets only `Pin`/`Unpin`, the moves, `Add to workspace…`, `Open folder` and `Copy path`: nothing in the menu can reach into a repository that is not open.

`Add to workspace…` opens the Ctrl+P window titled `Add to which workspace?`, on the workspaces that do not have the row yet, with `New workspace…` last. A pick files the row at the end and opens nothing; a new workspace made from here is not picked.

## Forget

Forgetting a repository also drops the order, hidden marks, pins and workspace rows he arranged for it, so a row with something to lose asks first, in a Dialog: heading `Forget ‹name›?`, the repository's folder in `mono` under it, a note naming only the parts that exist, then the accent `Forget` and `Cancel`. The note is `Its worktree order, 2 hidden marks and 1 pin go with it. Nothing on disk changes.` (a workspace row is `1 workspace row`, `2 workspace rows`): parts in the order worktree order, hidden marks, pins, workspace rows; a count with its noun (`1 pin`, `2 pins`); a comma between parts and `and` before the last; the verb `goes` only for one singular part, `go` otherwise. With nothing arranged it forgets at once.

## Tokens

Grounds `bg-sidebar` (column), the header fill (section bands), `bg-raised` (hover, the open row, the worktree in front), `bg-app` (the filter field); edges `border`, `chip-border`, `accent-primary` (open, in front); text `text-primary`, `text-secondary`, `text-muted`, `on-accent`; fills `chip` (badge), `accent-primary` (open badge, star, landing line); radii `radius-item` (rows), `radius-tile` (badge), `radius-row` (bands), `radius-tag` (`Default`), `radius-control` (field, `×`, star, eye); sizes `repositories-column` 236, `repository-row` 40, `repository-tile` 24, grip 12, inset 8, landing line 6; glyphs `gripper`, `star-full`, `star-empty`, `eye`, `eye-closed`, `worktree`, `circle-filled`, `close`, `chevron-right`, `chevron-down`; `drawer` for the rail's flyout.

**What the consumer provides.** The model in `sidebar.rs` (repository rows with badge, second line and count; worktree rows with their group facts), already ordered and grouped: the view only draws it, and no row walks the tabs or the worktree list to learn about itself.

**Text.** A name or branch too long for its line ends in `…` and the row's tip has the whole of it. The eye and `×` sit on a patch of the row's own `bg-raised`, so they cover the end of a long text and never write over it. Paths are shown with backslashes on Windows, whichever way git spells them.

**Don't** show a cut name without `…` and without a tip. Don't float a copy of the row under the pointer during a drag. Don't size the column by a share of the window, or wrap a name to fit it. Don't let a drag move a worktree between groups (the star pins). Don't colour a pinned worktree of another repository with the open repository's worktree colours.

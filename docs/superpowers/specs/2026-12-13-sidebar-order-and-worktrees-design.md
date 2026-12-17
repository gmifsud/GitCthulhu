---
summary: "Sidebar: repositories and worktrees in his own order"
status: pending
type: note
word_count: 4163
language: en
---
# Sidebar: repositories and worktrees in his own order

Requested by grego on 2026-12-13, with a mock-up
([`docs/analysis/img/2026-12-13-sidebar-mockup.png`](../../analysis/img/2026-12-13-sidebar-mockup.png), a
generated image: the direction, not a pixel specification):

> I need to /agentic-council:visual-audit of the repository area and the worktree area for now. I want both
> areas allow for a drag and drop to change the order og the repo / worktree manually. I want to arrive to an
> interface like the one shown in the last image

The audit is [`docs/analysis/2026-12-13-sidebar-visual-audit.md`](../../analysis/2026-12-13-sidebar-visual-audit.md);
its finding numbers (R1, W3…) are used below.

His calls, 2026-12-13:

- **Scope:** this round is the mock-up's sidebar. The workspace drop-down and the group chips come later, as a
  design of their own.
- **Pinned worktrees come from any repository** and stay in view whichever repository is open.
- **The crossed-out eye hides a worktree from the lists only.** It stays in the history graph.

He was shown a sketch of the sidebar and the list of proposals in "Calls made while writing" and answered only
the eye question. **He approved this document on 2026-12-14 ("Approve, plan it"), including the calls listed
near the end.**

## Why

grego has 11 repositories listed and, on `D:\Repos\Backend`, 51 worktrees. The handful he is working in this
week are lost among the rest: repositories sit in the order he happened to add them, worktrees in git's order,
and tabs in the order he happened to open them. (Our reading, put to him and not corrected.)

Two facts shape the work:

- Repositories can already be dragged into order, by their letter badge (`0d5f3a1`, 2026-11-09). Nothing on
  screen says so, and he asked for the feature a month after it was built.
- Which tabs a repository has open, and their order, is already saved and restored
  (`AppSettings::workspace_tabs`), with one limit: the repository's own folder is always put back as the first
  tab (`GitApp::new` creates it, `continue_tab_restore` skips it and appends the rest). Only the drag is
  missing, and that limit has to go.

## Goals

- Repositories, pinned worktrees, a repository's worktrees and the tabs can each be put in order by dragging,
  and the order survives a restart.
- It is plain at a glance that rows can be dragged.
- The worktrees he cares about are in one short list that does not change when he switches repository.
- The worktrees he does not care about can be put out of sight without removing them from disk.
- The sidebar reads like the mock-up: grip, badge, name over branch, worktree count; pin star, "Default" badge,
  eye.

## Non-goals

- Workspaces (the "WORKSPACE:" drop-down) and group chips.
- Hiding a worktree's pill, lines or working changes from the history graph.
- A row that floats under the pointer during a drag; scrolling a list by dragging to its edge.
- Dragging a worktree between groups (pinning by drag). The star pins.
- The mock-up's "5 Repos, 8 Worktrees" summary line and its per-repository rows inside the Worktrees section:
  the repository rows above already carry the count.
- Turning the tab strip's `+` list into a pop-up (audit W4); resizing the sidebar column.
- Any change to what the Explorer's worktree rows do on a click (inspect) or a double-click (open).

## Anti-goals

- A drag sends a message per pointer move, or the window is slower with the new section than without it
  (ADR 0007).
- An order, pin or hidden mark is lost on restart, on switching repository, or when a worktree is added or
  removed outside GitCthulhu.
- Hiding or unpinning touches anything on disk. Only "Remove worktree…" does, as today.
- Reading a branch or a count for a repository that is not open starts a git process, blocks the window, or
  reads outside that repository's own `.git` folder.
- A plain click on a row stops opening it because the row can now be dragged.

## What grego sees

The left column, pinned (236 px, as today). Folded to a rail it is as today, with the new badges; the flyout
from the rail shows the same two sections.

```
REPOSITORIES 11                       [+] [pin]
[ Filter repositories         ] [Manual ▾]
⠿ [IB] ISL-Backend                          ← open: orange outline
       feature/24727-MTL-Fuel…          ⑂ 8
⠿ [IF] ISL-Frontend                      ×  ← × on hover only
       feature-ui                       ⑂ 2
⠿ [IN] Integration
       main
…
WORKTREES 8                               [+]
▾ Pinned                                    ← any repository; always in view
⠿ ★ [IB] ISL-Backend              [Default]
         feature/24727-MTL-Fuel…
⠿ ★ [IF] ISL-Frontend             [Default]
         feature-ui
▾ Open in ISL-Backend                       ← has a tab, not pinned
⠿ ☆ eyesel-cim-wolt-integration          👁
     wip/eyesel-cim-wolt-integration
⠿ ☆ qisl-platform-isl-aggregate
     feature/qisl-platform-isl-aggregate
▸ Other 4                                   ← no tab, not pinned, not hidden
▸ Hidden 2
```

### Repository rows

- **Grip** (Codicons `gripper`) at the left edge of every row: muted, brighter on hover, tip "Drag to
  reorder". (R1)
- **Badge:** two letters, so four "I" squares stop looking alike (R3). Taken from the name's parts:
  `ISL-Backend` → IB, `gd-forkbridge` → GF, `ISL.Azure.Infrastructure` → IA; a one-word name gives its first
  two letters (`Backend` → BA, `t3code` → T3). The open repository's badge is filled orange, as today.
- **Name**, one line. **Second line:** the branch checked out in the repository's own folder, or `(detached)`;
  the folder path when the branch cannot be read. The full path is in the hover tip. (R4)
- **Worktree count** at the right of the second line: the worktree mark and a number, tip "8 worktrees". Shown
  only when there is more than one.
- **`×`** (forget) appears on the hovered row only, never on the open one (R6). Forgetting now also drops what
  he arranged for that repository, so it asks first when there is something to lose: "Forget ISL-Backend? Its
  worktree order, 2 hidden marks and 1 pin go with it. Nothing on disk changes." With nothing arranged it
  forgets at once, as today.
- **Hover** lights the whole row, the same shape as the selection outline. (R5)
- The header, the filter box and the rows share one 8 px left inset. (R8)
- A click anywhere on a row opens the repository, as a click on its name does today.

### The sort control

Beside the filter box: **Manual** or **A–Z**, saved. In A–Z the list is drawn by name and the saved manual
order is kept untouched for when he switches back. Rows can be dragged in Manual only, and only while the
filter box is empty; otherwise the grips are dimmed and their tip says why ("Sorted A–Z: switch to Manual to
reorder", "Clear the filter to reorder").

The Worktrees section has the same control, for the repository's own order (not for Pinned, which is always
manual).

### The Worktrees section

Under Repositories, in the same column. Its header shows the open repository's worktree count and the existing
"New worktree…" button. Both section headers fold, on the band the Explorer's group headers use
(`section_header_band_style`).

Four groups, each foldable, drawn only when it has rows:

| Group | Holds | Starts |
|---|---|---|
| **Pinned** | Worktrees he starred, from any repository, in his order | open |
| **Open in ‹repository›** | The open repository's worktrees that have a tab and are not pinned | open |
| **Other N** | The open repository's worktrees with no tab, not pinned, not hidden | folded |
| **Hidden N** | The open repository's hidden worktrees | folded |

A worktree row:

- **Grip**, as on a repository row.
- **Star:** filled when pinned; an outline on hover when not. A click pins or unpins.
- **Repository badge**, in Pinned only: the row's repository, drawn as on its repository row.
- **Name** over **branch**. For a worktree of the open repository the branch is in the worktree's own colour,
  as on its tab and in the Explorer. For a pinned worktree of another repository it is in the secondary text
  colour: the colours tell one repository's worktrees apart and mean nothing across repositories.
- **"Default"** on a repository's main worktree: the one git itself calls main (`Worktree::is_main`), which the
  Explorer tags "main" today; the Explorer's tag changes to match. This is not always the folder the
  repository was opened from: a linked worktree can be opened as a repository of its own.
- **Eye**, on hover: hides the worktree. In Hidden it is the open eye and shows it again.
- **A dot** before the name when the worktree has a tab, so open and closed do not rely on a shade (W6). The
  worktree in front has the orange outline.
- A pinned worktree whose folder is gone is drawn muted with "missing" in place of its branch; its star still
  unpins it.

**A click** on a row opens that worktree's tab, or brings it to the front. For a pinned worktree of another
repository it opens that repository first, with that worktree's tab in front.

**Right-click** gives the worktree menu that tabs and Explorer rows have today, plus: Pin / Unpin, Hide /
Show, Move up, Move down, Move to top. Repository rows get Move up, Move down, Move to top and Forget. These
are also the way to reorder without a mouse drag. The same additions appear wherever the worktree menu opens.

### Pinned and hidden

- Pins are one list for the whole app, saved, in his order. Hidden marks belong to a repository.
- A worktree is never both: pinning a hidden worktree shows it; hiding a pinned one unpins it.
- Hiding takes a worktree out of the sidebar's other groups, the Explorer's Worktrees group and the tab
  strip's `+` list. The Explorer's group header counts what it shows and says how many it leaves out ("6 · 2
  hidden"). An open tab stays open; hiding closes nothing.
- A worktree git no longer lists drops out of the saved order and the hidden marks the next time that
  repository's worktree list is read. A pin stays (shown as missing) until he unpins it, because a pin's
  repository may simply not have been opened yet.
- Forgetting a repository drops its order, its hidden marks and its pins.

### Order

- **Repositories:** the saved list, as today.
- **Pinned:** its own saved order.
- **A repository's worktrees:** one saved order per repository. The sidebar's Open, Other and Hidden groups,
  the Explorer's Worktrees group, the `+` list **and the tabs** all follow it. A worktree not yet in the saved
  order (new, or never ordered) comes after the ordered ones, in git's order. A newly opened tab therefore
  appears at its worktree's place, not at the end of the strip.
- Dragging a tab in the strip, or a row in the Explorer's Worktrees group, moves that worktree in the same
  order: there is one order, and every list is a view of it.
- In A–Z the lists are drawn by folder name; tabs follow that too.
- `workspace_tabs` goes on saying which tabs are open and which is in front. Their order on screen is the
  repository's worktree order, so the tab restore no longer decides it.
- A repository's own folder always gets a tab when the repository is opened, as today, wherever the order puts
  it. If he closed that tab, it is back the next time the repository is opened.

### Dragging

- Press a row (anywhere but its star, eye or `×`) and move onto another row of the same list. The carried row
  dims: badge, name and second line go to the muted colour (R2). An orange line 6 px high with round ends shows
  where it will land: after the row under the pointer when coming from above, before it when coming from below.
- Let go on a row to drop. Let go outside the list, or back on the row's own place, and nothing moves.
- A press and release without leaving the row is a click.
- A list longer than its box does not scroll by itself during a drag; the wheel works, and the menu's Move
  items cover the long hauls.
- The pointer shows a grabbing hand over the list for the length of the drag.

## How the drag is tracked

As the repository drag is today (`RepositoryDrag` in `gui_app/src/app.rs`, `view/repositories.rs`), made into
one mechanism for the four lists:

- A press on a row sends one message naming the list and the row.
- Only while a drag is on, each row of that same list reports the pointer **entering** it (`mouse_area`'s
  `on_enter`), and the list reports the pointer leaving it. These are one message per row crossed, never one per
  pointer move.
- The release is the existing `PointerReleased`, which already ends every other drag.
- State lives in `GitApp` and changes only in `update` (ADR 0002).

No subscription to pointer moves is added, so ADR 0007 holds without a new exception.

## What is saved

In `core_domain::AppSettings`, written through the existing settings path (`SettingsSaver`,
`app::startup::merge_window_settings`, `config_adapter`):

- the repositories' sort (Manual or A–Z), and the worktrees' sort;
- the pinned worktrees, in order: each the repository it belongs to and its folder;
- per repository: the worktree order and the hidden worktrees (folders);
- which sidebar sections and groups are folded.

`recent_repositories` and `workspace_tabs` stay as they are; the tabs saved in `workspace_tabs` are simply in
the new order. Every new field is absent from an old settings file and must load as "nothing pinned, nothing
hidden, git's order, Manual". A new field is silently dropped on save unless it is carried in three places:
`merge_window_settings`, which copies fields by name; `config_adapter`'s `AppSettingsDto`; and that type's two
`From` conversions (`AppSettings` itself has no serde).

Paths are compared with `core_domain::same_repository_path`, as the existing lists are.

## What is read for repositories that are not open

The branch and worktree count on a repository row, and the branch of a pinned worktree of another repository,
come from a new port in `core_domain`, implemented in `git_adapter` and handed to the window by the composition
root as the openers are (`gui_app/src/lib.rs`), so that `gui_app` still names no adapter (ADR 0001).

- It reads files only: no git process (each costs 90–150 ms here). For a repository folder: `.git/HEAD` for
  the branch, and the entries of `.git/worktrees/` for the count and for each linked worktree's folder and
  branch.
- It reads only inside the listed repository's own `.git` folder. It never follows a `gitdir:` pointer, and
  skips a `.git` that is a file or a link (the row then shows the folder path and no count). A repository
  listed in GitCthulhu must not be able to make it read elsewhere by what its files say. One known cost: a
  linked worktree that was opened as a repository of its own has a `.git` file, so its row, and pins belonging
  to it, show no branch until it is open. Accepted.
- The window is rebuilt from scratch when a repository is opened (`RepositoryOpened` does
  `*self = Self::new(…)` and carries each keeper across by hand). The port's handle, the answers already read
  and any sidebar state that is not in the settings must be carried across there too, or they reset on every
  switch.
- It runs off the window's thread, for all listed repositories and pins in one go, and its answer arrives as
  one message. A folder that is missing or slow never holds up the window: its row shows the folder path until
  the answer comes, and after a failure.
- It runs at start, after a repository is opened or switched to, after a worktree is created or removed, and
  on the existing Refresh. The open repository's own row is drawn from what is already loaded, not from this
  read. Between those moments a closed repository's branch can be stale; that is accepted.

## The tab strip and the Explorer

Both stay. Changes:

- Tabs can be dragged, and follow the repository's worktree order.
- The first tab stops meaning "the repository". `workspace_path` already holds the repository's folder;
  everything that needs the repository must come from that, and the session on the repository's own folder
  must be found by its folder, never by its place. What reads the first tab today:
  - `GitApp::repository_root()` (the activity log's key and more);
  - the parked-workspace key (`ParkedWorkspace::key`);
  - `take_back`, which hands the re-opened repository's adapter and first status to `sessions.first_mut()` and
    marks the rest to load when shown. **This one is dangerous:** with tabs in another order, a linked
    worktree's tab would be given the repository's adapter and run git in the wrong folder;
  - `drop_repository`, and the Repositories column's and the rail's "current" (`view/repositories.rs`).
- The first tab can already be closed today (`CloseWorktreeTab(0)`), after which `repository_root()` names a
  linked worktree: activity and parked entries may already sit under a worktree's key, and `take_back` may
  already hand the adapter to the wrong tab. Start with a test that shows whether it does; this work fixes it
  either way.
- `workspace_path` is `None` in the test constructors (`GitApp::with_repo`) while sessions exist, and about
  fifteen tests call `repository_root()`: it needs a fallback, or those tests a path.
- A tab's hover tip is not drawn while a menu is open (W3).
- The strip's sideways scroll bar is drawn only when the tabs do not fit (W5).
- Branch text in a worktree's colour must pass 4.5:1 on every fill it is drawn on (W7). Two changes get there:
  an inactive tab is filled with the sidebar's background (`bg_sidebar`, #111214) instead of the chip fill;
  and the palette's purple goes from #A855F7 to #B46CF8, because the active tab, a hovered tab and a hovered
  sidebar row are filled with `bg_raised` (#1A1B1E), where the old purple is 4.3:1. After both, the lowest
  pairing is blue on `bg_raised` at 4.7:1. The purple changes everywhere it is used (tabs, Explorer, pills,
  graph lines) and in the design export.
- The Explorer's Worktrees group follows the order, leaves hidden worktrees out, can be dragged, and tags the
  repository's own folder "Default".

## Constraints

- ADR 0001, 0002: `gui_app` depends on `core_domain` and iced only; state changes only in `update`; the rules
  for order, pins and hidden marks (merging a saved order with git's list, pin and hide excluding each other,
  forgetting) are `core_domain` functions with their own tests.
- ADR 0007: `view` is O(visible). The sidebar is rebuilt with every message, so its groups (which worktree is
  in which group, in which order) are worked out in `update` when the worktree list, the tabs, the pins or the
  settings change, and `view` only draws them. The worktree list is put in order once, when it arrives or the
  order changes, so that the Explorer, the `+` list and the sidebar need no sorting of their own. No row may
  scan the tabs or the list to find out about itself. Rows this work touches break that rule today and are
  put right with it: the Explorer's worktree row scans the tabs (`explorer.rs`, `worktree_row`), a tab scans
  the worktree list twice (`tabs.rs`), and `WorktreeInks::for_catalogue` sorts inside `view` in three places.
  The `perf_harness` "before" figure includes them.
- iced 0.13, no new crates. A `button` keeps a press to itself, which is why the badge alone is the handle
  today: making the whole row both draggable and lit on hover needs care (see "Left to the builder").
- iced keeps widget state by position in the tree: folding a group or starting a drag must not reset the
  sidebar's scroll position or the filter box's cursor.
- `WorktreeInks` gives a worktree its colour from its path, so reordering changes no colour.
- British English, sentence case.
- Other sessions edit `gui_app/src/app.rs`, `core_domain/src/model.rs` and the settings code: re-read before
  each edit, commit only our files by path, never stash or reset.

## Approaches

1. **Rows report the pointer entering them, only while a drag is on** (chosen; grego left the how to us). The
   existing repository drag, shared by four lists. No message per pointer move; copes with rows of uneven
   height. Nothing follows the pointer, and a long list does not scroll itself during a drag.
2. **Follow the pointer while dragging.** A message per move for the length of the drag, as for the terminal
   edge and the history columns. Buys a floating row and edge scrolling, at the price of rebuilding the whole
   window at pointer rate during every drag, on the repositories where a rebuild costs most. Kept in reserve
   should approach 1 feel dead in the hand.
3. **A purpose-built list widget** that tracks the drag inside itself and sends one message on the drop. The
   best feel at no rebuild cost, but a large piece of hand-written widget code to carry across the iced 0.14
   upgrade. Set aside.

## Left to the builder

- How a whole row starts a drag, opens on a plain click and lights on hover, given that an iced 0.13 `button`
  takes the press. The row's star, eye and `×` must still take their own clicks.
- The names and shapes of the new settings fields, the port and the messages; the file split (the Worktrees
  section probably wants its own view file; `view/worktrees.rs::worktrees_section` is dead code and can go).
- How the Repositories list and the Worktrees section share the column's height (each scrolls on its own; the
  repository list should not be squeezed below four rows nor take more than half the column while the
  Worktrees section is open).
- How "open that repository with this tab in front" is carried through `OpenRepository` (the tab restore
  already opens remembered tabs and then puts one in front: `TabRestore::Opening`).
- Exact spacing and sizes, within the tokens.
- Whether the two-letter badge rule needs a tie-break when two names give the same letters (they stay readable
  by name either way).

## Calls made while writing, approved with the document

- Two-letter badges.
- The branch on a repository's second line, with the folder in the tip; the count shown only above one.
- Manual / A–Z sort for repositories and for a repository's worktrees; no dragging while sorted or filtered.
- One order per repository, which the tabs follow, so a newly opened tab appears at its worktree's place.
- A click on a sidebar worktree row opens its tab at once (the Explorer keeps click-inspects,
  double-click-opens).
- Pinning and hiding exclude each other; hiding closes no tab; a missing pin stays until unpinned.
- Move up / Move down / Move to top, Pin and Hide in the right-click menus.
- "Default" replaces the Explorer's "main" tag.
- Inactive tabs take the sidebar's background, and the worktree purple is lightened to #B46CF8 (W7).
- Forget asks first when the repository has an order, hidden marks or pins to lose.
- A repository's own folder always gets its tab back when the repository is opened.
- A linked worktree opened as a repository of its own shows no branch or count while closed.
- A closed repository's branch may be stale until the next read.
- Left out of this round: the summary line, the `+` list as a pop-up, the pin button's orange fill (R7, kept as
  the mock-up has it).

## Checks

- **Tests, written first.**
  - `core_domain`: a saved order merged with git's list (unknown worktrees last in git's order, vanished ones
    dropped); moving within each list; pin and hide excluding each other; forgetting a repository drops its
    order, hidden marks and pins; A–Z leaves the manual order untouched.
  - Settings: every new field survives save, load and `merge_window_settings`; an old settings file loads.
  - `git_adapter`, on real repositories: the branch and count of a repository with no, one and several linked
    worktrees; a detached HEAD; a missing folder; a `.git` that is a file; a `.git/worktrees` entry whose
    `gitdir` points outside is listed but never followed.
  - `gui_app` reducer: a drag in each of the four lists; a drag that leaves the list drops nothing; a press and
    release on one row is a click; no drag starts while sorted A–Z or filtered; moving the first tab keeps the
    tab in front, the repository row selected and the activity log's key; a repository left with its tabs
    reordered (and one left with its own folder's tab closed) comes back with each tab on its own adapter;
    Forget asks only when there is something to lose; a tab's order is saved and put back;
    the groups after pin, unpin, hide, show, open and close; a click on a pin of another repository opens that
    repository with that tab in front; the read for closed repositories never blocks and a failure leaves the
    folder path.
- **Off-screen render with real pointer events** (memory note `offscreen-render-check`), at 1282×832 and
  1000×600, text size 12, 14 and 18, on the audit's scene and on one with 51 worktrees: each group open and
  folded; hover on a row; a drag mid-way and dropped in each list; a tab dragged; the right-click menu with the
  tab's tip gone; A–Z; a filter typed; a missing pin; the rail and its flyout.
- **`perf_harness`**, with the sidebar's groups open on the 51-worktree scene, before and after, the numbers in
  the commit message.
- **By hand**, with grego's leave to use his screen: the feel of the drag, which decides whether approach 2 is
  needed.

Also updated when built: `design/system` (the sidebar and tab strip pages, the worktree colours' contrast note),
the triage row, and the memory note `requested-items-status`.

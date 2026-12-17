---
summary: "Workspaces: his own sets of repositories and worktrees"
status: pending
type: project
word_count: 3497
language: en
---
# Workspaces: his own sets of repositories and worktrees

The two parts of grego's sidebar mock-up
([`docs/analysis/img/2026-12-13-sidebar-mockup.png`](../../analysis/img/2026-12-13-sidebar-mockup.png)) set aside
on 2026-12-13: the workspace drop-down and the row of coloured group chips. The sidebar they sit beside is
[`2026-12-13-sidebar-order-and-worktrees-design.md`](2026-12-13-sidebar-order-and-worktrees-design.md).

His words, 2026-12-14:

> enterprise integrations is just a workspace i created as an example. workspaces should be custom based on user
> input. in my case i wanted to put in the repo QISL.Platform.Integration and the CIM ISL Project Backend
> D:\Repos\ISL\ISL-Backend.worktrees\wip\eyesel-cim-wolt-integration + CIM ISL Project Frontend -
> wip\eyesel-cim-wolt-integration-frontend

His calls, 2026-12-14 and 2026-12-15:

- **A workspace's rows are in the sidebar**, not tabs side by side on top.
- **The chips are the workspaces themselves**, as one-click buttons. There is no second kind of group.
- **The chips sit in the title row.**

Everything else below is our proposal. The parts he was shown and did not correct, and the parts he has not seen
yet, are told apart under "Calls made for him".

**Approved by grego on 2026-12-15 ("Approve, plan it"), including the calls under "Calls made for him".**

## Why

One piece of his work is spread over several repositories. The Eyesel CIM / Wolt integration is the repository
`D:\Repos\Integration`, one of ISL-Backend's 17 worktrees and one of ISL-Frontend's 14. To find the three he
looks through 15 listed repositories and then through each one's worktrees. (Our reading, put to him and not
corrected.)

## Goals

- He can name a set of places, mixing whole repositories and single worktrees, and see only those.
- One click switches from one set to another, or back to everything.
- Until he makes a workspace, the window looks and works as it does today, apart from one new button, one new
  menu entry ("Add to workspace…") and a window title that says what is open.
- Nothing he has arranged (list order, pins, worktree orders, hidden marks, tabs) is changed or lost.

## Non-goals

- Tabs from several repositories side by side, or several repositories open at once.
- A git action over a whole workspace (fetch all, switch all).
- Groups or labels inside a workspace, and nested workspaces.
- A pane layout, pins, tabs or worktree order of its own for each workspace.
- Dragging chips, or dragging a row onto a chip. The menus do both jobs.
- Sharing a workspace with another person or computer.

## Anti-goals

- Deleting a workspace, or taking a row out of one, touches a repository, a worktree, a tab or a pin.
- A settings file this version cannot fully understand fails to load because of a workspace in it.
- Switching workspace loses more than the same switch of repository or tab does today, or opens a repository he
  did not ask for beyond the one rule under "Picking a workspace".
- The window gets slower to draw (ADR 0007).

## What grego sees

### The title row

With no workspace made, the title row is as today, with a quiet **New workspace** button before "Recent":

```
GitCthulhu | ISL-Backend  D:\Repos\ISL\ISL-Backend        New workspace  Recent  Clone…  Open…  Settings
```

With at least one:

```
GitCthulhu | [▦ All] [⚡ CIM Wolt] [★ Core Backend] [▾] [+]               Recent  Clone…  Open…  Settings
```

- The chips replace what is there today: the folder name of the tab in front and its grey path, which tell him
  which worktree the window is working in. The window's title and the tab now say that, and the whole folder is in
  the tips of the row and the tab, as today.
- **"All" is always first.** It is not a workspace: it cannot be renamed, moved or deleted.
- **A chip** has the workspace's icon in the workspace's colour and its name in `text-primary`, on the `chip` fill
  with a `chip-border` edge. The picked one has the `bg-raised` fill and the `accent-primary` edge, as the open
  repository has in the sidebar. Only the icon is coloured. A name too long for a chip is cut with an ellipsis and
  the tip has all of it.
- **As many chips as fit** are drawn, in his order. "All" and the picked one are always among them: when the
  picked one would not fit, it takes the place of the last that would. Nothing wraps and no chip is cut off at the
  row's end. The arrow and the + are always drawn.
- **The arrow** lists All and every workspace, each with its icon, name and number of rows, and a pencil on every
  one but All. A press on a row picks it; on the pencil, edits it. "New workspace…" is last. This is the mock-up's
  "WORKSPACE:" drop-down, and the pencil is its gear.
- **The +** makes a workspace.
- **Right-click on a chip:** Edit…, Move left, Move right, Delete…. On All: nothing.
- The branch row under it does not change.

### The window's title

`GitCthulhu | CIM Wolt | CIM ISL Backend`: the picked workspace, then the tab in front, by his name
for it when its folder is one of the workspace's rows, else by its folder's name. Under All there is no middle part. On the
welcome screen it is `GitCthulhu`, as today.

### Making and editing one

A small dialog, for both:

```
New workspace
Name    [ CIM Wolt                ]
Colour  ● ● ● ● ● ● ●
Icon    ⚡ ★ ▢ ☁ …
                      [Create] [Cancel]
```

- The name is trimmed, must not be empty, and must differ from every other workspace's and from "All", ignoring
  case. The dialog says which rule is broken, and Create (Save when editing) waits until it is right.
- A fixed set of seven colours and about ten icons from the icon font the app already carries. A new workspace
  starts with the first colour and icon no other workspace uses.
- Creating one with the + or the arrow picks it. It is empty, and its list says "Nothing here yet. Add a
  repository or a worktree with +."
- Creating one from "Add to workspace…" puts that row in it and changes nothing else: it is not picked and nothing
  opens, because he was filing a row away, not going there. Its chip appears.
- **Delete** asks when the workspace has rows: "Delete CIM Wolt? Its list of 3 goes with it. Nothing on disk
  changes, and the repositories stay under All." An empty one goes at once. Deleting the picked one picks All.

### The sidebar with a workspace picked

```
CIM WOLT 3                              [+] [pin]
[ Filter CIM Wolt             ] [Manual ▾]
⠿ [IN] Integration
       main                              ⑂ 2
⠿ [IB] CIM ISL Backend                      ← in front: orange outline
       wip/eyesel-cim-wolt-integration
⠿ [IF] CIM ISL Frontend                  ×  ← × on hover
       wip/eyesel-cim-wolt-integration-fr…
WORKTREES 17                            [+]
▸ Pinned
▾ Open in ISL-Backend
…
```

The first section shows the workspace's rows in place of the repositories. The Worktrees section does not change,
and Pinned stays whichever workspace is picked, as he decided on 2026-12-13. The folded rail and its flyout show
the same rows.

A row stands for one of two things:

| | A whole repository | One worktree |
|---|---|---|
| Name | his own for it, else the folder's | his own for it, else the folder's |
| Second line | the branch of the repository's own folder | the worktree's branch |
| Worktree count | as today, above one | none |
| Badge | the repository's two letters | the letters of the repository it belongs to |
| Outlined when | its repository is open, and the tab in front is not another row of this workspace | its worktree's tab is in front |
| A click | opens the repository with the tab that was last in front, as today | opens the repository with that worktree's tab in front, as a click on a pin does |

- At most one row is outlined. A whole repository stands for all its worktrees that have no row of their own here.
- **When a workspace holds a repository and also one of its worktrees**, a click on the repository's row brings the
  repository's own folder to the front, open or closed, so that it never lands on the other row.
- A repository's own folder is always added as the whole repository, so there is one way to say it.
- **A folder is in a workspace once**, whichever repository it was added through; the folder alone decides. This
  matters for a linked worktree that was also opened as a repository of its own: it is listed under All, and also
  belongs to its main repository. The row keeps the repository it was added through, and that is what a click
  opens. The Add window lists such a folder once, as a worktree of its main repository when that one is listed.
- The badge comes from the repository, not from his name for the row: "CIM ISL Backend" and "CIM ISL Frontend"
  would both give CI.
- A click on the outlined row does nothing.
- **Order:** his own, per workspace, dragged or moved by menu as the repositories are. The Manual / A–Z choice is
  the one the Repositories list has, shared by All and every workspace; A–Z goes by the names shown. The same
  rules stop a drag while sorted or filtered.
- **×** takes the row out of this workspace, at once and without asking. It is offered on the outlined row too.
  Forget is only under All.
- **Right-click:** the moves, "Rename in CIM Wolt…", "Remove from CIM Wolt", "Add to workspace…", Open folder and
  Copy path.
- **Rename** asks for a name in a one-field dialog. Left empty, the row goes back to its folder's name. Nothing on
  disk is renamed, and the name is used in this workspace only.
- **A worktree that is gone** is drawn muted with "missing" in place of its branch, as a pin is, and stays until he
  takes it out. A click on it does nothing. One limit, the same as for pins: for a repository that is not open,
  only what its `.git` folder says is known, so a worktree whose folder was deleted by hand still looks present. A
  click then opens the repository as it was left, and the row turns missing.
- The filter matches the name shown, the branch and the folder.

### Adding to a workspace

- **The + above the rows** ("Add to CIM Wolt…") opens the Ctrl+P window on every listed repository and every
  worktree of each, open or not: the folder's name, then the repository and the branch. Typing narrows it. What is
  already in the workspace is left out. A pick adds the row at the end and opens nothing; the window then closes.
  The last entry is "Open another folder…": the folder picker, after which the repository opens, joins All, and
  joins the workspace. Under All, the + opens a repository, as today.
- **"Add to workspace…"** in the right-click menu of a repository row, a worktree row, a tab, an Explorer worktree
  row or a workspace row opens the same window on his workspaces, without those that already have it, and
  "New workspace…" last.
- The same repository or worktree can be in any number of workspaces, once in each. A workspace can hold a
  repository and worktrees of that same repository.

### Picking a workspace

- If one of its rows is already the outlined one by the rule above, nothing opens.
- Otherwise the row he last had in front in that workspace opens, or the first row if there was none. When that
  row is missing, or the workspace is empty, nothing opens.
- Picking All opens nothing. It shows every repository in the order he has kept.
- Half-written messages, tabs and selections are kept exactly as on the same switch today: the last eight
  repositories left are kept (`ParkedWorkspace`), and between two worktrees of one repository his "what a tab
  keeps" setting decides.
- The chips are greyed while a repository is opening. If it fails to open, the workspace stays picked and the
  error is shown as today.
- **Going somewhere no row stands for** (by a pin, Recent, Open…, Clone…, Ctrl+P, or a tab of a repository that is
  here only by another of its worktrees) is allowed. The workspace stays picked, no row is outlined, and nothing
  is added.
- The filter box is cleared on a switch. Ctrl+P lists "Switch to workspace: CIM Wolt" among its commands, and one
  for All, once there is a workspace: that is the way without a mouse.
- The picked workspace is saved. At start the window opens the last repository as today and shows the workspace
  that was picked; it opens nothing more.

### Forgetting a repository

Forget (under All) also takes the repository's rows, and those of its worktrees, out of every workspace. The
question names them: "Its worktree order, 1 pin and 2 workspace rows go with it."

## What is saved

In `core_domain::SidebarSettings`, beside the pins:

- the workspaces, in order: each an identifier that never changes, its name, colour and icon, its rows, and the
  row last in front;
- a row: the repository's folder, the worktree's folder when it stands for one worktree, and his own name for it
  if he gave one;
- which workspace is picked; nothing means All.

`SidebarSettings` is already copied whole by `merge_window_settings` and by both conversions of `AppSettingsDto`,
so no new plumbing is needed. A test must still show a workspace surviving save and load.

- `recent_repositories` is not touched: it is the list behind All, in its order. An old settings file therefore
  loads as "no workspaces, All", with nothing to convert.
- **One value that cannot be read must not cost him the file.** A colour or icon this version does not know loads
  as the first of the set. A picked workspace that does not exist loads as All.
- Paths are compared with `core_domain::same_repository_path`.
- An older GitCthulhu that saves the file drops the workspaces, as it drops any field it does not know. Accepted.

## Words in the code

"Workspace" already means the open repository and its tabs there (`workspace_tabs`, `WorkspaceTabs`,
`ParkedWorkspace`, `workspace_path`). In the code his workspace is a **working set** (`WorkingSet`). On screen it
is always "workspace". Nothing existing is renamed.

## Constraints

- ADR 0001: `gui_app` uses `core_domain` and iced only. ADR 0002: state changes only in `update`. The rules
  (names, adding once, moving, removing, forgetting, what picking opens) are `core_domain` functions with tests.
- ADR 0007: the rows, their branches and which is outlined are worked out in `sidebar::build`, and `view` only
  draws them. Every new input is hashed in `fingerprint`, whose full destructuring will refuse to compile until it
  is. A drag adds no message per pointer move. Which chips fit is worked out from cached text widths
  (`text_measure`), never by scanning rows.
- What is shown of a closed repository comes from the existing read (`glances`: branch and linked worktrees, no
  git started). That read skips the open repository, whose worktrees come from `worktree_catalogue`. The Add window
  uses both. A listed repository not read yet, or whose `.git` is a file, offers only itself.
- `RepositoryOpened` rebuilds the window with `Self::new` and carries state across by hand. The settings cross
  already; anything new that is not in them (an open dialog, a row waiting to be added once its repository has
  opened) must be carried or dropped on purpose.
- Every chip icon passes 3:1 against the `chip` and `bg-raised` fills. `accent-primary` is not one of the colours:
  orange means "selected".
- The sidebar column can be dragged wider (another session's work, in the same files, on 2026-12-15): row widths
  come from `shown_sidebar_width`, never from 236.
- Other sessions edit `gui_app/src/app.rs`, `gui_app/src/sidebar.rs` and the sidebar views. Re-read before each
  edit; commit only our files, by path; never stash, reset or switch branch.
- British English, sentence case.

## Approaches

1. **One list with two sources** (our pick; grego has left the how to us). The first section of the sidebar draws
   rows that `build` makes either from every listed repository or from the picked working set. The filter, sort,
   drag, rail, flyout and row drawing are the ones there today, and a worktree row opens through the path a pin's
   click already uses (`SidebarWorktreeClicked`, `front_after_open`). Price: the repository row has to learn to
   stand for a worktree too, in code that was finished only yesterday.
2. **A section of its own for workspaces**, above Repositories. It leaves today's rows alone. Price: a second copy
   of the filter, sort, drag, rail and height sharing, and a third section in a column that already has to share
   its height between two.
3. **A workspace that holds its repositories open**, each with its tabs, so that switching is instant. This is what
   tabs across repositories would need. Price: `GitApp` is built around one open repository, so most of it
   changes. Set aside with his choice of the sidebar. Nothing in approach 1 stands in its way later.

## Calls made for him

Shown to him on 2026-12-14 and 2026-12-15, and not corrected:

- All comes first, in today's order. A workspace only points at things, and the same thing can be in several.
- Each workspace has its own row order and its own names for rows.
- Picking a workspace reopens the row last in front in it.
- Tabs, worktree orders, hidden marks and pins are the same in every workspace, and Pinned is always shown.
- The arrow with pencils in place of the mock-up's drop-down and gear; only a chip's icon is coloured.
- Two ways to add rows: the + with a search, and the right-click menu. × only takes a row out.
- The window's title names the workspace and the place in front.
- The grey folder path leaves the title row.

New in this document, listed for him when he approved it:

- **With no workspace made, the title row keeps the repository's name and folder** and gains one button.
- **A new workspace, or one where nothing was ever in front, opens its first row when picked.**
- **Going somewhere outside the workspace keeps the workspace picked**, with no row outlined, rather than jumping
  to All.
- **Making a workspace from a row's menu does not switch to it**; making one with the + does.
- **With a repository and one of its worktrees in the same workspace**, the repository's row means its own folder.
- **Deleting a workspace that has rows asks first.**
- **Forgetting a repository takes its rows out of every workspace**, and the question says so.
- **One Manual / A–Z choice** for All and every workspace.
- Ctrl+P can switch workspace.

## Left to the builder

- The names and shapes of the types and messages, and the identifier's form.
- The exact colours and icons, within the contrast rule, and the measurements, within the tokens.
- Whether the arrow's list and the two dialogs reuse the branch popup, the Settings drop-down or the existing
  prompts.
- The longest name a chip shows, and the longest the dialog accepts.
- When "last in front" is written, as long as it costs no save of its own beyond those a change of tab or
  repository already makes.

## Checks

- **Tests, written first.**
  - `core_domain`: a name that is empty, taken or "All" is refused; a row is added once however its path is spelt;
    a repository's own folder becomes the whole repository; moves stay inside one workspace; removing and deleting
    change no pin, order, hidden mark or listed repository; forgetting takes rows out of every workspace and the
    summary counts them; what picking opens, in each case above.
  - Settings: workspaces survive save, load and `merge_window_settings`; a file from before them loads; an unknown
    colour, an unknown icon and a picked workspace that does not exist all load.
  - `gui_app`: the rows for an open repository, a closed one, a worktree and a missing one; which row is outlined,
    with a repository and its own worktree both listed, and with a tab in front that has no row; a click on each
    kind, with the repository open and closed; a folder deleted by hand in a closed repository; a failed open leaves the workspace
    picked; a drag in a workspace leaves the order under All alone; opening a pin from outside keeps the
    workspace; the Add window leaves out what is there; "Open another folder…" adds only after the open succeeds;
    a half-written message survives a switch there and back; the window's title in each case; which chips fit at a
    given width, with the picked one always among them.
- **Off-screen render with real pointer events** (memory note `offscreen-render-check`), at 1282×832 and 1000×600,
  text size 12, 14 and 18: no workspaces; three, with the three rows above; fifteen with long names; the arrow's
  list; both dialogs with an error showing; an empty workspace; a missing row; a drag; a chip's menu; the rail and
  its flyout.
- **`perf_harness`** before and after, with the numbers in the commit message.
- **By hand**, with grego's leave: his own three places, going back and forth between them.

Also updated when built: the Sidebar page and a page for the title row's chips in `design/system`, the triage row,
and the memory note `requested-items-status`.

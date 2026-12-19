# The tab strip, round three: branches, groups, rows and pins

Follows [`2026-12-16-workspaces-round-two-design.md`](2026-12-16-workspaces-round-two-design.md), built on
2026-12-17 (`a469d01`..`92572ed`).

His words, 2026-12-17, with screenshots of the QISL workspace (tabs `frontend-ES03-qwk-wip-alignment`,
`backend2-ES03-qwk-wip-alignment`, then `Backend · Development` after the divider):

> why is backend in the horizontal bars ?

> go for A but the worktree tab titles are confusing like this. you have no idea what is backend what is frontend
> what is isl what is qwk. […] The tabs are too bulky i want to have multi row tabs with pinner tabs on a seperate
> row if possible

> i want backend related tabs grouped together visually cause the alias or rename is working now. I dont need to have
> the name of the folder and the branchname on top of eachother in the horizontal tabs cause i only care about the
> branch in reality. I also want to pin tabs on seperate tabs

> i need a smart way to be able to easily tag a tab's underlying classification/kind and organisation if applicable
> i.e. ISL or QWK when its backend / frontend

> no we should only differentiate org when dealing with backend frontend as Qwk and ISL-Backend, ISL-Frontend as ISL

His calls, 2026-12-17:

- **Option A:** with a workspace picked, the strip shows the workspace's rows plus only the tabs he opens himself
  there; tabs the app opens on its own stay open but hidden, and show under All.
- **A tab shows the branch**, not the folder over the branch.
- **Tabs grouped by kind**, Backend's together.
- **Several rows of tabs**, and **pinned tabs on a row of their own**.
- **An organisation tag only for Backend and Frontend:** Backend and Frontend are QWK; ISL-Backend and ISL-Frontend
  are ISL. No other kind shows one.

He was shown the strip below and the tagging below and corrected only the organisation's reach.

**Approved by grego on 2026-12-17 ("Approve, plan it"), including the calls under "Calls made for him".**

## Why

Two of his repositories are named alike (Backend, ISL-Backend; Frontend, ISL-Frontend) and so are their worktrees
(ES03-…, tenant-…). A tab of folder over branch tells them apart badly and takes two lines each; a long strip scrolls
sideways and hides tabs. He wants to see at once which tabs belong to which kind of code and, for backends and
frontends, to which organisation, with the branch as the one thing written on the tab.

## Goals

- Every tab the strip holds is visible without scrolling.
- A tab reads as its repository's badge and its branch; the group it sits in says the kind (and, for Backend and
  Frontend, the organisation).
- Tagging a repository's kind or organisation is a right-click on any of its tabs, a menu item and a pick.
- Pinned worktrees are always one click away, on a row of their own, in every workspace.
- In a workspace, nothing in the strip that he did not ask for.

## Non-goals

- Pinning a tab separately from pinning its worktree (the sidebar's star stays the one pin).
- Organisations for kinds other than Backend and Frontend.
- Colours per kind or organisation.
- Changing the sidebar's look beyond splitting a kind group by organisation.

## Anti-goals

- A tab that shows nothing readable (an empty branch on a detached or missing worktree).
- A tab drawn twice (a pinned worktree that is also a workspace row, or open as a tab).
- Losing a tab: a tab hidden by option A is still open and shows under All.
- The window getting slower to draw (ADR 0007).

## What grego sees

```
★  ISL·IB feature/24727-MTL-… ✕   QWK·BA main                                       ← pinned row
BACKEND · ISL   IB feature/24727-MTL-Fuel…                                            ← workspace rows
BACKEND · QWK   BA feature/ES03-qwk-wip-alignment   BA tenant-db-isolation ✕         ← a row, then a tab he opened
FRONTEND · QWK  FR feature/ES03-qwk-wip-alignment
```

### A tab

- **One line:** the repository's two-letter badge (24 px, as today), then the branch in the worktree's colour (the
  open repository's tabs) or `text-secondary` (another repository's). A detached worktree reads `(detached)`, with
  the commit's short id when the tab is open and its status has it (rows and pins of a closed repository do not know
  the id, and nothing new is read for it); a missing one `missing`, muted.
- **A long branch is cut** with an ellipsis (`text_measure::ellipsize`) so a tab is at most 280 px wide; the tip has
  the whole branch. No tab runs past the strip's edge.
- **The tip** has his name for the row (when it is a workspace row he named), the folder's name, the whole path and
  the branch.
- The tab in front keeps the accent edge; `×` as today (none on a workspace row's tab, as in round two).
- About half today's height: the second line goes.

### Rows and groups

- Tabs **wrap** onto as many rows as they need; the strip grows downward and never scrolls sideways. The round-two
  scroll-into-view of the front tab goes with the sideways scroll.
- **The pinned row** comes first: one tab per pinned worktree (the sidebar's stars), in pin order, from any
  repository, in every workspace and under All. A pinned tab carries its organisation as a prefix (`ISL·IB`) when its
  repository has one. A press opens it as a pin's press does today (another repository: a switch with that tab in
  front). When the pinned worktree has an open tab, its pinned tab has a `×` that closes that tab and keeps the pin; with no
  open tab it has none. Unstarring removes it from the row. No pins, no row.
- **Below it, the other tabs in groups**, one group per kind (and per organisation for Backend and Frontend), in the
  kinds' fixed order, organisations by name within a kind, and a Backend or Frontend group with no organisation last
  within its kind, labelled with the kind alone. Each group starts on a new line with a small muted label,
  `BACKEND · ISL`, `FRONTEND · QWK`, `TOOLS`; its tabs follow on the same line and wrap under it. Within a group the
  order is the workspace's row order, then the open repository's other shown tabs in its worktree order; under All,
  the repository's worktree order.
- **"Group by kind" off** (the sort menu's switch) makes the strip one group too, with no labels.
- **Labels show only when the strip holds more than one group.** Under All the strip is one repository, so one group
  and no label.
- **Never twice:** a pinned worktree is drawn only in the pinned row.

### What the strip holds

- **Under All:** the open repository's tabs, as today.
- **With a workspace picked (option A):** the workspace's rows, from any repository, plus the open repository's tabs
  he opened himself while this workspace was picked (from the Explorer, the `+` list, Ctrl+P, a menu's "Open in
  tab", the tab a new worktree opens, a pin's press). Tabs the app opened on its own (the repository's own folder put
  back on open, tabs restored from `workspace_tabs`, tabs open before the workspace was picked) are hidden, still
  open; they show under All.
- "Opened by hand" is one mark per tab, not per workspace: once he opens a tab by hand it shows in every workspace
  while it stays open.
- **The tab in front is always shown**, in its group, even when the app put it there (an empty workspace, a closed
  neighbour, a tab brought back): the panes never show a tab the strip does not draw.
- **The `+` list** offers hidden tabs too, marked "open"; picking one brings it forward and marks it opened by hand.
- Which tabs he opened by hand is not saved: after a restart, tabs put back are the app's, so hidden in a workspace
  until he opens them again.

### Dragging

A tab moves within its group only, as a repository does in the sidebar's kind groups. A workspace row's tab reorders
the workspace's rows; another tab, the repository's worktree order. A pinned tab reorders the pins.

### Tagging kind and organisation

- **"Kind…"** (round two) is offered in every tab's right-click menu too, for the tab's repository.
- **"Organisation…"** is offered in the menus of a repository row and of every tab, only when the repository's kind
  is Backend or Frontend. It opens the Ctrl+P window titled "Which organisation is ‹name›?": "Automatic (‹detected›)"
  first when one is detected, then every organisation already used, then "None"; typing a name that is not listed
  offers "New: ‹typed›". A choice applies to the repository, so every tab of it follows.
- **Detected automatically,** for Backend and Frontend only, from the repository's own folder name: a leading run of
  two to five capital letters, the first a letter, followed by `-` or `.` (`ISL-Backend`, `ISL-Frontend` give ISL).
  The parent folder is not used (so `D:\Repos\LLM\…` never gives LLM). Nothing else is guessed: Backend and
  Frontend start with none, and he tags them QWK once each. Detection reads the folder name as stored, so it needs
  its capitals; his paths keep them.
- Organisation names are kept as typed, compared ignoring case, at most 12 characters.

### The sidebar

Under All, a Backend or Frontend group whose repositories do not all have the same organisation (no organisation
counts as one value) splits into one group per organisation (`BACKEND · ISL`, `BACKEND · QWK`, and `BACKEND` for none,
last), each foldable; other kinds are as today. Before he tags Backend, his Backend group already splits into
`BACKEND · ISL` and `BACKEND`.

## What is saved

In `core_domain::SidebarSettings`, through the existing path:

- the organisation he chose, per repository (absent: automatic; "None" is saved as a choice of none);
- the folds of split groups, alongside the kind folds.

An old settings file loads as "all automatic". Nothing new is saved for the strip.

## Constraints

- ADR 0001, 0002: classification and detection are `core_domain` functions with their own tests; `gui_app` names
  no adapter; state changes only in `update`.
- ADR 0007: the strip's rows, groups and labels are worked out in `sidebar::build` when their inputs change (the
  organisation choices, which tabs he opened by hand); `view` only draws them; every new input is hashed in
  `fingerprint`.
- iced 0.13: `Row::wrap` (already used by the branch row) lays a row's children out on several lines.
- Other sessions edit the same files: commit by path; never stash, reset or switch.
- British English, sentence case.

## Approaches

1. **Wrapped rows from iced's own `Row::wrap`, groups built in the model** (our pick; he left the how to us). One
   column: the pinned row, then one wrapped row per group. No new widget, no sideways scroll, no estimated widths.
2. **A custom flow-layout widget** that packs groups side by side and wraps them together. Tighter use of space,
   but a widget of our own to keep across the iced 0.14 upgrade. Set aside.
3. **Keep one sideways-scrolling row** with smaller tabs. He asked for several rows. Set aside.

## Calls made for him

Shown 2026-12-17 and not corrected: one-line tabs with the badge and branch, the name and folder in the tip; groups
by kind with labels only when there is more than one; pinned worktrees (the sidebar's stars) as the pinned row; option
A as written; "Kind…" and "Organisation…" in the tab menus; drag within a group.

New in this document:

- **Which tabs he opened by hand is not saved**; after a restart they are hidden in a workspace until opened again.
- **"Opened by hand" is one mark per tab**, not per workspace.
- **The tab in front is always shown.**
- **The `+` list offers hidden tabs**, marked "open".
- **A pinned tab's `×` closes its open tab and keeps the pin.**
- **A long branch is cut at 280 px**; `(detached)` without an id where it is not known.
- **"Group by kind" off flattens the strip too.**
- **Detection uses the repository's own name prefix only**, not its parent folder; Backend and Frontend need one tag
  each.
- **No organisation is a group of its own**, labelled with the kind alone, last.
- **Organisations by name within a kind; tabs without one last.**
- **A pinned tab carries its organisation as a prefix**, since the pinned row has no group labels.

## Left to the builder

- The names and shapes of types and messages; how "opened by hand" is recorded on a session.
- Exact spacing of labels and tabs, within the tokens; the label's text size.
- Whether a group whose label is wider than its tabs wraps the label.

## Checks

- **Tests, written first.**
  - `core_domain`: detection gives ISL for `D:\Repos\ISL\ISL-Backend` and `D:\Repos\ISL\ISL-Frontend`, none for
    `D:\Repos\Backend`, none for kinds other than Backend and Frontend (`D:\Repos\ISL\ISL.Azure.Infrastructure`),
    none from a parent folder (`D:\Repos\LLM\x-backend`), none for a lower-case or digit-first prefix; a
    choice wins, "None" is kept, automatic drops it; names compared ignoring case and cut to 12; forgetting drops
    the choice; an unknown value loads.
  - Settings: choices and split folds survive save, load and `merge_window_settings`; an old file loads.
  - `gui_app`: a tab's label is the badge and the branch, `(detached) abc1234`, or `missing`; the tip carries the
    row's name and the path; the pinned row (order, prefix, never twice, a press on another repository's pin
    switches); groups in order with labels only above one group; option A: an app-opened tab is hidden in a
    workspace and shown under All, a tab opened by hand is shown, a hidden tab opened from the `+` list becomes shown,
    the tab in front is shown even when hidden, a new worktree's tab is shown; a pinned tab's `×` closes and keeps the
    pin; a long branch is cut; "Group by kind" off gives one group; a drag
    stays in its group; the sidebar splits Backend by organisation and only then; "Kind…" and "Organisation…" in
    the right menus.
- **Off-screen render** at 1282×832 and 1000×600, text size 12, 14 and 18: his QISL scene with pins; a workspace of
  many tabs wrapping onto three rows; under All; the Organisation list.
- **`perf_harness`** before and after, alternated.
- **By hand**, with his leave: the QISL workspace, tagging Backend and Frontend as QWK.

## Changed while building

- 2026-12-17, grego's call after the render pass ("Cap at 40%"): the strip is at most 40 percent of the window's
  height. Beyond that it scrolls up and down, never sideways, and when the tab in front changes the strip snaps to it
  (its place among the drawn tabs, worked out in the model). Below the cap nothing changes. With many tabs in a low
  window this gives up the goal "every tab visible without scrolling", which left no room for the panes. Commit
  `7c10748`.

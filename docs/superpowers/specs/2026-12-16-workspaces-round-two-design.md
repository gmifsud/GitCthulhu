---
summary: "Workspaces, round two: the repository named, tabs that follow the workspace, repositories by kind"
status: pending
type: reference
word_count: 3016
language: en
---
# Workspaces, round two: the repository named, tabs that follow the workspace, repositories by kind

Follows [`2026-12-15-workspaces-design.md`](2026-12-15-workspaces-design.md), built on 2026-12-15 (`6fcf020`..`cc782e6`).

His words, 2026-12-16, with a screenshot (the ISL.Azure workspace picked and empty; Backend open with the tabs
Backend, ES03-qwk-wip-alignment and tenant-db-isolation-shared-instance_LaneB):

> i m having a problem to differentiate worktrees coming from isl-backend vs backend and also i was expecting
> workspaces to show each tab in the horizontal tabs so everything is focused. Also i wonder if you can automatically
> group by kind sort of. e.g. backend or frontend or integration or harness etc. But i would prefer you coming up with
> the classification and we stick to those

His calls, 2026-12-16:

- **Tabs follow the workspace** (option A): with a workspace picked, the tab strip shows its places, from whichever
  repositories they belong to; one repository is live at a time and the others are kept warm. Not option B (every
  repository live at once).
- **The kinds**, as he corrected them: Backend, Frontend, Mobile, Integration, Infrastructure, Analytics, Harness,
  Tools, Vaults, and Other for what fits none. gd-azurecloudide is a tool, not a harness.

He was shown the proposals for telling repositories apart (part 1) and for where the kinds show (part 3) and did not
correct them.

**Approved by grego on 2026-12-16 ("Approve, plan it"), including the calls under "Calls made for him".**

## Why

He works on one piece of work across several repositories, and two of them (Backend and ISL-Backend) have
worktrees named alike: ES03-…, tenant-…. Since the chips took the title row, nothing on screen names the open
repository when the sidebar shows an empty workspace, and the tabs and the window's title name only the folder. And a
workspace that only narrows the sidebar still leaves him switching repositories by hand: he wants the tab strip to be
the workspace.

## Goals

- At a glance, which repository every tab, and the window, is on.
- With a workspace picked, the tab strip is that workspace: one click on any of its places, whichever repository.
- Going back to a repository already visited is quick: its tabs, history and selections are as he left them, and
  nothing is opened again.
- Under All, the repository list is grouped by kind, automatically, with his corrections kept.

## Non-goals

- Several repositories live at once: fetch, refresh or the worktree list running for all of them together.
- Kinds inside a workspace, or chips per kind.
- Classifying by reading file contents, or by anything but names.
- Kinds for worktrees separate from their repository's.

## Anti-goals

- A tab of one repository showing another repository's history, changes or branches, even for a moment.
- A switch between repositories losing a half-written commit message, a selection, or a running git action's result.
- Switching back to a warm repository running the full open again (the opener and its first status read).
- A repository's files being able to steer the classification into reading anything outside its own top folder.
- The window getting slower to draw (ADR 0007).

## 1. Which repository it is

- **Tabs.** Every tab starts with its repository's two-letter badge (24 px, as on a sidebar row; `badge_letters`),
  then the folder's name over the branch, as today. The badge is drawn on every tab, under All too.
- **The window's title.** `GitCthulhu | ‹workspace› | ‹repository› › ‹place›`, where ‹place› is his name for the row
  when the tab is one, else the folder's name. Under All: `GitCthulhu | ‹repository› › ‹place›`. When the tab is the
  repository's own folder and he has not named its row, the part after `›` is dropped:
  `GitCthulhu | CIM Wolt | Integration`. A name he gave always shows.
- **The branch row** starts with the repository's name in `text-secondary`, then the branch button, as today. Under
  All the title row also keeps the name, as it does today.

## 2. Tabs that follow the workspace

### What the strip shows

With a workspace picked, the strip holds **one tab per row of the workspace**, in the workspace's order:

- a worktree row is that worktree's tab;
- a whole-repository row is the tab on the repository's own folder. This changes round one, where a press on a
  whole-repository row opened whichever of its tabs was last in front: now a whole-repository row always means its own
  folder, in the strip and in the sidebar alike, so `WorkingSet::means_own_folder` is always true for it and a row is
  outlined only when its own tab is in front;
- the tab's name is his name for the row, else the folder's name; its badge is its repository's.

After them, past a thin divider, come **the open repository's tabs that are not rows** (a worktree opened from the
Explorer, the `+` list, a pin, Ctrl+P, or put back from the tabs remembered for that repository), drawn muted, each
with its `×`. Another repository's extra tabs are not drawn: they are parked with it and come back when it is open
again. Their right-click menu offers "Add to ‹workspace›", which
moves the tab before the divider as a new row.

Row tabs have **no `×`**: a row leaves the strip by leaving the workspace (the sidebar's `×` or "Remove from
‹workspace›" in the tab's menu). Dragging a row tab reorders the workspace's rows; the sidebar follows. The strip's
`+` list offers the open repository's worktrees that are neither rows nor open, as today.

A row whose folder is missing is a muted tab reading "missing"; a press on it does nothing.

Under All, the strip is as today: the open repository's tabs.

### What a press on a tab does

- **A tab of the open repository:** it comes to the front, as today.
- **A tab of another repository:** that repository becomes the open one, with that tab in front. The Explorer,
  history, Changes, the branch row and everything else then show that repository.

The open repository is the one the tab in front belongs to; there is still exactly one.

### Kept warm

Today, leaving a repository parks its tabs (the last eight left), each with its git connection. Coming back runs
the full open again all the same: the opener and a first status read, whose new connection replaces the one the
repository's own tab kept; the other tabs reload, covered, when each is next shown. From now on coming back reuses
what was kept:

- **Coming back to a parked repository runs no opener.** Its tabs, history, selections, half-written messages and
  connections are put back as they were, at once; then the tab in front is refreshed quietly (`quiet_load`): what was
  kept stays on screen, git actions wait until the refresh lands, and no cover is drawn. Today a tab shown after being
  left reloads covered; a warm return must not. A change made outside GitCthulhu meanwhile shows when that refresh
  lands. The other tabs reload when each is shown, quietly too.
- **The repositories of the picked workspace are never dropped** from the parked set while it is picked; the limit
  of eight applies to the others.
- **Nothing is started for a parked repository:** no auto-fetch, no status probes, as today. (The file-only
  closed-repository read still covers it, as today.)
- **A git action still running** when he leaves its repository: today its result is dropped when it lands, because
  only the open repository's tabs are looked up. From now on it lands on the parked tab: the result is kept, the tab
  is marked to reload when shown (no reload runs while parked), a chained next step (create, then check out, then
  publish) stops there, and a failure goes to the activity log and the status bar as "In ‹repository›: ‹error›",
  never as an error over another repository's screen. Its activity entry is kept, as today.
- **The first visit** to a repository in a session runs the full open, as today, with its tab put in front when it
  lands.
- **A parked connection that fails** (the folder has gone, the drive is not there) shows as the quiet refresh
  failing after the switch. The kept tabs are then dropped and the full open runs, with its tab put in front; if that
  fails too, the open-failure screen shows, as for any failed open today.

Picking a workspace opens the row last in front, as today, now through the same switch.

## 3. Repositories by kind

### The kinds

Fixed, in this order:

| Kind | Holds | His repositories today |
|---|---|---|
| Backend | server code | Backend, ISL-Backend |
| Frontend | web user interfaces | Frontend, ISL-Frontend |
| Mobile | phone and tablet apps | SFAPlusReactNative |
| Integration | services that join systems | Integration |
| Infrastructure | cloud, deployment, pipelines | ISL.Azure.Infrastructure |
| Analytics | reporting and BI | Dundas |
| Harness | test and run harnesses | (none yet) |
| Tools | tools, editors, CLIs, IDEs | GitCthulhu, kuana-editor, llm-agentforge-cli, gd-sql-prompt, gd-azurecloudide |
| Vaults | note vaults | Knowledge, gd-obsidian-agentic-vault |
| Other | what fits none | |

### How a repository is classified

A pure function in `core_domain`, from names only:

1. **The words of the repository's folder name and of the folder it sits in**, split at anything that is not a
   letter or digit, at a lower-to-upper case change, and before the last capital of a run of capitals followed by a
   small letter (`SFAPlusReactNative` → sfa, plus, react, native;
   `D:\Repos\Tools\gd-sql-prompt` → gd, sql, prompt, tools). The first kind, in the table's order, that one of its
   words names wins:
   - Backend: backend, api, server, service, services
   - Frontend: frontend, web, ui, portal
   - Mobile: mobile, android, ios, native
   - Integration: integration, integrations
   - Infrastructure: infrastructure, infra, azure, terraform, bicep, deploy, ops
   - Analytics: analytics, bi, reporting, reports, dundas
   - Harness: harness
   - Tools: tool, tools, cli, editor, ide, prompt
   - Vaults: vault, obsidian, notes, knowledge
2. **Else the names at the repository's top level**, without reading any of them: words of file names by the same
   lists (`Dundas.BI.slnx` gives bi); `.obsidian` gives Vaults; `Cargo.toml` gives Tools.
3. **Else Other.**

Word matching is whole words, ignoring case: "azurecloudide" is one word and names no kind; `gd-azurecloudide` is a
tool because it sits in `D:\Repos\Tools`. This puts every one of his fifteen repositories where the table says, and
a test holds each.

The top-level names come from the existing closed-repository read (`RepositoryGlancer`), extended to list the names
in the repository's own folder: names only, no file opened, no link followed, at most 200 names. That read skips the
open repository today; it now covers the open one too, for its names only, so a repository classified by its names
(GitCthulhu, by `Cargo.toml`) keeps its kind while it is open and at a launch that opens it.

### His corrections

"Kind ▸" in a repository row's right-click menu lists the ten kinds, the current one ticked, and "Automatic" first.
A choice is kept per repository in the sidebar settings; "Automatic" drops it. Forgetting a repository drops it.

### Where kinds show

**Under All only**, the Repositories list is in groups, one per kind that has a repository, in the table's order:
a fold header on the band the Worktrees groups use (`KIND · count`), each group foldable, the folds saved. Within a
group, rows keep his order (or A–Z when sorted). A drag moves a row within its group only; to move it to another
group he changes its kind. The filter hides groups with no match. A workspace's rows are not grouped.

A "Group by kind" item in the sort control's choices turns the grouping off and back on; it starts on.

## Changed while building

- **A failed warm return keeps the tabs** (2026-12-16, ruling 12 in `../plans/2026-12-16-workspaces-round-two-rulings.md`): the fallback bullet above says the kept tabs are dropped; that would lose half-written commit messages, which this spec's anti-goals forbid. The tabs stay, the full open runs, and a failed full open shows over them.
- **The last repository is remembered on a warm return** through a new port in `app/`, since only the full open wrote it.

## What is saved

In `core_domain::SidebarSettings`, through the existing path (`SidebarSettings` is copied whole by
`merge_window_settings` and both `AppSettingsDto` conversions):

- the kind he chose, per repository (absent: automatic);
- which kind groups are folded;
- whether grouping is on.

An old settings file loads as "all automatic, nothing folded, grouping on". A kind this version does not know loads
as automatic. Nothing new is saved for the tabs or the warm repositories: tabs are already saved per repository
(`workspace_tabs`), and warm repositories are not kept across a restart.

## Constraints

- ADR 0001, 0002: `gui_app` depends on `core_domain` and iced only; state changes only in `update`. Classification is
  a `core_domain` function with its own tests.
- ADR 0007: the tab strip, the groups and the badges are worked out in `sidebar::build` when their inputs change, and
  `view` only draws them; every new input of `build` is hashed in `fingerprint`.
- The switch to a warm repository goes through the window's reducer like any message. The window today is rebuilt
  with `Self::new` on every open and carries chosen state across by hand (`RepositoryOpened`): the warm switch must
  carry the same, plus what it skips opening.
- The closed-repository read stays file-only, inside the repository's own folder, with no link followed.
- Other sessions edit `gui_app/src/app.rs` and the sidebar files: commit by path; never stash, reset or switch.
- British English, sentence case.

## Approaches

1. **One repository live, the others warm** (his choice). The strip is drawn from the workspace's rows; a press on
   another repository's tab is a switch to that parked repository, reusing its connection. Builds on the parking that
   exists. Costs: a press on a cold repository still waits for the full open; background work runs for the open
   repository only.
2. **Every repository live at once** (not chosen). Tabs of several repositories side by side, each with its own
   worktree list, fetch and refresh. The window's code assumes one repository in about seventy places.
3. **Kinds from the files' contents** (set aside for the classification): reading `package.json` or solution files
   would classify more, but means opening files a repository controls. Names are enough for his repositories, and he
   can correct the rest.

## Calls made for him

Shown 2026-12-16 and not corrected:

- A badge on every tab; the repository's name in the window's title and at the start of the branch row.
- Classification by words in names, then top-level names; "Kind ▸" to correct; groups under All only.

New in this document:

- **Row tabs have no `×`**; tabs opened outside the workspace follow a divider and can be added as rows.
- **Repositories of the picked workspace are never dropped from the warm set.**
- **Parked repositories start nothing in the background**; a git action already running finishes onto its parked
  tab, keeps its result, and stops a chain there.
- **A whole-repository row always means its own folder**, in the strip and the sidebar (a change from round one).
- **Only the open repository's extra tabs follow the divider.**
- **A warm return refreshes quietly**, never covered.
- **The open repository is read for its top-level names too.**
- **A drag moves a repository within its kind's group only.**
- **Grouping can be turned off** from the sort control.
- **The Harness kind stays in the list** with nothing in it yet, because he named it.

## Left to the builder

- Names and shapes of types and messages; whether the warm switch is a new message or a path inside
  `OpenRepository`.
- Exact spacing of the badge on a tab and of the divider, within the tokens.
- Whether "Kind ▸" is a submenu or opens a small list like the arrow's.

## Checks

- **Tests, written first.**
  - `core_domain`: each of his fifteen repositories gets the kind in the table; word splitting (camel case, a run
    of capitals as in `SFAPlus`, dots, dashes); whole-word matching ("azurecloudide"); the parent folder counts; top-level names only when the name
    gives nothing; a chosen kind wins and "Automatic" drops it; an unknown saved kind loads as automatic; forgetting
    drops the choice.
  - Settings: the choices, folds and the grouping switch survive save, load and `merge_window_settings`; an old file
    loads.
  - The read: top-level names listed, at most 200, nothing opened, a link not followed, a missing folder gives none;
    the open repository is read for its names; GitCthulhu is Tools while open.
  - `gui_app`: the strip with a workspace picked (rows in order, names, badges, the divider, extra tabs, a missing
    row); a press on another repository's tab switches with that tab in front; coming back to a warm repository runs
    no opener and keeps a half-written message and the selection; its tab in front is refreshed quietly after, with
    no cover; a failed warm connection falls back to the full open, and a failed full open shows the open-failure
    screen; a whole-repository row opens its own folder, open or closed; the picked workspace's repositories are never dropped from the warm set;
    nothing runs for a parked repository on an auto-fetch tick; a git action finishing on a parked repository keeps its
    result there, runs no reload, stops a chain, and reports a failure with the repository's name; the title and branch row in each case; groups under All, folded and filtered; a drag stays in its group;
    grouping off gives today's list.
- **Off-screen render** at 1282×832 and 1000×600, text size 12, 14 and 18: the strip with a workspace of three rows
  from three repositories plus an extra tab; the badges under All; the grouped list, folded and filtered; the
  Kind menu.
- **`perf_harness`** before and after, in one process with the order alternated.
- **By hand**, with grego's leave: his own CIM Wolt workspace, back and forth between its three places.

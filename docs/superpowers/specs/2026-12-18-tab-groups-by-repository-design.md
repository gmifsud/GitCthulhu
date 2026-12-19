---
status: approved
date: 2026-12-18
---

# Tab groups by repository

Short design. Approved by grego on 2026-12-18 ("Yes, plan it"). It follows round three
(`docs/superpowers/specs/2026-12-17-tab-strip-round-three-design.md`) and changes only how the strip groups and
names its tabs.

## Why

grego, 2026-12-18: "when both repos are in the branch main i wont be able to decipher them i need to have in the
workspace any branch or worktree pertaining to repo form part of a group of tabs for that repo. Its doesnt have to be
bombastic just that on the horiztonal workspace tabs the repo has to make an appearance".

Today the strip groups tabs by kind, and by organisation for Backend and Frontend. Two repositories of one kind share a
group, and a group's label shows only when there is more than one group. So `BA main` and `IB main` side by side say
nothing about which repository each is; the two-letter badge is too terse to read as a name.

## Goals

- Every tab below the pinned row sits in its repository's group, and the group says the repository's name.
- A pinned tab says its repository's name itself, since the pinned row mixes repositories.
- Quiet: a small muted name, as the group labels are now. Nothing bigger.

## Non-goals

- The badge, the one-line tab, the 280 px cap, wrapping, the 40 percent height cap, option A, "Kind…" and
  "Organisation…" stay as built.
- The sidebar's own groups (kinds, split by organisation under All) do not change.

## Anti-goals

- A tab whose repository cannot be told from its neighbour's.
- A tab drawn twice or nowhere (round three's rule stands).

## What grego sees

- **Groups by repository.** Below the pinned row, one group per repository, its tabs following on the same line and
  wrapping under it. The group starts with the repository's name in the small muted label style the kind labels use
  now: the name he gave the repository's own row in the picked workspace when he renamed it, else its folder name
  (`ISL-Backend`, `Frontend`, `QISL.Platform.Integration`). As typed, not in capitals. **The label is always drawn**,
  even when the strip holds one group. A label stays on the line of its group's first tab.
- **Order.** Groups are ordered by kind (the fixed order), then organisation (by name, none last), then the label
  ignoring case; so Backend repositories still sit together. Within a group the order is as now: the workspace's row
  order, then the open repository's other shown tabs in worktree order.
- **"Group by kind" off:** still one group per repository, labelled, in the order the repositories first appear
  (workspace row order, then the open repository).
- **Pinned row.** Each pinned tab reads the repository's name, muted, then the badge and the branch:
  `ISL-Backend [IB] main`. It replaces the organisation prefix (`QWK·`). The name is cut with an ellipsis to at most
  40 percent of the tab's 280 px; the branch takes the rest and is cut after it. The tip keeps the whole name, the
  folder, the path and the branch.
- **Under All** the same rules: the open repository's tabs form its group, labelled with its name.
- **Drags** stay within their group, which is now the repository's.

## Approaches

1. **Group by repository, sorted by kind** (picked). The repository becomes the group, kind and organisation become the
   sort key. Small change to the model, and the label slot already exists.
2. **Keep kind groups and add the repository name to every tab.** Each tab gets longer; with many tabs of one
   repository the name repeats on each. Set aside: grego asked for a group per repository.
3. **Nest repository groups inside kind groups** (two levels of labels). Heavier than he wants ("doesnt have to be
   bombastic"). Set aside.

## Calls made for him

- A repository's name in a group label comes from its own row's name in the picked workspace when he renamed that row;
  a worktree row's name is that tab's own and does not name the group.
- Labels as typed, not in capitals, so a repository reads as its folder does.
- The pinned name is cut at 40 percent of the tab so the branch keeps room.

## Left to the builder

- Matching a tab to its group by `same_repository_path`, so a worktree kept under another root still joins its
  repository's group.
- The name's width in the pinned tab measured with `text_measure` as the organisation prefix is now.

## Checks

- Tests first (`gui_app/src/sidebar.rs`): two repositories of one kind give two groups, each labelled with its folder
  name; a renamed whole-repository row names its group; a renamed worktree row does not; labels are drawn with one
  group; order by kind, organisation, name; "Group by kind" off still splits by repository, in first-seen order; a
  pinned tab carries its repository's name and no organisation prefix; a tab is never drawn twice; a drag stays in its
  repository's group. Round three's tests that assert kind labels change to repository labels.
- Off-screen render at 1282×832 and 1000×600, text size 14 and 18: the QISL workspace with Backend and ISL-Backend
  both on `main`, with pins; under All.
- `perf_harness` before and after.

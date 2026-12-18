---
status: approved
date: 2026-12-18
---

# Repository boxes in the tab strip

Short design. Approved by grego on 2026-12-18 (his sketch, then "A" for the background). It changes how the groups
built in `141453b` (`docs/superpowers/specs/2026-12-18-tab-groups-by-repository-design.md`) are drawn; the model does
not change.

## Why

grego, 2026-12-18: "i dont like how the repository is taking so much space and we cannot have a row for each repo
otherwise its gonna get messy. I was thinking rows should be created when there are too many tab groups on a row and
the repository would just be a title around the worktrees using a subtle colored background grouping the worktrees"

```
Backend                ISL-Backend
Wt1 | Wt2 | Wt3   | Wt11 | Wt22
```

Today every repository group starts a line of its own with its name inline before its first tab, so a few small
repositories take a line each and the name eats room on the tab line.

## What grego sees

- **Each repository is a box:** its name as a small muted title on top (the label `141453b` already works out), its
  tabs on one line underneath, on a subtle background.
- **Boxes sit side by side** in one wrapping row; a box moves to the next line whole when it does not fit. A box
  whose tabs are wider than the strip wraps its own tabs inside it and takes the strip's width.
- **Background (his call, option A):** one neutral tint for every box, a little lighter than the strip and unlike an
  inactive tab's fill, with a hairline border and the tab radius. No per-repository colour.
- **Unchanged:** the pinned row first, on a line of its own, no box; the order of groups (kind, organisation, name);
  the badge on every tab; the 280 px tab cap; the 40 percent height cap and its scroll to the front tab; drags within
  a repository; the busy chip's slot and `+` after the last box; a tab never drawn twice.
- **"Group by kind" off** and **under All**: the same boxes.

## Approaches

1. **Boxes in one wrapping row** (picked, his sketch). A view change only.
2. **Keep a line per repository with the title above the tabs.** Still a line each: the mess he named. Set aside.
3. **Per-repository tints** (option B). Competes with the worktree colours on the tabs. He chose A.

## Left to the builder

- Which existing design token (or a mix of two) gives the box's fill; the box's inner padding and the gap between
  boxes (small: about the tab gap).
- Whether iced 0.13's `Row::wrap` inside a box inside a wrapping row wraps the inner tabs at the strip's width; check
  by render, and say what was done if it does not.

## Checks

- Off-screen render at 1282×832 and 1000×600, text size 14 and 18: the QISL workspace (Backend and ISL-Backend on
  `main`, Frontend, with two pins); a workspace of many small repositories (boxes share lines); one repository with
  twenty tabs (its box wraps inside); under All. Every shot looked at.
- `cargo test --offline --workspace`, clippy, `perf_harness` before and after.

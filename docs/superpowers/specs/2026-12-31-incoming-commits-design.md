---
summary: "Incoming commits: a mark in the graph and an Incoming window — design (short)"
status: built
type: note
language: en
---
# Incoming commits: a mark in the graph and an Incoming window — design (short)

Asked by grego, 2026-12-31: "i need to be able to view incoming coming commits without actually getting those commits
in my local branch what are my options". Of the options offered he chose both: a mark in the graph, and a window like
the Outgoing one.

**Status: approved by grego, 2026-12-31 ("agree with all suggestions"): ↑ becomes violet, and incoming rows are on at first with the switch. Built 2026-12-31. Two things differ from what is written below: the dot of an incoming commit is filled, because every other dot is already a ring, and the Incoming window is its own list type in the code with the direction said in the protocol.**

## Intent

After a fetch, read what a pull would bring before pulling: which commits, which files, and the code. Nothing here
moves a branch, merges, or touches the working tree.

## What the code does today

- The history is read from the local branches and `HEAD` only (`local_history_tips`). **A fetched commit that is on no
  local branch is not in the graph at all**, in the table or as cards. So there is nothing to put a mark on yet: the
  first part of this design is to bring those commits into the graph.
- The only signs of incoming commits are counts: "Pull ↓3", the ↓3 badges on branches, the status bar.
- The Outgoing window reads `upstream..branch`. Its reads, its file tree and its comparison take any list of commits,
  so the other direction needs one new read and no new comparison code.
- The up arrow of an unpushed commit is drawn from one function for the table and the cards (`a93d9e6`). It is in the
  accent (orange), though the settled rule is "incoming is blue and outgoing violet".

## Part 1: incoming commits in the graph

```
 Refs              Graph   Description            Date            Author   Commit
 [origin/main]     ○       Fix the lease          31 Dec 09:10    Ada      ↓ 9f8e7d6
                   ○       Add resolver           31 Dec 08:40    Ada      ↓ a1b2c3d
 [HEAD → main]     ●       Rename field           30 Dec 17:02    grego      51c0ffe
```

1. **What is shown.** The history also starts from the upstream of every local branch that has one. The commits that
   are fetched and on no local branch appear in their place in the graph: above the branch when it is only behind, on
   a lane of their own when it has also moved on.
2. **How they are told apart.** A blue ↓ before the hash, in the table and on cards, from the same one place as ↑. A
   hollow dot on the lane, and the summary in the muted ink, so a row that is not in any local branch never reads as
   one that is. The upstream's own pill (`origin/main`) sits on its tip as remote pills do.
3. **Which commits get the mark.** Those reachable from a local branch's upstream and from no local branch or `HEAD`:
   the mirror of the unpushed mark ("on no remote"). At most 1000 are marked, as with unpushed.
4. **They are as old as the last fetch.** Nothing here fetches. The Fetch button's tip already says when that was.
5. **They can be read like any commit:** click one for its files and diff, select several, right-click for the usual
   menu (cherry-pick, create a branch here, compare). Nothing is added that changes a branch.
6. **A switch in the filter bar, "Incoming", on at first and kept between runs.** Off gives the graph as it is today.
7. After a pull they are ordinary commits and the marks go.

## Part 2: the Incoming window

The Outgoing window, pointed the other way: the same three panes (commits, the files of the selected commits as one
tree, the code), the same keys, read-only.

```
 Incoming · Backend · main  ←  origin/main        3 commits · fetched 12 min ago     [Refresh]
```

1. **What "incoming" is here:** the commits the upstream has and the branch lacks (`branch..upstream`), for that one
   branch. At most 1000; the title says when the list is cut.
2. **What the code pane compares:** as in the Outgoing window, the file before the oldest selected commit that touches
   it against the file after the newest. It shows **what those commits changed**, not what the working tree would
   look like after a pull.
3. **When the branch has also moved on** (ahead and behind), a line under the title says so: "main also has 2 commits
   that origin/main lacks: a pull will merge or rebase". Whether that pull would conflict is not worked out.
4. **No upstream:** there is nothing that can be incoming, so there is no button, and the palette's command is greyed
   with that reason. **Upstream gone:** the window says so in place of the panes.
5. **Nothing incoming:** "Nothing incoming: main has everything origin/main had at the last fetch (12 minutes ago)".
6. It stays on the worktree and branch it was opened for, names them in the title, and refreshes when that branch or
   its upstream moves (fetch, pull, commit). The Outgoing and Incoming windows can be open together.
7. Nothing in the window changes the repository, and it does not fetch.

**Where it opens from**

- The behind count becomes a button of its own beside Pull, "↓3", tip "Review incoming commits": the mirror of "↑3"
  beside Push. Pull itself reads "Pull".
- Ctrl+P: `> Review incoming commits`.
- The right-click menu of a worktree, tab or local branch, under "Review outgoing commits". For a branch that is not
  checked out it reads that branch without switching to it.

## How it is built (my calls)

- **`git_adapter`:** the history's tips gain the upstreams of local branches; one read for the marked ids (`rev-list`
  of those upstreams, `--not --branches HEAD`, 1000 at most), run beside the unpushed read. `incoming(branch)` is
  `outgoing_up_to` with the two ends swapped and returns the same list type.
- **`core_domain`:** `ViewEvent::IncomingUpdated` and a set of ids in the state beside `unpushed`; a direction on the
  list the window is sent. A port method with a refusing default, as the other optional reads have.
- **`gui_app`:** `IndexRow` gains `incoming`; the arrow function returns either arrow. The window's plumbing in
  `outgoing_window.rs` is keyed by direction, so two windows can run.
- **Protocol:** version 2 of the Outgoing window's: the `outgoing` message gains `direction` and `fetched_at`. One
  .NET window class draws both; only its words and the title's arrow differ.
- **Speed (ADR 0007):** a few more tips for the walk and one more `rev-list` per load; rows are still built only when
  in view. Measured with `GITCTHULHU_PERF=1` on Backend before it is called done.

## Two things for grego to say

1. **The colour of ↑.** With a blue ↓ beside it, should ↑ become violet in the table and on cards, as the rule says,
   or stay orange? Recommended: violet.
2. **Incoming rows in the graph on at first**, with the switch to turn them off? Recommended: yes.

## Not in this round

- Fetching from the window, or a fetch before it opens.
- Showing what a pull would produce, or whether it would conflict.
- Remote branches that have no local branch: they are not in the graph today either, and stay out.
- Acting on commits from the window.

## Checks before it is called done

Tests first, on real repositories: behind only, ahead and behind, no upstream, an upstream that is gone, an upstream
shared by two local branches, a commit incoming to one branch and already on another, a cut list, the switch off.
The real window rendered off-screen as the table and as cards, dark and light. Clippy and the workspace tests, then
the resolver's own tests.

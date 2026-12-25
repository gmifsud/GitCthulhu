---
summary: "Load speed: measurements and fix plan (2026-11-25)"
status: pending
type: note
word_count: 1718
language: en
---
# Load speed: measurements and fix plan (2026-11-25)

Triage item 1 in [`2026-11-24-usability-triage.md`](2026-11-24-usability-triage.md). The measurements use the instrumentation added in `067d787`.

## How to measure

```powershell
$env:GITCTHULHU_PERF = "1"
$env:GITCTHULHU_PERF_LOG = "C:\temp\app.log"        # default: %TEMP%\gitcthulhu-perf.log
$env:GIT_TRACE2_PERF = "C:\temp\trace2.txt"         # every git child process, timed
.\target\release\git_cthulhu.exe D:\Repos\Backend.worktrees\feature\external-services-tenant-execution-isolation
```

The app log's labels are:
- `startup`, `first-frame`, `usable` (the loading cover is gone);
- `load` and its parts: `status`, `log`, `branches`, `stashes`, `tags`, `unpushed`, `line_counts`, `remotes`. Since P4 a tab's load logs `load-graph`, `load-changes` and `load-extras` in place of `load`;
- `read-slot-wait`, and the `probe` / `probe-open` / `probe-status` spans;
- `repository-loaded`, the `tab-restore-*` marks, `history-page` and `msg`.

## Measurements: D:\Repos\Backend, release build `067d787`

The repository has 95 local and 349 remote branches, 50 worktrees and 16,812 commits. Each git process costs about 90–150 ms.

**Run 2: warm cache, 1 restored tab**

| Phase | Time |
|---|---|
| Launch → first frame | ≈1.6 s |
| Active tab load (serial) | **3.48 s**: status (gix) 1.13 · log 0.55 · branches 0.43 · stashes 0.33 · unpushed 0.47 · line_counts 0.42 · remotes 0.15 · tags 0.004 |
| **Usable** | ≈5.3 s after launch |
| History streaming to 5,000 | ≈0.6 s (≈35 ms per 300-commit chunk); not a problem |
| **Worktree probes** | **49 probes, 44.2 s of work**, 2 at a time, from 1.6 s to **26 s**. Each is ≈0.45–0.9 s of in-process gix status; one took 5.7 s. They include other repositories (`D:/Repos/BMIG`, `D:/Repos/FFN-Release-SaaS-BE`). |
| `read-slot-wait` | climbs linearly to **23 s** for the last probes |
| UI messages | none over 50 ms (update + view) |

**Run 1: first launch of the day, 5 restored tabs**
- **8.7 s before the first git process.** This is in-process only, most likely a cold disk cache: 1.8 GiB of packs plus 1.7 GiB of loose objects.
- The active tab's reads finished only at ≈16 s, because restored tabs and probes shared the 2-slot gate.
- 103 git processes in 49 s.

## Diagnosis

1. **The probe storm is the 20 s.**
   - Each worktree without a tab, about 50 of them, gets a full gix status: index stat walk, untracked walk, and tracking processes.
   - The probes run through the same 2-slot read gate (`jobs.rs` `READ_SLOTS`) as foreground loads.
   - So any foreground read that starts during the storm waits up to about 23 s: tab restores, a tab switch, and the refresh after every commit, fetch or merge.
   - **The storm reruns on every refresh and tab close.**
2. **The foreground load is serial:** 3.5 s for eight independent reads, all before the cover lifts.
3. **Cold start:** the repository's storage is bloated, so `git maintenance run --task=gc` helps every client.

## Fix plan (to be written as a superpowers plan and executed task by task)

| # | Fix | Expected effect |
|---|---|---|
| P1 | **Foreground priority in the read gate.** Foreground loads (active tab, restores, refreshes) get their own reserved slot, or a priority queue, so they never wait behind probes. The gate today is a condvar with `notify_one` and no order. | Removes the up-to-23 s waits; tab switches and post-action refreshes become ≈3.5 s or less |
| P2 | **Probes start after `usable`, and do not rerun on every refresh.** Re-probe only on an explicit refresh, on tab close for that worktree only, or on a timer measured in minutes; cache results by worktree with a timestamp. | No storm after each git action |
| P3 | **A cheap probe.** A dirty check only: gix status with an early exit at the first change, no untracked walk (or a capped one), no tracking processes. Probe only the worktrees shown (WIP rows, the Explorer's worktree list), lazily. | ≈0.5 s → tens of ms each, and fewer of them |
| P4 | **Two-phase foreground load.** Phase A (log 100 + branches + HEAD) lifts the cover; status, stashes, unpushed, line_counts and remotes arrive as separate messages afterwards. Run the independent reads in parallel within the one load, keeping total concurrent repository opens within the page-file budget that `READ_SLOTS` exists for. | Usable ≈1–1.5 s after launch instead of ≈5 s |
| P5 | **Fewer processes and opens:** cache one gix repository handle per adapter instead of `gix::open` per method; read remotes from gix config; drop the duplicate `git remote` and `rev-parse --verify HEAD`; take HEAD tracking from `branches()`'s `for-each-ref`. | ≈0.5–1 s off each load |
| P6 | **Refresh splice:** a refresh re-reads the first page and splices it onto the loaded history, instead of re-reading `history_limit` (5,200) commits and rebuilding the whole DAG. | Post-action refresh no longer scales with how far you've scrolled |
| P7 | **Lazy background tabs:** restored tabs load when first shown, not all at launch. | Launch with many tabs ≈ launch with one |

Suggested order: **P1 + P2** first (small, the biggest win), then P3, P4, P7, P5 and P6. Re-measure with the commands above after each step, and record the numbers in this document.

## Progress

**P1 + P2 implemented (2026-11-25); not yet re-measured.**
- P1: `jobs.rs` `read_slot(ReadKind)`. Background reads (probes) may hold at most `BACKGROUND_SLOTS` = `READ_SLOTS - 1` = 1, and none starts while a foreground read waits. The total stays at `READ_SLOTS`. Release wakes every waiter (`notify_all`). `read-slot-wait` now logs `kind=`.
- P2: `app.rs` `probe_unopened_worktrees` defers while the window is held, and `update` starts the pass once it is free. A probe is a cache (`WorktreeProbe::wants_read`): it is read again only when it is new, marked stale by an explicit Refresh, or older than `PROBE_MAX_AGE` (5 min, `ProbeTick`). A catalogue reload after a checkout or a worktree change reads only new worktrees, and closing a tab reads only that worktree. A `probe-pass` mark logs how many probes each pass reads.
- To check: `usable`, the foreground `read-slot-wait` (expected ≈0 during probes), and the `probe-pass` count after a checkout (expected 0).

**P3 implemented (2026-11-26); not yet re-measured.** It differs from the table above, because tracing the code showed:
- Only two places show a probe: the WIP row of the *inspected* worktree and the Inspector. `wip_rows()` keeps the active and inspected rows only, and the Explorer's worktree list shows no status. So "probe only the worktrees shown" means probing only the inspected worktree.
- The Inspector lists every changed file. A dirty-only early-exit check would have to be followed by a full read straight away, so there is no dirty-only check.

What changed:
- `start_probes` reads only the inspected worktree without a tab, so launch, Refresh, checkout and tab close start no probe. Probes of worktrees inspected earlier stay as a cache, and P2's freshness rules still apply.
- A probe calls the new port method `GitRepository::status_without_tracking`, which skips the 2–4 `git` processes for ahead/behind. The read-only view never shows it.
- A first read is `Foreground` (someone is waiting on the Inspector); a re-read of a shown status is `Background`.
- While the first read runs, the Inspector says "Reading its status…" instead of guessing clean. When the read lands, or flips clean/dirty, the worktree is inspected again: clean shows its branch tip, dirty its changes.
- Expected: no `probe` spans at all until a worktree is clicked, then one `probe-pass` of about 0.3–0.7 s.

**P4 implemented (2026-11-28); not yet re-measured.** A tab's load (`begin_refresh_for`: launch, Refresh, restores, the refresh after every git action) reads in three parts (`jobs.rs` `LoadPart`), each a foreground job that opens the repository once:

| Part | Reads | Starts | Lands as |
|---|---|---|---|
| `load-graph` | log, branches, tags | at once | `RepositoryLoaded`: ends `loading`, lifts the cover |
| `load-changes` | status, then line counts | at once, in the other read slot | `RepositoryDetailsLoaded` |
| `load-extras` | stashes, unpushed, remotes | once the graph lands | `RepositoryDetailsLoaded` |

- The plan put HEAD in phase A; it comes with branches (`is_head`). Tags (≈4 ms) are in the graph part, so tag pills never pop in.
- At most two parts run at once, which is the `READ_SLOTS` budget. The extras part waits for the graph part so it never delays the cover.
- A load has a generation (`load_generation`), and a part of an older load is dropped. `AppState::apply_details` never changes `loading`, so a late status cannot end a git action started after the cover lifted.
- When a part lands, the selection, the marks, the history rows (`history_generation`) and the Compare lookups catch up. The diff is read again when it shows a file and status arrived, or a stash and stashes arrived, or when the selection changed.
- Opening a repository (`open_and_read`) still reads everything in one go, because the open fails when status cannot be read.
- Labels: `load-graph`, `load-changes`, `load-extras` and the `details-loaded` mark. Expected: `usable` ≈ startup + `load-graph` (≈1.0 s of reads), status ≈0.5 s later.

**P7 implemented (2026-11-28); not yet re-measured.** A tab now loads the first time it is shown, in front or inspected (`WorktreeSession::load_on_show`):
- **Launch:** a tab put back behind the remembered front one gets its adapter (cheap) but no load. The front tab loads as soon as it opens, and the main worktree's tab loads with the launch as before. A launch with N remembered tabs reads two tabs, not N + 1.
- **Taking back a parked repository:** its other tabs are no longer all reloaded; each reloads, and so is checked against git, when next shown.
- **Where loads start:** `GitApp::load_shown_tabs`, called from `update` before the hold check, starts the load of a waiting tab that is in front or inspected. It catches every way a tab comes forward, and the cover holds at once.
- **Inspecting a tab not loaded yet:** the Inspector says it is reading (`changes_pending`) until its first status lands, then inspects it again, so a clean tab shows its tip as a probed worktree does. `RepositoryDetailsLoaded` now names its `LoadPart` for this.
- **Labels:** `tab-restore-lazy` (a tab put back without a load) and `tab-shown-load` (its load starting when shown). Expected: one `load-graph` for the main tab and one for the front tab at launch, whatever the number of tabs.
- **Possible follow-up:** when the front tab is not the main worktree, the main tab still loads at launch, because `RefreshRepository` runs before the remembered tabs are known.

**P5 and P6 implemented (2026-12-25), measured on their own, not in the whole app.**

P5, fewer git processes: tracking asks git once (`for-each-ref`) instead of up to four times, and the remotes and what `unpushed` starts from are read by gix. A load starts 6 git processes instead of 10. One adapter call each on `D:\Repos\Backend`, warm cache, release build, old and new in turn, medians of 8:

| Read | Before | After |
|---|---|---|
| status | 940 ms | 825 ms |
| unpushed | 331 ms | 146 ms |
| remotes | 130 ms | 7 ms |

P6, a refresh that leaves the history alone. Not the splice that was planned: what decides the log is where the local branches and HEAD point and where a shallow clone stops (`HistoryRoots`), so the graph part reads those first (about 18 ms) and leaves the log out (about 270 ms for 5,200 commits) when they are as they were.
- The loaded commits, the walk for older ones and the rows stay. `history_generation` goes up only when something on the rows changed (`AppState::changes_history`), so staging a file no longer has the rows made again.
- A commit, a checkout to another commit, a moved or deleted branch, and Refresh asked for by hand read the log in full, as before. So does a refresh after a page of older history failed.
- A branch that moves while the log is being read leaves the roots unrecorded, and the next refresh reads again.

Not built, after measuring (`perf_harness`, 1,100 branches, 5,000 commits, 16 worktrees):
- The whole window is built in 4.7 ms, of which the Explorer is 2.1 ms; a frame at 60 Hz is 16.7 ms.
- A streamed chunk of older history makes every row again in 8.7 ms, at most 17 times until the cap of 5,000.
- The history search grouped refs per commit by looking through every ref; it now groups them once.

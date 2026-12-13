# Usability and speed triage (testing feedback, 2026-11-24)

## Status: every request, one list

Kept up to date with each change; check it before starting work. ✅ done · 🔧 in progress · ⬜ open.

| Request | Item | Status |
|---|---|---|
| Worktree load is too slow | 1 | 🔧 P1–P4, P7 done (`4e83df2`, `1b18b94`, `680132f`, `5a42f7c`); P5 fewer processes, P6 refresh splice, incremental streaming, ADR 0007 view fixes open |
| Merge from a commit row; no-op merge; git's error text; busy refusal | 3 | ✅ `a58c80d`, `6142c58`, `58c99f7`, `3be2d09` |
| Context menus stick | 6 | ✅ `fb1c69d` |
| Settings is a modal that hides the app: make it a horizontally tabbed panel with the app visible | 9 | ✅ built 2026-11-29 (tabs: Appearance, Git, Changes, Worktree tabs, Agents and models); seen on screen. Git tab: below. A hover tip from the graph underneath could draw over the panel: fixed 2026-12-13 (row "Settings look and movement") |
| Unversioned files cannot be hidden; a setting to turn them off | 4 | ✅ built 2026-11-29: Settings → Changes, plus Hide/Show in the list. Rendered off-screen; Hide clicked |
| Graph takes half the screen; Refs truncated; columns not resizable or reachable | 2, 7 | ✅ built 2026-11-29: Graph and Refs fit the rows in view (Refs up to a fifth of the pane); all six columns are always there and drag by their right edge (saved; double-click is automatic again); the list scrolls sideways when they do not fit; headings stay put. Rendered off-screen at 1282 px with real pointer events |
| Pane split ratios not kept between launches | 7 | ✅ built 2026-11-29: every layout's splits, the Explorer's width and fold, the layout and the terminal's height are kept between launches and when another repository is opened; restored within the bounds a drag has. Rendered off-screen. The window's size, place and maximised state are kept too, on Windows only (`window_place.rs`, the system's own window placement): run on a hidden desktop across monitors of 100% and 150% scale, with the monitor gone, and with a save that hangs |
| File tree: deselect, Escape, kind badges, folder counts, collapsible pane, folder selection | 4 | ✅ built 2026-11-29: click again, blank space or Escape deselects; folder boxes (with a partly-marked state); A/M/D/R/C/U badges and full-path tips; folder +/− totals; the Inspector folds to a rail (saved, Ctrl+Shift+I). The head above the list no longer changes size when a file is picked; Discard moved to the toolbar. Rendered off-screen with real pointer events. Which sections are folded is still not saved |
| Git settings: pull mode, default `--no-ff`, fetch `--prune`, auto-fetch, push after amend | 9 | ✅ built 2026-12-02: Settings → Git. Pull is fast-forward only (the default), merge or rebase, each naming its own flags so `pull.ff` / `pull.rebase` cannot change it; the Merge dialog's `--no-ff` box starts from the setting; Fetch can `--prune`; auto-fetch every 1–30 min fetches the tab in front when idle and no dialog is open, never covers the window, reloads only when git reported a change, and is in Activity only when it brought something or failed; "after an amend or rebase, force push with lease without asking" skips only the confirm, only where Push already offers Force push. Every default is the old behaviour. Rendered off-screen at 1282×832 and 1282×600 with real pointer events. Not yet tried against `D:\Repos\Backend` |
| Compare with a Ctrl+P-style lookup | 8 | ✅ built 2026-12-03: Compare's three drop-downs are field-shaped buttons that open the Ctrl+P palette over Compare, ranked by the palette's fuzzy score. A side lists the working tree, HEAD, the conflict stages (for a conflicted file), branches, remotes, tags and the loaded commits (`b:` `t:` `c:` scope it); the file picker lists changed files, conflicts first. Ctrl+P over Compare opens the file picker (before, the palette opened hidden behind Compare). A commit side reads as ten characters. The typed-revision fields stay. Rendered off-screen with real pointer events. Lists only changed files, not every tracked file |
| Look: radius, shadow and spacing tokens | 6 | ✅ `1e9780d` (2026-12-05): `DesignTokens` has `radius`, `shadow` and `space`, named by role. 12 radius roles: pane, joined, tag, row, item, control, tooltip, tab, tile, popup, dialog and capsule. Two shadows: popup and drawer. The gaps take the design system's names. Every radius literal and inline shadow in the views is on a token, and every element keeps its look except these. Menus, the palette, the branch popup and the sheets go to radius 8 (from 6) with the popup shadow. Dialogs (confirms, branch, clone, worktree forms) go to radius 8 and gain the popup shadow. Settings keeps radius 8 and now uses the popup shadow instead of its own. Compare gains the shadow. Context-menu items were already inset, and are now concentric by rule (`radius.item = radius.popup − space.popup_inset`). The design export stamps radius, shadow and spacing from the code, and `tokens.json` uses the role names. Rendered off-screen at 1282×832: main window, context menu, Settings, Compare, Ctrl+P palette. Most spacing literals in the views are still literals. |
| Kilo commit message quality | 5 | ✅ built 2026-12-06 (`1e28391`, `a80281f`, `2f850fb`, then the review's fix: reads stop at the diff budget, and the ✦ check is O(1)). Live check 2026-12-06 on `D:\Repos\Backend` with `z-ai/glm-5.4`: staged-only gave a good subject in the repository's style, but the body stopped mid-sentence. The amend failed with `finish_reason=length`. The model's reasoning counts against `max_tokens`. Fixed: the budget is 4,000 (`fa5fae0`), and a cut-off reply keeps only a finished subject and says so (`2499bef`). Re-checked by grego 2026-12-08: working well. Design: `docs/superpowers/specs/2026-12-05-kilo-commit-messages-design.md`. Causes found: the prompt and parser kept a title only; a fallback to the model's `reasoning` field returned its own thinking; ✦ described the marks or selected file, not what Commit commits; there was no style context; a byte cut panicked on non-ASCII text. Fix: ✦ describes what Commit will commit (staged files; the last commit plus staged files when amending; all changes when nothing is staged). The request carries the file list with kinds and counts (up to 200, then a count), diffs capped at 3,000 characters a file and 12,000 in all, 15 recent subjects and the branch. Kilo asks for a subject in the repository's style plus a body when needed, with `max_tokens` 400. A reasoning-only reply or a refusal is an error. Not yet tried against the gateway: one ✦ with files staged and one while amending, on `D:\Repos\Backend` |
| Detached HEAD in a worktree: no clear way to create a branch, publish it or set an upstream (Publish failed) | new | ✅ built 2026-12-08 (`3013d25`, `6d51acd`, `2501099`, `3215cce`, review fixes `bdc19f6`). On a detached HEAD the branch line reads "Detached HEAD: create a branch to push" and Push becomes "Create branch…", which opens Create at `HEAD`. Ctrl+P's Push and Publish give the same reason, so they no longer fail with "HEAD is not on a branch". Create has "Publish to origin" (off by default, shown only while "Checkout branch" is ticked): create, check out, then `git push --set-upstream`. If that push fails, the new branch stays and the screen re-reads. Rename's tip on a detached HEAD: "No branch to rename here: Create makes one at this commit." The current branch's menu has "Set upstream…" when it has none: the Ctrl+P palette lists remote branches (never `origin/HEAD`), then `git branch --set-upstream-to`. It never replaces an upstream. Reviewed by a fresh reviewer; rendered off-screen at 1282×832 (top bar, Create with the box, the box going when Checkout is unticked, Rename's tip). "Set upstream…" was not rendered (the harness has no right-click). Not yet tried on `kuana-editor`'s detached worktree. Design: `docs/superpowers/specs/2026-12-08-detached-head-branches-design.md` |
| Diff in a separate window, drawn by the conflict resolver's editor component (never surfaced in GitCthulhu yet), so the graph can take the window's full height | new | 🔧 in design 2026-12-08: one diff window that follows the selection and can stage, a long-lived `cthulhu-resolve diff-window` fed over its standard input and output (design approved 2026-12-08: `docs/superpowers/specs/2026-12-08-diff-window-design.md`); plan `docs/superpowers/plans/2026-12-08-diff-window.md`. 🔧 built 2026-12-09, by hand check pending (`9f319f9`..`e44a90d` on main, 18 commits, not pushed). A "Diff window" toggle in the top bar starts `cthulhu-resolve diff-window` once and keeps it fed over stdin/stdout. While the window is starting or on, the Diff pane is hidden in every layout and B / W / F is gone. The choice is saved; from the welcome screen it starts with the first repository. The window shows the selected file side by side, as whole files. A commit with several files gets a file list. Stage hunk / Discard hunk work on unstaged files, and Unstage hunk on staged ones; the Diff pane now says Unstage too. Discard confirms in the window. Keys: F7 hunks, F8 files, Alt+S, Alt+D, Ctrl+F. A request about a diff that has since changed (another tab, a refresh, a hunk already applied) says "The diff changed: try again" and runs nothing. If the resolver is not built, the toggle says how to build it. If the window stops, the Diff pane comes back. Each task was reviewed, then the whole change by a fresh reviewer, with its fixes re-reviewed. Rendered off-screen at 1282×832: the toggle off, and on (no Diff pane, the graph full height). Checked by hand on Windows on 2026-12-09, on a scratch repository; grego's settings were backed up and restored byte for byte. What worked:
| Collapsible section headers should stand out from the section they fold; and what B and W do | new | ✅ built 2026-12-10: Explorer groups (Local, Remote, Worktrees, Stashes, Tags) and Changes sections (Staged, Changes, Unversioned) sit on a band one step up from the panel (`bg_chrome` #151619 on `bg_sidebar` #111214), raised on hover as before; one shared style in `view/chrome.rs`. Rendered off-screen. B / W explained: W gives the Diff at least ~64% of the Graph/Diff stack and the Graph column at least 78% against the Inspector; B keeps the saved splits. Rendered in Log: W visibly grows the Diff and narrows the Inspector |
| The diff window looks very basic: make it look like the JetBrains side-by-side diff | new | 🔧 design approved 2026-12-10 (`docs/superpowers/specs/2026-12-10-diff-window-look-design.md`): syntax colouring, line numbers, changed-line and word tints, pane headers, a toolbar, scrollbar marks, charcoal background; side by side only. 🔧 built 2026-12-11 (`97d4dc5`..`0cd87b5`, subagent-driven, each task reviewed, then a whole-change review and its fix wave): syntax colouring retuned to a JetBrains dark palette (keywords, strings, comments, numbers, JSON keys, XML tags; nothing left unreadable, no bold), line numbers for both sides in the middle gutter (sized to the file), only changed lines tinted (green added, blue changed with stronger changed-word tint, grey removed), pane headers (label + path), a toolbar (↑ ↓ through differences, ← n/m files →, k differences), bright scrollbar marks you can click, charcoal #1E1F22 background, no splitters (the panes share the width). The merge window keeps its look (a test guards it). AvaloniaEdit's TeX highlighter fails to load, so .tex shows uncoloured. Not yet seen by hand in the real window |
| Diff window after the JetBrains look (grego, 2026-12-11, screenshot): "not bad but too basic to have any value". The panels must be resizable (file list against the diff, and the two panes); the font is far too large and must be adjustable; the file list cuts every path to "QiSL.Platform.Integration.M…", so no file name is visible. Also seen in the screenshot: an added file leaves the whole left pane empty, with a full-height green band; the selected file is drawn in red; long lines run off the right edge | new | 🔧 in design 2026-12-11: grego chose a row-based diff component (a headless row model and our own row renderer, replacing the two synced editors in the diff window; the merge window keeps AvaloniaEdit). Round one: today's features on the new component, resizable file list and panes, an adjustable remembered font size, file names first with status letters, one pane for an added or deleted file, collapse unchanged, side by side / unified, soft wrap, select / copy / find. Later: line staging, all files in one scroll, ignore whitespace, editing. Design approved by grego 2026-12-12: `docs/superpowers/specs/2026-12-11-diff-component-design.md`; plan `docs/superpowers/plans/2026-12-12-diff-component.md` (13 tasks). 🔧 built 2026-12-12 subagent-driven, hand check pending (`b17d953`..`204f7df` on main, not pushed; ADR 0008; rulings and deferred notes in `docs/superpowers/plans/2026-12-12-diff-component-rulings.md`). The window now draws rows itself: side by side or Unified, Collapse unchanged (on by default; click a "⋯ N unchanged lines" row to open it), Wrap, one pane for an added or deleted file, a renamed file's old name in the left header. The file list shows a status letter, the file name, then the folder dimmed, and has a draggable splitter; the two sides have a draggable divider. Text size: Settings → Appearance → "Diff window text size" (8–24, default 12), or Ctrl+wheel / Ctrl+= / Ctrl+- in the window. The window remembers its size, place, splits and view choices. Select with the mouse within one side, Ctrl+C copies, Ctrl+A selects the side; Ctrl+F finds on both sides (F3 / Shift+F3, match case). Protocol 2: file status, old path, absent sides, font size. Each task was reviewed, then the whole change, with one fix pass. Rendered off-screen with real text (side by side, unified, wrap, added file, find, font 9 and 16, narrow list); three faults it showed were fixed. The hunk buttons are glyphs in the gutter (grego's call 2026-12-12: + stage, − unstage, ↺ discard, with tool tips), sized with the text. An intermittent failure in the app test suite (about 1 run in 7, a different test each time) was traced to the diff window's reader thread and timers looking up the UI dispatcher off the UI thread, present since 2026-12-08, and fixed (`3e24e4b`). Open: a conflicted file shows M in the list; the file's status is not shown in the pane headers (only a rename's old name is). **Checked by hand 2026-12-12** on grego's right-hand monitor, on a scratch repository, with a helper that could only act inside GitCthulhu's own two windows; the settings file and the window's state file were backed up and restored byte for byte (checksums compared), and the clipboard put back. What worked: the Diff window toggle (first click), following the selected file, the window reopening at its saved place and size, Ctrl+wheel text size (GitCthulhu saved 9), dragging the divider, the gutter + staging exactly one hunk (seen in `git diff --cached`), find (4 of 19, both sides marked), drag-select and Ctrl+C, Unified, a commit's file list with status letters and name first, picking a file, one pane for an added file, the list's splitter. Found: checked toggles and the find box's focus border are drawn in the Windows accent colour (red on grego's machine: the cause of the red he saw before); the hunk buttons' tool tips do not name their keys; the list's splitter is only 4 px wide and easy to miss. Fixed 2026-12-12 (`f4bba89`, `082d864`, `a710624`; reviewed): the window lays its own palette over the system accent (a test forces a red accent), the list's splitter is grabbed across 8 px, and the tips take their key names from the key map (the code already named the keys, so the tip seen without one in the hand check is unexplained). The Discard confirmation is a separate window and still takes the system accent. Not checked by hand: Wrap, Alt+S / Alt+D, Discard with its confirmation, F7 / F8, the text-size setting in Settings → Appearance |
| Diff window toolbar and headers (grego, 2026-12-12, with a screenshot of the JetBrains diff toolbar): "I would have loved to have a toolbar with buttons like as shown in the image. Aside from the commit revision number i would like to see the branch and make it easy to identify what code am i looking at". The screenshot: icon buttons for previous and next change, edit, previous and next file with "2/6 files", collapse; at the right the difference count, a side by side / one pane switch and a settings gear; under it each side's revision in the accent colour with the file path dimmed | new | 🔧 in design 2026-12-13. grego's calls: the header names the branch he is viewing the commit from; every button in the screenshot is included; the pencil is Jump to Source through an "Editor command" set in Settings; the lock icons are included. Design approved 2026-12-13: `docs/superpowers/specs/2026-12-13-diff-window-toolbar-design.md`; plan `docs/superpowers/plans/2026-12-13-diff-window-toolbar.md` (5 tasks). 🔧 built 2026-12-13, hand check pending (`3107d70`..`8d11bcb` on main, not pushed; rulings and deferred notes in `docs/superpowers/plans/2026-12-13-diff-window-toolbar-rulings.md`). Protocol 3: rebuild both programs together. Toolbar as in the screenshot, gear with Wrap and text size, headers with lock, branch, revision in blue and dimmed path, branch in the title; the pencil / F4 opens the file at the line through Settings → Git → "Editor command" (Rider: `rider --line {line} "{file}"`); left empty, only plain text and source types open in Windows' default program. Reviewed per task, with a security review, then as a whole; rendered off-screen with a red accent at 100% and 150%. **Checked by hand 2026-12-13** in the real window on a scratch repository, with the new Settings panel: the toolbar and the gear's native menu (nothing red), headers on a working-tree file and on an unlabelled commit under a branch filter (`feature/orders-intake · 15ca325`), unified view, Settings' search, its ready-made Rider command, dragging, the app usable behind it, and its place kept after a restart. F4 started Rider with the right file and line, including `--line 164` from an old-only row (old line 124); Rider's window was not seen at the line, because with no solution open it asks to trust the folder, which was declined. Not checked: a flash of a console window, the default program on a `.cs`. Found, older, not fixed here: a diff of a working-tree link follows it out of the repository (its own task card); a commit's file with accents in its name is read with git's escapes GitCthulhu sends only labels like `<short id>^`, `Index`, `Working tree` today, so showing a branch needs the protocol to carry it |
| Settings look and movement (grego, 2026-12-13): "Can we make settings a bit more presentable pls and allow for the modal move a bit not having is statically hide the application completely." | 9 | 🔧 built and reviewed 2026-12-13 (the review's fixes are in), waiting for grego's own look (design `docs/superpowers/specs/2026-12-13-settings-panel-design.md`, plan `docs/superpowers/plans/2026-12-13-settings-panel.md`, on main, not pushed). Settings is a 720×520 panel with no dimming, dragged by its title bar; it opens at the top right, then where it was left, and always stays inside the window. The app behind is fully usable, auto-fetch included; nothing under the panel reacts to the pointer (the hover tip of the row above is fixed, under every dialog too). One scrolling page in VS Code's style: section list, search, each setting with a title and a description, controls in the app's colours. Ctrl+Enter and other git shortcuts do nothing after a press in Settings until the app is pressed. Escape closes an open list, then clears the search, then closes Settings. Also fixed: opening Settings no longer says "Writing a commit message…"; a Kilo key or editor command typed just before quitting is saved. Rendered off-screen at 1282×832 and 1000×600, text size 12, 14 and 18, with real pointer and key events. Tick boxes and drop-down lists outside Settings (Amend, the branch, merge, stash and worktree dialogs, the log's filters) were restyled to match on grego's yes, 2026-12-13; rendered off-screen. By hand, the diff-window session used the search, the ready-made editor command, the drag, the app behind it and its place after a restart in the real window, 2026-12-13; grego has not said yet how it feels |
| Fonts of his own (grego, 2026-12-13): "i need UI font, text / buffer font  and mono font or terminal font to allow for custom fonts not just he ones in the dropdown. I need a lookup to existing fonts very important. Also i need to add my own font size or make the slider go down to really small" | new | 🔧 started 2026-12-13: three font settings that take any installed font through a searchable lookup, and sizes well below today's minimum |
| File names with accents or special characters are read wrongly from patches (found by the diff window toolbar's final review, 2026-12-13) | new | ✅ fixed 2026-12-13, tests first on real repositories. Git quotes such a name (`"b/caf\303\251.txt"`) and the quotes were stripped without decoding the escapes, so `café.txt` was listed as `caf\303\251.txt` and its whole texts and staging failed; a binary, empty or purely renamed file with such a name was missing from its commit altogether. One decoder in `git_adapter/src/diff.rs` now reads every header line, and a hunk's patch is written with the same quoting, so a name with a quote, tab or backslash can be staged too. The merge preview had the same fault and now reads `-z` lists; the other readers already did. Not looked at in the running app. |
| A changed line that starts with `-- ` (an SQL or Lua comment) or `++ ` goes missing from the diff (found while fixing the file names, 2026-12-13) | new | ✅ fixed 2026-12-13, tests first on a real repository. Git prints such a line as `--- …` or `+++ …`, which `parse_patches` took for a file header even inside a hunk: the line was dropped, an added one renamed the file in the list, and staging the hunk was refused ("patch does not apply"). Those headers are now read only before a file's first hunk. Not looked at in the running app. |
| Security: showing a diff follows links in the repository, even to a server or out of the tree (found by the review of Jump to Source, 2026-12-13) | new | ✅ fixed 2026-12-13 (`a1f1cbd`), tests first on real links, junctions included. A link's diff is its target's text, as git stores it, in the diff window, the Diff pane and Compare; nothing opens the target. A file behind a folder link that leaves the tree shows as deleted. Folder links inside the tree, and a repository opened through a link, work as before. A file that became a link shows both its old text and the target. A link has no hunk staging (a hunk cannot carry its file mode, and staged an empty or ordinary file): the action says to stage the whole file, which works. Ignore refuses a `.gitignore` that is a link. The status read, which gix 0.66 on Windows did through such a folder on every load and refresh, ✅ fixed 2026-12-13 as well, tests first: a file behind a folder that is a symbolic link shows as deleted, wherever the link leads, as `git status` and the line counts have it, and gix is never given it (`git_adapter/src/folder_links.rs`). Checked in the adapter: gix 0.91 has the check but is 25 releases on and takes a junction for a link too. It costs 9 to 23 ms of a 190 to 240 ms status read on repositories of 11,000 to 20,000 files. Status reads through a junction, as git does: it leads only to this computer's own disks and no clone brings one; the diff of such a file still shows it as deleted. A `.gitignore` or `.gitattributes` that is itself a link, which a clone alone can bring, ✅ fixed 2026-12-13, tests first: status takes it for missing, in any folder and in submodules. Before, gix on Windows read both through the link: a link to `\\localhost\pipe\…` was seen to be opened by a plain status read, and status then failed or hung. This is git's own rule ("too many symbolic link levels"); git for Windows 2.56.1 breaks it for `.gitignore` alone, and only with its file cache (`core.fscache`), which its installer turns on. gix offers the adapter no way to refuse the read, so `vendor/gix-glob` is 0.16.5 with the one check added, through `[patch.crates-io]` like `iced_graphics`; drop it when a newer gix passes the tests. No cost seen on 11,000 to 20,000 files. The adapter now also runs git with that cache off, or staging refused as ignored a file that status lists; `diff-files`, which runs on every refresh and reads no ignore file, keeps it (101 ms against 187 ms on 20,000 files). With the cache off, `git add` on everything takes about 0.1 s longer there. None of `git diff`, `diff-files` and `diff-index` contacted the server through either file. Not covered: git for Windows run in a terminal or by another program still follows a linked `.gitignore`. Not run on Linux or macOS |
| Stage hunk fails on an untracked file, and on a deleted file stages an empty one (found while fixing how links are shown, 2026-12-13) | new | ✅ fixed 2026-12-13, tests first on real repositories (`git_adapter/src/tests/hunks.rs`). The hunk's patch had no `new file mode` or `deleted file mode` line. It now has one, with the file's own mode, whenever `HEAD`, the index or the disk lacks the file: the hunk alone cannot say, as one that fills or empties a file that stays looks the same. The same cause, also fixed: unstaging or discarding a deleted file's hunk failed, and discarding the hunk that fills an empty tracked file deleted the file. Links are still refused. Not looked at in the running app; the test for an untracked executable runs only on Linux and macOS, and has not been run. |
| Stage, Unstage and Discard hunk refuse or change files with CRLF text or no last newline (found while making hunks of new and deleted files work, 2026-12-13) | new | ✅ fixed 2026-12-13, tests first on real repositories (`git_adapter/src/tests/hunks.rs`). A diff line kept only its text, so the patch made from it differed from the file: git refused it ("patch does not apply"), or appended or new text was staged with a newline added or its CRs dropped. A line now keeps its end (`LineEnd`: LF, CRLF or none) beside its text, so no CR reaches the screen, a copy or Compare. Two more faults found on the way, also fixed: git's answer was trimmed before it was read, so a hunk that ends in a blank line, or in spaces, was refused or lost them, in ordinary files too; and an untracked file's hunk was read straight from the disk, so `.gitattributes` was ignored. It now comes from `git diff`, which converts line ends as `git add` does: with `core.autocrlf` on, the index gets LF and the disk keeps CRLF. Not looked at in the running app |
- the real window opens beside GitCthulhu, titled `diffcheck — a.txt`, with whole files side by side, tinted hunks and bands;
- it follows clicks (`a.txt` → `b.txt`) without coming to the front;
- a staged file offers only Unstage hunk, and it unstages;
- Alt+S at the caret stages;
- Discard asks "Discard this hunk from a.txt? This cannot be undone."; No changes nothing, Yes discards and the window refreshes;
- closing the window brings back the Diff pane, B / W / F and the toggle.

**Retracted (grego, 2026-12-12): the top bar's right-hand buttons do not ignore clicks; the Claude desktop app's activity panel was probably covering that part of the screen during the 2026-12-09 hand check. On 2026-12-12 the Diff window button answered the first click every time.** What was written then: ~~the top bar's right-hand buttons (Compare, Diff window, the layout buttons) often ignore clicks~~. The message log (`GITCTHULHU_PERF=1`) shows only `PointerReleased`, never the button's message, while the Changes list and history rows take clicks. The toggle worked once in six or so presses. Compare fails too, so it may predate this change; not yet debugged. Also seen: clicks stop reaching the main window when it is dragged to straddle two monitors. Not checked: F7/F8, Ctrl+F, and a commit's file list in the window |

Source: grego's testing of `target\release\git_cthulhu.exe` against `D:\Repos\Backend`.

**Build caveat.** The binary tested was built on **2026-11-18**, before the daily-driver milestone (`41a8414..9bb20a0`), so it lacked these, all of which `main` now has:
- commit body, Amend and undo;
- the changes filter and line counts;
- the command palette `>` scope;
- disabled-with-reason;
- the arrow-key walking.

Rebuild with `.\build.ps1 release` before the next round of testing.

**The repository as measured:**
- 95 local and 349 remote branches;
- 40 tags, 90 stashes, **51 worktrees**;
- 16,812 commits;
- 1.81 GiB of packs plus 1.67 GiB of loose objects, with stray `loose-*.pack` files and no `.idx`;
- each git process costs about 90–150 ms on this machine, almost all of it start-up.

---

## 1. Worktree takes 20+ s to load — **real, root-caused**

The ranked causes, with evidence from the read-only investigation:
1. **Worktree probes block the foreground.**
   - Every worktree without a tab is probed with a full `status()`: a gix status walk plus 1–5 git processes.
   - Probes run two at a time through the same read gate (`READ_SLOTS = 2`, `jobs.rs:114`) that the active tab's load uses.
   - With 50 worktrees, a tab load or refresh queues behind about 25 rounds of probes while the loading card covers the window.
   - Probes run again on every refresh and tab close.
2. **The first load is serial and all-or-nothing.** About 10 git processes, about 8 `gix::open` calls and a full gix status all finish before the first frame. Some work is duplicated: `git remote` runs twice, and `diff-files` / `diff-index` repeat what gix status just did.
3. **After streaming, every refresh re-reads 5,200 commits.** `begin_refresh_for` passes `history_limit`, and then the DAG and index are rebuilt in full. This runs after every git action.
4. **Streaming rebuilds everything per chunk.**
   - 17 chunks, each running a full `build_dag` and a full `HistoryIndex` rebuild, O(n·L), on the UI thread.
   - Restored background tabs stream to 5,000 commits too.
5. **View costs that break ADR 0007:**
   - the Explorer rebuilds the ref tree from every branch name on every view (`explorer.rs`, `ref_tree.rs`);
   - history search runs `ref_names_at` over every branch for every commit, per keystroke;
   - `ActivityTick` rebuilds every 150 ms while held.
6. **Repository health.** Loose objects and stray packs slow every reader, GitKraken included. `git maintenance run --task=gc` is worth doing.

**Measure first.** Use `GIT_TRACE2_PERF` (it counts and times every git child) and `GITCTHULHU_PERF=1` (update and view per message). Add timers for the read-slot wait, each load call, each probe, and the "usable" moment.

**Fix direction (L, its own plan):**
- **Probes:** foreground loads get a reserved slot. Probes become a cheap dirty check (no untracked walk, no tracking processes), start only after the active tab is usable, and are not repeated on every refresh.
- **First load:** two phases, so the graph is drawn first.
- **Refresh:** re-read only the first page and splice it onto the loaded history.
- **Streaming:** incremental `build_dag` and index appends, using separate generations for commits and for refs/status.
- **Background tabs:** load lazily.
- **Explorer:** cache the ref tree.

## 2. Graph truncates worktree and branch names — **real**

- The Refs column is a constant 160 px (110 px when space is tight), with no splitter (`history_index.rs:23-24`).
- Only the first pill is drawn, followed by a "+n" chip, and the pill gets about 100 px.
- A hover tip listing every ref in full already exists (`ref_pills.rs:103-127`), but it is easy to miss.

**Fix:** size the column from the widest first-pill label, measured when the index is built and clamped to 110–320 (S). Then make it a draggable, persisted column (M, with item 7).

## 3. Merge fails the first time, with no error to check — **real bug, root-caused**

1. **Merging from a commit row can never succeed.**
   - "Merge into current…" on a graph row puts the commit hash into `HistoryPrompt::Merge { name }` (`app.rs:6178-6184`).
   - The preview works on a hash, so the dialog looks fine.
   - On confirm, `confirm_branch_history` (`app.rs:5769-5795`) recognises only branch names, so it falls through to `branch_is_gone()`: "That branch is no longer there."
   - git never runs, and nothing is recorded in Activity.
   - Retrying from the branch menu passes a real branch name, so it works.
   - This has been present since `47fa38c` (2026-11-14) and is still on `main`.
2. **A no-op merge reports success.** "Already up to date" exits 0, and the Merge button stays enabled even when the preview says there is nothing to merge. Merging a stale `origin/x` therefore looks like it failed until the user fetches.
3. **Error detail is lost.**
   - `git_failure_text` returns stderr only whenever stderr is non-empty, so a stray warning can replace the real `CONFLICT` text, which git prints on stdout.
   - On a conflict, the status bar holds only the canned sentence, not git's output.
4. **A silent refusal while busy.** `run_history` returns nothing when the repository is still loading.

**Fix (S–M):**
- Let the merge prompt target a commit (`Branch(name) | Commit(id)`), or prefill the single branch at that commit.
- Disable Merge with the reason "Nothing to merge" when the preview finds 0 commits.
- Add a "fetched N min ago" hint for remote targets.
- Join stderr and stdout in `git_failure_text`.
- Keep git's full text in details.
- Give busy refusals a reason.

## 4. File tree is a hindrance — **real; partly addressed on `main`**

| Complaint | On the tested build | On `main` | Fix |
|---|---|---|---|
| No folder selection | A folder click only folds | Same | A folder checkbox marks its visible files (tri-state) — M |
| Unversioned files can't be hidden | The section header folds (unknown to user) | + filter chips, but no "exclude untracked" | "Hide unversioned" toggle; persist folded sections — S |
| Files hard to identify | One generic file glyph; kind only by colour | + line counts | A/M/D/R/U badge, full-path tooltip — S |
| Panel not collapsible | No toggle | Same | `ToggleInspector` + collapsed rail — S |
| Deselect needs the checkbox | A plain click keeps the selection | Same | Click the sole selected row to clear; Escape and a blank-space click clear marks — S |
| Folders show no added/removed counts | "N files" only | Same | Sum the descendant line counts on folder rows — S |

## 5. Kilo commit message is nonsense; title only — **fixed (2026-12-06); confirmed live 2026-12-08**

- The body field, Amend and the summary/body split of suggestions are on `main` (Task 4), but not in the tested build.
- The quality of the suggestion is a prompt/context problem in `app/src/kilo.rs`: what diff and how much is sent, and what instructions. That needs its own look: send the staged diff (capped), recent commit subjects for style, and ask for a conventional subject plus body.

## 6. UI feels edgy; right-click menus stick — **real, root-caused**

**Why menus stick** (`view/context_overlay.rs`):
- The backdrop doesn't capture scroll, so the list scrolls under a menu pinned in place.
- A right-click elsewhere is captured by the backdrop, so it only closes the menu and doesn't open a new one.
- The overlay isn't `opaque`, so hover leaks to rows underneath.
- The menu isn't clamped to the window edges.

**Why it looks edgy:**
- `DesignTokens` holds colours only, and radii are scattered literals (0, 3, 4, 6).
- Panes and menu items are square.
- There is no shadow on menus or dialogs.

**Fix:**
- Menus (S): close on scroll, let a right-click fall through so it opens a new menu, make the overlay `opaque`, clamp it to the window, give items rounded insets, and drop the "Cancel" row.
- Look (M): add radius, shadow and spacing tokens; lift menus and dialogs to radius 8 with the popup shadow.

## 7. Graph grid not adjustable; graph takes half the screen — **real**

- The graph width has a **160 px floor** even for one or two lanes (`history.rs:34-37`), and is sized to the widest lane count over *all* loaded rows.
- Refs plus Graph take a fixed 320–466 px.
- No history column is resizable.
- The pane splits are draggable but clamped (history 0.50–0.82) and **not persisted**.

**Fix:**
- Lower the floor and size the graph to the lanes in the visible window (S).
- Add column splitters in the history header (M).
- Persist the pane ratios, file pane width and preset in `AppSettings` (M): analysis item A5.

## 8. Compare has no Ctrl+P-style lookup — **real**

- Compare uses iced `combo_box`, which matches substrings with no ranking.
- The palette's `rank` / `fuzzy_score` (`palette.rs:287-365`) are pure and reusable.

**Fix:** open the Ctrl+P overlay in a "pick for Compare" mode, scoped to branches, tags and commits or to files (M). That also brings commits as compare sides.

## 9. Settings are basic, full-window, and lack git behaviour — **real**

- The settings view has one 420 px column (Appearance, Agents, Worktree tabs), doesn't scroll, and is painted over a solid `bg_app`, so it hides the UI.
- There are **no git-behaviour settings**. Pull is hard-coded to `--ff-only`, merge `--no-ff` is chosen per dialog, and force push always uses the lease.

**Fix:**
- A sectioned overlay with a scrim (as the confirms use), a left section list (Appearance · Git · Agents · Worktrees · Layout), and a scrollable body (M).
- A Git section (M–L): pull mode (ff-only / merge / rebase; analysis item C2), default merge `--no-ff`, fetch `--prune`, auto-fetch interval (C5).

### On "always force push"

Making every push a force push would defeat the guards this milestone added (R20, R24). A safer setting has the same effect for the legitimate case: **"After an amend or rebase, push with lease without asking"**, which skips the confirm only when the branch was rewritten locally.

---

## Proposed order

| # | Work | Why first | Size |
|---|---|---|---|
| 1 | **Quick fixes:** commit-row merge (3.1), no-op merge (3.2), full git error text (3.3), sticky menus (6, menu part) | Real bugs, small, high irritation | S each |
| 2 | **Load speed:** measure, then fix probes, two-phase first load, refresh splice, incremental streaming, ADR 0007 view fixes | The headline complaint | L (own plan) |
| 3 | **Layout:** graph floor and visible-lane width, auto-sized Refs, persisted pane ratios, then column splitters | Items 2 and 7 together | S → M |
| 4 | **File tree:** deselect, Escape, hide unversioned, kind badges, folder counts, collapsible pane, folder selection | Item 4 | S–M |
| 5 | **Settings overlay** with a Git section; **Compare via the palette** | Items 9 and 8 | M |
| 6 | **Look:** radius, shadow and spacing tokens; menus and dialogs | Item 6 | M |
| 7 | **Kilo suggestion quality** | Item 5 | S–M |

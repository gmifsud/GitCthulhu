---
status: pending
type: reference
word_count: 2558
language: en
---
# Settings: a floating panel in VS Code's style

Requested by grego on 2026-12-13: "Can we make settings a bit more presentable pls and allow for the modal move a bit not having is statically hide the application completely."

His calls, 2026-12-13: it should feel like **VS Code's** settings; it **floats and is dragged**. He was shown a mockup and the list of calls below and said "Yes, write it up". He approved this document on 2026-12-13, including the calls listed near the end.

## Why

Today Settings is a 760×560 card fixed in the centre of the window, over a dimmed layer that takes every click. At grego's 1282×832 it hides the graph and half the Changes pane, so a setting cannot be tried against the app it changes. It also looks unfinished: grey drop-downs and blue sliders and tick boxes (iced's defaults, not GitCthulhu's palette), a 460 px column that leaves the right 40% empty, section names that look like field labels, and two tabs holding one control each.

The aim (our reading, shown to grego and not corrected): a Settings that can stay open beside the work while a change is tried, and that looks finished.

## Goals

- Settings looks like part of GitCthulhu, laid out as VS Code lays out its settings.
- It can be dragged out of the way, and the app behind it is fully usable while it is open.
- A setting is easy to find: by section or by typing.
- Adding a setting is one entry in one place.

## Non-goals

- A separate operating-system window; docking; resizing the panel.
- VS Code's "modified" markers, per-setting gear menu, reset, and JSON view.
- New settings, or changed defaults or behaviour of existing ones.
- Restyling tick boxes and drop-downs outside Settings (Amend, the Merge dialog and others stay blue). The new control styles go in the shared `view/chrome.rs`, so that can follow if grego wants it.

## Anti-goals

- A key meant for Settings reaches git: Ctrl+Enter in a Settings field must never commit.
- The app behind reacts to a pointer that is over the panel.
- The panel ends up where it cannot be reached.
- The window is slower with Settings open than without it (ADR 0007).

## What grego sees

```
┌ ⠿ Settings ───────────────────────────────────── ✕ ┐
│ [ Search settings                                ] │
├───────────────┬────────────────────────────────────┤
│ Appearance    │ Git                                │
│ Git         ◄ │                                    │
│ Changes       │ Pull: Mode                         │
│ Worktree tabs │ How Pull brings in upstream…       │
│ Agents and    │ [ Fast-forward only (--ff-only) ▾ ]│
│ models        │                                    │
│               │ Merge: Always create a merge commit│
│               │ ☐ The Merge dialog starts with…    │
└───────────────┴────────────────────────────────────┘
```

### The panel

- 720×520, shrinking to fit a smaller window with an 8 px margin all round. `bg_sidebar` fill, `border` edge, dialog radius, popup shadow. No dimming.
- A title bar (`bg_chrome`): a grip glyph, "Settings", and a ✕ with the tip "Close (Esc)". No Done button: changes apply as they are made, as today.
- **Dragged by the title bar** with the left button; the pointer shows a grab hand there. The whole panel stays inside the window, 8 px from each edge, during and after a drag.
- **Opens the first time at the top right**, under the header. After that, where it was left, also after a restart. At 1282 px wide it still covers the Changes pane and the right of the graph there; the branch labels, the graph's lanes and the start of each message stay visible. (The mockup made this look roomier than it is.)
- If the window is too small for the remembered place, the panel is drawn at the nearest place that fits. The remembered place is kept, so it returns when the window grows; only a drag changes it.
- The top bar's Settings button opens it, and closes it when open. "Settings" in Ctrl+P opens it, or leaves it open. ✕ and Escape close it.
- Opening scrolls to the section last in front, as today (within a run; not saved). Closing clears the search.

### The page

One scrolling page of every setting, under section headings, with the section list on the left (about 150 px).

Each setting: a title, "Group: **Name**" with the group dimmed; one or two lines of description in muted text; then the control, up to the page's width (sliders show their value at the right). For a tick box the description is the box's own label, so clicking the words toggles it. At least 16 px between settings, so a description never reads as belonging to the next one.

Controls take the palette: fields and drop-downs on `bg_app` with a `chip_border` edge, the accent when focused or open, drop-down lists on `bg_raised`; tick boxes and sliders in the accent. Text follows the chosen font and size (12 to 18) without clipping.

The settings, in order. The descriptions may be tightened in the build, but must keep every fact here.

| Section | Title | Description | Control |
|---|---|---|---|
| Appearance | Font | The typeface used across the window. | drop-down |
| Appearance | Text size | The size of text across the window. | slider 12–18 |
| Appearance | Header mark | How the header draws the app's name. | drop-down |
| Appearance | Diff window: Text size | The size of text in the separate Diff window. Ctrl+wheel there changes it too. | slider 8–24 |
| Git | Pull: Mode | today's note on the three modes | drop-down |
| Git | Merge: Always create a merge commit | The Merge dialog starts with `--no-ff` ticked. Each merge can still change it. | tick box |
| Git | Fetch: Prune | Remove remote branches deleted on the remote (`--prune`). | tick box |
| Git | Fetch: Automatically | today's note, with "no dialog is open" still true (see below) | drop-down |
| Git | Push: Force push after an amend or rebase | Force push with lease without asking, plus today's note | tick box |
| Changes | Show unversioned files | today's note | tick box |
| Worktree tabs | Keep when leaving a tab | What a tab remembers when you switch to another: everything, the message and marks, or only its path. | drop-down |
| Agents and models | Kilo: API key | From kilo.ai → API keys. Used by Suggest commit message. | hidden text box |
| Agents and models | Kilo: Model | The model that writes commit messages. | drop-down, "Load models", and any load error beneath |

**"Editor command"** comes from the diff-window work (`2026-12-13-diff-window-toolbar-design.md`, approved by grego) and sits in **Git**, as that design says. Whichever lands second adapts: if it is already in `settings.rs` when this is built, it becomes an entry here with its text box and ready-made choices.

### The section list

- Clicking a section scrolls its heading to the top of the page and highlights it. A section too near the end to reach the top is still highlighted.
- Scrolling the page by hand moves the highlight to the section at the top of the page, or to the last section when scrolled to the end.

### Search

- Typing narrows the page at once to settings whose section, title or description contains every typed word, in any letter case. Section headings with no match go from the page and are dimmed in the list. Clicking a dimmed section clears the search and goes there.
- Nothing matches: "No settings match “…”."
- A change of search text returns the page to the top. Clearing it shows every setting.
- Opening Settings does not take the keyboard; click the box to type.

## Behaviour with the app behind

Settings stops being a dialog.

- **Pointer:** outside the panel, clicks, drags, scrolling and tips work as if it were closed. Over the panel nothing underneath reacts: no click, scroll, hover highlight or tip. A tip already showing goes when the panel covers it. A drag begun in the app (a splitter, a scroll bar) keeps following the pointer across the panel.
- **Keyboard focus:** any press on the panel takes the keyboard away from a field in the app, such as the commit summary. Two fields never have it at once. Typing never lands in the commit message by surprise, and Ctrl+Enter does not commit until the app is clicked again.
- **Keys:** shortcuts and the arrow keys act on the app, except while a Settings text field has the keyboard. Then typing goes only to that field, and no chord that touches git runs, Ctrl+Enter included. The same git chords also wait after any other press on the panel, until the next press in the app. Ctrl+P, find and the terminal toggle still work. A slider under the pointer takes no keys: iced's takes every key press while merely hovered, so Down meant for the graph would change the text size. Sliders are moved with the mouse.
- **An open drop-down** in Settings belongs to Settings: Escape closes the list alone, and anything opening above Settings closes it. (iced draws the list above every layer and ignores Escape, so this needs building.)
- **Auto-fetch** goes on while Settings is open. It still waits for every real dialog, so a force push confirm is still protected from a fetch moving its lease.
- **Layers:** dialogs, menus, pop-ups, Ctrl+P, Compare and the loading cover are drawn above Settings. Settings stays where it was beneath them, with its scroll, search and typed text unchanged.
- **Escape** closes one thing at a time, front first: whatever is drawn above Settings; then an open Settings drop-down; then the diff's find bar; then a non-empty Settings search is cleared; then Settings closes; then today's order (focus mode, tips, errors, chosen files).
- **The last repository tab closes:** Settings closes with it. The welcome screen has no Settings today, and that does not change.

## Faults fixed with it

- A graph hover tip drawing over Settings (seen 2026-12-02). Cause: iced 0.13's `Stack` hides the pointer from lower layers for scrolling and drawing but not for pointer moves, and tips are drawn above every layer. `opaque` stops presses only; the comment in `view/mod.rs` that it also stops hovers is wrong and is corrected. The fix covers the other dialogs as well, where the same thing happens.
- Opening Settings says "Writing a commit message…" while it loads the model list, because both use `agent_busy`. Loading models gets its own flag: the status reads "Loading models…", and ✦ is not blocked by it.

## Saving

- Settings save when changed, as today. The API key is saved when Settings closes, as today, and now also whenever the app closes normally. Today a key typed just before quitting is lost unless the window had moved, because the close path saves only a changed window place.
- The panel's place is saved when a drag ends, as whole pixels, in `WindowLayout` (absent until first dragged). `WindowLayout` is already stored and merged whole, so `merge_window_settings` needs no new line; `GitApp::window_layout()` must carry the place, or the next layout save drops it. An old settings file still loads.

## Constraints

- ADR 0001, ADR 0002: `gui_app` depends on `core_domain` and iced only; every change goes through `update`.
- ADR 0007: no message per pointer move, except while dragging the panel, as for the terminal edge and history columns. Settings can now stay open during all work, so its part of `view` is rebuilt with every message: it must not copy the model list (today it is cloned twice per rebuild) or do work that grows with the repository.
- iced keeps widget state by position in the tree. The root stack therefore always has the same layers, Settings' own layer included (empty when closed), so opening or closing it never resets a scroll position or text cursor.
- iced 0.13; no new crates.
- British English, sentence case; "Text size", not "Text Size".
- The diff-window session may be editing `settings.rs`, `app.rs` and `model.rs`: re-read before each edit, small commits of only our files, never stash or reset.

## Approaches

1. **A floating panel inside the window, settings described once as data** (chosen). Each setting is one entry: section, title, description, control. The page, the section list and the search are read from that list. Costs a non-modal layer and the pointer fix above.
2. **Docked column.** Never covers anything, but at 1282 px it squeezes the graph and Changes. grego chose floating.
3. **A separate window.** The freest movement, but GitCthulhu is a one-window iced application and would have to become a multi-window one, with every message and view told which window it is for. Set aside.

## Left to the builder

- How the section positions are found for scrolling and highlighting (an iced widget `Operation` can read laid-out bounds; text wraps, so heights cannot be assumed).
- How the pointer is hidden from the layers below (a small always-present wrapper round the main layer that reports no pointer over a covered area is the expected shape).
- How "a Settings text field has the keyboard" is known (`FindFocus` in `app.rs` already asks iced what has focus).
- Names, file split, and exact spacing within the tokens.

## Calls made while writing, approved with the document

- "Editor command" goes in Git, as the approved diff-window design says. The list he was shown gave it a section of its own.
- Escape clears a search before it closes Settings.
- Git shortcuts wait after a click on the panel until the app is clicked.
- Sliders answer to the mouse only.
- Closing the last repository tab closes Settings.
- The API key fix above.
- Tick boxes and drop-downs outside Settings keep their present look.

## Checks

- **Tests:** the place is kept inside any window size, including one smaller than the panel; a window that shrinks and grows brings the panel back; the place survives save, load and a later layout save; an old settings file loads; search by section, title, description, several words, and no match; every setting appears once and in a listed section; Escape's order; the Settings button toggles; git chords do nothing after a press on the panel and work again after a press in the app; a press on the panel unfocuses the commit summary; keys pass a hovered slider by; Escape and Ctrl+P each close an open drop-down; a key typed just before quitting is saved; arrow keys walk the list with Settings open; auto-fetch runs with Settings open and not under a confirm (the current test uses Settings as its example dialog and changes); loading models neither says "Writing a commit message…" nor blocks ✦; closing the last tab closes Settings.
- **Off-screen render with real pointer events**, at 1282×832 and 1000×600, text size 12 and 18: each section, a search, no match, an open drop-down; a drag, and a drag at each edge; a click and a scroll on the graph with Settings open; a click, a scroll and a two-second hover over the panel with the graph beneath, showing that nothing beneath reacts; a confirm above Settings.
- **`perf_harness`** with Settings open and closed, the numbers in the commit message.
- **By hand**, with grego's leave to use his screen: the feel of the drag.

Also updated: `design/system` (the Dialog page lists settings as a dialog; `layout.md` describes the root stack; a short page for the Settings panel), the triage row, and the memory note.

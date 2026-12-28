# Font sizes in the other windows, and a code wrap option

Status: approved by G 2026-12-26 with one change (see "G's answer" below). Built 2026-12-26: the zoom of each file, one shared code size, the UI size in the windows, the merge window's sizes, and the wrap switch for the three windows. Wrap in the Diff pane and Compare was built 2026-12-28.

G asked: "i need the fontsizes to apply to the other windows as well" and "can you add a code wrap
option in the settings".

## What happens today

Font sizes. Settings has a UI size and optional sizes of their own for text, code, the graph and
the terminal. The Diff and Outgoing windows are told only one size, "Diff window: text size", and
use it for the code alone. Their toolbar, file list, commit list, headers and status line are drawn
at fixed sizes (12 and 13), whatever the UI size is. The merge window is started by `git mergetool`
with no line to GitCthulhu, so it is told nothing: its text is fixed too.

Wrap. Each window has a Wrap toggle of its own in its toolbar and remembers it for itself. The Diff
pane and Compare cannot wrap: every row is one line high, which is what keeps scrolling fast.

## Proposal

### 1. Font sizes

- The UI size is sent to the Diff and Outgoing windows in the settings line they already get, and
  everything that is not code follows it: toolbar, lists, headers, status. A change in Settings
  shows in an open window at once, as the code font and colours already do.
- G's answer: one code size, shared by the pane and the windows, and a zoom of its own for each file on screen. So "Diff window: text size" goes: the windows are sent the code size of Settings. What is drawn is that size times the file's zoom.
- Zoom (Ctrl with the wheel, Ctrl with + and -, the toolbar buttons) changes only the file on show, in steps of a tenth of the code size. It never changes the setting or another file. A new code size rescales every file and keeps each one's zoom. A step that would show nothing, at the largest or smallest size, is not kept.
- A zoom is kept under the file's path, apart in the pane, in Compare and in each window, while that window (or the app) is open. It is not saved: a zoom is a way of looking at one file now, and a saved one would come back months later as a surprise. A diff of several files in one list has one zoom for the list.
- The merge window is given the UI size, the code font and the code size when it is started, as
  arguments on its command line. It reads them once: a change in Settings shows the next time it
  opens.

### 2. Code wrap

- One switch in Settings, under Look: "Wrap long lines of code", off by default.
- The Diff window, the Outgoing window and the merge window follow it. The Wrap toggle in each
  window's toolbar stays and now flips the same setting, so there is one answer, not three.
- The Diff pane and Compare in the main window: wrapping there means rows of different heights,
  which the pane's fast scrolling was built without (ADR 0007). That is a larger piece of work with
  a risk to scrolling speed on big diffs. Proposed as a second step, measured before it is turned
  on, so the switch says "in the windows" until then.

## Nothing is lost

No setting is dropped. A window's remembered Wrap choice becomes the starting value of the new
setting if any window had it on.

## Checks

Rust tests for the settings line and the merge window's arguments; window tests that the sizes and
the wrap setting arrive and apply; the Settings row rendered off-screen. The windows themselves
cannot be rendered to a picture, so how they look is for G to see.

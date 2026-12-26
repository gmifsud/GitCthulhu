# Font sizes in the other windows, and a code wrap option

Status: proposed 2026-12-26, waiting for G's approval. Nothing is built.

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
- The code in the windows keeps "Diff window: text size". Zooming in a window changes that size, and
  the pane has its own zoom, so one shared size would make zooming in one place resize the other.
  Say so if you would rather have one code size for the pane and the windows.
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

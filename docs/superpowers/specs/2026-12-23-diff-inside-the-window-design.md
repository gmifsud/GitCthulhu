# The diff window's look inside GitCthulhu: design

2026-12-23, waiting for grego's approval. Asked for the same day: "use the diff window inside cthulu if its possible since code is cleaner in the diff window. If not possible we need to work on the diff panel and make it feel like the diff window".

## The answer

It is possible on Windows, but not cleanly. **Recommended: rebuild the diff panel to look and work like the Diff window**, and keep the separate window for a second screen.

## What the trial showed

The real diff app was placed inside a small test window made with the same toolkit as GitCthulhu (iced).

| Question | Result |
|---|---|
| Does it show inside another window? | Yes |
| Can Settings, menus and dialogs open over it? | **No.** It covers them, because it is a window of its own on top. A test dialog was cut in half |
| What if the diff app freezes? | GitCthulhu keeps running, if it never waits for the diff app when moving it. An ordinary move did hang |
| What if it crashes? | GitCthulhu carries on, and the diff disappears |
| Is the size right? | Not by itself: it drew smaller than its space. The cause was not looked into; screen scaling is likely |
| Memory | About 140 MB more, all the time the diff is on show |
| Start | About 2 seconds before the first diff |

The usual way around the covering is to hide the diff whenever something opens over it. Settings can stay open while you work, so the diff would be blank for as long as it is.

Not tried: the keyboard. GitCthulhu's shortcuts would probably not work while the diff has the focus, unless each is passed back. The method used is for Windows only.

## What the panel would take over

Built in two rounds, each shown to you before the next.

**Round 1: the look and the layout**

- Unchanged code folds to one quiet line, "10 unchanged lines", which opens with a click. The `@@` lines go.
- Stage and Discard become the small buttons in the gutter, beside the change. With lines selected they still act on only those.
- The Diff window's colours: a softer background, dim line numbers that brighten on changed lines, grey for removed lines.
- Tighter rows, whose height follows the code font's size.
- A header over each side with its branch, version and path.
- A strip of change marks down the right edge; a click goes to that change.
- The toolbar as icons, with a button to fold unchanged code.

Kept as they are: Blame, side by side and unified, find, selecting and copying, staging single lines. Compare uses the same rows, so it changes too.

**Round 2: colours for code**

The Diff window colours keywords, strings and comments in languages such as C# and JavaScript. The panel has no colouring. It needs a new library (`syntect`, with the extra languages of `two-face`). TypeScript is included; C# and TSX, the size it adds to the program and its speed on large files are checked before anything is built on it.

## What it will not do

- Edit a file in the diff.
- Remove the separate Diff window.
- Make the two identical to the pixel: they are drawn by different toolkits.

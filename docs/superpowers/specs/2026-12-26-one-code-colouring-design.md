# One code colouring for the pane and the windows

Status: approved by G 2026-12-26 and built the same day. A line GitCthulhu leaves plain for its length is coloured by the window itself, as G asked on the same day: nothing loses its colour. A file shown alone is coloured whole, so the 10,000 line limit does not apply to a window. As built, the message is `colours` with `inks` (names), `left` and `right`; a reload of the same file keeps the colours of a side whose lines did not change.

## The problem

G asked for the Diff window to "inherit the same syntax theme as the one in the inner diff".

The colours are already the same. GitCthulhu sends its palette to the window in the `Settings`
message, and the window's own dark defaults equal the Dark theme.

What differs is which words get which colour. Two engines decide that:

- The Diff pane and Compare use syntect with Sublime grammars (`gui_app/src/code_colours.rs`).
  It sorts each piece of code into an `Ink`: keyword, text, comment, number, directive, call,
  field and so on.
- The Diff window and the Outgoing window use AvaloniaEdit's xshd definitions
  (`resolver/src/Resolve.App/Diff/RowHighlighter.cs`).

So the same file can show a call in blue in the pane and plain in the window. A setting cannot
fix that. Only one engine doing the work for both can.

## The proposal

GitCthulhu works out the colouring once and sends it to the window. The window draws what it is
sent.

1. A new optional message to the window, `colours`, carrying the `seq` of the diff it belongs
   to, and for each side a list of lines, each a list of runs: start column, length, ink name.
   It follows `show` once the background colouring is done, so the diff still appears at once
   and gains its colours a moment later, as the pane does today.
2. The window already draws through the `IRowColours` interface. A second implementation,
   `SentColours`, answers from the runs it was sent. Ink names map to the palette entries the
   window already receives in `Settings`.
3. The Outgoing window gets the same message and the same implementation, since both use
   `CodePane`.
4. The merge window is left alone. It edits text, so it keeps AvaloniaEdit and its own
   colouring (ADR 0008).

## Keeping what the user has

- Until `colours` arrives, and whenever it never does, the window colours the code itself as it
  does now. An older GitCthulhu with a newer window, or the reverse, behaves as today.
- If the runs do not fit the text on show (a different line count, or a `seq` that is no longer
  current), the window drops them and keeps its own colouring. It never draws colours over the
  wrong text.
- Lines the pane leaves plain stay plain in the window too: lines over 2,000 characters, and
  lines past 10,000 in a diff of several files. This is a small loss against today's window,
  which colours those. If G prefers, the window can colour only those lines itself.
- No setting is added or removed.

## Cost

- The message is additive and optional, so the protocol version stays.
- Size: a run is three small numbers. A 5,000 line file is roughly 300 to 500 KB of JSON. Runs
  are sent as flat number arrays per line to keep that down. Sent once per file shown.
- Work: Rust side, turning `FileColours` into the message and sending it when `DiffColoursRead`
  lands (about a day with tests). .NET side, the message, `SentColours`, and the fallback rules
  (about a day with tests).

## Tests

- Rust: the message round trips; it is sent after `show` with the same `seq`; it is not sent
  for a diff that has been replaced.
- .NET: sent runs are drawn with the palette's colour for each ink; runs for an old `seq` or a
  wrong line count are ignored and the window's own colours stay; nothing changes when no
  `colours` message comes.
- By eye: the same C# and Rust file side by side in the pane and the window.

## Not in this change

- Replacing AvaloniaEdit in the merge window.
- New grammars or new inks.

## Questions for G

1. Go ahead as proposed?
2. For very long lines and very large diffs, should the window colour those itself (as now), or
   leave them plain like the pane?

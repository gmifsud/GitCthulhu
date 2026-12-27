# Select text in the window with the mouse, and copy it

Status: approved by G 2026-12-27 ("teext selection approved"). Built the same day for the commit details panel
(`gui_app/src/view/selectable.rs`, `gui_app/src/text_select.rs`), not yet seen by G. One thing differs from the
text below: selectable text is shaped with iced's advanced shaping, because with the basic one cosmic-text 0.12
numbers glyphs from the start of each word, and a point cannot be turned into a place in the text.

G asked, with a picture of the commit details panel: "im gonna need to be able to select text from
the ui with the mouse like most of the info shown in this window might be needed to clipboard so as
to reference in other places when doing investigative work". He called it very important.

## What happens today

Text can be selected in three places only: the Diff pane and Compare (their own caret and
selection, `diff_select.rs`), the terminal, and any box you type in. Everything else in the window
is drawn text that the mouse cannot take hold of. iced 0.13, the toolkit, has no selectable text.

What can be copied elsewhere comes from right-click menus: "Copy hash", "Copy short hash", "Copy
subject", "Copy name", "Copy path" and so on. They are whole values, picked by us in advance. The
commit details panel has no menu of its own, so its description, author, date, and its parents' and
children's ids and subjects cannot be copied at all.

## Goal

In the commit details panel, drag over any text to select it, and Ctrl+C copies it, as on a web
page. The same part must be usable for other text in the window afterwards, one area at a time.

Not in this round: the rest of the window (listed under "After this round"), selecting with the
keyboard, and a find box.

Would make it a failure: a drag that also fires the click under it; a click that stops working
because text can now be selected; a selection nobody can see; any slowdown of the history list.

## Approaches

1. **A selectable text part, used wherever text is drawn (chosen).** One new widget that draws a
   piece of text as today and also lets the mouse select in it. Each piece of text keeps its own
   selection inside itself, so nothing is sent to the application while the pointer moves (ADR
   0007). It is put into the details panel now, and into other areas later by changing the helper
   that draws their text. Cost: a selection lives inside one piece of text. A drag cannot run from
   the summary into the description, or across two chips.
2. **One selection over the whole panel**, as a web page has, running from one field into the next.
   The panel would have to be drawn as a single custom surface that knows where every character is,
   as the Diff pane is. It is the nicest result and several times the work, it would have to be
   done again for every other area, and chips, buttons and the file tree inside it would need
   their clicks rebuilt by hand.
3. **More Copy entries and click-to-copy chips.** Cheap, but it is not selection: you get whole
   values we chose, never the three words you wanted. The existing menus stay; this is not enough
   by itself.

Approach 1, with the fields cut so that one drag takes what is usually wanted whole (see "The
description" below).

## What G will see

- **Drag** over text in the panel: it is highlighted in the theme's selection colour, the one the
  Diff pane uses. The pointer is an I-beam over text that can be selected and not clickable.
- **Double click** takes a word; a hash or a path counts as one word up to a space. **Triple
  click** takes the whole piece of text (the whole description, say).
- **Ctrl+C** copies. **Right click** on a selection offers "Copy". Escape, or a press anywhere
  else, clears it. Only one selection exists in the window at a time: starting one here drops the
  Diff pane's, and the other way round, so Ctrl+C is never in doubt.
- The selection is dropped when another commit is selected: it would be pointing at other text.

### Text that is also clickable

A press and release without moving is a click, exactly as today. A press that moves more than 4
pixels is a selection, and the click under it does not fire. This applies to:

- **Parents and children.** A click still goes to that commit. A drag selects in the id or in the
  subject.
- **Changed files.** A click still shows the file's diff, a right click still opens its menu. A
  drag selects in the name.

The pointer stays a hand over these, as they are still buttons first.

### What is selectable in the panel

Summary, description, the commit id, author, date, each branch and tag label, each parent's and
child's id and subject, folder names and file names, and the "N files +a -r" line. Section titles
(SUMMARY, OVERVIEW) are not.

Three additions, so that what is copied is what an investigation needs:

- **The full commit id.** The panel shows only the short one ("17cb0bd"). A line with all 40 (or
  64) characters is added under the chips, in the code font, so that a double click and Ctrl+C
  takes the full id. The short chip stays.
- **The description** is one piece of text, so one drag or a triple click takes all of it, line
  breaks kept.
- **File paths.** The tree shows a file's name, not its path. Selecting gives what is shown. The
  whole path stays on the right-click menu ("Copy path"), which is already there.

## Rules for the builder

- The widget lives in `gui_app/src/view/` beside `hover_row.rs`, and keeps its selection in the
  widget tree's own state. No `Message` while the pointer moves.
- Where the characters are comes from the paragraph the text is drawn from, so wrapped text and
  proportional fonts select correctly. Offsets are in characters, never bytes cut mid-character.
- The copied text is exactly the characters between the two ends, as stored: no trimming, no
  ellipsis from a cut label, line breaks as they are in the message.
- Ctrl+C is taken by the widget only while it holds a selection; otherwise the key goes on as today.
- The logic (which characters a drag covers, word edges, what is copied) is plain data and is
  tested first, as `diff_select.rs` is. The widget itself is checked in the off-screen window:
  drag, double click, triple click, Ctrl+C read back from the clipboard, a click on a parent, a
  click and a right click on a file, and the same again in a narrow panel where text wraps.
- Left to the builder: the widget's name, how the highlight rectangles are computed, and whether
  the parent and child rows stay iced buttons or become the row widget the sidebar uses, whichever
  keeps "a drag is not a click" exact.

## After this round

The same widget, one area at a time, in the order G gives. Candidates: the history rows (subject,
author, date, id), the Activity log, error and notice banners, blame and file history, the
Explorer's branch, tag and stash names, the status bar. Each is a list of rows with clicks, drags
or menus of its own, so each gets the same check of "a drag is not a click".

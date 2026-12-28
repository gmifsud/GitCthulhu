# Keys in code areas, and keyboard settings

Status: approved by G 2026-12-28 ("Keys should behave depending on context. So arrows in a file should
not trigger events tied with the application. then as you said if a given shortcut is unique to the
application then sure"). So: keys a code area owns are refused for app actions. Nothing built yet.

G asked: "i need keybinding settings and for keybind in a code space to not get overwritten by the
application keybinds. i.e. for example. If i press shift + up arrow in the diff panel i should be
selecting and not having the diff panel flicker due to some conflicting keybind."

## Why the Diff pane flickers

Read in the code, not yet reproduced by a test (the first build step is that failing test).

1. The Diff pane's caret is the app's own state (`diff_focus` in `app.rs`), not the toolkit's focus.
2. When the pane gets a key it moves its caret, but tells the toolkit the key was **not used**
   (`diff_overlay.rs`, the `KeyPressed` arm returns `Ignored`).
3. The app's global listener only hears keys nobody used, so it hears this one too
   (`shortcut_message` in `app.rs`). An arrow becomes "walk the list".
4. It then asks which box has focus. None has, as the caret is not a box, so the history or the
   changes list moves to the next commit or file (`walk_list`). With Shift, the changes list also
   extends its marks.
5. A different commit or file is now selected, so the Diff pane loads a different diff. That reload
   is the flicker, and the text selection is lost with it.

So G's guess is right in kind: one press is acted on twice. It is not only Shift+Up. Plain Up and
Down do it too, Left and Right fold folders in the changes tree, and Ctrl+C is heard by both.

## Part 1: the rule

**A key that the area holding the caret uses goes to that area and nowhere else.** A key it does not
use still reaches the app, so Ctrl+P, F5 or Ctrl+S keep working with the caret in a diff.

- Code areas: the Diff pane, Compare, and any later code view with a caret. Boxes you type in and
  the terminal already behave this way.
- A code area's own keys, fixed: arrows, Home, End, Page Up, Page Down (each with Shift to select,
  with Ctrl where it has a meaning), Ctrl+A, Ctrl+C, Ctrl+F, F3, Ctrl with + and -.
- Escape, or a click outside, gives the caret up. The lists get the arrows back.
- How: the pane reports a key it used as used. That is the toolkit's own mechanism, and one place
  decides who owns a key (`route_key`, a pure function with a table of tests). No second check
  scattered through `app.rs`.

This part is a bug fix and small. It is built first, and Shift+arrows in the history (the multiple
commits design) rests on it.

## Part 2: Keyboard in Settings

A new section, "Keyboard", in the Settings panel.

- Every action of the catalogue (`actions.rs`, 30 today) by category, with its keys, or "none".
- Click the keys, then press the new ones. Escape cancels. "Clear" removes them. "Reset" on a
  changed row, and "Reset all" at the top, put the defaults back.
- **A clash is never settled in silence.** If the keys belong to another action, the row says which,
  and offers "Replace" (the other action is left with none, and its row shows it) or "Cancel".
- Keys a code area or a text box owns (the fixed list above, and plain letters) are refused for app
  actions, with the reason on the row. This is what makes the rule of part 1 hold after rebinding.
- A filter box on top, as the list is long.
- Below the list, read only: the fixed keys of code areas, and the keys of the Diff window and the
  Outgoing window (F7, F8, F4, Alt+S, Alt+D). Seen, not changed, in this round.
- The shortcuts sheet (Ctrl+/), the palette and the tips show the keys as set.

Storage: a `[keys]` table in the settings file, holding only what differs from the defaults, by the
action's name: `stage_marked = "Ctrl+Shift+S"`, and `""` for none. A name this build does not know
is kept as it is, not dropped, so an older build does not eat a newer one's settings.

To support this, a chord gains Alt and the keys F1 to F12, Delete, Insert, Tab and Space. Today it
knows Ctrl, Shift, letters, F5, Enter, the backquote and the slash.

## Not in this round

- Changing the keys of the Diff window and the Outgoing window (another program; its protocol would
  change).
- Changing a code area's own keys.
- Two-step keys (Ctrl+K then Ctrl+S), and keys per repository.

## Approaches considered

- **A. The pane reports its keys as used; one routing function (chosen).** Smallest change, uses the
  toolkit as meant, testable without a window.
- B. Keep both listeners and add "if a diff has the caret, do nothing" to each handler. Works today,
  breaks at the next handler someone adds.
- C. Give the Diff pane real toolkit focus. Cleanest in theory; the pane is a canvas, which iced 0.13
  cannot focus, so it means writing a custom widget. Too large for a bug fix.

## For G to decide

1. Refuse code-area keys for app actions (proposed), or allow them with a warning?
2. Is seeing the other windows' keys read only enough for now?

## Build order and tests

1. A failing test: with the caret in the Diff pane, Shift+Up extends the selection and the selected
   commit and file do not change. Then the fix. Checked in the real window off-screen.
2. Chords: Alt and the new keys; parse and print; the `[keys]` table, round trip, unknown names kept.
3. The Keyboard section; clash, clear and reset; the sheet and palette read the set keys.

Steps 2 and 3 touch `actions.rs`, `config_adapter` and the settings view only, so step 2 can be built
beside the multiple commits work. `app.rs` is wired by one hand.

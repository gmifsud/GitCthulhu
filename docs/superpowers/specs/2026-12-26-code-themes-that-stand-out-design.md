# Code themes that stand out

2026-12-26. Approved by G the same day and built on main (not pushed). The palettes were then compared with each theme's published source and corrected; the sources and licences are named in `gui_app/src/code_themes.rs`.

G: "im not sure why the code themes are not grabbing me. Can we add more code themes to the list and somehow make them the style more pronounced and dont allow for light code themes when using a dark theme and vice versa"

## Why they look muted today

Found in the code and in a render of the real window (Monokai and Dracula, the same C# file).

1. **The themes' own colours are changed.** Every colour must have a contrast of 4.5 on every changed line, and is mixed towards white (or black) until it has (`shade` in `gui_app/src/themes.rs`, called from `wear` in `code_themes.rs`). That moves 63 of the 96 colours. Monokai's pink `#F92672` is drawn `#FC93B9`, Solarized Dark's green `#859900` is drawn `#A7B647`, and comments are lifted until they are nearly as bright as the text. In the render Monokai and Dracula can hardly be told apart.
2. **About half of the code has no colour.** Only nine kinds of word are coloured (`Ink` in `code_colours.rs`). Type names, variables, parameters, properties, operators and brackets are all the plain text colour. In a line such as `private readonly IOrderRepository _orders;` only two words are coloured.
3. **Each theme has eleven colours and shares them out.** A tag has the keyword's colour and a field has the attribute's, so two kinds of word often look the same.

## Approaches

- **A, recommended: keep each theme's colours as its author made them, and colour more kinds of word.** Where a colour would not read on a changed line, the line's wash gives way, not the colour.
- **B: keep today's rule, but lighten without losing strength** (change only the lightness, in a colour space made for that). Colours stay vivid, but still are not the theme's own, and comments stay bright.
- **C: only add themes.** Cheapest, and it does not answer the complaint: the new ones would be washed out the same way.

## The design (A)

1. **The theme's own colours.** On an unchanged line every colour is exactly the theme's. A changed line's wash starts at today's strength and is weakened for that theme until its colours keep a contrast of 3 on it, and never below a strength that still shows red and green plainly. If a colour still does not reach 3 there, it alone is lifted, on changed lines only. "As the window" keeps today's rule.
2. **More kinds of word.** New inks: type, variable and parameter, constant, operator, punctuation. Property joins field. Each theme gets its own colour for each, from the theme's source. The Diff and Outgoing windows are sent the same new inks, so they match the pane.
3. **More themes**, about ten more, picked for being unlike each other. Dark: One Dark Pro, Tokyo Night, Catppuccin Mocha, Gruvbox Dark, Ayu Dark, Cobalt2, Synthwave '84. Light: One Light, Catppuccin Latte, Gruvbox Light, Ayu Light, Quiet Light. Each one's licence is checked and named before it goes in.
4. **Dark with dark, light with light.** The list in Settings shows only the code themes that fit the window's theme. Dark, Slate and Smoke count as dark; Light and Warm Light as light; System as whichever it is now.

## A saved code theme when the window's theme changes

Recommended: **two saved choices, one for dark window themes and one for light.** Changing the window's theme (or the system changing it) shows the code theme saved for that side, "As the window" if none was ever chosen. The other side's choice is kept and comes back when the window's theme does. A settings file from today keeps its code theme, under the side it belongs to. Nothing is thrown away.

The other ways: fall back to "As the window" and forget the choice (loses it), or switch to the theme's twin (Solarized Dark to Solarized Light), which most themes do not have.

## What this costs

- Changed lines are a little fainter in the few themes with strong colours on a dark ground (Monokai, GitHub Dark). The marks in the gutter and the scroll bar stay as they are.
- The rule from 2026-12-24, that every colour reads at 4.5 on a changed line, is given up for code themes. It stays for "As the window".
- No italics or bold: iced 0.13 would need a second face of the code font. Left out.

## Tests

- Each theme's colours on an unchanged line equal the theme's own.
- On a changed line every ink has a contrast of at least 3, and the three washes are still told apart.
- Each new ink is given to the words it is for, in C#, Rust and TSX; the windows are sent a colour for every ink.
- Settings lists only themes of the window's side; a settings file from today reads into the right side; switching the window's theme and back returns the same code theme.
- By eye: the real window rendered off-screen in four themes, and the Diff window.

## Questions for G

1. Go ahead with A?
2. Two saved choices, one for dark and one for light?
3. Any theme you want in the list, or out of it?

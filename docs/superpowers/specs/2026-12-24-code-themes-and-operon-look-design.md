# Code themes, and a look after Operon

2026-12-24. Approved by grego the same day; part 1 is built, part 2 goes in the four steps below. From the request of the same day, with a screenshot of the task editor of Operon, an Obsidian plugin.

## Part 1: code themes

- Settings, Appearance, gets **Code theme**: As the window (first, as now), VS Dark, VS Light, Monokai, Dracula, Night Owl, Nord, GitHub Dark, Solarized Light.
- It colours the Diff pane's code and the whole Diff window. The rest of the window keeps its own theme, so a dark code theme in a light window is possible.
- The colours are those of the Monaco editor's themes. These have none for changed lines: those washes are mixed from the theme's background and our blue, green and grey.
- A colour that does not read on a changed line is drawn a little lighter or darker, as in the window themes. The same test holds every theme to it.
- No new part is needed: the Diff window already takes its colours from the window. Before release, each theme's own licence is checked and named.

## Part 2: the look and behaviour of Operon

What Operon does, and where it would go here:

| Operon | In GitCthulhu |
|---|---|
| Panels are bordered cards with round corners | Explorer, history, diff and changes become cards |
| A small label badge over each section | The section headers of the explorer, the changes and the commit |
| Chips with an icon and a value under a task | Branch, author, date and files under a commit, in a Cards view beside today's table |
| The task editor: description, notes, stats, commands, overview, connections | A Commit panel at the right with summary, description, stats, commands, overview, parents and children |
| A rail of icon buttons between file and editor, each with a tip | Close, open in the Diff window, side by side, below, previous and next commit |
| A floating dock at the bottom | Fetch, pull, push, stash and terminal; it can be pinned or hidden |
| Borders light up in the accent under the pointer and on what is chosen | Everywhere |

What stays: one click looks and only an explicit action switches, names are never cut, tabs in boxes by repository, Settings as it is, green and red for lines only. Operon dims the app behind its editor; here the panel is docked and nothing is covered.

In steps, each shown before the next:

1. The look alone: cards, badges, chips, borders. Nothing moves.
2. The Commit panel and its rail.
3. The Cards view of the history, beside the table. Rows are taller, so fewer fit: the table stays the first choice.
4. The dock. While it is shown, the buttons it holds leave the top bar.

Operon's code is not used, only the ideas.

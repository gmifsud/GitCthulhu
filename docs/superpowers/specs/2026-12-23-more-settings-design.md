# More settings: design

2026-12-23. grego approved rounds 1 and 2 the same day ("Yes go ahead"); round 3 needs its pictures and its own approval. From the seven screenshots of 2026-12-22 ("there are some more settings i would like to include").

About a third of what the screenshots show is there already: pull by merge or rebase, prune, automatic fetch, fonts and their sizes. This is about the rest. It is split in rounds, each usable by itself.

## Round 1: how things read

All in the Settings panel as it is today.

| Setting | Where | Choices | At first |
|---|---|---|---|
| Time zone | Appearance | This computer's time, or UTC | This computer's |
| Clock | Appearance | 24 hours, or AM and PM | 24 hours |
| Dates in the graph | Appearance | Date and time, or how long ago ("3 hours ago"), with the full date in the tip | Date and time |
| Tab width in diffs | Appearance | 2, 4 or 8 | 4, as now |
| Summary guide | Changes | Off, or a length. The commit box shows the count, and colours it once you are over. It never stops a commit | 72 |
| Line ends in diffs | Changes | Show, or ignore a change that is only in the line ends | Show, as now |
| Terminal | Git | Found by itself, or a program and its arguments | Found by itself, as now |
| Clone folder | Git | Remembered, or always the same folder | Remembered, as now |

**One thing changes without you choosing it: times.** Every date in the window is in UTC today, so a commit made at 15:00 can read as another hour. I recommend this computer's time from the start. The column then says "Date" and no longer "Date (UTC)".

Ignoring line ends is for reading only. Such a diff has no stage, unstage or discard buttons, because the patch would not match the file.

## Round 2: this repository, and git itself

**A new section, "This repository"**, for the repository of the tab in front, with its name at the top. All its worktrees share it. Each setting starts at "As everywhere", and says what that is.

| Setting | Kept in |
|---|---|
| Your name and email for commits | The repository's git config |
| Sign commits, and with which key | The repository's git config |
| Line endings (`core.autocrlf`) | The repository's git config |
| Pull by fast-forward, merge or rebase | GitCthulhu's settings |
| Prune when fetching | GitCthulhu's settings |

What is kept in git's config also holds for the terminal and for other programs. The panel says so. Changing line endings does not touch the files that are there; the panel says that too.

**In the Git section:**

- **Which git.** Shows the git in use and its version, and lets you choose another. This computer has two, under `C:\Program Files\Git` and `D:\Program Files\Git`; the one on `D:` comes first now. A program that is not git is refused.
- **Switching with uncommitted changes.** Ask each time, as now, or always stash and switch.

## Round 3: themes

Approved 2026-12-24 from the pictures ("Yes i like them but add another one which is semi dark which is more around slate grey or smoke gray based"). Both greys are built, as both were named.

| Setting | Choices | First value |
|---|---|---|
| Theme | Dark, Slate grey, Smoke grey, Light, Warm light, As Windows | Dark, as today |
| Accent | Orange, Blue, Violet, Green, My own colour | Orange, as today |

- **As Windows** is Dark or Light, by what Windows says for apps. It is read when the window opens and each time you come back to it.
- **My own colour** is typed as six digits, such as 2A74D8. Where it would be hard to read on the theme, it is drawn a little darker or lighter, never as another colour.
- Writing on the accent is black or white, whichever reads better.
- The graph's and the worktrees' colours keep their hue and are made darker on a light theme, lighter on a grey one, until they read.
- The terminal follows the theme, also while a shell runs. Outside Dark, text a program colours itself is drawn in the nearest shade that reads; borders, bars and prompt arrows keep their colour.
- The Diff window follows too: the window sends it the colours, so they are kept in one place. Its buttons that are on stay blue, whatever the accent. The merge window keeps its own look.
- Dark stays exactly as it is, except the small red count on the Activity tab, whose number becomes black to be readable.
- Text and code are at least 4.5 to 1 against what they lie on in the four new themes, line numbers and code on a changed word at least 3 to 1. A test checks every theme.

## Later, if you want it: submodules

Only 2 of the repositories under `D:\Repos` that I could see have submodules: `llama.cpp` and `rea`. Fetching, updating and pushing them is work of its own, more than a setting. I suggest leaving it until you need it.

## Left out, with the reason

| From the screenshots | Why |
|---|---|
| Switching SSL verification off | It lets anyone on the network pose as the server. Git's own config can still do it |
| Credential helper | Git for Windows has set one up, and GitCthulhu uses it |
| Encoding of messages and files | I know of no repository of yours that needs anything but UTF-8 |
| Language | All text is in English, written into the code. A second language is a project |
| Update check at launch | There are no releases to check yet |
| Avatars made from names | Looks only; the graph has one icon for everybody. Easy to add if you miss it |
| Limit on loaded history | It loads 100 commits at a time as you scroll, so there is nothing to limit |
| Scrollbars that hide | You asked for some to go already; tell me which others are in the way |
| Compact branch names, tag grouping | They cut or fold names, and you want names whole |
| Local changes or the Changes tab first | GitCthulhu shows both at once |
| Repository status on the Welcome page | Reading every repository would slow the start |

The tabs GPG signing, Custom action and AI were not in the pictures. If you want something from them, send me a picture.

## How it is built

- Each setting is one more entry in the list the Settings panel is made from, so search finds it, and one more field in the settings file. A file from before has the first value.
- Times in a zone need its rules for summer time. A library that has them, `jiff`, is already part of the build through `gix`; the window would use it directly.
- Git is started from one place, so another git is one change there.
- "This repository" reads and writes with `git config --local`. "As everywhere" removes the entry, so nothing is left behind.
- Tests first: dates on both sides of a change to summer time, each setting saved and read again, an old settings file, and on throwaway repositories a commit with its own name, signing, and going back to "As everywhere". Then the real window, off-screen.

## Order

Round 1, round 2, then the pictures for round 3. One commit for each group of settings.

## Decided

- Round 3 with five themes, 2026-12-24.
- Rounds 1 and 2 as they stand, with times in this computer's zone from the start. Nothing under "Left out" was asked for.
- What is under "Left out" stays out, and submodules with it, 2026-12-25 ("yes the stay out can stay out").

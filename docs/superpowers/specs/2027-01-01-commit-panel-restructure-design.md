# Commit panel: files on top, details foldable, folders selectable

Date: 2027-01-01. Status: approved by grego 2027-01-01 ("Go with A yes"), with the two additions under "Added on approval".

## What was asked

grego drew on a screenshot of the right-hand panel (a commit selected) and wrote: "i would like a bit of
restructuring on the right hand panel". He then added that a folder is folded "when clicking the +- button as
opposed to the whole row".

Read from the drawing and that message:

1. The changed files go to the top of the panel.
2. The commit's details (Summary, Overview, Parents) go under the files and can be collapsed.
3. A folder row can be selected, and the Diff pane shows what is selected.
4. Only the small fold control at the start of a folder row folds it. The rest of the row selects.

## How it works today

- Details are on top and the files under them, in one scroll (`gui_app/src/view/files_nav.rs`). This order dates
  from 2026-12-24; before that the files were on top. This design puts them back on top.
- A press anywhere on a folder row folds or unfolds it. A folder cannot be selected.
- A press on a file shows that one file in the Diff pane. With no file picked the Diff pane shows every file.
- The details cannot be folded. The whole panel folds to a rail (Ctrl+Shift+I).

## The design

```
 4 files  +140  -36                      (its own scroll)
 v [] src                           3    v folds; the rest of the row selects
      M  leaf-sync.ts           +19 -14
      M  membership.test.ts         +70
      M  membership.ts          +22  -3
   M  main.js                   +29 -19
 ------------------------------------------------
 v DETAILS   b92da86  fix: keep per-group rec...  (a press folds this part)
   SUMMARY   fix: keep per-group records when ...
   OVERVIEW  b92da86  Gregory Mifsud  1 Jan 2027 ...
   PARENTS   7c35683  feat: add multi-select tab actions
```

**Order and room.** Files on top with their own scroll. Details pinned under them with their own scroll, taking
what they need up to about 40% of the panel's height, so a commit with 200 files does not push the details out
of sight and long details do not hide the files.

**Folding the details.** The details get a header band, "Details", in the same style as the Explorer's section
headers. A press folds them to that one band, and the files take the room. Folded, the band still shows the
short id and the start of the summary, so nothing is needed from memory. Folded or not is saved and is the same
for every repository.

**Folder rows.** The chevron at the start of the row is a small button of its own: it alone folds and unfolds.
A press on the rest of the row selects the folder: the row is highlighted as a picked file is, and the Diff pane
shows only the files under that folder, in the order the pane lists files. Previous and next file step inside the folder.
A second press on the row, Escape, or a press on blank space deselects, and the Diff pane shows every file
again, as it does for a file today. A drag over a folder's name still selects its text and is no click.

**The fold control stays a chevron.** Every other tree in the window (branches, working tree changes) uses the
chevron, so +/- here would be the odd one out. It gets a hover state so it reads as a button.

## Added on approval

grego, 2027-01-01:

- "if you double click the folder open the diff window with the contents of those folders in the file list". A double
  click on a folder row selects the folder (it is not deselected by the second press) and opens the Diff window when
  it is not open. The window lists only the folder's files.
- "Why cant we open a menu on right clicking the folder to stage the folder as well." A right-click menu on a folder,
  built after the panel as its own commit.
- He accepts that a folder cannot be selected while several commits are selected.

## Approaches considered

- **A. Files scroll on top, details pinned below and foldable (chosen).** Both parts are always reachable. Costs
  a second scroll area in the panel.
- **B. Keep one scroll, only swap the order.** Smallest change, but with many files the details are a long
  scroll away, which is the fault that put the details on top on 2026-12-24.
- **C. A dragged divider between files and details.** Most control, more to build and to save. It can be added
  to A later without undoing anything.

## Not in this change

- **Several commits selected.** The panel gets the new order and the chevron-only fold. Selecting a folder there
  is left out: that view reads one file's net diff at a time, and a folder needs a design for reading many.
  Until then a press on a folder's name does nothing there.
- The working tree panel (Staged, Changes) is not touched. Its folders already have tick boxes.
- The folder menu is a second commit, not part of the panel change.

## Information kept

Nothing is removed. Folding hides the details behind one press and keeps the id and summary in view. A folder
selection narrows what the Diff pane shows, and the pane's heading names the folder so it is plain that other
files exist.

## Testing

Test first: reducer tests for select, deselect and step inside a folder; a layout test that a folder focus
keeps only its files. Then the real window drawn off-screen with real pointer events: chevron folds and does not
select, row selects and does not fold, details fold and stay folded after a restart.

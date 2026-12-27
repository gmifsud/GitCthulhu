# SettingsPanel

The one panel that floats beside the work instead of stopping it: Settings. Hand-written from `gui_app/src/view/settings.rs` and `gui_app/src/settings_panel.rs`.

**Anatomy.** A card 720 × 520, `bg-sidebar` fill, `radius-dialog`, no scrim. Its edge is a hairline of `bg-sidebar` mixed 30% towards `text-primary`: clearer than any line of the app behind it, in every theme. Its shadow is the `popup` shadow at twice the blur and offset and 1.3 times as dark, so the panel is seen to float over the app. Top to bottom: a 34 px title bar on `bg-chrome` (a grip of six dots, `Settings`, a close button); the search field; then a 150 px section list beside one scrolling page.

**A setting** is a title, what it does, and its control. The title is `Group: Name` at `body`, the group in `text-secondary` and the name semibold in `text-primary`. The description is one step smaller in `text-muted`. The control is as wide as the page; a tick box stands before its description instead, and a press on the words flips it. Settings are 22 px apart. A section's heading is +4 semibold on a band that runs from edge to edge of the page: `bg-sidebar` mixed 10% towards `text-primary`, with a 3 px `accent-primary` bar at its left, so a new section is seen while scrolling fast.

**About** is the last section. It holds the program's version with the commit it was built on, such as `0.1.0 (3e9f84b)`, which is shown and cannot be changed: plain text in the text font, where a control would be.

**The section list** marks the section in front with a `bg-raised` fill and a 2 px `accent-primary` bar at its left. A section the search left nothing in is `text-muted`.

**Placing.** It opens at the top right under the header, then wherever it was last dragged to by its title bar. It is always wholly inside the window, 8 px from the edges.

**Behaviour.** The app around it stays in use. Over the panel, nothing beneath reacts to the pointer. A press on it takes the keyboard from the app and holds shortcuts that touch git until the app is pressed again. Changes apply as they are made, so there is no Done button: close it with the cross, Escape, or the header's Settings button.

**What the consumer provides.** One entry in `SETTINGS` (section, group, name, description) and its control in `control`. The page, the list and the search follow from those.

**Don't** use this for anything that asks a question: that is a Dialog. Don't add a scrim, a second column of controls, or a setting with no description.

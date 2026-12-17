---
status: pending
type: note
word_count: 3191
language: en
---
# Floating Settings Panel Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn Settings from a fixed, blocking card into a VS Code-style panel that floats over the app, is dragged by its title bar, and leaves the app usable.

**Architecture:** All of Settings' state moves into one `SettingsPanel` struct on `GitApp`, with pure geometry, catalogue, search and highlight functions beside it. One small custom widget, `Gate`, does what iced 0.13 lacks: it hides the pointer from what a layer covers, withholds keys, and resets a widget's private state. The root view becomes a fixed stack of three layers: app, Settings, dialogs.

**Tech Stack:** Rust, iced 0.13 (`advanced` already on), the existing `gui_app`, `core_domain` and `config_adapter` crates.

**Spec:** `docs/superpowers/specs/2026-12-13-settings-panel-design.md` (approved by grego 2026-12-13). Read it first; its settings table and its Behaviour section are requirements, not repeated here.

## Global Constraints

- No new crates. `gui_app` depends on `core_domain` and iced only (ADR 0001). Every state change goes through `GitApp::update` (ADR 0002).
- No message per pointer move except while the panel is dragged (ADR 0007). Settings' part of `view` copies no model list and does no work that grows with the repository.
- The root is always `stack![main, settings, layer]`; an absent layer is `Space::new(Shrink, Shrink)`. Never wrap or unwrap a layer conditionally: iced resets scroll and cursors when the tree changes shape.
- Panel 720×520, margin 8 px, section list 150 px, at least 16 px between settings. Colours, radii and shadows come from `DesignTokens`.
- British English, sentence case. Exact copy: "Settings", "Search settings", "Close (Esc)", "Loading models…", and `No settings match “{query}”.`
- Keep each file's own line endings. Commit straight to `main`, only files you changed; never push, stash, reset or switch branch. **Another session may be editing `settings.rs`, `app.rs` and `model.rs`:** run `git status` and re-read before each edit.
- Test first. `cargo test --offline -p gui_app --lib` passes before every commit; run the whole workspace's tests at Tasks 3 and 7.

## Review Focus

1. **Escape or ✕ while the title bar is still held:** the drag ends with the panel; the next pointer move does not move anything (Task 3: `closing_ends_the_drag`).
2. **A settings file with an absurd place** (65535, 65535), or a monitor that has gone: the panel opens fully in view (Task 3: `an_absurd_place_is_drawn_in_view`).
3. **Switching repository tabs with Settings open and a key half typed:** Settings stays open and keeps the text (Task 3: `switching_tabs_keeps_settings`).
4. **Choosing from a drop-down whose list hangs below the panel:** that press counts as one on the panel, so Ctrl+Enter still does not commit (Task 5: `a_choice_outside_the_panel_is_still_settings`).
5. **A search of only spaces, or with stray ones:** spaces alone show everything; "  pull   mode " finds Pull: Mode (Task 4: `spaces_do_not_count`).

## Files

| File | Responsibility |
|---|---|
| `gui_app/src/view/gate.rs` (new) | The `Gate` widget and its tests |
| `gui_app/src/settings_panel.rs` (new) | `SettingsPanel` state, panel geometry, the catalogue, search, highlight, and the app-level tests for Settings |
| `gui_app/src/view/settings.rs` | Drawing only: title bar, search, section list, page, one control per setting |
| `gui_app/src/view/chrome.rs` | Shared styles for tick box, slider, drop-down and its menu |
| `gui_app/src/view/mod.rs` | The three layers and what each covers |
| `gui_app/src/app.rs` | Messages, handlers, subscriptions, Escape order |
| `core_domain/src/model.rs` | `PanelPlace` in `WindowLayout` |

---

### Task 1: Two faults that stand alone

Loading models claims to write a commit message, and a key typed just before quitting is lost.

**Files:** Modify `gui_app/src/app.rs`, `gui_app/src/view/settings.rs` (the "Load models" button). Test: `app.rs` tests.

**Interfaces:**
- Produces: `GitApp.agent_models_loading: bool`; `GitApp.agent_token_unsaved: bool`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn loading_models_is_not_writing_a_commit_message() {
    let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
    let _ = app.update(Message::RefreshAgentModels);
    assert!(app.agent_models_loading);
    assert!(!app.agent_busy, "the suggest button stays available");
    assert_eq!(app.running_label().as_deref(), Some("Loading models…"));
}

#[test]
fn a_key_typed_just_before_quitting_is_saved() {
    let mut app = GitApp::with_repo(Arc::new(FakeGitRepository::ok()));
    assert!(!app.must_save_on_close(None));
    let _ = app.update(Message::AgentTokenChanged("kilo-token".into()));
    assert!(app.must_save_on_close(None), "the window's place is unknown, the key is not saved");
    assert!(app.must_save_on_close(app.settings.window_placement), "nor when the place is unchanged");
    let _ = app.update(Message::CloseSettings);
    assert!(!app.must_save_on_close(None));
}
```

Use the real name of the function that returns "Writing a commit message…" (about line 6520) in place of `running_label`.

- [ ] **Step 2: Run them.** `cargo test --offline -p gui_app --lib -- loading_models_is a_key_typed` → fails to compile: the new names are missing.
- [ ] **Step 3: Implement.** `refresh_models` and `AgentModelsLoaded` use `agent_models_loading` instead of `agent_busy`; `OpenSettings` and the "Load models" button check it. The label goes after the `agent_busy` one. Add `fn must_save_on_close(&self, placement: Option<WindowPlacement>) -> bool` (a new known placement, or an unsaved token); `WindowPlacementRead` stores the placement only when it is `Some`, and saves before `iced::exit()` whenever the function says so. `AgentTokenChanged` sets the flag; `CloseSettings` clears it.
- [ ] **Step 4: Run `cargo test --offline -p gui_app --lib`.** All pass.
- [ ] **Step 5: Commit** `fix(settings): loading models says so; a key typed before quitting is saved`.

### Task 2: `Gate`, and tips that respect what covers them

**Files:** Create `gui_app/src/view/gate.rs`. Modify `gui_app/src/view/mod.rs`.

**Interfaces:**
- Produces:

```rust
pub(super) struct Gate<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> { /* content, covered, keys, epoch */ }
pub(super) fn gate<'a, Message, Theme, Renderer>(content: impl Into<Element<'a, Message, Theme, Renderer>>) -> Gate<'a, Message, Theme, Renderer>;
impl Gate {
    /// The pointer is hidden from the content while over this area.
    pub(super) fn covered(self, area: Option<Rectangle>) -> Self;
    /// The content is given no key events.
    pub(super) fn without_keys(self) -> Self;
    /// When this number changes, the content's widget state starts afresh (closes an open drop-down).
    pub(super) fn epoch(self, epoch: u64) -> Self;
}
```

Behaviour the signatures do not determine:
- `covered`: `on_event`, `draw` and `mouse_interaction` pass `Cursor::Unavailable` while the pointer is in the area, **unless** a button went down on the content outside the area and is still held (widget state `held: bool`, set on a `ButtonPressed` that reaches the gate uncovered, cleared on `ButtonReleased`). That keeps splitter and scroll-bar drags alive across the panel.
- `without_keys`: `Event::Keyboard(KeyPressed | KeyReleased)` returns `Ignored` without reaching the content. `ModifiersChanged` passes.
- `epoch`: kept in the gate's state; `diff` replaces the child tree with `Tree::new(&content)` when it differs.
- Everything else, `operate` and `overlay` included, forwards to the content. `overlay` is forwarded even when covered.

- [ ] **Step 1: Write the failing tests** in `gate.rs`, as `#[cfg(all(test, debug_assertions))]`: iced's null renderer `()` exists only in debug builds, and `perf_harness` runs in release. Drive `Gate<_, _, ()>` over a `mouse_area` or `slider` through `Widget::layout` and `on_event`, collecting published messages. Names and what each asserts:
  - `a_covered_pointer_never_enters`: a move to a covered point publishes nothing; to an uncovered point publishes the `on_enter` message.
  - `covering_the_pointer_leaves`: entered while uncovered, then rebuilt as covered; the next move publishes `on_exit`.
  - `a_drag_begun_outside_keeps_its_pointer`: press a slider outside the area, move into the area, and it still publishes values; after the release, a move in the area publishes nothing.
  - `keys_are_withheld`: a hovered slider in `without_keys` ignores ArrowDown, returns `Ignored` and publishes nothing; without it, it publishes.
  - `a_new_epoch_starts_the_content_afresh`: a pressed `pick_list` has an overlay; after `diff` with a new epoch it has none; with the same epoch it keeps it.
- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib gate` → fails to compile.
- [ ] **Step 3: Implement `Gate`,** then in `view/mod.rs` wrap `main` in `gate(main).covered(..)` always, with the whole window (`Rectangle::with_size(Size::INFINITY)`) when the layer above is a `dialog`, the shortcuts sheet, the lost stashes sheet or the loading cover, else `None`. Correct the comment that says `opaque` keeps hovers out.
- [ ] **Step 4: Run the `gui_app` tests.** All pass.
- [ ] **Step 5: Commit** `fix(view): nothing under a dialog reacts to the pointer`.

### Task 3: Settings floats, moves and stops being a dialog

The contents stay as they are (tabs); only the frame changes.

**Files:** Create `gui_app/src/settings_panel.rs`. Modify `core_domain/src/model.rs`, `config_adapter/src/lib.rs` (test only), `gui_app/src/{lib,app}.rs`, `gui_app/src/view/{mod,settings,top_bar}.rs`.

**Interfaces:**
- Consumes: `gate` from Task 2.
- Produces:

```rust
// core_domain, exported as the other layout types are
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelPlace { pub x: u16, pub y: u16 }
// WindowLayout gains, last: #[serde(skip_serializing_if = "Option::is_none")] pub settings_panel: Option<PanelPlace>

// gui_app::settings_panel
pub(crate) const PANEL: Size = Size::new(720.0, 520.0);
pub(crate) const MARGIN: f32 = 8.0;
#[derive(Debug, Default)]
pub(crate) struct SettingsPanel { pub open: bool, pub place: Option<PanelPlace>, pub drag: Option<Vector> }
/// Where the panel is drawn: `place` moved inside the window, or the top right under the header.
pub(crate) fn panel_rect(place: Option<PanelPlace>, window: Size) -> Rectangle;

// GitApp: `settings_panel: SettingsPanel` replaces `settings_open`; `settings_tab` stays until Task 6
// Message: SettingsDragStarted, SettingsDragMoved(Point)
```

`panel_rect`: the size is `PANEL` cut to the window less both margins; the first place is `x = window.width − width − MARGIN`, `y = top_bar::HEADER_HEIGHT + MARGIN`; then both are clamped. A window of zero size (not yet reported) counts as 1280×800.

- [ ] **Step 1: Write the failing tests.** In `settings_panel.rs`:

```rust
#[test]
fn the_first_place_is_the_top_right() {
    let rect = panel_rect(None, Size::new(1282.0, 832.0));
    assert_eq!((rect.x, rect.width, rect.height), (1282.0 - 720.0 - 8.0, 720.0, 520.0));
    assert_eq!(rect.y, HEADER_HEIGHT + 8.0);
}

#[test]
fn an_absurd_place_is_drawn_in_view() {
    for window in [Size::new(1282.0, 832.0), Size::new(600.0, 400.0), Size::new(0.0, 0.0)] {
        let rect = panel_rect(Some(PanelPlace { x: 65535, y: 65535 }), window);
        let window = if window.width == 0.0 { Size::new(1280.0, 800.0) } else { window };
        assert!(rect.x >= 8.0 && rect.x + rect.width <= window.width - 8.0);
        assert!(rect.y >= 8.0 && rect.y + rect.height <= window.height - 8.0);
    }
}
```

and, through `GitApp::update`:
  - `a_drag_moves_the_panel_and_is_saved_once`: at 1282×832, start at a point in the title bar, move by (−200, +50): `panel_rect` moved by exactly that; `settings.window_layout.settings_panel` is still `None`; after `PointerReleased` it is `Some`. A later `SetLayout` keeps it.
  - `a_press_without_a_move_sets_no_place`.
  - `a_smaller_window_moves_it_and_a_larger_one_brings_it_back`: `place` is unchanged by `WindowResized`.
  - `closing_ends_the_drag`: after start then `CloseSettings`, a `SettingsDragMoved` changes nothing and `drag` is `None`.
  - `switching_tabs_keeps_settings`: with two tabs, switch with Settings open and a typed key: still open, same key.
  - `the_button_toggles_and_the_palette_only_opens`.
  - `closing_the_last_tab_closes_settings`.
  - `the_list_walks_with_settings_open`: ArrowDown (`ListKey`) moves the graph's selection.
  - `auto_fetch_runs_with_settings_open_and_not_under_a_confirm`. Change the existing `auto_fetch_is_off_by_default…` test to use a confirm as its dialog.
  - `escape_closes_front_first`: Settings open with each of a confirm, a context menu, the palette, the branch pop-up and the diff's find bar: Escape closes that, then Settings. Settings open in focus mode: Escape closes Settings and focus mode stays.

  In `config_adapter`: the place survives a save and load; a file without it loads as `None`.
- [ ] **Step 2: Run** `cargo test --offline -p gui_app -p config_adapter -p core_domain --lib` → fails to compile.
- [ ] **Step 3: Implement the model and state.** `GitApp::new` reads the place from `settings.window_layout`; `window_layout()` writes it back, so the existing `remember_layout` on `PointerReleased` saves it. `SettingsDragStarted` reads `pointer::position()` and keeps the grab offset from `panel_rect`'s corner; `SettingsDragMoved` sets `place` to the clamped result, rounded. A `CursorMoved` subscription runs only while `drag` is set, as `terminal_drag`'s does. `PointerReleased` and `CloseSettings` clear `drag`.
- [ ] **Step 4: Implement the behaviour.** Remove Settings from `modal_open()` and from `dialog()`. At the end of `update`, if no session is open and Settings is, close it through `CloseSettings`. Reorder `handle_escape` to: shortcuts, lost stashes, palette, clone, compare, repositories flyout, detach, context menu, the five prompts and confirms, branch pop-up, diff find, **Settings**, focus mode, tips, tab picker, error, diff focus. `OpenSettings` also clears a showing tip. The top bar button sends `CloseSettings` when open.
- [ ] **Step 5: Implement the view.** The root becomes `stack![gate(main).covered(a), gate(settings).covered(b), layer]`: `a` is the whole window under a covering layer (Task 2), else `panel_rect` when Settings is open; `b` is the whole window under a covering layer, else `None`. The Settings layer is a window-sized container with the rect's corner as padding and `opaque(card)` inside; no backdrop. The card is the title bar then today's tabs and body. Title bar: `bg_chrome`, grip, "Settings", ✕ with the tip "Close (Esc)"; the bar, but not the ✕, is a `mouse_area` with `Interaction::Grab` (`Grabbing` while dragged) that sends `SettingsDragStarted`. The grip is two columns of three 2 px dots drawn with containers: the icon font has no grip. Done goes.
- [ ] **Step 6: Run the workspace tests.** `cargo test --offline --workspace` passes.
- [ ] **Step 7: Commit** `feat(settings): a floating panel you can drag, with the app usable behind it`.

### Task 4: The catalogue and search

Pure code; nothing on screen changes.

**Files:** Modify `gui_app/src/settings_panel.rs`.

**Interfaces:**
- Produces:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SettingsSection { #[default] Appearance, Git, Changes, WorktreeTabs, Agents }  // ALL, label(), anchor() -> &'static str
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingId { Font, TextSize, HeaderMark, DiffTextSize, PullMode, MergeNoFf, FetchPrune, AutoFetch, ForcePush, ShowUnversioned, KeepTab, KiloKey, KiloModel }
pub(crate) struct Setting { pub id: SettingId, pub section: SettingsSection, pub group: Option<&'static str>, pub name: &'static str, pub about: &'static str }
pub(crate) const SETTINGS: &[Setting];   // in the order of the spec's table
/// The settings a search leaves, in order. Every word must appear in the section, group, name or description.
pub(crate) fn found(query: &str) -> impl Iterator<Item = &'static Setting>;
/// The section the list highlights. `tops` are the headings' offsets in the page.
pub(crate) fn section_in_front(tops: &[(SettingsSection, f32)], offset: f32, reach: f32, chosen: Option<SettingsSection>) -> Option<SettingsSection>;
```

Titles and descriptions are the spec's table. "Today's note" is the matching `note(..)` text in `view/settings.rs`, word for word. `ForcePush` is "Force push with lease without asking." followed by today's note. If `editor_command` is already in `AppSettings`, add `SettingId::EditorCommand` at the end of Git, named "Editor command", with the description the diff-window session gave it.

`section_in_front`: `reach` is content height less page height, never below 0. If `chosen`'s heading would sit at `min(its top, reach)` and `offset` is within 1 px of that, it is `chosen`. Else, at `offset >= reach − 1` with `reach > 0`, the last in `tops`. Else the last whose top is `<= offset + 1`, or the first.

- [ ] **Step 1: Write the failing tests:**
  - `every_setting_is_listed_once_and_grouped_by_section`: ids are unique, and the sections appear in `ALL`'s order without returning to an earlier one.
  - `search_looks_everywhere_for_every_word`: "pull mode" → `PullMode` is found; "PRUNE" → `FetchPrune`; "agents" → `KiloKey` and `KiloModel`; "lease" → `ForcePush`; "font prune" → none.
  - `spaces_do_not_count`: `"   "` finds all; `"  pull   mode "` finds the same as `"pull mode"`.
  - `the_highlight_follows_the_page`: tops 0, 300, 900, 1000, 1100 and reach 800. Offset 0 → Appearance; 299 → Git (within 1 px); 500 → Git; 800 with nothing chosen → Agents; 800 with Changes chosen → Changes; 600 with Changes chosen → Git; reach 0 and nothing chosen → Appearance.
- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib settings_panel` → fails to compile.
- [ ] **Step 3: Implement.** `found` compares lower-cased text.
- [ ] **Step 4: Run the tests.** Pass.
- [ ] **Step 5: Commit** `feat(settings): every setting described once, with search`.

### Task 5: Who has the keyboard

**Files:** Modify `gui_app/src/settings_panel.rs`, `gui_app/src/app.rs`, `gui_app/src/view/settings.rs`.

**Interfaces:**
- Consumes: `SettingId`, `panel_rect`, `SettingsPanel`, `gate(..).without_keys()`, `gate(..).epoch(..)`.
- Produces:

```rust
// SettingsPanel gains
pub has_keys: bool,            // the last press was on the panel
pub menu: Option<SettingId>,   // the open drop-down
pub menu_epoch: u64,
pub choice_press: bool,        // the next press is the one that chose from a drop-down
pub(crate) const PANEL_ID: &str = "settings-panel";   // container id of the card
// Message: PointerPressed, SettingsMenuOpened(SettingId), SettingsMenuClosed, SettingsChosen(Box<Message>)
```

How it works:
- While Settings is open, a subscription sends `PointerPressed` for any button press. The handler: if `choice_press`, clear it and treat the press as on the panel; else it is on the panel when `pointer::position()` is inside `panel_rect` and nothing is drawn above Settings. It sets `has_keys`, and for a press on the panel returns an `Operation` that unfocuses every focusable outside the container `PANEL_ID` (it does not descend into that container).
- Every Settings drop-down uses `on_open(SettingsMenuOpened(id))`, `on_close(SettingsMenuClosed)`, and wraps its choice in `SettingsChosen`, whose handler clears `menu`, sets `choice_press` and `has_keys`, then handles the inner message. iced sends widget messages before subscription messages for the same event, so the choice arrives first.
- "Close the menu" is `menu = None; menu_epoch += 1`. All Settings drop-downs sit in a `gate` with that epoch. It happens on Escape (before the Settings step), on `CloseSettings`, and at the end of `update` when `menu` is set and something is drawn above Settings (`modal_open()`, palette, repositories flyout, branch pop-up or loading card).
- `RunAction` for an id that `touches_git` does nothing while Settings is open and `has_keys`. `PaletteActivate` sets `has_keys` false around its inner `update` and restores it: a command picked in Ctrl+P is meant.
- Both sliders sit in `gate(..).without_keys()`.

- [ ] **Step 1: Write the failing tests** in `settings_panel.rs` (set the pointer with `pointer::record`; it is a shared static, so these tests take one `Mutex` guard):
  - `ctrl_enter_never_commits_from_settings`: staged file and summary; press inside the panel; `RunAction(Commit)` starts nothing. Press outside; it commits.
  - `a_command_picked_in_the_palette_still_runs`: `has_keys` set, `Fetch` activated in the palette starts a fetch, and `has_keys` is still set after.
  - `a_choice_outside_the_panel_is_still_settings`: `SettingsChosen(UiFontChosen)` then `PointerPressed` at a point below the panel: `has_keys` is true; the next press there clears it.
  - `a_press_on_a_dialog_over_settings_is_not_settings`.
  - `escape_closes_an_open_drop_down_first`: Escape clears `menu`, moves the epoch on, and Settings stays open; the second closes it.
  - `anything_above_settings_closes_its_drop_down`: for the palette and a confirm.
  - `unfocus_spares_the_panel`: run the operation over a small `column!` of two focused `text_input`s, one inside a container with `PANEL_ID`, with the null renderer (debug only, as in Task 2): only the outer one loses focus.
- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib settings_panel` → fails.
- [ ] **Step 3: Implement** as above.
- [ ] **Step 4: Run the `gui_app` tests.** All pass.
- [ ] **Step 5: Commit** `feat(settings): keys go to the panel or the app, never both`.

### Task 6: The VS Code page

**Files:** Modify `gui_app/src/view/{settings,chrome}.rs`, `gui_app/src/app.rs`, `gui_app/src/settings_panel.rs`.

**Interfaces:**
- Consumes: everything from Tasks 3 to 5.
- Produces:

```rust
// SettingsPanel gains
pub query: String, pub section: SettingsSection, pub chosen: Option<SettingsSection>
// Message: SettingsSearchChanged(String), SettingsSectionChosen(SettingsSection),
//          SettingsScrolled { offset: f32, reach: f32 }, SettingsMeasured { tops: Vec<(SettingsSection, f32)>, offset: f32, reach: f32 }
// view/chrome.rs
pub(super) fn tick_style(tokens) -> impl Fn(&Theme, checkbox::Status) -> checkbox::Style;
pub(super) fn slider_style(tokens) -> impl Fn(&Theme, slider::Status) -> slider::Style;
pub(super) fn pick_style(tokens) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style;
pub(super) fn pick_menu_style(tokens) -> impl Fn(&Theme) -> overlay::menu::Style;
```

`SettingsTab`, `settings_tab` and `SettingsTabChosen` go. So does their test, replaced by `settings_reopen_at_the_section_in_front`.

- **Measuring:** an `Operation` records the page scrollable's bounds and each heading container's bounds by `section.anchor()`; a top is heading `y` less page `y` (iced lays out scrolled content unscrolled). `SettingsScrolled` runs it and gets `SettingsMeasured`, which sets `section` through `section_in_front`. Choosing a section sets `section` and `chosen`, clears a search that hides it, then measures and scrolls there with `scroll_to`. Opening does the same for the remembered section. A changed search clears `chosen` and scrolls to 0.
- **Escape** gains its step before Settings: a non-empty `query` (not only spaces) is cleared. `CloseSettings` clears it too.
- **Models:** pass `app.agent_models.as_slice()` while `menu == Some(KiloModel)`, otherwise a slice of only the model in use: iced writes out every option on every layout.

- [ ] **Step 1: Write the failing tests:**
  - `settings_reopen_at_the_section_in_front`: choose Changes, close, open: `section` is Changes and `chosen` is `Some(Changes)`.
  - `escape_clears_the_search_then_closes`.
  - `a_dimmed_section_clears_the_search`: query "prune", choose Appearance → query empty, section Appearance. Choosing Git keeps the query.
  - `scrolling_moves_the_highlight`: `SettingsMeasured` with Task 4's tops and offset 500 → Git.
  - `the_whole_model_list_is_given_only_while_open`: a `fn model_options(&GitApp) -> &[String]` is 1 long with 400 models loaded, and 400 long with the menu open.
  - `headings_are_measured_unscrolled`: the operation over a scrolled page with two headings returns tops that do not depend on the scroll (null renderer, debug only).
- [ ] **Step 2: Run** `cargo test --offline -p gui_app --lib settings_panel` → fails.
- [ ] **Step 3: Implement the styles.** Fields and drop-downs: `bg_app`, `chip_border`, the accent when open, radius `control`; menu: `bg_raised`, `border`, the chosen row on `accent_primary` with black text (the design system's text on an ember fill). Tick box: accent fill with a black tick when on, `bg_app` with `chip_border` when off. Slider: accent rail behind a round accent handle, `chip_border` ahead of it.
- [ ] **Step 4: Implement the page** as the spec's "The page", "The section list" and "Search" say. One `fn control(app, id, ..) -> Element` with an exhaustive `match` on `SettingId`, so a new setting does not compile without its control. The list marks the section in front with `bg_raised` and a 2 px accent bar at its left, and draws sections with no match in `text_muted`. A tick box's description is its label.
- [ ] **Step 5: Run the `gui_app` tests.** All pass.
- [ ] **Step 6: Commit** `feat(settings): one searchable page in VS Code's style`.

### Task 7: See it, measure it, record it

**Files:** Modify `gui_app/src/view/mod.rs` (`perf_harness`), `design/system/` (the Dialog page, `layout.md`, a new `components/SettingsPanel/` page in the form of its neighbours), `docs/analysis/2026-11-24-usability-triage.md`, the memory note `requested-items-status`.

- [ ] **Step 1: Off-screen render.** Install the harness as the memory note `offscreen-render-check` says (copy the originals of `Cargo.toml`, `Cargo.lock` and `lib.rs` first). Add steps for press, release, text and opening Settings, and have it run the app's tasks or send the resulting messages by hand where a step needs them. Render the spec's list: 1282×832 and 1000×600, text size 12 and 18, each section, a search, no match, an open drop-down, a drag and a drag to each edge, a click and a scroll on the graph with Settings open, a click, a scroll and a two-second hover over the panel above the graph, and a confirm above Settings. Look at every image; fix what is wrong, with a test where one can hold it.
- [ ] **Step 2: Remove the harness.** `git status --short` shows no change to `Cargo.toml`, `Cargo.lock` or `lib.rs` beyond the tasks' own.
- [ ] **Step 3: Measure.** `perf_harness` gains `whole window, Settings open` with 400 models loaded. Run `cargo test --release --offline -p gui_app perf_harness -- --ignored --nocapture`. Settings open adds less than 1 ms to the window's build; if not, find out why before going on.
- [ ] **Step 4: Run** `cargo test --offline --workspace` and `cargo clippy --offline -p gui_app`: all pass, with no new warnings.
- [ ] **Step 5: Update** the design pages, the triage row (built, what was rendered, hand check pending) and the memory note.
- [ ] **Step 6: Commit** `docs(settings): design pages and triage; perf harness covers Settings`, with the numbers in the message.
- [ ] **Step 7: Ask grego** before using his screen to check the feel of the drag, or ask him to try it.

//! The layer over the Diff pane's rows that makes it read like a read-only editor: it draws
//! the selection and the caret, and turns presses, drags and keys into selection messages.
//!
//! It sits on top of the rows and captures nothing, so the hunk buttons beneath still take
//! their clicks. A message is sent on a press, on a move while the button is held, and on a
//! key while the pane has the caret: a pointer merely passing over costs nothing (ADR 0007).

use std::time::{Duration, Instant};

use iced::keyboard::{self, key::Named, Key};
use iced::mouse;
use iced::widget::canvas::{self, event, Event};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

use crate::app::Message;
use crate::diff_select::{line_at, DiffKey, DiffSelection, Grain, Motion, Pane, Pos, Surface};
use crate::theme::DesignTokens;

/// Presses this close together, on the same spot, count as a double or triple click.
const MULTI_CLICK: Duration = Duration::from_millis(400);
const CARET_WIDTH: f32 = 1.5;

/// Where the text of each column sits across a pane `width` wide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Columns {
    pub split: bool,
    /// Width of everything left of a column's text: its line numbers (and the +/- mark).
    pub gutter: f32,
    /// Width of what is between the two sides.
    pub divider: f32,
    /// Width of the buttons beside each change: between the two sides, or in one column left of
    /// the +/- mark. 0 in a diff that is only read.
    pub buttons: f32,
    /// Width of the +/- mark.
    pub mark: f32,
}

impl Columns {
    /// The text of `pane` runs from the first value to the second.
    pub(crate) fn span(&self, pane: Pane, width: f32) -> (f32, f32) {
        let side = (width - self.divider) / 2.0;
        match pane {
            Pane::Unified => (self.gutter, width),
            Pane::Left => (self.gutter, side),
            Pane::Right => (side + self.divider + self.gutter, width),
        }
    }

    /// Whether `x` is where the buttons are. A press there is theirs.
    fn on_buttons(&self, x: f32, width: f32) -> bool {
        let from = if self.split { (width - self.divider) / 2.0 } else { self.gutter - self.mark - self.buttons };
        (from..from + self.buttons).contains(&x)
    }

    /// The column under `x`. A point in a gutter belongs to the text beside it.
    pub(crate) fn pane_at(&self, x: f32, width: f32) -> Pane {
        if !self.split {
            Pane::Unified
        } else if x < (width - self.divider) / 2.0 {
            Pane::Left
        } else {
            Pane::Right
        }
    }

    /// The character boundary nearest `x` in `pane`.
    pub(crate) fn col_at(&self, pane: Pane, x: f32, width: f32, char_width: f32) -> usize {
        let (from, _) = self.span(pane, width);
        if char_width <= 0.0 {
            return 0;
        }
        ((x - from) / char_width).round().max(0.0) as usize
    }
}

/// The overlay for one frame.
pub(crate) struct DiffOverlay {
    /// Which diff this layer is over.
    pub surface: Surface,
    /// `tops[i]..tops[i + 1]` is line `i` ([`crate::diff_select::tops`]).
    pub tops: Vec<f32>,
    /// Whether each line is a row of text (not a file, hunk or note row).
    pub text_rows: Vec<bool>,
    pub columns: Columns,
    /// One character's width; with a font whose characters differ, the widest's.
    pub char_width: f32,
    /// With such a font, how wide each character of each line is: the old or only side's text,
    /// then the new side's.
    pub widths: Option<Vec<[Vec<f32>; 2]>>,
    pub selection: Option<DiffSelection>,
    /// The pane has the caret: keys go to it.
    pub focused: bool,
    /// Lines a Page key moves by.
    pub page: usize,
    /// The first character drawn: the text is scrolled sideways by this many.
    pub first_col: usize,
    /// Long lines go on below: the characters on each row of text
    /// ([`crate::diff_view::Layout::wrap`]). The text is then never scrolled sideways.
    pub wrap: Option<usize>,
    /// Where to keep the width the rows are drawn at while they do not wrap, so that it is
    /// known when wrapping is turned on ([`crate::app::GitApp::diff_width`]). While they wrap,
    /// the rows are made for a width and keep it themselves.
    pub seen_width: Option<std::rc::Rc<std::cell::Cell<f32>>>,
    /// Height of a row of text.
    pub row: f32,
    pub tokens: DesignTokens,
}

/// Characters one notch of the wheel moves the text sideways.
const COLUMNS_PER_NOTCH: f32 = 6.0;

/// Sideways scroll for a wheel turn: Shift turns the wheel's vertical turn sideways, and a
/// trackpad's sideways swipe counts as it is. Positive is towards the end of the lines.
pub(crate) fn wheel_columns(delta: mouse::ScrollDelta, shift: bool, char_width: f32) -> i32 {
    let (x, y, per) = match delta {
        mouse::ScrollDelta::Lines { x, y } => (x, y, COLUMNS_PER_NOTCH),
        mouse::ScrollDelta::Pixels { x, y } => (x, y, if char_width > 0.0 { 1.0 / char_width } else { 0.0 }),
    };
    let across = if shift && x == 0.0 { y } else { x };
    (-across * per).round() as i32
}

/// The text a size larger (1) or smaller (-1) for a wheel turn: away from you is larger, as in
/// an editor. `None` for a turn that is only sideways.
pub(crate) fn wheel_zoom(delta: mouse::ScrollDelta) -> Option<i8> {
    let (mouse::ScrollDelta::Lines { y, .. } | mouse::ScrollDelta::Pixels { y, .. }) = delta;
    (y != 0.0).then_some(if y > 0.0 { 1 } else { -1 })
}

/// The same for a key held with Ctrl: + (or =, the same key without Shift) and -.
pub(crate) fn zoom_key(key: &Key, modifiers: keyboard::Modifiers) -> Option<i8> {
    match key {
        Key::Character(c) if modifiers.command() && matches!(c.as_str(), "+" | "=") => Some(1),
        Key::Character(c) if modifiers.command() && c.as_str() == "-" => Some(-1),
        _ => None,
    }
}

/// True for a key that code with a caret uses itself: moving, selecting, copying, finding and
/// the text size. Such a key never reaches the app's shortcuts while the caret is in the code,
/// and no app action may be given it. [`DiffOverlay::key`] and [`zoom_key`] must agree (tested).
#[cfg_attr(not(test), expect(dead_code, reason = "the Keyboard settings refuse these keys: next commit"))]
pub(crate) fn code_area_owns(key: &Key, modifiers: keyboard::Modifiers) -> bool {
    let command = modifiers.command();
    match key {
        Key::Named(
            Named::ArrowLeft
            | Named::ArrowRight
            | Named::ArrowUp
            | Named::ArrowDown
            | Named::Home
            | Named::End
            | Named::PageUp
            | Named::PageDown
            | Named::F3,
        ) => true,
        Key::Character(c) => command && ["a", "c", "f", "+", "=", "-"].iter().any(|own| c.as_str().eq_ignore_ascii_case(own)),
        _ => false,
    }
}

/// How many characters fit across one column of text in a diff `width` wide.
pub(crate) fn visible_columns(columns: &Columns, char_width: f32, width: f32) -> usize {
    let (from, to) = columns.span(if columns.split { Pane::Left } else { Pane::Unified }, width);
    if char_width > 0.0 { ((to - from) / char_width).floor().max(0.0) as usize } else { 0 }
}

/// What the pointer is doing here.
#[derive(Debug, Default)]
pub(crate) struct Pointer {
    /// Shift is held: the wheel scrolls sideways.
    shift: bool,
    /// Ctrl is held: the wheel changes the text size.
    command: bool,
    dragging: bool,
    last_press: Option<(Instant, Pos, Pane)>,
    clicks: u8,
}

impl DiffOverlay {
    /// The widths of the characters drawn of one line from character `first` on: those not
    /// scrolled off sideways, or the `fit` of one row of a wrapped line.
    fn drawn(&self, pane: Pane, line: usize, first: usize, fit: Option<usize>) -> Option<&[f32]> {
        let widths = &self.widths.as_ref()?.get(line)?[usize::from(pane == Pane::Right)];
        let widths = widths.get(first..).unwrap_or_default();
        Some(&widths[..fit.map_or(widths.len(), |fit| fit.min(widths.len()))])
    }

    /// Rows of text `line` is drawn on: more than one for a long line that wraps.
    fn rows(&self, line: usize) -> usize {
        match (self.tops.get(line), self.tops.get(line + 1)) {
            (Some(top), Some(bottom)) if self.row > 0.0 => (((bottom - top) / self.row).round() as usize).max(1),
            _ => 1,
        }
    }

    /// The first character of the row of `line` at height `y`: where the text was scrolled
    /// sideways to, or the start of that row of a wrapped line. A height above or below the line
    /// counts as its first or last row.
    fn first_at(&self, line: usize, y: f32) -> usize {
        let Some(fit) = self.wrap else {
            return self.first_col;
        };
        let top = self.tops.get(line).copied().unwrap_or(0.0);
        let row = if self.row > 0.0 { ((y - top) / self.row).floor().max(0.0) as usize } else { 0 };
        row.min(self.rows(line) - 1) * fit
    }

    /// The character boundary of `line` nearest `at`.
    fn col_at(&self, pane: Pane, line: usize, at: Point, width: f32) -> usize {
        let first = self.first_at(line, at.y);
        let Some(widths) = self.drawn(pane, line, first, self.wrap) else {
            let along = self.columns.col_at(pane, at.x, width, self.char_width);
            // Past the end of a wrapped row is its end, not a character of the row below.
            return first + self.wrap.map_or(along, |fit| along.min(fit));
        };
        let mut left = self.columns.span(pane, width).0;
        for (passed, wide) in widths.iter().enumerate() {
            if at.x < left + wide / 2.0 {
                return first + passed;
            }
            left += wide;
        }
        first + widths.len()
    }

    /// Where the boundary before character `col` of `line` is drawn, within the text's span, and
    /// on which of the line's rows: the first, unless long lines wrap. The rows of a line are
    /// those of its longer side, so the end of a side that fills its rows is at the start of the
    /// next.
    fn x_at(&self, pane: Pane, line: usize, col: usize, width: f32) -> (f32, usize) {
        let (from, to) = self.columns.span(pane, width);
        let (row, first) = match self.wrap {
            Some(fit) => {
                let row = (col / fit.max(1)).min(self.rows(line) - 1);
                (row, row * fit)
            }
            None => (0, self.first_col),
        };
        let along = match self.drawn(pane, line, first, self.wrap) {
            Some(widths) => widths.iter().take(col.saturating_sub(first)).sum(),
            None => (col as f32 - first as f32) * self.char_width,
        };
        ((from + along).clamp(from, to), row)
    }

    /// The text position under a point of the overlay, when that point is on a text row.
    fn hit(&self, at: Point, width: f32) -> Option<(Pane, Pos)> {
        let line = line_at(&self.tops, at.y)?;
        if !self.text_rows.get(line).copied().unwrap_or(false) || self.columns.on_buttons(at.x, width) {
            return None;
        }
        let pane = self.columns.pane_at(at.x, width);
        Some((pane, Pos { line, col: self.col_at(pane, line, at, width) }))
    }

    /// While dragging, the pointer may leave the text: the nearest line still counts.
    fn drag_target(&self, at: Point, width: f32, pane: Pane) -> Pos {
        let last = self.tops.len().saturating_sub(2);
        let line = if at.y < 0.0 { 0 } else { line_at(&self.tops, at.y).unwrap_or(last) };
        Pos { line, col: self.col_at(pane, line, at, width) }
    }

    /// What to wash for a selection in a pane `width` wide: one rectangle for each row of text
    /// it covers, so a wrapped line has as many as it has rows.
    fn washes(&self, held: &DiffSelection, width: f32) -> Vec<Rectangle> {
        let (from, to) = self.columns.span(held.pane, width);
        let (start, end) = held.range();
        let mut washes = Vec::new();
        if held.is_caret() {
            return washes;
        }
        for line in start.line..=end.line {
            if !self.text_rows.get(line).copied().unwrap_or(false) {
                continue;
            }
            let Some(top) = self.tops.get(line) else { break };
            let first = if line == start.line { self.x_at(held.pane, line, start.col, width) } else { (from, 0) };
            let last = if line == end.line { self.x_at(held.pane, line, end.col, width) } else { (to, self.rows(line) - 1) };
            for row in first.1..=last.1 {
                let left = if row == first.1 { first.0 } else { from };
                let right = if row == last.1 { last.0 } else { to };
                if right > left {
                    washes.push(Rectangle::new(Point::new(left, *top + row as f32 * self.row), Size::new(right - left, self.row)));
                }
            }
        }
        washes
    }

    /// How many characters fit across one column of text.
    fn visible_columns(&self, width: f32) -> usize {
        visible_columns(&self.columns, self.char_width, width)
    }

    fn key(&self, key: &Key, modifiers: keyboard::Modifiers) -> Option<DiffKey> {
        let command = modifiers.command();
        let shift = modifiers.shift();
        let motion = match key {
            Key::Character(c) if command && c.as_str().eq_ignore_ascii_case("c") => return Some(DiffKey::Copy),
            Key::Character(c) if command && c.as_str().eq_ignore_ascii_case("a") => return Some(DiffKey::SelectAll),
            Key::Character(c) if command && c.as_str().eq_ignore_ascii_case("f") => return Some(DiffKey::Find),
            Key::Named(Named::F3) => return Some(DiffKey::FindNext(!shift)),
            Key::Named(Named::ArrowLeft) => Motion::Left,
            Key::Named(Named::ArrowRight) => Motion::Right,
            Key::Named(Named::ArrowUp) => Motion::Up,
            Key::Named(Named::ArrowDown) => Motion::Down,
            Key::Named(Named::Home) if command => Motion::Top,
            Key::Named(Named::End) if command => Motion::Bottom,
            Key::Named(Named::Home) => Motion::Home,
            Key::Named(Named::End) => Motion::End,
            Key::Named(Named::PageUp) => Motion::PageUp(self.page),
            Key::Named(Named::PageDown) => Motion::PageDown(self.page),
            _ => return None,
        };
        Some(DiffKey::Move(motion, shift))
    }
}

impl canvas::Program<Message> for DiffOverlay {
    type State = Pointer;

    fn update(
        &self,
        state: &mut Self::State,
        event: Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> (event::Status, Option<Message>) {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let hit = cursor.position_in(bounds).and_then(|at| self.hit(at, bounds.width));
                let Some((pane, pos)) = hit else {
                    // A press anywhere else takes the caret away from the diff.
                    state.dragging = false;
                    return (event::Status::Ignored, self.focused.then_some(Message::DiffBlur(self.surface)));
                };
                let now = Instant::now();
                let repeat = state
                    .last_press
                    .is_some_and(|(when, last, side)| now.duration_since(when) <= MULTI_CLICK && last == pos && side == pane);
                state.clicks = if repeat { state.clicks % 3 + 1 } else { 1 };
                state.last_press = Some((now, pos, pane));
                state.dragging = true;
                let grain = match state.clicks {
                    2 => Grain::Word,
                    3 => Grain::Line,
                    _ => Grain::Caret,
                };
                let visible = self.visible_columns(bounds.width);
                (event::Status::Ignored, Some(Message::DiffPress { surface: self.surface, pane, pos, grain, visible }))
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.dragging => {
                let (Some(held), Some(at)) = (self.selection, cursor.position()) else {
                    return (event::Status::Ignored, None);
                };
                let at = Point::new(at.x - bounds.x, at.y - bounds.y);
                let pos = self.drag_target(at, bounds.width, held.pane);
                (event::Status::Ignored, Some(Message::DiffDrag { surface: self.surface, pos, y: at.y }))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if state.command && cursor.is_over(bounds) => {
                // Taken here, so the list does not also scroll.
                (event::Status::Captured, wheel_zoom(delta).map(|by| Message::DiffZoom { surface: self.surface, by }))
            }
            // Wrapped text has nothing off to the side.
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if self.wrap.is_none() && cursor.is_over(bounds) => {
                match wheel_columns(delta, state.shift, self.char_width) {
                    // Taken here, so the list does not also scroll up or down.
                    0 => (event::Status::Ignored, None),
                    by => (event::Status::Captured, Some(Message::DiffScrollX { surface: self.surface, by })),
                }
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.shift = modifiers.shift();
                state.command = modifiers.command();
                (event::Status::Ignored, None)
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.dragging = false;
                (event::Status::Ignored, None)
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) if self.focused => {
                let zoom = zoom_key(&key, modifiers).map(|by| Message::DiffZoom { surface: self.surface, by });
                let message = zoom.or_else(|| self.key(&key, modifiers).map(Message::DiffKey));
                // A key used here is taken: the app's own listener hears only ignored keys, and
                // would walk the history or the changes list with the same press.
                let status = if message.is_some() { event::Status::Captured } else { event::Status::Ignored };
                (status, message)
            }
            _ => (event::Status::Ignored, None),
        }
    }

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        if let (Some(seen), None) = (&self.seen_width, self.wrap) {
            seen.set(bounds.width);
        }
        if let Some(held) = self.selection {
            let wash = Color { a: 0.32, ..self.tokens.accent_primary };
            for part in self.washes(&held, bounds.width) {
                frame.fill_rectangle(part.position(), part.size(), wash);
            }
            // A caret scrolled out of view sideways is not drawn at the edge.
            if self.focused && (self.wrap.is_some() || held.caret.col >= self.first_col) {
                if let Some(top) = self.tops.get(held.caret.line) {
                    let (x, row) = self.x_at(held.pane, held.caret.line, held.caret.col, bounds.width);
                    frame.fill_rectangle(
                        Point::new(x, *top + row as f32 * self.row + 2.0),
                        Size::new(CARET_WIDTH, self.row - 4.0),
                        self.tokens.code_strong(),
                    );
                }
            }
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, state: &Self::State, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        let over_text = cursor.position_in(bounds).is_some_and(|at| self.hit(at, bounds.width).is_some());
        if state.dragging || over_text {
            mouse::Interaction::Text
        } else {
            // Not ours: the button underneath shows its own cursor.
            mouse::Interaction::None
        }
    }
}

/// Height of the bar under a diff.
pub(crate) const SIDEWAYS_BAR_HEIGHT: f32 = 12.0;
const THUMB_INSET: f32 = 3.0;

/// The bar under a diff's rows that moves its text sideways. The rows do not scroll sideways
/// as a list would: each line is cut at a character, so this bar counts in characters. It is as
/// wide as the rows above it and shows a thumb only while the longest line does not fit.
///
/// As the history's bar, it sends a message only while the button is held on it (ADR 0007).
pub(crate) struct SidewaysBar {
    pub surface: Surface,
    pub columns: Columns,
    pub char_width: f32,
    /// Characters in the longest line.
    pub longest: usize,
    /// The first character drawn.
    pub first_col: usize,
    pub tokens: DesignTokens,
}

impl SidewaysBar {
    /// Where the thumb is in a bar `width` wide (its `top` is its left edge and its `height` its
    /// width), and how many characters fit across a column.
    fn thumb(&self, width: f32) -> (Option<super::history_scrollbar::Thumb>, usize) {
        let visible = visible_columns(&self.columns, self.char_width, width);
        let thumb = super::history_scrollbar::thumb(width, visible as f32, self.longest as f32, self.first_col as f32);
        (thumb, visible)
    }

    /// The message that puts the thumb's left edge at `left`.
    fn scroll_to(&self, left: f32, thumb_width: f32, width: f32, visible: usize) -> Message {
        let (first, _) =
            super::history_scrollbar::offset_at(left, thumb_width, width, visible as f32, self.longest as f32);
        Message::DiffScrollXTo { surface: self.surface, first: first.round() as usize, visible }
    }
}

impl canvas::Program<Message> for SidewaysBar {
    /// Held by the pointer: how far right of the thumb's left edge it was grabbed.
    type State = Option<f32>;

    fn update(
        &self,
        state: &mut Self::State,
        event: Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> (event::Status, Option<Message>) {
        let Event::Mouse(event) = event else {
            return (event::Status::Ignored, None);
        };
        let (Some(thumb), visible) = self.thumb(bounds.width) else {
            *state = None;
            return (event::Status::Ignored, None);
        };
        match event {
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let Some(at) = cursor.position_in(bounds) else {
                    return (event::Status::Ignored, None);
                };
                if at.x >= thumb.top && at.x <= thumb.top + thumb.height {
                    *state = Some(at.x - thumb.top);
                    return (event::Status::Captured, None);
                }
                // A press on the track brings the thumb's middle under the pointer, and the drag
                // carries on from there.
                let grab = thumb.height / 2.0;
                *state = Some(grab);
                (event::Status::Captured, Some(self.scroll_to(at.x - grab, thumb.height, bounds.width, visible)))
            }
            mouse::Event::CursorMoved { .. } => {
                let (Some(grab), Some(at)) = (*state, cursor.position()) else {
                    return (event::Status::Ignored, None);
                };
                let left = at.x - bounds.x - grab;
                (event::Status::Captured, Some(self.scroll_to(left, thumb.height, bounds.width, visible)))
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) => {
                *state = None;
                (event::Status::Ignored, None)
            }
            _ => (event::Status::Ignored, None),
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        if let (Some(thumb), _) = self.thumb(bounds.width) {
            let hot = state.is_some() || cursor.is_over(bounds);
            let height = bounds.height - THUMB_INSET * 2.0;
            let shape = canvas::Path::rounded_rectangle(
                Point::new(thumb.top + 1.0, THUMB_INSET),
                Size::new((thumb.height - 2.0).max(1.0), height),
                (height / 2.0).into(),
            );
            frame.fill(&shape, self.tokens.code_scroller(hot));
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPLIT: Columns = Columns { split: true, gutter: 44.0, divider: 1.0, buttons: 0.0, mark: 0.0 };
    const UNIFIED: Columns = Columns { split: false, gutter: 102.0, divider: 1.0, buttons: 0.0, mark: 14.0 };

    #[test]
    fn each_side_of_a_split_diff_has_its_own_text_span() {
        assert_eq!(SPLIT.span(Pane::Left, 801.0), (44.0, 400.0));
        assert_eq!(SPLIT.span(Pane::Right, 801.0), (445.0, 801.0));
        assert_eq!(UNIFIED.span(Pane::Unified, 801.0), (102.0, 801.0));
    }

    #[test]
    fn a_point_belongs_to_the_column_it_is_over_gutter_included() {
        assert_eq!(SPLIT.pane_at(10.0, 801.0), Pane::Left, "the left gutter");
        assert_eq!(SPLIT.pane_at(399.0, 801.0), Pane::Left);
        assert_eq!(SPLIT.pane_at(410.0, 801.0), Pane::Right, "the right gutter");
        assert_eq!(UNIFIED.pane_at(700.0, 801.0), Pane::Unified);
    }

    #[test]
    fn a_point_maps_to_the_nearest_character_boundary() {
        // Characters 8 px wide: boundaries at 44, 52, 60…
        assert_eq!(SPLIT.col_at(Pane::Left, 44.0, 801.0, 8.0), 0);
        assert_eq!(SPLIT.col_at(Pane::Left, 47.0, 801.0, 8.0), 0, "nearer the boundary before");
        assert_eq!(SPLIT.col_at(Pane::Left, 49.0, 801.0, 8.0), 1, "nearer the boundary after");
        assert_eq!(SPLIT.col_at(Pane::Left, 5.0, 801.0, 8.0), 0, "in the gutter: the start of the line");
        assert_eq!(SPLIT.col_at(Pane::Right, 445.0 + 80.0, 801.0, 8.0), 10);
        assert_eq!(SPLIT.col_at(Pane::Left, 100.0, 801.0, 0.0), 0, "no width known yet");
    }

    fn overlay() -> DiffOverlay {
        DiffOverlay {
            surface: Surface::Pane,
            tops: vec![0.0, 26.0, 50.0, 70.0, 90.0],
            text_rows: vec![false, false, true, true],
            columns: SPLIT,
            char_width: 8.0,
            widths: None,
            selection: None,
            focused: true,
            page: 20,
            first_col: 0,
            wrap: None,
            seen_width: None,
            row: 20.0,
            tokens: DesignTokens::deep_focus(),
        }
    }

    /// "iiMM": narrow letters 4 px wide, then wide ones of 12.
    fn uneven() -> DiffOverlay {
        let advance = |c: char| if c == 'i' { 4.0 } else { 12.0 };
        let line = |text: &str| text.chars().map(advance).collect::<Vec<f32>>();
        let rows = vec![[vec![], vec![]], [vec![], vec![]], [line("iiMM"), line("MM")], [line("M"), vec![]]];
        DiffOverlay { widths: Some(rows), ..overlay() }
    }

    #[test]
    fn letters_of_different_widths_are_hit_where_they_are_drawn() {
        let overlay = uneven();
        // The left text starts at 44: boundaries at 44, 48, 52, 64, 76.
        let col = |x| overlay.hit(Point::new(x, 55.0), 801.0).expect("a text row").1.col;
        assert_eq!([col(44.0), col(47.0), col(53.0), col(57.0), col(59.0), col(75.0)], [0, 1, 2, 2, 3, 4]);
        assert!(col(300.0) >= 4, "past the end of the line");
        assert_eq!(overlay.x_at(Pane::Left, 2, 3, 801.0), (64.0, 0));
        assert_eq!(overlay.x_at(Pane::Right, 2, 1, 801.0), (445.0 + 12.0, 0));

        let scrolled = DiffOverlay { first_col: 2, ..uneven() };
        assert_eq!(scrolled.x_at(Pane::Left, 2, 3, 801.0).0, 44.0 + 12.0, "counted from the first letter drawn");
        assert_eq!(scrolled.hit(Point::new(55.0, 55.0), 801.0).expect("text").1.col, 3);
    }

    #[test]
    fn a_press_lands_on_text_rows_only() {
        let overlay = overlay();
        assert_eq!(overlay.hit(Point::new(60.0, 55.0), 801.0), Some((Pane::Left, Pos { line: 2, col: 2 })));
        assert_eq!(overlay.hit(Point::new(60.0, 30.0), 801.0), None, "a fold takes its own click");
        assert_eq!(overlay.hit(Point::new(60.0, 500.0), 801.0), None, "below the last line");
    }

    #[test]
    fn a_press_on_the_buttons_beside_a_change_leaves_the_selection_alone() {
        use canvas::Program;
        let press = |columns: Columns, x: f32| {
            let overlay = DiffOverlay { columns, ..overlay() };
            let bounds = Rectangle { x: 0.0, y: 0.0, width: 801.0, height: 90.0 };
            let event = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
            overlay.update(&mut Pointer::default(), event, bounds, mouse::Cursor::Available(Point::new(x, 55.0))).1
        };
        // Side by side they are between the two texts; in one column, after the line numbers.
        let split = Columns { divider: 41.0, buttons: 41.0, ..SPLIT };
        let unified = Columns { buttons: 40.0, ..UNIFIED };
        for (columns, on, beside) in [(split, 400.0, 430.0), (unified, 60.0, 110.0)] {
            // The lines chosen are what the button acts on: moving the caret would change them.
            assert!(matches!(press(columns, on), Some(Message::DiffBlur(_))), "{columns:?}");
            assert!(matches!(press(columns, beside), Some(Message::DiffPress { .. })), "{columns:?}");
        }
    }

    #[test]
    fn a_press_on_text_scrolled_sideways_names_the_character_under_it() {
        let overlay = DiffOverlay { first_col: 30, ..overlay() };
        assert_eq!(overlay.hit(Point::new(60.0, 55.0), 801.0), Some((Pane::Left, Pos { line: 2, col: 32 })));
        assert_eq!(overlay.visible_columns(801.0), 44, "(400 - 44) / 8");
    }

    /// Ten characters a row, and line 2 long enough for two rows.
    fn wrapped() -> DiffOverlay {
        DiffOverlay { tops: vec![0.0, 26.0, 50.0, 90.0, 110.0], wrap: Some(10), ..overlay() }
    }

    #[test]
    fn a_press_on_a_lower_row_of_a_wrapped_line_names_the_character_there() {
        let overlay = wrapped();
        let hit = |x, y| overlay.hit(Point::new(x, y), 801.0);
        assert_eq!(hit(60.0, 55.0), Some((Pane::Left, Pos { line: 2, col: 2 })), "its first row");
        assert_eq!(hit(60.0, 75.0), Some((Pane::Left, Pos { line: 2, col: 12 })), "its second row");
        assert_eq!(hit(300.0, 55.0), Some((Pane::Left, Pos { line: 2, col: 10 })), "past the end of a row: its end");
        assert_eq!(hit(300.0, 75.0), Some((Pane::Left, Pos { line: 2, col: 20 })));
        assert_eq!(hit(60.0, 95.0), Some((Pane::Left, Pos { line: 3, col: 2 })), "the line below starts lower");
        // Scrolled sideways before wrap was put on: that is not counted.
        let scrolled = DiffOverlay { first_col: 30, ..wrapped() };
        assert_eq!(scrolled.hit(Point::new(60.0, 75.0), 801.0), Some((Pane::Left, Pos { line: 2, col: 12 })));
    }

    #[test]
    fn a_caret_past_the_first_row_of_a_wrapped_line_is_drawn_on_its_row() {
        let overlay = wrapped();
        assert_eq!(overlay.x_at(Pane::Left, 2, 3, 801.0), (44.0 + 24.0, 0));
        assert_eq!(overlay.x_at(Pane::Left, 2, 12, 801.0), (44.0 + 16.0, 1));
        assert_eq!(overlay.x_at(Pane::Left, 2, 10, 801.0), (44.0, 1), "the first character of the second row");
        assert_eq!(overlay.x_at(Pane::Left, 2, 20, 801.0), (44.0 + 80.0, 1), "the end of the line stays on its last row");
        assert_eq!(overlay.x_at(Pane::Left, 3, 4, 801.0), (44.0 + 32.0, 0), "a line of one row");
        // Letters of different widths, two a row: "ii" then "MM".
        let uneven = DiffOverlay { tops: wrapped().tops, wrap: Some(2), ..uneven() };
        assert_eq!(uneven.x_at(Pane::Left, 2, 3, 801.0), (44.0 + 12.0, 1));
        assert_eq!(uneven.hit(Point::new(55.0, 75.0), 801.0).expect("text").1.col, 3);
        assert_eq!(uneven.hit(Point::new(55.0, 55.0), 801.0).expect("text").1.col, 2, "the end of the first row");
    }

    #[test]
    fn a_selection_is_washed_a_row_of_text_at_a_time() {
        let held = |anchor: (usize, usize), caret: (usize, usize)| DiffSelection {
            pane: Pane::Left,
            anchor: Pos { line: anchor.0, col: anchor.1 },
            caret: Pos { line: caret.0, col: caret.1 },
        };
        let rect = |x: f32, y: f32, width: f32| Rectangle::new(Point::new(x, y), Size::new(width, 20.0));
        let overlay = wrapped();
        // From the fourth character of line 2 to the third of its second row.
        assert_eq!(overlay.washes(&held((2, 3), (2, 12)), 801.0), [rect(68.0, 50.0, 400.0 - 68.0), rect(44.0, 70.0, 16.0)]);
        assert_eq!(
            overlay.washes(&held((3, 2), (2, 12)), 801.0),
            [rect(60.0, 70.0, 400.0 - 60.0), rect(44.0, 90.0, 16.0)],
            "dragged upwards, from the line below"
        );
        assert_eq!(overlay.washes(&held((2, 3), (2, 3)), 801.0), [], "a caret");
        // Not wrapped: one rectangle a line, as it was.
        let plain = self::overlay();
        assert_eq!(plain.washes(&held((2, 3), (3, 2)), 801.0), [rect(68.0, 50.0, 400.0 - 68.0), rect(44.0, 70.0, 16.0)]);
    }

    #[test]
    fn the_wheel_moves_nothing_sideways_while_long_lines_wrap() {
        use canvas::Program;
        let turn = |overlay: DiffOverlay| {
            let bounds = Rectangle { x: 0.0, y: 0.0, width: 801.0, height: 110.0 };
            let event = Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 } });
            let mut held = Pointer { shift: true, ..Pointer::default() };
            overlay.update(&mut held, event, bounds, mouse::Cursor::Available(Point::new(60.0, 55.0)))
        };
        assert!(matches!(turn(overlay()), (event::Status::Captured, Some(Message::DiffScrollX { by: 6, .. }))));
        assert!(matches!(turn(wrapped()), (event::Status::Ignored, None)));
    }

    fn press(overlay: DiffOverlay, key: Key, modifiers: keyboard::Modifiers) -> (event::Status, Option<Message>) {
        use canvas::Program;
        let bounds = Rectangle { x: 0.0, y: 0.0, width: 801.0, height: 110.0 };
        let event = Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
        });
        overlay.update(&mut Pointer::default(), event, bounds, mouse::Cursor::Unavailable)
    }

    /// Shift+Up with the caret in the diff used to move the history or the changes list as well,
    /// which loaded another diff: the pane flickered and the selection was lost.
    #[test]
    fn a_key_the_focused_diff_uses_is_captured() {
        let shift = keyboard::Modifiers::SHIFT;
        let up = || Key::Named(Named::ArrowUp);
        for overlay in [overlay as fn() -> DiffOverlay, wrapped] {
            assert!(matches!(
                press(overlay(), up(), shift),
                (event::Status::Captured, Some(Message::DiffKey(DiffKey::Move(Motion::Up, true))))
            ));
            assert!(matches!(press(overlay(), up(), keyboard::Modifiers::empty()), (event::Status::Captured, Some(_))));
            // Not the diff's key: the app's shortcut still runs.
            assert!(matches!(press(overlay(), Key::Character("p".into()), keyboard::Modifiers::COMMAND), (event::Status::Ignored, None)));
            // No caret here: the lists keep their arrows.
            assert!(matches!(press(DiffOverlay { focused: false, ..overlay() }, up(), shift), (event::Status::Ignored, None)));
        }
    }

    #[test]
    fn code_area_owns_agrees_with_the_pane() {
        use keyboard::Modifiers;
        let ctrl = Modifiers::COMMAND;
        let named = [
            Named::ArrowLeft, Named::ArrowRight, Named::ArrowUp, Named::ArrowDown, Named::Home, Named::End,
            Named::PageUp, Named::PageDown, Named::F3, Named::F5, Named::Enter, Named::Escape, Named::Tab,
        ];
        let letters = ["a", "c", "f", "+", "=", "-", "p", "s", "r", "k"];
        let keys = named.into_iter().map(Key::Named).chain(letters.into_iter().map(|c| Key::Character(c.into())));
        for key in keys {
            for modifiers in [Modifiers::empty(), Modifiers::SHIFT, ctrl, ctrl | Modifiers::SHIFT] {
                let used = press(overlay(), key.clone(), modifiers).1.is_some();
                assert_eq!(code_area_owns(&key, modifiers), used, "{key:?} with {modifiers:?}");
            }
        }
    }

    #[test]
    fn shift_and_the_wheel_or_a_sideways_swipe_scroll_across() {
        use mouse::ScrollDelta::{Lines, Pixels};
        assert_eq!(wheel_columns(Lines { x: 0.0, y: -1.0 }, true, 8.0), 6, "Shift and the wheel down: towards the end");
        assert_eq!(wheel_columns(Lines { x: 0.0, y: 1.0 }, true, 8.0), -6);
        assert_eq!(wheel_columns(Lines { x: 0.0, y: -1.0 }, false, 8.0), 0, "the wheel alone scrolls up and down");
        assert_eq!(wheel_columns(Pixels { x: -40.0, y: 0.0 }, false, 8.0), 5, "a trackpad swipe, in characters");
    }

    #[test]
    fn ctrl_with_the_wheel_or_a_sign_changes_the_text_size() {
        use mouse::ScrollDelta::{Lines, Pixels};
        assert_eq!(wheel_zoom(Lines { x: 0.0, y: 1.0 }), Some(1), "away from you: larger");
        assert_eq!(wheel_zoom(Pixels { x: 0.0, y: -12.0 }), Some(-1));
        assert_eq!(wheel_zoom(Lines { x: 1.0, y: 0.0 }), None, "sideways alone is not a size");

        let ctrl = keyboard::Modifiers::COMMAND;
        assert_eq!(zoom_key(&Key::Character("=".into()), ctrl), Some(1), "the + key without Shift");
        assert_eq!(zoom_key(&Key::Character("+".into()), ctrl | keyboard::Modifiers::SHIFT), Some(1));
        assert_eq!(zoom_key(&Key::Character("-".into()), ctrl), Some(-1));
        assert_eq!(zoom_key(&Key::Character("-".into()), keyboard::Modifiers::empty()), None);
    }

    fn bar(longest: usize, first_col: usize) -> SidewaysBar {
        let overlay = overlay();
        SidewaysBar { surface: Surface::Pane, columns: overlay.columns, char_width: 8.0, longest, first_col, tokens: overlay.tokens }
    }

    #[test]
    fn the_bar_under_a_diff_has_a_thumb_only_while_a_line_does_not_fit() {
        // 44 characters fit across a column 801 wide (see above).
        assert_eq!(bar(44, 0).thumb(801.0), (None, 44));
        let (thumb, visible) = bar(444, 0).thumb(801.0);
        let thumb = thumb.expect("a line ten times too long");
        assert_eq!((visible, thumb.top), (44, 0.0));
        assert!((thumb.height - 801.0 * 44.0 / 444.0).abs() < 0.01, "as much of the bar as of the line shows");
        let end = bar(444, 400).thumb(801.0).0.expect("scrolled to the end");
        assert!((end.top + end.height - 801.0).abs() < 0.01);
    }

    #[test]
    fn dragging_the_bar_names_the_first_character_to_draw() {
        let bar = bar(444, 0);
        let (thumb, visible) = bar.thumb(801.0);
        let width = thumb.expect("a thumb").height;
        let to = |left: f32| match bar.scroll_to(left, width, 801.0, visible) {
            Message::DiffScrollXTo { surface: Surface::Pane, first, visible: 44 } => first,
            other => panic!("{other:?}"),
        };
        assert_eq!(to(0.0), 0);
        assert_eq!(to(801.0 - width), 400, "the end: the last 44 characters");
        assert_eq!(to(9_000.0), 400, "no further");
        assert_eq!(to((801.0 - width) / 2.0), 200);
    }

    #[test]
    fn a_drag_past_either_end_still_names_a_line() {
        let overlay = overlay();
        assert_eq!(overlay.drag_target(Point::new(60.0, -40.0), 801.0, Pane::Left).line, 0);
        assert_eq!(overlay.drag_target(Point::new(60.0, 9_000.0), 801.0, Pane::Left).line, 3);
        let wrapped = wrapped();
        assert_eq!(wrapped.drag_target(Point::new(60.0, 75.0), 801.0, Pane::Left), Pos { line: 2, col: 12 }, "the row under the pointer");
        assert_eq!(wrapped.drag_target(Point::new(60.0, -40.0), 801.0, Pane::Left), Pos { line: 0, col: 2 });
        assert_eq!(wrapped.drag_target(Point::new(60.0, 9_000.0), 801.0, Pane::Left), Pos { line: 3, col: 2 });
    }

    #[test]
    fn the_keys_of_a_read_only_editor_are_answered() {
        let overlay = overlay();
        let none = keyboard::Modifiers::empty();
        let ctrl = keyboard::Modifiers::COMMAND;
        assert_eq!(overlay.key(&Key::Character("c".into()), ctrl), Some(DiffKey::Copy));
        assert_eq!(overlay.key(&Key::Character("A".into()), ctrl), Some(DiffKey::SelectAll));
        assert_eq!(overlay.key(&Key::Character("f".into()), ctrl), Some(DiffKey::Find));
        assert_eq!(overlay.key(&Key::Named(Named::F3), keyboard::Modifiers::SHIFT), Some(DiffKey::FindNext(false)));
        assert_eq!(overlay.key(&Key::Character("c".into()), none), None, "typing does nothing: read-only");
        assert_eq!(overlay.key(&Key::Named(Named::ArrowDown), keyboard::Modifiers::SHIFT), Some(DiffKey::Move(Motion::Down, true)));
        assert_eq!(overlay.key(&Key::Named(Named::End), ctrl), Some(DiffKey::Move(Motion::Bottom, false)));
        assert_eq!(overlay.key(&Key::Named(Named::PageDown), none), Some(DiffKey::Move(Motion::PageDown(20), false)));
    }
}

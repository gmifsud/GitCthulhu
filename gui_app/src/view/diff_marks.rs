//! The strip beside a diff's scrollbar: a mark where each change is in the whole diff, in the
//! colour of its kind. A press goes to the nearest one.

use iced::mouse;
use iced::widget::canvas::{self, event, Event};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

use crate::app::Message;
use crate::diff_select::Surface;
use crate::diff_view::{Cell, Layout, Line};
use crate::theme::DesignTokens;
use core_domain::DiffLineKind;

pub(crate) const MARKS_WIDTH: f32 = 10.0;
/// So that a change of one line in a long diff can be seen.
const LEAST_HEIGHT: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Added,
    Removed,
    Changed,
}

/// One change: where it is, as parts of the diff's height, and the line it starts at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mark {
    pub from: f32,
    pub to: f32,
    pub line: usize,
    pub kind: Kind,
}

/// The marks of `layout`, whose lines are at `tops`.
pub(crate) fn marks(layout: &Layout, tops: &[f32]) -> Vec<Mark> {
    let whole = tops.last().copied().unwrap_or(0.0).max(1.0);
    layout
        .changes()
        .into_iter()
        .map(|line| {
            let run = layout.lines[line..].iter().take_while(|line| line.is_change());
            let (mut added, mut removed, mut count) = (false, false, 0);
            for row in run {
                count += 1;
                let (new, old) = match row {
                    Line::Split { left, right } => (right.cell != Cell::Empty, left.cell != Cell::Empty),
                    Line::Unified { kind, .. } => (*kind == DiffLineKind::Added, *kind == DiffLineKind::Removed),
                    _ => (false, false),
                };
                added |= new;
                removed |= old;
            }
            let kind = match (added, removed) {
                (true, false) => Kind::Added,
                (false, true) => Kind::Removed,
                _ => Kind::Changed,
            };
            Mark { from: tops[line] / whole, to: tops[line + count] / whole, line, kind }
        })
        .collect()
}

pub(crate) struct DiffMarks {
    pub surface: Surface,
    pub marks: Vec<Mark>,
    pub tokens: DesignTokens,
}

impl DiffMarks {
    /// The mark nearest `at`, a part of the height.
    fn nearest(&self, at: f32) -> Option<&Mark> {
        let away = |mark: &Mark| (mark.from - at).max(at - mark.to).max(0.0);
        self.marks.iter().min_by(|a, b| away(a).total_cmp(&away(b)))
    }
}

impl canvas::Program<Message> for DiffMarks {
    type State = ();

    fn update(&self, _state: &mut (), event: Event, bounds: Rectangle, cursor: mouse::Cursor) -> (event::Status, Option<Message>) {
        let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event else {
            return (event::Status::Ignored, None);
        };
        let pressed = cursor.position_in(bounds).and_then(|at| self.nearest(at.y / bounds.height));
        match pressed {
            Some(mark) => (event::Status::Captured, Some(Message::ShowDiffLine { surface: self.surface, line: mark.line })),
            None => (event::Status::Ignored, None),
        }
    }

    fn draw(&self, _state: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), self.tokens.diff_gutter);
        for mark in &self.marks {
            let ink: Color = match mark.kind {
                Kind::Added => self.tokens.added_mark,
                Kind::Removed => self.tokens.removed_mark,
                Kind::Changed => self.tokens.modified_mark,
            };
            let height = ((mark.to - mark.from) * bounds.height).max(LEAST_HEIGHT);
            let top = (mark.from * bounds.height).min(bounds.height - height);
            frame.fill_rectangle(Point::new(1.0, top), Size::new(bounds.width - 2.0, height), ink);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, _state: &(), bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if !self.marks.is_empty() && cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_folds::DiffFolds;
    use crate::diff_view::{layout, Shape};
    use core_domain::{ChangeKind, DiffLine, Hunk, Patch};

    fn laid(split: bool) -> Layout {
        let (same, gone, came) = (DiffLineKind::Context, DiffLineKind::Removed, DiffLineKind::Added);
        let lines = [(gone, "a"), (came, "A"), (same, "b"), (came, "c"), (came, "d"), (same, "e"), (gone, "f"), (same, "g")];
        let hunk = Hunk {
            header: "@@ -1,5 +1,6 @@".into(),
            lines: lines.iter().map(|(kind, text)| DiffLine::new(*kind, *text)).collect(),
        };
        let patch = Patch { path: "a.rs".into(), hunks: vec![hunk], binary: false, kind: ChangeKind::Modified, old_path: None };
        let folds = DiffFolds::default();
        layout(&[patch], &Shape { focus: None, budget: 100, split, row: 10.0, folds: &folds, all: false, tab: 4 })
    }

    #[test]
    fn each_change_has_a_mark_of_its_kind_where_it_is() {
        for split in [true, false] {
            let laid = laid(split);
            let marks = marks(&laid, &crate::diff_select::tops(&laid));
            assert_eq!(marks.iter().map(|mark| mark.kind).collect::<Vec<_>>(), [Kind::Changed, Kind::Added, Kind::Removed]);
        }
        let laid = laid(true);
        // Seven rows: a|A, b, c, d, e, f, g.
        let second = marks(&laid, &crate::diff_select::tops(&laid))[1];
        assert_eq!((second.line, second.from, second.to), (2, 20.0 / 70.0, 40.0 / 70.0));
    }

    #[test]
    fn a_press_goes_to_the_nearest_change() {
        let laid = laid(true);
        let strip = DiffMarks {
            surface: Surface::Pane,
            marks: marks(&laid, &crate::diff_select::tops(&laid)),
            tokens: DesignTokens::deep_focus(),
        };
        let at = |part: f32| strip.nearest(part).map(|mark| mark.line);
        assert_eq!([at(0.0), at(0.3), at(0.6), at(1.0)], [Some(0), Some(2), Some(2), Some(5)]);
        assert_eq!(DiffMarks { marks: vec![], ..strip }.nearest(0.5), None);
    }
}

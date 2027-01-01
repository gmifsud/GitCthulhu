//! The line under changed text of a diff, as Settings has it: its width, whether it is whole,
//! dashed or dotted, and how much of the change's colour it has. The colour is the caller's.
//!
//! A dashed line is one widget that fills its marks while it draws. Each mark is placed from the
//! left of the window, not of its word, so the marks of words side by side keep one rhythm, and
//! only those in view are filled (ADR 0007).

use iced::advanced::widget::Tree;
use iced::advanced::{layout, renderer, Layout, Widget};
use iced::widget::{container, Space};
use iced::{mouse, Background, Color, Element, Length, Rectangle, Size};

/// The line for a word: as wide as the room it is given and as high as the line is thick.
/// `None` when the strength chosen is none, so there is nothing to lay out.
pub(super) fn word_line<'a, Message: 'a>(colour: Color, line: core_domain::WordLine) -> Option<Element<'a, Message>> {
    let line = line.within();
    if line.strength == 0 {
        return None;
    }
    let colour = Color { a: colour.a * f32::from(line.strength) / 100.0, ..colour };
    let height = f32::from(line.width);
    Some(match line.style.marks(height) {
        None => container(Space::new(Length::Fill, Length::Fixed(height)))
            .style(move |_| container::Style { background: Some(Background::Color(colour)), ..Default::default() })
            .into(),
        Some((on, off)) => Element::new(Marks { colour, height, on, off }),
    })
}

struct Marks {
    colour: Color,
    height: f32,
    on: f32,
    off: f32,
}

/// Where the marks of a line from `from` to `to` are, as (left, right): `on` long, `off` apart,
/// in step with a mark at 0 (the window's left), cut to the line's ends, and only those that reach into `seen`.
fn marks(from: f32, to: f32, seen: (f32, f32), on: f32, off: f32) -> impl Iterator<Item = (f32, f32)> {
    let period = on + off;
    let (first, last) = (from.max(seen.0), to.min(seen.1));
    let start = if period > 0.0 { (first / period).floor() * period } else { last };
    // Counted, not added up: many small steps would drift.
    (0u32..)
        .map(move |step| start + step as f32 * period)
        .take_while(move |left| *left < last)
        .map(move |left| (left.max(from), (left + on).min(to)))
        .filter(move |(left, right)| right > left && *right > first)
}

impl<Message, Theme, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer> for Marks {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height))
    }

    fn layout(&self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fixed(self.height))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let seen = (viewport.x, viewport.x + viewport.width);
        for (left, right) in marks(bounds.x, bounds.x + bounds.width, seen, self.on, self.off) {
            let mark = Rectangle { x: left, y: bounds.y, width: right - left, height: bounds.height };
            renderer.fill_quad(renderer::Quad { bounds: mark, ..Default::default() }, self.colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(from: f32, to: f32, seen: (f32, f32), on: f32, off: f32) -> Vec<(f32, f32)> {
        marks(from, to, seen, on, off).collect()
    }

    #[test]
    fn marks_keep_step_across_words_and_are_cut_to_the_word() {
        // Dashes of 6 with 4 between: a word from 13 to 38 has the end of one, one whole, and the start of a third.
        assert_eq!(all(13.0, 38.0, (0.0, 1000.0), 6.0, 4.0), [(13.0, 16.0), (20.0, 26.0), (30.0, 36.0)]);
        // The word after it carries the rhythm on: no mark starts anew at its left.
        assert_eq!(all(38.0, 52.0, (0.0, 1000.0), 6.0, 4.0), [(40.0, 46.0), (50.0, 52.0)]);
    }

    #[test]
    fn only_the_marks_in_view_are_made() {
        let long = all(0.0, 100_000.0, (500.0, 530.0), 2.0, 4.0);
        assert_eq!(long, [(498.0, 500.0), (504.0, 506.0), (510.0, 512.0), (516.0, 518.0), (522.0, 524.0), (528.0, 530.0)][1..]);
        assert!(all(0.0, 100.0, (200.0, 300.0), 2.0, 4.0).is_empty(), "a line out of view has none");
        assert!(all(0.0, 100.0, (0.0, 100.0), 0.0, 0.0).is_empty(), "no width: nothing, and no endless loop");
    }

    #[test]
    fn a_line_of_no_strength_is_no_line_and_a_dashed_one_is_as_thick_as_chosen() {
        use core_domain::{WordLine, WordLineStyle};
        let colour = Color::from_rgb(1.0, 0.0, 0.0);
        assert!(word_line::<()>(colour, WordLine { strength: 0, ..Default::default() }).is_none());
        for style in WordLineStyle::ALL {
            let line = word_line::<()>(colour, WordLine { width: 3, style, strength: 40 }).expect("a line");
            // A whole line is a container, which says only that it fills the word's width.
            let height = if style == WordLineStyle::Solid { Length::Shrink } else { Length::Fixed(3.0) };
            assert_eq!(line.as_widget().size(), Size::new(Length::Fill, height), "{style:?}");
        }
    }
}

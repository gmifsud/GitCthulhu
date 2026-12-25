//! Moving the floating dock by its grip.
//! The dock is as wide as what is on it, which only the layout knows, so its card is measured
//! when it is taken hold of.

use core_domain::DockSpot;
use iced::advanced::widget::operation::{Operation, Outcome};
use iced::advanced::widget::Id;
use iced::{Point, Rectangle, Size, Vector};
use std::time::{Duration, Instant};

/// The dock's card, for [`MeasureDock`].
pub(crate) const CARD_ID: &str = "dock-card";
/// The least room between the dock and the window's edges.
pub(crate) const MARGIN: f32 = 8.0;

/// The dock's place, and the drag that is changing it.
#[derive(Debug, Default)]
pub(crate) struct DockDrag {
    pub(crate) place: Option<DockSpot>,
    /// Where the grip was pressed, until the button is let go.
    pressed: Option<Point>,
    held: Option<Held>,
    /// The last press on the grip that did not become a drag, to tell a double-click.
    last_press: Option<Instant>,
}

/// The card while it is held: where on it the pointer is, and how large it is.
#[derive(Debug, Clone, Copy)]
struct Held {
    grabbed: Vector,
    size: Size,
}

impl DockDrag {
    pub(crate) fn at(place: Option<DockSpot>) -> Self {
        Self { place, ..Self::default() }
    }

    pub(crate) fn is_held(&self) -> bool {
        self.held.is_some()
    }

    /// The grip was pressed. A second press within `double` puts the dock back in its standard
    /// place instead of taking hold of it, and gives true.
    pub(crate) fn press(&mut self, at: Point, now: Instant, double: Duration) -> bool {
        if self.last_press.is_some_and(|last| now.duration_since(last) <= double) {
            *self = Self::default();
            return true;
        }
        self.pressed = Some(at);
        self.last_press = Some(now);
        false
    }

    /// The card was measured. Nothing is held when the button was let go before that.
    pub(crate) fn take_hold(&mut self, card: Rectangle) {
        self.held = self.pressed.map(|at| Held { grabbed: at - card.position(), size: card.size() });
    }

    pub(crate) fn move_to(&mut self, at: Point, window: Size) {
        if let Some(held) = self.held {
            self.place = Some(spot(at - held.grabbed, held.size, window));
            self.last_press = None;
        }
    }

    pub(crate) fn let_go(&mut self) {
        self.pressed = None;
        self.held = None;
    }
}

/// The share of the free room that puts a card of `size` with its corner nearest to `corner`.
fn spot(corner: Point, size: Size, window: Size) -> DockSpot {
    let share = |wanted: f32, taken: f32, whole: f32| {
        let room = whole - taken - 2.0 * MARGIN;
        if room <= 0.0 {
            return DockSpot::WHOLE / 2;
        }
        (((wanted - MARGIN) / room).clamp(0.0, 1.0) * f32::from(DockSpot::WHOLE)).round() as u16
    };
    DockSpot { across: share(corner.x, size.width, window.width), down: share(corner.y, size.height, window.height) }
}

/// Reads where the dock's card is drawn.
#[derive(Default)]
pub(crate) struct MeasureDock(Option<Rectangle>);

impl Operation<Rectangle> for MeasureDock {
    fn container(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        children: &mut dyn FnMut(&mut dyn Operation<Rectangle>),
    ) {
        if id == Some(&Id::new(CARD_ID)) {
            self.0 = Some(bounds);
        } else {
            children(self);
        }
    }

    fn finish(&self) -> Outcome<Rectangle> {
        self.0.map_or(Outcome::None, Outcome::Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size::new(1_016.0, 616.0);
    const CARD: Size = Size::new(500.0, 100.0);

    #[test]
    fn a_spot_is_a_share_of_the_room_the_card_leaves() {
        assert_eq!(spot(Point::new(8.0, 8.0), CARD, WINDOW), DockSpot { across: 0, down: 0 });
        assert_eq!(spot(Point::new(258.0, 258.0), CARD, WINDOW), DockSpot { across: 5_000, down: 5_000 });
        assert_eq!(spot(Point::new(508.0, 508.0), CARD, WINDOW), DockSpot { across: 10_000, down: 10_000 });
    }

    #[test]
    fn a_pull_past_an_edge_stops_at_it() {
        assert_eq!(spot(Point::new(-900.0, 9_000.0), CARD, WINDOW), DockSpot { across: 0, down: 10_000 });
    }

    #[test]
    fn a_window_too_small_for_the_card_puts_it_in_the_middle() {
        assert_eq!(spot(Point::new(40.0, 8.0), CARD, Size::new(400.0, 616.0)), DockSpot { across: 5_000, down: 0 });
    }

    #[test]
    fn a_press_let_go_before_the_card_was_measured_holds_nothing() {
        let mut dock = DockDrag::default();
        dock.press(Point::new(20.0, 20.0), Instant::now(), Duration::ZERO);
        dock.let_go();
        dock.take_hold(Rectangle::new(Point::ORIGIN, CARD));
        assert!(!dock.is_held());
    }

    #[test]
    fn a_double_click_on_the_grip_puts_the_dock_back_but_a_press_after_a_drag_does_not() {
        let (start, double) = (Instant::now(), Duration::from_millis(400));
        let soon = |ms| start + Duration::from_millis(ms);
        let place = Some(DockSpot { across: 1, down: 2 });
        let mut dock = DockDrag::at(place);
        assert!(!dock.press(Point::ORIGIN, start, double));
        dock.let_go();
        assert!(dock.press(Point::ORIGIN, soon(200), double));
        assert_eq!(dock.place, None);

        let mut dragged = DockDrag::at(place);
        dragged.press(Point::ORIGIN, start, double);
        dragged.take_hold(Rectangle::new(Point::ORIGIN, CARD));
        dragged.move_to(Point::new(258.0, 258.0), WINDOW);
        dragged.let_go();
        assert!(!dragged.press(Point::ORIGIN, soon(200), double));
        assert_eq!(dragged.place, Some(DockSpot { across: 5_000, down: 5_000 }));
    }
}

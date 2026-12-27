//! Selecting text with the mouse in a piece of drawn text: which characters a press, a drag or
//! a double click covers, and what is copied.
//!
//! Plain data, with no widget and no font: places are byte offsets into the text, always on a
//! character's edge. The widget ([`crate::view`]'s `selectable`) asks the laid-out paragraph
//! which offset is under the pointer and hands it here. The Diff pane has its own, older model
//! ([`crate::diff_select`]), which works in lines and columns of a fixed-width font.

use iced::Point;
use std::ops::Range;

/// How far the pointer moves with the button down before a press is a selection and no longer
/// a click, in pixels. The same on both sides: the text widget starts selecting here, and a
/// click on what holds the text is given up here.
pub(crate) const DRAG_START: f32 = 4.0;

/// The pointer has moved far enough from where it was pressed to be dragging.
pub(crate) fn is_drag(from: Point, to: Point) -> bool {
    from.distance(to) > DRAG_START
}

/// A selection: where it began and where the pointer is. Either may come first in the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Span {
    pub anchor: usize,
    pub caret: usize,
}

impl Span {
    fn at(offset: usize) -> Self {
        Self { anchor: offset, caret: offset }
    }

    /// The bytes covered, first to last.
    pub(crate) fn range(self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub(crate) fn is_empty(self) -> bool {
        self.anchor == self.caret
    }
}

/// What a press takes: a place, the word there (a double click) or everything (a triple click).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grain {
    Char,
    Word,
    All,
}

/// `offset` moved back to the nearest character's edge, and never past the end.
fn on_edge(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// The text a selection covers, exactly as stored: nothing trimmed, line breaks kept.
pub(crate) fn selected(text: &str, span: Span) -> &str {
    let range = span.range();
    &text[on_edge(text, range.start)..on_edge(text, range.end)]
}

/// The word at `offset`: everything up to the white space on either side, so a hash, a path or
/// an e-mail address is one word. On white space between words it is the word before; where
/// there is none, the run of white space itself.
pub(crate) fn word_at(text: &str, offset: usize) -> Span {
    let offset = on_edge(text, offset);
    let space_after = text[offset..].chars().next().is_none_or(char::is_whitespace);
    let space_before = text[..offset].chars().next_back().is_none_or(char::is_whitespace);
    // Which kind of run the place is in: a word when a word touches it on either side.
    let in_space = space_after && space_before;
    let stops = |c: char| c.is_whitespace() != in_space;
    let start = text[..offset].char_indices().rev().find(|&(_, c)| stops(c)).map_or(0, |(at, c)| at + c.len_utf8());
    let end = text[offset..].char_indices().find(|&(_, c)| stops(c)).map_or(text.len(), |(at, _)| offset + at);
    Span { anchor: start, caret: end }
}

/// All of the text.
pub(crate) fn all(text: &str) -> Span {
    Span { anchor: 0, caret: text.len() }
}

/// Where each line of `text` begins, given each line's length in bytes without its line end,
/// as the paragraph that laid the text out reports them. A line end is `\r\n` or any single
/// character, whichever the text has there.
pub(crate) fn line_starts(text: &str, lengths: impl IntoIterator<Item = usize>) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut at = 0;
    for length in lengths {
        starts.push(at.min(text.len()));
        at = on_edge(text, at + length);
        let rest = &text[at..];
        at += if rest.starts_with("\r\n") { 2 } else { rest.chars().next().map_or(0, char::len_utf8) };
    }
    starts
}

/// The line `offset` is on and how far into it, the way the paragraph counts.
pub(crate) fn place(starts: &[usize], offset: usize) -> (usize, usize) {
    let line = starts.partition_point(|&start| start <= offset).saturating_sub(1);
    (line, offset - starts.get(line).copied().unwrap_or(0))
}

/// The offset of a place the paragraph names by line and index.
pub(crate) fn offset_of(starts: &[usize], line: usize, index: usize) -> usize {
    starts.get(line).copied().unwrap_or(0) + index
}

/// A press that has not been let go yet.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Press {
    at: Point,
    /// What the press itself took: a place, a word or everything.
    origin: Span,
    grain: Grain,
    dragging: bool,
}

/// What one piece of text holds between events: its selection and a press in progress.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Held {
    span: Option<Span>,
    press: Option<Press>,
}

impl Held {
    /// The selection to draw, if it covers anything.
    pub(crate) fn span(&self) -> Option<Span> {
        self.span.filter(|span| !span.is_empty())
    }

    /// The button went down on the text, at `at`, over the character at `offset`.
    /// A plain press selects nothing yet: it may be a click on whatever holds the text.
    pub(crate) fn press(&mut self, text: &str, at: Point, offset: usize, grain: Grain) {
        let origin = match grain {
            Grain::Char => Span::at(on_edge(text, offset)),
            Grain::Word => word_at(text, offset),
            Grain::All => all(text),
        };
        self.span = (grain != Grain::Char).then_some(origin);
        self.press = Some(Press { at, origin, grain, dragging: grain != Grain::Char });
    }

    /// The pointer moved to `at` with the button down. `offset` is asked for only once the
    /// press has become a drag. True when the selection changed.
    pub(crate) fn drag(&mut self, text: &str, at: Point, offset: impl FnOnce() -> usize) -> bool {
        let Some(press) = &mut self.press else {
            return false;
        };
        if !press.dragging && !is_drag(press.at, at) {
            return false;
        }
        press.dragging = true;
        let to = on_edge(text, offset());
        let reach = match press.grain {
            Grain::Char => Span::at(to),
            Grain::Word => word_at(text, to),
            Grain::All => all(text),
        };
        // From the far end of what the press took to the far end of what the pointer is on.
        let (origin, reach) = (press.origin.range(), reach.range());
        let span = if reach.start < origin.start {
            Span { anchor: origin.end, caret: reach.start }
        } else {
            Span { anchor: origin.start, caret: reach.end.max(origin.end) }
        };
        let changed = self.span != Some(span);
        self.span = Some(span);
        changed
    }

    /// The button came up.
    pub(crate) fn release(&mut self) {
        self.press = None;
    }

    /// A press somewhere else, Escape, or other text in this place: nothing is selected.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// What Ctrl+C copies: the selected text, or nothing when none is.
    pub(crate) fn copied<'a>(&self, text: &'a str) -> Option<&'a str> {
        self.span().map(|span| selected(text, span)).filter(|text| !text.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "ef945aa fix(plt): Use EncryptionHelper";
    const HERE: Point = Point::new(10.0, 10.0);

    fn far(by: f32) -> Point {
        Point::new(HERE.x + by, HERE.y)
    }

    #[test]
    fn a_press_alone_selects_nothing() {
        let mut held = Held::default();
        held.press(LINE, HERE, 3, Grain::Char);
        held.release();
        assert_eq!(held.span(), None);
        assert_eq!(held.copied(LINE), None);
    }

    #[test]
    fn a_small_move_is_still_a_click() {
        let mut held = Held::default();
        held.press(LINE, HERE, 0, Grain::Char);
        assert!(!held.drag(LINE, far(DRAG_START), || panic!("not asked before it is a drag")));
        assert_eq!(held.span(), None);
    }

    #[test]
    fn a_drag_selects_from_the_press_to_the_pointer() {
        let mut held = Held::default();
        held.press(LINE, HERE, 0, Grain::Char);
        assert!(held.drag(LINE, far(30.0), || 7));
        assert_eq!(held.copied(LINE), Some("ef945aa"));
        // Back again is as good as forward, and the same place twice changes nothing.
        assert!(held.drag(LINE, far(60.0), || 17));
        assert!(!held.drag(LINE, far(61.0), || 17));
        assert_eq!(held.copied(LINE), Some("ef945aa fix(plt):"));
    }

    #[test]
    fn a_drag_towards_the_start_selects_backwards() {
        let mut held = Held::default();
        held.press(LINE, HERE, 7, Grain::Char);
        held.drag(LINE, far(-30.0), || 2);
        assert_eq!(held.span(), Some(Span { anchor: 7, caret: 2 }));
        assert_eq!(held.copied(LINE), Some("945aa"));
    }

    #[test]
    fn the_selection_stays_after_the_button_comes_up_and_a_move_then_does_nothing() {
        let mut held = Held::default();
        held.press(LINE, HERE, 0, Grain::Char);
        held.drag(LINE, far(30.0), || 7);
        held.release();
        assert!(!held.drag(LINE, far(90.0), || 20));
        assert_eq!(held.copied(LINE), Some("ef945aa"));
        held.clear();
        assert_eq!(held.copied(LINE), None);
    }

    #[test]
    fn a_new_press_drops_the_old_selection() {
        let mut held = Held::default();
        held.press(LINE, HERE, 0, Grain::Char);
        held.drag(LINE, far(30.0), || 7);
        held.release();
        held.press(LINE, HERE, 12, Grain::Char);
        assert_eq!(held.span(), None);
    }

    #[test]
    fn a_double_click_takes_the_word_up_to_white_space() {
        let mut held = Held::default();
        held.press(LINE, HERE, 10, Grain::Word);
        assert_eq!(held.copied(LINE), Some("fix(plt):"));
        let path = "QiSL.Fabric/BaseTemplate.0/aspnet-core/src/Lob.cs  +4";
        assert_eq!(selected(path, word_at(path, 20)), "QiSL.Fabric/BaseTemplate.0/aspnet-core/src/Lob.cs");
        let mail = "by kim.del@example.com today";
        assert_eq!(selected(mail, word_at(mail, 8)), "kim.del@example.com");
    }

    #[test]
    fn a_word_at_its_own_edges_and_on_white_space() {
        assert_eq!(selected(LINE, word_at(LINE, 0)), "ef945aa");
        // Just after a word is still that word.
        assert_eq!(selected(LINE, word_at(LINE, 7)), "ef945aa");
        assert_eq!(selected(LINE, word_at(LINE, LINE.len())), "EncryptionHelper");
        assert_eq!(selected("a   b", word_at("a   b", 2)), "   ");
        assert_eq!(selected("", word_at("", 0)), "");
        assert_eq!(selected("   ", word_at("   ", 1)), "   ");
    }

    #[test]
    fn a_double_click_drag_grows_by_whole_words_either_way() {
        let mut held = Held::default();
        held.press(LINE, HERE, 10, Grain::Word);
        held.drag(LINE, far(40.0), || 20);
        assert_eq!(held.copied(LINE), Some("fix(plt): Use"));
        held.drag(LINE, far(-40.0), || 3);
        assert_eq!(held.copied(LINE), Some("ef945aa fix(plt):"));
    }

    #[test]
    fn a_triple_click_takes_everything_line_breaks_included() {
        let text = "first line\r\n\r\nsecond, with a tab\tand trailing space \n";
        let mut held = Held::default();
        held.press(text, HERE, 3, Grain::All);
        assert_eq!(held.copied(text), Some(text));
        held.drag(text, far(50.0), || 1);
        assert_eq!(held.copied(text), Some(text));
    }

    #[test]
    fn offsets_never_cut_a_character() {
        let text = "caf\u{e9} \u{1f419} na\u{ef}ve";
        // 4 is inside the two bytes of the accented letter, 7 inside the octopus.
        assert_eq!(selected(text, Span { anchor: 4, caret: 7 }), "\u{e9} ");
        assert_eq!(selected(text, Span { anchor: 0, caret: 999 }), text);
        assert_eq!(selected(text, word_at(text, 7)), "\u{1f419}");
        let mut held = Held::default();
        held.press(text, HERE, 4, Grain::Char);
        held.drag(text, far(20.0), || 8);
        assert_eq!(held.copied(text), Some("\u{e9} "));
    }

    #[test]
    fn lines_start_after_whichever_line_end_the_text_has() {
        let text = "one\r\ntwo\n\nfour\rfive";
        let starts = line_starts(text, [3, 3, 0, 4, 4]);
        assert_eq!(starts, vec![0, 5, 9, 10, 15]);
        assert_eq!(place(&starts, 0), (0, 0));
        assert_eq!(place(&starts, 6), (1, 1));
        assert_eq!(place(&starts, 9), (2, 0));
        assert_eq!(place(&starts, text.len()), (4, 4));
        for offset in [0, 2, 5, 8, 9, 12, 19] {
            let (line, index) = place(&starts, offset);
            assert_eq!(offset_of(&starts, line, index), offset);
        }
        assert_eq!(line_starts("", [0]), vec![0]);
        assert_eq!(place(&[], 0), (0, 0));
    }

    #[test]
    fn a_drag_starts_past_four_pixels_in_any_direction() {
        assert!(!is_drag(HERE, HERE));
        assert!(!is_drag(HERE, Point::new(HERE.x + 4.0, HERE.y)));
        assert!(is_drag(HERE, Point::new(HERE.x, HERE.y - 4.1)));
        assert!(is_drag(HERE, Point::new(HERE.x + 3.0, HERE.y + 3.0)));
    }
}

//! The code themes one can choose: the colours of code in the Diff pane and of the whole Diff
//! window, whatever the window's own theme is.
//!
//! The colours are those of the Monaco editor's themes of the same names. Those have none for a
//! changed line, so the washes are mixed here from the theme's ground and one green, blue and grey.

use crate::theme::{hex_color, DesignTokens};
use crate::themes::{contrast, luminance, shade, READABLE};
use core_domain::CodeTheme;
use iced::Color;

/// Least contrast for what is read at a glance: line numbers, marks, code on a changed word.
const GLANCE: f32 = 3.0;
/// A ground brighter than this is a light one.
const LIGHT_GROUND: f32 = 0.18;
/// How much of the change's colour a changed line has, and at most a changed word.
const LINE_WASH: f32 = 0.22;
const WORD_WASH: f32 = 0.45;
/// A word's wash is weakened by this until the text reads on it, but stays stronger than its line's.
const WASH_STEP: f32 = 0.03;
const WORD_OVER_LINE: f32 = 0.1;
/// How far towards the text the gutter, a filler row and the dimmer inks are from the ground.
const GUTTER: f32 = 0.07;
const FILLER: f32 = 0.04;
const QUIET: f32 = 0.7;
const NUMBER: f32 = 0.45;
const NUMBER_CHANGED: f32 = 0.85;
/// The scroll thumb: how far from the ground towards the text, and from there under the pointer.
const SCROLLER: f32 = 0.45;
const SCROLLER_HOT: f32 = 0.6;
/// A fold row under the pointer: how far from the gutter towards the text.
const FOLD_HOVER: f32 = 0.12;
/// Added, changed, removed: on a light ground and on a dark one.
const CHANGE_INKS: [(u32, u32); 3] = [(0x2E9E4F, 0x5FB865), (0x3B78D8, 0x5A8DD6), (0xD64545, 0xE06C66)];

/// A theme as the editor has it, each colour `0xRRGGBB`.
pub(crate) struct EditorColours {
    ground: u32,
    text: u32,
    comment: u32,
    keyword: u32,
    string: u32,
    number: u32,
    call: u32,
    directive: u32,
    tag: u32,
    attribute: u32,
    pub(crate) selection: u32,
}

/// In the order of [`EditorColours`]' fields.
const fn editor(colours: [u32; 11]) -> EditorColours {
    let [ground, text, comment, keyword, string, number, call, directive, tag, attribute, selection] = colours;
    EditorColours { ground, text, comment, keyword, string, number, call, directive, tag, attribute, selection }
}

/// `theme`'s colours, none for `AsWindow`.
#[rustfmt::skip]
pub(crate) fn colours(theme: CodeTheme) -> Option<EditorColours> {
    Some(editor(match theme {
        CodeTheme::AsWindow => return None,
        CodeTheme::VsDark => [0x1E1E1E, 0xD4D4D4, 0x608B4E, 0x569CD6, 0xCE9178, 0xB5CEA8, 0xDCDCAA, 0xC586C0, 0x569CD6, 0x9CDCFE, 0x264F78],
        CodeTheme::VsLight => [0xFFFFFF, 0x000000, 0x008000, 0x0000FF, 0xA31515, 0x098658, 0x795E26, 0xAF00DB, 0x800000, 0xE50000, 0xADD6FF],
        CodeTheme::Monokai => [0x272822, 0xF8F8F2, 0x75715E, 0xF92672, 0xE6DB74, 0xAE81FF, 0xA6E22E, 0x66D9EF, 0xF92672, 0xA6E22E, 0x49483E],
        CodeTheme::Dracula => [0x282A36, 0xF8F8F2, 0x6272A4, 0xFF79C6, 0xF1FA8C, 0xBD93F9, 0x50FA7B, 0x8BE9FD, 0xFF79C6, 0x50FA7B, 0x44475A],
        CodeTheme::NightOwl => [0x011627, 0xD6DEEB, 0x637777, 0xC792EA, 0xADDB67, 0xF78C6C, 0x82AAFF, 0x7FDBCA, 0x7FDBCA, 0xADDB67, 0x1D3B53],
        CodeTheme::Nord => [0x2E3440, 0xD8DEE9, 0x616E88, 0x81A1C1, 0xA3BE8C, 0xB48EAD, 0x88C0D0, 0x8FBCBB, 0x81A1C1, 0x8FBCBB, 0x434C5E],
        CodeTheme::GithubDark => [0x24292E, 0xF6F8FA, 0x959DA5, 0xEA4A5A, 0x79B8FF, 0xC8E1FF, 0xB392F0, 0xFB8532, 0x7BCC72, 0xB392F0, 0x4C2889],
        CodeTheme::SolarizedLight => [0xFDF6E3, 0x586E75, 0x93A1A1, 0x859900, 0x2AA198, 0xD33682, 0x268BD2, 0xB58900, 0x268BD2, 0x93A1A1, 0xEEE8D5],
        CodeTheme::TomorrowNight => [0x1D1F21, 0xC5C8C6, 0x969896, 0xB294BB, 0xB5BD68, 0xDE935F, 0x81A2BE, 0xF0C674, 0xCC6666, 0xCC6666, 0x373B41],
        CodeTheme::OceanicNext => [0x1B2B34, 0xCDD3DE, 0x65737E, 0xC594C5, 0x99C794, 0xF99157, 0x6699CC, 0xFAC863, 0xEB606B, 0xBB80B3, 0x4F5B66],
        CodeTheme::SolarizedDark => [0x002B36, 0x839496, 0x586E75, 0x859900, 0x2AA198, 0xD33682, 0x268BD2, 0xB58900, 0x268BD2, 0x93A1A1, 0x073642],
        CodeTheme::GithubLight => [0xFFFFFF, 0x24292E, 0x6A737D, 0xD73A49, 0x032F62, 0x005CC5, 0x6F42C1, 0xE36209, 0x22863A, 0x6F42C1, 0xC8C8FA],
    }))
}

/// `part` of the way from `from` to `to`.
pub(crate) fn mix(from: Color, to: Color, part: f32) -> Color {
    let of = |from: f32, to: f32| from + (to - from) * part;
    Color { r: of(from.r, to.r), g: of(from.g, to.g), b: of(from.b, to.b), a: from.a }
}

impl DesignTokens {
    /// Whether the code is on a light ground, which the window need not be.
    pub(crate) fn code_is_light(&self) -> bool {
        luminance(self.diff_bg) > LIGHT_GROUND
    }

    /// A note among the code, and what stands out in it (the caret, a side's version): the window's
    /// own inks, unless a code theme is on and the ground is no longer the window's.
    pub(crate) fn code_note(&self) -> Color {
        if self.code_theme == CodeTheme::AsWindow {
            self.text_muted
        } else {
            self.diff_quiet
        }
    }

    pub(crate) fn code_strong(&self) -> Color {
        if self.code_theme == CodeTheme::AsWindow {
            self.text_primary
        } else {
            self.diff_text
        }
    }

    /// A fold row under the pointer: a step from the gutter towards the text, in no change's colour.
    pub(crate) fn fold_hover(&self) -> Color {
        mix(self.diff_gutter, self.diff_text, FOLD_HOVER)
    }

    /// The thumb of the code's scroll bar.
    pub(crate) fn code_scroller(&self, hot: bool) -> Color {
        let rest = shade(mix(self.diff_bg, self.diff_text, SCROLLER), &[self.diff_bg, self.diff_gutter], GLANCE);
        if hot {
            mix(rest, self.diff_text, SCROLLER_HOT)
        } else {
            rest
        }
    }

    /// Put `theme`'s colours on the code. `AsWindow` leaves it as the window's theme has it.
    pub(crate) fn wear(&mut self, theme: CodeTheme) {
        let Some(editor) = colours(theme) else { return };
        self.code_theme = theme;
        let ground = hex_color(editor.ground);
        self.diff_bg = ground;
        let [added, changed, removed] =
            CHANGE_INKS.map(|(light, dark)| hex_color(if self.code_is_light() { light } else { dark }));
        self.added_bg = mix(ground, added, LINE_WASH);
        self.modified_bg = mix(ground, changed, LINE_WASH);
        self.removed_line_bg = mix(ground, removed, LINE_WASH);
        let lines = [ground, self.added_bg, self.modified_bg, self.removed_line_bg];
        let text = shade(hex_color(editor.text), &lines, READABLE);
        // As strong as the text allows: the text is the theme's, the wash is ours.
        let word = |ink: Color| {
            let mut part = WORD_WASH;
            while part > LINE_WASH + WORD_OVER_LINE && contrast(text, mix(ground, ink, part)) < READABLE {
                part -= WASH_STEP;
            }
            mix(ground, ink, part)
        };
        self.added_word_bg = word(added);
        self.modified_word_bg = word(changed);
        self.removed_word_bg = word(removed);
        let words = [self.added_word_bg, self.modified_word_bg, self.removed_word_bg];
        // Where the weakest wash a word can have is still too strong for it, the text gives way.
        let text = shade(text, &words, READABLE);
        self.diff_text = text;

        self.diff_gutter = mix(ground, text, GUTTER);
        self.diff_filler = mix(ground, text, FILLER);
        let plain = [ground, self.diff_gutter];
        self.diff_quiet = shade(mix(ground, text, QUIET), &plain, READABLE);
        self.diff_number = shade(mix(ground, text, NUMBER), &plain, GLANCE);
        self.diff_number_changed =
            shade(mix(ground, text, NUMBER_CHANGED), &[self.diff_gutter, self.added_bg, self.modified_bg], GLANCE);
        let mark = |ink: Color| shade(ink, &[self.diff_gutter], GLANCE);
        self.added_mark = mark(added);
        self.modified_mark = mark(changed);
        self.removed_mark = mark(removed);

        let code = |hex: u32| shade(shade(hex_color(hex), &lines, READABLE), &words, GLANCE);
        self.code_keyword = code(editor.keyword);
        self.code_text = code(editor.string);
        self.code_comment = code(editor.comment);
        self.code_number = code(editor.number);
        self.code_directive = code(editor.directive);
        self.code_call = code(editor.call);
        self.code_field = code(editor.attribute);
        self.code_tag = code(editor.tag);
        self.code_attribute = code(editor.attribute);
    }
}

#[cfg(test)]
mod tests {
    use crate::theme::{hex_color, DesignTokens};
    use crate::themes::contrast;
    use core_domain::{CodeTheme, LookChoices, ThemeChoice};
    use iced::Color;

    fn tokens(theme: ThemeChoice, code_theme: CodeTheme) -> DesignTokens {
        DesignTokens::for_look(&LookChoices { theme, code_theme, ..Default::default() }, false)
    }

    #[test]
    fn a_code_theme_colours_the_code_and_leaves_the_window() {
        let plain = tokens(ThemeChoice::Light, CodeTheme::AsWindow);
        let worn = tokens(ThemeChoice::Light, CodeTheme::Dracula);
        assert_eq!(worn.diff_bg, hex_color(0x282A36));
        assert_eq!(worn.diff_text, hex_color(0xF8F8F2));
        assert_eq!(worn.code_theme, CodeTheme::Dracula);
        assert_eq!((worn.bg_app, worn.text_primary), (plain.bg_app, plain.text_primary));
        assert_ne!(worn.added_bg, plain.added_bg);
        assert_eq!(tokens(ThemeChoice::Slate, CodeTheme::VsLight).diff_bg, Color::WHITE);
    }

    #[test]
    fn everything_reads_in_every_code_theme() {
        let mut faint = Vec::new();
        for theme in &CodeTheme::ALL[1..] {
            let t = tokens(ThemeChoice::Dark, *theme);
            let code = [t.diff_bg, t.added_bg, t.modified_bg, t.removed_line_bg];
            let words = [t.added_word_bg, t.modified_word_bg, t.removed_word_bg];
            let mut check = |what: &str, ink: Color, grounds: &[Color], least: f32| {
                let low = grounds.iter().map(|ground| contrast(ink, *ground)).fold(f32::MAX, f32::min);
                if low < least {
                    faint.push(format!("{theme:?} {what} {low:.2}, wanted {least}"));
                }
            };
            check("text", t.diff_text, &code, 4.5);
            check("text on a word", t.diff_text, &words, 4.5);
            check("fold", t.diff_quiet, &[t.diff_bg, t.diff_gutter], 4.5);
            check("line number", t.diff_number, &[t.diff_bg, t.diff_gutter], 3.0);
            check("changed line number", t.diff_number_changed, &[t.diff_gutter, t.added_bg, t.modified_bg], 3.0);
            for (what, ink) in [
                ("keyword", t.code_keyword),
                ("string", t.code_text),
                ("comment", t.code_comment),
                ("number", t.code_number),
                ("directive", t.code_directive),
                ("call", t.code_call),
                ("field", t.code_field),
                ("tag", t.code_tag),
                ("attribute", t.code_attribute),
            ] {
                check(what, ink, &code, 4.5);
                check(what, ink, &words, 3.0);
            }
            for (what, mark) in [("added", t.added_mark), ("changed", t.modified_mark), ("removed", t.removed_mark)] {
                check(what, mark, &[t.diff_gutter], 3.0);
            }
        }
        assert!(faint.is_empty(), "{}", faint.join("\n"));
    }

    #[test]
    fn the_scroll_thumb_stands_out_from_what_is_behind_it() {
        for window in [ThemeChoice::Dark, ThemeChoice::Slate, ThemeChoice::Smoke, ThemeChoice::Light, ThemeChoice::WarmLight] {
            for theme in CodeTheme::ALL {
                let t = tokens(window, theme);
                for ground in [t.diff_bg, t.diff_gutter] {
                    let rest = contrast(t.code_scroller(false), ground);
                    assert!(rest >= 3.0, "{window:?} {theme:?}: {rest:.2}");
                    assert!(contrast(t.code_scroller(true), ground) > rest, "{window:?} {theme:?}: brighter under the pointer");
                }
            }
        }
    }

    #[test]
    fn dark_has_the_code_on_the_lightest_ground_and_the_greys_have_it_on_the_darkest() {
        use crate::themes::luminance;
        let dark = tokens(ThemeChoice::Dark, CodeTheme::AsWindow);
        for around in [dark.diff_gutter, dark.diff_filler] {
            assert!(luminance(around) < luminance(dark.diff_bg));
        }
        assert!(contrast(dark.diff_number, dark.diff_gutter) >= 2.0, "line numbers are no fainter than they were");
        for grey in [ThemeChoice::Slate, ThemeChoice::Smoke] {
            let grey = tokens(grey, CodeTheme::AsWindow);
            assert!(luminance(grey.diff_gutter) > luminance(grey.diff_bg));
        }
    }

    #[test]
    fn washes_tell_the_three_kinds_of_change_apart() {
        for theme in &CodeTheme::ALL[1..] {
            let t = tokens(ThemeChoice::Dark, *theme);
            let washes = [t.diff_bg, t.added_bg, t.modified_bg, t.removed_line_bg];
            for (at, one) in washes.iter().enumerate() {
                for other in &washes[at + 1..] {
                    assert_ne!(one, other, "{theme:?}");
                }
            }
            assert!(t.added_bg.g > t.added_bg.r && t.added_bg.g > t.added_bg.b, "{theme:?}: added is green");
            assert!(t.modified_bg.b > t.modified_bg.r, "{theme:?}: changed is blue");
            // Measured from the ground: on Night Owl's deep blue even a red wash has more blue in it.
            let (wash, ground) = (t.removed_line_bg, t.diff_bg);
            let towards = |of: fn(Color) -> f32| of(wash) - of(ground);
            assert!(
                towards(|c| c.r) > towards(|c| c.g) && towards(|c| c.r) > towards(|c| c.b),
                "{theme:?}: removed is red"
            );
        }
    }

    #[test]
    fn the_diff_window_wears_it_whatever_the_windows_theme() {
        assert!(tokens(ThemeChoice::Dark, CodeTheme::AsWindow).window_colours().is_empty());
        let names: Vec<String> = tokens(ThemeChoice::Light, CodeTheme::AsWindow).window_colours().into_keys().collect();
        for window in [ThemeChoice::Dark, ThemeChoice::Light] {
            let sent = tokens(window, CodeTheme::Monokai).window_colours();
            assert_eq!(sent.keys().cloned().collect::<Vec<_>>(), names, "every colour, so none is left from another theme");
            assert_eq!(sent["editor_background"], "#272822");
            assert_eq!(sent["selection"], "#49483e");
            let ground = |name: &str| hex_color(u32::from_str_radix(&sent[name][1..], 16).expect("a colour"));
            assert!(contrast(ground("text"), ground("file_list")) >= 4.5, "the file list is the theme's too");
            assert!(contrast(ground("text"), ground("hover")) >= 4.5);
        }
    }
}

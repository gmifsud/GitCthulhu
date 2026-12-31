//! The themes one can choose, and how a colour is kept readable on them.
//!
//! [`DesignTokens::deep_focus`] is Dark. Each other theme is that one with its colours replaced,
//! so what is no colour (corners, gaps) is the same in all of them.

use crate::commit_graph::LANE_COLOURS;
use crate::theme::{hex_color, DesignTokens};
use crate::worktree_ink::WORKTREE_COLOURS;
use core_domain::{AccentChoice, LookChoices, ThemeChoice};
use iced::Color;
use std::collections::BTreeMap;
use terminal_widget::ColorPalette;

/// Least contrast for text (WCAG AA).
pub(crate) const READABLE: f32 = 4.5;
/// Least contrast for what is no text: a line number, a mark, an ink on a changed word.
const MARK: f32 = 3.0;
/// How finely [`readable`] looks for the nearest shade that reads.
const SHADES: u16 = 50;
/// How much darker than the app the terminal is, on a theme that is not light.
const CONSOLE_SHADE: f32 = 0.72;
/// Shadows are fainter on a light theme, where black shows more.
const LIGHT_SHADOW: f32 = 0.2;

/// With a code theme, how far towards its text the Diff window's current row, a button under the
/// pointer and its lines are from its ground.
const CURRENT_ROW: f32 = 0.06;
const HOVER: f32 = 0.12;
const OUTLINE: f32 = 0.22;

/// How far Smoke's panels are above Dark's, in the 255 steps of a channel.
const SMOKE_LIFT: u8 = 37;

/// The Diff window's fills that are no colour of the pane's: on a light window, on a grey one, and
/// the window's own in Dark (`DiffPalette.cs`). A dark grey has a step between the last two.
const SELECTION: [u32; 3] = [0xCCE4FF, 0x2F5490, 0x214283];
const FIND_MATCH: [u32; 3] = [0xC5E8B0, 0x4A6B3A, 0x32593D];
const FIND_CURRENT: [u32; 3] = [0xFFD666, 0x70591C, 0x5E4A16];
const WINDOW_ACCENT: [u32; 3] = [0x2B5FB8, 0x3D6AB5, 0x214283];
const WINDOW_ACCENT_HOVER: [u32; 3] = [0x24519E, 0x446FB6, 0x2A53A3];
const WINDOW_ACCENT_PRESSED: [u32; 3] = [0x1D4384, 0x315895, 0x1A356B];

/// How far above Dark's a dark grey's panels are, in the 255 steps of a channel. None for a theme
/// that is not one of them.
fn lift_of(theme: ThemeChoice) -> Option<u8> {
    match theme {
        ThemeChoice::Onyx => Some(7),
        ThemeChoice::Charcoal => Some(13),
        ThemeChoice::Graphite => Some(20),
        ThemeChoice::Iron => Some(28),
        _ => None,
    }
}

/// The accents, for the dark and grey themes and for the light ones.
const BLUE: (u32, u32) = (0x4C9AFF, 0x2A74D8);
const VIOLET: (u32, u32) = (0xA78BFA, 0x8A5CD6);
const GREEN: (u32, u32) = (0x4ADE80, 0x1E8449);

pub(crate) fn luminance(colour: Color) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.03928 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(colour.r) + 0.7152 * linear(colour.g) + 0.0722 * linear(colour.b)
}

/// WCAG contrast ratio of two opaque colours, from 1 to 21.
pub(crate) fn contrast(one: Color, other: Color) -> f32 {
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// `ink`, or the nearest shade of it that reads on `ground`: darker on a light ground, lighter
/// on a dark one, never another hue.
pub(crate) fn readable(ink: Color, ground: Color) -> Color {
    shade(ink, &[ground], READABLE)
}

/// As [`readable`], for an ink that is on several grounds of one kind (all light or all dark) and
/// must have `least` contrast on each.
pub(crate) fn shade(ink: Color, grounds: &[Color], least: f32) -> Color {
    let end = grounds.first().map_or(ink, |ground| on_fill(*ground));
    (0..=SHADES)
        .map(|step| crate::code_themes::mix(ink, end, f32::from(step) / f32::from(SHADES)))
        .find(|shade| grounds.iter().all(|ground| contrast(*shade, *ground) >= least))
        .unwrap_or(end)
}

/// Black or white, whichever reads better on `fill`. One of them always reads.
pub(crate) fn on_fill(fill: Color) -> Color {
    if contrast(Color::BLACK, fill) >= contrast(Color::WHITE, fill) {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

/// The theme `look` means now: `System` is one of the others.
pub(crate) fn shown(look: &LookChoices, system_light: bool) -> ThemeChoice {
    match look.theme {
        ThemeChoice::System if system_light => ThemeChoice::Light,
        ThemeChoice::System => ThemeChoice::Dark,
        theme => theme,
    }
}

impl DesignTokens {
    /// The colours of the theme and accent chosen. An own accent that is no colour is orange.
    pub(crate) fn for_look(look: &LookChoices, system_light: bool) -> Self {
        let mut tokens = match shown(look, system_light) {
            ThemeChoice::Dark | ThemeChoice::System => Self::deep_focus(),
            step @ (ThemeChoice::Onyx | ThemeChoice::Charcoal | ThemeChoice::Graphite | ThemeChoice::Iron) => Self::dark_grey(step),
            grey @ (ThemeChoice::Slate | ThemeChoice::Smoke) => Self::grey(grey),
            light @ (ThemeChoice::Light | ThemeChoice::WarmLight) => Self::light(light),
        };
        let of_theme = |(dark, light): (u32, u32)| hex_color(if tokens.is_light() { light } else { dark });
        let accent = match look.accent {
            AccentChoice::Orange => tokens.accent_primary,
            AccentChoice::Blue => of_theme(BLUE),
            AccentChoice::Violet => of_theme(VIOLET),
            AccentChoice::Green => of_theme(GREEN),
            AccentChoice::Own => look.own_accent_rgb().map_or(tokens.accent_primary, hex_color),
        };
        // The raised ground is the nearest to the ink in every theme: what reads there reads
        // on the others.
        let ground = tokens.bg_raised;
        tokens.accent_primary = readable(accent, ground);
        tokens.on_accent = on_fill(tokens.accent_primary);
        tokens.worktrees = WORKTREE_COLOURS.map(|hex| readable(hex_color(hex), ground));
        tokens.lanes = LANE_COLOURS.map(|hex| readable(hex_color(hex), ground));
        tokens.wear(look.code_theme(tokens.is_light()));
        tokens.tint(look);
        tokens.flows(look);
        tokens
    }

    /// The colours of what waits to come in and to go out, from `look`: the colour typed for
    /// each, shaded until it reads on the panels, or the theme's blue or violet; and how much
    /// of it is behind such a commit in the graph.
    pub(crate) fn flows(&mut self, look: &LookChoices) {
        let ground = self.bg_raised;
        if let Some(typed) = look.incoming_rgb() {
            self.incoming = readable(hex_color(typed), ground);
        }
        if let Some(typed) = look.outgoing_rgb() {
            self.outgoing = readable(hex_color(typed), ground);
        }
        self.incoming_wash = f32::from(look.incoming_strength.min(100)) / 100.0;
        self.outgoing_wash = f32::from(look.outgoing_strength.min(100)) / 100.0;
    }

    /// `ground` with the colour of `flow` over it, as much as Settings says: what is behind an
    /// incoming or outgoing commit. A ground that is clear is taken as `under`, the panel the
    /// row lies on, so the result is one whole colour that text can be checked against.
    pub(crate) fn washed(&self, ground: Color, under: Color, flow: Option<crate::tracking::Flow>) -> Color {
        let (ink, part) = match flow {
            Some(crate::tracking::Flow::Incoming) => (self.incoming, self.incoming_wash),
            Some(crate::tracking::Flow::Outgoing) => (self.outgoing, self.outgoing_wash),
            None => return ground,
        };
        if part <= 0.0 {
            return ground;
        }
        crate::code_themes::mix(if ground.a == 0.0 { under } else { ground }, ink, part)
    }

    pub(crate) fn is_light(&self) -> bool {
        matches!(self.theme, ThemeChoice::Light | ThemeChoice::WarmLight)
    }

    /// Behind the terminal and the Activity log.
    pub(crate) fn console(&self) -> Color {
        if self.is_light() {
            return self.bg_sidebar;
        }
        let shade = |channel: f32| channel * CONSOLE_SHADE;
        Color { r: shade(self.bg_app.r), g: shade(self.bg_app.g), b: shade(self.bg_app.b), a: self.bg_app.a }
    }

    /// The terminal's colours. A program picks from sixteen that were made for a dark ground, so
    /// on a light one each is darkened until it reads.
    pub(crate) fn terminal_palette(&self) -> ColorPalette {
        let console = self.console();
        let mut palette = ColorPalette { background: css_hex(console), ..Default::default() };
        if self.theme != ThemeChoice::Dark {
            palette.readable = Some(readable);
        }
        if !self.is_light() {
            return palette;
        }
        palette.foreground = css_hex(self.text_primary);
        palette.dim_foreground = css_hex(self.text_muted);
        for colour in [
            &mut palette.black,
            &mut palette.red,
            &mut palette.green,
            &mut palette.yellow,
            &mut palette.blue,
            &mut palette.magenta,
            &mut palette.cyan,
            &mut palette.white,
            &mut palette.bright_black,
            &mut palette.bright_red,
            &mut palette.bright_green,
            &mut palette.bright_yellow,
            &mut palette.bright_blue,
            &mut palette.bright_magenta,
            &mut palette.bright_cyan,
            &mut palette.bright_white,
            &mut palette.dim_black,
            &mut palette.dim_red,
            &mut palette.dim_green,
            &mut palette.dim_yellow,
            &mut palette.dim_blue,
            &mut palette.dim_magenta,
            &mut palette.dim_cyan,
            &mut palette.dim_white,
        ] {
            if let Ok(hex) = u32::from_str_radix(colour.trim_start_matches('#'), 16) {
                *colour = css_hex(readable(hex_color(hex), console));
            }
        }
        palette
    }

    /// The Diff window's colours by its names for them (`DiffPalette.cs`), none for Dark, which is
    /// what it has itself. Most are those of the Diff pane; the rest are for what the pane has not.
    pub(crate) fn window_colours(&self) -> BTreeMap<String, String> {
        let code = crate::code_themes::colours(self.code_theme);
        if self.theme == ThemeChoice::Dark && code.is_none() && !self.change.chosen {
            return BTreeMap::new();
        }
        let light = if code.is_some() { self.code_is_light() } else { self.is_light() };
        let of = |fill: [u32; 3]| self.window_fill(fill, light);
        let dark_grey = lift_of(self.theme).is_some();
        // With a code theme the whole window is that theme's, so what the pane has no colour for is
        // mixed from its ground and text, not taken from GitCthulhu's window.
        let lift = |part: f32| crate::code_themes::mix(self.diff_bg, self.diff_text, part);
        let (current_row, outline, hover, selection, accent_text) = match code {
            Some(editor) => (
                lift(CURRENT_ROW),
                lift(OUTLINE),
                lift(HOVER),
                hex_color(editor.selection),
                readable(self.modified_mark, self.diff_gutter),
            ),
            // A dark grey's code is lighter than its panels, as Dark's is, so none of them is a
            // row that is lit.
            None if dark_grey => (lift(CURRENT_ROW), lift(OUTLINE), lift(HOVER), of(SELECTION), self.vcs_modified),
            None => (self.bg_chrome, self.chip_border, self.bg_raised, of(SELECTION), self.vcs_modified),
        };
        [
            ("editor_background", self.diff_bg),
            ("gutter", self.diff_gutter),
            ("text", self.diff_text),
            ("dim_text", self.diff_quiet),
            ("line_number", self.diff_number),
            ("changed_line_number", self.diff_number_changed),
            ("added_line", self.added_bg),
            ("changed_line", self.modified_bg),
            ("removed_line", self.removed_line_bg),
            // Behind a line of a diff, as chosen under Settings: the three above are the merge window's.
            ("diff_added_line", self.change_line(false)),
            ("diff_removed_line", self.change_line(true)),
            ("added_word", self.added_word_bg),
            ("changed_word", self.modified_word_bg),
            ("removed_word", self.removed_word_bg),
            // The letters in its file list too, not only the bars.
            ("added_mark", readable(self.added_mark, self.diff_gutter)),
            ("changed_mark", readable(self.modified_mark, self.diff_gutter)),
            ("removed_mark", readable(self.removed_mark, self.diff_gutter)),
            ("file_list", self.diff_gutter),
            ("filler", self.diff_filler),
            ("fold_row", self.diff_gutter),
            ("current_row", current_row),
            ("current_row_outline", outline),
            ("selection", selection),
            ("find_match", of(FIND_MATCH)),
            ("find_current", of(FIND_CURRENT)),
            ("accent", of(WINDOW_ACCENT)),
            ("accent_hover", of(WINDOW_ACCENT_HOVER)),
            ("accent_pressed", of(WINDOW_ACCENT_PRESSED)),
            ("focus_border", accent_text),
            ("accent_text", accent_text),
            ("on_accent", Color::WHITE),
            ("hover", hover),
            ("pressed", outline),
            ("separator", outline),
            ("disabled_icon", self.diff_number),
            ("keyword", self.code_keyword),
            ("string_literal", self.code_text),
            ("comment", self.code_comment),
            ("number", self.code_number),
            ("preprocessor", self.code_directive),
            ("method_call", self.code_call),
            ("field_name", self.code_field),
            ("tag_name", self.code_tag),
            ("attribute_name", self.code_attribute),
            ("type_name", self.code_type),
            ("variable", self.code_variable),
            ("constant", self.code_constant),
            ("operator", self.code_operator),
            ("punctuation", self.code_punctuation),
        ]
        .into_iter()
        .map(|(name, colour)| (name.to_string(), css_hex(colour)))
        .collect()
    }

    /// One of the Diff window's fills, for a window that is light or is not.
    fn window_fill(&self, [light_one, grey, dark]: [u32; 3], light: bool) -> Color {
        match lift_of(self.theme) {
            _ if light => hex_color(light_one),
            Some(lift) => crate::code_themes::mix(hex_color(dark), hex_color(grey), f32::from(lift) / f32::from(SMOKE_LIFT)),
            None => hex_color(grey),
        }
    }

    /// A dark grey: a step of the way from `Dark` to `Smoke`.
    ///
    /// Its panels and lines are Dark's, each lighter by the same amount, so they are as far from
    /// one another as in Dark: small steps. Its inks and washes are between Dark's and Smoke's,
    /// and an ink that would not read there is the nearest shade of itself that does.
    fn dark_grey(theme: ThemeChoice) -> Self {
        let lift = lift_of(theme).unwrap_or(0);
        let (dark, smoke) = (Self::deep_focus(), Self::grey(ThemeChoice::Smoke));
        let up = f32::from(lift) / 255.0;
        let part = f32::from(lift) / f32::from(SMOKE_LIFT);
        let mut t = Self { theme, ..dark };
        // One line a field: `raise!(bg_app)` is `t.bg_app = dark.bg_app, lighter by `up``.
        macro_rules! raise {
            ($($field:ident),+) => {$(
                t.$field = Color { r: dark.$field.r + up, g: dark.$field.g + up, b: dark.$field.b + up, a: dark.$field.a };
            )+};
        }
        macro_rules! between {
            ($($field:ident),+) => {$( t.$field = crate::code_themes::mix(dark.$field, smoke.$field, part); )+};
        }
        raise!(bg_app, bg_sidebar, bg_chrome, bg_raised, border, chip, chip_border, diff_bg, diff_gutter, diff_filler);
        between!(
            text_primary, text_secondary, text_muted, accent_primary, added, removed, added_bg, removed_bg, vcs_modified, vcs_added,
            vcs_deleted, vcs_untracked, vcs_renamed, vcs_conflicted, modified_bg, modified_word_bg, added_word_bg, removed_word_bg,
            diff_text, diff_quiet, diff_number, diff_number_changed, removed_line_bg, code_keyword, code_text, code_comment,
            code_number, code_directive, code_call, code_field, code_tag, code_attribute, code_type, code_variable, code_constant,
            code_operator, code_punctuation, added_mark, modified_mark, removed_mark, incoming, outgoing
        );

        // What each ink is written on, and how well it must read there.
        let panels = [t.bg_app, t.bg_sidebar, t.bg_chrome, t.bg_raised, t.chip, t.diff_bg, t.diff_gutter];
        let lines = [t.diff_bg, t.added_bg, t.modified_bg, t.removed_line_bg];
        let words = [t.added_word_bg, t.modified_word_bg, t.removed_word_bg];
        let found = [SELECTION, FIND_MATCH, FIND_CURRENT].map(|fill| t.window_fill(fill, false));
        let on_panels = |ink: Color| shade(ink, &panels, READABLE);
        t.text_primary = on_panels(t.text_primary);
        t.text_secondary = on_panels(t.text_secondary);
        t.text_muted = on_panels(t.text_muted);
        t.added = shade(on_panels(t.added), &[t.added_bg], READABLE);
        t.removed = shade(on_panels(t.removed), &[t.removed_bg], READABLE);
        t.incoming = on_panels(t.incoming);
        t.outgoing = on_panels(t.outgoing);
        t.vcs_modified = on_panels(t.vcs_modified);
        t.vcs_added = on_panels(t.vcs_added);
        t.vcs_deleted = on_panels(t.vcs_deleted);
        t.vcs_untracked = on_panels(t.vcs_untracked);
        t.vcs_renamed = on_panels(t.vcs_renamed);
        t.vcs_conflicted = on_panels(t.vcs_conflicted);
        let everywhere: Vec<Color> = lines.iter().chain(&words).chain(&found).chain(&[t.diff_gutter]).copied().collect();
        t.diff_text = shade(t.diff_text, &everywhere, READABLE);
        t.diff_quiet = shade(t.diff_quiet, &[t.diff_bg, t.diff_gutter], READABLE);
        t.diff_number = shade(t.diff_number, &[t.diff_bg, t.diff_gutter], MARK);
        t.diff_number_changed = shade(t.diff_number_changed, &[t.diff_gutter, t.added_bg, t.modified_bg], MARK);
        // A row the Diff window has lit is its ground, a little towards its text.
        let lit = crate::code_themes::mix(t.diff_bg, t.diff_text, CURRENT_ROW);
        let fainter: Vec<Color> = words.iter().chain(&found).copied().collect();
        let code = |ink: Color| shade(shade(shade(ink, &lines, READABLE), &[lit], READABLE), &fainter, MARK);
        t.code_keyword = code(t.code_keyword);
        t.code_text = code(t.code_text);
        t.code_comment = code(t.code_comment);
        t.code_number = code(t.code_number);
        t.code_directive = code(t.code_directive);
        t.code_call = code(t.code_call);
        t.code_field = code(t.code_field);
        t.code_tag = code(t.code_tag);
        t.code_attribute = code(t.code_attribute);
        t.code_type = code(t.code_type);
        t.code_variable = code(t.code_variable);
        t.code_constant = code(t.code_constant);
        t.code_operator = code(t.code_operator);
        t.code_punctuation = code(t.code_punctuation);
        // The letters before a file's name, in the Diff window's list while the file is chosen.
        t.added_mark = shade(t.added_mark, &found[..1], MARK);
        t.modified_mark = shade(t.modified_mark, &found[..1], MARK);
        t.removed_mark = shade(t.removed_mark, &found[..1], MARK);
        t
    }

    /// Semi-dark: blue-grey for `Slate`, neutral for `Smoke`.
    fn grey(theme: ThemeChoice) -> Self {
        let of = |slate: u32, smoke: u32| hex_color(if theme == ThemeChoice::Smoke { smoke } else { slate });
        let text_secondary = of(0xD0D5DC, 0xD3D3D4);
        let text_muted = of(0xB0B7C2, 0xB9BABC);
        Self {
            theme,
            bg_app: of(0x2B313A, 0x323334),
            bg_sidebar: of(0x303741, 0x38393A),
            bg_chrome: of(0x363D48, 0x3E3F41),
            bg_raised: of(0x404855, 0x494A4D),
            text_primary: of(0xF1F3F6, 0xF3F3F3),
            text_secondary,
            text_muted,
            border: of(0x4B5462, 0x545558),
            accent_primary: hex_color(0xFF9A4D),
            chip: of(0x464F5D, 0x4F5053),
            chip_border: of(0x5F6A7A, 0x68696D),
            added: hex_color(0x8FEB97),
            removed: hex_color(0xFFB3AB),
            added_bg: of(0x34503F, 0x3A5141),
            removed_bg: of(0x57353A, 0x5A3838),
            vcs_modified: hex_color(0x93C2FF),
            vcs_added: hex_color(0x8CD492),
            vcs_deleted: text_muted,
            vcs_untracked: of(0xF0A295, 0xF1A79B),
            vcs_renamed: hex_color(0x84D4D4),
            vcs_conflicted: hex_color(0xFF9FA9),
            modified_bg: of(0x35496A, 0x3A4963),
            modified_word_bg: of(0x47628F, 0x4C6288),
            added_word_bg: hex_color(0x46704F),
            removed_word_bg: of(0x7A4248, 0x7C4545),
            diff_bg: of(0x2F353F, 0x363738),
            diff_gutter: of(0x383F4A, 0x404143),
            diff_filler: of(0x353C46, 0x3C3D3F),
            diff_text: of(0xE2E6EA, 0xE6E6E7),
            diff_quiet: text_muted,
            diff_number: of(0x8A93A1, 0x939498),
            diff_number_changed: of(0xC3C9D2, 0xC8C8CA),
            removed_line_bg: of(0x57353A, 0x5A3838),
            code_keyword: hex_color(0xECB495),
            code_text: hex_color(0x98D3A0),
            code_comment: of(0xBAC1C9, 0xBEBFC1),
            code_number: hex_color(0x6CD0DA),
            code_directive: hex_color(0xD0CB82),
            code_call: hex_color(0x92C8FF),
            code_field: hex_color(0xE6AFDE),
            code_tag: hex_color(0xE5CB92),
            code_attribute: hex_color(0xD2D2D2),
            code_type: hex_color(0x8FD8CC),
            code_variable: of(0xE2E6EA, 0xE6E6E7),
            code_constant: hex_color(0xE6AFDE),
            code_operator: of(0xE2E6EA, 0xE6E6E7),
            code_punctuation: of(0xE2E6EA, 0xE6E6E7),
            change: crate::code_themes::ChangeColours::UNSET,
            incoming: hex_color(0x8CC4FF),
            outgoing: hex_color(0xD0B4FF),
            ..Self::deep_focus()
        }
    }

    /// White with cool greys for `Light`, paper with warm ones for `WarmLight`.
    fn light(theme: ThemeChoice) -> Self {
        let of = |cool: u32, warm: u32| hex_color(if theme == ThemeChoice::WarmLight { warm } else { cool });
        let text_primary = of(0x1B1C1F, 0x2B2620);
        let text_secondary = of(0x43464D, 0x4E4538);
        let text_muted = of(0x5D6169, 0x65594A);
        let mut tokens = Self {
            theme,
            bg_app: of(0xFFFFFF, 0xFFFCF5),
            bg_sidebar: of(0xF7F8FA, 0xF9F4E9),
            bg_chrome: of(0xEFF0F3, 0xF1EADB),
            bg_raised: of(0xE4E7EC, 0xE9DFCC),
            text_primary,
            text_secondary,
            text_muted,
            border: of(0xD3D5DB, 0xDCD1BC),
            accent_primary: hex_color(0xB9500A),
            chip: of(0xE9EBEF, 0xEFE6D5),
            chip_border: of(0xC4C7CE, 0xCABDA5),
            added: hex_color(0x12702E),
            removed: hex_color(0xB42318),
            added_bg: hex_color(0xDAF2E0),
            removed_bg: hex_color(0xFBE3E1),
            vcs_modified: hex_color(0x0A56B8),
            vcs_added: hex_color(0x0A6B2A),
            vcs_deleted: hex_color(0x5D6169),
            vcs_untracked: hex_color(0x9A3B2B),
            vcs_renamed: hex_color(0x0A6868),
            vcs_conflicted: hex_color(0xB81428),
            modified_bg: hex_color(0xDCE8FC),
            modified_word_bg: hex_color(0xB5D0F8),
            added_word_bg: hex_color(0xACDFB8),
            removed_word_bg: of(0xF2B8B5, 0xEDB5A8),
            diff_bg: of(0xFFFFFF, 0xFFFCF5),
            diff_gutter: of(0xF2F3F5, 0xF5EFE2),
            diff_filler: of(0xF0F1F4, 0xF4EDDE),
            diff_text: text_primary,
            diff_quiet: text_muted,
            diff_number: of(0x858A94, 0x8F8370),
            diff_number_changed: text_muted,
            removed_line_bg: of(0xFBE3E1, 0xF6DDD3),
            code_keyword: hex_color(0x0033B3),
            code_text: hex_color(0x05660F),
            code_comment: hex_color(0x555962),
            code_number: hex_color(0x1750EB),
            code_directive: hex_color(0x6B5D00),
            code_call: hex_color(0x005B72),
            code_field: hex_color(0x871094),
            code_tag: hex_color(0x0033B3),
            code_attribute: hex_color(0x174AD4),
            code_type: hex_color(0x00627A),
            code_variable: text_primary,
            code_constant: hex_color(0x871094),
            code_operator: text_primary,
            code_punctuation: text_primary,
            change: crate::code_themes::ChangeColours::UNSET,
            added_mark: hex_color(0x4CAF5B),
            modified_mark: hex_color(0x5A8DD6),
            removed_mark: hex_color(0xD64545),
            incoming: hex_color(0x0B5CC0),
            outgoing: hex_color(0x7038C8),
            ..Self::deep_focus()
        };
        tokens.shadow.popup.color.a = LIGHT_SHADOW;
        tokens.shadow.drawer.color.a = LIGHT_SHADOW;
        tokens
    }
}

/// `#rrggbb`.
pub(crate) fn css_hex(colour: Color) -> String {
    let [r, g, b, _] = colour.into_rgba8();
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_domain::AccentChoice;

    const THEMES: [ThemeChoice; 9] = [
        ThemeChoice::Dark,
        ThemeChoice::Onyx,
        ThemeChoice::Charcoal,
        ThemeChoice::Graphite,
        ThemeChoice::Iron,
        ThemeChoice::Slate,
        ThemeChoice::Smoke,
        ThemeChoice::Light,
        ThemeChoice::WarmLight,
    ];

    fn look(theme: ThemeChoice, accent: AccentChoice) -> LookChoices {
        LookChoices { theme, accent, ..Default::default() }
    }

    fn tokens(theme: ThemeChoice) -> DesignTokens {
        DesignTokens::for_look(&look(theme, AccentChoice::Orange), false)
    }

    #[test]
    fn contrast_is_measured_as_the_web_does() {
        assert!((contrast(Color::BLACK, Color::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(crate::theme::hex_color(0x767676), Color::WHITE) - 4.54).abs() < 0.01);
    }

    #[test]
    fn dark_is_what_it_was() {
        assert_eq!(format!("{:?}", tokens(ThemeChoice::Dark)), format!("{:?}", DesignTokens::deep_focus()));
        let system = look(ThemeChoice::System, AccentChoice::Orange);
        assert_eq!(DesignTokens::for_look(&system, false).theme, ThemeChoice::Dark);
        assert_eq!(DesignTokens::for_look(&system, true).theme, ThemeChoice::Light);
    }

    #[test]
    fn the_dark_greys_are_even_steps_from_dark_to_smoke() {
        let steps: Vec<ThemeChoice> =
            [ThemeChoice::Dark].into_iter().chain(ThemeChoice::DARK_GREYS).chain([ThemeChoice::Smoke]).collect();
        let grounds = |theme: ThemeChoice| {
            let t = tokens(theme);
            [t.bg_app, t.bg_sidebar, t.bg_chrome, t.bg_raised]
        };
        for pair in steps.windows(2) {
            // A step one can see, and none so large that a step is missing.
            let (below, above) = (grounds(pair[0])[0], grounds(pair[1])[0]);
            let step = contrast(below, above);
            assert!(luminance(above) > luminance(below) && (1.04..1.3).contains(&step), "{pair:?}: {step:.3}");
        }
        for theme in ThemeChoice::DARK_GREYS {
            let t = tokens(theme);
            assert!(!t.is_light(), "{theme:?}: dark code themes fit it");
            // Grey, not a colour: no channel further from the others than in Dark.
            for ground in grounds(theme) {
                let spread = ground.r.max(ground.g).max(ground.b) - ground.r.min(ground.g).min(ground.b);
                assert!(spread < 0.02, "{theme:?}: {spread:.3}");
            }
            // Panels are small steps apart, each lighter than the one under it.
            let [app, sidebar, chrome, raised] = grounds(theme).map(luminance);
            assert!(app < sidebar && sidebar < chrome && chrome < raised, "{theme:?}");
            assert!(contrast(t.bg_app, t.bg_raised) < 1.3, "{theme:?}: {:.2}", contrast(t.bg_app, t.bg_raised));
            // Lines can be seen on every panel.
            assert!(contrast(t.border, t.bg_raised) >= 1.25, "{theme:?}: {:.2}", contrast(t.border, t.bg_raised));
            // As in Dark, the code is the lit part of the Diff pane.
            assert!(luminance(t.diff_gutter) < luminance(t.diff_filler) && luminance(t.diff_filler) < luminance(t.diff_bg), "{theme:?}");
        }
    }

    #[test]
    fn everything_reads_on_every_new_theme() {
        let mut faint = Vec::new();
        for theme in &THEMES[1..] {
            let t = tokens(*theme);
            assert_eq!(t.theme, *theme);
            let shell = [t.bg_app, t.bg_sidebar, t.bg_chrome, t.bg_raised];
            let code = [t.diff_bg, t.added_bg, t.modified_bg, t.removed_line_bg];
            let words = [t.added_word_bg, t.modified_word_bg, t.removed_word_bg];
            let mut check = |what: &str, ink: Color, grounds: &[Color], least: f32| {
                let low = grounds.iter().map(|ground| contrast(ink, *ground)).fold(f32::MAX, f32::min);
                if low < least {
                    faint.push(format!("{theme:?} {what} {low:.2}, wanted {least}"));
                }
            };
            for (what, ink) in [
                ("text", t.text_primary),
                ("secondary", t.text_secondary),
                ("muted", t.text_muted),
                ("accent", t.accent_primary),
                ("added", t.added),
                ("removed", t.removed),
                ("incoming", t.incoming),
                ("outgoing", t.outgoing),
                ("modified file", t.vcs_modified),
                ("added file", t.vcs_added),
                ("deleted file", t.vcs_deleted),
                ("untracked file", t.vcs_untracked),
                ("renamed file", t.vcs_renamed),
                ("conflicted file", t.vcs_conflicted),
            ] {
                check(what, ink, &shell, READABLE);
            }
            for colour in t.worktrees.iter().chain(&t.lanes) {
                check("graph", *colour, &shell, READABLE);
            }
            for colour in core_domain::SetColour::ALL {
                check("workspace", t.set_colour(colour), &[t.bg_raised, t.chip], 3.0);
            }
            check("removed on its wash", t.removed, &[t.removed_bg], READABLE);
            check("added on its wash", t.added, &[t.added_bg], READABLE);
            check("on accent", t.on_accent, &[t.accent_primary], READABLE);
            check("text on a chip", t.text_primary, &[t.chip], READABLE);
            check("diff text", t.diff_text, &code, READABLE);
            check("diff text on a word", t.diff_text, &words, READABLE);
            check("fold", t.diff_quiet, &[t.diff_bg, t.diff_gutter], READABLE);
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
                ("type", t.code_type),
                ("variable", t.code_variable),
                ("constant", t.code_constant),
                ("operator", t.code_operator),
                ("punctuation", t.code_punctuation),
            ] {
                check(what, ink, &code, READABLE);
                check(what, ink, &words, 3.0);
            }
        }
        assert!(faint.is_empty(), "{}", faint.join("\n"));
    }

    #[test]
    fn exact_colours_a_shell_sends_read_too_and_dark_leaves_them() {
        assert!(tokens(ThemeChoice::Dark).terminal_palette().readable.is_none());
        let pale = hex_color(0xFFE080);
        for theme in &THEMES[1..] {
            let tokens = tokens(*theme);
            let fit = tokens.terminal_palette().readable.unwrap_or(|ink, _| ink);
            let console = tokens.console();
            for ink in [pale, hex_color(0x203050)] {
                assert!(contrast(fit(ink, console), console) >= READABLE, "{theme:?}");
            }
        }
    }

    #[test]
    fn everything_reads_in_the_diff_window_too() {
        assert!(tokens(ThemeChoice::Dark).window_colours().is_empty());
        let mut faint = Vec::new();
        for theme in &THEMES[1..] {
            let colours = tokens(*theme).window_colours();
            assert_eq!(colours.len(), 49, "each colour the window has: DiffWindowTests lists them");
            let of = |name: &str| hex_color(u32::from_str_radix(&colours[name][1..], 16).expect("hex"));
            let mut check = |ink: &str, grounds: &[&str], least: f32| {
                for ground in grounds {
                    let ratio = contrast(of(ink), of(ground));
                    if ratio < least {
                        faint.push(format!("{theme:?} {ink} on {ground} {ratio:.2}, wanted {least}"));
                    }
                }
            };
            check("text", &["selection", "find_match", "find_current", "current_row", "hover", "fold_row"], READABLE);
            check("accent_text", &["editor_background", "gutter"], READABLE);
            check("dim_text", &["gutter"], READABLE);
            check("on_accent", &["accent", "accent_hover", "accent_pressed"], READABLE);
            check("text", &["file_list"], READABLE);
            // The letters before a file's name.
            for mark in ["added_mark", "changed_mark", "removed_mark"] {
                check(mark, &["file_list"], READABLE);
                check(mark, &["selection"], 3.0);
            }
            check("disabled_icon", &["editor_background", "gutter"], 3.0);
            for code in [
                "keyword", "string_literal", "comment", "number", "preprocessor", "method_call", "field_name", "tag_name",
                "attribute_name",
            ] {
                check(code, &["selection", "find_match", "find_current"], 3.0);
                check(code, &["current_row"], READABLE);
            }
        }
        assert!(faint.is_empty(), "{}", faint.join("\n"));
    }

    /// The arrows alone were hard to see (grego, 2026-12-31): the row or card of such a commit
    /// has a little of the colour behind it, and both the colour and how much are chosen.
    #[test]
    fn incoming_and_outgoing_take_the_colour_typed_and_wash_a_row_as_much_as_chosen() {
        use crate::tracking::Flow;
        for theme in THEMES {
            let plain = DesignTokens::for_look(&LookChoices { theme, ..Default::default() }, false);
            assert_eq!(plain.incoming, tokens(theme).incoming, "{theme:?}: nothing typed is the theme's blue");
            let ground = plain.bg_sidebar;
            let washed = plain.washed(Color::TRANSPARENT, ground, Some(Flow::Incoming));
            assert_eq!(washed, crate::code_themes::mix(ground, plain.incoming, 0.12), "{theme:?}: 12 in a hundred until chosen");
            assert_eq!(plain.washed(ground, ground, None), ground, "{theme:?}: a commit that waits for nothing is as it was");
            // What is written on such a row still reads, at the most Settings offers.
            let most = *LookChoices::FLOW_STRENGTHS.last().expect("some");
            let strong = DesignTokens::for_look(&LookChoices { theme, incoming_strength: most, outgoing_strength: most, ..Default::default() }, false);
            for flow in [Flow::Incoming, Flow::Outgoing] {
                for ground in [strong.bg_sidebar, strong.bg_raised, strong.bg_app] {
                    let behind = strong.washed(ground, ground, Some(flow));
                    for ink in [strong.text_primary, strong.text_muted, strong.incoming, strong.outgoing] {
                        assert!(contrast(ink, behind) >= crate::code_themes::GLANCE, "{theme:?} {flow:?}: {:.2}", contrast(ink, behind));
                    }
                }
            }
            let own = DesignTokens::for_look(&LookChoices { theme, incoming: "FF8800".into(), outgoing: "00".into(), incoming_strength: 0, ..Default::default() }, false);
            assert!(own.incoming.r > own.incoming.b, "{theme:?}: the orange typed");
            assert!(contrast(own.incoming, own.bg_raised) >= READABLE, "{theme:?}: shaded until it reads");
            assert_eq!(own.outgoing, plain.outgoing, "{theme:?}: half a colour is the theme's violet");
            assert_eq!(own.washed(ground, ground, Some(Flow::Incoming)), ground, "{theme:?}: none of it at 0");
        }
    }

    #[test]
    fn incoming_and_outgoing_each_have_a_colour_of_their_own_that_reads_on_every_theme() {
        for theme in THEMES {
            let t = tokens(theme);
            assert!(contrast(t.incoming, t.outgoing) >= 1.15 || (t.incoming.r - t.outgoing.r).abs() > 0.15, "{theme:?}: told apart");
            assert!(t.incoming.b > t.incoming.r, "{theme:?}: incoming is blue");
            assert!(t.outgoing.r > t.outgoing.g && t.outgoing.b > t.outgoing.g, "{theme:?}: outgoing is violet");
            for ink in [t.incoming, t.outgoing] {
                for ground in [t.bg_app, t.bg_sidebar, t.bg_chrome, t.bg_raised] {
                    assert!(contrast(ink, ground) >= READABLE, "{theme:?}: {:.2}", contrast(ink, ground));
                }
            }
        }
    }

    #[test]
    fn every_accent_reads_on_every_theme_and_so_does_what_is_written_on_it() {
        for theme in THEMES {
            for accent in [AccentChoice::Orange, AccentChoice::Blue, AccentChoice::Violet, AccentChoice::Green] {
                let t = DesignTokens::for_look(&look(theme, accent), false);
                assert!(contrast(t.accent_primary, t.bg_raised) >= READABLE, "{theme:?} {accent:?}");
                assert!(contrast(t.on_accent, t.accent_primary) >= READABLE, "{theme:?} {accent:?}");
            }
            // The hardest ones to see: as dark, as light and as grey as the theme.
            for typed in ["000000", "FFFFFF", "808080", "FFFF00", "0000FF", "404855"] {
                let own = LookChoices { theme, accent: AccentChoice::Own, own_accent: typed.to_string(), ..Default::default() };
                let t = DesignTokens::for_look(&own, false);
                assert!(contrast(t.accent_primary, t.bg_raised) >= READABLE, "{theme:?} {typed}");
                assert!(contrast(t.on_accent, t.accent_primary) >= READABLE, "{theme:?} {typed}");
            }
        }
    }

    #[test]
    fn a_colour_that_reads_is_left_alone_and_half_a_colour_is_orange() {
        let own = |typed: &str| {
            let look = LookChoices { accent: AccentChoice::Own, own_accent: typed.to_string(), ..Default::default() };
            DesignTokens::for_look(&look, false).accent_primary
        };
        assert_eq!(own("4C9AFF"), crate::theme::hex_color(0x4C9AFF));
        assert_eq!(own("4C9A"), DesignTokens::deep_focus().accent_primary);
    }
}

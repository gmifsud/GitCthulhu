//! The window's theme and accent, under Settings → Appearance.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    Dark,
    /// The dark greys, neutral, each a step lighter than the one before: from just above `Dark`
    /// to just under `Smoke`.
    Onyx,
    Charcoal,
    Graphite,
    Iron,
    /// Semi-dark, blue-grey.
    Slate,
    /// Semi-dark, neutral grey.
    Smoke,
    Light,
    WarmLight,
    /// Dark or light, by what the system says for apps.
    System,
}

impl ThemeChoice {
    /// The steps between `Dark` and `Smoke`, darkest first.
    pub const DARK_GREYS: [Self; 4] = [Self::Onyx, Self::Charcoal, Self::Graphite, Self::Iron];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentChoice {
    #[default]
    Orange,
    Blue,
    Violet,
    Green,
    /// [`LookChoices::own_accent`].
    Own,
}

/// The colours of code in the Diff pane and of the whole Diff window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeTheme {
    /// Those of the window's theme.
    #[default]
    AsWindow,
    VsDark,
    VsLight,
    Monokai,
    Dracula,
    NightOwl,
    Nord,
    GithubDark,
    SolarizedLight,
    TomorrowNight,
    OceanicNext,
    SolarizedDark,
    GithubLight,
    OneDarkPro,
    TokyoNight,
    CatppuccinMocha,
    GruvboxDark,
    AyuDark,
    Cobalt2,
    Synthwave84,
    OneLight,
    CatppuccinLatte,
    GruvboxLight,
    AyuLight,
    QuietLight,
    MonokaiPro,
    MonokaiProMachine,
    MonokaiProOctagon,
    MonokaiProRistretto,
    MonokaiProSpectrum,
    AyuMirage,
    CatppuccinFrappe,
    CatppuccinMacchiato,
    ChallengerDeep,
    Afterglow,
    Argonaut,
    Aurora,
    Batman,
    Brogrammer,
    Campbell,
    CobaltNeon,
    Melanchoolia,
    BelafonteDay,
}

impl CodeTheme {
    pub const ALL: [Self; 43] = [
        Self::AsWindow,
        Self::VsDark,
        Self::VsLight,
        Self::Monokai,
        Self::Dracula,
        Self::NightOwl,
        Self::Nord,
        Self::GithubDark,
        Self::SolarizedLight,
        Self::TomorrowNight,
        Self::OceanicNext,
        Self::SolarizedDark,
        Self::GithubLight,
        Self::OneDarkPro,
        Self::TokyoNight,
        Self::CatppuccinMocha,
        Self::GruvboxDark,
        Self::AyuDark,
        Self::Cobalt2,
        Self::Synthwave84,
        Self::MonokaiPro,
        Self::MonokaiProMachine,
        Self::MonokaiProOctagon,
        Self::MonokaiProRistretto,
        Self::MonokaiProSpectrum,
        Self::AyuMirage,
        Self::CatppuccinFrappe,
        Self::CatppuccinMacchiato,
        Self::ChallengerDeep,
        Self::Afterglow,
        Self::Argonaut,
        Self::Aurora,
        Self::Batman,
        Self::Brogrammer,
        Self::Campbell,
        Self::CobaltNeon,
        Self::Melanchoolia,
        Self::OneLight,
        Self::CatppuccinLatte,
        Self::GruvboxLight,
        Self::AyuLight,
        Self::QuietLight,
        Self::BelafonteDay,
    ];

    /// As Settings names it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::AsWindow => "As the window",
            Self::VsDark => "VS Dark",
            Self::VsLight => "VS Light",
            Self::Monokai => "Monokai",
            Self::Dracula => "Dracula",
            Self::NightOwl => "Night Owl",
            Self::Nord => "Nord",
            Self::GithubDark => "GitHub Dark",
            Self::SolarizedLight => "Solarized Light",
            Self::TomorrowNight => "Tomorrow Night",
            Self::OceanicNext => "Oceanic Next",
            Self::SolarizedDark => "Solarized Dark",
            Self::GithubLight => "GitHub Light",
            Self::OneDarkPro => "One Dark Pro",
            Self::TokyoNight => "Tokyo Night",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::AyuDark => "Ayu Dark",
            Self::Cobalt2 => "Cobalt2",
            Self::Synthwave84 => "Synthwave '84",
            Self::OneLight => "One Light",
            Self::CatppuccinLatte => "Catppuccin Latte",
            Self::GruvboxLight => "Gruvbox Light",
            Self::AyuLight => "Ayu Light",
            Self::QuietLight => "Quiet Light",
            Self::MonokaiPro => "Monokai Pro",
            Self::MonokaiProMachine => "Monokai Pro Machine",
            Self::MonokaiProOctagon => "Monokai Pro Octagon",
            Self::MonokaiProRistretto => "Monokai Pro Ristretto",
            Self::MonokaiProSpectrum => "Monokai Pro Spectrum",
            Self::AyuMirage => "Ayu Mirage",
            Self::CatppuccinFrappe => "Catppuccin Frappé",
            Self::CatppuccinMacchiato => "Catppuccin Macchiato",
            Self::ChallengerDeep => "Challenger Deep",
            Self::Afterglow => "Afterglow",
            Self::Argonaut => "Argonaut",
            Self::Aurora => "Aurora",
            Self::Batman => "Batman",
            Self::Brogrammer => "Brogrammer",
            Self::Campbell => "Campbell",
            Self::CobaltNeon => "Cobalt Neon",
            Self::Melanchoolia => "Melanchoolia",
            Self::BelafonteDay => "Belafonte Day",
        }
    }

    /// Whether its ground is a light one. `None` for `AsWindow`, which is the window's own.
    pub const fn is_light(self) -> Option<bool> {
        match self {
            Self::AsWindow => None,
            Self::VsLight
            | Self::SolarizedLight
            | Self::GithubLight
            | Self::OneLight
            | Self::CatppuccinLatte
            | Self::GruvboxLight
            | Self::AyuLight
            | Self::QuietLight
            | Self::BelafonteDay => Some(true),
            _ => Some(false),
        }
    }

    /// Whether it can be chosen while the window's theme is a light one, or is not.
    pub fn fits(self, light_window: bool) -> bool {
        self.is_light().is_none_or(|light| light == light_window)
    }

    /// Those that fit such a window, `AsWindow` first, in the order of [`Self::ALL`].
    pub fn fitting(light_window: bool) -> Vec<Self> {
        Self::ALL.into_iter().filter(|theme| theme.fits(light_window)).collect()
    }

    /// The one after this in [`Self::ALL`], the first after the last.
    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|theme| *theme == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }
}

/// How the line under changed text of a diff is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordLineStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

impl WordLineStyle {
    pub const ALL: [Self; 3] = [Self::Solid, Self::Dashed, Self::Dotted];

    /// How long each mark of a line `width` thick is and how far it is to the next, in the
    /// line's own units; `None` for a line without gaps. The Diff window draws the same.
    pub fn marks(self, width: f32) -> Option<(f32, f32)> {
        match self {
            Self::Solid => None,
            Self::Dashed => Some((width * 3.0, width * 2.0)),
            Self::Dotted => Some((width, width * 2.0)),
        }
    }
}

/// The line under changed text of a diff: in the Diff pane, in Compare, and in the Diff and
/// Outgoing windows. Its colour is not a choice: it is the change's own, red or green.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WordLine {
    /// How thick it is, in pixels.
    pub width: u8,
    pub style: WordLineStyle,
    /// How much of the change's colour it has, in hundredths: 0 is no line, 100 all of it.
    pub strength: u8,
}

impl Default for WordLine {
    fn default() -> Self {
        Self { width: Self::WIDTH, style: WordLineStyle::Solid, strength: Self::STRENGTH }
    }
}

impl WordLine {
    /// As it was before it could be chosen.
    pub const WIDTH: u8 = 2;
    pub const STRENGTH: u8 = 100;
    /// The widths Settings offers. Its strengths are [`LookChoices::LINE_STRENGTHS`].
    pub const WIDTHS: [u8; 3] = [1, 2, 3];

    /// This line with a width and a strength that can be drawn: a file changed by hand, or a
    /// message from another version, may hold any number.
    #[must_use]
    pub fn within(self) -> Self {
        Self { width: self.width.clamp(Self::WIDTHS[0], Self::WIDTHS[Self::WIDTHS.len() - 1]), strength: self.strength.min(100), ..self }
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A choice missing from the settings file has its default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "LookFile")]
pub struct LookChoices {
    pub theme: ThemeChoice,
    pub accent: AccentChoice,
    /// As typed, so it may be half a colour. Read it through [`Self::own_accent_rgb`].
    pub own_accent: String,
    /// The code theme while the window's theme is a dark one, and the one while it is light: each
    /// is kept while the other is on show. Read them through [`Self::code_theme`].
    pub code_theme_dark: CodeTheme,
    pub code_theme_light: CodeTheme,
    /// Code keeps its scroll bars on show: the one under the Diff pane and Compare, and both
    /// in the Diff and Outgoing windows. Off, those windows' bars hide until the pointer nears.
    pub static_scroll_bars: bool,
    /// Long lines of code wrap: in the Diff pane, in Compare, and in the Diff, Outgoing and merge
    /// windows. A window's own Wrap toggle flips this same choice.
    pub wrap_code: bool,
    /// The colour behind an added line of a diff and behind a removed one, as typed (so each may
    /// be half a colour); empty is the theme's green or red. Read them through
    /// [`Self::added_line_rgb`] and [`Self::removed_line_rgb`].
    pub added_line: String,
    pub removed_line: String,
    /// How much of that colour is over the code's ground, in hundredths: 0 is none, 100 all of it.
    pub added_line_strength: u8,
    pub removed_line_strength: u8,
    /// The colour of what waits to come in (↓) and of what waits to go out (↑), as typed (so
    /// each may be half a colour); empty is the theme's blue or violet. It is the colour of the
    /// arrows, the counts and the graph's marks. Read them through [`Self::incoming_rgb`] and
    /// [`Self::outgoing_rgb`].
    pub incoming: String,
    pub outgoing: String,
    /// How much of that colour is behind such a commit's row or card in the graph, in
    /// hundredths: 0 is none.
    pub incoming_strength: u8,
    pub outgoing_strength: u8,
    /// The line under changed text of a diff.
    pub word_line: WordLine,
}

// Written out, not derived: a derived default would have the scroll bars off.
impl Default for LookChoices {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::default(),
            accent: AccentChoice::default(),
            own_accent: String::new(),
            code_theme_dark: CodeTheme::default(),
            code_theme_light: CodeTheme::default(),
            static_scroll_bars: true,
            wrap_code: false,
            added_line: String::new(),
            removed_line: String::new(),
            added_line_strength: Self::LINE_STRENGTH,
            removed_line_strength: Self::LINE_STRENGTH,
            incoming: String::new(),
            outgoing: String::new(),
            incoming_strength: Self::FLOW_STRENGTH,
            outgoing_strength: Self::FLOW_STRENGTH,
            word_line: WordLine::default(),
        }
    }
}

/// [`LookChoices`] as a settings file has it. One from before there were two code themes has one,
/// `code_theme`: it is kept, for the windows it fits.
#[derive(Deserialize)]
#[serde(default)]
struct LookFile {
    theme: ThemeChoice,
    accent: AccentChoice,
    own_accent: String,
    code_theme: Option<CodeTheme>,
    code_theme_dark: Option<CodeTheme>,
    code_theme_light: Option<CodeTheme>,
    static_scroll_bars: bool,
    wrap_code: bool,
    added_line: String,
    removed_line: String,
    added_line_strength: u8,
    removed_line_strength: u8,
    incoming: String,
    outgoing: String,
    incoming_strength: u8,
    outgoing_strength: u8,
    word_line: WordLine,
}

impl Default for LookFile {
    fn default() -> Self {
        let look = LookChoices::default();
        Self {
            theme: look.theme,
            accent: look.accent,
            own_accent: look.own_accent,
            code_theme: None,
            code_theme_dark: None,
            code_theme_light: None,
            static_scroll_bars: look.static_scroll_bars,
            wrap_code: look.wrap_code,
            added_line: look.added_line,
            removed_line: look.removed_line,
            added_line_strength: look.added_line_strength,
            removed_line_strength: look.removed_line_strength,
            incoming: look.incoming,
            outgoing: look.outgoing,
            incoming_strength: look.incoming_strength,
            outgoing_strength: look.outgoing_strength,
            word_line: look.word_line,
        }
    }
}

impl From<LookFile> for LookChoices {
    fn from(file: LookFile) -> Self {
        let older = file.code_theme.unwrap_or_default();
        let side = |own: Option<CodeTheme>, light: bool| own.unwrap_or(if older.is_light() == Some(light) { older } else { CodeTheme::AsWindow });
        Self {
            theme: file.theme,
            accent: file.accent,
            own_accent: file.own_accent,
            code_theme_dark: side(file.code_theme_dark, false),
            code_theme_light: side(file.code_theme_light, true),
            static_scroll_bars: file.static_scroll_bars,
            wrap_code: file.wrap_code,
            added_line: file.added_line,
            removed_line: file.removed_line,
            // A file changed by hand may hold more than all of a colour.
            added_line_strength: file.added_line_strength.min(100),
            removed_line_strength: file.removed_line_strength.min(100),
            incoming: file.incoming,
            outgoing: file.outgoing,
            incoming_strength: file.incoming_strength.min(100),
            outgoing_strength: file.outgoing_strength.min(100),
            word_line: file.word_line.within(),
        }
    }
}

/// For serde: a choice that is on unless a line says otherwise, and left out of the line while on.
pub(crate) fn yes() -> bool {
    true
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde hands `skip_serializing_if` a reference
pub(crate) fn is_yes(value: &bool) -> bool {
    *value
}

/// A typed colour as `0xRRGGBB`: six hexadecimal digits, with or without a `#`.
fn typed_rgb(typed: &str) -> Option<u32> {
    let typed = typed.trim();
    let digits = typed.strip_prefix('#').unwrap_or(typed);
    let whole = digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    whole.then(|| u32::from_str_radix(digits, 16).ok()).flatten()
}

impl LookChoices {
    /// The code theme for a window whose theme is light, or is not. One that does not fit such a
    /// window (a settings file changed by hand) counts as `AsWindow`, and is left in the file.
    pub fn code_theme(&self, light_window: bool) -> CodeTheme {
        let chosen = if light_window { self.code_theme_light } else { self.code_theme_dark };
        if chosen.fits(light_window) {
            chosen
        } else {
            CodeTheme::AsWindow
        }
    }

    /// These choices with `theme` for such a window. The other window's is kept.
    #[must_use]
    pub fn with_code_theme(mut self, light_window: bool, theme: CodeTheme) -> Self {
        if light_window {
            self.code_theme_light = theme;
        } else {
            self.code_theme_dark = theme;
        }
        self
    }

    /// How strong a changed line's colour is until another strength is chosen, in hundredths.
    pub const LINE_STRENGTH: u8 = 50;
    /// The strengths Settings offers.
    pub const LINE_STRENGTHS: [u8; 11] = [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100];

    /// How strong the colour behind an incoming or outgoing commit is until another strength is
    /// chosen, in hundredths: enough to be seen, and little enough to read on.
    pub const FLOW_STRENGTH: u8 = 12;
    /// The strengths Settings offers for it.
    pub const FLOW_STRENGTHS: [u8; 6] = [0, 4, 8, 12, 16, 20];

    /// The colour typed for what waits to come in; `None` while it is empty or half typed: the
    /// theme's blue.
    pub fn incoming_rgb(&self) -> Option<u32> {
        typed_rgb(&self.incoming)
    }

    /// As [`Self::incoming_rgb`], for what waits to go out and the theme's violet.
    pub fn outgoing_rgb(&self) -> Option<u32> {
        typed_rgb(&self.outgoing)
    }

    /// The typed colour as `0xRRGGBB`: six hexadecimal digits, with or without a `#`.
    pub fn own_accent_rgb(&self) -> Option<u32> {
        typed_rgb(&self.own_accent)
    }

    /// The colour typed for an added line; `None` while it is empty or half typed: the theme's green.
    pub fn added_line_rgb(&self) -> Option<u32> {
        typed_rgb(&self.added_line)
    }

    /// As [`Self::added_line_rgb`], for a removed line and the theme's red.
    pub fn removed_line_rgb(&self) -> Option<u32> {
        typed_rgb(&self.removed_line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_code_theme_goes_through_all_of_them_and_round_again() {
        let mut seen = vec![CodeTheme::AsWindow];
        while seen.len() < CodeTheme::ALL.len() {
            seen.push(seen[seen.len() - 1].next());
        }
        assert_eq!(seen, CodeTheme::ALL);
        assert_eq!(seen[seen.len() - 1].next(), CodeTheme::AsWindow);
        assert_eq!(CodeTheme::ALL.len(), 43, "As the window, the first twelve, twelve more and eighteen from the terminal");
        assert_eq!(CodeTheme::MonokaiProOctagon.name(), "Monokai Pro Octagon");
        assert_eq!(CodeTheme::BelafonteDay.is_light(), Some(true), "the one light theme of the eighteen");
        assert_eq!(serde_json::to_string(&CodeTheme::Melanchoolia).expect("json"), "\"melanchoolia\"");
        assert_eq!(CodeTheme::NightOwl.name(), "Night Owl");
    }

    #[test]
    fn a_window_is_offered_only_the_code_themes_of_its_side() {
        let (dark, light) = (CodeTheme::fitting(false), CodeTheme::fitting(true));
        assert_eq!((dark[0], light[0]), (CodeTheme::AsWindow, CodeTheme::AsWindow));
        assert!(dark.contains(&CodeTheme::Dracula) && !dark.contains(&CodeTheme::GithubLight));
        assert!(light.contains(&CodeTheme::GithubLight) && !light.contains(&CodeTheme::Dracula));
        assert_eq!(dark.len() + light.len(), CodeTheme::ALL.len() + 1, "each is on one side, As the window on both");
        assert!(dark.len() >= 17 && light.len() >= 9);
    }

    #[test]
    fn a_changed_lines_colour_and_strength_are_kept_and_a_file_without_them_has_the_defaults() {
        let older: LookChoices = serde_json::from_str(r#"{"theme":"dark"}"#).expect("reads");
        assert_eq!((older.added_line_rgb(), older.removed_line_rgb()), (None, None), "the theme's green and red");
        assert_eq!((older.added_line_strength, older.removed_line_strength), (50, 50));
        let look = LookChoices { added_line: "#2EA043".into(), removed_line: "f85".into(), removed_line_strength: 30, ..Default::default() };
        assert_eq!(look.added_line_rgb(), Some(0x2E_A043));
        assert_eq!(look.removed_line_rgb(), None, "half typed: the theme's red until it is whole");
        let again: LookChoices = serde_json::from_str(&serde_json::to_string(&look).expect("writes")).expect("reads");
        assert_eq!(again, look, "what was typed is kept as typed");
        let by_hand: LookChoices = serde_json::from_str(r#"{"added_line_strength":250}"#).expect("reads");
        assert_eq!(by_hand.added_line_strength, 100);
    }

    #[test]
    fn the_colours_of_incoming_and_outgoing_are_kept_and_a_file_without_them_has_the_defaults() {
        let older: LookChoices = serde_json::from_str(r#"{"theme":"dark"}"#).expect("reads");
        assert_eq!((older.incoming_rgb(), older.outgoing_rgb()), (None, None), "the theme's blue and violet");
        assert_eq!((older.incoming_strength, older.outgoing_strength), (12, 12));
        assert!(LookChoices::FLOW_STRENGTHS.contains(&LookChoices::FLOW_STRENGTH));
        let look = LookChoices { incoming: "#1E90FF".into(), outgoing: "a0".into(), outgoing_strength: 0, ..Default::default() };
        assert_eq!(look.incoming_rgb(), Some(0x1E_90FF));
        assert_eq!(look.outgoing_rgb(), None, "half typed: the theme's violet until it is whole");
        let again: LookChoices = serde_json::from_str(&serde_json::to_string(&look).expect("writes")).expect("reads");
        assert_eq!(again, look, "what was typed is kept as typed");
        let by_hand: LookChoices = serde_json::from_str(r#"{"incoming_strength":250}"#).expect("reads");
        assert_eq!(by_hand.incoming_strength, 100);
    }

    #[test]
    fn the_line_under_changed_text_is_kept_and_a_file_without_it_has_the_line_of_before() {
        let older: LookChoices = serde_json::from_str(r#"{"theme":"dark"}"#).expect("reads");
        assert_eq!(older.word_line, WordLine { width: 2, style: WordLineStyle::Solid, strength: 100 });
        assert!(older.word_line.is_default());
        assert!(WordLine::WIDTHS.contains(&WordLine::WIDTH) && LookChoices::LINE_STRENGTHS.contains(&WordLine::STRENGTH));
        let look = LookChoices { word_line: WordLine { width: 1, style: WordLineStyle::Dotted, strength: 40 }, ..Default::default() };
        let written = serde_json::to_string(&look).expect("writes");
        assert!(written.contains(r#""word_line":{"width":1,"style":"dotted","strength":40}"#), "{written}");
        assert_eq!(serde_json::from_str::<LookChoices>(&written).expect("reads"), look);
        // One choice alone in the file leaves the others as they were.
        let one: LookChoices = serde_json::from_str(r#"{"word_line":{"style":"dashed"}}"#).expect("reads");
        assert_eq!(one.word_line, WordLine { style: WordLineStyle::Dashed, ..Default::default() });
        let by_hand: LookChoices = serde_json::from_str(r#"{"word_line":{"width":0,"strength":250}}"#).expect("reads");
        assert_eq!((by_hand.word_line.width, by_hand.word_line.strength), (1, 100));
        assert_eq!(WordLine { width: 9, ..Default::default() }.within().width, 3);
    }

    #[test]
    fn a_dashed_and_a_dotted_line_have_gaps_that_grow_with_the_line() {
        assert_eq!(WordLineStyle::Solid.marks(2.0), None);
        assert_eq!(WordLineStyle::Dashed.marks(2.0), Some((6.0, 4.0)));
        assert_eq!(WordLineStyle::Dotted.marks(2.0), Some((2.0, 4.0)));
        assert_eq!(WordLineStyle::Dotted.marks(1.0), Some((1.0, 2.0)));
    }

    #[test]
    fn each_side_keeps_its_own_code_theme() {
        let look = LookChoices::default().with_code_theme(false, CodeTheme::Dracula).with_code_theme(true, CodeTheme::OneLight);
        assert_eq!((look.code_theme(false), look.code_theme(true)), (CodeTheme::Dracula, CodeTheme::OneLight));
        let again: LookChoices = serde_json::from_str(&serde_json::to_string(&look).expect("writes")).expect("reads");
        assert_eq!(again, look);
        // One that does not fit is not shown, and is not thrown away either.
        let wrong = LookChoices { code_theme_dark: CodeTheme::VsLight, ..Default::default() };
        assert_eq!(wrong.code_theme(false), CodeTheme::AsWindow);
        assert_eq!(wrong.code_theme_dark, CodeTheme::VsLight);
    }

    #[test]
    fn a_settings_file_with_one_code_theme_keeps_it_on_its_side() {
        let dark: LookChoices = serde_json::from_str(r#"{"theme":"light","code_theme":"dracula"}"#).expect("an older file");
        assert_eq!((dark.code_theme_dark, dark.code_theme_light), (CodeTheme::Dracula, CodeTheme::AsWindow));
        assert_eq!(dark.theme, ThemeChoice::Light);
        let light: LookChoices = serde_json::from_str(r#"{"code_theme":"solarized_light"}"#).expect("an older file");
        assert_eq!((light.code_theme_dark, light.code_theme_light), (CodeTheme::AsWindow, CodeTheme::SolarizedLight));
        // A newer file's own choices count, whatever an older line beside them says.
        let both: LookChoices =
            serde_json::from_str(r#"{"code_theme":"nord","code_theme_dark":"monokai","code_theme_light":"one_light"}"#).expect("parses");
        assert_eq!((both.code_theme_dark, both.code_theme_light), (CodeTheme::Monokai, CodeTheme::OneLight));
    }

    #[test]
    fn scroll_bars_stay_unless_the_settings_file_says_otherwise() {
        assert!(LookChoices::default().static_scroll_bars);
        let older: LookChoices = serde_json::from_str(r#"{"theme":"light"}"#).expect("a file from before the choice");
        assert!(older.static_scroll_bars);
        let off: LookChoices = serde_json::from_str(r#"{"static_scroll_bars":false}"#).expect("parses");
        assert!(!off.static_scroll_bars);
    }

    #[test]
    fn only_six_digits_are_a_colour() {
        let read = |typed: &str| LookChoices { own_accent: typed.to_string(), ..Default::default() }.own_accent_rgb();
        assert_eq!(read("2A74D8"), Some(0x2A74D8));
        assert_eq!(read(" #2a74d8 "), Some(0x2A74D8));
        for typed in ["", "#", "2A74D", "2A74D80", "+A74D8", "orange", "éé12"] {
            assert_eq!(read(typed), None, "{typed}");
        }
    }
}

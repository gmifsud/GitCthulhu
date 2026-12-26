//! The window's theme and accent, under Settings → Appearance.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    Dark,
    /// Semi-dark, blue-grey.
    Slate,
    /// Semi-dark, neutral grey.
    Smoke,
    Light,
    WarmLight,
    /// Dark or light, by what the system says for apps.
    System,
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
}

impl CodeTheme {
    pub const ALL: [Self; 13] = [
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
        }
    }

    /// The one after this in [`Self::ALL`], the first after the last.
    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|theme| *theme == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }
}

/// A choice missing from the settings file has its default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LookChoices {
    pub theme: ThemeChoice,
    pub accent: AccentChoice,
    /// As typed, so it may be half a colour. Read it through [`Self::own_accent_rgb`].
    pub own_accent: String,
    pub code_theme: CodeTheme,
    /// Code keeps its scroll bars on show: the one under the Diff pane and Compare, and both
    /// in the Diff and Outgoing windows. Off, those windows' bars hide until the pointer nears.
    pub static_scroll_bars: bool,
    /// Long lines of code wrap in the Diff, Outgoing and merge windows. The Diff pane and Compare
    /// keep one line a row. A window's own Wrap toggle flips this same choice.
    pub wrap_code: bool,
}

// Written out, not derived: a derived default would have the scroll bars off.
impl Default for LookChoices {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::default(),
            accent: AccentChoice::default(),
            own_accent: String::new(),
            code_theme: CodeTheme::default(),
            static_scroll_bars: true,
            wrap_code: false,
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

impl LookChoices {
    /// The typed colour as `0xRRGGBB`: six hexadecimal digits, with or without a `#`.
    pub fn own_accent_rgb(&self) -> Option<u32> {
        let typed = self.own_accent.trim();
        let digits = typed.strip_prefix('#').unwrap_or(typed);
        let whole = digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        whole.then(|| u32::from_str_radix(digits, 16).ok()).flatten()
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
        assert!(CodeTheme::ALL.len() >= 13, "the eight first ones and four more");
        assert_eq!(CodeTheme::NightOwl.name(), "Night Owl");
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

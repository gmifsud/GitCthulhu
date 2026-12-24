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
}

impl CodeTheme {
    pub const ALL: [Self; 9] = [
        Self::AsWindow,
        Self::VsDark,
        Self::VsLight,
        Self::Monokai,
        Self::Dracula,
        Self::NightOwl,
        Self::Nord,
        Self::GithubDark,
        Self::SolarizedLight,
    ];
}

/// A choice missing from the settings file has its default.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LookChoices {
    pub theme: ThemeChoice,
    pub accent: AccentChoice,
    /// As typed, so it may be half a colour. Read it through [`Self::own_accent_rgb`].
    pub own_accent: String,
    pub code_theme: CodeTheme,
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
    fn only_six_digits_are_a_colour() {
        let read = |typed: &str| LookChoices { own_accent: typed.to_string(), ..Default::default() }.own_accent_rgb();
        assert_eq!(read("2A74D8"), Some(0x2A74D8));
        assert_eq!(read(" #2a74d8 "), Some(0x2A74D8));
        for typed in ["", "#", "2A74D", "2A74D80", "+A74D8", "orange", "éé12"] {
            assert_eq!(read(typed), None, "{typed}");
        }
    }
}

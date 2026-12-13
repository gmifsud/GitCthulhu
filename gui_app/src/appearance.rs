//! The fonts and sizes Settings → Appearance can choose, and what each becomes on this machine.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use core_domain::AppSettings;
use iced::font::Family;
use iced::Font;

/// What a font setting is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FontRole {
    /// Menus, lists, buttons and messages.
    Ui,
    /// Code and what is read like it: diffs, the Diff window, hashes, paths and branch names.
    Text,
    Terminal,
}

impl FontRole {
    /// The name the user chose. Empty is this role's own default.
    pub(crate) fn chosen(self, settings: &AppSettings) -> &str {
        match self {
            FontRole::Ui => &settings.ui_font,
            FontRole::Text => &settings.text_font,
            FontRole::Terminal => &settings.terminal_font,
        }
    }

    /// Keep `name` as the user's choice.
    pub(crate) fn choose(self, settings: &mut AppSettings, name: &str) {
        let setting = match self {
            FontRole::Ui => &mut settings.ui_font,
            FontRole::Text => &mut settings.text_font,
            FontRole::Terminal => &mut settings.terminal_font,
        };
        *setting = name.to_string();
    }

    /// The default, as its row in the lookup and the setting's button name it.
    pub(crate) fn default_label(self) -> &'static str {
        match self {
            FontRole::Ui => AppSettings::DEFAULT_UI_FONT,
            FontRole::Text => "System monospace",
            FontRole::Terminal => "Same as the text font",
        }
    }

    /// What choosing the default stores.
    pub(crate) fn default_name(self) -> &'static str {
        match self {
            FontRole::Ui => AppSettings::DEFAULT_UI_FONT,
            FontRole::Text | FontRole::Terminal => "",
        }
    }
}

/// One installed font family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InstalledFont {
    pub name: &'static str,
    /// Every character is as wide as the next, so columns line up.
    pub monospaced: bool,
}

/// The font families of this machine, by name.
#[derive(Debug, Default)]
pub(crate) struct Catalogue {
    fonts: Vec<InstalledFont>,
}

impl Catalogue {
    /// From every face's family name and whether the face is monospaced: one entry a family, in
    /// alphabetical order whatever the letter case.
    fn new(faces: impl IntoIterator<Item = (String, bool)>) -> Self {
        // Icon fonts the app and iced bring, and Windows' sideways "@" twins, are not for reading.
        let for_reading =
            |name: &str| !name.is_empty() && !name.starts_with('@') && !matches!(name, "codicon" | "Iced-Icons");
        let mut families: BTreeMap<String, (String, bool)> = BTreeMap::new();
        for (name, monospaced) in faces {
            if for_reading(&name) {
                families.entry(name.to_lowercase()).or_insert((name, false)).1 |= monospaced;
            }
        }
        // iced names a font by a `&'static str`. The list is made once, so this is not a leak
        // that grows.
        let fonts = families
            .into_values()
            .map(|(name, monospaced)| InstalledFont { name: Box::leak(name.into_boxed_str()), monospaced })
            .collect();
        Self { fonts }
    }

    pub(crate) fn fonts(&self) -> &[InstalledFont] {
        &self.fonts
    }

    /// The family of this name, in any letter case.
    pub(crate) fn find(&self, name: &str) -> Option<InstalledFont> {
        let wanted = name.trim().to_lowercase();
        let at = self.fonts.binary_search_by(|font| font.name.to_lowercase().cmp(&wanted)).ok()?;
        Some(self.fonts[at])
    }

    /// The font to draw `role` in. One that is not installed is never asked for: iced would
    /// draw some other face without a word.
    pub(crate) fn font(&self, settings: &AppSettings, role: FontRole) -> Font {
        let named = |name: &str| self.find(name).map(|font| Font { family: Family::Name(font.name), ..Font::DEFAULT });
        named(role.chosen(settings)).unwrap_or_else(|| match role {
            FontRole::Ui => named(AppSettings::DEFAULT_UI_FONT).unwrap_or(Font::DEFAULT),
            FontRole::Text => Font::MONOSPACE,
            FontRole::Terminal => self.font(settings, FontRole::Text),
        })
    }

    /// The user chose a font for `role` that this machine does not have.
    pub(crate) fn missing(&self, settings: &AppSettings, role: FontRole) -> bool {
        let name = role.chosen(settings);
        !name.trim().is_empty() && self.find(name).is_none()
    }
}

/// The fonts installed when GitCthulhu started, as the text engine found them.
pub(crate) fn installed() -> &'static Catalogue {
    static INSTALLED: OnceLock<Catalogue> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        // iced's text engine reads the system's fonts when it starts; its list is what it can draw.
        let Ok(mut system) = iced::advanced::graphics::text::font_system().write() else {
            return Catalogue::default();
        };
        let faces = system.raw().db().faces();
        Catalogue::new(faces.filter_map(|face| Some((face.families.first()?.0.clone(), face.monospaced))))
    })
}

pub(crate) fn font(settings: &AppSettings, role: FontRole) -> Font {
    installed().font(settings, role)
}

pub(crate) fn font_size(size: u8) -> u8 {
    size.clamp(AppSettings::MIN_UI_SIZE, AppSettings::MAX_UI_SIZE)
}

/// Secondary text: `by` smaller than `size`, not below `floor`, and never larger than the text
/// it goes with. The floor keeps it readable at ordinary sizes; at tiny ones it would otherwise
/// tower over the rest.
pub(crate) fn step_down(size: f32, by: f32, floor: f32) -> f32 {
    (size - by).max(floor.min(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine() -> Catalogue {
        Catalogue::new(
            [
                ("Zed Mono", true),
                ("cascadia code", true),
                ("Segoe UI", false),
                ("Cascadia Code", true),
                ("Arial", false),
                ("Segoe UI", false),
                ("@SimSun", false),
                ("codicon", false),
                ("Iced-Icons", false),
                ("", false),
            ]
            .map(|(name, mono)| (name.to_string(), mono)),
        )
    }

    fn settings(ui: &str, text: &str, terminal: &str) -> AppSettings {
        AppSettings { ui_font: ui.into(), text_font: text.into(), terminal_font: terminal.into(), ..AppSettings::default() }
    }

    fn named(name: &'static str) -> Font {
        Font { family: Family::Name(name), ..Font::DEFAULT }
    }

    #[test]
    fn every_family_is_listed_once_by_name() {
        let names: Vec<&str> = machine().fonts().iter().map(|font| font.name).collect();
        assert_eq!(names, ["Arial", "cascadia code", "Segoe UI", "Zed Mono"], "no sideways, icon or nameless fonts");
        let mono: Vec<bool> = machine().fonts().iter().map(|font| font.monospaced).collect();
        assert_eq!(mono, [false, true, false, true]);
    }

    #[test]
    fn any_installed_font_can_be_used_for_each_role() {
        let chosen = settings("Arial", "Zed Mono", "CASCADIA CODE");
        assert_eq!(machine().font(&chosen, FontRole::Ui), named("Arial"));
        assert_eq!(machine().font(&chosen, FontRole::Text), named("Zed Mono"));
        assert_eq!(machine().font(&chosen, FontRole::Terminal), named("cascadia code"), "by its own spelling");
        assert!(![FontRole::Ui, FontRole::Text, FontRole::Terminal].into_iter().any(|role| machine().missing(&chosen, role)));
    }

    #[test]
    fn the_defaults_are_what_they_were() {
        let unset = settings("Segoe UI", "", "");
        assert_eq!(machine().font(&unset, FontRole::Ui), named("Segoe UI"));
        assert_eq!(machine().font(&unset, FontRole::Text), Font::MONOSPACE);
        assert_eq!(machine().font(&unset, FontRole::Terminal), Font::MONOSPACE);
        assert!(!machine().missing(&unset, FontRole::Text), "nothing was chosen");
    }

    #[test]
    fn the_terminal_follows_the_text_font_until_it_has_its_own() {
        assert_eq!(machine().font(&settings("Segoe UI", "Zed Mono", ""), FontRole::Terminal), named("Zed Mono"));
    }

    #[test]
    fn a_font_that_is_gone_falls_back_and_says_so() {
        let gone = settings("Gone Sans", "Gone Mono", "Gone Term");
        assert_eq!(machine().font(&gone, FontRole::Ui), named("Segoe UI"));
        assert_eq!(machine().font(&gone, FontRole::Text), Font::MONOSPACE);
        assert_eq!(machine().font(&settings("Segoe UI", "Zed Mono", "Gone Term"), FontRole::Terminal), named("Zed Mono"));
        assert!([FontRole::Ui, FontRole::Text, FontRole::Terminal].into_iter().all(|role| machine().missing(&gone, role)));
        let bare = Catalogue::new([]);
        assert_eq!(bare.font(&gone, FontRole::Ui), Font::DEFAULT, "a machine without Segoe UI");
    }

    #[test]
    fn this_machines_fonts_are_found() {
        assert!(!installed().fonts().is_empty());
        assert!(installed().find("codicon").is_none());
    }

    #[test]
    fn secondary_text_is_never_larger_than_the_text_it_goes_with() {
        assert_eq!(step_down(14.0, 2.0, 11.0), 12.0);
        assert_eq!(step_down(12.0, 2.0, 11.0), 11.0, "the floor holds at ordinary sizes");
        assert_eq!(step_down(8.0, 2.0, 11.0), 8.0);
        assert_eq!(step_down(6.0, 1.0, 10.0), 6.0);
    }

    #[test]
    fn a_size_can_go_very_small() {
        assert_eq!(font_size(6), 6);
        assert_eq!(font_size(0), AppSettings::MIN_UI_SIZE);
        assert_eq!(AppSettings::MIN_DIFF_WINDOW_FONT_SIZE, 6);
    }
}

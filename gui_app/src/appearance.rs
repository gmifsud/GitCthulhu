//! The fonts and sizes Settings → Appearance can choose, and what each becomes on this machine.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use core_domain::AppSettings;
use iced::font::{Family, Stretch, Style, Weight};
use iced::Font;

/// What a font setting is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FontRole {
    /// Menus, lists, buttons and messages.
    Ui,
    /// Hashes, paths and branch names.
    Text,
    /// Diffs, the Diff window's too.
    Code,
    /// Everything in the commit graph's table.
    Graph,
    Terminal,
}

/// How far a diff may be zoomed out and in, in steps of a tenth of the code size.
pub(crate) const MIN_ZOOM_STEPS: i8 = -8;
pub(crate) const MAX_ZOOM_STEPS: i8 = 30;

/// `size` zoomed by `steps` tenths of itself, within the sizes any text may have.
pub(crate) fn zoomed(size: f32, steps: i8) -> f32 {
    (size * (1.0 + f32::from(steps) / 10.0)).clamp(f32::from(AppSettings::MIN_UI_SIZE), f32::from(AppSettings::MAX_UI_SIZE))
}

impl FontRole {
    /// The name the user chose. Empty is this role's own default.
    pub(crate) fn chosen(self, settings: &AppSettings) -> &str {
        match self {
            FontRole::Ui => &settings.ui_font,
            FontRole::Text => &settings.text_font,
            FontRole::Code => &settings.code_font,
            FontRole::Graph => &settings.graph_font,
            FontRole::Terminal => &settings.terminal_font,
        }
    }

    /// Keep `name` as the user's choice.
    pub(crate) fn choose(self, settings: &mut AppSettings, name: &str) {
        let setting = match self {
            FontRole::Ui => &mut settings.ui_font,
            FontRole::Text => &mut settings.text_font,
            FontRole::Code => &mut settings.code_font,
            FontRole::Graph => &mut settings.graph_font,
            FontRole::Terminal => &mut settings.terminal_font,
        };
        *setting = name.to_string();
    }

    /// The size the user gave this font, when it has one of its own.
    pub(crate) fn own_size(self, settings: &AppSettings) -> Option<u8> {
        let own = match self {
            FontRole::Ui => Some(settings.ui_size),
            FontRole::Text => settings.text_size,
            FontRole::Code => settings.code_size,
            FontRole::Graph => settings.graph_size,
            FontRole::Terminal => settings.terminal_size,
        };
        own.map(font_size)
    }

    /// Give this font its own size, or let it follow the UI size again.
    pub(crate) fn choose_size(self, settings: &mut AppSettings, size: Option<u8>) {
        let size = size.map(font_size);
        match self {
            FontRole::Ui => settings.ui_size = size.unwrap_or(AppSettings::DEFAULT_UI_SIZE),
            FontRole::Text => settings.text_size = size,
            FontRole::Code => settings.code_size = size,
            FontRole::Graph => settings.graph_size = size,
            FontRole::Terminal => settings.terminal_size = size,
        }
    }

    /// The size it is drawn at.
    pub(crate) fn size(self, settings: &AppSettings) -> f32 {
        let ui = f32::from(font_size(settings.ui_size));
        match (self, self.own_size(settings)) {
            (_, Some(own)) => f32::from(own),
            (FontRole::Terminal, None) => eased_down(ui, 1.0),
            (_, None) => ui,
        }
    }

    /// The default, as its row in the lookup and the setting's button name it.
    pub(crate) fn default_label(self) -> &'static str {
        match self {
            FontRole::Ui => AppSettings::DEFAULT_UI_FONT,
            FontRole::Text => "System monospace",
            FontRole::Code | FontRole::Terminal => "Same as the text font",
            FontRole::Graph => "Same as the UI and text fonts",
        }
    }

    /// What choosing the default stores.
    pub(crate) fn default_name(self) -> &'static str {
        match self {
            FontRole::Ui => AppSettings::DEFAULT_UI_FONT,
            FontRole::Text | FontRole::Code | FontRole::Graph | FontRole::Terminal => "",
        }
    }
}

/// One face of a family: how heavy, how slanted and how wide it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FontFace {
    pub weight: Weight,
    pub style: Style,
    pub stretch: Stretch,
}

/// The weights iced can ask for, lightest first, a hundred apart from 100.
const WEIGHTS: [Weight; 9] = [
    Weight::Thin,
    Weight::ExtraLight,
    Weight::Light,
    Weight::Normal,
    Weight::Medium,
    Weight::Semibold,
    Weight::Bold,
    Weight::ExtraBold,
    Weight::Black,
];

/// The widths, narrowest first.
const STRETCHES: [Stretch; 9] = [
    Stretch::UltraCondensed,
    Stretch::ExtraCondensed,
    Stretch::Condensed,
    Stretch::SemiCondensed,
    Stretch::Normal,
    Stretch::SemiExpanded,
    Stretch::Expanded,
    Stretch::ExtraExpanded,
    Stretch::UltraExpanded,
];

/// How many steps apart two of `scale` are.
fn steps<T: PartialEq>(scale: &[T], a: &T, b: &T) -> usize {
    let at = |wanted: &T| scale.iter().position(|one| one == wanted).unwrap_or(0);
    at(a).abs_diff(at(b))
}

/// One installed font family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InstalledFont {
    pub name: &'static str,
    /// Every character is as wide as the next, so columns line up.
    pub monospaced: bool,
    /// Never empty.
    faces: &'static [FontFace],
}

impl InstalledFont {
    /// The family in the face it has nearest to these. The text engine takes only a face that is
    /// exactly what is asked for, and draws another family when there is none.
    fn nearest(&self, weight: Weight, style: Style, stretch: Stretch) -> Font {
        let face = self.faces.iter().min_by_key(|face| {
            (
                steps(&STRETCHES, &face.stretch, &stretch),
                face.style != style,
                // Slanted is nearer to italic than upright is, and the other way round.
                (face.style == Style::Normal) != (style == Style::Normal),
                steps(&WEIGHTS, &face.weight, &weight),
            )
        });
        let family = Family::Name(self.name);
        face.map_or(Font { family, ..Font::DEFAULT }, |face| Font {
            family,
            weight: face.weight,
            style: face.style,
            stretch: face.stretch,
        })
    }

    pub(crate) fn regular(&self) -> Font {
        self.nearest(Weight::Normal, Style::Normal, Stretch::Normal)
    }
}

/// The font families of this machine, by name.
#[derive(Debug, Default)]
pub(crate) struct Catalogue {
    fonts: Vec<InstalledFont>,
}

impl Catalogue {
    /// From every face's family name and whether the face is monospaced: one entry a family, in
    /// alphabetical order whatever the letter case.
    fn new(faces: impl IntoIterator<Item = (String, bool, FontFace)>) -> Self {
        // Icon fonts the app and iced bring, and Windows' sideways "@" twins, are not for reading.
        let for_reading =
            |name: &str| !name.is_empty() && !name.starts_with('@') && !matches!(name, "codicon" | "Iced-Icons");
        let mut families: BTreeMap<String, (String, bool, Vec<FontFace>)> = BTreeMap::new();
        for (name, monospaced, face) in faces {
            if for_reading(&name) {
                let family = families.entry(name.to_lowercase()).or_insert((name, false, Vec::new()));
                family.1 |= monospaced;
                family.2.push(face);
            }
        }
        // iced names a font by a `&'static str`. The list is made once, so this is not a leak
        // that grows.
        let fonts = families
            .into_values()
            .map(|(name, monospaced, faces)| InstalledFont {
                name: Box::leak(name.into_boxed_str()),
                monospaced,
                faces: Vec::leak(faces),
            })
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
        let named = |name: &str| self.find(name).map(|font| font.regular());
        named(role.chosen(settings)).unwrap_or_else(|| match role {
            FontRole::Ui => named(AppSettings::DEFAULT_UI_FONT).unwrap_or(Font::DEFAULT),
            FontRole::Text => Font::MONOSPACE,
            FontRole::Code | FontRole::Terminal => self.font(settings, FontRole::Text),
            FontRole::Graph => self.font(settings, FontRole::Ui),
        })
    }

    /// `font` in another weight and style, in the nearest face its family has. Regular stays
    /// regular where there is no bold: better that than another font.
    pub(crate) fn styled(&self, font: Font, weight: Weight, style: Style) -> Font {
        match font.family {
            Family::Name(name) => {
                self.find(name).map_or(font, |found| found.nearest(weight, style, font.stretch))
            }
            // The system's own sans and monospace are asked for by what they are.
            _ => Font { weight, style, ..font },
        }
    }

    /// The user chose a font for `role` that this machine does not have.
    pub(crate) fn missing(&self, settings: &AppSettings, role: FontRole) -> bool {
        let name = role.chosen(settings);
        !name.trim().is_empty() && name != role.default_name() && self.find(name).is_none()
    }
}

/// The fonts installed when GitCthulhu started, as the text engine found them.
pub(crate) fn installed() -> &'static Catalogue {
    static INSTALLED: OnceLock<Catalogue> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        // iced's text engine reads the system's fonts when it starts; its list is what it can draw.
        use iced::advanced::graphics::text::cosmic_text;
        let Ok(mut system) = iced::advanced::graphics::text::font_system().write() else {
            return Catalogue::default();
        };
        let faces = system.raw().db().faces();
        Catalogue::new(faces.filter_map(|face| {
            // A weight between the hundreds (a "350" demi-light) cannot be asked for.
            let weight = usize::from(face.weight.0);
            let weight = (weight % 100 == 0).then(|| WEIGHTS.get((weight / 100).checked_sub(1)?)).flatten()?;
            let stretch = STRETCHES.get(usize::from(face.stretch.to_number()).checked_sub(1)?)?;
            let style = match face.style {
                cosmic_text::Style::Normal => Style::Normal,
                cosmic_text::Style::Italic => Style::Italic,
                cosmic_text::Style::Oblique => Style::Oblique,
            };
            let face_of = FontFace { weight: *weight, style, stretch: *stretch };
            Some((face.families.first()?.0.clone(), face.monospaced, face_of))
        }))
    })
}

pub(crate) fn font(settings: &AppSettings, role: FontRole) -> Font {
    installed().font(settings, role)
}

/// `font` heavier (or lighter), still in its own family.
pub(crate) fn weighted(font: Font, weight: Weight) -> Font {
    installed().styled(font, weight, font.style)
}

/// Whether every character of `font` is as wide as the next.
pub(crate) fn is_monospaced(font: Font) -> bool {
    match font.family {
        Family::Name(name) => installed().find(name).is_some_and(|font| font.monospaced),
        family => family == Family::Monospace,
    }
}

/// A part of the window drawn `by` smaller than the chosen size. At the standard size and above
/// it is that much smaller; below, less and less so, and at the smallest not at all, so that
/// every size looks different and none is too small to draw.
pub(crate) fn eased_down(size: f32, by: f32) -> f32 {
    let (least, standard) = (f32::from(AppSettings::MIN_UI_SIZE), f32::from(AppSettings::DEFAULT_UI_SIZE));
    if size >= standard {
        size - by
    } else {
        least + (size - least) * (standard - by - least) / (standard - least)
    }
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

    const ALL_ROLES: [FontRole; 5] = [FontRole::Ui, FontRole::Text, FontRole::Code, FontRole::Graph, FontRole::Terminal];
    const REGULAR: FontFace = FontFace { weight: Weight::Normal, style: Style::Normal, stretch: Stretch::Normal };

    fn machine() -> Catalogue {
        let of = |weight, style| FontFace { weight, style, ..REGULAR };
        let bold = of(Weight::Bold, Style::Normal);
        Catalogue::new(
            [
                ("Zed Mono", true, of(Weight::Bold, Style::Italic)),
                ("Zed Mono", true, bold),
                ("Zed Mono", true, of(Weight::Normal, Style::Italic)),
                ("Zed Mono", true, REGULAR),
                ("cascadia code", true, REGULAR),
                ("Segoe UI", false, REGULAR),
                ("Cascadia Code", true, REGULAR),
                ("Arial", false, bold),
                ("Arial", false, REGULAR),
                ("Segoe UI", false, bold),
                ("Impact", false, FontFace { stretch: Stretch::Condensed, ..REGULAR }),
                ("Agency", false, of(Weight::Black, Style::Normal)),
                ("Agency", false, of(Weight::Light, Style::Normal)),
                ("@SimSun", false, REGULAR),
                ("codicon", false, REGULAR),
                ("Iced-Icons", false, REGULAR),
                ("", false, REGULAR),
            ]
            .map(|(name, mono, face)| (name.to_string(), mono, face)),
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
        assert_eq!(names, ["Agency", "Arial", "cascadia code", "Impact", "Segoe UI", "Zed Mono"], "no sideways, icon or nameless fonts");
        let mono: Vec<bool> = machine().fonts().iter().map(|font| font.monospaced).collect();
        assert_eq!(mono, [false, false, true, false, false, true]);
    }

    #[test]
    fn any_installed_font_can_be_used_for_each_role() {
        let chosen = settings("Arial", "Zed Mono", "CASCADIA CODE");
        assert_eq!(machine().font(&chosen, FontRole::Ui), named("Arial"));
        assert_eq!(machine().font(&chosen, FontRole::Text), named("Zed Mono"));
        assert_eq!(machine().font(&chosen, FontRole::Terminal), named("cascadia code"), "by its own spelling");
        assert!(![FontRole::Ui, FontRole::Text, FontRole::Terminal].into_iter().any(|role| machine().missing(&chosen, role)));
    }

    /// The text engine draws a family only in a weight, style and width it has, and Segoe UI for
    /// any other, without a word.
    #[test]
    fn a_family_is_asked_for_in_a_face_it_has() {
        let ui = |name: &str| machine().font(&settings(name, "", ""), FontRole::Ui);
        assert_eq!(ui("Impact"), Font { stretch: Stretch::Condensed, ..named("Impact") });
        assert_eq!(ui("Agency"), Font { weight: Weight::Light, ..named("Agency") }, "the nearest to regular");
        assert_eq!(ui("Zed Mono"), named("Zed Mono"));
    }

    #[test]
    fn heavier_and_slanted_text_keeps_the_family() {
        let machine = machine();
        let bold = |name| machine.styled(named(name), Weight::Bold, Style::Normal);
        assert_eq!(bold("Zed Mono"), Font { weight: Weight::Bold, ..named("Zed Mono") });
        assert_eq!(bold("cascadia code"), named("cascadia code"), "it has no bold: regular, not another font");
        let semibold = machine.styled(named("Arial"), Weight::Semibold, Style::Normal);
        assert_eq!(semibold.weight, Weight::Bold, "the nearest it has");
        assert_eq!(machine.styled(named("Arial"), Weight::Normal, Style::Italic), named("Arial"), "no italic");
        let both = machine.styled(named("Zed Mono"), Weight::Bold, Style::Italic);
        assert_eq!((both.weight, both.style), (Weight::Bold, Style::Italic));
        let system = machine.styled(Font::MONOSPACE, Weight::Bold, Style::Italic);
        assert_eq!((system.family, system.weight), (Family::Monospace, Weight::Bold), "the system's own is asked as it is");
    }

    #[test]
    fn every_font_this_machine_lists_is_drawn_in_itself() {
        use iced::advanced::graphics::text::{cosmic_text, font_system, to_attributes};
        let fonts = installed().fonts().to_vec();
        let mut system = font_system().write().expect("fonts");
        let mut strays = Vec::new();
        for font in fonts {
            let wanted = font.regular();
            let mut buffer = cosmic_text::Buffer::new(system.raw(), cosmic_text::Metrics::new(14.0, 18.0));
            buffer.set_text(system.raw(), "a", to_attributes(wanted), cosmic_text::Shaping::Basic);
            buffer.shape_until_scroll(system.raw(), false);
            let drawn = buffer.layout_runs().flat_map(|run| run.glyphs.iter().map(|glyph| glyph.font_id)).next();
            let family = drawn.and_then(|id| system.raw().db().face(id)).map(|face| face.families.clone());
            if !family.is_some_and(|names| names.iter().any(|(name, _)| name.eq_ignore_ascii_case(font.name))) {
                strays.push(font.name);
            }
        }
        // A symbol font may have no "a" to draw.
        assert!(strays.len() * 20 <= installed().fonts().len(), "{} drawn in another font: {strays:?}", strays.len());
    }

    #[test]
    fn sizes_shrink_evenly_down_to_the_smallest() {
        let eased = |size| eased_down(size, 2.0);
        assert_eq!((eased(18.0), eased(14.0), eased(6.0)), (16.0, 12.0, 6.0));
        for size in 6..18u8 {
            let (here, next) = (eased(f32::from(size)), eased(f32::from(size + 1)));
            assert!(next > here, "{size} and {} look different: {here} {next}", size + 1);
        }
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
    fn code_follows_the_text_font_until_it_has_its_own() {
        let text = settings("Segoe UI", "Zed Mono", "");
        assert_eq!(machine().font(&text, FontRole::Code), named("Zed Mono"));
        let own = AppSettings { code_font: "Arial".into(), ..text };
        assert_eq!(machine().font(&own, FontRole::Code), named("Arial"));
        assert_eq!(machine().font(&own, FontRole::Text), named("Zed Mono"));
        assert_eq!(machine().font(&own, FontRole::Terminal), named("Zed Mono"));
    }

    #[test]
    fn each_font_follows_the_ui_size_until_it_has_its_own() {
        let mut settings = AppSettings { ui_size: 16, ..AppSettings::default() };
        let sizes = |settings: &AppSettings| ALL_ROLES.map(|role| role.size(settings));
        assert_eq!(sizes(&settings), [16.0, 16.0, 16.0, 16.0, 15.0], "the terminal a step under, as before");
        for (role, size) in ALL_ROLES.into_iter().zip([8, 9, 10, 11, 12]) {
            role.choose_size(&mut settings, Some(size));
            assert_eq!(role.own_size(&settings), Some(size));
        }
        assert_eq!(sizes(&settings), [8.0, 9.0, 10.0, 11.0, 12.0]);
        FontRole::Code.choose_size(&mut settings, None);
        FontRole::Terminal.choose_size(&mut settings, None);
        assert_eq!(sizes(&settings), [8.0, 9.0, 8.0, 11.0, eased_down(8.0, 1.0)]);
    }

    #[test]
    fn a_size_from_the_file_is_held_to_what_is_allowed() {
        let settings = AppSettings { code_size: Some(200), terminal_size: Some(1), ..AppSettings::default() };
        assert_eq!(FontRole::Code.size(&settings), f32::from(AppSettings::MAX_UI_SIZE));
        assert_eq!(FontRole::Terminal.size(&settings), f32::from(AppSettings::MIN_UI_SIZE));
    }

    #[test]
    fn a_font_that_is_gone_falls_back_and_says_so() {
        let gone = settings("Gone Sans", "Gone Mono", "Gone Term");
        assert_eq!(machine().font(&gone, FontRole::Ui), named("Segoe UI"));
        assert_eq!(machine().font(&gone, FontRole::Text), Font::MONOSPACE);
        assert_eq!(machine().font(&settings("Segoe UI", "Zed Mono", "Gone Term"), FontRole::Terminal), named("Zed Mono"));
        assert!([FontRole::Ui, FontRole::Text, FontRole::Terminal].into_iter().all(|role| machine().missing(&gone, role)));
        let bare = Catalogue::new([]);
        assert!(!bare.missing(&AppSettings::default(), FontRole::Ui), "the default was not a choice");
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

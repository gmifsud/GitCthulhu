//! The code themes one can choose: the colours of code in the Diff pane and of the whole Diff
//! window. A dark one goes with a dark window, a light one with a light window.
//!
//! The colours are each theme's own, as its author has them: compared on 2026-12-26 with the
//! sources below, all MIT licensed (Gruvbox MIT/X11). A selection the source gives with an alpha is
//! mixed onto the ground here. One kind of word here can cover several scopes that a theme colours
//! apart; it then has the colour of the commonest of them. None has colours for a changed
//! line, so the washes are mixed here from the theme's ground and one green, blue and red. A line
//! of a diff has its own, of the colour and strength chosen under Settings
//! ([`DesignTokens::tint`]): code on one is a shade lighter or darker where it would not read.

use crate::code_colours::Ink;
use crate::theme::{hex_color, DesignTokens};
use crate::themes::{contrast, luminance, shade, READABLE};
use core_domain::CodeTheme;
use iced::Color;

/// Least contrast for what is read at a glance: line numbers, marks, code on a changed line.
pub(crate) const GLANCE: f32 = 3.0;
/// A ground brighter than this is a light one.
const LIGHT_GROUND: f32 = 0.18;
/// How much of the change's colour a changed line has at most and at least, and at most a
/// changed word. A line's wash is weakened by `LINE_STEP` until the theme's colours read on it.
const LINE_WASH: f32 = 0.22;
const LEAST_LINE_WASH: f32 = 0.14;
const LINE_STEP: f32 = 0.02;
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
/// The colours of a removed line of a diff (and the old side of a changed one), then of an added
/// line (and the new side): what is behind it, its edge and the line under its changed words, and
/// the code on it: the text, then each ink in the order of [`Ink::ALL`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ChangeColours {
    lines: [Color; 2],
    edges: [Color; 2],
    inks: [[Color; 1 + Ink::ALL.len()]; 2],
    /// Whether a colour or a strength is another than Settings starts with.
    pub(crate) chosen: bool,
    /// How the line under a changed word is drawn; its colour is the side's edge.
    word_line: core_domain::WordLine,
}

impl ChangeColours {
    /// Until [`DesignTokens::tint`] has mixed them.
    pub(crate) const UNSET: Self = Self {
        lines: [Color::TRANSPARENT; 2],
        edges: [Color::TRANSPARENT; 2],
        inks: [[Color::TRANSPARENT; 1 + Ink::ALL.len()]; 2],
        chosen: false,
        word_line: core_domain::WordLine { width: core_domain::WordLine::WIDTH, style: core_domain::WordLineStyle::Solid, strength: core_domain::WordLine::STRENGTH },
    };
}

/// A file's title row among several: enough for its rounded shape to show on the code's ground.
const FILE_ROW: f32 = 0.07;
const FILE_ROW_HOT: f32 = 0.16;
/// Added, changed, removed: on a light ground and on a dark one.
const CHANGE_INKS: [(u32, u32); 3] = [(0x2E9E4F, 0x5FB865), (0x3B78D8, 0x5A8DD6), (0xD64545, 0xE06C66)];

/// A theme as its author has it, each colour `0xRRGGBB`.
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
    type_name: u32,
    variable: u32,
    constant: u32,
    operator: u32,
    punctuation: u32,
    field: u32,
}

/// In the order of [`EditorColours`]' fields.
const fn editor(colours: [u32; 17]) -> EditorColours {
    let [ground, text, comment, keyword, string, number, call, directive, tag, attribute, selection, type_name, variable, constant, operator, punctuation, field] =
        colours;
    EditorColours { ground, text, comment, keyword, string, number, call, directive, tag, attribute, selection, type_name, variable, constant, operator, punctuation, field }
}

/// Where each theme's colours are from:
/// - VS Dark, VS Light, Monokai, Solarized Dark and Light, Quiet Light: `microsoft/vscode`,
///   `extensions/theme-*` (Dark+ and Light+ for the first two).
/// - Dracula: `dracula/visual-studio-code`. Night Owl: `sdras/night-owl-vscode-theme`.
/// - Nord: `nordtheme/visual-studio-code`; an annotation's orange is from Nord's own guide.
/// - GitHub Dark and Light: `primer/github-vscode-theme`, `themes/dark.json` and `light.json`.
/// - Tomorrow Night: `chriskempson/tomorrow-theme`. Oceanic Next: `voronianski/oceanic-next-color-scheme`.
/// - One Dark Pro: `Binaryify/OneDark-Pro`. Tokyo Night: `tokyo-night/tokyo-night-vscode-theme`.
/// - Catppuccin Mocha and Latte: `catppuccin/palette`, used as `catppuccin/catppuccin`'s style guide says.
/// - Gruvbox Dark and Light: `morhetz/gruvbox`. Ayu Dark and Light: `ayu-theme/ayu-colors` 8.0.1.
/// - Cobalt2: `wesbos/cobalt2-vscode`. Synthwave '84: `robb0wen/synthwave-vscode`.
/// - One Light: `atom/one-light-syntax`.
/// - Ayu Mirage: `ayu-theme/ayu-colors` 8.0.1. Catppuccin Frappé and Macchiato: as Mocha.
/// - Challenger Deep: `challenger-deep-theme/vim`.
///
/// The rest are terminal schemes, sixteen colours with none for a kind of word, from
/// `mbadolato/iTerm2-Color-Schemes` (MIT; the Monokai Pro ones from `Gogh-Co/Gogh`, MIT or Apache 2.0),
/// Campbell from `microsoft/terminal` (MIT) and Melanchoolia, G's own. The colours are the scheme's;
/// which kind of word has which is chosen here: a keyword magenta, a string green, a number, a
/// constant and a tag red, a call blue, a type and an attribute yellow, a directive and a field cyan,
/// a comment the bright black. A colour under 3:1 on the ground gives way to its bright one, and a
/// bright black that is no grey between ground and text to a mix of the two. The Monokai Pro ones
/// are laid out as Monokai Pro is: a keyword red, a string yellow, a call green, a type cyan, a
/// number purple. Two are put right by hand, with the scheme's own colours: Cobalt Neon's keyword
/// is its white, a pink, for its magenta cannot be read on its ground, and Belafonte Day's type is
/// its blue and its attribute its magenta, for its yellow and cyan cannot be read on its beige.
///
/// `theme`'s colours, none for `AsWindow`. Each row: ground, text, comment, keyword, string,
/// number, call, directive, tag, attribute, selection, then type, variable, constant, operator,
/// punctuation, field.
#[rustfmt::skip]
pub(crate) fn colours(theme: CodeTheme) -> Option<EditorColours> {
    Some(editor(match theme {
        CodeTheme::AsWindow => return None,
        CodeTheme::VsDark => [0x1E1E1E, 0xD4D4D4, 0x6A9955, 0x569CD6, 0xCE9178, 0xB5CEA8, 0xDCDCAA, 0x569CD6, 0x569CD6, 0x9CDCFE, 0x264F78, 0x4EC9B0, 0x9CDCFE, 0x569CD6, 0xD4D4D4, 0xD4D4D4, 0x9CDCFE],
        CodeTheme::VsLight => [0xFFFFFF, 0x000000, 0x008000, 0x0000FF, 0xA31515, 0x098658, 0x795E26, 0x0000FF, 0x800000, 0xE50000, 0xADD6FF, 0x267F99, 0x001080, 0x0000FF, 0x000000, 0x000000, 0x001080],
        CodeTheme::Monokai => [0x272822, 0xF8F8F2, 0x88846F, 0xF92672, 0xE6DB74, 0xAE81FF, 0xA6E22E, 0x66D9EF, 0xF92672, 0xA6E22E, 0x575A5A, 0xA6E22E, 0xF8F8F2, 0xAE81FF, 0xF92672, 0xF8F8F2, 0xF8F8F2],
        CodeTheme::Dracula => [0x282A36, 0xF8F8F2, 0x6272A4, 0xFF79C6, 0xF1FA8C, 0xBD93F9, 0x50FA7B, 0x50FA7B, 0xFF79C6, 0x50FA7B, 0x44475A, 0x8BE9FD, 0xF8F8F2, 0xBD93F9, 0xFF79C6, 0xF8F8F2, 0xF8F8F2],
        CodeTheme::NightOwl => [0x011627, 0xD6DEEB, 0x637777, 0xC792EA, 0xECC48D, 0xF78C6C, 0x82AAFF, 0x7FDBCA, 0xCAECE6, 0xC5E478, 0x1D3B53, 0xFFCB8B, 0xC5E478, 0x82AAFF, 0xC792EA, 0xD6DEEB, 0xBAEBE2],
        CodeTheme::Nord => [0x2E3440, 0xD8DEE9, 0x616E88, 0x81A1C1, 0xA3BE8C, 0xB48EAD, 0x88C0D0, 0xD08770, 0x81A1C1, 0x8FBCBB, 0x3F4758, 0x8FBCBB, 0xD8DEE9, 0x81A1C1, 0x81A1C1, 0xECEFF4, 0xD8DEE9],
        CodeTheme::GithubDark => [0x24292E, 0xE1E4E8, 0x6A737D, 0xF97583, 0x9ECBFF, 0x79B8FF, 0xB392F0, 0xFFAB70, 0x85E89D, 0xB392F0, 0x284566, 0xB392F0, 0xE1E4E8, 0x79B8FF, 0xF97583, 0xE1E4E8, 0x79B8FF],
        CodeTheme::SolarizedLight => [0xFDF6E3, 0x657B83, 0x93A1A1, 0x859900, 0x2AA198, 0xD33682, 0x268BD2, 0xB58900, 0x268BD2, 0x93A1A1, 0xEEE8D5, 0xCB4B16, 0x268BD2, 0xB58900, 0x859900, 0x657B83, 0x268BD2],
        CodeTheme::TomorrowNight => [0x1D1F21, 0xC5C8C6, 0x969896, 0xB294BB, 0xB5BD68, 0xDE935F, 0x81A2BE, 0xF0C674, 0xCC6666, 0xCC6666, 0x373B41, 0xF0C674, 0xCC6666, 0xDE935F, 0x8ABEB7, 0xC5C8C6, 0xCC6666],
        CodeTheme::OceanicNext => [0x1B2B34, 0xCDD3DE, 0x65737E, 0xC594C5, 0x99C794, 0xF99157, 0x6699CC, 0xFAC863, 0xEB606B, 0xBB80B3, 0x4F5B66, 0xFAC863, 0xCDD3DE, 0xF99157, 0x5FB3B3, 0x5FB3B3, 0xCDD3DE],
        CodeTheme::SolarizedDark => [0x002B36, 0x839496, 0x586E75, 0x859900, 0x2AA198, 0xD33682, 0x268BD2, 0xB58900, 0x268BD2, 0x93A1A1, 0x274642, 0xCB4B16, 0x268BD2, 0xB58900, 0x859900, 0x839496, 0x268BD2],
        CodeTheme::GithubLight => [0xFFFFFF, 0x24292E, 0x6A737D, 0xD73A49, 0x032F62, 0x005CC5, 0x6F42C1, 0xE36209, 0x22863A, 0x6F42C1, 0xDAE9F9, 0x6F42C1, 0x24292E, 0x005CC5, 0xD73A49, 0x24292E, 0x005CC5],
        CodeTheme::OneDarkPro => [0x282C34, 0xABB2BF, 0x7F848E, 0xC678DD, 0x98C379, 0xD19A66, 0x61AFEF, 0x56B6C2, 0xE06C75, 0xD19A66, 0x404859, 0xE5C07B, 0xE06C75, 0xD19A66, 0x56B6C2, 0xABB2BF, 0xE06C75],
        CodeTheme::TokyoNight => [0x1A1B26, 0xA9B1D6, 0x51597D, 0xBB9AF7, 0x9ECE6A, 0xFF9E64, 0x7AA2F7, 0x73DACA, 0xF7768E, 0xBB9AF7, 0x2B2F40, 0x0DB9D7, 0xC0CAF5, 0xFF9E64, 0x89DDFF, 0x89DDFF, 0x7DCFFF],
        CodeTheme::CatppuccinMocha => [0x1E1E2E, 0xCDD6F4, 0x9399B2, 0xCBA6F7, 0xA6E3A1, 0xFAB387, 0x89B4FA, 0xF5E0DC, 0x89B4FA, 0xF9E2AF, 0x45475A, 0xF9E2AF, 0xCDD6F4, 0xFAB387, 0x89DCEB, 0x9399B2, 0x89B4FA],
        CodeTheme::GruvboxDark => [0x282828, 0xEBDBB2, 0x928374, 0xFB4934, 0xB8BB26, 0xD3869B, 0xB8BB26, 0x8EC07C, 0x8EC07C, 0x8EC07C, 0x665C54, 0xFABD2F, 0x83A598, 0xD3869B, 0xEBDBB2, 0xEBDBB2, 0x83A598],
        CodeTheme::AyuDark => [0x0D1017, 0xBFBDB6, 0x646B73, 0xFF8F40, 0xAAD94C, 0xD2A6FF, 0xFFB454, 0xE6B673, 0x39BAE6, 0xFFB454, 0x1C3B5D, 0x59C2FF, 0xBFBDB6, 0xD2A6FF, 0xF29668, 0xBFBDB6, 0xF07178],
        CodeTheme::Cobalt2 => [0x193549, 0xFFFFFF, 0x0088FF, 0xFF9D00, 0xA5FF90, 0xFF628C, 0xFFC600, 0x9EFFFF, 0x9EFFFF, 0xFFC600, 0x0050A4, 0xFFC600, 0xE1EFFF, 0xFF628C, 0xFF9D00, 0xE1EFFF, 0xE1EFFF],
        CodeTheme::Synthwave84 => [0x262335, 0xFFFFFF, 0x848BBD, 0xFEDE5D, 0xFF8B39, 0xF97E72, 0x36F9F6, 0x72F1B8, 0x72F1B8, 0xFEDE5D, 0x413F4E, 0xFE4450, 0xFF7EDB, 0xF97E72, 0xFEDE5D, 0xFFFFFF, 0xFF7EDB],
        CodeTheme::OneLight => [0xFAFAFA, 0x383A42, 0xA0A1A7, 0xA626A4, 0x50A14F, 0x986801, 0x4078F2, 0x0184BC, 0xE45649, 0x986801, 0xE5E5E6, 0xC18401, 0xE45649, 0x986801, 0x383A42, 0x383A42, 0xE45649],
        CodeTheme::CatppuccinLatte => [0xEFF1F5, 0x4C4F69, 0x7C7F93, 0x8839EF, 0x40A02B, 0xFE640B, 0x1E66F5, 0xDC8A78, 0x1E66F5, 0xDF8E1D, 0xBCC0CC, 0xDF8E1D, 0x4C4F69, 0xFE640B, 0x04A5E5, 0x7C7F93, 0x1E66F5],
        CodeTheme::GruvboxLight => [0xFBF1C7, 0x3C3836, 0x928374, 0x9D0006, 0x79740E, 0x8F3F71, 0x79740E, 0x427B58, 0x427B58, 0x427B58, 0xBDAE93, 0xB57614, 0x076678, 0x8F3F71, 0x3C3836, 0x3C3836, 0x076678],
        CodeTheme::AyuLight => [0xFCFCFC, 0x5C6166, 0xADAFB2, 0xFA8D3E, 0x86B300, 0xA37ACC, 0xF2AE49, 0xE6BA7E, 0x55B4D4, 0xF2AE49, 0xD7E4F6, 0x399EE6, 0x5C6166, 0xA37ACC, 0xED9366, 0x5C6166, 0xF07171],
        CodeTheme::QuietLight => [0xF5F5F5, 0x333333, 0xAAAAAA, 0x4B69C6, 0x448C27, 0x9C5D27, 0xAA3731, 0xAB6526, 0x4B69C6, 0x8190A0, 0xC9D0D9, 0x7A3E9D, 0x7A3E9D, 0x9C5D27, 0x777777, 0x777777, 0x7A3E9D],
        CodeTheme::MonokaiPro => [0x2D2A2E, 0xFCFCFA, 0x727072, 0xFF6188, 0xFFD866, 0xAB9DF2, 0xA9DC76, 0x78DCE8, 0xFF6188, 0x78DCE8, 0x5B595C, 0x78DCE8, 0xFCFCFA, 0xAB9DF2, 0xFF6188, 0xFCFCFA, 0xFCFCFA],
        CodeTheme::MonokaiProMachine => [0x273136, 0xF2FFFC, 0x6B7678, 0xFF6D7E, 0xFFED72, 0xBAA0F8, 0xA2E57B, 0x7CD5F1, 0xFF6D7E, 0x7CD5F1, 0x545F62, 0x7CD5F1, 0xF2FFFC, 0xBAA0F8, 0xFF6D7E, 0xF2FFFC, 0xF2FFFC],
        CodeTheme::MonokaiProOctagon => [0x282A3A, 0xEAF2F1, 0x696D77, 0xFF657A, 0xFFD76D, 0xC39AC9, 0xBAD761, 0x9CD1BB, 0xFF657A, 0x9CD1BB, 0x535763, 0x9CD1BB, 0xEAF2F1, 0xC39AC9, 0xFF657A, 0xEAF2F1, 0xEAF2F1],
        CodeTheme::MonokaiProRistretto => [0x2C2525, 0xFFF1F3, 0x72696A, 0xFD6883, 0xF9CC6C, 0xA8A9EB, 0xADDA78, 0x85DACC, 0xFD6883, 0x85DACC, 0x5B5353, 0x85DACC, 0xFFF1F3, 0xA8A9EB, 0xFD6883, 0xFFF1F3, 0xFFF1F3],
        CodeTheme::MonokaiProSpectrum => [0x222222, 0xF7F1FF, 0x69676C, 0xFC618D, 0xFCE566, 0x948AE3, 0x7BD88F, 0x5AD4E6, 0xFC618D, 0x5AD4E6, 0x525053, 0x5AD4E6, 0xF7F1FF, 0x948AE3, 0xFC618D, 0xF7F1FF, 0xF7F1FF],
        CodeTheme::Batman => [0x1B1D1E, 0x6F6F6F, 0x505354, 0x747271, 0xC8BE46, 0xE6DC44, 0x737174, 0xA3A3A6, 0xE6DC44, 0xF4FD22, 0x4D504C, 0xF4FD22, 0x6F6F6F, 0xE6DC44, 0x6F6F6F, 0x6F6F6F, 0xA3A3A6],
        CodeTheme::Afterglow => [0x212121, 0xD0D0D0, 0x787878, 0x9F4E85, 0x7E8E50, 0xAC4142, 0x6C99BB, 0x7DD6CF, 0xAC4142, 0xE5B567, 0x303030, 0xE5B567, 0xD0D0D0, 0xAC4142, 0xD0D0D0, 0xD0D0D0, 0x7DD6CF],
        CodeTheme::Argonaut => [0x0E1019, 0xFFFAF4, 0x868586, 0x9A5FEB, 0x8CE10B, 0xFF000F, 0x008DF8, 0x00D8EB, 0xFF000F, 0xFFB900, 0x002A3B, 0xFFB900, 0xFFFAF4, 0xFF000F, 0xFFFAF4, 0xFFFAF4, 0x00D8EB],
        CodeTheme::Aurora => [0x23262E, 0xFFCA28, 0x91782B, 0xEE5D43, 0x8FD46D, 0xF0266F, 0x03D6B8, 0x03D6B8, 0xF0266F, 0xFFE66D, 0x292E38, 0xFFE66D, 0xFFCA28, 0xF0266F, 0xFFCA28, 0xFFCA28, 0x03D6B8],
        CodeTheme::BelafonteDay => [0xD5CCBA, 0x45373C, 0x5E5252, 0x97522C, 0x858162, 0xBE100E, 0x426A79, 0x5E5252, 0xBE100E, 0x97522C, 0x968C83, 0x426A79, 0x45373C, 0xBE100E, 0x45373C, 0x45373C, 0x45373C],
        CodeTheme::Brogrammer => [0x131313, 0xD6DBE5, 0x74777C, 0x4E5AB7, 0x2DC55E, 0xF81118, 0x2A84D2, 0x1081D6, 0xF81118, 0xECBA0F, 0x1F1F1F, 0xECBA0F, 0xD6DBE5, 0xF81118, 0xD6DBE5, 0xD6DBE5, 0x1081D6],
        CodeTheme::Campbell => [0x0C0C0C, 0xCCCCCC, 0x767676, 0xB4009E, 0x13A10E, 0xC50F1F, 0x3B78FF, 0x3A96DD, 0xC50F1F, 0xC19C00, 0x3C3C3C, 0xC19C00, 0xCCCCCC, 0xC50F1F, 0xCCCCCC, 0xCCCCCC, 0x3A96DD],
        CodeTheme::CobaltNeon => [0x142838, 0x8FF586, 0x528E5F, 0xBA46B2, 0x3BA5FF, 0xFF2320, 0x8FF586, 0x8FF586, 0xFF2320, 0xE9E75C, 0x094FB1, 0xE9E75C, 0x8FF586, 0xFF2320, 0x8FF586, 0x8FF586, 0x8FF586],
        CodeTheme::Melanchoolia => [0x1E1E1E, 0xD4D4D4, 0x8B8B8B, 0xF47590, 0xA1CD5E, 0xF48771, 0x6AB0F3, 0x00BCD4, 0xF48771, 0xE4C877, 0x4C4C4C, 0xE4C877, 0xD4D4D4, 0xF48771, 0xD4D4D4, 0xD4D4D4, 0x00BCD4],
        CodeTheme::AyuMirage => [0x242936, 0xCCCAC2, 0x6E7C8E, 0xFFAD66, 0xD5FF80, 0xDFBFFF, 0xFFD173, 0xFFDFB3, 0x5CCFE6, 0xFFD173, 0x2B4768, 0x73D0FF, 0xCCCAC2, 0xDFBFFF, 0xF29E74, 0xCCCAC2, 0xF28779],
        CodeTheme::CatppuccinFrappe => [0x303446, 0xC6D0F5, 0x949CBB, 0xCA9EE6, 0xA6D189, 0xEF9F76, 0x8CAAEE, 0xF2D5CF, 0x8CAAEE, 0xE5C890, 0x51576D, 0xE5C890, 0xC6D0F5, 0xEF9F76, 0x99D1DB, 0x949CBB, 0x8CAAEE],
        CodeTheme::CatppuccinMacchiato => [0x24273A, 0xCAD3F5, 0x939AB7, 0xC6A0F6, 0xA6DA95, 0xF5A97F, 0x8AADF4, 0xF4DBD6, 0x8AADF4, 0xEED49F, 0x494D64, 0xEED49F, 0xCAD3F5, 0xF5A97F, 0x91D7E3, 0x939AB7, 0x8AADF4],
        CodeTheme::ChallengerDeep => [0x1E1C31, 0xCBE3E7, 0x767676, 0xFF8080, 0xFFE9AA, 0xFFB378, 0xC991E1, 0x95FFA4, 0xFF8080, 0x91DDFF, 0x494E5F, 0x91DDFF, 0xCBE3E7, 0xFFE9AA, 0x63F2F1, 0xCBE3E7, 0xCBE3E7],
    }))
}

/// `part` of the way from `from` to `to`.
pub(crate) fn mix(from: Color, to: Color, part: f32) -> Color {
    let of = |from: f32, to: f32| from + (to - from) * part;
    Color { r: of(from.r, to.r), g: of(from.g, to.g), b: of(from.b, to.b), a: from.a }
}

impl DesignTokens {
    /// Whether the code is on a light ground.
    pub(crate) fn code_is_light(&self) -> bool {
        luminance(self.diff_bg) > LIGHT_GROUND
    }

    /// The colour of a piece of code on an unchanged line: `None` is plain text.
    pub(crate) fn ink(&self, ink: Option<Ink>) -> Color {
        match ink {
            None => self.diff_text,
            Some(Ink::Keyword) => self.code_keyword,
            Some(Ink::Text) => self.code_text,
            Some(Ink::Comment) => self.code_comment,
            Some(Ink::Number) => self.code_number,
            Some(Ink::Directive) => self.code_directive,
            Some(Ink::Call) => self.code_call,
            Some(Ink::Field) => self.code_field,
            Some(Ink::Tag) => self.code_tag,
            Some(Ink::Attribute) => self.code_attribute,
            Some(Ink::Type) => self.code_type,
            Some(Ink::Variable) => self.code_variable,
            Some(Ink::Constant) => self.code_constant,
            Some(Ink::Operator) => self.code_operator,
            Some(Ink::Punctuation) => self.code_punctuation,
        }
    }

    /// The colour of a piece of code on a removed line (`old_side`) or an added one: the theme's
    /// own, or a shade lighter or darker where that would not read on the line's colour.
    pub(crate) fn ink_on(&self, ink: Option<Ink>, old_side: bool) -> Color {
        let at = ink.map_or(0, |ink| 1 + Ink::ALL.iter().position(|one| *one == ink).unwrap_or(0));
        self.change.inks[usize::from(!old_side)][at]
    }

    /// Behind a removed line of a diff (`old_side`: a changed line's old side too) or an added one.
    pub(crate) fn change_line(&self, old_side: bool) -> Color {
        self.change.lines[usize::from(!old_side)]
    }

    /// The edge of such a line, and the line under a changed word: red for what went, green for
    /// what came, a shade that is plain on the line's own colour.
    pub(crate) fn change_edge(&self, old_side: bool) -> Color {
        self.change.edges[usize::from(!old_side)]
    }

    /// How the line under a changed word is drawn, as Settings has it. Its colour is
    /// [`Self::change_edge`]'s, which is not a choice.
    pub(crate) fn word_line(&self) -> core_domain::WordLine {
        self.change.word_line
    }

    /// Mixes the colours of a changed line from `look`: the colour typed for it, or the theme's red
    /// or green, over the code's ground at the strength chosen. Call it once the code has its theme.
    pub(crate) fn tint(&mut self, look: &core_domain::LookChoices) {
        let sides = [
            (look.removed_line_rgb(), self.removed_mark, look.removed_line_strength),
            (look.added_line_rgb(), self.added_mark, look.added_line_strength),
        ];
        let own = Ink::ALL.map(|ink| self.ink(Some(ink)));
        for (at, (typed, mark, strength)) in sides.into_iter().enumerate() {
            let colour = typed.map_or(mark, hex_color);
            let line = mix(self.diff_bg, colour, f32::from(strength.min(100)) / 100.0);
            self.change.lines[at] = line;
            self.change.edges[at] = shade(colour, &[line], GLANCE);
            self.change.inks[at][0] = shade(self.diff_text, &[line], READABLE);
            for (ink, own) in own.iter().enumerate() {
                self.change.inks[at][ink + 1] = shade(*own, &[line], GLANCE);
            }
        }
        self.change.word_line = look.word_line.within();
        let plain = core_domain::LookChoices::default();
        self.change.chosen = (&look.added_line, &look.removed_line, look.added_line_strength, look.removed_line_strength)
            != (&plain.added_line, &plain.removed_line, plain.added_line_strength, plain.removed_line_strength);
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

    /// The title row of one file among several, and under the pointer: steps from the gutter
    /// towards the text, in no change's colour.
    pub(crate) fn file_row(&self, hot: bool) -> Color {
        mix(self.diff_gutter, self.diff_text, if hot { FILE_ROW_HOT } else { FILE_ROW })
    }

    /// The thumb of the code's scroll bar.
    pub(crate) fn code_scroller(&self, hot: bool) -> Color {
        let rest = shade(mix(self.diff_bg, self.diff_text, SCROLLER), &[self.diff_bg, self.diff_gutter], GLANCE);
        if !hot {
            return rest;
        }
        // Towards the text, or past it where the text is no brighter than the thumb (Batman's grey).
        let towards = mix(rest, self.diff_text, SCROLLER_HOT);
        if contrast(towards, self.diff_bg) > contrast(rest, self.diff_bg) {
            towards
        } else {
            mix(rest, if self.code_is_light() { Color::BLACK } else { Color::WHITE }, SCROLLER_HOT)
        }
    }

    /// Put `theme`'s colours on the code. `AsWindow` leaves it as the window's theme has it.
    pub(crate) fn wear(&mut self, theme: CodeTheme) {
        let Some(editor) = colours(theme) else { return };
        self.code_theme = theme;
        let ground = hex_color(editor.ground);
        self.diff_bg = ground;
        let text = hex_color(editor.text);
        self.diff_text = text;
        self.code_keyword = hex_color(editor.keyword);
        self.code_text = hex_color(editor.string);
        self.code_comment = hex_color(editor.comment);
        self.code_number = hex_color(editor.number);
        self.code_directive = hex_color(editor.directive);
        self.code_call = hex_color(editor.call);
        self.code_field = hex_color(editor.field);
        self.code_tag = hex_color(editor.tag);
        self.code_attribute = hex_color(editor.attribute);
        self.code_type = hex_color(editor.type_name);
        self.code_variable = hex_color(editor.variable);
        self.code_constant = hex_color(editor.constant);
        self.code_operator = hex_color(editor.operator);
        self.code_punctuation = hex_color(editor.punctuation);
        let inks = Ink::ALL.map(|ink| self.ink(Some(ink)));

        let [added, changed, removed] =
            CHANGE_INKS.map(|(light, dark)| hex_color(if self.code_is_light() { light } else { dark }));
        let washes = |part: f32| [mix(ground, added, part), mix(ground, changed, part), mix(ground, removed, part)];
        let reads = |ink: Color, grounds: &[Color]| grounds.iter().all(|ground| contrast(ink, *ground) >= GLANCE);
        // The theme's colours are its own, the washes are ours: a wash gives way to a colour that
        // would not read on it. One too faint for any wash (a comment, often) does not count.
        let mut part = LINE_WASH;
        while part > LEAST_LINE_WASH
            && inks.iter().any(|ink| reads(*ink, &washes(LEAST_LINE_WASH)) && !reads(*ink, &washes(part)))
        {
            part -= LINE_STEP;
        }
        let part = part.max(LEAST_LINE_WASH);
        [self.added_bg, self.modified_bg, self.removed_line_bg] = washes(part);
        let lines = [self.added_bg, self.modified_bg, self.removed_line_bg];
        let text_on_change = shade(text, &lines, READABLE);
        // As strong as the text allows.
        let word = |ink: Color| {
            let mut word_part = WORD_WASH;
            while word_part > part + WORD_OVER_LINE && contrast(text_on_change, mix(ground, ink, word_part)) < READABLE {
                word_part -= WASH_STEP;
            }
            mix(ground, ink, word_part)
        };
        self.added_word_bg = word(added);
        self.modified_word_bg = word(changed);
        self.removed_word_bg = word(removed);

        self.diff_gutter = mix(ground, text, GUTTER);
        self.diff_filler = mix(ground, text, FILLER);
        let plain = [ground, self.diff_gutter];
        self.diff_quiet = shade(mix(ground, text, QUIET), &plain, READABLE);
        self.diff_number = shade(mix(ground, text, NUMBER), &plain, GLANCE);
        self.diff_number_changed =
            shade(mix(ground, text, NUMBER_CHANGED), &[self.diff_gutter, self.added_bg, self.modified_bg], GLANCE);
        let marked = [self.diff_gutter];
        let mark = |ink: Color| shade(ink, &marked, GLANCE);
        self.added_mark = mark(added);
        self.modified_mark = mark(changed);
        self.removed_mark = mark(removed);
    }
}

#[cfg(test)]
mod tests {
    use super::colours;
    use crate::code_colours::Ink;
    use crate::theme::{hex_color, DesignTokens};
    use crate::themes::contrast;
    use core_domain::{CodeTheme, LookChoices, ThemeChoice};
    use iced::Color;

    /// `code_theme` on a window of `theme`, which must be of its side.
    fn tokens(theme: ThemeChoice, code_theme: CodeTheme) -> DesignTokens {
        let light = matches!(theme, ThemeChoice::Light | ThemeChoice::WarmLight);
        DesignTokens::for_look(&LookChoices { theme, ..Default::default() }.with_code_theme(light, code_theme), false)
    }

    /// `code_theme` on a window it fits.
    fn worn(code_theme: CodeTheme) -> DesignTokens {
        tokens(if code_theme.is_light() == Some(true) { ThemeChoice::Light } else { ThemeChoice::Dark }, code_theme)
    }

    #[test]
    fn a_code_theme_colours_the_code_and_leaves_the_window() {
        let plain = tokens(ThemeChoice::Slate, CodeTheme::AsWindow);
        let worn = tokens(ThemeChoice::Slate, CodeTheme::Dracula);
        assert_eq!(worn.diff_bg, hex_color(0x282A36));
        assert_eq!(worn.diff_text, hex_color(0xF8F8F2));
        assert_eq!(worn.code_theme, CodeTheme::Dracula);
        assert_eq!((worn.bg_app, worn.text_primary), (plain.bg_app, plain.text_primary));
        assert_ne!(worn.added_bg, plain.added_bg);
        assert_eq!(tokens(ThemeChoice::WarmLight, CodeTheme::VsLight).diff_bg, Color::WHITE);
    }

    #[test]
    fn a_window_wears_only_a_code_theme_of_its_side() {
        let look = LookChoices::default().with_code_theme(false, CodeTheme::Dracula).with_code_theme(true, CodeTheme::OneLight);
        let on = |theme: ThemeChoice, system_light: bool| DesignTokens::for_look(&LookChoices { theme, ..look.clone() }, system_light).code_theme;
        for dark in [ThemeChoice::Dark, ThemeChoice::Slate, ThemeChoice::Smoke] {
            assert_eq!(on(dark, false), CodeTheme::Dracula, "{dark:?}");
        }
        for light in [ThemeChoice::Light, ThemeChoice::WarmLight] {
            assert_eq!(on(light, false), CodeTheme::OneLight, "{light:?}");
        }
        assert_eq!(on(ThemeChoice::System, false), CodeTheme::Dracula);
        assert_eq!(on(ThemeChoice::System, true), CodeTheme::OneLight, "and back again, each kept");
        for theme in &CodeTheme::ALL[1..] {
            let light = worn(*theme).code_is_light();
            assert_eq!(theme.is_light(), Some(light), "{theme:?} is listed on the side its ground is of");
        }
    }

    #[test]
    fn on_an_unchanged_line_every_colour_is_the_themes_own() {
        for theme in &CodeTheme::ALL[1..] {
            let (t, own) = (worn(*theme), colours(*theme).expect("colours"));
            let drawn = [None, Some(Ink::Keyword), Some(Ink::Text), Some(Ink::Comment), Some(Ink::Type), Some(Ink::Variable), Some(Ink::Operator)]
                .map(|ink| t.ink(ink));
            let theirs = [own.text, own.keyword, own.string, own.comment, own.type_name, own.variable, own.operator].map(hex_color);
            assert_eq!(drawn, theirs, "{theme:?}");
            assert_eq!(t.diff_bg, hex_color(own.ground), "{theme:?}");
        }
        // The pink Monokai is known by, not a paler one.
        assert_eq!(worn(CodeTheme::Monokai).code_keyword, hex_color(0xF92672));
    }

    /// Every window theme with every code theme of its side.
    fn every_look() -> Vec<(ThemeChoice, CodeTheme)> {
        let windows = [ThemeChoice::Dark, ThemeChoice::Slate, ThemeChoice::Smoke, ThemeChoice::Light, ThemeChoice::WarmLight];
        windows
            .into_iter()
            .chain(ThemeChoice::DARK_GREYS)
            .flat_map(|window| CodeTheme::ALL.map(|theme| (window, theme)))
            .filter(|(window, theme)| {
                let light = matches!(window, ThemeChoice::Light | ThemeChoice::WarmLight);
                theme.is_light().is_none_or(|of| of == light)
            })
            .collect()
    }

    #[test]
    fn code_reads_on_a_red_and_on_a_green_line_at_any_strength_in_every_theme() {
        let mut faint = Vec::new();
        for (window, theme) in every_look() {
            let light = matches!(window, ThemeChoice::Light | ThemeChoice::WarmLight);
            for strength in [0, 20, 50, 80, 100] {
                let look = LookChoices { theme: window, added_line_strength: strength, removed_line_strength: strength, ..Default::default() };
                let t = DesignTokens::for_look(&look.with_code_theme(light, theme), false);
                for old_side in [true, false] {
                    let line = t.change_line(old_side);
                    let mut check = |what: &str, ink: Color, least: f32| {
                        let has = contrast(ink, line);
                        if has < least {
                            faint.push(format!("{window:?} {theme:?} at {strength}, old {old_side}: {what} {has:.2}, wanted {least}"));
                        }
                    };
                    // The complaint this answers: a red or pink word on a removed line's red.
                    // The text may be no better than the theme has it on its own ground.
                    check("text", t.ink_on(None, old_side), contrast(t.ink(None), t.diff_bg).min(4.5) - 0.01);
                    for ink in Ink::ALL {
                        check(&format!("{ink:?}"), t.ink_on(Some(ink), old_side), contrast(t.ink(Some(ink)), t.diff_bg).min(3.0) - 0.01);
                    }
                    check("edge", t.change_edge(old_side), 2.99);
                }
            }
        }
        assert!(faint.is_empty(), "{} are faint:\n{}", faint.len(), faint[..faint.len().min(40)].join("\n"));
    }

    #[test]
    fn a_changed_line_is_the_themes_red_or_green_at_half_strength_until_another_is_chosen() {
        for (window, theme) in every_look() {
            let light = matches!(window, ThemeChoice::Light | ThemeChoice::WarmLight);
            let t = DesignTokens::for_look(&LookChoices { theme: window, ..Default::default() }.with_code_theme(light, theme), false);
            let lean = |colour: Color| (colour.r - t.diff_bg.r, colour.g - t.diff_bg.g, colour.b - t.diff_bg.b);
            assert!(matches!(lean(t.change_line(true)), (r, g, b) if r > g && r > b), "{window:?} {theme:?}: what went is red");
            assert!(matches!(lean(t.change_line(false)), (r, g, b) if g > r && g > b), "{window:?} {theme:?}: what came is green");
            assert_eq!(t.change_line(false), super::mix(t.diff_bg, t.added_mark, 0.5), "{window:?} {theme:?}");
            assert!(contrast(t.change_line(true), t.diff_bg) >= 1.5, "{window:?} {theme:?}: plain to see");
            assert!(!t.change.chosen);
        }
    }

    #[test]
    fn a_colour_and_a_strength_chosen_in_settings_are_the_lines() {
        let look = LookChoices { added_line: "0000FF".into(), added_line_strength: 100, removed_line_strength: 0, ..Default::default() };
        let t = DesignTokens::for_look(&look, false);
        assert_eq!(t.change_line(false), hex_color(0x0000FF), "all of the colour typed");
        assert_eq!(t.change_line(true), t.diff_bg, "none of the red");
        assert_eq!(t.ink_on(Some(Ink::Keyword), true), t.ink(Some(Ink::Keyword)), "on no colour the code is the theme's own");
        assert!(contrast(t.ink_on(None, false), hex_color(0x0000FF)) >= 4.5);
        assert!(t.change.chosen);
        // Half a colour is the theme's until it is whole.
        let half = DesignTokens::for_look(&LookChoices { added_line: "00F".into(), ..Default::default() }, false);
        assert_eq!(half.change_line(false), DesignTokens::deep_focus().change_line(false));
        // The Diff window has them, in Dark too once one is chosen; the merge window keeps its own.
        let sent = t.window_colours();
        assert_eq!(sent["diff_added_line"], "#0000ff");
        assert_eq!(sent["diff_removed_line"], crate::themes::css_hex(t.diff_bg));
        assert_eq!(sent["added_line"], crate::themes::css_hex(t.added_bg));
        assert!(DesignTokens::deep_focus().window_colours().is_empty());
        println!("dark defaults: {} {}", crate::themes::css_hex(DesignTokens::deep_focus().change_line(false)), crate::themes::css_hex(DesignTokens::deep_focus().change_line(true)));
    }

    #[test]
    fn the_line_under_a_changed_word_is_as_settings_has_it_and_keeps_the_changes_colour() {
        use core_domain::{WordLine, WordLineStyle};
        let plain = DesignTokens::deep_focus();
        assert_eq!(plain.word_line(), WordLine::default(), "two pixels, whole, all of the colour: as before it was a choice");
        let chosen = WordLine { width: 1, style: WordLineStyle::Dotted, strength: 40 };
        let t = DesignTokens::for_look(&LookChoices { word_line: chosen, ..Default::default() }, false);
        assert_eq!(t.word_line(), chosen);
        assert_eq!((t.change_edge(true), t.change_edge(false)), (plain.change_edge(true), plain.change_edge(false)), "the colour is not a choice");
        assert_eq!(t.window_colours(), plain.window_colours(), "and no colour sent to a window changes");
    }

    #[test]
    fn the_scroll_thumb_stands_out_from_what_is_behind_it() {
        for theme in CodeTheme::ALL {
            for window in [ThemeChoice::Dark, ThemeChoice::Slate, ThemeChoice::Smoke, ThemeChoice::Light, ThemeChoice::WarmLight] {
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
            let t = worn(*theme);
            let washes = [t.diff_bg, t.added_bg, t.modified_bg, t.removed_line_bg];
            for (at, one) in washes.iter().enumerate() {
                for other in &washes[at + 1..] {
                    assert_ne!(one, other, "{theme:?}");
                }
            }
            // Measured from the ground: on Night Owl's deep blue even a red wash has more blue in it.
            // (On a light ground a wash takes colour away, and least of its own.)
            let ground = t.diff_bg;
            let towards = |wash: Color, of: fn(Color) -> f32| of(wash) - of(ground);
            type Part = fn(Color) -> f32;
            let [red, green, blue]: [Part; 3] = [|c| c.r, |c| c.g, |c| c.b];
            let most = |wash: Color, own: fn(Color) -> f32, others: [fn(Color) -> f32; 2]| {
                others.iter().all(|other| towards(wash, own) > towards(wash, *other))
            };
            // A wash that gave way to the theme's colours is still plain to see.
            let far = |wash: Color| [red, green, blue].iter().map(|of| towards(wash, *of).abs()).fold(0.0, f32::max);
            for wash in [t.added_bg, t.modified_bg, t.removed_line_bg] {
                assert!(far(wash) >= 0.04, "{theme:?}: a wash {:.3} from the ground", far(wash));
            }
            assert!(most(t.added_bg, green, [red, blue]), "{theme:?}: added is green");
            assert!(most(t.removed_line_bg, red, [green, blue]), "{theme:?}: removed is red");
            assert!(towards(t.modified_bg, blue) > towards(t.modified_bg, red), "{theme:?}: changed is blue");
        }
    }

    #[test]
    fn a_terminal_scheme_colours_code_with_its_own_colours() {
        let own = worn(CodeTheme::Melanchoolia);
        assert_eq!((own.diff_bg, own.diff_text), (hex_color(0x1E1E1E), hex_color(0xD4D4D4)));
        assert_eq!((own.code_keyword, own.code_text, own.code_call), (hex_color(0xF47590), hex_color(0xA1CD5E), hex_color(0x6AB0F3)));
        let octagon = worn(CodeTheme::MonokaiProOctagon);
        assert_eq!((octagon.diff_bg, octagon.code_keyword, octagon.code_text), (hex_color(0x282A3A), hex_color(0xFF657A), hex_color(0xFFD76D)));
        assert!(worn(CodeTheme::BelafonteDay).code_is_light());
    }

    #[test]
    fn the_diff_window_wears_it_whatever_the_windows_theme() {
        assert!(tokens(ThemeChoice::Dark, CodeTheme::AsWindow).window_colours().is_empty());
        let names: Vec<String> = tokens(ThemeChoice::Light, CodeTheme::AsWindow).window_colours().into_keys().collect();
        for window in [ThemeChoice::Dark, ThemeChoice::Smoke] {
            let sent = tokens(window, CodeTheme::Monokai).window_colours();
            assert_eq!(sent.keys().cloned().collect::<Vec<_>>(), names, "every colour, so none is left from another theme");
            assert_eq!(sent["editor_background"], "#272822");
            assert_eq!(sent["selection"], "#575a5a");
            assert_eq!(sent["keyword"], "#f92672", "the theme's own pink");
            assert_eq!(sent["type_name"], "#a6e22e", "a class is green in Monokai");
            let ground = |name: &str| hex_color(u32::from_str_radix(&sent[name][1..], 16).expect("a colour"));
            assert!(contrast(ground("text"), ground("file_list")) >= 4.5, "the file list is the theme's too");
            assert!(contrast(ground("text"), ground("hover")) >= 4.5);
        }
    }
}

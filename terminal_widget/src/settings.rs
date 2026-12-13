use crate::ColorPalette;
use iced::font::{Style, Weight};
use iced::Font;

#[cfg(target_os = "windows")]
const DEFAULT_SHELL: &str = "wsl.exe";

#[cfg(not(target_os = "windows"))]
const DEFAULT_SHELL: &str = "/bin/bash";

#[derive(Default, Clone)]
pub struct Settings {
    pub font: FontSettings,
    pub theme: ThemeSettings,
    pub backend: BackendSettings,
}

#[derive(Debug, Clone)]
pub struct BackendSettings {
    pub program: String,
    pub args: Vec<String>,
    /// GitCthulhu: the folder the shell starts in; the app's own folder when `None`.
    pub working_directory: Option<std::path::PathBuf>,
}

impl Default for BackendSettings {
    fn default() -> Self {
        Self {
            program: DEFAULT_SHELL.to_string(),
            args: vec![],
            working_directory: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FontSettings {
    pub size: f32,
    pub scale_factor: f32,
    pub font_type: Font,
    /// The same family for bold, italic and both. A family without one gives its regular face:
    /// asked for a face it lacks, the text engine draws another font.
    pub bold: Font,
    pub italic: Font,
    pub bold_italic: Font,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            size: 14.0,
            scale_factor: 1.3,
            font_type: Font::MONOSPACE,
            bold: Font { weight: Weight::Bold, ..Font::MONOSPACE },
            italic: Font { style: Style::Italic, ..Font::MONOSPACE },
            bold_italic: Font { weight: Weight::Bold, style: Style::Italic, ..Font::MONOSPACE },
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct ThemeSettings {
    pub color_pallete: Box<ColorPalette>,
}

impl ThemeSettings {
    pub fn new(color_pallete: Box<ColorPalette>) -> Self {
        Self { color_pallete }
    }
}

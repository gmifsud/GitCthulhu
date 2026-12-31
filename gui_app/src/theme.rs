use crate::commit_graph::LANE_COLOURS;
use crate::worktree_ink::WORKTREE_COLOURS;
use iced::{Color, Shadow, Vector};

/// Corner radii in pixels, named for what the corner belongs to rather than for its size, so
/// two roles that share a value today can part later without hunting literals. iced clamps a
/// radius to half the shorter side, which is what makes `capsule` a full pill at any height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Radii {
    /// Docked surfaces that meet the window's edge or a neighbour: panes, rails, bars, banners.
    pub pane: f32,
    /// A workspace pane: a card with its own border, apart from its neighbours.
    pub card: f32,
    /// A cell joined to its neighbours (the buttons of a segmented control), or a field inside a
    /// shell that already draws the outline.
    pub joined: f32,
    /// Small bordered labels: ref pills and their "+n" chip, worktree tags, the CONFLICT label,
    /// a search field's scope chip, check boxes.
    pub tag: f32,
    /// The hover or selection fill of a dense list row, and quiet borderless buttons in a row.
    pub row: f32,
    /// An item that stands on its own in a list: a context-menu item (inset from the panel's
    /// edge), a repository, a worktree.
    pub item: f32,
    /// Buttons, text fields, pick lists, a segmented control's outline, notices.
    pub control: f32,
    /// Hover tips.
    pub tooltip: f32,
    /// Worktree tabs and the controls that sit with them in the strip.
    pub tab: f32,
    /// The header badge and a repository's initial tile.
    pub tile: f32,
    /// Floating lists and sheets: context menus, the palette, the branch popup, the shortcut
    /// and lost-stash sheets.
    pub popup: f32,
    /// Cards over a scrim: confirms, the branch, clone and worktree forms, Settings, Compare,
    /// and the loading cover.
    pub dialog: f32,
    /// A full pill: the branch chip, filter chips, count badges.
    pub capsule: f32,
}

/// Shadows, by what casts them. Everything else is bordered, never shadowed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shadows {
    /// Under whatever floats over the app: menus, the palette, popups, sheets and dialogs.
    pub popup: Shadow,
    /// Cast sideways by the Repositories column while it slides over the app from the left.
    pub drawer: Shadow,
}

/// Gaps and insets in pixels, named by where they go (the names `design/system/tokens.json`
/// uses). Composite paddings stay with their components.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spacing {
    /// Between workspace panes; between tabs in the strip; a tip's gap under its control.
    pub pane_gap: f32,
    /// Between commands in a toolbar; between a glyph and its label.
    pub control_gap: f32,
    /// Between clusters in the header; between dialog buttons.
    pub cluster_gap: f32,
    /// Between history columns; between fields in a picker row.
    pub column_gap: f32,
    /// Horizontal inset of the header rows and the status bar; between dialog rows.
    pub bar_inset: f32,
    /// One level of indent in the Explorer and Changes trees.
    pub tree_indent: f32,
    /// Padding inside a dialog card.
    pub dialog_inset: f32,
    /// Between a popup's edge and its items, so an item's rounded fill clears the panel's
    /// corners: `radius.popup - popup_inset` is `radius.item`, and the corners stay concentric.
    pub popup_inset: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct DesignTokens {
    /// Which theme these are: never `System`, but the one it stands for.
    pub theme: core_domain::ThemeChoice,
    /// Whose colours the code has. [`Self::wear`] puts them on.
    pub code_theme: core_domain::CodeTheme,
    pub bg_app: Color,
    pub bg_sidebar: Color,
    pub bg_chrome: Color,
    pub bg_raised: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub border: Color,
    pub accent_primary: Color,
    /// Text and icons on an accent fill.
    pub on_accent: Color,
    pub chip: Color,
    pub chip_border: Color,
    pub added: Color,
    pub removed: Color,
    /// Solid dark wash behind added lines (opaque — not a translucent overlay).
    pub added_bg: Color,
    /// Solid dark wash behind something that failed.
    pub removed_bg: Color,
    /// File-status ink, after the JetBrains changes view: modified, added, deleted,
    /// unversioned, renamed, conflicted.
    pub vcs_modified: Color,
    pub vcs_added: Color,
    pub vcs_deleted: Color,
    pub vcs_untracked: Color,
    pub vcs_renamed: Color,
    pub vcs_conflicted: Color,
    /// Wash behind a changed line pair in the side-by-side diff (modified, not added or removed).
    pub modified_bg: Color,
    /// Stronger wash behind the changed words inside a modified line.
    pub modified_word_bg: Color,
    pub added_word_bg: Color,
    pub removed_word_bg: Color,
    /// The diff, in the colours of the Diff window: behind its text, its gutters and folds, and
    /// the side of a row that has no line.
    pub diff_bg: Color,
    pub diff_gutter: Color,
    pub diff_filler: Color,
    pub diff_text: Color,
    /// What a fold and the head over each side say.
    pub diff_quiet: Color,
    pub diff_number: Color,
    pub diff_number_changed: Color,
    pub removed_line_bg: Color,
    /// The code in a diff, as the Diff window has it.
    pub code_keyword: Color,
    pub code_text: Color,
    pub code_comment: Color,
    pub code_number: Color,
    pub code_directive: Color,
    pub code_call: Color,
    pub code_field: Color,
    pub code_tag: Color,
    pub code_attribute: Color,
    pub code_type: Color,
    pub code_variable: Color,
    pub code_constant: Color,
    pub code_operator: Color,
    pub code_punctuation: Color,
    /// The colours of an added and a removed line of a diff. Read them through `change_line`,
    /// `change_edge` and `ink_on`.
    pub change: crate::code_themes::ChangeColours,
    /// The marks beside the scrollbar.
    pub added_mark: Color,
    pub modified_mark: Color,
    pub removed_mark: Color,
    /// Commits on the upstream not here (↓). Not green or red: those mean added and
    /// removed lines, which a commit count is not.
    pub incoming: Color,
    /// Commits here not yet on the upstream (↑).
    pub outgoing: Color,
    /// How much of each is behind such a commit's row or card in the graph, from 0 to 1.
    /// [`Self::flows`] sets them from what Settings holds.
    pub incoming_wash: f32,
    pub outgoing_wash: f32,
    /// The worktrees' colours, and those of the graph's lanes.
    pub worktrees: [Color; WORKTREE_COLOURS.len()],
    pub lanes: [Color; LANE_COLOURS.len()],
    pub radius: Radii,
    pub shadow: Shadows,
    pub space: Spacing,
}

impl DesignTokens {
    /// Deep charcoal shell, ember accent — tuned for a local Git client that
    /// spends most of its life on history and staging, not marketing chrome.
    pub(crate) fn deep_focus() -> Self {
        let mut tokens = Self::deep_focus_untinted();
        tokens.tint(&core_domain::LookChoices::default());
        tokens.flows(&core_domain::LookChoices::default());
        tokens
    }

    /// [`Self::deep_focus`] before a changed line has its colours, which are mixed from the rest.
    pub(crate) fn deep_focus_untinted() -> Self {
        Self {
            theme: core_domain::ThemeChoice::Dark,
            code_theme: core_domain::CodeTheme::AsWindow,
            bg_app: hex_color(0x0D0D0F),
            bg_sidebar: hex_color(0x111214),
            bg_chrome: hex_color(0x151619),
            bg_raised: hex_color(0x1A1B1E),
            text_primary: hex_color(0xF4F4F5),
            text_secondary: hex_color(0xC8C8CC),
            // Wireframe `--quiet`: scannable labels and glyphs, not wallpaper grey.
            text_muted: hex_color(0x8A8A8A),
            border: hex_color(0x2D2D30),
            accent_primary: hex_color(0xF27D26),
            on_accent: Color::BLACK,
            chip: hex_color(0x232429),
            chip_border: hex_color(0x3A3B40),
            // Diff ink: bright enough to read on the solid washes below.
            added: hex_color(0x7EE787),
            removed: hex_color(0xFFA198),
            added_bg: hex_color(0x294436),
            removed_bg: hex_color(0x3B1719),
            vcs_modified: hex_color(0x70AEFF),
            vcs_added: hex_color(0x73BD79),
            vcs_deleted: hex_color(0x8C8C8C),
            vcs_untracked: hex_color(0xD1675A),
            vcs_renamed: hex_color(0x6BC1C1),
            vcs_conflicted: hex_color(0xF75464),
            modified_bg: hex_color(0x2A3A55),
            modified_word_bg: hex_color(0x3D5A8A),
            added_word_bg: hex_color(0x3E6B4B),
            removed_word_bg: hex_color(0x6E373C),
            diff_bg: hex_color(0x1E1F22),
            // Darker than the code, so the code is the lit part of the pane.
            diff_gutter: hex_color(0x17181A),
            diff_filler: hex_color(0x1A1B1E),
            diff_text: hex_color(0xBCBEC4),
            diff_quiet: hex_color(0x9DA0A8),
            diff_number: hex_color(0x4B5059),
            diff_number_changed: hex_color(0xA1A3AB),
            removed_line_bg: hex_color(0x4A2B2E),
            code_keyword: hex_color(0xCF8E6D),
            code_text: hex_color(0x6AAB73),
            code_comment: hex_color(0x7A7E85),
            code_number: hex_color(0x2AACB8),
            code_directive: hex_color(0xB3AE60),
            code_call: hex_color(0x56A8F5),
            code_field: hex_color(0xC77DBB),
            code_tag: hex_color(0xD5B778),
            code_attribute: hex_color(0xBABABA),
            code_type: hex_color(0x5FBFB0),
            code_variable: hex_color(0xBCBEC4),
            code_constant: hex_color(0xC77DBB),
            code_operator: hex_color(0xBCBEC4),
            code_punctuation: hex_color(0xBCBEC4),
            change: crate::code_themes::ChangeColours::UNSET,
            added_mark: hex_color(0x5FB865),
            modified_mark: hex_color(0x5A8DD6),
            removed_mark: hex_color(0xE06C66),
            // Incoming is blue and outgoing violet wherever a count is written. Not green or
            // red: those are added and removed lines.
            incoming: hex_color(0x6CB6FF),
            outgoing: hex_color(0xC4A0FF),
            incoming_wash: 0.0,
            outgoing_wash: 0.0,
            worktrees: WORKTREE_COLOURS.map(hex_color),
            lanes: LANE_COLOURS.map(hex_color),
            radius: Radii {
                pane: 0.0,
                card: 8.0,
                joined: 0.0,
                tag: 5.0,
                row: 3.0,
                item: 4.0,
                control: 6.0,
                tooltip: 4.0,
                tab: 5.0,
                tile: 5.0,
                popup: 8.0,
                dialog: 8.0,
                capsule: 999.0,
            },
            shadow: Shadows {
                popup: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.5),
                    offset: Vector::new(0.0, 6.0),
                    blur_radius: 18.0,
                },
                drawer: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.5),
                    offset: Vector::new(4.0, 0.0),
                    blur_radius: 16.0,
                },
            },
            space: Spacing {
                pane_gap: 4.0,
                control_gap: 6.0,
                cluster_gap: 8.0,
                column_gap: 10.0,
                bar_inset: 12.0,
                tree_indent: 14.0,
                dialog_inset: 20.0,
                popup_inset: 4.0,
            },
        }
    }
}

pub(crate) fn hex_color(hex: u32) -> Color {
    Color::from_rgb(
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
    )
}

impl DesignTokens {
    /// Ink for a changed file's name.
    pub(crate) fn change_ink(&self, kind: core_domain::ChangeKind) -> Color {
        use core_domain::ChangeKind;
        match kind {
            ChangeKind::Added => self.vcs_added,
            ChangeKind::Modified => self.vcs_modified,
            ChangeKind::Deleted => self.vcs_deleted,
            ChangeKind::Renamed => self.vcs_renamed,
            ChangeKind::Conflicted => self.vcs_conflicted,
            ChangeKind::Untracked => self.vcs_untracked,
        }
    }
}

impl DesignTokens {
    /// The ink of a workspace chip's icon. Never `accent_primary`, which means "selected".
    pub(crate) fn set_colour(&self, colour: core_domain::SetColour) -> Color {
        use core_domain::SetColour;
        let ink = hex_color(match colour {
            SetColour::Violet => 0xC4A1FF,
            SetColour::Gold => 0xE5B94B,
            SetColour::Teal => 0x6BC1C1,
            SetColour::Blue => 0x70AEFF,
            SetColour::Green => 0x7EE787,
            SetColour::Pink => 0xF472B6,
            SetColour::Coral => 0xFFA198,
        });
        crate::themes::readable(ink, self.bg_raised)
    }
}

#[cfg(test)]
mod tests {
    use super::DesignTokens;

    #[test]
    fn an_item_inset_in_a_popup_keeps_its_corners_concentric() {
        let tokens = DesignTokens::deep_focus();
        assert_eq!(tokens.radius.item, tokens.radius.popup - tokens.space.popup_inset);
    }

    #[test]
    fn menus_and_dialogs_share_the_lifted_corner_and_the_popup_shadow() {
        let tokens = DesignTokens::deep_focus();
        assert_eq!(tokens.radius.popup, 8.0);
        assert_eq!(tokens.radius.dialog, tokens.radius.popup);
        assert!(tokens.shadow.popup.blur_radius > 0.0);
    }

    /// WCAG contrast ratio of two opaque colours.
    fn contrast(a: iced::Color, b: iced::Color) -> f32 {
        let linear = |channel: f32| {
            if channel <= 0.03928 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        let luminance = |c: iced::Color| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn workspace_colours_read_on_a_chip() {
        let tokens = DesignTokens::deep_focus();
        for colour in core_domain::SetColour::ALL {
            let ink = tokens.set_colour(colour);
            for (ground, name) in [(tokens.chip, "chip"), (tokens.bg_raised, "bg_raised")] {
                let ratio = contrast(ink, ground);
                assert!(ratio >= 3.0, "{colour:?} is {ratio:.2}:1 on {name}");
            }
            assert_ne!(ink, tokens.accent_primary, "{colour:?} must not look selected");
        }
    }
}

//! The Compare window. For a conflicted file it is the conflict view: yours against theirs,
//! with buttons to take a side. For any other file it compares the working tree, or any
//! revision, with any other revision.

use crate::app::{GitApp, Message};
use crate::compare::{self, CompareSide, CompareState, MergeTool};
use crate::icons::Icon;
use crate::theme::DesignTokens;
use core_domain::ConflictSide;
use crate::palette::PalettePurpose;
use iced::widget::{button, column, container, horizontal_space, row, scrollable, text, text_input, tooltip, Space};

use crate::diff_select::Surface;
use iced::{Alignment, Background, Border, Element, Length, Shadow, Theme};

use super::chrome::{accent_button, command_button, field_style, glyph, labelled_button, Reading};

/// Lines drawn before "show more" would be needed. Compare has no paging, so draw plenty.
const SIDE_WIDTH_LABEL: f32 = 44.0;

pub(super) fn compare_window<'a>(
    app: &'a GitApp,
    state: &'a CompareState,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let session = app.sessions.iter().find(|session| session.path == state.session_path);
    let status = session.and_then(|session| session.state.current_status.as_ref());
    let conflicted = compare::is_conflicted(status, &state.path);
    let rebase = status.and_then(|status| status.rebase.as_ref());

    let mut title = row![
        glyph(Icon::Compare, reading.size + 2.0, tokens.accent_primary, &reading),
        text(if conflicted { "Resolve conflict" } else { "Compare" })
            .font(crate::appearance::weighted(reading.font, iced::font::Weight::Semibold))
            .size(reading.size + 3.0)
            .style(move |_| text::Style { color: Some(tokens.text_primary) }),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if conflicted {
        title = title.push(pill("CONFLICT", tokens, reading));
    }
    let head = row![
        title,
        horizontal_space(),
        command_button(
            if app.diff_split { "Unified" } else { "Side by side" },
            Message::ToggleDiffSplit,
            true,
            tokens,
            reading,
        ),
        command_button(
            crate::context_menu::FILE_HISTORY_LABEL,
            Message::FileHistory(crate::file_history::FileHistoryMessage::Open { path: state.path.clone(), from: None }),
            !state.path.is_empty(),
            tokens,
            reading,
        ),
        command_button("Close", Message::CloseCompare, true, tokens, reading),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let file_row = row![
        label("File", tokens, reading),
        text_input("path/to/file", &state.path)
            .font(reading.mono)
            .size(reading.mono_size)
            .padding([4, 8])
            .on_input(Message::ComparePathChanged)
            .on_submit(Message::ComparePathSubmitted)
            .style(field_style(tokens))
            .width(Length::Fill),
        container(finder("Find a changed file…  Ctrl+P", PalettePurpose::CompareFile, tokens, reading))
            .width(Length::Fixed(280.0)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let sides = row![
        side_picker(true, state.left.title(rebase), &state.left_draft, tokens, reading),
        button(glyph(Icon::SwitchBranch, reading.size + 1.0, tokens.text_secondary, &reading))
            .padding([4, 8])
            .on_press(Message::CompareSwap)
            .style(move |_theme, status| {
                let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(Background::Color(if hot { tokens.border } else { tokens.bg_app })),
                    text_color: tokens.text_primary,
                    border: Border {
                        color: tokens.border,
                        width: 1.0,
                        radius: tokens.radius.control.into(),
                    },
                    shadow: Shadow::default(),
                }
            }),
        side_picker(false, state.right.title(rebase), &state.right_draft, tokens, reading),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let mut card = column![head, file_row, sides].spacing(12);
    if conflicted {
        card = card.push(conflict_actions(&state.path, rebase, &state.merge_tool, tokens, reading));
    }
    card = card.push(column_titles(state, rebase, tokens, reading));
    card = card.push(body(app, state, tokens, reading));

    container(
        container(card.padding(18).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme: &Theme| container::Style {
                background: Some(Background::Color(tokens.bg_sidebar)),
                text_color: Some(tokens.text_primary),
                border: Border {
                    color: tokens.border,
                    width: 1.0,
                    radius: tokens.radius.dialog.into(),
                },
                shadow: tokens.shadow.popup,
            }),
    )
    .padding(28)
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(iced::Color { a: 0.75, ..tokens.bg_app })),
        ..container::Style::default()
    })
    .into()
}

fn label<'a>(value: &'a str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(
        text(value)
            .font(reading.font)
            .size(reading.size)
            .style(move |_| text::Style { color: Some(tokens.text_muted) }),
    )
    .width(Length::Fixed(SIDE_WIDTH_LABEL))
    .into()
}

fn pill<'a>(value: &'a str, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(
        text(value)
            .font(reading.font)
            .size(crate::appearance::step_down(reading.size, 3.0, 9.0))
            .style(|_| text::Style { color: Some(iced::Color::BLACK) }),
    )
    .padding([1, 6])
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.removed)),
        border: Border {
            radius: tokens.radius.tag.into(),
            ..Border::default()
        },
        ..container::Style::default()
    })
    .into()
}

/// One side: what it shows now, on a button that opens the palette to pick another (the
/// working tree, HEAD, stages, branches, tags and loaded commits, ranked as Ctrl+P ranks
/// them), and a field for any other commit or ref (applied with Enter).
fn side_picker<'a>(
    left: bool,
    current: String,
    draft: &str,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let picker = finder(current, PalettePurpose::CompareSide { left }, tokens, reading);
    let typed = text_input("or type a commit, branch or tag ↵", draft)
        .font(reading.mono)
        .size(reading.mono_size)
        .padding([4, 8])
        .on_input(move |text| Message::CompareDraftChanged { left, text })
        .on_submit(Message::CompareDraftSubmitted { left })
        .style(field_style(tokens))
        .width(Length::Fill);
    column![
        text(if left { "Left" } else { "Right" })
            .font(reading.font)
            .size(crate::appearance::step_down(reading.size, 1.0, 10.0))
            .style(move |_| text::Style { color: Some(tokens.text_muted) }),
        picker,
        typed,
    ]
    .spacing(4)
    .width(Length::FillPortion(1))
    .into()
}

/// A field-shaped button: `face` and a search glyph. Pressing it opens the palette to pick
/// for `purpose`; pressing it again closes it.
fn finder<'a>(face: impl Into<String>, purpose: PalettePurpose, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let face = text(face.into())
        .font(reading.font)
        .size(reading.size)
        .wrapping(iced::widget::text::Wrapping::None)
        .style(move |_| text::Style { color: Some(tokens.text_primary) });
    button(
        row![
            container(face).width(Length::Fill).clip(true),
            glyph(Icon::Search, reading.size, tokens.text_muted, &reading),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([4, 8])
    .on_press(Message::OpenComparePicker(purpose))
    .style(move |_theme, status| {
        let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(Background::Color(tokens.bg_app)),
            text_color: tokens.text_primary,
            border: Border {
                color: if hot { tokens.accent_primary } else { tokens.border },
                width: 1.0,
                radius: tokens.radius.control.into(),
            },
            shadow: Shadow::default(),
        }
    })
    .into()
}

/// Take a side, resolve it in the merge tool, or say the file was fixed by hand. Each closes
/// the window.
fn conflict_actions<'a>(
    path: &str,
    rebase: Option<&core_domain::RebaseSides>,
    merge_tool: &MergeTool,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let accept = |side: ConflictSide| match (rebase, side) {
        (Some(sides), side) => format!("Accept {}", sides.name(side)),
        (None, ConflictSide::Yours) => "Accept yours".to_string(),
        (None, ConflictSide::Theirs) => "Accept theirs".to_string(),
    };
    let take = |side| Message::ResolveConflict { path: path.to_string(), side };
    let open_tool = match merge_tool {
        MergeTool::Named(tool) => {
            labelled_button(Icon::Merge, format!("Open in {tool}"), Message::OpenMergeTool(path.to_string()), true, false, tokens, reading)
        }
        // Disabled, saying why: there is no tool to open, and git's own guess could hang.
        other => {
            let reason = match other {
                MergeTool::Looking => "Looking for a merge tool…".to_string(),
                MergeTool::Failed(error) => format!("Could not read the merge tool: {error}"),
                _ => "No merge tool set up. Set merge.tool in git config, for example: git config --global merge.tool p4merge".to_string(),
            };
            tooltip(
                labelled_button(Icon::Merge, "Open in merge tool".into(), Message::OpenMergeTool(path.to_string()), false, false, tokens, reading),
                container(text(reason).font(reading.font).size(crate::appearance::step_down(reading.size, 1.0, 10.0)))
                    .padding([4, 8])
                    .style(move |_theme: &Theme| container::Style {
                        background: Some(Background::Color(tokens.bg_app)),
                        text_color: Some(tokens.text_primary),
                        border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.tooltip.into() },
                        ..container::Style::default()
                    }),
                tooltip::Position::Bottom,
            )
            .into()
        }
    };
    // The buttons take their own line, and wrap: two long branch names do not fit beside the text.
    container(
        column![
            text("This file has conflicts. Keep one side, resolve it in your merge tool, or edit the file and mark it resolved.")
                .font(reading.font)
                .size(reading.size)
                .style(move |_| text::Style { color: Some(tokens.text_secondary) }),
            row![
                labelled_button(Icon::ArrowSmallUp, accept(ConflictSide::Yours), take(ConflictSide::Yours), true, false, tokens, reading),
                labelled_button(Icon::ArrowSmallDown, accept(ConflictSide::Theirs), take(ConflictSide::Theirs), true, false, tokens, reading),
                open_tool,
                accent_button("Mark resolved", Message::MarkResolved(path.to_string()), true, tokens, reading),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
        ]
        .spacing(8)
        .width(Length::Fill),
    )
    .padding([6, 10])
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.removed_bg)),
        border: Border {
            color: tokens.removed,
            width: 1.0,
            radius: tokens.radius.control.into(),
        },
        ..container::Style::default()
    })
    .into()
}

/// What each half of the diff shows, above it.
fn column_titles<'a>(state: &CompareState, rebase: Option<&core_domain::RebaseSides>, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let title = |side: &CompareSide, removed: bool| {
        container(
            text(side.title(rebase))
                .font(reading.mono)
                .size(reading.mono_size)
                .style(move |_| text::Style {
                    color: Some(if removed { tokens.removed } else { tokens.added }),
                }),
        )
        .width(Length::FillPortion(1))
        .padding([4, 8])
    };
    row![title(&state.left, true), title(&state.right, false)].into()
}

fn body<'a>(app: &'a GitApp, state: &'a CompareState, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let reading = reading.for_code(&app.settings);
    let note = |value: String| -> Element<'a, Message> {
        container(
            text(value)
                .font(reading.font)
                .size(reading.size)
                .style(move |_| text::Style { color: Some(tokens.text_muted) }),
        )
        .padding(12)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    };
    if state.path.trim().is_empty() {
        return note("Pick a changed file or type a path, then press Enter.".to_string());
    }
    if compare::query(&state.left, &state.right).is_none() {
        return note("Both sides are the working tree. Pick a revision for one of them.".to_string());
    }
    if state.loading {
        return note("Comparing…".to_string());
    }
    let patch = match &state.result {
        None => return note("Press Enter to compare.".to_string()),
        Some(Err(error)) => return note(error.clone()),
        Some(Ok(patch)) => patch,
    };
    if patch.binary {
        return note("Binary file: the two versions differ.".to_string());
    }
    if patch.hunks.is_empty() {
        return note("No differences: both sides are the same.".to_string());
    }
    let layout = crate::diff_view::layout(std::slice::from_ref(patch), None, crate::compare::LINE_BUDGET, app.diff_split);
    let rows = super::patch::read_only_rows(&layout, state.columns.first, tokens, reading);
    let body = super::patch::selectable(rows, &layout, Surface::Compare, state.selection, app, tokens, reading);
    let list = scrollable(body)
        .id(scrollable::Id::new(crate::app::COMPARE_DIFF_SCROLL_ID))
        .on_scroll(|viewport| Message::CompareDiffScrolled {
            offset: viewport.absolute_offset().y,
            height: viewport.bounds().height,
        })
        .height(Length::Fill);
    // Always a column of two, so the list keeps its scroll position when the bar opens.
    let bar: Element<'a, Message> = super::patch::find_bar(app, Surface::Compare, tokens, reading)
        .unwrap_or_else(|| Space::new(Length::Fill, Length::Fixed(0.0)).into());
    container(column![bar, list])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_app)),
            border: Border {
                color: tokens.border,
                width: 1.0,
                radius: tokens.radius.pane.into(),
            },
            ..container::Style::default()
        })
        .into()
}

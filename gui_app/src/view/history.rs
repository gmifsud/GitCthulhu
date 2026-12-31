//! History table — Refs | Graph | Description | Author | When | Hash, one line per commit and
//! every row the same height. A commit's branches and tags sit in the Refs column, joined to its
//! node by a dotted line; the graph is only as wide as its lanes. A name too long for the column
//! is cut there, but shown whole on hover, and every name is in the row's right-click menu.
//! The top-bar search narrows the table to matching loaded commits.

use crate::app::{GitApp, HistoryColumn, Message};
use crate::commit_graph::{graph_rows, graph_width, lane_colour, row_inks, GraphCell, GraphRow, LeaderLine, NodeMark, RowInks, CARD_HEIGHT, ROW_HEIGHT};
use crate::worktree_ink::WorktreeInks;
use crate::context_menu::ContextTarget;
use crate::palette::commit_matches;
use crate::reachability::{filter_dag_nodes_of, session_head_tip};
use crate::ref_pills::{pill_tooltip, primary_node_kind, refs_at, tip_worktree, RefPill, RefPillKind};
use crate::selection::{short_hash, Selection};
use crate::tracking::Flow;
use crate::session::{same_path, WorktreeSession};
use crate::wip::WipRow;
use crate::theme::DesignTokens;
use crate::history_index::{Columns, COL_GAP, WHEN_WIDTH};
use core_domain::{Commit, DagNode, GraphDates, HistoryColumnWidths};
use iced::widget::button::Status;
use iced::widget::text::Wrapping;
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::{button, canvas, column, container, mouse_area, row, scrollable, text, tooltip, Space};

use super::history_scrollbar::{HistoryScrollbar, ScrolledTo, BAR_WIDTH};
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow, Theme};
use std::collections::HashMap;

use super::chrome::{glyph, panel_style, Reading};
use crate::icons::Icon;

/// The graph column fits its lanes; this is enough for one lane and the "Graph" heading.
pub(crate) const MIN_GRAPH_COL_WIDTH: f32 = 48.0;
/// Fifteen lanes. A fitted graph wider than this clips at its right edge instead of taking the
/// Description column: the subject is what is read, lanes beyond that rarely are. Dragging
/// the column's edge can go past it.
const MAX_GRAPH_COL_WIDTH: f32 = 306.0;
/// The widest a dragged column may get.
pub(crate) const MAX_DRAGGED_COLUMN: f32 = 1_600.0;
/// How far left of a resizable column's edge the edge can be grabbed.
const GRAB_WIDTH: f32 = 6.0;
/// Inside every cell, left and right of its text.
pub(super) const CELL_PAD: f32 = 6.0;
const HEADER_SIZE: f32 = 11.0;
/// iced 0.13 still wraps `Wrapping::None` text once a cell is squeezed, which grew the
/// header row until it pushed every commit below the fold. Header cells are clamped.
pub(super) const HEADER_HEIGHT: f32 = 26.0;
const PILL_PAD_Y: f32 = 0.0;
const PILL_PAD_X: f32 = 5.0;
const PILL_GAP: f32 = 3.0;
/// One text line inside a pill. iced 0.13 can still wrap `Wrapping::None` text when
/// squeezed, so pills are clamped to this height and clipped.
const PILL_HEIGHT: f32 = 18.0;
/// Room kept after the pills for the dotted line to the commit.
const LEADER_MIN: f32 = 10.0;
/// How strongly the dotted line shows: a quiet grey, as in Zed.
const LEADER_ALPHA: f32 = 0.6;
/// Left and right of the history list.
pub(super) const LIST_PAD_X: f32 = 8.0;
/// Rows built above and below the view, in px, so a fast scroll never shows a gap.
pub(super) const OVERSCAN_PX: f32 = 900.0;
/// Most rows a history search draws.
const MAX_SEARCH_ROWS: usize = 200;

pub(super) fn history_pane<'a>(
    app: &'a GitApp,
    selection: &Selection,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    // The table is laid out for the width it really has: rows are as tall as their wrapped
    // text, and the columns scroll sideways when the pane is narrow.
    let selection = selection.clone();
    iced::widget::responsive(move |size| history_table(app, &selection, size.width, tokens, reading)).into()
}

pub(super) fn history_table<'a>(
    app: &'a GitApp,
    selection: &Selection,
    width: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let reading = reading.for_graph(&app.settings);
    let session = app.session();
    // The history's own scrollbar stands beside the list, so the rows are that much narrower.
    let width = (width - BAR_WIDTH).max(0.0);
    // Rebuild the row index only when what it depends on changed: never for a mouse move,
    // a hover, a scroll or a resize. This is what keeps a long history fast.
    let key = index_key(app, session, reading);
    let stale = session.history_index.borrow().as_ref().is_none_or(|index| index.key != key);
    if stale {
        let index = build_index(app, session, key, reading);
        *session.history_layout.borrow_mut() = crate::session::HistoryLayout {
            rows: index.rows.iter().map(|row| (row.commit_id.clone(), PREAMBLE_HEIGHT + row.top)).collect(),
        };
        *session.history_index.borrow_mut() = Some(index);
    }
    let guard = session.history_index.borrow();
    let Some(index) = guard.as_ref() else {
        return Space::new(Length::Fill, Length::Fill).into();
    };
    let focus = session.focus_current_branch;

    // The sliding window: rows touching the view plus a margin each side for fast scrolls.
    // The offset is clamped to this list: one left from a longer history (another tab or
    // repository, deep in thousands of commits) pointed past the end of a short list, which
    // drew nothing and, too short to scroll, never sent the event that would have fixed it.
    let viewport = if app.history_viewport > 0.0 { app.history_viewport } else { 1_200.0 };
    let scroll = app.history_scroll.min((index.total + PREAMBLE_HEIGHT - viewport).max(0.0)).max(0.0);
    let (first, last) = index.window(
        scroll - PREAMBLE_HEIGHT - OVERSCAN_PX,
        scroll + viewport + OVERSCAN_PX,
    );
    // Graph and Refs fit the rows from the top down to the bottom of the view, unless the user
    // dragged a column's edge: then that width holds. Fitted columns widen as busier history
    // scrolls in and never narrow while scrolling down, so they do not flicker.
    let fit = index.fit_down_to(last);
    // The working-changes rows sit above the commits, so their labels count too.
    let wip_rows = app.wip_rows();
    let wip_need = wip_rows.iter().map(|wip| wip_refs_need(wip, reading)).fold(0.0, f32::max);
    let fit = crate::history_index::ColumnFit {
        graph: fit.graph.clamp(MIN_GRAPH_COL_WIDTH, MAX_GRAPH_COL_WIDTH),
        refs: fit.refs.max(wip_need).clamp(crate::history_index::MIN_REFS_WIDTH, crate::history_index::MAX_REFS_WIDTH),
    };
    let space = width - LIST_PAD_X * 2.0;
    let columns = Columns::for_space(space, fit, &widths_with_room(&app.settings.history_columns, reading));
    let graph_w = columns.graph;
    let now = crate::activity::unix_now();
    let cards = app.settings.history_cards;
    let (overflows, content_width) = list_extent(cards, columns.total(), space);

    let mut commit_rows = column![].width(Length::Fill);
    if let Some(name) = &index.filter {
        commit_rows = commit_rows.push(filter_summary(name, index.filter_unloaded, index.shown, tokens, reading));
    }
    if index.narrowing {
        commit_rows = commit_rows.push(search_summary(index.rows.len(), session.state.dag_nodes.len(), tokens, reading));
    }

    let inspecting = app.inspected_path().is_some();
    let worktree_inks = &app.sidebar.inks;
    for wip in &wip_rows {
        // The inspected worktree is always drawn, so inspecting never needs a filter cleared.
        // Otherwise working changes belong to a worktree's HEAD: hide other worktrees under
        // any filter or search, and the active one too unless the filter is HEAD or its own branch.
        if !wip.inspected {
            if index.narrowing || (index.filter.is_some() && !wip.active) {
                continue;
            }
            if wip.active
                && !focus
                && session
                    .branch_filter
                    .as_ref()
                    .is_some_and(|name| session.local_branch(name).is_none_or(|branch| !branch.is_head))
            {
                continue;
            }
        }
        let selected = wip.inspected
            || (wip.active
                && !inspecting
                && matches!(selection, Selection::Branch { current: true, .. } | Selection::File { .. }));
        let line = button(history_row(
            wip_refs_cell(wip, worktree_inks.colour(&wip.path), columns.refs, tokens, reading),
            graph_cell_empty(graph_w),
            wip_summary(wip, columns.description, tokens, reading),
            "",
            plain_cell("", columns.when, tokens, reading),
            "",
            None,
            false,
            Length::Fixed(ROW_HEIGHT),
            columns,
            tokens,
            reading,
        ))
        .width(Length::Fill)
        .padding(0)
        .on_press(Message::WorktreeClicked(wip.path.clone()))
        .style(move |_theme, status| commit_style(tokens, status, selected, None));
        // The worktree's menu: open it, copy its path or branch.
        let line: Element<'a, Message> = match app.worktree_catalogue.iter().find(|entry| same_path(&entry.path, &wip.path)) {
            Some(entry) => mouse_area(line)
                .on_right_press(Message::OpenContextMenu {
                    target: ContextTarget::Worktree {
                        path: entry.path.clone(),
                        branch: entry.branch.clone(),
                        is_main: entry.is_main,
                        repository: app.repository_root().unwrap_or_default(),
                        // From the model, which already knows both: a tab's facts by its index.
                        // A worktree read through a probe has no tab, so its row is looked up
                        // in the model's lists (one row at most).
                        marks: {
                            let (pinned, hidden) = match wip.session.and_then(|index| app.sidebar.tabs.get(index)) {
                                Some(tab) => (tab.pinned, tab.hidden),
                                None => app
                                    .sidebar
                                    .shown
                                    .iter()
                                    .map(|row| (row, false))
                                    .chain(app.sidebar.hidden.iter().map(|row| (row, true)))
                                    .find(|(row, _)| same_path(&row.path, &entry.path))
                                    .map_or((false, false), |(row, hidden)| (row.pinned, hidden)),
                            };
                            crate::context_menu::WorktreeMarks { pinned, hidden, ..Default::default() }
                        },
                    },
                })
                .into(),
            None => line.into(),
        };
        commit_rows = commit_rows.push(hover_tip(line, wip.tooltip.clone(), tokens, reading));
    }

    if first < index.rows.len() && index.rows[first].top > 0.0 {
        commit_rows = commit_rows.push(Space::with_height(Length::Fixed(index.rows[first].top)));
    }
    // The commits selected together, gathered once per draw: each row in view then looks only
    // itself up, never the list (ADR 0007).
    let marked: std::collections::HashSet<&str> = session.marked_commits().into_iter().flatten().map(String::as_str).collect();
    for row in &index.rows[first..last] {
        let primary = matches!(selection, Selection::Commit { id } if id == &row.commit_id);
        // Every selected row has the wash; among several, the one clicked last has the edge too.
        let selected = primary || marked.contains(row.commit_id.as_str());
        let edged = primary && !marked.is_empty();
        let mark = if row.incoming { NodeMark::Incoming } else { node_mark_for(&row.pills) };
        let flow = row_flow(row.unpushed, row.incoming);
        // What is in no local branch yet is written fainter than what is.
        let subject_ink = if row.incoming { tokens.text_muted } else { tokens.text_primary };
        // Pills without a worktree of their own match the line their commit sits on.
        let line = row.inks.dot.unwrap_or_else(|| lane_colour(&tokens.lanes, row.graph.lane));
        let leader = (!row.pills.is_empty()).then_some(Color { a: LEADER_ALPHA, ..tokens.text_muted });
        if cards {
            let graph = canvas(GraphCell { row: row.graph.clone(), mark, inks: row.inks.clone(), lanes: tokens.lanes, leader: None })
                .width(Length::Fixed(graph_w))
                .height(Length::Fixed(row.height));
            let id = row.commit_id.clone();
            let right_target = ContextTarget::Commit { id: row.commit_id.clone(), subject: subject_of(&row.subject).to_string(), parents: row.parents };
            let card = button(card_face(row, line, now, card_text_room(space, graph_w), tokens, reading))
                .width(Length::Fill)
                .height(Length::Fixed(row.height - CARD_GAP))
                .padding(CARD_PADDING)
                .on_press(Message::CommitPressed(id))
                .style(move |_theme, status| card_style(tokens, status, selected, primary, flow));
            commit_rows = commit_rows.push(
                row![graph, mouse_area(card).on_right_press(Message::OpenContextMenu { target: right_target })]
                    .spacing(COL_GAP)
                    .align_y(Alignment::Center)
                    .height(Length::Fixed(row.height)),
            );
            continue;
        }
        let label = history_row(
            refs_cell(app, row, line, leader, worktree_inks, columns.refs, tokens, reading),
            canvas(GraphCell { row: row.graph.clone(), mark, inks: row.inks.clone(), lanes: tokens.lanes, leader })
                .width(Length::Fixed(graph_w))
                .height(Length::Fixed(row.height))
                .into(),
            description_cell(&row.subject, columns.description, subject_ink, reading),
            &row.author,
            when_cell(row.timestamp, now, columns.when, tokens, reading),
            short_hash(&row.commit_id),
            flow,
            row.parents > 1,
            Length::Fixed(row.height),
            columns,
            tokens,
            reading,
        );
        let id = row.commit_id.clone();
        let right_target = ContextTarget::Commit { id: row.commit_id.clone(), subject: subject_of(&row.subject).to_string(), parents: row.parents };
        commit_rows = commit_rows.push(
            mouse_area(
                button(label)
                    .width(Length::Fill)
                    .padding(0)
                    .on_press(Message::CommitPressed(id))
                    .style(move |_theme, status| {
                        let mut style = commit_style(tokens, status, selected, flow);
                        if edged {
                            style.border = Border { color: tokens.accent_primary, width: 1.0, radius: 0.0.into() };
                        }
                        style
                    }),
            )
            .on_right_press(Message::OpenContextMenu { target: right_target }),
        );
    }
    let drawn_to = index.rows.get(last).map_or(index.total, |row| row.top);
    if index.total > drawn_to {
        commit_rows = commit_rows.push(Space::with_height(Length::Fixed(index.total - drawn_to)));
    }

    // Streaming: older history keeps arriving in the background. When the view reaches the
    // end of what has arrived, say so with progress rather than leaving a blank end.
    let at_end = scroll + viewport + PREAMBLE_HEIGHT >= index.total;
    if session.history_more_pending && (at_end || index.rows.is_empty()) {
        let loaded = session.state.commits.len();
        let asked = session.history_limit.max(1);
        commit_rows = commit_rows.push(
            column![
                text(format!("Loading history… {loaded} commits so far"))
                    .font(reading.font)
                    .size(reading.size)
                    .style(move |_| text::Style { color: Some(tokens.text_muted) }),
                iced::widget::progress_bar(0.0..=asked as f32, loaded as f32).height(Length::Fixed(4.0)),
            ]
            .spacing(4)
            .padding([8, 0]),
        );
    }

    let any_wip = if focus { wip_rows.iter().any(|wip| wip.active || wip.inspected) } else { !wip_rows.is_empty() };
    if !index.narrowing && index.rows.is_empty() && !any_wip && !session.history_more_pending {
        let empty = if session.state.commits.is_empty() {
            "No commits yet"
        } else {
            "No commits on this view — try turning off Focus"
        };
        commit_rows = commit_rows.push(
            text(empty)
                .font(reading.font)
                .size(reading.size)
                .style(move |_| text::Style { color: Some(tokens.text_muted) }),
        );
    }
    // Everything in the list: the rows, the list's own padding, and room for the sideways bar,
    // which lies over the bottom of the view.
    let side_bar = if overflows { SIDE_BAR } else { 0.0 };
    let content = PREAMBLE_HEIGHT + index.total + LIST_PAD_Y * 2.0 + side_bar;
    drop(guard);

    // iced's thumb shrinks to a hairline on a long history, so it is hidden (no width) and
    // the bar beside the list is the one to grab. The wheel and the keys still scroll the list,
    // and Shift with the wheel goes sideways.
    let list = scrollable::Scrollable::with_direction(
        commit_rows
            .padding(iced::Padding {
                top: LIST_PAD_Y,
                bottom: LIST_PAD_Y + side_bar,
                left: LIST_PAD_X,
                right: LIST_PAD_X,
            })
            .width(Length::Fixed(content_width)),
        Direction::Both {
            vertical: Scrollbar::new().width(0).scroller_width(0),
            horizontal: Scrollbar::new().width(side_bar).scroller_width(side_bar),
        },
    )
    .id(scrollable::Id::new(crate::app::HISTORY_SCROLL_ID))
    .width(Length::Fill)
    .height(Length::Fill)
    .on_scroll(move |viewport| Message::HistoryScrolled {
        x: viewport.absolute_offset().x,
        offset: viewport.absolute_offset().y,
        // The bar hides what is under it: a row there is not in view.
        height: viewport.bounds().height - side_bar,
        content: viewport.content_bounds().height,
    });
    // The headings stay put while the rows scroll, so a column can be sized anywhere in the
    // history. Sideways they go where the list went; a list that now fits has nowhere to go.
    let x = app.history_x.min(content_width - width).max(0.0);
    let headings = container(column_headers(columns, x, tokens, reading)).padding([0.0, LIST_PAD_X]).clip(true);
    // Cards name their own facts: the table's headings would stand over nothing.
    let head_height = if cards { 0.0 } else { HEADER_HEIGHT };
    let table = if cards { column![list] } else { column![headings, list] }.width(Length::Fill).height(Length::Fill);
    let on_scroll = |to: ScrolledTo| Message::HistoryScrollTo { offset: to.offset, end: to.end, height: to.height, content: to.content };
    // Beside the rows only: level with the list, not with the headings or the sideways bar.
    let bar = column![
        Space::with_height(Length::Fixed(head_height)),
        canvas(HistoryScrollbar { content, scroll, tokens, on_scroll }).width(Length::Fixed(BAR_WIDTH)).height(Length::Fill),
        Space::with_height(Length::Fixed(side_bar)),
    ]
    .width(Length::Fixed(BAR_WIDTH));

    container(row![table, bar])
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_theme: &Theme| panel_style(tokens, false))
    .into()
}

/// Whether the list scrolls sideways, and how wide what is in it is, paddings included, for
/// `space` px between them and columns `columns` px wide in all. Cards have no columns: they are
/// as wide as the pane, so a card's right edge is never out of view.
fn list_extent(cards: bool, columns: f32, space: f32) -> (bool, f32) {
    // Half a pixel of slack, so rounding never calls for a scrollbar.
    let overflows = !cards && columns > space + 0.5;
    let width = if overflows { columns } else { space };
    (overflows, width + LIST_PAD_X * 2.0)
}

/// Between one card and the next, and inside a card's border.
const CARD_GAP: f32 = 6.0;
const CARD_PADDING: [f32; 2] = [4.0, 10.0];
/// The width of the line around a card.
const CARD_BORDER: f32 = 1.0;
const CARD_CHIP_GAP: f32 = 10.0;
/// The most of a card's line one ref takes.
const CARD_PILL_ROOM: f32 = 220.0;

/// A commit as a card: its summary, and under it its hash, author, date and refs as chips.
fn card_face<'a>(
    row: &crate::history_index::IndexRow,
    lane: Color,
    now: i64,
    room: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let dates = reading.dates();
    let when = match reading.dates.graph {
        GraphDates::DateAndTime => dates.log_datetime(row.timestamp),
        GraphDates::HowLongAgo => dates.ago(now, row.timestamp),
    };
    let small = crate::appearance::step_down(reading.size, 1.0, 11.0);
    let fact = |icon: Icon, value: String, ink: Color| -> Element<'a, Message> {
        row![
            glyph(icon, small, ink, &reading),
            text(value).font(reading.font).size(small).wrapping(Wrapping::None).style(move |_| text::Style { color: Some(ink) }),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
    };
    let hash = short_hash(&row.commit_id).to_string();
    // Read here: the closure that colours the text must not hold on to `row`.
    let subject_ink = if row.incoming { tokens.text_muted } else { tokens.text_primary };
    let hash_fact: Element<'a, Message> = match card_hash_mark(row_flow(row.unpushed, row.incoming), tokens, reading) {
        CardHashMark::Commit => fact(Icon::Commit, hash, tokens.text_muted),
        CardHashMark::Waiting(arrow) => row![
            flow_arrow_text(arrow, reading),
            text(hash).font(reading.font).size(small).wrapping(Wrapping::None).style(move |_| text::Style { color: Some(tokens.text_primary) }),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into(),
    };
    let mut facts = row![
        hash_fact,
        fact(Icon::Account, row.author.clone(), tokens.text_secondary),
        fact(Icon::Target, when, tokens.text_muted),
    ]
    .spacing(CARD_CHIP_GAP)
    .align_y(Alignment::Center);
    for pill in &row.pills {
        facts = facts.push(ref_pill(pill, lane, CARD_PILL_ROOM, tokens, reading));
    }
    column![
        // Cut to the card's room, and clipped too: a width that is off by a pixel is never
        // drawn outside the card.
        container(
            text(card_summary(&row.subject, room, reading))
                .font(reading.font)
                .size(reading.size)
                .wrapping(Wrapping::None)
                .style(move |_| text::Style { color: Some(subject_ink) }),
        )
        .width(Length::Fill)
        .clip(true),
        container(facts).clip(true),
    ]
    .spacing(3)
    .into()
}

/// The width a card's text has: the pane's `space`, less the graph beside the card, the gap
/// between them, and the card's own padding and border. Never below 0.
fn card_text_room(space: f32, graph: f32) -> f32 {
    (space - graph - COL_GAP - CARD_PADDING[1] * 2.0 - CARD_BORDER * 2.0).max(0.0)
}

/// A card's summary on one line, ended with "…" when it is longer than `room`. The whole of it
/// is in the commit's details when the card is selected.
fn card_summary(subject: &str, room: f32, reading: Reading) -> String {
    crate::text_measure::ellipsize(subject, reading.font, reading.size, room)
}

/// What stands before a card's hash.
#[derive(Debug, Clone, Copy, PartialEq)]
enum CardHashMark {
    /// The commit icon every pushed commit has.
    Commit,
    /// The commit is on no remote yet, or fetched and in no local branch: the arrow the
    /// table's Hash column has.
    Waiting(FlowArrow),
}

fn card_hash_mark(flow: Option<Flow>, tokens: DesignTokens, reading: Reading) -> CardHashMark {
    // `map_or`: the commit icon for `None`, else the arrow of that way.
    flow.map_or(CardHashMark::Commit, |flow| CardHashMark::Waiting(flow_arrow(flow, tokens, reading)))
}

/// Which way a row's commit waits to go, if it does. It cannot be both: an unpushed commit is
/// reached from `HEAD`, and an incoming one from no local branch.
fn row_flow(unpushed: bool, incoming: bool) -> Option<Flow> {
    if incoming {
        Some(Flow::Incoming)
    } else {
        unpushed.then_some(Flow::Outgoing)
    }
}

/// A card's fill and border: the accent round the one that is looked at and under the pointer.
/// `selected`: the card is one of the selected commits, and has their ground. `primary`: it is
/// the one clicked last, and has the edge.
fn card_style(tokens: DesignTokens, status: Status, selected: bool, primary: bool, flow: Option<Flow>) -> iced::widget::button::Style {
    let hot = matches!(status, Status::Hovered | Status::Pressed);
    let ground = if selected { tokens.bg_raised } else { tokens.bg_sidebar };
    iced::widget::button::Style {
        // A commit that waits to come in or to go out has a little of that colour behind it.
        background: Some(Background::Color(tokens.washed(ground, ground, flow))),
        text_color: tokens.text_secondary,
        border: Border {
            color: if primary || hot { tokens.accent_primary } else { tokens.border },
            width: 1.0,
            radius: tokens.radius.card.into(),
        },
        shadow: Shadow::default(),
    }
}

/// Thickness of the bar that scrolls the columns sideways, shown only when they do not fit.
const SIDE_BAR: f32 = 10.0;

/// Padding above and below the list inside its scrollable.
pub(super) const LIST_PAD_Y: f32 = 2.0;

/// Height of what sits above the commit rows in the list. Summaries and WIP rows add a little
/// more, which the overscan margin covers. The headings are not in the list.
const PREAMBLE_HEIGHT: f32 = LIST_PAD_Y;

/// What the index for this view depends on.
fn index_key(app: &GitApp, session: &WorktreeSession, reading: Reading) -> crate::history_index::IndexKey {
    let head_counts = session
        .state
        .branches
        .iter()
        .find(|branch| branch.is_head && !branch.is_remote)
        .map(|branch| session.branch_counts(branch));
    crate::history_index::IndexKey {
        generation: session.history_generation,
        size_tenths: ((reading.size * 10.0) as u32, (reading.mono_size * 10.0) as u32),
        fonts: (reading.font, reading.mono),
        query: app.history_query.trim().to_string(),
        author: session.author_filter.clone(),
        branch_filter: session.branch_filter.clone(),
        focus: session.focus_current_branch,
        cards: app.settings.history_cards,
        theme: app.tokens.theme,
        worktrees: crate::worktree_ink::catalogue_fingerprint(&app.worktree_catalogue),
        head_counts,
    }
}

/// Filter, search, lanes, refs and measured heights for every row, once.
fn build_index(
    app: &GitApp,
    session: &WorktreeSession,
    key: crate::history_index::IndexKey,
    reading: Reading,
) -> crate::history_index::HistoryIndex {
    let focus = session.focus_current_branch;
    let head_tip = session_head_tip(
        &session.state.branches,
        session.state.current_status.as_ref().and_then(|status| status.head_commit_id.as_deref()),
    );
    // The log shows what one tip reaches: HEAD under Focus, else the branch clicked in the
    // branch tree. `None` shows every loaded branch.
    let filter: Option<(String, Option<String>)> = if focus {
        Some(("HEAD".to_string(), head_tip.clone()))
    } else {
        session.branch_filter.as_ref().map(|name| {
            let tip = session
                .local_branch(name)
                .or_else(|| session.remote_branch(name))
                .map(|branch| branch.tip.clone());
            (name.clone(), tip)
        })
    };
    // What was fetched for the branch is part of what it shows: its upstream's tip, when the
    // history holds upstreams at all (the map is empty when it does not). A remote branch
    // filtered by its own name has none.
    let followed: Option<&str> = if focus {
        session.state.branches.iter().find(|branch| branch.is_head && !branch.is_remote).map(|branch| branch.name.as_str())
    } else {
        session.branch_filter.as_deref().filter(|name| session.local_branch(name).is_some())
    };
    let upstream_tip = followed.and_then(|name| session.state.upstream_tips.get(name)).map(String::as_str);
    let filtered_owned: Vec<DagNode> = filter
        .as_ref()
        .and_then(|(_, tip)| tip.as_deref())
        .map(|tip| {
            let tips: Vec<&str> = std::iter::once(tip).chain(upstream_tip).collect();
            filter_dag_nodes_of(&tips, &session.state.commits, &session.state.dag_nodes)
                .into_iter()
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    // A filter must never blank the graph: when its tip is not among the loaded commits
    // (remote-only history, or pushed off the page), say so and keep the full page.
    let filter_unloaded = filter.is_some() && filtered_owned.is_empty();
    let shown_nodes: &[DagNode] = if filter.is_some() && !filtered_owned.is_empty() {
        &filtered_owned
    } else {
        &session.state.dag_nodes
    };
    let query = key.query.as_str();
    let searching = !query.is_empty();
    let author = session.author_filter.as_deref();
    // Search and User ▾ pick rows out of the history, so lanes no longer join them up.
    let narrowing = searching || author.is_some();
    let commits_by_id: HashMap<&str, &Commit> =
        session.state.commits.iter().map(|commit| (commit.id.as_str(), commit)).collect();
    let rows = graph_rows(shown_nodes);
    let ref_names = if searching { ref_names_by_commit(session) } else { HashMap::new() };
    let table: Vec<(&DagNode, GraphRow)> = if narrowing {
        // A search reads every loaded commit; the author filter alone keeps the branch filter.
        let source: &[DagNode] = if searching { &session.state.dag_nodes } else { shown_nodes };
        source
            .iter()
            .filter(|node| {
                commits_by_id.get(node.commit_id.as_str()).is_some_and(|commit| {
                    author.is_none_or(|author| commit.author == author)
                        && (!searching || commit_matches(commit, ref_names.get(commit.id.as_str()).map_or(&[][..], Vec::as_slice), query))
                })
            })
            .take(MAX_SEARCH_ROWS)
            .map(|node| (node, GraphRow { lane: node.lane, incoming: Vec::new(), passing: Vec::new(), outgoing: Vec::new() }))
            .collect()
    } else {
        shown_nodes.iter().zip(rows).collect()
    };

    // Refs grouped by the commit they point at, once: looking each row up in every branch
    // was the other half of the slowness with a thousand remote branches.
    let mut tips: HashMap<&str, (Vec<core_domain::Branch>, Vec<core_domain::Tag>)> = HashMap::new();
    for branch in &session.state.branches {
        tips.entry(branch.tip.as_str()).or_default().0.push(branch.clone());
    }
    for tag in &session.state.tags {
        tips.entry(tag.commit_id.as_str()).or_default().1.push(tag.clone());
    }
    let head = session.state.branches.iter().find(|branch| branch.is_head && !branch.is_remote);
    let head_counts = head.map(|branch| (branch.name.clone(), session.branch_counts(branch)));

    let mut out = Vec::with_capacity(table.len());
    let mut top = 0.0_f32;
    for (node, graph) in table {
        let Some(commit) = commits_by_id.get(node.commit_id.as_str()) else {
            continue;
        };
        let mut pills = tips
            .get(commit.id.as_str())
            .map(|(branches, tags)| refs_at(&commit.id, branches, tags, &app.worktree_catalogue, &session.path))
            .unwrap_or_default();
        // The checked-out branch's counts come from the header's tracking state, like every
        // other place they are shown.
        if let Some((name, (ahead, behind))) = &head_counts {
            for pill in pills.iter_mut().filter(|pill| &pill.name == name) {
                pill.ahead = *ahead;
                pill.behind = *behind;
            }
        }
        let subject = subject_of(&commit.message).to_string();
        // One height each: nothing is measured, so building the index is cheap at any size.
        let height = if app.settings.history_cards { CARD_HEIGHT } else { ROW_HEIGHT };
        out.push(crate::history_index::IndexRow {
            commit_id: commit.id.clone(),
            subject,
            author: commit.author.clone(),
            timestamp: commit.timestamp,
            parents: commit.parent_ids.len(),
            unpushed: session.state.unpushed.contains(&commit.id),
            incoming: session.state.incoming.contains(&commit.id),
            graph,
            inks: RowInks::default(),
            pills,
            height,
            top,
        });
        top += height;
    }
    // Each worktree's colour from its tip down its lane, worked out once with the rest.
    let inks = &app.sidebar.inks;
    let tip_colours: Vec<Option<Color>> = out
        .iter()
        .map(|row| tip_worktree(&row.pills).map(|path| inks.colour(path)))
        .collect();
    let graphs: Vec<GraphRow> = out.iter().map(|row| row.graph.clone()).collect();
    for (row, ink) in out.iter_mut().zip(row_inks(&graphs, &tip_colours)) {
        row.inks = ink;
    }
    // What each row needs of the Graph and Refs columns, measured once here, so the view can
    // fit both to the rows it draws. A search's rows are not joined up: one lane is enough.
    let fit = crate::history_index::running_fit(out.iter().map(|row| crate::history_index::ColumnFit {
        graph: if narrowing { 0.0 } else { graph_width(std::slice::from_ref(&row.graph)) },
        refs: refs_need(&row.pills, reading),
    }));
    crate::history_index::HistoryIndex {
        key,
        rows: out,
        total: top,
        filter: filter.map(|(name, _)| name),
        filter_unloaded,
        shown: shown_nodes.len(),
        narrowing,
        fit,
    }
}

/// What the Refs column needs to show a row's first ref whole, with its "+n" chip and a
/// stretch of leader line. A row without refs needs nothing.
fn refs_need(pills: &[RefPill], reading: Reading) -> f32 {
    let Some(first) = pills.first() else {
        return 0.0;
    };
    let size = pill_size(reading);
    let label = crate::text_measure::room_for(&pill_label(first), reading.mono, size);
    let pill = size + PILL_MARK_GAP + PILL_PAD_X * 2.0 + 2.0 + label;
    let others = pills.len() - 1;
    let more = if others > 0 { more_width(others, reading) + PILL_GAP } else { 0.0 };
    CELL_PAD + pill + more + LEADER_MIN
}

/// A thin vertical line between two columns, as in Zed. Rows touch, so it runs unbroken.
pub(super) fn divider<'a>(tokens: DesignTokens) -> Element<'a, Message> {
    container(Space::new(Length::Fixed(COL_GAP), Length::Fill))
        .height(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.border)),
            ..container::Style::default()
        })
        .into()
}

/// A column's text: one line, ended with "…" when it does not fit `width`.
/// When a commit was made: its date, or how long ago with the date in the tip.
fn when_cell<'a>(then: i64, now: i64, width: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let dates = reading.dates();
    match reading.dates.graph {
        GraphDates::DateAndTime => plain_cell(&dates.log_datetime(then), width, tokens, reading),
        GraphDates::HowLongAgo => {
            hover_tip(plain_cell(&dates.ago(now, then), width, tokens, reading), dates.full_date(then), tokens, reading)
        }
    }
}

/// The widths the user dragged, with a date column that has room for the longest date where they
/// did not drag that one.
pub(super) fn widths_with_room(dragged: &HistoryColumnWidths, reading: Reading) -> HistoryColumnWidths {
    let room = crate::text_measure::room_for(&reading.dates().widest(), reading.font, reading.size) + CELL_PAD * 2.0;
    let needed = (room > WHEN_WIDTH).then_some(room.ceil() as u16);
    HistoryColumnWidths { date: dragged.date.or(needed), ..*dragged }
}

pub(super) fn plain_cell<'a>(value: &str, width: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(
        text(crate::text_measure::ellipsize(value, reading.font, reading.size, width - CELL_PAD * 2.0))
            .font(reading.font)
            .size(reading.size)
            .wrapping(Wrapping::None)
            .style(move |_| text::Style { color: Some(tokens.text_primary) }),
    )
    .width(Length::Fixed(width))
    .height(Length::Fill)
    .padding([0.0, CELL_PAD])
    .align_y(Alignment::Center)
    .clip(true)
    .into()
}

/// How the arrow of a commit that waits to go is drawn, in the table and on a card: up for
/// one that is on no remote yet, down for one that was fetched and is in no local branch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct FlowArrow {
    pub glyph: &'static str,
    pub size: f32,
    pub ink: Color,
}

/// As tall as the text beside it, so it is not taken for one more icon, and in the colour
/// that way has wherever it is counted: violet out, blue in.
pub(super) fn flow_arrow(flow: Flow, tokens: DesignTokens, reading: Reading) -> FlowArrow {
    match flow {
        Flow::Outgoing => FlowArrow { glyph: "\u{2191}", size: reading.size, ink: tokens.outgoing },
        Flow::Incoming => FlowArrow { glyph: "\u{2193}", size: reading.size, ink: tokens.incoming },
    }
}

fn flow_arrow_text<'a>(arrow: FlowArrow, reading: Reading) -> iced::widget::Text<'a> {
    text(arrow.glyph)
        .font(reading.font)
        .size(arrow.size)
        .wrapping(Wrapping::None)
        .style(move |_| text::Style { color: Some(arrow.ink) })
}

/// The short hash, with an arrow before it when the commit waits to go: up when it is on no
/// remote yet, down when it was fetched and is in no local branch. The cell is `width` wide
/// either way: the arrow takes room from the hash's own.
pub(super) fn hash_cell<'a>(hash: &str, flow: Option<Flow>, width: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let Some(flow) = flow else {
        return plain_cell(hash, width, tokens, reading);
    };
    let arrow = flow_arrow(flow, tokens, reading);
    let arrow_width = arrow.size;
    let room = width - CELL_PAD * 2.0 - arrow_width;
    container(
        row![
            container(flow_arrow_text(arrow, reading)).width(Length::Fixed(arrow_width)),
            text(crate::text_measure::ellipsize(hash, reading.font, reading.size, room))
                .font(reading.font)
                .size(reading.size)
                .wrapping(Wrapping::None)
                .style(move |_| text::Style { color: Some(tokens.text_primary) }),
        ]
        .align_y(Alignment::Center),
    )
    .width(Length::Fixed(width))
    .height(Length::Fill)
    .padding([0.0, CELL_PAD])
    .align_y(Alignment::Center)
    .clip(true)
    .into()
}

/// The author with Zed's avatar mark before the name.
pub(super) fn author_cell<'a>(author: &str, width: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let mark = crate::appearance::step_down(reading.size, 1.0, 10.0);
    let room = width - CELL_PAD * 2.0 - mark - AUTHOR_MARK_GAP;
    container(
        row![
            glyph(Icon::Account, mark, tokens.text_muted, &reading),
            text(crate::text_measure::ellipsize(author, reading.font, reading.size, room))
                .font(reading.font)
                .size(reading.size)
                .wrapping(Wrapping::None)
                .style(move |_| text::Style { color: Some(tokens.text_primary) }),
        ]
        .spacing(AUTHOR_MARK_GAP)
        .align_y(Alignment::Center),
    )
    .width(Length::Fixed(width))
    .height(Length::Fill)
    .padding([0.0, CELL_PAD])
    .align_y(Alignment::Center)
    .clip(true)
    .into()
}

/// Between the avatar mark and the author's name.
const AUTHOR_MARK_GAP: f32 = 6.0;

/// Refs | Graph | Description | Date | Author | Commit, divided as in Zed. The refs and the
/// graph meet at a divider the dotted line runs across.
#[allow(clippy::too_many_arguments)]
fn history_row<'a>(
    refs: Element<'a, Message>,
    graph: Element<'a, Message>,
    description: Element<'a, Message>,
    author: &str,
    when: Element<'a, Message>,
    hash: &str,
    flow: Option<Flow>,
    _muted: bool,
    height: Length,
    columns: Columns,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    row![
        refs,
        divider(tokens),
        graph,
        divider(tokens),
        description,
        divider(tokens),
        when,
        divider(tokens),
        author_cell(author, columns.author, tokens, reading),
        divider(tokens),
        hash_cell(hash, flow, columns.hash, tokens, reading),
    ]
    .height(height)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

/// Mirrors [`history_row`] cell for cell, so every title sits over its column. The first `x` px
/// are scrolled out of view: a heading wholly inside them is left out, and the one they cut
/// through keeps only its visible part, title included.
fn column_headers<'a>(columns: Columns, x: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let mut line = iced::widget::Row::new();
    for (column, shown) in visible_headings(&columns, x) {
        if shown > 0.0 {
            line = line.push(resizable_header(column, columns, shown, tokens, reading));
        }
        // A divider is a pixel wide: it goes with the heading it ends.
        if column != HistoryColumn::Commit {
            line = line.push(divider(tokens));
        }
    }
    line.height(Length::Fixed(HEADER_HEIGHT)).align_y(Alignment::Center).into()
}

/// The columns still in view once `x` px are scrolled away, each with the width left of it.
fn visible_headings(columns: &Columns, x: f32) -> Vec<(HistoryColumn, f32)> {
    let mut left = 0.0;
    HistoryColumn::ALL
        .into_iter()
        .filter_map(|column| {
            let right = left + column.width_in(columns);
            let shown = right - left.max(x);
            left = right + COL_GAP;
            (shown > -COL_GAP).then_some((column, shown.max(0.0)))
        })
        .collect()
}

/// A heading whose right edge can be dragged to size the column, and double-clicked to fit it
/// to its rows again. The grab strip is the last few px of the heading, so the rows' dividers
/// still line up with the heading's.
fn resizable_header<'a>(
    column: HistoryColumn,
    drawn: Columns,
    shown: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let grab_width = GRAB_WIDTH.min(shown);
    let grab = mouse_area(Space::new(Length::Fixed(grab_width), Length::Fixed(HEADER_HEIGHT)))
        .on_press(Message::HistoryColumnPressed { column, drawn })
        .interaction(iced::mouse::Interaction::ResizingHorizontally);
    row![header_cell(column.title(reading.dates.zone), Length::Fixed(shown - grab_width), tokens, reading), grab]
        .width(Length::Fixed(shown))
        .into()
}

pub(super) fn header_cell<'a>(
    label: &'static str,
    width: Length,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    container(
        text(label)
            .font(reading.font)
            .size(crate::appearance::step_down(reading.size, 1.0, HEADER_SIZE))
            .wrapping(Wrapping::None)
            .style(move |_| text::Style {
                color: Some(tokens.text_secondary),
            }),
    )
    .width(width)
    .height(Length::Fixed(HEADER_HEIGHT))
    .padding([0.0, CELL_PAD])
    .align_y(Alignment::Center)
    .clip(true)
    .into()
}

fn graph_cell_empty(graph_w: f32) -> Element<'static, Message> {
    container(text(""))
        .width(Length::Fixed(graph_w))
        .height(Length::Fixed(ROW_HEIGHT))
        .into()
}

/// The subject, on one line, ended with "…" when it does not fit; whole in the Inspector.
pub(super) fn description_cell<'a>(subject: &str, width: f32, ink: Color, reading: Reading) -> Element<'a, Message> {
    container(
        text(crate::text_measure::ellipsize(subject, reading.font, reading.size, width - CELL_PAD * 2.0))
            .font(reading.font)
            .size(reading.size)
            .wrapping(Wrapping::None)
            .style(move |_| text::Style { color: Some(ink) }),
    )
    .width(Length::Fixed(width))
    .height(Length::Fill)
    .padding([0.0, CELL_PAD])
    .align_y(Alignment::Center)
    .clip(true)
    .into()
}

/// As in Zed: the commit's first ref, ended with "…" when long, then "+n" for the others, then
/// the dotted line out to the graph. Hovering lists every ref by its full name; the pill opens
/// its own menu and "+n" the commit's, which can copy every name.
#[allow(clippy::too_many_arguments)]
fn refs_cell<'a>(
    app: &GitApp,
    row: &crate::history_index::IndexRow,
    lane: Color,
    leader: Option<Color>,
    worktree_inks: &WorktreeInks,
    width: f32,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let (Some(leader), Some(first)) = (leader, row.pills.first()) else {
        return Space::new(Length::Fixed(width), Length::Fixed(ROW_HEIGHT)).into();
    };
    let others = row.pills.len() - 1;
    let more = if others > 0 { more_width(others, reading) + PILL_GAP } else { 0.0 };
    let pill_room = width - CELL_PAD - LEADER_MIN - more;
    // A branch checked out in a worktree wears that worktree's colour, as everywhere else.
    let ink = first.worktree.as_deref().map_or(lane, |path| worktree_inks.colour(path));
    let mut line = row![mouse_area(ref_pill(first, ink, pill_room, tokens, reading))
        .on_right_press(Message::OpenContextMenu { target: pill_target(first, &row.commit_id) })]
    .spacing(PILL_GAP)
    .align_y(Alignment::Center);
    if others > 0 {
        let target = ContextTarget::Commit { id: row.commit_id.clone(), subject: row.subject.clone(), parents: row.parents };
        line = line.push(mouse_area(more_chip(others, tokens, reading)).on_right_press(Message::OpenContextMenu { target }));
    }
    line = line.push(canvas(LeaderLine { colour: leader }).width(Length::Fill).height(Length::Fixed(ROW_HEIGHT)));
    let folder_of = |path: &str| app.worktree_folder(path);
    // Not while a menu is open: the tip lay over the menu's first row.
    let names = if super::tabs::shows_tip(app) { pill_tooltip(&row.pills, &app.worktree_catalogue, &folder_of) } else { String::new() };
    hover_tip(
        container(line)
            .width(Length::Fixed(width))
            .height(Length::Fixed(ROW_HEIGHT))
            .padding(iced::Padding { left: CELL_PAD, ..iced::Padding::ZERO })
            .align_y(Alignment::Center)
            .clip(true)
            .into(),
        names,
        tokens,
        reading,
    )
}

/// The font size inside pills.
fn pill_size(reading: Reading) -> f32 {
    crate::appearance::step_down(reading.mono_size, 2.0, 10.0)
}

/// How wide the "+n" chip is.
fn more_width(others: usize, reading: Reading) -> f32 {
    crate::text_measure::width(&format!("+{others}"), reading.mono, pill_size(reading)) + PILL_PAD_X * 2.0 + 2.0
}

/// The "+1" after the first ref.
fn more_chip<'a>(others: usize, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    container(
        text(format!("+{others}"))
            .font(reading.mono)
            .size(pill_size(reading))
            .wrapping(Wrapping::None)
            .style(move |_| text::Style { color: Some(tokens.text_secondary) }),
    )
    .height(Length::Fixed(PILL_HEIGHT))
    .align_y(Alignment::Center)
    .padding([PILL_PAD_Y, PILL_PAD_X])
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.bg_raised)),
        text_color: Some(tokens.text_secondary),
        border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.tag.into() },
        shadow: Shadow::default(),
    })
    .into()
}

/// The first line of a commit message.
pub(super) fn subject_of(message: &str) -> &str {
    message.lines().next().unwrap_or_default()
}

/// "Branch: <name> · N commits  ✕" under the headers while the log is filtered to a branch.
fn filter_summary<'a>(
    name: &str,
    unloaded: bool,
    shown: usize,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let note = if unloaded {
        format!("Branch: {name} · not in the loaded history (the log reads local branches); showing all")
    } else {
        format!("Branch: {name} · {shown} commits")
    };
    row![
        text(note)
            .font(reading.font)
            .size(HEADER_SIZE.min(reading.size))
            .wrapping(Wrapping::None)
            .style(move |_| text::Style {
                color: Some(if unloaded { tokens.accent_primary } else { tokens.text_muted }),
            }),
        button(
            row![
                glyph(Icon::Close, HEADER_SIZE.min(reading.size), tokens.text_secondary, &reading),
                text("Show all").font(reading.font).size(HEADER_SIZE.min(reading.size)),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
            .padding([0, 6])
            .on_press(Message::ClearBranchFilter)
            .style(move |_theme, status| commit_style(tokens, status, false, None)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .height(Length::Fixed(HEADER_HEIGHT))
    .into()
}

/// "N of M loaded commits match" under the headers while searching.
fn search_summary<'a>(
    matches: usize,
    loaded: usize,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let capped = if matches >= MAX_SEARCH_ROWS {
        format!(" (first {MAX_SEARCH_ROWS} shown)")
    } else {
        String::new()
    };
    container(
        text(format!("{matches} of {loaded} loaded commits match{capped}"))
            .font(reading.font)
            .size(HEADER_SIZE.min(reading.size))
            .wrapping(Wrapping::None)
            .style(move |_| text::Style {
                color: Some(tokens.text_muted),
            }),
    )
    .padding([2, 0])
    .into()
}

/// Branch and tag names by the commit they point at, for the history search: grouped once, not
/// looked up in every ref for every commit.
fn ref_names_by_commit(session: &WorktreeSession) -> HashMap<&str, Vec<&str>> {
    let branches = session.state.branches.iter().map(|branch| (branch.tip.as_str(), branch.name.as_str()));
    let tags = session.state.tags.iter().map(|tag| (tag.commit_id.as_str(), tag.name.as_str()));
    let mut names: HashMap<&str, Vec<&str>> = HashMap::new();
    for (tip, name) in branches.chain(tags) {
        names.entry(tip).or_default().push(name);
    }
    names
}

/// A worktree's working changes, in the Refs column: the outlined pill with the edit mark, in
/// the worktree's colour, so it cannot pass for a branch or tag. Cut at the column's edge if
/// it must be; the row's hover text names the worktree and its folder whole.
/// What the Refs column needs to show a WIP row's label whole: the same room
/// [`wip_refs_cell`] gives its text, plus the label.
fn wip_refs_need(wip: &WipRow, reading: Reading) -> f32 {
    let size = pill_size(reading);
    CELL_PAD * 2.0 + size + PILL_MARK_GAP + PILL_PAD_X * 2.0 + 2.0 + crate::text_measure::room_for(&wip.label, reading.mono, size)
}

fn wip_refs_cell<'a>(wip: &WipRow, worktree: Color, width: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let size = pill_size(reading);
    let text_room = width - CELL_PAD * 2.0 - size - PILL_MARK_GAP - PILL_PAD_X * 2.0 - 2.0;
    let pill = container(
        row![
            glyph(Icon::Edit, size, worktree, &reading),
            text(crate::text_measure::ellipsize(&wip.label, reading.mono, size, text_room))
                .font(reading.mono)
                .size(size)
                .wrapping(Wrapping::None)
                .style(move |_| text::Style { color: Some(worktree) }),
        ]
        .spacing(PILL_MARK_GAP)
        .align_y(Alignment::Center),
    )
    .height(Length::Fixed(PILL_HEIGHT))
    .align_y(Alignment::Center)
    .padding([PILL_PAD_Y, PILL_PAD_X])
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.bg_raised)),
        text_color: Some(worktree),
        border: Border { color: worktree, width: 1.0, radius: tokens.radius.tag.into() },
        shadow: Shadow::default(),
    });
    container(pill)
        .width(Length::Fixed(width))
        .height(Length::Fixed(ROW_HEIGHT))
        .padding(iced::Padding { left: CELL_PAD, ..iced::Padding::ZERO })
        .align_y(Alignment::Center)
        .clip(true)
        .into()
}

/// "Uncommitted changes · 78 files · active", in the Description column of a WIP row.
fn wip_summary<'a>(wip: &WipRow, width: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let files = if wip.changes == 1 { "1 file".to_string() } else { format!("{} files", wip.changes) };
    let active = if wip.active { " · active" } else { "" };
    container(
        text(format!("Uncommitted changes · {files}{active}"))
            .font(reading.font)
            .size(reading.size)
            .wrapping(Wrapping::None)
            .style(move |_| text::Style { color: Some(tokens.text_muted) }),
    )
    .width(Length::Fixed(width))
    .height(Length::Fixed(ROW_HEIGHT))
    .padding([0.0, CELL_PAD])
    .align_y(Alignment::Center)
    .clip(true)
    .into()
}

/// `content` with `tip` shown under it on hover, in the tab strip's tooltip style.
pub(super) fn hover_tip<'a>(
    content: Element<'a, Message>,
    tip: String,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    hover_tip_at(content, tip, tooltip::Position::Bottom, tokens, reading)
}

/// [`hover_tip`], placed where it does not cover what is next to be pointed at.
pub(super) fn hover_tip_at<'a>(
    content: Element<'a, Message>,
    tip: String,
    position: tooltip::Position,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    // Nothing to say: the wrapper stays, so the row's place in the tree does not change, but
    // it draws nothing.
    if tip.is_empty() {
        return tooltip(content, Space::new(Length::Shrink, Length::Shrink), position).into();
    }
    tooltip(
        content,
        container(text(tip).font(reading.mono).size(crate::appearance::step_down(reading.mono_size, 1.0, 10.0)))
            .padding([4, 8])
            .style(move |_theme: &Theme| container::Style {
                background: Some(Background::Color(tokens.bg_app)),
                text_color: Some(tokens.text_primary),
                border: Border {
                    color: tokens.border,
                    width: 1.0,
                    radius: tokens.radius.tooltip.into(),
                },
                shadow: Shadow::default(),
            }),
        position,
    )
    .into()
}

/// The widest a whole-name tip is drawn before it wraps: room for "Switch to workspace: " and a
/// 40-character name (`MAX_SET_NAME`) at the largest text size.
pub(super) const WHOLE_TIP_MAX: f32 = 720.0;

/// The width of a tip that shows all of `tip`: what the text takes, with some to spare, never more
/// than [`WHOLE_TIP_MAX`]. A longer one wraps inside it.
pub(super) fn whole_tip_width(tip: &str, reading: Reading) -> f32 {
    let size = crate::appearance::step_down(reading.mono_size, 1.0, 10.0);
    (crate::text_measure::width(tip, reading.mono, size) * 1.05 + 16.0 + 16.0).min(WHOLE_TIP_MAX)
}

/// [`hover_tip_at`] for a name that must be read whole: the box is as wide as the text needs, and
/// wraps past [`WHOLE_TIP_MAX`] rather than cutting the name.
pub(super) fn hover_tip_whole<'a>(
    content: Element<'a, Message>,
    tip: String,
    position: tooltip::Position,
    tokens: DesignTokens,
    reading: Reading,
) -> Element<'a, Message> {
    let width = whole_tip_width(&tip, reading);
    tooltip(
        content,
        container(
            text(tip)
                .font(reading.mono)
                .size(crate::appearance::step_down(reading.mono_size, 1.0, 10.0))
                .wrapping(iced::widget::text::Wrapping::Word),
        )
        .padding([4, 8])
        .width(Length::Fixed(width))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(tokens.bg_app)),
            text_color: Some(tokens.text_primary),
            border: Border { color: tokens.border, width: 1.0, radius: tokens.radius.tooltip.into() },
            shadow: Shadow::default(),
        }),
        position,
    )
    .into()
}

/// A ref at a commit, in the colour of the line it sits on, so a coloured line in the graph
/// can be told by name: the blue line is the branch whose pill is blue. A branch checked out
/// in a worktree is in that worktree's colour, and so is its line below. The shape says
/// the kind: filled for the checkout, outlined for a worktree or branch, faint for a remote
/// (with its cloud mark), neutral for a tag.
/// The menu a pill opens: the branch's, the remote branch's or the tag's.
fn pill_target(pill: &RefPill, commit_id: &str) -> ContextTarget {
    let (name, tip) = (pill.name.clone(), commit_id.to_string());
    match pill.kind {
        RefPillKind::Head | RefPillKind::Worktree | RefPillKind::Local => ContextTarget::LocalBranch { name, tip },
        RefPillKind::Remote => ContextTarget::RemoteBranch { name, tip },
        RefPillKind::Tag => ContextTarget::Tag { name, commit_id: tip },
    }
}

/// One ref, as Zed draws it: outlined in its line's colour on a dark fill, its name in
/// monospace, ended with "…" when it does not fit `room`. The checked-out branch reads
/// "✓ HEAD → name"; a worktree keeps its own mark, a tag its tag.
fn ref_pill<'a>(pill: &RefPill, lane: Color, room: f32, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let size = pill_size(reading);
    let (mark, ink) = match pill.kind {
        RefPillKind::Head => (Icon::Check, lane),
        RefPillKind::Worktree => (Icon::Worktree, tokens.text_primary),
        RefPillKind::Tag => (Icon::Tag, tokens.text_primary),
        RefPillKind::Local | RefPillKind::Remote => (Icon::Branch, tokens.text_primary),
    };
    let label = pill_label(pill);
    let text_room = room - size - PILL_MARK_GAP - PILL_PAD_X * 2.0 - 2.0;
    container(
        row![
            glyph(mark, size, lane, &reading),
            text(crate::text_measure::ellipsize(&label, reading.mono, size, text_room))
                .font(reading.mono)
                .size(size)
                .wrapping(Wrapping::None)
                .style(move |_| text::Style { color: Some(ink) }),
        ]
        .spacing(PILL_MARK_GAP)
        .align_y(Alignment::Center),
    )
    .height(Length::Fixed(PILL_HEIGHT))
    .align_y(Alignment::Center)
    .padding([PILL_PAD_Y, PILL_PAD_X])
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(tokens.bg_raised)),
        text_color: Some(ink),
        border: Border { color: lane, width: 1.0, radius: tokens.radius.tag.into() },
        shadow: Shadow::default(),
    })
    .into()
}

/// Between a pill's mark and its name.
const PILL_MARK_GAP: f32 = 4.0;

/// The text a pill shows, before it is cut to fit.
fn pill_label(pill: &RefPill) -> String {
    match pill.kind {
        RefPillKind::Head => format!("HEAD → {}", pill.label),
        _ => pill.label.clone(),
    }
}

fn node_mark_for(pills: &[RefPill]) -> NodeMark {
    match primary_node_kind(pills) {
        Some(RefPillKind::Remote) => NodeMark::Remote,
        Some(RefPillKind::Worktree) => NodeMark::Worktree,
        Some(RefPillKind::Head) | Some(RefPillKind::Local) => NodeMark::Local,
        Some(RefPillKind::Tag) | None => NodeMark::Plain,
    }
}

/// A row of the table. `flow`: the commit waits to come in or to go out, and has a little of
/// that colour behind it, under the pointer and selected too.
pub(super) fn commit_style(
    tokens: DesignTokens,
    status: Status,
    selected: bool,
    flow: Option<Flow>,
) -> iced::widget::button::Style {
    let hot = matches!(status, Status::Hovered | Status::Pressed);
    let ground = if selected || hot { tokens.border } else { Color::TRANSPARENT };
    iced::widget::button::Style {
        background: Some(Background::Color(tokens.washed(ground, tokens.bg_sidebar, flow))),
        text_color: tokens.text_primary,
        border: Border::default(),
        shadow: Shadow::default(),
    }
}

#[cfg(test)]
mod measured_rows_tests {
    use super::*;
    use crate::dates::Dates;
    use crate::ref_pills::RefPillKind;

    fn reading() -> Reading {
        Reading { font: iced::Font::DEFAULT, mono: iced::Font::MONOSPACE, size: 13.0, mono_size: 13.0, dates: Default::default() }
    }

    #[test]
    fn the_date_column_makes_room_for_am_and_pm_unless_its_width_was_dragged() {
        let widths = |clock, date| {
            let dates = core_domain::DateChoices { clock, ..Default::default() };
            widths_with_room(&HistoryColumnWidths { date, author: Some(90), ..Default::default() }, Reading { dates, ..reading() })
        };
        let twelve = widths(core_domain::ClockChoice::AmPm, None);
        let shown = Dates::of(core_domain::DateChoices { clock: core_domain::ClockChoice::AmPm, ..Default::default() }).log_datetime(1_793_200_680);
        let room = f32::from(twelve.date.expect("wider than the usual column")) - CELL_PAD * 2.0;
        assert_eq!(crate::text_measure::ellipsize(&shown, reading().font, reading().size, room), shown, "never cut");
        assert_eq!(twelve.author, Some(90));
        assert_eq!(widths(core_domain::ClockChoice::AmPm, Some(60)).date, Some(60));
    }

    fn pill(name: &str) -> RefPill {
        RefPill { label: name.into(), name: name.into(), kind: RefPillKind::Worktree, ahead: 0, behind: 0, worktree: None }
    }

    #[test]
    fn headings_scrolled_out_of_view_go_and_the_one_cut_through_keeps_its_visible_part() {
        use HistoryColumn::*;
        let columns = Columns { refs: 100.0, graph: 50.0, description: 240.0, when: 128.0, author: 110.0, hash: 76.0 };
        let names = |x| visible_headings(&columns, x).into_iter().map(|(column, _)| column).collect::<Vec<_>>();

        assert_eq!(names(0.0), HistoryColumn::ALL.to_vec());
        assert_eq!(visible_headings(&columns, 30.0)[0], (Refs, 70.0));
        assert_eq!(visible_headings(&columns, 121.0)[0], (Graph, 30.0), "Refs and its divider are gone");
        assert_eq!(names(160.0), vec![Description, Date, Author, Commit]);
        // What is left is exactly the table less what was scrolled away, so titles stay over
        // their columns.
        for x in [0.0, 30.0, 121.0, 160.0, 400.0] {
            let shown: f32 = visible_headings(&columns, x).iter().map(|(_, width)| width).sum();
            let gaps = (visible_headings(&columns, x).len() - 1) as f32 * COL_GAP;
            assert_eq!(shown + gaps, columns.total() - x, "scrolled {x}");
        }
    }

    /// The window is built, so a widget nested in a way iced rejects fails here, not at launch.
    #[test]
    fn the_history_builds_at_any_width_whether_or_not_its_columns_fit() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(test_support::FakeGitRepository::ok()));
        for width in [40.0, 640.0, 2_000.0] {
            for sized in [None, Some(900)] {
                app.settings.history_columns.description = sized;
                let selection = Selection::Branch { name: "main".into(), current: true };
                drop(history_table(&app, &selection, width, app.tokens, reading()));
            }
        }
    }

    #[test]
    fn a_row_or_card_that_waits_has_its_colour_behind_it_and_the_others_are_as_they_were() {
        let tokens = DesignTokens::deep_focus();
        let fill = |style: iced::widget::button::Style| match style.background {
            Some(Background::Color(colour)) => colour,
            other => panic!("{other:?}"),
        };
        let mix = crate::code_themes::mix;
        // The table: clear when nothing waits; else the colour over the panel, and over the
        // selection's grey when selected.
        assert_eq!(fill(commit_style(tokens, Status::Active, false, None)), Color::TRANSPARENT);
        assert_eq!(fill(commit_style(tokens, Status::Active, true, None)), tokens.border);
        assert_eq!(fill(commit_style(tokens, Status::Active, false, Some(Flow::Incoming))), mix(tokens.bg_sidebar, tokens.incoming, 0.12));
        assert_eq!(fill(commit_style(tokens, Status::Active, true, Some(Flow::Outgoing))), mix(tokens.border, tokens.outgoing, 0.12));
        // A card likewise, and its border still says which is selected.
        assert_eq!(fill(card_style(tokens, Status::Active, false, false, None)), tokens.bg_sidebar);
        assert_eq!(fill(card_style(tokens, Status::Active, false, false, Some(Flow::Outgoing))), mix(tokens.bg_sidebar, tokens.outgoing, 0.12));
        let selected = card_style(tokens, Status::Active, true, true, Some(Flow::Incoming));
        assert_eq!(fill(selected), mix(tokens.bg_raised, tokens.incoming, 0.12));
        assert_eq!(selected.border.color, tokens.accent_primary);
    }

    /// A long summary ran out of its card's right edge and was cut by the pane (grego,
    /// 2026-12-31): the card's text has the room the card has, and ends with "…" as the
    /// table's does.
    #[test]
    fn a_cards_summary_is_cut_to_the_room_inside_the_card() {
        let reading = reading();
        // A pane 700 px wide between its paddings, with a graph 40 px wide beside the cards.
        let room = card_text_room(700.0, 40.0);
        assert_eq!(room, 700.0 - 40.0 - COL_GAP - CARD_PADDING[1] * 2.0 - CARD_BORDER * 2.0);
        let long = "Merge branch 'migration/a-long-branch-name-for-the-test' of https://example.com/organisation/a%20project/_git/repository into migration";
        let shown = card_summary(long, room, reading);
        assert!(shown.ends_with('…') && long.starts_with(shown.trim_end_matches('…')), "{shown}");
        assert!(crate::text_measure::width(&shown, reading.font, reading.size) <= room, "it fits the card");
        assert_eq!(card_summary("Update csproj", room, reading), "Update csproj", "a short one is as it is");
        // A pane too narrow for any text leaves no negative room.
        assert_eq!(card_text_room(30.0, 40.0), 0.0);
    }

    /// A card had a small arrow in place of its commit icon, in the hash's own violet: too like
    /// the icon it stood for to be seen. The table's arrow is as tall as the text.
    #[test]
    fn a_card_marks_a_commit_on_no_remote_with_the_arrow_the_table_has() {
        let tokens = DesignTokens::deep_focus();
        let table = flow_arrow(Flow::Outgoing, tokens, reading());
        assert_eq!((table.glyph, table.size, table.ink), ("\u{2191}", 13.0, tokens.outgoing), "as tall as the text, in outgoing's violet");
        assert_eq!(card_hash_mark(row_flow(true, false), tokens, reading()), CardHashMark::Waiting(table), "the card has the table's arrow");
        assert_eq!(card_hash_mark(row_flow(false, false), tokens, reading()), CardHashMark::Commit, "a pushed commit keeps its icon");
    }

    #[test]
    fn a_fetched_commit_in_no_local_branch_has_a_blue_down_arrow_in_the_table_and_on_a_card() {
        let tokens = DesignTokens::deep_focus();
        let arrow = flow_arrow(Flow::Incoming, tokens, reading());
        assert_eq!((arrow.glyph, arrow.size, arrow.ink), ("\u{2193}", 13.0, tokens.incoming));
        assert_eq!(row_flow(false, true), Some(Flow::Incoming));
        assert_eq!(card_hash_mark(row_flow(false, true), tokens, reading()), CardHashMark::Waiting(arrow));
    }

    #[test]
    fn cards_are_as_wide_as_the_pane_and_only_the_table_scrolls_sideways() {
        let pane = 600.0 + LIST_PAD_X * 2.0;
        assert_eq!(list_extent(false, 900.0, 600.0), (true, 900.0 + LIST_PAD_X * 2.0), "columns wider than the pane scroll");
        assert_eq!(list_extent(false, 500.0, 600.0), (false, pane), "columns that fit fill it");
        assert_eq!(list_extent(true, 900.0, 600.0), (false, pane), "a card has no columns to scroll to");
    }

    /// A tab that was not in front when the history changed between cards and the table: a tab
    /// of a repository left for another has no part in what `update` does to the open ones.
    #[test]
    fn rows_laid_out_for_the_table_are_laid_out_again_when_the_tab_is_shown_as_cards() {
        let mut app = GitApp::with_repo(std::sync::Arc::new(test_support::FakeGitRepository::ok()));
        let commits = (0..3)
            .map(|at| Commit { id: format!("{at:040x}"), parent_ids: vec![], author: "a".into(), message: format!("subject {at}"), timestamp: 0 })
            .collect();
        let _ = app.update(Message::RepositoryLoaded(app.active_key(), vec![core_domain::ViewEvent::LogUpdated(commits)]));
        let selection = Selection::Branch { name: "main".into(), current: true };
        let heights = |app: &GitApp| {
            drop(history_table(app, &selection, 900.0, app.tokens, reading()));
            let index = app.session().history_index.borrow();
            index.as_ref().expect("an index").rows.iter().map(|row| row.height).collect::<Vec<_>>()
        };
        assert_eq!(heights(&app), vec![ROW_HEIGHT; 3], "the table first");

        // The setting alone, as a tab that was away finds it on its return.
        app.settings.history_cards = true;

        assert_eq!(heights(&app), vec![CARD_HEIGHT; 3], "a card has room for its two lines");
    }

    #[test]
    fn a_pill_opens_the_menu_of_the_ref_it_names() {
        let at = "abcdef0";
        let mut pill = pill("feature/x");
        assert_eq!(pill_target(&pill, at), ContextTarget::LocalBranch { name: "feature/x".into(), tip: at.into() });
        pill.kind = RefPillKind::Remote;
        pill.name = "origin/feature/x".into();
        assert_eq!(pill_target(&pill, at), ContextTarget::RemoteBranch { name: "origin/feature/x".into(), tip: at.into() });
        pill.kind = RefPillKind::Tag;
        pill.name = "v1.2".into();
        assert_eq!(pill_target(&pill, at), ContextTarget::Tag { name: "v1.2".into(), commit_id: at.into() });
    }

    #[test]
    fn rows_of_unpushed_commits_are_marked_when_the_index_is_built() {
        use core_domain::ViewEvent;
        let mut app = GitApp::with_repo(std::sync::Arc::new(test_support::FakeGitRepository::ok()));
        let key = app.active_key();
        let commit = |id: &str, parent: Option<&str>| Commit {
            id: id.into(),
            parent_ids: parent.map(str::to_string).into_iter().collect(),
            author: "a".into(),
            message: "m".into(),
            timestamp: 0,
        };
        let commits = vec![commit("abc1234", Some("def5678")), commit("def5678", None)];
        let _ = app.update(Message::RepositoryLoaded(
            key,
            vec![
                ViewEvent::LogUpdated(commits),
                ViewEvent::UnpushedUpdated(vec!["abc1234".into()]),
                ViewEvent::IncomingUpdated(core_domain::FetchedAhead { commits: vec!["def5678".into()], upstream_tips: vec![] }),
            ],
        ));
        let session = app.session();
        let index_key = index_key(&app, session, reading());

        let index = build_index(&app, session, index_key, reading());

        let marked: Vec<(&str, bool, bool)> = index.rows.iter().map(|row| (row.commit_id.as_str(), row.unpushed, row.incoming)).collect();
        assert_eq!(marked, vec![("abc1234", true, false), ("def5678", false, true)]);
    }

    /// Filtered to a branch that was ↓86, the graph showed none of the 86 (2026-12-31): the
    /// filter kept what the branch's own tip reaches, and what was fetched is not that yet.
    #[test]
    fn a_branch_filter_keeps_what_was_fetched_for_that_branch() {
        use core_domain::{Branch, FetchedAhead, ViewEvent};
        let mut app = GitApp::with_repo(std::sync::Arc::new(test_support::FakeGitRepository::ok()));
        let key = app.active_key();
        let commit = |id: &str, parent: Option<&str>| Commit {
            id: id.into(),
            parent_ids: parent.map(str::to_string).into_iter().collect(),
            author: "a".into(),
            message: "m".into(),
            timestamp: 0,
        };
        let branch = |name: &str, tip: &str, is_remote: bool, is_head: bool| Branch { name: name.into(), is_remote, is_head, tip: tip.into(), ahead: 0, behind: 0 };
        // topic is at `mine`; origin/topic has `theirs` on top of the shared `base`. main is
        // elsewhere, with a fetched commit of its own that the filter must leave out.
        let commits = vec![commit("theirs", Some("base")), commit("mine", Some("base")), commit("mainnew", Some("mainold")), commit("mainold", None), commit("base", None)];
        let _ = app.update(Message::RepositoryLoaded(
            key,
            vec![
                ViewEvent::LogUpdated(commits),
                ViewEvent::BranchesUpdated(vec![
                    branch("main", "mainold", false, true),
                    branch("topic", "mine", false, false),
                    branch("origin/topic", "theirs", true, false),
                    branch("origin/main", "mainnew", true, false),
                ]),
                ViewEvent::IncomingUpdated(FetchedAhead {
                    commits: vec!["theirs".into(), "mainnew".into()],
                    upstream_tips: vec![("topic".into(), "theirs".into()), ("main".into(), "mainnew".into())],
                }),
            ],
        ));
        let shown = |app: &GitApp| -> Vec<(String, bool)> {
            let session = app.session();
            let index = build_index(app, session, index_key(app, session, reading()), reading());
            index.rows.iter().map(|row| (row.commit_id.clone(), row.incoming)).collect()
        };
        let row = |id: &str, incoming: bool| (id.to_string(), incoming);

        app.session_mut().branch_filter = Some("topic".into());
        assert_eq!(shown(&app), vec![row("theirs", true), row("mine", false), row("base", false)]);

        // Focus on the checked-out branch does the same for it.
        app.session_mut().branch_filter = None;
        app.session_mut().focus_current_branch = true;
        assert_eq!(shown(&app), vec![row("mainnew", true), row("mainold", false)]);

        // A remote branch filtered by its own name is what it reaches, as before.
        app.session_mut().focus_current_branch = false;
        app.session_mut().branch_filter = Some("origin/topic".into());
        assert_eq!(shown(&app), vec![row("theirs", true), row("base", false)]);
    }

    #[test]
    fn the_count_after_the_first_ref_grows_with_its_digits() {
        assert!(more_width(12, reading()) > more_width(3, reading()));
    }
}

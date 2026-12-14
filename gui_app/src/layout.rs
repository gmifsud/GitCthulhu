//! Staging on the left, history in the middle, inspector on the right.
//!
//! Default preset stacks the graph above the diff in the middle column so the
//! description column keeps width while Diff still has a full middle span.

use core_domain::{PaneSplits, WindowLayout};
use iced::widget::pane_grid::{Axis, Configuration, Node, Split, State};

/// Left staging column share of the window.
pub(crate) const FILES_RATIO: f32 = 0.22;
/// Of the remainder, share given to Graph (+ Diff) versus the Inspector.
pub(crate) const GRAPH_RATIO: f32 = 0.68;
/// Graph's share of the Graph/Diff split when that split is a height. History is what you
/// read first; the diff below it is often empty until something is selected.
pub(crate) const STACKED_MIDDLE_RATIO: f32 = 0.62;
/// Top (History | Inspector) share of the window height in the Log preset; the diff spans
/// the full width underneath, as in the JetBrains Git log.
pub(crate) const LOG_MIDDLE_RATIO: f32 = 0.64;
/// Diff's share of Diff|Inspector when Columns places them side by side.
pub(crate) const COLUMNS_MIDDLE_RATIO: f32 = 0.50;

/// Explorer width before the user drags it. JetBrains keeps tool windows at a pixel width,
/// so narrowing the window narrows the log, not the tree.
pub(crate) const FILES_PX: f32 = 280.0;

/// Standard, least and greatest width of the pinned column of repositories and worktrees.
pub(crate) const SIDEBAR_PX: f32 = 236.0;
pub(crate) const MIN_SIDEBAR_PX: f32 = 200.0;
pub(crate) const MAX_SIDEBAR_PX: f32 = 480.0;
/// The strip beside that column, held to size it.
pub(crate) const SIDEBAR_EDGE: f32 = 5.0;

/// The widest the column may be drawn in a window this wide, in whole px: two fifths of it, so there is room
/// for the work. Zero is a window that has not said how wide it is.
pub(crate) fn most_sidebar_px(window: f32) -> f32 {
    if window <= 0.0 {
        return MAX_SIDEBAR_PX;
    }
    (window * 0.4).floor().clamp(MIN_SIDEBAR_PX, MAX_SIDEBAR_PX)
}

/// The Files split ratio that keeps the Explorer `px` wide in a window `width` wide, within
/// the same bounds a drag is held to.
pub(crate) fn files_ratio_for(px: f32, width: f32) -> f32 {
    if width <= 0.0 {
        return FILES_RATIO;
    }
    (px / width).clamp(MIN_FILES_RATIO, MAX_FILES_RATIO)
}

/// Floor for the left staging ratio (avoids crushing Stage).
pub(crate) const MIN_FILES_RATIO: f32 = 0.16;
pub(crate) const MAX_FILES_RATIO: f32 = 0.36;
/// Floor for the middle history share of the post-staging remainder.
pub(crate) const MIN_GRAPH_RATIO: f32 = 0.50;
pub(crate) const MAX_GRAPH_RATIO: f32 = 0.82;
/// Centre column share (Graph+Diff vs Inspector) when [`HunkMode::Wide`] is active.
pub(crate) const WIDE_GRAPH_RATIO: f32 = 0.78;
/// Graph share of the Graph/Diff stack when Wide is active (more room for Diff).
pub(crate) const WIDE_MIDDLE_RATIO: f32 = 0.36;

/// Diff presentation relative to the graph and side rails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum HunkMode {
    #[default]
    Beside,
    Wide,
    Focus,
}

impl HunkMode {
    /// Toolbar cycle: Beside ↔ Wide (Focus is explicit only).
    pub(crate) fn cycle(self) -> Self {
        match self {
            Self::Beside => Self::Wide,
            Self::Wide | Self::Focus => Self::Beside,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkspacePane {
    Graph,
    Inspector,
    Diff,
    Files,
}

/// Which arrangement the top bar is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LayoutPreset {
    /// JetBrains Git log: Files | (Graph | Inspector) over a full-width Diff.
    Log,
    /// Files | Graph | Diff | Inspector
    Columns,
    /// Files | (Graph / Diff) | Inspector
    InspectorOverDiff,
    /// Files / Graph / Diff / Inspector
    Stacked,
}

impl LayoutPreset {
    pub(crate) const DEFAULT: Self = Self::Log;
    pub(crate) const COUNT: usize = 4;

    pub(crate) fn index(self) -> usize {
        match self {
            Self::Columns => 0,
            Self::InspectorOverDiff => 1,
            Self::Stacked => 2,
            Self::Log => 3,
        }
    }

    pub(crate) const ALL: [Self; Self::COUNT] = [Self::Log, Self::Columns, Self::InspectorOverDiff, Self::Stacked];

    /// The name the settings file knows it by. Never shown, and never to change.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Log => "log",
            Self::Columns => "columns",
            Self::InspectorOverDiff => "inspector-over-diff",
            Self::Stacked => "stacked",
        }
    }

    /// The preset saved as `key`; the standard one for a name this build does not know.
    pub(crate) fn from_key(key: &str) -> Self {
        Self::ALL.into_iter().find(|preset| preset.key() == key).unwrap_or(Self::DEFAULT)
    }

    /// The Explorer is beside the rest, so it is held at a width rather than a share.
    pub(crate) fn explorer_is_a_width(self) -> bool {
        self != Self::Stacked
    }

    /// Next preset in the top-bar cycle (Ctrl+Shift+L).
    pub(crate) fn next(self) -> Self {
        match self {
            Self::Log => Self::Columns,
            Self::Columns => Self::InspectorOverDiff,
            Self::InspectorOverDiff => Self::Stacked,
            Self::Stacked => Self::Log,
        }
    }
}

/// The three splitter positions for one preset.
///
/// `files` is the outer split (staging against everything else). `graph` is the
/// split between the history column (or history+diff stack) and the inspector.
/// `middle` is Graph vs Diff.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LayoutRatios {
    pub graph: f32,
    pub middle: f32,
    pub files: f32,
}

impl LayoutRatios {
    pub(crate) fn for_preset(preset: LayoutPreset) -> Self {
        Self {
            files: FILES_RATIO,
            graph: GRAPH_RATIO,
            middle: match preset {
                LayoutPreset::Log => LOG_MIDDLE_RATIO,
                LayoutPreset::Columns => COLUMNS_MIDDLE_RATIO,
                LayoutPreset::InspectorOverDiff | LayoutPreset::Stacked => STACKED_MIDDLE_RATIO,
            },
        }
    }

    pub(crate) fn for_hunk_mode(self, mode: HunkMode) -> Self {
        match mode {
            HunkMode::Beside | HunkMode::Focus => self,
            HunkMode::Wide => Self {
                graph: self.graph.clamp(WIDE_GRAPH_RATIO, MAX_GRAPH_RATIO),
                middle: self.middle.min(WIDE_MIDDLE_RATIO),
                files: self.files,
            },
        }
    }

    pub(crate) fn clamp_slot(&mut self, slot: RatioSlot, ratio: f32) {
        match slot {
            RatioSlot::Files => {
                self.files = ratio.clamp(MIN_FILES_RATIO, MAX_FILES_RATIO);
            }
            RatioSlot::Graph => {
                self.graph = ratio.clamp(MIN_GRAPH_RATIO, MAX_GRAPH_RATIO);
            }
            RatioSlot::Middle => {
                self.middle = ratio.clamp(0.25, 0.75);
            }
        }
    }
}

pub(crate) fn default_ratios() -> [LayoutRatios; LayoutPreset::COUNT] {
    [
        LayoutRatios::for_preset(LayoutPreset::Columns),
        LayoutRatios::for_preset(LayoutPreset::InspectorOverDiff),
        LayoutRatios::for_preset(LayoutPreset::Stacked),
        LayoutRatios::for_preset(LayoutPreset::Log),
    ]
}

/// A ratio in whole thousandths, as it is saved.
fn thousandths(ratio: f32) -> u16 {
    (ratio * 1_000.0).round() as u16
}

/// The splits worth saving: those the user moved, of each preset.
pub(crate) fn saved_splits(ratios: &[LayoutRatios; LayoutPreset::COUNT]) -> Vec<PaneSplits> {
    LayoutPreset::ALL
        .into_iter()
        .filter_map(|preset| {
            let (now, standard) = (ratios[preset.index()], LayoutRatios::for_preset(preset));
            let moved = |now: f32, standard: f32| (thousandths(now) != thousandths(standard)).then(|| thousandths(now));
            let splits = PaneSplits {
                preset: preset.key().to_string(),
                graph: moved(now.graph, standard.graph),
                middle: moved(now.middle, standard.middle),
                // Beside the rest, the Explorer's share follows the window; its width is saved.
                files: if preset.explorer_is_a_width() { None } else { moved(now.files, standard.files) },
            };
            (splits.graph.is_some() || splits.middle.is_some() || splits.files.is_some()).then_some(splits)
        })
        .collect()
}

/// Every preset's ratios as saved, held to the bounds a drag is: a settings file may hold
/// anything.
pub(crate) fn restored_ratios(saved: &WindowLayout) -> [LayoutRatios; LayoutPreset::COUNT] {
    let mut ratios = default_ratios();
    for splits in &saved.splits {
        let Some(preset) = LayoutPreset::ALL.into_iter().find(|preset| preset.key() == splits.preset) else {
            continue;
        };
        let own = &mut ratios[preset.index()];
        for (slot, share) in
            [(RatioSlot::Graph, splits.graph), (RatioSlot::Middle, splits.middle), (RatioSlot::Files, splits.files)]
        {
            if let Some(share) = share {
                own.clamp_slot(slot, f32::from(share) / 1_000.0);
            }
        }
    }
    ratios
}

/// Which ratio a splitter writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RatioSlot {
    Graph,
    Middle,
    Files,
}

/// The panes of `preset`. Without the Diff (it is in its own window) the panes around it
/// close up: Columns becomes Graph | Inspector, the rest lose the Graph/Diff split.
pub(crate) fn new_panes(
    preset: LayoutPreset,
    ratios: &LayoutRatios,
    show_files: bool,
    show_inspector: bool,
    show_diff: bool,
) -> State<WorkspacePane> {
    State::with_configuration(configuration(
        preset,
        ratios,
        show_files,
        show_inspector,
        show_diff,
    ))
}

/// Split handles produced by the latest [`new_panes`] call.
pub(crate) fn split_slots(state: &State<WorkspacePane>) -> Vec<(Split, RatioSlot)> {
    let mut slots = Vec::new();
    collect_slots(state.layout(), state, &mut slots);
    slots
}

fn configuration(
    preset: LayoutPreset,
    ratios: &LayoutRatios,
    show_files: bool,
    show_inspector: bool,
    show_diff: bool,
) -> Configuration<WorkspacePane> {
    if preset == LayoutPreset::Log {
        let top = if show_inspector {
            split(
                Axis::Vertical,
                ratios.graph,
                Configuration::Pane(WorkspacePane::Graph),
                Configuration::Pane(WorkspacePane::Inspector),
            )
        } else {
            Configuration::Pane(WorkspacePane::Graph)
        };
        let centre = if show_diff {
            split(Axis::Horizontal, ratios.middle, top, Configuration::Pane(WorkspacePane::Diff))
        } else {
            top
        };
        return if show_files {
            split(Axis::Vertical, ratios.files, Configuration::Pane(WorkspacePane::Files), centre)
        } else {
            centre
        };
    }
    let history = match preset {
        LayoutPreset::Columns => match (show_diff, show_inspector) {
            (true, true) => Some(split(
                Axis::Vertical,
                ratios.middle,
                Configuration::Pane(WorkspacePane::Diff),
                Configuration::Pane(WorkspacePane::Inspector),
            )),
            (true, false) => Some(Configuration::Pane(WorkspacePane::Diff)),
            (false, true) => Some(Configuration::Pane(WorkspacePane::Inspector)),
            (false, false) => None,
        },
        LayoutPreset::Log | LayoutPreset::InspectorOverDiff | LayoutPreset::Stacked => Some(if show_diff {
            split(
                middle_axis(preset),
                ratios.middle,
                Configuration::Pane(WorkspacePane::Graph),
                Configuration::Pane(WorkspacePane::Diff),
            )
        } else {
            Configuration::Pane(WorkspacePane::Graph)
        }),
    };

    let centre = match (preset, history) {
        (LayoutPreset::Columns, Some(right)) => split(
            Axis::Vertical,
            ratios.graph,
            Configuration::Pane(WorkspacePane::Graph),
            right,
        ),
        (_, None) => Configuration::Pane(WorkspacePane::Graph),
        (LayoutPreset::Log | LayoutPreset::InspectorOverDiff | LayoutPreset::Stacked, Some(history)) => {
            if show_inspector {
                split(
                    outer_axis(preset),
                    ratios.graph,
                    history,
                    Configuration::Pane(WorkspacePane::Inspector),
                )
            } else {
                history
            }
        }
    };

    if show_files {
        split(
            outer_axis(preset),
            ratios.files,
            Configuration::Pane(WorkspacePane::Files),
            centre,
        )
    } else {
        centre
    }
}

fn outer_axis(preset: LayoutPreset) -> Axis {
    match preset {
        LayoutPreset::Log | LayoutPreset::Columns | LayoutPreset::InspectorOverDiff => Axis::Vertical,
        LayoutPreset::Stacked => Axis::Horizontal,
    }
}

fn middle_axis(preset: LayoutPreset) -> Axis {
    match preset {
        LayoutPreset::Columns => Axis::Vertical,
        LayoutPreset::Log | LayoutPreset::InspectorOverDiff | LayoutPreset::Stacked => Axis::Horizontal,
    }
}

fn split(
    axis: Axis,
    ratio: f32,
    a: Configuration<WorkspacePane>,
    b: Configuration<WorkspacePane>,
) -> Configuration<WorkspacePane> {
    Configuration::Split {
        axis,
        ratio,
        a: Box::new(a),
        b: Box::new(b),
    }
}

fn collect_slots(node: &Node, state: &State<WorkspacePane>, slots: &mut Vec<(Split, RatioSlot)>) {
    let Node::Split { id, a, b, .. } = node else {
        return;
    };
    if let Some(slot) = slot_for(&panes_under(a, state), &panes_under(b, state)) {
        slots.push((*id, slot));
    }
    collect_slots(a, state, slots);
    collect_slots(b, state, slots);
}

fn slot_for(left: &[WorkspacePane], right: &[WorkspacePane]) -> Option<RatioSlot> {
    if left == [WorkspacePane::Files] {
        return Some(RatioSlot::Files);
    }
    if left == [WorkspacePane::Graph] && right == [WorkspacePane::Diff] {
        return Some(RatioSlot::Middle);
    }
    // Log preset: the (History | Inspector) row against the full-width Diff.
    if left == [WorkspacePane::Graph, WorkspacePane::Inspector] && right == [WorkspacePane::Diff] {
        return Some(RatioSlot::Middle);
    }
    if left == [WorkspacePane::Diff] && right == [WorkspacePane::Inspector] {
        return Some(RatioSlot::Middle);
    }
    if left == [WorkspacePane::Graph] {
        return Some(RatioSlot::Graph);
    }
    if left == [WorkspacePane::Graph, WorkspacePane::Diff]
        || (left.contains(&WorkspacePane::Graph) && left.contains(&WorkspacePane::Diff))
    {
        return Some(RatioSlot::Graph);
    }
    None
}

fn panes_under(node: &Node, state: &State<WorkspacePane>) -> Vec<WorkspacePane> {
    match node {
        Node::Split { a, b, .. } => {
            let mut panes = panes_under(a, state);
            panes.extend(panes_under(b, state));
            panes
        }
        Node::Pane(pane) => state.get(*pane).copied().into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_explorer_keeps_its_pixel_width_within_the_drag_bounds() {
        assert_eq!(files_ratio_for(280.0, 1120.0), 0.25);
        assert_eq!(files_ratio_for(280.0, 400.0), MAX_FILES_RATIO);
        assert_eq!(files_ratio_for(280.0, 4000.0), MIN_FILES_RATIO);
        assert_eq!(files_ratio_for(280.0, 0.0), FILES_RATIO);
    }

    fn panes_of(state: &State<WorkspacePane>) -> Vec<WorkspacePane> {
        let mut panes: Vec<_> = state.iter().map(|(_, pane)| *pane).collect();
        panes.sort_by_key(|pane| *pane as u8);
        panes
    }

    #[test]
    fn columns_without_the_diff_keep_graph_and_inspector() {
        let ratios = LayoutRatios::for_preset(LayoutPreset::Columns);
        let state = new_panes(LayoutPreset::Columns, &ratios, false, true, false);
        assert_eq!(panes_of(&state), [WorkspacePane::Graph, WorkspacePane::Inspector]);
        let Node::Split { axis, ratio, .. } = state.layout() else {
            panic!("Graph | Inspector is one split");
        };
        assert_eq!(*axis, Axis::Vertical);
        assert_eq!(*ratio, ratios.graph);
        assert_eq!(split_slots(&state).iter().map(|(_, slot)| *slot).collect::<Vec<_>>(), [RatioSlot::Graph]);

        // Every preset loses only the Diff.
        for preset in LayoutPreset::ALL {
            let ratios = LayoutRatios::for_preset(preset);
            let without = new_panes(preset, &ratios, true, true, false);
            assert_eq!(
                panes_of(&without),
                [WorkspacePane::Graph, WorkspacePane::Inspector, WorkspacePane::Files],
                "{preset:?}"
            );
            let with = new_panes(preset, &ratios, true, true, true);
            assert!(panes_of(&with).contains(&WorkspacePane::Diff), "{preset:?}");
            let bare = new_panes(preset, &ratios, false, false, false);
            assert_eq!(panes_of(&bare), [WorkspacePane::Graph], "{preset:?}");
        }
    }
}

#[cfg(test)]
mod saved_tests {
    use super::*;

    #[test]
    fn only_moved_splits_are_saved_and_they_come_back() {
        let mut ratios = default_ratios();
        assert!(saved_splits(&ratios).is_empty(), "nothing moved, nothing saved");

        ratios[LayoutPreset::Log.index()].middle = 0.5;
        ratios[LayoutPreset::Log.index()].files = 0.31;
        ratios[LayoutPreset::Stacked.index()].files = 0.3;
        let saved = WindowLayout { splits: saved_splits(&ratios), ..Default::default() };

        assert_eq!(saved.splits.len(), 2);
        assert_eq!(saved.splits[0].files, None, "a share that follows the window is not the user's");
        let back = restored_ratios(&saved);
        assert_eq!(back[LayoutPreset::Log.index()].middle, 0.5);
        assert_eq!(back[LayoutPreset::Stacked.index()].files, 0.3);
        assert_eq!(saved_splits(&back), saved.splits, "reading and saving again changes nothing");
    }

    #[test]
    fn a_settings_file_cannot_crush_a_pane_or_name_a_preset_that_is_not_there() {
        let splits = |preset: &str, share| PaneSplits {
            preset: preset.into(),
            graph: Some(share),
            middle: Some(share),
            files: Some(share),
        };
        let saved = WindowLayout { splits: vec![splits("log", 0), splits("stacked", u16::MAX), splits("gone", 1)], ..Default::default() };
        let ratios = restored_ratios(&saved);
        let (log, stacked) = (ratios[LayoutPreset::Log.index()], ratios[LayoutPreset::Stacked.index()]);
        assert_eq!((log.graph, log.middle), (MIN_GRAPH_RATIO, 0.25));
        assert_eq!((stacked.graph, stacked.files), (MAX_GRAPH_RATIO, MAX_FILES_RATIO));

        for preset in LayoutPreset::ALL {
            assert_eq!(LayoutPreset::from_key(preset.key()), preset);
        }
        assert_eq!(LayoutPreset::from_key("gone"), LayoutPreset::DEFAULT);
        assert_eq!(LayoutPreset::from_key(""), LayoutPreset::DEFAULT);
    }
}

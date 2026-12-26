//! The second group of buttons beside Fetch, Pull, Push and Stash, in the header or on the
//! floating dock. A tool that is not built yet says so.

use crate::app::Message;
use crate::icons::Icon;
use crate::ref_admin::{RefMessage, RefQuestion};

/// Where a new branch starts when made from the dock: where the worktree is now.
const HEAD: &str = "HEAD";
/// What a tool that is still to be built says after its name.
const NOT_BUILT: &str = "(not built yet)";

/// One tool on the dock, in the order they stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DockTool {
    CreateBranch,
    Gitflow,
    Lfs,
    Bisect,
    CustomActions,
    Cleanup,
}

impl DockTool {
    pub(crate) const ALL: [DockTool; 6] = [
        DockTool::CreateBranch,
        DockTool::Gitflow,
        DockTool::Lfs,
        DockTool::Bisect,
        DockTool::CustomActions,
        DockTool::Cleanup,
    ];

    /// Whether the tools are drawn: wherever Fetch, Pull, Push and Stash are, in the header or
    /// on the floating dock, and not while the dock is hidden.
    pub(crate) fn shown(place: core_domain::DockPlace) -> bool {
        use core_domain::DockPlace;
        match place {
            DockPlace::Bar | DockPlace::Floating => true,
            DockPlace::Hidden => false,
        }
    }

    pub(crate) fn icon(self) -> Icon {
        match self {
            DockTool::CreateBranch => Icon::Branch,
            DockTool::Gitflow => Icon::Flow,
            DockTool::Lfs => Icon::Package,
            DockTool::Bisect => Icon::Bisect,
            DockTool::CustomActions => Icon::PlayCircle,
            DockTool::Cleanup => Icon::ClearAll,
        }
    }

    fn title(self) -> &'static str {
        match self {
            DockTool::CreateBranch => "Create branch…",
            DockTool::Gitflow => "Git flow…",
            DockTool::Lfs => "Git LFS…",
            DockTool::Bisect => "Bisect…",
            DockTool::CustomActions => "Custom actions…",
            DockTool::Cleanup => "Clean up: gc and prune…",
        }
    }

    /// What the tool does when pressed; `None` while it is not built.
    pub(crate) fn message(self) -> Option<Message> {
        match self {
            DockTool::CreateBranch => Some(Message::AskCreateBranchFrom(HEAD.to_string())),
            DockTool::Gitflow => Some(Message::Refs(RefMessage::AskFlow)),
            DockTool::Lfs => Some(Message::Refs(RefMessage::Ask(RefQuestion::Lfs))),
            DockTool::Bisect => Some(Message::Refs(RefMessage::Ask(RefQuestion::Bisect { good: String::new() }))),
            DockTool::Cleanup => Some(Message::Refs(RefMessage::Ask(RefQuestion::CleanUp))),
            DockTool::CustomActions => Some(Message::Custom(crate::custom_actions::CustomMessage::Open)),
        }
    }

    /// The tip under the pointer.
    pub(crate) fn tip(self) -> String {
        match self.message() {
            Some(_) => self.title().to_string(),
            None => format!("{} {NOT_BUILT}", self.title()),
        }
    }

    /// The key its tip is timed under.
    pub(crate) fn tip_key(self) -> &'static str {
        match self {
            DockTool::CreateBranch => "dock-create-branch",
            DockTool::Gitflow => "dock-gitflow",
            DockTool::Lfs => "dock-lfs",
            DockTool::Bisect => "dock-bisect",
            DockTool::CustomActions => "dock-custom-actions",
            DockTool::Cleanup => "dock-cleanup",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_six_tools_stand_in_the_order_asked_for_and_the_built_ones_work() {
        use DockTool::*;
        assert_eq!(DockTool::ALL.as_slice(), [CreateBranch, Gitflow, Lfs, Bisect, CustomActions, Cleanup]);
        assert!(matches!(CreateBranch.message(), Some(Message::AskCreateBranchFrom(from)) if from == "HEAD"));
        assert!(matches!(Cleanup.message(), Some(Message::Refs(RefMessage::Ask(RefQuestion::CleanUp)))));
        assert!(matches!(Gitflow.message(), Some(Message::Refs(RefMessage::AskFlow))));
        assert_eq!(Gitflow.tip(), "Git flow…");
        assert!(matches!(CustomActions.message(), Some(Message::Custom(crate::custom_actions::CustomMessage::Open))));
        assert_eq!(CustomActions.tip(), "Custom actions…");
        assert_eq!(CreateBranch.tip(), "Create branch…");
        assert_eq!(Cleanup.tip(), "Clean up: gc and prune…");
        assert!(matches!(Bisect.message(), Some(Message::Refs(RefMessage::Ask(RefQuestion::Bisect { good }))) if good.is_empty()));
        assert_eq!(Bisect.tip(), "Bisect…");
    }

    #[test]
    fn the_tools_stand_wherever_the_sync_buttons_do() {
        use core_domain::DockPlace;
        assert!(DockTool::shown(DockPlace::Bar), "in the header, which is where the buttons start");
        assert!(DockTool::shown(DockPlace::Floating));
        assert!(!DockTool::shown(DockPlace::Hidden));
    }

    #[test]
    fn every_tool_has_an_icon_and_a_tip_key_of_its_own() {
        let icons: std::collections::HashSet<_> = DockTool::ALL.iter().map(|tool| tool.icon().codepoint()).collect();
        let keys: std::collections::HashSet<_> = DockTool::ALL.iter().map(|tool| tool.tip_key()).collect();
        assert_eq!((icons.len(), keys.len()), (6, 6));
    }
}

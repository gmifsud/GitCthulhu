//! Pure business logic and ports. No UI framework and no Git implementation.

mod blame;
mod chosen_lines;
mod diff_window;
mod editor;
mod file_history;
mod graph_layout;
mod kind;
pub mod links;
mod model;
mod new_worktree;
mod ports;
mod remotes;
mod branches;
mod reflog;
mod sidebar;
mod state;
mod tidy;
mod working_set;

pub use blame::*;
pub use chosen_lines::{ChosenHunk, HunkBase, LineChoice};
pub use diff_window::*;
pub use editor::*;
pub use file_history::*;
pub use graph_layout::build_dag;
pub use kind::*;
pub use model::*;
pub use new_worktree::*;
pub use ports::*;
pub use remotes::*;
pub use branches::*;
pub use reflog::*;
pub use sidebar::*;
pub use state::*;
pub use tidy::*;
pub use working_set::*;

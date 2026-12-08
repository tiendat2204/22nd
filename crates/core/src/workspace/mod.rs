//! Workspace state without a UI framework: the pane split tree, tab groups per worktree,
//! `layout.json`, the dialog state machines and per-pane agent status.

pub mod add_repos;
pub mod closing;
pub mod commands;
pub mod core;
pub mod dialogs;
pub mod dialogs_flow;
pub mod focus_history;
pub mod frame_cache;
pub mod groups;
pub mod layout;
pub mod models;
pub mod pane_status;
pub mod panes;
pub mod program;
pub mod quick;
pub mod rebuild;
pub mod rename;
pub mod resume;
pub mod rex_menus;
pub mod rex_tabs;
pub mod sessions;
pub mod sidebar_move;
pub mod snapshot;
pub mod spawn;
pub mod tabs_ops;
#[cfg(test)]
mod tests;
pub mod undo_close;

pub use self::commands::Effects;
pub use self::core::{Tick, WorkspaceCore};
pub use self::dialogs_flow::{Dialog, DialogOutcome};

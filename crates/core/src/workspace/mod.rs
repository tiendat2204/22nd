//! Workspace state without a UI framework: the pane split tree, tab groups per worktree,
//! `layout.json`, the dialog state machines and per-pane agent status.

pub mod dialogs;
pub mod groups;
pub mod layout;
pub mod pane_status;
pub mod panes;

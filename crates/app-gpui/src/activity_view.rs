//! The sidebar's Activity mode (G7, ⌘.): the panes that need you (`core.activity_items`,
//! V1's rows) in place of the worktree list; click or Enter focuses a pane, ↑ ↓ move, Esc
//! leaves the mode (the [`ACTIVITY`](crate::keymap::ACTIVITY) key context). The sidebar's head
//! and footer stay as they are.
//!
//! Scaffold (A2): the shell draws [`render`] while `core.activity_mode()`; until G7 it is the
//! ordinary sidebar.

use gpui::{AnyElement, IntoElement as _};
use twenty2nd_core::models::sidebar::SidebarModel;
use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;

use crate::sidebar::{sidebar, OnAction, SidebarState};

/// The sidebar in Activity mode, filled with `fill` (G7 replaces the worktree list).
pub fn render(
    model: &SidebarModel,
    state: &SidebarState,
    theme: &Theme,
    on_action: OnAction,
    fill: Rgba,
) -> AnyElement {
    sidebar(model, state, theme, on_action)
        .fill(fill)
        .into_any_element()
}

/// G7's text/background pairs for `palette::contrast_pairs` (none yet).
pub fn contrast_pairs(_theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    Vec::new()
}

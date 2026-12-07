//! The eye / ⌘ / + plates at the right edge of the sidebar's title cell, as Rex's (G8), placed
//! by core's `frame::title_tools_rects` (U1); while they show, the tab bar loses its eye and ⌘.
//!
//! Scaffold (A2): the title cell's slot; [`render`] draws nothing until G8.

use gpui::AnyElement;
use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;

use crate::shell::groups::Layout;
use crate::shell::{Act, Recorder};

/// The plates over the title cell (their buttons recorded in `rec`); none yet.
pub fn render(_layout: &Layout, _act: &Act, _rec: &mut Recorder) -> Vec<AnyElement> {
    Vec::new()
}

/// G8's text/background pairs for `palette::contrast_pairs` (none yet).
pub fn contrast_pairs(_theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    Vec::new()
}

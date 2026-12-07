//! Program status on the tab capsules, the pane headers and the sidebar row tooltips (G1):
//! the blocked message as a Waiting tab's title, the Error mark, the progress pie.
//!
//! Scaffold (A2): only the contrast hook; G1 fills it with the text pairs it draws.

use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;

/// G1's text/background pairs for `palette::contrast_pairs` (none yet).
pub fn contrast_pairs(_theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    Vec::new()
}

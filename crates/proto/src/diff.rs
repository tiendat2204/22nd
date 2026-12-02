//! Screen row diffs sent from the daemon to mirroring clients.

use serde::{Deserialize, Serialize};
use twenty2nd_term::{Cell, Size};

/// Changes to apply to a mirrored `Screen`: every non-cell field, plus either all rows
/// (`full`) or only the rows that changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenUpdate {
    pub size: Size,
    pub cursor: (u16, u16),
    pub cursor_visible: bool,
    pub app_cursor: bool,
    pub alt_screen: bool,
    pub bracketed_paste: bool,
    pub display_offset: usize,
    pub full: bool,
    /// `(row index, that row's cells)`.
    pub rows: Vec<(u16, Vec<Cell>)>,
}

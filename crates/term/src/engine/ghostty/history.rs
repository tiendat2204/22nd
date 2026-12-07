//! Ghostty history: viewport scrolling, history size, the rows-scrolled count (plan D3) and the
//! rows search reads (GE6).

use super::GhosttyEngine;
use crate::engine::Raw;

pub(super) fn history_size(_e: &GhosttyEngine) -> usize {
    todo!("GE6: DATA_SCROLLBACK_ROWS")
}

pub(super) fn display_offset(_e: &GhosttyEngine) -> usize {
    todo!("GE6: DATA_SCROLLBAR")
}

pub(super) fn scroll_display(_e: &mut GhosttyEngine, _delta: i32) {
    todo!("GE6: scroll_viewport delta")
}

pub(super) fn scroll_to(_e: &mut GhosttyEngine, _line: i32) {
    todo!("GE6: centring scroll")
}

pub(super) fn rows_scrolled(_e: &GhosttyEngine) -> u64 {
    todo!("GE6: tracked grid ref count")
}

pub(super) fn wraps(_e: &GhosttyEngine, _line: i32) -> bool {
    todo!("GE6: ROW_DATA_WRAP")
}

pub(super) fn row(_e: &GhosttyEngine, _line: i32, _out: &mut Vec<Raw>) {
    todo!("GE6: row cells for search")
}

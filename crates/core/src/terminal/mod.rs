//! Terminal logic shared by every frontend.

pub mod colors;
pub mod copy_mode;
pub mod find;
pub mod glyphs;
pub mod input;
pub mod links;
pub mod paste;
pub mod selection;
pub mod state;

pub use state::{cell_at, exit_message, grid_size, TerminalState, PADDING_X};

use std::time::Duration;

/// Cursor on during the first half of each `2 * period_ms` (on, off, on, …).
pub fn blink_visible(focused_for: Duration, period_ms: u64) -> bool {
    period_ms == 0 || (focused_for.as_millis() / u128::from(period_ms)).is_multiple_of(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blink_visible_steps() {
        let at = |ms| blink_visible(Duration::from_millis(ms), 500);
        assert!(at(0));
        assert!(at(499));
        assert!(!at(500));
        assert!(!at(999));
        assert!(at(1000));
    }
}

/// Cells the colour and glyph tests build rows from.
#[cfg(test)]
pub(crate) mod fixtures {
    use twenty2nd_design::Rgba;
    use twenty2nd_term::{Cell, Rgb};

    /// The fixture cells' default colours (the daemon's palette), whatever the UI scheme.
    pub const TERM_FG: Rgba = Rgba::from_rgb(0xfa, 0xfa, 0xfa);
    pub const TERM_BG: Rgba = Rgba::from_rgb(0x09, 0x09, 0x0b);

    pub fn plain(ch: char) -> Cell {
        Cell {
            ch,
            zerowidth: Vec::new(),
            fg: Rgb(0xfa, 0xfa, 0xfa),
            bg: Rgb(0x09, 0x09, 0x0b),
            bold: false,
            italic: false,
            underline: false,
            inverse: false,
            dim: false,
            hidden: false,
            wide: false,
            wide_spacer: false,
        }
    }
}

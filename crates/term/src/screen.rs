//! Plain, egui-free snapshot of the terminal viewport (the types; each engine fills them).

use serde::{Deserialize, Serialize};

/// Terminal grid size in character cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

/// An sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// One character cell with resolved colours.
///
/// `fg`/`bg` are reported as the program set them; `inverse`, `dim` and `hidden` are left for
/// the renderer to apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub ch: char,
    /// Combining / zero-width characters drawn on top of `ch` (e.g. NFD diacritics); usually empty.
    pub zerowidth: Vec<char>,
    pub fg: Rgb,
    pub bg: Rgb,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
    /// SGR 2 (faint): the renderer draws the foreground dimmer.
    pub dim: bool,
    /// SGR 8 (conceal): the renderer draws no visible glyph.
    pub hidden: bool,
    /// First half of a double-width character.
    pub wide: bool,
    /// Second half of a double-width character; renderers skip its glyph.
    pub wide_spacer: bool,
}

/// Snapshot of the visible viewport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub size: Size,
    /// `size.rows * size.cols` cells, row-major.
    pub cells: Vec<Cell>,
    /// One entry per row: true when the row was soft-wrapped, i.e. its line continues on the
    /// next row (alacritty `WRAPLINE` on the row's last cell). Copy joins such rows.
    pub wrapped: Vec<bool>,
    /// Cursor position as `(col, row)` in viewport coordinates.
    pub cursor: (u16, u16),
    /// False when the program hid the cursor or it is scrolled out of view.
    pub cursor_visible: bool,
    /// DECCKM: arrow keys must be sent in application mode (`ESC O A`).
    pub app_cursor: bool,
    pub alt_screen: bool,
    /// DECSET 2004: pastes must be wrapped in bracketed-paste markers.
    pub bracketed_paste: bool,
    /// Lines scrolled back into history; 0 means following the live output.
    pub display_offset: usize,
}

/// Default colours. ANSI 16 is a zinc-based set tuned for contrast on `DEFAULT_BG`.
pub mod palette {
    use super::Rgb;

    pub const DEFAULT_FG: Rgb = Rgb(0xfa, 0xfa, 0xfa);
    pub const DEFAULT_BG: Rgb = Rgb(0x09, 0x09, 0x0b);

    pub const ANSI: [Rgb; 16] = [
        Rgb(0x3f, 0x3f, 0x46), // black
        Rgb(0xf8, 0x71, 0x71), // red
        Rgb(0x4a, 0xde, 0x80), // green
        Rgb(0xfa, 0xcc, 0x15), // yellow
        Rgb(0x60, 0xa5, 0xfa), // blue
        Rgb(0xc0, 0x84, 0xfc), // magenta
        Rgb(0x22, 0xd3, 0xee), // cyan
        Rgb(0xd4, 0xd4, 0xd8), // white
        Rgb(0x71, 0x71, 0x7a), // bright black
        Rgb(0xfc, 0xa5, 0xa5), // bright red
        Rgb(0x86, 0xef, 0xac), // bright green
        Rgb(0xfd, 0xe0, 0x47), // bright yellow
        Rgb(0x93, 0xc5, 0xfd), // bright blue
        Rgb(0xd8, 0xb4, 0xfe), // bright magenta
        Rgb(0x67, 0xe8, 0xf9), // bright cyan
        Rgb(0xfa, 0xfa, 0xfa), // bright white
    ];

    /// xterm 256-colour palette entry (0-15 come from `ANSI`).
    pub fn indexed(i: u8) -> Rgb {
        match i {
            0..=15 => ANSI[i as usize],
            16..=231 => {
                let i = i - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Rgb(level(i / 36), level((i / 6) % 6), level(i % 6))
            }
            _ => {
                let v = 8 + (i - 232) * 10;
                Rgb(v, v, v)
            }
        }
    }

    /// The SGR-dim shade of a named colour (two thirds of each channel).
    pub fn dim(c: Rgb) -> Rgb {
        let f = |v: u8| (v as u16 * 2 / 3) as u8;
        Rgb(f(c.0), f(c.1), f(c.2))
    }
}

/// Colour for a colour-table index (0-255 indexed, 256+ named in alacritty's `NamedColor`
/// order, pinned by a test in `engine::alacritty`), before OSC overrides.
pub(crate) fn default_color(index: usize) -> Rgb {
    if index < 256 {
        return palette::indexed(index as u8);
    }
    const FG: usize = 256;
    const BG: usize = 257;
    const CURSOR: usize = 258;
    const DIM_BLACK: usize = 259;
    const DIM_WHITE: usize = 266;
    const BRIGHT_FG: usize = 267;
    const DIM_FG: usize = 268;
    match index {
        FG | CURSOR | BRIGHT_FG => palette::DEFAULT_FG,
        BG => palette::DEFAULT_BG,
        DIM_BLACK..=DIM_WHITE => palette::dim(palette::ANSI[index - DIM_BLACK]),
        DIM_FG => palette::dim(palette::DEFAULT_FG),
        _ => palette::DEFAULT_FG,
    }
}

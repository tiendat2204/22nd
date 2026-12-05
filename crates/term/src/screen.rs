//! Plain, egui-free snapshot of the terminal viewport.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, NamedColor};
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

/// Colour for an alacritty colour-table index (0-255 indexed, 256+ named), before OSC overrides.
pub(crate) fn default_color(index: usize) -> Rgb {
    if index < 256 {
        return palette::indexed(index as u8);
    }
    const FG: usize = NamedColor::Foreground as usize;
    const BG: usize = NamedColor::Background as usize;
    const CURSOR: usize = NamedColor::Cursor as usize;
    const DIM_BLACK: usize = NamedColor::DimBlack as usize;
    const DIM_WHITE: usize = NamedColor::DimWhite as usize;
    const BRIGHT_FG: usize = NamedColor::BrightForeground as usize;
    const DIM_FG: usize = NamedColor::DimForeground as usize;
    match index {
        FG | CURSOR | BRIGHT_FG => palette::DEFAULT_FG,
        BG => palette::DEFAULT_BG,
        DIM_BLACK..=DIM_WHITE => palette::dim(palette::ANSI[index - DIM_BLACK]),
        DIM_FG => palette::dim(palette::DEFAULT_FG),
        _ => palette::DEFAULT_FG,
    }
}

fn resolve(color: Color, overrides: &Colors) -> Rgb {
    let index = match color {
        Color::Spec(c) => return Rgb(c.r, c.g, c.b),
        Color::Indexed(i) => i as usize,
        Color::Named(n) => n as usize,
    };
    match overrides[index] {
        Some(c) => Rgb(c.r, c.g, c.b),
        None => default_color(index),
    }
}

/// Copy the visible viewport out of `term`.
pub(crate) fn snapshot<T>(term: &Term<T>) -> Screen {
    let grid = term.grid();
    let cols = grid.columns();
    let rows = grid.screen_lines();
    let offset = grid.display_offset();
    let colors = term.colors();

    let mut cells = Vec::with_capacity(cols * rows);
    let mut wrapped = Vec::with_capacity(rows);
    for row in 0..rows {
        let line = &grid[Line(row as i32 - offset as i32)];
        wrapped.push(line[Column(cols - 1)].flags.contains(Flags::WRAPLINE));
        for col in 0..cols {
            let c = &line[Column(col)];
            let f = c.flags;
            cells.push(Cell {
                ch: c.c,
                zerowidth: c.zerowidth().map(<[char]>::to_vec).unwrap_or_default(),
                fg: resolve(c.fg, colors),
                bg: resolve(c.bg, colors),
                bold: f.contains(Flags::BOLD),
                italic: f.contains(Flags::ITALIC),
                underline: f.intersects(Flags::ALL_UNDERLINES),
                inverse: f.contains(Flags::INVERSE),
                dim: f.contains(Flags::DIM),
                hidden: f.contains(Flags::HIDDEN),
                wide: f.contains(Flags::WIDE_CHAR),
                wide_spacer: f.contains(Flags::WIDE_CHAR_SPACER),
            });
        }
    }

    let mode = term.mode();
    let point = grid.cursor.point;
    let cursor_row = point.line.0 + offset as i32;
    let in_view = (0..rows as i32).contains(&cursor_row);
    Screen {
        size: Size {
            cols: cols as u16,
            rows: rows as u16,
        },
        cells,
        wrapped,
        cursor: (
            point.column.0 as u16,
            cursor_row.clamp(0, rows as i32 - 1) as u16,
        ),
        cursor_visible: in_view && mode.contains(TermMode::SHOW_CURSOR),
        app_cursor: mode.contains(TermMode::APP_CURSOR),
        alt_screen: mode.contains(TermMode::ALT_SCREEN),
        bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
        display_offset: offset,
    }
}

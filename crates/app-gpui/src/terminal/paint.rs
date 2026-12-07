//! What the terminal element paints, as plain data: per row the merged backgrounds, the text
//! runs and wide cells (from core's `row_glyphs_with` over `screen_colors_with`, with no colour
//! maths here), the selected and matched columns, and the cursor. Pure, so it is tested without
//! a window.

use std::ops::Range;

use twenty2nd_core::prefs::settings::CursorStyle;
use twenty2nd_core::terminal::colors::{screen_colors_with, ContrastCache, Dim, TermLook};
use twenty2nd_core::terminal::glyphs::{cluster, row_glyphs_with, Glyph, Marks};
use twenty2nd_core::terminal::selection::{row_span, Point};
use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;
use twenty2nd_term::Screen;

pub use twenty2nd_core::terminal::find::Span;

/// One row's paint. Column ranges are half-open `(start, end)`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowPaint {
    /// Runs of neighbouring cells with one non-default background: (start, end, colour).
    pub bgs: Vec<(u16, u16, Rgba)>,
    /// Narrow text, each run shaped on its own with every glyph on the cell grid:
    /// (column, text, colour, bold, underline).
    pub runs: Vec<(u16, String, Rgba, bool, bool)>,
    /// Wide cells, each shaped on its own and centred over its two columns: (column, text,
    /// colour).
    pub wide: Vec<(u16, String, Rgba)>,
    /// Underlined cells no underlined run covers (spaces, wide cells): (start, end, colour).
    pub underlines: Vec<(u16, u16, Rgba)>,
    /// The selected columns (painted in `theme.selection`, over the find plates).
    pub selected: Option<(u16, u16)>,
    /// Find matches: (start, end, current). The current one is a solid `waiting` plate
    /// outlined over the selection; the others are `match_tint`.
    pub matches: Vec<(u16, u16, bool)>,
}

/// The rows of `screen` to paint in `theme`. Foregrounds are dimmed by `dim` (an inactive pane;
/// its `surface` is also what default-background cells sit on) and, with `look`'s "improve
/// contrast", lifted on that backdrop first. `selected` is the selection's part in view
/// (viewport points in reading order, both inclusive: a mouse selection's
/// `Anchored::visible`, or copy mode's). The selected and matched cells' text colours are
/// core's (`row_glyphs_with`); the cursor is planned apart ([`plan_cursor`]) and painted over.
pub fn plan_rows(
    screen: &Screen,
    theme: &Theme,
    look: &TermLook,
    dim: Option<Dim>,
    selected: Option<(Point, Point)>,
    find: Option<&[Span]>,
    contrast: &mut ContrastCache,
) -> Vec<RowPaint> {
    let backdrop = dim.map_or(theme.term_bg, |d| d.surface);
    let lift = look.improve_contrast.then_some((contrast, backdrop));
    let colors = screen_colors_with(theme, &screen.cells, dim, lift);
    let cols = (screen.size.cols as usize).max(1);
    let spans = find.unwrap_or(&[]);
    screen
        .cells
        .chunks(cols)
        .zip(colors.chunks(cols))
        .enumerate()
        .map(|(row, (cells, colors))| {
            let row16 = row as u16;
            let sel = selected.and_then(|(a, b)| row_span(a, b, row16, screen.size.cols));
            let on_row = || spans.iter().filter(|s| s.row == row16);
            let marks = Marks {
                selected: sel.clone(),
                plate_col: None,
                matched: on_row().find(|s| s.current).map(|s| s.col_start..s.col_end),
                tinted: on_row()
                    .filter(|s| !s.current)
                    .map(|s| s.col_start..s.col_end)
                    .collect(),
            };
            let glyphs = row_glyphs_with(theme, cells, colors, None, marks);
            let mut paint = row_text(cells.len(), glyphs);
            paint.bgs = backgrounds(colors, theme.term_bg);
            paint.selected = sel.map(|r: Range<u16>| (r.start, r.end));
            paint.matches = on_row()
                .map(|s| (s.col_start, s.col_end, s.current))
                .collect();
            paint
        })
        .collect()
}

/// Merged runs of non-default backgrounds.
fn backgrounds(colors: &[(Rgba, Rgba)], term_bg: Rgba) -> Vec<(u16, u16, Rgba)> {
    let mut out: Vec<(u16, u16, Rgba)> = Vec::new();
    for (col, &(_, bg)) in colors.iter().enumerate() {
        if bg == term_bg {
            continue;
        }
        let col = col as u16;
        match out.last_mut() {
            Some((_, end, c)) if *end == col && *c == bg => *end += 1,
            _ => out.push((col, col + 1, bg)),
        }
    }
    out
}

/// Core's glyphs as runs (split where the underline starts or stops, so a run's underline is
/// all or nothing), wide cells, and the underlines no run carries.
fn row_text(cols: usize, glyphs: Vec<Glyph>) -> RowPaint {
    let mut underline: Vec<Option<Rgba>> = vec![None; cols];
    for g in &glyphs {
        if let Glyph::Underline { col, cells, fg } = *g {
            let end = (col + cells).min(cols);
            if col < end {
                underline[col..end].fill(Some(fg));
            }
        }
    }
    let mut carried = vec![false; cols];
    let mut paint = RowPaint::default();
    for g in glyphs {
        match g {
            Glyph::Underline { .. } => {}
            Glyph::Run { col, text, style } => {
                // ASCII only: one byte per cell.
                let mut start = 0;
                let bytes = text.len();
                for i in 1..=bytes {
                    let at = |k: usize| underline.get(col + k).copied().flatten().is_some();
                    if i < bytes && at(i) == at(start) {
                        continue;
                    }
                    let lined = at(start);
                    // An underlined piece keeps its spaces (they carry the line).
                    let piece = if lined {
                        carried[col + start..col + i].fill(true);
                        &text[start..i]
                    } else {
                        text[start..i].trim_end()
                    };
                    if !piece.is_empty() {
                        paint.runs.push((
                            (col + start) as u16,
                            piece.to_owned(),
                            style.fg,
                            style.bold,
                            lined,
                        ));
                    }
                    start = i;
                }
            }
            Glyph::Cell {
                col,
                text,
                wide: false,
                style,
            } => {
                let lined = underline.get(col).copied().flatten().is_some();
                if lined {
                    carried[col] = true;
                }
                paint
                    .runs
                    .push((col as u16, text, style.fg, style.bold, lined));
            }
            Glyph::Cell {
                col,
                text,
                wide: true,
                style,
            } => paint.wide.push((col as u16, text, style.fg)),
        }
    }
    for (col, fg) in underline.iter().enumerate() {
        let Some(fg) = *fg else { continue };
        if carried[col] {
            continue;
        }
        let col = col as u16;
        match paint.underlines.last_mut() {
            Some((_, end, c)) if *end == col && *c == fg => *end += 1,
            _ => paint.underlines.push((col, col + 1, fg)),
        }
    }
    paint
}

/// How the cursor is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    /// Filled cell with its glyph in the terminal background (focused block).
    Block,
    /// An outlined cell (block, unfocused).
    Hollow,
    /// A bar at the cell's left edge.
    Bar,
    /// A line along the cell's bottom.
    Underline,
}

/// The cursor to paint over the text.
#[derive(Debug, Clone, PartialEq)]
pub struct CursorPaint {
    pub col: u16,
    pub row: u16,
    /// 2 over a wide cell.
    pub cells: u16,
    pub shape: CursorShape,
    pub color: Rgba,
    /// A focused block's glyph, redrawn over the fill: (text, colour, bold).
    pub glyph: Option<(String, Rgba, bool)>,
    /// A focused block over an underlined cell: its underline is redrawn over the fill in the
    /// terminal background, as core colours it under egui's block cursor.
    pub underline: bool,
}

/// The cursor for `screen`, or `None` when it is hidden: the program hid it, an IME
/// composition is drawn in its place, or the blink is in its off phase. `active`: the pane and
/// the window are focused. Unfocused, a block is hollow and a bar or underline turns `faint`.
/// An inactive pane's dimming never applies to the cursor.
pub fn plan_cursor(
    screen: &Screen,
    theme: &Theme,
    style: CursorStyle,
    active: bool,
    visible: bool,
) -> Option<CursorPaint> {
    if !screen.cursor_visible || !visible || screen.size.cols == 0 {
        return None;
    }
    let color = if active { theme.term_fg } else { theme.faint };
    let shape = match style {
        CursorStyle::Block if active => CursorShape::Block,
        CursorStyle::Block => CursorShape::Hollow,
        CursorStyle::Bar => CursorShape::Bar,
        CursorStyle::Underline => CursorShape::Underline,
    };
    cursor_at(screen, theme, screen.cursor, shape, color)
}

/// Copy mode's cursor (F3) at viewport cell `at`: a solid block whatever the cursor settings,
/// focus or blink (the program's own cursor is not drawn meanwhile).
pub fn plan_copy_cursor(screen: &Screen, theme: &Theme, at: Point) -> Option<CursorPaint> {
    if screen.size.cols == 0 {
        return None;
    }
    cursor_at(screen, theme, at, CursorShape::Block, theme.term_fg)
}

fn cursor_at(
    screen: &Screen,
    theme: &Theme,
    (col, row): Point,
    shape: CursorShape,
    color: Rgba,
) -> Option<CursorPaint> {
    if row >= screen.size.rows {
        return None;
    }
    let col = col.min(screen.size.cols - 1);
    let cell = screen
        .cells
        .get(row as usize * screen.size.cols as usize + col as usize)?;
    let glyph = (shape == CursorShape::Block && !cell.hidden && cell.ch != ' ')
        .then(|| (cluster(cell), theme.term_bg, cell.bold));
    let underline = shape == CursorShape::Block && cell.underline && !cell.hidden;
    Some(CursorPaint {
        col,
        row,
        cells: if cell.wide { 2 } else { 1 },
        shape,
        color,
        glyph,
        underline,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_core::fake_backend::blank_screen;
    use twenty2nd_core::terminal::colors::{cell_colors_in, match_tint, readable_on};
    use twenty2nd_core::terminal::selection::Anchored;
    use twenty2nd_design::theme::{dark, dim_toward, light};
    use twenty2nd_term::{Rgb, Size};

    fn screen(rows: &[&str]) -> Screen {
        let mut s = blank_screen(Size { cols: 10, rows: 3 });
        for (r, text) in rows.iter().enumerate() {
            for (c, ch) in text.chars().enumerate() {
                s.cells[r * 10 + c].ch = ch;
            }
        }
        s.cursor = (0, 2);
        s
    }

    fn plan(s: &Screen, theme: &Theme, dim: Option<Dim>) -> Vec<RowPaint> {
        let mut cache = ContrastCache::default();
        plan_rows(s, theme, &TermLook::default(), dim, None, None, &mut cache)
    }

    #[test]
    fn plan_rows_merges_backgrounds_and_isolates_wide_cells() {
        let mut s = screen(&["ab cd", "x"]);
        let red = Rgb(0xef, 0x44, 0x44);
        for cell in &mut s.cells[0..3] {
            cell.bg = red;
        }
        s.cells[4].bg = red;
        // Row 1: "x", then a wide cell at 2-3, then "y".
        s.cells[12].ch = '世';
        s.cells[12].wide = true;
        s.cells[13].wide_spacer = true;
        s.cells[14].ch = 'y';
        let rows = plan(&s, dark(), None);
        let redc = cell_colors_in(dark(), &s.cells[0]).1;
        assert_eq!(rows[0].bgs, vec![(0, 3, redc), (4, 5, redc)]);
        let fg = dark().term_fg;
        assert_eq!(
            rows[0].runs,
            vec![(0, "ab cd".to_owned(), fg, false, false)],
            "a space never splits a run"
        );
        assert!(rows[1].bgs.is_empty());
        assert_eq!(rows[1].wide, vec![(2, "世".to_owned(), fg)]);
        assert_eq!(
            rows[1].runs,
            vec![
                (0, "x".to_owned(), fg, false, false),
                (4, "y".to_owned(), fg, false, false)
            ],
            "the wide cell ends the run"
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2], RowPaint::default());
    }

    #[test]
    fn plan_rows_splits_runs_at_underlines_and_keeps_bold() {
        let mut s = screen(&["abc d", "x y z"]);
        s.cells[1].underline = true;
        s.cells[2].underline = true;
        s.cells[3].underline = true; // a space that ends the run (core trims it)
        s.cells[4].bold = true;
        for cell in &mut s.cells[11..14] {
            cell.underline = true; // " y ": one underlined run
        }
        let rows = plan(&s, dark(), None);
        let fg = dark().term_fg;
        assert_eq!(
            rows[0].runs,
            vec![
                (0, "a".to_owned(), fg, false, false),
                (1, "bc".to_owned(), fg, false, true),
                (4, "d".to_owned(), fg, true, false),
            ]
        );
        assert_eq!(rows[0].underlines, vec![(3, 4, fg)], "the trimmed space");
        assert_eq!(
            rows[1].runs,
            vec![
                (0, "x".to_owned(), fg, false, false),
                (1, " y ".to_owned(), fg, false, true),
                (4, "z".to_owned(), fg, false, false),
            ]
        );
        assert!(rows[1].underlines.is_empty(), "the run carries them");
    }

    #[test]
    fn plan_rows_hidden_cells_paint_nothing() {
        let mut s = screen(&["secret", "ok"]);
        for cell in &mut s.cells[0..6] {
            cell.hidden = true;
            cell.underline = true;
        }
        let rows = plan(&s, light(), None);
        assert!(rows[0].runs.is_empty());
        assert!(rows[0].wide.is_empty());
        assert!(rows[0].underlines.is_empty());
        assert!(
            rows[0].bgs.is_empty(),
            "default background: nothing to fill"
        );
        assert_eq!(rows[1].runs.len(), 1);
    }

    #[test]
    fn plan_rows_inverse_and_dim_follow_core() {
        let mut s = screen(&["inv", "sel"]);
        for cell in &mut s.cells[0..3] {
            cell.inverse = true;
        }
        let theme = dark();
        let surface = theme.pane;
        let dim = Dim {
            level: 0.5,
            surface,
        };
        // Inverse: the light colour fills, the dark one is the text (core's pair), then dimmed
        // toward the cell's own background.
        let (fg, bg) = cell_colors_in(theme, &s.cells[0]);
        let rows = plan(&s, theme, Some(dim));
        assert_eq!(rows[0].bgs, vec![(0, 3, bg)]);
        assert_eq!(rows[0].runs[0].2, dim_toward(fg, bg, 0.5));
        // Default-background text dims toward the pane surface.
        assert_eq!(
            rows[1].runs[0].2,
            dim_toward(theme.term_fg, surface, 0.5),
            "dim applies to the foreground"
        );
        // The selection's fill is not dimmed (it is a plain range painted in
        // `theme.selection`); its text is core's `readable_on` of the dimmed colour.
        let mut cache = ContrastCache::default();
        let mut sel = Anchored::start(&s, (0, 1));
        sel.drag_to(&s, (2, 1));
        let rows = plan_rows(
            &s,
            theme,
            &TermLook::default(),
            Some(dim),
            sel.visible(),
            None,
            &mut cache,
        );
        assert_eq!(rows[1].selected, Some((0, 3)));
        let dimmed = dim_toward(theme.term_fg, surface, 0.5);
        assert_eq!(
            rows[1].runs[0].2,
            readable_on(theme, dimmed, theme.selection)
        );
        // The cursor is never dimmed.
        let c = plan_cursor(&s, theme, CursorStyle::Block, true, true).unwrap();
        assert_eq!((c.color, c.shape), (theme.term_fg, CursorShape::Block));
    }

    /// F3: copy mode's cursor is a solid block at its cell, also where the program hid its
    /// own cursor.
    #[test]
    fn plan_copy_cursor_is_a_block_at_its_cell() {
        let mut s = screen(&["ab", "cd"]);
        s.cursor_visible = false;
        let theme = dark();
        let c = plan_copy_cursor(&s, theme, (1, 1)).unwrap();
        assert_eq!(
            (c.col, c.row, c.shape, c.color),
            (1, 1, CursorShape::Block, theme.term_fg)
        );
        assert_eq!(c.glyph.as_ref().map(|g| g.0.as_str()), Some("d"));
        assert!(plan_copy_cursor(&s, theme, (0, 3)).is_none());
        assert!(plan_cursor(&s, theme, CursorStyle::Block, true, true).is_none());
    }

    #[test]
    fn plan_rows_current_match_over_selection() {
        let s = screen(&["foo foo", "foo"]);
        let theme = light();
        let mut sel = Anchored::start(&s, (0, 0));
        sel.drag_to(&s, (2, 0));
        let spans = [
            Span {
                row: 0,
                col_start: 0,
                col_end: 3,
                current: true,
            },
            Span {
                row: 0,
                col_start: 4,
                col_end: 7,
                current: false,
            },
            Span {
                row: 1,
                col_start: 0,
                col_end: 3,
                current: false,
            },
        ];
        let mut cache = ContrastCache::default();
        let rows = plan_rows(
            &s,
            theme,
            &TermLook::default(),
            None,
            sel.visible(),
            Some(&spans),
            &mut cache,
        );
        assert_eq!(rows[0].selected, Some((0, 3)));
        assert_eq!(rows[0].matches, vec![(0, 3, true), (4, 7, false)]);
        assert_eq!(rows[1].matches, vec![(0, 3, false)]);
        // The selection paints over the current match's plate, so its text is readable on the
        // selection (core's order); the outline is drawn over both.
        let on_match = theme.ink_on(theme.waiting);
        assert_eq!(
            rows[0].runs[0].2,
            readable_on(theme, on_match, theme.selection)
        );
        // A tinted match keeps readable text on the tint.
        let tinted = rows[0]
            .runs
            .iter()
            .find(|r| r.0 <= 4 && 4 < r.0 + r.1.len() as u16)
            .unwrap();
        let under = twenty2nd_core::terminal::colors::composite(match_tint(theme), theme.term_bg);
        assert!(twenty2nd_design::theme::contrast(tinted.2, under) >= 3.0);
    }

    #[test]
    fn cursor_shapes_and_focus() {
        let mut s = screen(&["", "", "w"]);
        s.cells[20].bold = true;
        let theme = dark();
        let block = plan_cursor(&s, theme, CursorStyle::Block, true, true).unwrap();
        assert_eq!(block.glyph, Some(("w".to_owned(), theme.term_bg, true)));
        assert_eq!((block.col, block.row, block.cells), (0, 2, 1));
        assert!(!block.underline);
        s.cells[20].underline = true;
        let lined = plan_cursor(&s, theme, CursorStyle::Block, true, true).unwrap();
        assert!(
            lined.underline,
            "a focused block keeps the cell's underline"
        );
        let hollow = plan_cursor(&s, theme, CursorStyle::Block, false, true).unwrap();
        assert!(!hollow.underline, "an outline does not cover the underline");
        assert_eq!((hollow.shape, hollow.glyph), (CursorShape::Hollow, None));
        let bar = plan_cursor(&s, theme, CursorStyle::Bar, false, true).unwrap();
        assert_eq!((bar.shape, bar.color), (CursorShape::Bar, theme.faint));
        let under = plan_cursor(&s, theme, CursorStyle::Underline, true, true).unwrap();
        assert_eq!(
            (under.shape, under.color),
            (CursorShape::Underline, theme.term_fg)
        );
        assert_eq!(
            plan_cursor(&s, theme, CursorStyle::Block, true, false),
            None
        );
        s.cursor_visible = false;
        assert_eq!(plan_cursor(&s, theme, CursorStyle::Block, true, true), None);
        s.cursor_visible = true;
        s.cells[20].wide = true;
        assert_eq!(
            plan_cursor(&s, theme, CursorStyle::Block, true, true)
                .unwrap()
                .cells,
            2
        );
    }
}

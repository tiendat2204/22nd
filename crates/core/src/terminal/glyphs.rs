//! What to draw on a terminal row: same-style ASCII runs, cells positioned on their own
//! (non-ASCII, combining, wide) and underlines, with the colours the cell sits under
//! (selection, cursor, find matches) already decided.

use twenty2nd_design::theme::{contrast, Theme};
use twenty2nd_design::Rgba;
use twenty2nd_term::Cell;
use unicode_normalization::UnicodeNormalization;

use super::colors::{composite, match_tint, readable_on, screen_colors};

/// ASCII cells in the same style are drawn as one string; Plex Mono gives them all one advance.
pub fn is_simple(cell: &Cell) -> bool {
    !cell.wide && cell.zerowidth.is_empty() && (cell.ch == ' ' || cell.ch.is_ascii_graphic())
}

/// The cell's base character plus combining marks, composed to NFC so that e.g. NFD
/// "e\u{302}\u{301}" uses the font's precomposed "ế" instead of stacking marks.
pub fn cluster(cell: &Cell) -> String {
    std::iter::once(cell.ch)
        .chain(cell.zerowidth.iter().copied())
        .nfc()
        .collect()
}

/// A glyph's colour and weight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunStyle {
    pub fg: Rgba,
    pub bold: bool,
}

/// One thing to paint on a row.
#[derive(Debug, Clone, PartialEq)]
pub enum Glyph {
    /// ASCII cells of one style drawn as one string (trailing spaces trimmed).
    Run {
        col: usize,
        text: String,
        style: RunStyle,
    },
    /// A non-ASCII, combining or wide cell, positioned on its own.
    Cell {
        col: usize,
        text: String,
        wide: bool,
        style: RunStyle,
    },
    Underline {
        col: usize,
        cells: usize,
        fg: Rgba,
    },
}

/// What is painted under a row's glyphs besides the cells' own backgrounds.
#[derive(Default)]
pub struct Marks {
    /// Selected columns.
    pub selected: Option<std::ops::Range<u16>>,
    /// The unfocused cursor's `surface` plate.
    pub plate_col: Option<usize>,
    /// Columns of the current find match (a solid `waiting` plate).
    pub matched: Option<std::ops::Range<u16>>,
    /// Columns of the other find matches (a translucent `waiting` tint).
    pub tinted: Vec<std::ops::Range<u16>>,
}

/// What to paint for one row. The cell at `cursor_col` sits under a block cursor and is drawn
/// in the terminal background. Concealed (`hidden`) cells paint nothing at all, so a selection
/// or cursor behind them cannot reveal their text.
pub fn row_glyphs(
    theme: &Theme,
    cells: &[Cell],
    cursor_col: Option<usize>,
    marks: Marks,
) -> Vec<Glyph> {
    row_glyphs_with(
        theme,
        cells,
        &screen_colors(theme, cells, None),
        cursor_col,
        marks,
    )
}

/// [`row_glyphs`] with the cells' colours already worked out ([`screen_colors`]).
pub fn row_glyphs_with(
    theme: &Theme,
    cells: &[Cell],
    colors: &[(Rgba, Rgba)],
    cursor_col: Option<usize>,
    marks: Marks,
) -> Vec<Glyph> {
    let Marks {
        selected,
        plate_col,
        matched,
        tinted,
    } = marks;
    let mut out = Vec::new();
    let mut run: Option<(usize, RunStyle, String)> = None;
    let flush = |run: &mut Option<(usize, RunStyle, String)>, out: &mut Vec<Glyph>| {
        if let Some((col, style, text)) = run.take() {
            let text = text.trim_end();
            if !text.is_empty() {
                out.push(Glyph::Run {
                    col,
                    text: text.to_owned(),
                    style,
                });
            }
        }
    };
    for (col, cell) in cells.iter().enumerate() {
        if cell.wide_spacer {
            flush(&mut run, &mut out);
            continue;
        }
        let (mut fg, cell_bg) = colors[col];
        // The tint of a non-current match gets the same floor as a remapped pair: it must not
        // push the text below 3:1 unless it already was.
        if tinted.iter().any(|r| r.contains(&(col as u16))) {
            let under = composite(match_tint(theme), cell_bg);
            if !cell.hidden && contrast(fg, under) < contrast(fg, cell_bg).min(3.0) {
                fg = theme.ink_on(under);
            }
        }
        // Topmost background under the glyph wins: cursor, then selection, then the current
        // find match (they paint over each other in that order).
        if matched.as_ref().is_some_and(|r| r.contains(&(col as u16))) {
            fg = theme.ink_on(theme.waiting);
        }
        if selected.as_ref().is_some_and(|r| r.contains(&(col as u16))) {
            fg = readable_on(theme, fg, theme.selection);
        }
        if plate_col == Some(col) {
            fg = readable_on(theme, fg, theme.surface);
        }
        if cursor_col == Some(col) {
            fg = theme.term_bg;
        }
        let style = RunStyle {
            fg,
            bold: cell.bold,
        };
        let blank = cell.hidden || cell.ch == ' ';
        if cell.underline && !cell.hidden {
            out.push(Glyph::Underline {
                col,
                cells: if cell.wide { 2 } else { 1 },
                fg,
            });
        }
        if blank && !cell.wide {
            // A space looks the same in any style, so it never splits a run.
            if let Some((_, _, text)) = &mut run {
                text.push(' ');
            }
            continue;
        }
        if cell.hidden {
            // Wide concealed cell: nothing to draw, but it ends any run.
            flush(&mut run, &mut out);
            continue;
        }
        if is_simple(cell) {
            if run.as_ref().is_some_and(|(_, s, _)| *s != style) {
                flush(&mut run, &mut out);
            }
            run.get_or_insert_with(|| (col, style, String::new()))
                .2
                .push(cell.ch);
            continue;
        }
        flush(&mut run, &mut out);
        out.push(Glyph::Cell {
            col,
            text: cluster(cell),
            wide: cell.wide,
            style,
        });
    }
    flush(&mut run, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::colors::cell_colors_in;
    use crate::terminal::fixtures::plain;
    use twenty2nd_design::theme::{dark, light};
    use twenty2nd_term::Rgb;

    #[test]
    fn nfd_cluster_composes() {
        let cell = Cell {
            zerowidth: vec!['\u{302}', '\u{301}'],
            ..plain('e')
        };
        assert_eq!(cluster(&cell), "ế");
    }

    fn texts(glyphs: &[Glyph]) -> Vec<String> {
        glyphs
            .iter()
            .filter_map(|g| match g {
                Glyph::Run { text, .. } | Glyph::Cell { text, .. } => Some(text.clone()),
                Glyph::Underline { .. } => None,
            })
            .collect()
    }

    #[test]
    fn row_glyphs_groups_runs_and_isolates_wide_cells() {
        let mut row: Vec<Cell> = "ab cd".chars().map(plain).collect();
        row.push(Cell {
            wide: true,
            ..plain('中')
        });
        row.push(Cell {
            wide_spacer: true,
            ..plain(' ')
        });
        assert_eq!(
            texts(&row_glyphs(dark(), &row, None, Marks::default())),
            vec!["ab cd", "中"]
        );
    }

    #[test]
    fn hidden_cells_paint_nothing_even_under_cursor_or_inverse() {
        let secret = |ch| Cell {
            hidden: true,
            underline: true,
            ..plain(ch)
        };
        let mut row = vec![plain('a'), secret('p'), secret('w'), plain('b')];
        row[2].inverse = true;
        // Selection only paints the background, so the glyph list is what decides visibility;
        // the cursor sits on a concealed cell.
        for cursor in [None, Some(1), Some(2)] {
            let glyphs = row_glyphs(dark(), &row, cursor, Marks::default());
            assert!(!glyphs.iter().any(|g| matches!(g, Glyph::Underline { .. })));
            let all: String = texts(&glyphs).concat();
            assert!(!all.contains('p') && !all.contains('w'), "{all:?}");
            assert!(all.contains('a') && all.contains('b'));
        }
        let wide = Cell {
            wide: true,
            hidden: true,
            ..plain('中')
        };
        assert!(row_glyphs(dark(), &[wide], Some(0), Marks::default()).is_empty());
    }

    /// Selected cells keep their colours where those read on the selection fill; an inverse
    /// cell (light text on the dark default fg, which Light remaps) would not, so it falls back
    /// to the terminal foreground. Checked in both themes.
    #[test]
    fn selected_inverse_text_reads_on_the_selection_fill() {
        for theme in [dark(), light()] {
            let inv = Cell {
                inverse: true,
                ..plain('R')
            };
            let fg_of = |sel: Option<std::ops::Range<u16>>| match &row_glyphs(
                theme,
                std::slice::from_ref(&inv),
                None,
                Marks {
                    selected: sel,
                    ..Marks::default()
                },
            )[0]
            {
                Glyph::Run { style, .. } => style.fg,
                g => panic!("{g:?}"),
            };
            let unselected = fg_of(None);
            let selected = fg_of(Some(0..1));
            assert_eq!(unselected, theme.term_bg, "{}", theme.name);
            let r = contrast(selected, theme.selection);
            assert!(r >= 4.5, "{} selected inverse: {r:.2}", theme.name);
            if theme.dark {
                // Dark text on Dark's selection would not read either; falls back too.
                assert_eq!(selected, theme.term_fg);
            }
            // An ordinary cell keeps its own colour under the selection.
            let plain_fg = match &row_glyphs(
                theme,
                &[plain('p')],
                None,
                Marks {
                    selected: Some(0..1),
                    ..Marks::default()
                },
            )[0]
            {
                Glyph::Run { style, .. } => style.fg,
                g => panic!("{g:?}"),
            };
            assert_eq!(plain_fg, theme.term_fg);
        }
    }

    #[test]
    fn unfocused_cursor_plate_keeps_inverse_text_readable() {
        for theme in [dark(), light()] {
            let inv = Cell {
                inverse: true,
                ..plain('R')
            };
            let g = row_glyphs(
                theme,
                std::slice::from_ref(&inv),
                None,
                Marks {
                    plate_col: Some(0),
                    ..Marks::default()
                },
            );
            let Glyph::Run { style, .. } = &g[0] else {
                panic!("{g:?}")
            };
            let r = contrast(style.fg, theme.surface);
            assert!(r >= 4.5, "{} {r:.2}", theme.name);
        }
    }

    #[test]
    fn unfocused_cursor_on_a_current_match_cell_is_readable() {
        for theme in [dark(), light()] {
            let g = row_glyphs(
                theme,
                &[plain('a')],
                None,
                Marks {
                    plate_col: Some(0),
                    matched: Some(0..1),
                    ..Marks::default()
                },
            );
            let Glyph::Run { style, .. } = &g[0] else {
                panic!("{g:?}")
            };
            assert!(contrast(style.fg, theme.surface) >= 4.5, "{}", theme.name);
        }
    }

    #[test]
    fn selected_cell_inside_the_current_match_is_readable() {
        for theme in [dark(), light()] {
            let g = row_glyphs(
                theme,
                &[plain('a'), plain('b')],
                None,
                Marks {
                    selected: Some(0..1),
                    matched: Some(0..2),
                    ..Marks::default()
                },
            );
            let Glyph::Run { style, .. } = &g[0] else {
                panic!("{g:?}")
            };
            assert!(contrast(style.fg, theme.selection) >= 4.5, "{}", theme.name);
            // Both cells sit in one run only if they share a colour; unselected 'b' is on
            // the match plate.
            let all: Vec<_> = g
                .iter()
                .filter_map(|g| match g {
                    Glyph::Run { style, text, .. } => Some((text.clone(), style.fg)),
                    _ => None,
                })
                .collect();
            let b = all.iter().find(|(t, _)| t == "b").expect("b drawn once");
            assert!(contrast(b.1, theme.waiting) >= 4.5, "{}", theme.name);
        }
    }

    #[test]
    fn light_ansi_green_on_a_secondary_match_keeps_three_to_one() {
        // SGR 32: Dark's ansi[2] on the default background.
        let green = Cell {
            fg: Rgb(0x4a, 0xde, 0x80),
            ..plain('g')
        };
        for theme in [dark(), light()] {
            let g = row_glyphs(
                theme,
                std::slice::from_ref(&green),
                None,
                Marks {
                    tinted: std::iter::once(0..1).collect(),
                    ..Marks::default()
                },
            );
            let Glyph::Run { style, .. } = &g[0] else {
                panic!("{g:?}")
            };
            let (own, bg) = cell_colors_in(theme, &green);
            let under = composite(match_tint(theme), bg);
            let floor = contrast(own, bg).min(3.0);
            assert!(contrast(style.fg, under) >= floor, "{}", theme.name);
            if theme.dark {
                assert_eq!(style.fg, own, "Dark already passes: unchanged");
            }
        }
        let l = light();
        let (own, bg) = cell_colors_in(l, &green);
        assert!(
            contrast(own, composite(match_tint(l), bg)) < 3.0,
            "needs the fix"
        );
    }
}

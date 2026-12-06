//! How terminal cells are coloured: theme remap, SGR dim and hidden, the readability floor,
//! "improve contrast" (cached) and an inactive pane's dimming. Colours are [`Rgba`]; a frontend
//! converts each one once when it paints.

use std::collections::HashMap;

use twenty2nd_design::theme::{contrast, dark, dim_toward, lift_contrast, Rgb8, Theme};
use twenty2nd_design::tokens::{FONT_TERM_LINE, FONT_TERM_SIZE};
use twenty2nd_design::Rgba;
use twenty2nd_term::{Cell, Rgb};

use crate::prefs::settings::CursorStyle;

/// Contrast "improve contrast" lifts a foreground to (WCAG ratio).
pub const IMPROVED_CONTRAST: f32 = 3.0;
/// The most pairs the contrast cache holds before it starts over.
pub const CONTRAST_CACHE_MAX: usize = 4096;

/// How the terminal text and cursor look (the Terminal settings).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TermLook {
    pub font_size: f32,
    pub improve_contrast: bool,
    pub cursor: CursorStyle,
    pub blink: bool,
}

impl Default for TermLook {
    fn default() -> Self {
        Self {
            font_size: FONT_TERM_SIZE,
            improve_contrast: false,
            cursor: CursorStyle::Block,
            blink: false,
        }
    }
}

impl TermLook {
    /// Row height in points: the design's line height scaled with the font size.
    pub fn line_height(&self) -> f32 {
        (self.font_size * FONT_TERM_LINE / FONT_TERM_SIZE).round()
    }
}

/// `lift_contrast` results per (foreground, background) pair, for the theme at address
/// `theme`: keyed by address, not name, since an untinted copy or a re-imported theme shares
/// its name with another.
#[derive(Default)]
pub struct ContrastCache {
    theme: usize,
    lifted: HashMap<(Rgba, Rgba), Rgba>,
}

impl ContrastCache {
    pub fn lift(&mut self, theme: &Theme, fg: Rgba, bg: Rgba) -> Rgba {
        let key = std::ptr::from_ref(theme) as usize;
        if self.theme != key || self.lifted.len() >= CONTRAST_CACHE_MAX {
            self.lifted.clear();
            self.theme = key;
        }
        *self
            .lifted
            .entry((fg, bg))
            .or_insert_with(|| lift_contrast(fg, bg, IMPROVED_CONTRAST))
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.lifted.len()
    }
}

/// `c` (the daemon resolves cells to 22nd Dark's palette) as `theme` paints it.
pub fn color(theme: &Theme, c: Rgb) -> Rgba {
    theme.term_color(Rgb8(c.0, c.1, c.2))
}

/// An inactive pane's text dimming: foregrounds move toward the background they sit on
/// (`surface` for default-background cells, which paint nothing over the pane).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dim {
    pub level: f32,
    pub surface: Rgba,
}

/// [`cell_colors_in`] for every cell, in order, with foregrounds dimmed by `dim`. Neighbouring
/// cells usually share a style, so a cell with the previous cell's colours and flags reuses
/// its result (dimming included: it runs once per style run, not per cell).
pub fn screen_colors(theme: &Theme, cells: &[Cell], dim: Option<Dim>) -> Vec<(Rgba, Rgba)> {
    screen_colors_with(theme, cells, dim, None)
}

/// [`screen_colors`] with, when `lift` is given, every visible foreground lifted to 3:1 on what
/// it sits on first (before dimming): its own background, or `surface` (the pane fill) for
/// default-background cells, which paint nothing. The work is cached per (foreground,
/// backdrop) pair in the cache, so a changed surface never reuses an old result.
pub fn screen_colors_with(
    theme: &Theme,
    cells: &[Cell],
    dim: Option<Dim>,
    mut lift: Option<(&mut ContrastCache, Rgba)>,
) -> Vec<(Rgba, Rgba)> {
    let mut out = Vec::with_capacity(cells.len());
    let mut prev = None;
    for cell in cells {
        let key = (cell.fg, cell.bg, cell.inverse, cell.dim, cell.hidden);
        let colors = match prev {
            Some((k, c)) if k == key => c,
            _ => {
                let (mut fg, bg) = cell_colors_in(theme, cell);
                if !cell.hidden {
                    if let Some((cache, surface)) = lift.as_mut() {
                        let under = if bg == theme.term_bg { *surface } else { bg };
                        fg = cache.lift(theme, fg, under);
                    }
                    if let Some(d) = dim {
                        let under = if bg == theme.term_bg { d.surface } else { bg };
                        fg = dim_toward(fg, under, d.level);
                    }
                }
                prev = Some((key, (fg, bg)));
                (fg, bg)
            }
        };
        out.push(colors);
    }
    out
}

/// Foreground and background as `theme` paints them, after applying `inverse`, then `dim`
/// (foreground two thirds of the way from the background to its colour) and `hidden`
/// (foreground drawn as background). Colours are remapped first, so dim blends towards the
/// theme's background.
pub fn cell_colors_in(theme: &Theme, cell: &Cell) -> (Rgba, Rgba) {
    let (fg, bg) = blended(theme, cell);
    // Dark is the palette the daemon resolves to: the remap is the identity and the floor below
    // can never fire, so the per-cell contrast maths is skipped (this runs per cell per frame).
    if std::ptr::eq(theme, dark()) {
        return (fg, bg);
    }
    // Remapping must never leave a pair less readable than 3:1 unless the program's own pair
    // (22nd Dark's palette, where the remap is the identity) already was: Light maps the default
    // text colour onto SGR 40's background, and black on white onto grey. Such text is drawn in
    // whichever ink reads. Concealed text stays concealed.
    if !cell.hidden {
        let (ofg, obg) = blended(dark(), cell);
        if contrast(fg, bg) < contrast(ofg, obg).min(3.0) {
            return (theme.ink_on(bg), bg);
        }
    }
    (fg, bg)
}

/// [`cell_colors_in`] before the readability check.
pub fn blended(theme: &Theme, cell: &Cell) -> (Rgba, Rgba) {
    let (fg, bg) = if cell.inverse {
        (cell.bg, cell.fg)
    } else {
        (cell.fg, cell.bg)
    };
    let (fg, bg) = (color(theme, fg), color(theme, bg));
    let fg = if cell.hidden {
        bg
    } else if cell.dim {
        let mix = |f: u8, b: u8| ((2 * f as u16 + b as u16 + 1) / 3) as u8;
        Rgba::from_rgb(
            mix(fg.r(), bg.r()),
            mix(fg.g(), bg.g()),
            mix(fg.b(), bg.b()),
        )
    } else {
        fg
    };
    (fg, bg)
}

/// The tint the other find matches are painted with.
pub fn match_tint(theme: &Theme) -> Rgba {
    theme.waiting.gamma_multiply(0.3)
}

/// `tint` (premultiplied) painted over the opaque `under`.
pub fn composite(tint: Rgba, under: Rgba) -> Rgba {
    let keep = 255 - tint.a() as u16;
    let mix = |t: u8, u: u8| (t as u16 + (u as u16 * keep + 127) / 255).min(255) as u8;
    Rgba::from_rgb(
        mix(tint.r(), under.r()),
        mix(tint.g(), under.g()),
        mix(tint.b(), under.b()),
    )
}

/// `fg` where it reads on `fill` (a selection or unfocused-cursor plate, which replaces the
/// cell's own background, so an inverse cell's light text would vanish), else the theme's
/// terminal foreground.
pub fn readable_on(theme: &Theme, fg: Rgba, fill: Rgba) -> Rgba {
    if contrast(fg, fill) >= 4.5 {
        fg
    } else {
        theme.term_fg
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::fixtures::{plain, TERM_BG, TERM_FG};
    use twenty2nd_design::theme::light;

    #[test]
    fn dim_blends_foreground_toward_background() {
        let cell = Cell {
            dim: true,
            ..plain('d')
        };
        assert_eq!(
            cell_colors_in(dark(), &cell),
            (Rgba::from_rgb(170, 170, 170), TERM_BG)
        );
        assert_eq!(cell_colors_in(dark(), &plain('d')), (TERM_FG, TERM_BG));
    }

    #[test]
    fn dim_applies_to_inverse_foreground() {
        let cell = Cell {
            dim: true,
            inverse: true,
            ..plain('d')
        };
        // Inverse puts the light colour behind and the dark one in front; dim moves the
        // dark foreground a third of the way toward it.
        assert_eq!(
            cell_colors_in(dark(), &cell),
            (Rgba::from_rgb(89, 89, 91), TERM_FG)
        );
    }

    #[test]
    fn contrast_is_cached_per_pair() {
        let grey = Cell {
            fg: Rgb(0x55, 0x55, 0x55),
            ..plain('g')
        };
        let cells = vec![grey.clone(), grey.clone(), plain('x'), grey];
        let mut cache = ContrastCache::default();
        let colors = screen_colors_with(dark(), &cells, None, Some((&mut cache, TERM_BG)));
        assert_eq!(cache.len(), 2, "one entry per distinct (fg, bg)");
        assert_eq!(colors[0], colors[3]);
        assert!(contrast(colors[0].0, colors[0].1) >= 3.0);
        assert_eq!(colors[2].0, TERM_FG, "readable text is untouched");
        let one = vec![plain('a'), plain('b')];
        let mut cache = ContrastCache::default();
        screen_colors_with(dark(), &one, None, Some((&mut cache, TERM_BG)));
        assert_eq!(cache.len(), 1);
        // A theme change starts the cache over.
        screen_colors_with(light(), &one, None, Some((&mut cache, TERM_BG)));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.theme, std::ptr::from_ref(light()) as usize);
    }

    /// Two themes with one name (an untinted copy, or a re-imported theme) are different
    /// themes: the cache starts over rather than reuse the other's colours.
    #[test]
    fn contrast_cache_keys_by_theme_not_name() {
        use twenty2nd_design::themes::{find, untinted};
        let moss = find("moss").unwrap();
        let plain = untinted(moss);
        assert_eq!(moss.name, plain.name);
        let mut cache = ContrastCache::default();
        cache.lift(moss, Rgba::from_gray(0x55), Rgba::from_gray(0x20));
        assert_eq!(cache.len(), 1);
        cache.lift(plain, Rgba::from_gray(0x66), Rgba::from_gray(0x20));
        assert_eq!(cache.len(), 1, "a different theme starts over");
    }

    #[test]
    fn improve_contrast_off_keeps_program_colours() {
        let grey = Cell {
            fg: Rgb(0x55, 0x55, 0x55),
            ..plain('g')
        };
        let cells = [grey.clone()];
        assert_eq!(
            screen_colors(dark(), &cells, None)[0],
            cell_colors_in(dark(), &grey)
        );
        assert_eq!(
            screen_colors(dark(), &cells, None)[0].0,
            Rgba::from_rgb(0x55, 0x55, 0x55)
        );
    }

    #[test]
    fn hidden_cells_stay_hidden_with_contrast_on() {
        let hidden = Cell {
            hidden: true,
            ..plain('h')
        };
        let mut cache = ContrastCache::default();
        let (fg, bg) = screen_colors_with(dark(), &[hidden], None, Some((&mut cache, TERM_BG)))[0];
        assert_eq!(fg, bg);
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn hidden_draws_foreground_as_background() {
        let cell = Cell {
            hidden: true,
            ..plain('h')
        };
        assert_eq!(cell_colors_in(dark(), &cell), (TERM_BG, TERM_BG));
    }

    #[test]
    fn light_theme_repaints_default_cells_and_blends_dim_towards_its_background() {
        let l = light();
        assert_eq!(cell_colors_in(l, &plain('a')), (l.term_fg, l.term_bg));
        let dim = Cell {
            dim: true,
            ..plain('d')
        };
        let (fg, bg) = cell_colors_in(l, &dim);
        assert_eq!(bg, l.term_bg);
        // Two thirds of the way from white to near-black: still dark text, not Dark's grey.
        assert!(
            fg.r() < 0x80 && fg != Rgba::from_rgb(170, 170, 170),
            "{fg:?}"
        );
        // Truecolour is the program's own choice and is never remapped.
        let tc = Cell {
            fg: Rgb(1, 2, 3),
            ..plain('t')
        };
        assert_eq!(cell_colors_in(l, &tc).0, Rgba::from_rgb(1, 2, 3));
    }

    #[test]
    fn default_text_on_ansi_black_background_is_readable() {
        // SGR 40: the daemon gives the cell Dark's ansi[0] as its background.
        for theme in [dark(), light()] {
            let black = Cell {
                bg: Rgb(0x3f, 0x3f, 0x46),
                ..plain('v')
            };
            let (fg, bg) = cell_colors_in(theme, &black);
            let r = contrast(fg, bg);
            assert!(r >= 4.5, "{} {r:.2}", theme.name);
            // Concealed text on the same background stays invisible.
            let hidden = Cell {
                hidden: true,
                ..black
            };
            let (fg, bg) = cell_colors_in(theme, &hidden);
            assert_eq!(fg, bg, "{}", theme.name);
        }
    }

    #[test]
    fn remap_never_leaves_a_readable_pair_below_three_to_one() {
        for theme in [dark(), light()] {
            // SGR 30;47 (black on white-ish) and 0;40 (default text on black).
            for (fg, bg) in [
                (Rgb(0x3f, 0x3f, 0x46), Rgb(0xd4, 0xd4, 0xd8)),
                (Rgb(0xfa, 0xfa, 0xfa), Rgb(0x3f, 0x3f, 0x46)),
            ] {
                let c = Cell {
                    fg,
                    bg,
                    ..plain('x')
                };
                let (f, b) = cell_colors_in(theme, &c);
                assert!(contrast(f, b) >= 3.0, "{} {fg:?}/{bg:?}", theme.name);
            }
        }
        // A pair that was unreadable to begin with (bright black on ANSI black) is left alone.
        let low = Cell {
            fg: Rgb(0x71, 0x71, 0x7a),
            bg: Rgb(0x3f, 0x3f, 0x46),
            ..plain('x')
        };
        assert_eq!(
            cell_colors_in(dark(), &low),
            (
                Rgba::from_rgb(0x71, 0x71, 0x7a),
                Rgba::from_rgb(0x3f, 0x3f, 0x46)
            )
        );
        let l = light();
        // Light's remap makes that pair even worse than the program's own: ink takes over.
        assert_eq!(cell_colors_in(l, &low), (l.ink_on(l.ansi[0]), l.ansi[0]));
    }
}

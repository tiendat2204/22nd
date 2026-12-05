//! Runtime colour themes: 22nd Dark and 22nd Light, and the current one ([`t`]) chosen from a
//! [`Scheme`] and a [`ThemePair`] once per frame by [`apply_with`]. The other built-in and the
//! imported themes live in [`crate::themes`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::OnceLock;

use egui::Color32;

pub use crate::themes::ThemePair;

/// One complete colour theme.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub name: &'static str,
    pub dark: bool,
    pub bg: Color32,
    pub window: Color32,
    pub pane: Color32,
    pub pane_inactive: Color32,
    pub card: Color32,
    pub surface: Color32,
    pub rule: Color32,
    pub rule2: Color32,
    pub fg: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub selection: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub running: Color32,
    pub waiting: Color32,
    pub error: Color32,
    pub claude: Color32,
    pub codex_ink: Color32,
    /// Hatch diagonals, and the base under hatched (unknown, disabled) plates and badges.
    pub hatch: Color32,
    pub hatch_base: Color32,
    /// Text of a disabled unfilled plate (ghost, icon-only): never `dim`; exempt from 4.5:1.
    pub disabled_text: Color32,
    /// The rule left of a filled plate's key hint (primary, success, warning).
    pub key_rule: Color32,
    /// Plate fills on hover and press, per filled variant (label colour: the higher-contrast of
    /// `bg` and `fg`).
    pub primary_hover: Color32,
    pub primary_pressed: Color32,
    pub secondary_hover: Color32,
    pub secondary_pressed: Color32,
    pub running_hover: Color32,
    pub running_pressed: Color32,
    pub waiting_hover: Color32,
    pub waiting_pressed: Color32,
    pub term_fg: Color32,
    pub term_bg: Color32,
    pub ansi: [Color32; 16],
    pub repo_hues: [Color32; 8],
    /// The default inactive-pane level for terminal text (`dim_toward(term_fg, pane_inactive,
    /// inactive_dim)`): the lowest that still reads at 4.5:1.
    pub inactive_dim: f32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const REPO_HUES: [Color32; 8] = [
    rgb(0x3b82f6),
    rgb(0xdb2777),
    rgb(0x059669),
    rgb(0xd97706),
    rgb(0x7c3aed),
    rgb(0x0891b2),
    rgb(0xdc2626),
    rgb(0x65a30d),
];

static DARK: Theme = Theme {
    name: "22nd Dark",
    dark: true,
    bg: rgb(0x0b0b0e),
    window: rgb(0x0e0f13),
    pane: rgb(0x16181d),
    pane_inactive: rgb(0x13151a),
    card: rgb(0x18181e),
    surface: rgb(0x24242b),
    rule: rgb(0x2a2a31),
    rule2: rgb(0x1f1f25),
    fg: rgb(0xf4f4f5),
    dim: rgb(0xc4c4cc),
    faint: rgb(0x91919d),
    selection: rgb(0x1b2b47),
    accent: rgb(0x3b82f6),
    accent_text: rgb(0x60a5fa),
    running: rgb(0x4ade80),
    waiting: rgb(0xfacc15),
    error: rgb(0xf87171),
    claude: rgb(0xd97757),
    codex_ink: Color32::WHITE,
    hatch: rgb(0x1f1f22),
    hatch_base: rgb(0x0f0f11),
    disabled_text: crate::tokens::COLOR_G3,
    key_rule: crate::tokens::COLOR_KEY_RULE,
    primary_hover: rgb(0xd4d4d8),
    primary_pressed: rgb(0xa1a1aa),
    secondary_hover: rgb(0x3f3f46),
    secondary_pressed: rgb(0x18181b),
    running_hover: rgb(0x86efac),
    running_pressed: rgb(0x16a34a),
    waiting_hover: rgb(0xfde047),
    waiting_pressed: rgb(0xca8a04),
    term_fg: rgb(0xfafafa),
    term_bg: rgb(0x09090b),
    ansi: [
        rgb(0x3f3f46),
        rgb(0xf87171),
        rgb(0x4ade80),
        rgb(0xfacc15),
        rgb(0x60a5fa),
        rgb(0xc084fc),
        rgb(0x22d3ee),
        rgb(0xd4d4d8),
        rgb(0x71717a),
        rgb(0xfca5a5),
        rgb(0x86efac),
        rgb(0xfde047),
        rgb(0x93c5fd),
        rgb(0xd8b4fe),
        rgb(0x67e8f9),
        rgb(0xfafafa),
    ],
    repo_hues: REPO_HUES,
    inactive_dim: 0.55,
};

static LIGHT: Theme = Theme {
    name: "22nd Light",
    dark: false,
    bg: rgb(0xfafafa),
    window: rgb(0xe9e9ee),
    pane: rgb(0xffffff),
    pane_inactive: rgb(0xf6f6f8),
    card: rgb(0xffffff),
    surface: rgb(0xe6e6ea),
    rule: rgb(0xd9d9df),
    rule2: rgb(0xececf0),
    fg: rgb(0x18181b),
    dim: rgb(0x3f3f46),
    faint: rgb(0x5f5f69),
    selection: rgb(0xdbe8fd),
    accent: rgb(0x2563eb),
    accent_text: rgb(0x1d4ed8),
    running: rgb(0x166534),
    waiting: rgb(0x92400e),
    error: rgb(0xb91c1c),
    claude: rgb(0xc2410c),
    codex_ink: rgb(0x111111),
    hatch: rgb(0xd9d9df),
    hatch_base: rgb(0xf1f1f4),
    // Lighter than `dim`, >= 3:1 on bg, pane and card.
    disabled_text: rgb(0x80808a),
    // Light's filled plates are dark: white at 28 % (premultiplied).
    key_rule: Color32::from_rgba_premultiplied(72, 72, 72, 72),
    primary_hover: rgb(0x3f3f46),
    primary_pressed: rgb(0x52525b),
    secondary_hover: rgb(0xd4d4d8),
    secondary_pressed: rgb(0xc4c4cc),
    running_hover: rgb(0x15803d),
    running_pressed: rgb(0x14532d),
    waiting_hover: rgb(0x78350f),
    waiting_pressed: rgb(0x451a03),
    term_fg: rgb(0x18181b),
    term_bg: rgb(0xffffff),
    ansi: [
        rgb(0x18181b),
        rgb(0xdc2626),
        rgb(0x16a34a),
        rgb(0xa16207),
        rgb(0x2563eb),
        rgb(0x7c3aed),
        rgb(0x0e7490),
        rgb(0x52525b),
        rgb(0x3f3f46),
        rgb(0xb91c1c),
        rgb(0x15803d),
        rgb(0x854d0e),
        rgb(0x1d4ed8),
        rgb(0x6d28d9),
        rgb(0x155e75),
        rgb(0x18181b),
    ],
    repo_hues: REPO_HUES,
    inactive_dim: 0.62,
};

/// The 22nd Dark theme.
pub fn dark() -> &'static Theme {
    &DARK
}

/// The 22nd Light theme.
pub fn light() -> &'static Theme {
    &LIGHT
}

/// Which theme the app wants: follow the OS (`Auto`), or always light or dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scheme {
    #[default]
    Auto,
    Light,
    Dark,
}

/// The current theme; null means [`dark`] (before any [`apply`]). Only ever holds a
/// `&'static Theme`, so reading it on the paint path is one atomic load, no lock.
static CURRENT: AtomicPtr<Theme> = AtomicPtr::new(std::ptr::null_mut());

/// The current theme: [`dark`] until [`apply`] (or [`set_for_test`]) picks another.
pub fn t() -> &'static Theme {
    let ptr = CURRENT.load(Ordering::Acquire);
    if ptr.is_null() {
        dark()
    } else {
        // SAFETY: `set` only stores pointers made from `&'static Theme`, never freed or mutated.
        unsafe { &*ptr }
    }
}

fn set(theme: &'static Theme) {
    CURRENT.store(std::ptr::from_ref(theme).cast_mut(), Ordering::Release);
}

/// [`resolve_with`] the default pair (22nd Dark, 22nd Light).
pub fn resolve(ctx: &egui::Context, scheme: Scheme) -> &'static Theme {
    resolve_with(ctx, scheme, ThemePair::default())
}

/// The theme `scheme` stands for in `ctx`, from `pair`: `Auto` follows the OS theme, or
/// `ctx`'s fallback theme (dark unless changed) while the OS theme is unknown. Pure: changes
/// nothing.
pub fn resolve_with(ctx: &egui::Context, scheme: Scheme, pair: ThemePair) -> &'static Theme {
    let dark_wanted = match scheme {
        Scheme::Dark => true,
        Scheme::Light => false,
        Scheme::Auto => {
            let os = ctx.system_theme();
            os.unwrap_or_else(|| ctx.options(|o| o.fallback_theme)) == egui::Theme::Dark
        }
    };
    if dark_wanted {
        pair.dark
    } else {
        pair.light
    }
}

/// [`apply_with`] the default pair (22nd Dark, 22nd Light).
pub fn apply(ctx: &egui::Context, scheme: Scheme) {
    apply_with(ctx, scheme, ThemePair::default());
}

/// Make `resolve_with(ctx, scheme, pair)` the current theme and give `ctx` its style. Call once
/// per frame; it only touches `ctx`'s style when the theme there differs. Themes are keyed by
/// address: a re-imported theme of the same name is a new `&'static Theme`, so it restyles.
pub fn apply_with(ctx: &egui::Context, scheme: Scheme, pair: ThemePair) {
    let theme = resolve_with(ctx, scheme, pair);
    set(theme);
    let id = egui::Id::unique("twenty2nd_ui::theme::applied");
    let key = std::ptr::from_ref(theme) as usize;
    let applied = ctx.data(|d| d.get_temp::<usize>(id));
    if applied != Some(key) {
        crate::style::apply(ctx, theme);
        ctx.data_mut(|d| d.insert_temp(id, key));
        // This frame was laid out with the old style: draw the next one in the new theme.
        ctx.request_repaint();
    }
}

/// Make `theme` current, for tests that need a known theme.
#[cfg(any(test, feature = "test-util"))]
pub fn set_for_test(theme: &'static Theme) {
    set(theme);
}

/// sRGB channel to linear light, from a 256-entry table (contrast runs per terminal cell).
fn linear(c: u8) -> f32 {
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| linear_exact(i as u8)))[c as usize]
}

fn linear_exact(c: u8) -> f32 {
    let s = c as f32 / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(c: Color32) -> f32 {
    0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
}

/// An 8-bit RGB colour as the daemon resolves terminal cells (`twenty2nd_term::Rgb`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb8(pub u8, pub u8, pub u8);

/// The terminal's palette slots: 0 `term_fg`, 1 `term_bg`, 2..18 `ansi`, then the dim
/// (two thirds) shade of each of those 18, which the daemon uses for SGR-dim named colours.
const TERM_SLOTS: usize = 36;

/// The dim (two thirds) shade of a terminal palette colour, as the daemon makes SGR-dim ones.
pub fn dim_shade(c: Color32) -> Color32 {
    let f = |v: u8| (v as u16 * 2 / 3) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

impl Theme {
    fn term_slot(&self, slot: usize) -> Color32 {
        let base = match slot % 18 {
            0 => self.term_fg,
            1 => self.term_bg,
            n => self.ansi[n - 2],
        };
        if slot < 18 {
            base
        } else {
            dim_shade(base)
        }
    }

    /// A terminal cell colour as this theme paints it. The daemon resolves default and ANSI
    /// colours (and their dim shades) to 22nd Dark's palette; those map to this theme's colour
    /// at the same slot. The remap is keyed by value: a true colour exactly equal to one of
    /// those Dark entries is remapped too. Every other colour passes through unchanged,
    /// including the 256-colour cube and greys (a known limit: they do not adapt to Light).
    pub fn term_color(&self, c: Rgb8) -> Color32 {
        // Dark is the palette the daemon resolves to: the remap is the identity.
        if std::ptr::eq(self, dark()) {
            return Color32::from_rgb(c.0, c.1, c.2);
        }
        static SLOTS: OnceLock<HashMap<Rgb8, usize>> = OnceLock::new();
        let slots = SLOTS.get_or_init(|| {
            let d = dark();
            let mut m = HashMap::with_capacity(TERM_SLOTS);
            for slot in 0..TERM_SLOTS {
                let k = d.term_slot(slot);
                // First slot wins, so a dim shade never shadows a real palette colour.
                m.entry(Rgb8(k.r(), k.g(), k.b())).or_insert(slot);
            }
            m
        });
        match slots.get(&c) {
            Some(&slot) => self.term_slot(slot),
            None => Color32::from_rgb(c.0, c.1, c.2),
        }
    }

    /// Text on a solid `fill`: whichever of `bg` and `fg` reads better on it.
    pub fn ink_on(&self, fill: Color32) -> Color32 {
        if contrast(self.bg, fill) >= contrast(self.fg, fill) {
            self.bg
        } else {
            self.fg
        }
    }
}

/// WCAG 2.x contrast ratio between two colours (1.0 to 21.0, order-independent).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// `c` moved toward `bg`: `level` 1.0 keeps `c`, 0.0 gives `bg` (an opacity of `level` over
/// `bg`, for an inactive pane's terminal text). Opaque result.
pub fn dim_toward(c: Color32, bg: Color32, level: f32) -> Color32 {
    let level = level.clamp(0.0, 1.0);
    let mix = |f: u8, b: u8| (b as f32 + (f as f32 - b as f32) * level).round() as u8;
    Color32::from_rgb(mix(c.r(), bg.r()), mix(c.g(), bg.g()), mix(c.b(), bg.b()))
}

/// `fg` made readable on `bg`: unchanged when `contrast(fg, bg) >= min`, else mixed toward
/// white (dark `bg`) or black (light `bg`) by the smallest amount that reaches `min` (binary
/// search, 8 steps), so the hue holds as far as the mix allows. When the nearer pole cannot
/// reach `min` (a mid-grey `bg`) the other one is used.
pub fn lift_contrast(fg: Color32, bg: Color32, min: f32) -> Color32 {
    if contrast(fg, bg) >= min {
        return fg;
    }
    let toward = |pole: Color32, k: f32| dim_toward(pole, fg, k);
    let (white, black) = (Color32::WHITE, Color32::BLACK);
    let mut pole = if luminance(bg) < 0.5 { white } else { black };
    if contrast(pole, bg) < min {
        pole = if pole == white { black } else { white };
    }
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..8 {
        let mid = (lo + hi) / 2.0;
        if contrast(toward(pole, mid), bg) >= min {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    toward(pole, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lift_contrast_reaches_three_to_one() {
        let (grey, dark_bg) = (rgb(0x555555), rgb(0x16181d));
        let lifted = lift_contrast(grey, dark_bg, 3.0);
        assert!(contrast(lifted, dark_bg) >= 3.0, "{lifted:?}");
        assert!(luminance(lifted) > luminance(grey), "lighter on dark");
        let on_white = lift_contrast(rgb(0xaaaaaa), Color32::WHITE, 3.0);
        assert!(contrast(on_white, Color32::WHITE) >= 3.0);
        assert!(
            luminance(on_white) < luminance(rgb(0xaaaaaa)),
            "darker on white"
        );
        // Already readable: unchanged.
        let fine = rgb(0xdddddd);
        assert_eq!(lift_contrast(fine, dark_bg, 3.0), fine);
        // A mid-grey background still gets there, via the far pole.
        let mid = rgb(0x808080);
        assert!(contrast(lift_contrast(rgb(0x888888), mid, 3.0), mid) >= 3.0);
    }

    #[test]
    fn dim_toward_endpoints() {
        let (c, bg) = (rgb(0xfafafa), rgb(0x13151a));
        assert_eq!(dim_toward(c, bg, 1.0), c);
        assert_eq!(dim_toward(c, bg, 0.0), bg);
        // 0x13 + (0xfa - 0x13) * 0.55 = 146.05 -> 146; 0x15 -> 147; 0x1a -> 149.
        assert_eq!(dim_toward(c, bg, 0.55), Color32::from_rgb(146, 147, 149));
        // Out-of-range levels clamp.
        assert_eq!(dim_toward(c, bg, 2.0), c);
        assert_eq!(dim_toward(c, bg, -1.0), bg);
    }

    #[test]
    fn linear_table_matches_the_formula() {
        for c in 0..=255u8 {
            assert_eq!(linear(c).to_bits(), linear_exact(c).to_bits(), "{c}");
        }
    }

    #[test]
    fn dark_term_color_is_the_identity() {
        for (r, g, b) in [(0, 0, 0), (0xfa, 0xfa, 0xfa), (0x09, 0x09, 0x0b), (1, 2, 3)] {
            assert_eq!(dark().term_color(Rgb8(r, g, b)), Color32::from_rgb(r, g, b));
        }
        for slot in 0..TERM_SLOTS {
            let k = dark().term_slot(slot);
            assert_eq!(dark().term_color(Rgb8(k.r(), k.g(), k.b())), k);
        }
    }
}

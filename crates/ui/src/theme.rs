//! The egui side of the themes. [`Theme`] mirrors a [`twenty2nd_design::theme::Theme`] with
//! `Color32` fields of the same names, built once per design theme ([`egui_of`]); [`t`] is the
//! mirror of design's current theme, which [`apply_with`] picks once per frame from a
//! [`Scheme`] and a [`ThemePair`]. The themes themselves live in `twenty2nd_design`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};

use egui::Color32;
use twenty2nd_design::theme as design;

use crate::color::{c32, rgba};

pub use twenty2nd_design::theme::{Rgb8, Scheme};
pub use twenty2nd_design::themes::ThemePair;

/// One complete colour theme as egui paints it: the design theme `src`, field by field.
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
    /// The design theme this mirrors.
    pub src: &'static design::Theme,
}

impl Theme {
    fn of(src: &'static design::Theme) -> Theme {
        Theme {
            name: src.name,
            dark: src.dark,
            bg: c32(src.bg),
            window: c32(src.window),
            pane: c32(src.pane),
            pane_inactive: c32(src.pane_inactive),
            card: c32(src.card),
            surface: c32(src.surface),
            rule: c32(src.rule),
            rule2: c32(src.rule2),
            fg: c32(src.fg),
            dim: c32(src.dim),
            faint: c32(src.faint),
            selection: c32(src.selection),
            accent: c32(src.accent),
            accent_text: c32(src.accent_text),
            running: c32(src.running),
            waiting: c32(src.waiting),
            error: c32(src.error),
            claude: c32(src.claude),
            codex_ink: c32(src.codex_ink),
            hatch: c32(src.hatch),
            hatch_base: c32(src.hatch_base),
            disabled_text: c32(src.disabled_text),
            key_rule: c32(src.key_rule),
            primary_hover: c32(src.primary_hover),
            primary_pressed: c32(src.primary_pressed),
            secondary_hover: c32(src.secondary_hover),
            secondary_pressed: c32(src.secondary_pressed),
            running_hover: c32(src.running_hover),
            running_pressed: c32(src.running_pressed),
            waiting_hover: c32(src.waiting_hover),
            waiting_pressed: c32(src.waiting_pressed),
            term_fg: c32(src.term_fg),
            term_bg: c32(src.term_bg),
            ansi: src.ansi.map(c32),
            repo_hues: src.repo_hues.map(c32),
            inactive_dim: src.inactive_dim,
            src,
        }
    }

    /// A terminal cell colour as this theme paints it (see
    /// [`twenty2nd_design::theme::Theme::term_color`]).
    pub fn term_color(&self, c: Rgb8) -> Color32 {
        c32(self.src.term_color(c))
    }

    /// Text on a solid `fill`: whichever of `bg` and `fg` reads better on it.
    pub fn ink_on(&self, fill: Color32) -> Color32 {
        c32(self.src.ink_on(rgba(fill)))
    }
}

/// The mirror of `src`: built on first use, then the same `&'static Theme` for as long as the
/// process runs. Keyed by address (design themes are `'static` and never freed), so a
/// re-imported theme of the same name gets a mirror of its own.
pub fn egui_of(src: &'static design::Theme) -> &'static Theme {
    static MIRRORS: OnceLock<Mutex<HashMap<usize, &'static Theme>>> = OnceLock::new();
    let mut mirrors = MIRRORS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    mirrors
        .entry(std::ptr::from_ref(src) as usize)
        .or_insert_with(|| Box::leak(Box::new(Theme::of(src))))
}

/// The 22nd Dark theme.
pub fn dark() -> &'static Theme {
    static DARK: OnceLock<&'static Theme> = OnceLock::new();
    DARK.get_or_init(|| egui_of(design::dark()))
}

/// The 22nd Light theme.
pub fn light() -> &'static Theme {
    static LIGHT: OnceLock<&'static Theme> = OnceLock::new();
    LIGHT.get_or_init(|| egui_of(design::light()))
}

/// The mirror [`t`] returned last; null before the first call.
static LAST: AtomicPtr<Theme> = AtomicPtr::new(std::ptr::null_mut());

/// The current theme: [`dark`] until [`apply`] (or [`set_for_test`]) picks another. On the
/// paint path this is two atomic loads (design's current theme and the last mirror) and a
/// compare, no lock.
pub fn t() -> &'static Theme {
    let src = design::t();
    let last = LAST.load(Ordering::Acquire);
    if !last.is_null() {
        // SAFETY: `LAST` only ever holds pointers from `egui_of`, leaked and never mutated.
        let last: &'static Theme = unsafe { &*last };
        if std::ptr::eq(last.src, src) {
            return last;
        }
    }
    let theme = egui_of(src);
    LAST.store(std::ptr::from_ref(theme).cast_mut(), Ordering::Release);
    theme
}

/// [`resolve_with`] the default pair (22nd Dark, 22nd Light).
pub fn resolve(ctx: &egui::Context, scheme: Scheme) -> &'static Theme {
    resolve_with(ctx, scheme, ThemePair::default())
}

/// The theme `scheme` stands for in `ctx`, from `pair`: `Auto` follows the OS theme, or
/// `ctx`'s fallback theme (dark unless changed) while the OS theme is unknown. Pure: changes
/// nothing.
pub fn resolve_with(ctx: &egui::Context, scheme: Scheme, pair: ThemePair) -> &'static Theme {
    egui_of(resolve_design(ctx, scheme, pair))
}

fn resolve_design(ctx: &egui::Context, scheme: Scheme, pair: ThemePair) -> &'static design::Theme {
    let system_dark = scheme == Scheme::Auto && {
        let os = ctx.system_theme();
        os.unwrap_or_else(|| ctx.options(|o| o.fallback_theme)) == egui::Theme::Dark
    };
    design::resolve_with(scheme, pair, system_dark)
}

/// [`apply_with`] the default pair (22nd Dark, 22nd Light).
pub fn apply(ctx: &egui::Context, scheme: Scheme) {
    apply_with(ctx, scheme, ThemePair::default());
}

/// Make `resolve_with(ctx, scheme, pair)` the current theme and give `ctx` its style. Call once
/// per frame; it only touches `ctx`'s style when the theme there differs. Themes are keyed by
/// address: a re-imported theme of the same name is a new `&'static Theme`, so it restyles.
pub fn apply_with(ctx: &egui::Context, scheme: Scheme, pair: ThemePair) {
    let src = resolve_design(ctx, scheme, pair);
    design::set_current(src);
    let theme = egui_of(src);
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
    design::set_current(theme.src);
}

/// The dim (two thirds) shade of a terminal palette colour, as the daemon makes SGR-dim ones.
pub fn dim_shade(c: Color32) -> Color32 {
    c32(design::dim_shade(rgba(c)))
}

/// WCAG 2.x contrast ratio between two colours (1.0 to 21.0, order-independent).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    design::contrast(rgba(a), rgba(b))
}

/// `c` moved toward `bg`: `level` 1.0 keeps `c`, 0.0 gives `bg` (an opacity of `level` over
/// `bg`, for an inactive pane's terminal text). Opaque result.
pub fn dim_toward(c: Color32, bg: Color32, level: f32) -> Color32 {
    c32(design::dim_toward(rgba(c), rgba(bg), level))
}

/// `fg` made readable on `bg` (see [`twenty2nd_design::theme::lift_contrast`]).
pub fn lift_contrast(fg: Color32, bg: Color32, min: f32) -> Color32 {
    c32(design::lift_contrast(rgba(fg), rgba(bg), min))
}

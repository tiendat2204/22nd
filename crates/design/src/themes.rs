//! The theme registry: the nine built-in themes, imported ones, and the derivation of a full
//! [`Theme`] from a few seed colours, with contrast auto-correction of the UI text (spec call
//! 10: imported themes are corrected, never rejected).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::Rgba;

use crate::theme::{contrast, dark, dim_toward, light, Theme};

/// The colours a theme is derived from: a built-in's mockup values or a parsed theme file.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeSeed {
    pub name: &'static str,
    /// Which list the theme belongs to; `None` decides by the background ([`is_dark_bg`]).
    pub dark: Option<bool>,
    pub bg: Rgba,
    pub fg: Rgba,
    /// `None`: ANSI blue (`ansi[4]`).
    pub accent: Option<Rgba>,
    /// `None`: the background mixed 30 % toward the accent.
    pub selection: Option<Rgba>,
    pub ansi: [Rgba; 16],
}

/// `a` mixed toward `b` by `k` (0.0 keeps `a`, 1.0 gives `b`).
fn mix(a: Rgba, b: Rgba, k: f32) -> Rgba {
    dim_toward(b, a, k)
}

const fn rgb(hex: u32) -> Rgba {
    Rgba::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The 16 ANSI colours from the eight normal ones: slots 9–14 are the normal colour 25 % toward
/// white (dark) or 20 % toward black (light), slot 8 is black 35 % toward `fg`, slot 15 is `fg`.
pub fn ansi16(normal: [Rgba; 8], fg: Rgba, dark: bool) -> [Rgba; 16] {
    let bright = |c: Rgba| {
        if dark {
            mix(c, Rgba::WHITE, 0.25)
        } else {
            mix(c, Rgba::BLACK, 0.20)
        }
    };
    std::array::from_fn(|i| match i {
        0..=7 => normal[i],
        8 => mix(normal[0], fg, 0.35),
        15 => fg,
        _ => bright(normal[i - 8]),
    })
}

/// Whether `bg` is a dark background: white reads at least as well on it as black.
pub fn is_dark_bg(bg: Rgba) -> bool {
    contrast(bg, Rgba::WHITE) >= contrast(bg, Rgba::BLACK)
}

fn reaches(text: Rgba, backgrounds: &[Rgba], min: f32) -> bool {
    backgrounds.iter().all(|&bg| contrast(text, bg) >= min)
}

/// `text`, or the first 5 % step of it toward white (on a dark first background) or black that
/// reaches `min` on every background; the extreme itself when no step does. Never fails.
pub fn readable(text: Rgba, backgrounds: &[Rgba], min: f32) -> Rgba {
    if reaches(text, backgrounds, min) {
        return text;
    }
    let target = match backgrounds.first() {
        Some(&bg) if !is_dark_bg(bg) => Rgba::BLACK,
        _ => Rgba::WHITE,
    };
    (1..=20)
        .map(|i| dim_toward(target, text, i as f32 / 20.0))
        .find(|&c| reaches(c, backgrounds, min))
        .unwrap_or(target)
}

/// Make the UI text readable: `fg` and `dim` to 7:1 on `bg`, `pane` and `card`, then every
/// text colour to 4.5:1 on every background it is drawn on. Terminal colours are untouched.
pub fn correct(theme: &mut Theme) {
    let body = [theme.bg, theme.pane, theme.card];
    theme.fg = readable(theme.fg, &body, 7.0);
    theme.dim = readable(theme.dim, &body, 7.0);
    let all = [
        theme.bg,
        theme.pane,
        theme.card,
        theme.surface,
        theme.selection,
    ];
    for text in [
        &mut theme.fg,
        &mut theme.dim,
        &mut theme.faint,
        &mut theme.running,
        &mut theme.waiting,
        &mut theme.error,
        &mut theme.accent_text,
    ] {
        *text = readable(*text, &all, 4.5);
    }
}

/// The lowest inactive-pane level, in 0.01 steps from the base theme's (0.55 dark, 0.62
/// light), at which `term_fg` dimmed over `pane_inactive` still reads at 4.5:1; 1.0 if none.
fn default_inactive_dim(t: &Theme) -> f32 {
    let start = if t.dark { 55 } else { 62 };
    (start..=100)
        .map(|n| n as f32 / 100.0)
        .find(|&level| {
            contrast(
                dim_toward(t.term_fg, t.pane_inactive, level),
                t.pane_inactive,
            ) >= 4.5
        })
        .unwrap_or(1.0)
}

/// Plate fills on hover and press, from the (corrected) text colours. On light themes the
/// status fills only darken: their label is the light `bg`, which then only gains contrast.
fn fill_states(t: &mut Theme) {
    t.primary_hover = mix(t.fg, t.bg, 0.15);
    t.primary_pressed = mix(t.fg, t.bg, 0.32);
    t.secondary_hover = mix(t.bg, t.fg, 0.20);
    t.secondary_pressed = mix(t.bg, t.fg, 0.05);
    let (hover, hover_k, pressed_k) = if t.dark {
        (Rgba::WHITE, 0.3, 0.3)
    } else {
        (Rgba::BLACK, 0.15, 0.3)
    };
    t.running_hover = mix(t.running, hover, hover_k);
    t.running_pressed = mix(t.running, Rgba::BLACK, pressed_k);
    t.waiting_hover = mix(t.waiting, hover, hover_k);
    t.waiting_pressed = mix(t.waiting, Rgba::BLACK, pressed_k);
}

/// A full theme from `seed`: UI chrome mixed from bg and fg, status colours from the ANSI
/// palette, provider colours from 22nd Dark/Light; then [`correct`]ed.
pub fn derive(seed: &ThemeSeed) -> Theme {
    let mut t = derive_uncorrected(seed);
    correct(&mut t);
    fill_states(&mut t);
    t.inactive_dim = default_inactive_dim(&t);
    t
}

/// [`derive`]'s mixes before [`correct`] (and the fill states and dim level that follow it):
/// what the tests compare the built-ins against (ruling R6).
pub fn derive_uncorrected(seed: &ThemeSeed) -> Theme {
    let is_dark = seed.dark.unwrap_or_else(|| is_dark_bg(seed.bg));
    let base = if is_dark { dark() } else { light() };
    let (bg, fg) = (seed.bg, seed.fg);
    let accent = seed.accent.unwrap_or(seed.ansi[4]);
    let rule2 = mix(bg, fg, 0.11);
    Theme {
        name: seed.name,
        dark: is_dark,
        bg,
        window: mix(bg, fg, 0.03),
        pane: mix(bg, fg, 0.07),
        pane_inactive: mix(bg, fg, 0.05),
        card: mix(bg, fg, 0.08),
        surface: mix(bg, fg, 0.14),
        rule: mix(bg, fg, 0.18),
        rule2,
        fg,
        dim: mix(fg, bg, 0.22),
        faint: mix(fg, bg, 0.42),
        selection: seed.selection.unwrap_or_else(|| mix(bg, accent, 0.30)),
        accent,
        accent_text: accent,
        running: seed.ansi[2],
        waiting: seed.ansi[3],
        error: seed.ansi[1],
        claude: base.claude,
        codex_ink: base.codex_ink,
        hatch: rule2,
        hatch_base: mix(bg, fg, 0.02),
        disabled_text: mix(fg, bg, 0.62),
        key_rule: base.key_rule,
        primary_hover: fg,
        primary_pressed: fg,
        secondary_hover: bg,
        secondary_pressed: bg,
        running_hover: fg,
        running_pressed: fg,
        waiting_hover: fg,
        waiting_pressed: fg,
        term_fg: fg,
        term_bg: bg,
        ansi: seed.ansi,
        repo_hues: base.repo_hues,
        inactive_dim: 1.0,
    }
}

/// A theme in the registry, by its stable id (what `settings.json` stores).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeDef {
    pub id: &'static str,
    pub theme: &'static Theme,
}

/// A seed from a mockup card: bg, fg, accent and the eight normal ANSI colours.
fn card(name: &'static str, dark: bool, colours: [u32; 3], normal: [u32; 8]) -> ThemeSeed {
    let [bg, fg, accent] = colours.map(rgb);
    ThemeSeed {
        name,
        dark: Some(dark),
        bg,
        fg,
        accent: Some(accent),
        selection: None,
        ansi: ansi16(normal.map(rgb), fg, dark),
    }
}

/// The derived built-ins' ids and seeds (the mockup cards), in list order.
pub fn builtin_seeds() -> [(&'static str, ThemeSeed); 7] {
    [
        (
            "high-contrast",
            card(
                "High Contrast",
                true,
                [0x000000, 0xffffff, 0x7cb8ff],
                [
                    0x52525b, 0xff6b6b, 0x5cf08f, 0xffd43b, 0x74b9ff, 0xd29bff, 0x3fe0f5, 0xffffff,
                ],
            ),
        ),
        (
            "saigon-night",
            card(
                "Saigon Night",
                true,
                [0x12101c, 0xe6e1ff, 0xa78bfa],
                [
                    0x3b3552, 0xff7a93, 0x7ee0a1, 0xffcf70, 0x8fb0ff, 0xc39bff, 0x6fdcf2, 0xe6e1ff,
                ],
            ),
        ),
        (
            "moss",
            card(
                "Moss",
                true,
                [0x0f1512, 0xdfe9e2, 0x34d399],
                [
                    0x2c3a33, 0xf08a7e, 0x7fd6a4, 0xe8c770, 0x7fb2e5, 0xc59de0, 0x6ad4c9, 0xdfe9e2,
                ],
            ),
        ),
        (
            "amber",
            card(
                "Amber",
                true,
                [0x16110a, 0xf3e6d3, 0xf59e0b],
                [
                    0x3a2f22, 0xf2785c, 0xa8d08d, 0xf5b942, 0x8fb4d9, 0xd39bc4, 0x7fcdc1, 0xf3e6d3,
                ],
            ),
        ),
        (
            "paper",
            card(
                "Paper",
                false,
                [0xf7f3ea, 0x2b2620, 0xb45309],
                [
                    0x2b2620, 0xc2410c, 0x4d7c0f, 0xa16207, 0x1d4ed8, 0x7e22ce, 0x0e7490, 0xa8a29e,
                ],
            ),
        ),
        (
            "mint",
            card(
                "Mint",
                false,
                [0xeefaf4, 0x14302a, 0x059669],
                [
                    0x14302a, 0xdc2626, 0x059669, 0xb45309, 0x2563eb, 0x7c3aed, 0x0d9488, 0x94a3b8,
                ],
            ),
        ),
        (
            "mist",
            card(
                "Mist",
                false,
                [0xf1f5f9, 0x0f172a, 0x0284c7],
                [
                    0x0f172a, 0xe11d48, 0x16a34a, 0xa16207, 0x0284c7, 0x9333ea, 0x0891b2, 0x94a3b8,
                ],
            ),
        ),
    ]
}

/// The nine built-in themes, dark list first: 22nd Dark, High Contrast, Saigon Night, Moss,
/// Amber, 22nd Light, Paper, Mint, Mist.
pub fn builtins() -> &'static [ThemeDef] {
    static BUILTINS: OnceLock<Vec<ThemeDef>> = OnceLock::new();
    BUILTINS.get_or_init(|| {
        let derived: Vec<ThemeDef> = builtin_seeds()
            .into_iter()
            .map(|(id, seed)| ThemeDef {
                id,
                theme: Box::leak(Box::new(derive(&seed))),
            })
            .collect();
        let (dark_list, light_list) = derived.split_at(4);
        let mut all = vec![ThemeDef {
            id: "22nd-dark",
            theme: dark(),
        }];
        all.extend_from_slice(dark_list);
        all.push(ThemeDef {
            id: "22nd-light",
            theme: light(),
        });
        all.extend_from_slice(light_list);
        all
    })
}

fn imported_list() -> &'static Mutex<Vec<ThemeDef>> {
    static IMPORTED: Mutex<Vec<ThemeDef>> = Mutex::new(Vec::new());
    &IMPORTED
}

/// The theme with `id`: a built-in, else an imported one.
pub fn find(id: &str) -> Option<&'static Theme> {
    if let Some(d) = builtins().iter().find(|d| d.id == id) {
        return Some(d.theme);
    }
    let list = imported_list().lock().unwrap_or_else(|e| e.into_inner());
    list.iter().find(|d| d.id == id).map(|d| d.theme)
}

/// Add an imported theme under `id`, replacing any earlier one with that id. Leaks the theme
/// (once per call: imports are rare and owner-driven) so it can be a `&'static Theme`.
pub fn register_imported(id: &str, theme: Theme) -> &'static Theme {
    let theme: &'static Theme = Box::leak(Box::new(theme));
    let mut list = imported_list().lock().unwrap_or_else(|e| e.into_inner());
    match list.iter_mut().find(|d| d.id == id) {
        Some(d) => d.theme = theme,
        None => list.push(ThemeDef {
            id: Box::leak(id.to_owned().into_boxed_str()),
            theme,
        }),
    }
    theme
}

/// Drop the imported theme `id` (a no-op when there is none). The leaked theme stays leaked.
pub fn unregister_imported(id: &str) {
    imported_list()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|d| d.id != id);
}

/// The imported themes, sorted by name.
pub fn imported() -> Vec<ThemeDef> {
    let mut list = imported_list()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    list.sort_by(|a, b| a.theme.name.cmp(b.theme.name));
    list
}

/// `theme` without its UI tint ("Tint with theme" off): 22nd Dark's or Light's chrome, with
/// `theme`'s terminal colours and accent, then [`correct`]ed. Cached per theme; 22nd Dark and
/// Light are returned as they are.
pub fn untinted(theme: &'static Theme) -> &'static Theme {
    let base = if theme.dark { dark() } else { light() };
    if std::ptr::eq(theme, dark()) || std::ptr::eq(theme, light()) {
        return theme;
    }
    static CACHE: OnceLock<Mutex<HashMap<usize, &'static Theme>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let key = std::ptr::from_ref(theme) as usize;
    if let Some(&cached) = cache.get(&key) {
        return cached;
    }
    let mut t = Theme {
        name: theme.name,
        term_fg: theme.term_fg,
        term_bg: theme.term_bg,
        ansi: theme.ansi,
        accent: theme.accent,
        accent_text: theme.accent_text,
        ..base.clone()
    };
    correct(&mut t);
    t.inactive_dim = default_inactive_dim(&t);
    let t: &'static Theme = Box::leak(Box::new(t));
    cache.insert(key, t);
    t
}

/// The theme for each scheme: Dark's and Light's chosen themes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemePair {
    pub dark: &'static Theme,
    pub light: &'static Theme,
}

impl Default for ThemePair {
    fn default() -> Self {
        Self {
            dark: dark(),
            light: light(),
        }
    }
}

/// The pair for the stored ids. An unknown id, or one from the other list, falls back to that
/// list's default (22nd Dark, 22nd Light). `tint` off swaps each for its [`untinted`] form.
pub fn pair(dark_id: &str, light_id: &str, tint: bool) -> ThemePair {
    let pick = |id: &str, want_dark: bool, default: &'static Theme| {
        let theme = find(id).filter(|t| t.dark == want_dark).unwrap_or(default);
        if tint {
            theme
        } else {
            untinted(theme)
        }
    };
    ThemePair {
        dark: pick(dark_id, true, dark()),
        light: pick(light_id, false, light()),
    }
}

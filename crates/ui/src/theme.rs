//! Runtime colour themes: 22nd Dark and 22nd Light.

use egui::Color32;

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
    pub term_fg: Color32,
    pub term_bg: Color32,
    pub ansi: [Color32; 16],
    pub repo_hues: [Color32; 8],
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
    faint: rgb(0x8b8b96),
    selection: rgb(0x1b2b47),
    accent: rgb(0x3b82f6),
    accent_text: rgb(0x60a5fa),
    running: rgb(0x4ade80),
    waiting: rgb(0xfacc15),
    error: rgb(0xf87171),
    claude: rgb(0xd97757),
    codex_ink: Color32::WHITE,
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
    faint: rgb(0x6b6b75),
    selection: rgb(0xdbe8fd),
    accent: rgb(0x2563eb),
    accent_text: rgb(0x2563eb),
    running: rgb(0x16a34a),
    waiting: rgb(0xb45309),
    error: rgb(0xdc2626),
    claude: rgb(0xc2410c),
    codex_ink: rgb(0x111111),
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
};

/// The 22nd Dark theme.
pub fn dark() -> &'static Theme {
    &DARK
}

/// The 22nd Light theme.
pub fn light() -> &'static Theme {
    &LIGHT
}

fn linear(c: u8) -> f32 {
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

/// WCAG 2.x contrast ratio between two colours (1.0 to 21.0, order-independent).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

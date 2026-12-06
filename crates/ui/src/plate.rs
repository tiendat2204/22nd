//! Filled spec plates: the buttons of component direction A
//! (`docs/design/m4/components/`, `sheet-a.html`).
//!
//! A control is one flat block whose colour is its meaning (see the README's FUNCTION →
//! VARIANT table): an optional Lucide icon, a CAPS 11/600 label and an optional shortcut in a
//! key sub-plate split off by a 1 px rule. Hover lightens the block, pressed darkens it, focus
//! adds `+` crosses outside the corners (never a ring), disabled is hatched and busy keeps its
//! colour under dark stripes with a spinner icon and a busy label. Painted as one rect, the
//! hatch or stripe hairlines, one rule and up to three galleys: no radius, stroke or shadow.

use egui::text::LayoutJob;
use egui::{pos2, vec2, Color32, Galley, Painter, Rect, Response, Sense, Ui, WidgetInfo};
use std::sync::Arc;

use crate::color::c32;
use crate::fonts::{self, cap_text, tracked};
use crate::icons::Icon;
use crate::paint::{corner_marks_outside, hatch_clipped, stripes, vline};
use crate::theme::{t, Theme};
use crate::tokens::*;

/// What a plate does, which sets its colour. One primary per surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Variant {
    /// The one step forward: create worktree, add repo, add account, log in (fg plate).
    Primary,
    /// Cancel, close dialog, refresh (surface plate).
    Secondary,
    /// Loses data or kills work: delete worktree + branch, remove account, kill a terminal
    /// with a running agent (`#7f1d1d` plate).
    Destructive,
    /// Starts something live: run agent, resume, re-attach (green plate).
    Success,
    /// Waiting on you, diverged or degraded: re-share config, retry daemon upgrade (yellow).
    Warning,
    /// Inline table actions, tab-bar hints, log out, the "add repo" row (no plate, dim text).
    Ghost,
    /// Inline remove, row-hover delete (no plate, `#f87171` text).
    GhostDanger,
    /// Split right/down, new tab, close tab: a square icon plate (26, or 22 small).
    IconOnly,
    /// [`Variant::IconOnly`] that hovers red: close a tab with a running agent.
    IconOnlyDanger,
}

impl Variant {
    /// Every variant, in the sheet's row order.
    pub const ALL: [Variant; 9] = [
        Variant::Primary,
        Variant::Secondary,
        Variant::Destructive,
        Variant::Success,
        Variant::Warning,
        Variant::Ghost,
        Variant::GhostDanger,
        Variant::IconOnly,
        Variant::IconOnlyDanger,
    ];

    /// A solid block at rest (as opposed to ghost and icon-only plates).
    pub const fn is_filled(self) -> bool {
        matches!(
            self,
            Variant::Primary
                | Variant::Secondary
                | Variant::Destructive
                | Variant::Success
                | Variant::Warning
        )
    }

    /// A square plate with only an icon (the label is the accessible name).
    pub const fn is_icon_only(self) -> bool {
        matches!(self, Variant::IconOnly | Variant::IconOnlyDanger)
    }
}

/// One of the sheet's columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlateState {
    Default,
    Hover,
    Pressed,
    Focus,
    Disabled,
    Busy,
}

impl PlateState {
    /// Every state, in the sheet's column order.
    pub const ALL: [PlateState; 6] = [
        PlateState::Default,
        PlateState::Hover,
        PlateState::Pressed,
        PlateState::Focus,
        PlateState::Disabled,
        PlateState::Busy,
    ];
}

/// How a plate paints in one state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlateLook {
    /// The block; `None` paints no block.
    pub fill: Option<Color32>,
    /// `COLOR_HATCH` diagonals over the block (disabled filled plates, busy ghost plates).
    pub hatch: bool,
    /// Dark `COLOR_BUSY_STRIPE` stripes over the block (busy filled plates).
    pub stripes: bool,
    /// Icon and label colour; the shortcut uses it at `PLATE_KEY_ALPHA`.
    pub text: Color32,
    /// The 1 px rule in front of the key sub-plate.
    pub key_rule: Color32,
    /// `+` focus crosses outside the corners.
    pub marks: bool,
}

/// One variant's colours: (fill, text) at rest, on hover and pressed, plus its key rule.
struct Palette {
    rest: (Option<Color32>, Color32),
    hover: (Color32, Color32),
    pressed: (Color32, Color32),
    key_rule: Color32,
}

fn palette(t: &Theme, variant: Variant) -> Palette {
    let p = |rest, hover, pressed, key_rule| Palette {
        rest,
        hover,
        pressed,
        key_rule,
    };
    // A solid theme fill carries the better-reading of `bg` and `fg` (bg in 22nd Dark).
    let solid = |fill: Color32| (fill, t.ink_on(fill));
    match variant {
        Variant::Primary => p(
            (Some(t.fg), t.ink_on(t.fg)),
            solid(t.primary_hover),
            solid(t.primary_pressed),
            t.key_rule,
        ),
        Variant::Secondary => p(
            (Some(t.surface), t.fg),
            (t.secondary_hover, t.fg),
            (t.secondary_pressed, t.dim),
            c32(COLOR_G3),
        ),
        Variant::Destructive => p(
            (Some(c32(COLOR_DESTRUCTIVE)), c32(COLOR_DESTRUCTIVE_FG)),
            (c32(COLOR_DESTRUCTIVE_HOVER), c32(COLOR_DESTRUCTIVE_FG)),
            (
                c32(COLOR_DESTRUCTIVE_PRESSED),
                c32(COLOR_DESTRUCTIVE_PRESSED_FG),
            ),
            c32(COLOR_DESTRUCTIVE_PRESSED),
        ),
        Variant::Success => p(
            (Some(t.running), t.ink_on(t.running)),
            solid(t.running_hover),
            solid(t.running_pressed),
            t.key_rule,
        ),
        Variant::Warning => p(
            (Some(t.waiting), t.ink_on(t.waiting)),
            solid(t.waiting_hover),
            solid(t.waiting_pressed),
            t.key_rule,
        ),
        Variant::Ghost => p(
            (None, t.dim),
            (t.selection, t.fg),
            (t.surface, t.fg),
            t.surface,
        ),
        Variant::GhostDanger => p(
            (None, t.error),
            (c32(COLOR_DANGER_HOVER), c32(COLOR_DESTRUCTIVE_PRESSED_FG)),
            (c32(COLOR_DESTRUCTIVE), c32(COLOR_DESTRUCTIVE_FG)),
            t.surface,
        ),
        Variant::IconOnly => p((None, t.dim), (t.surface, t.fg), (t.fg, t.bg), t.surface),
        Variant::IconOnlyDanger => p(
            (None, t.dim),
            (c32(COLOR_DESTRUCTIVE), c32(COLOR_DESTRUCTIVE_FG)),
            (
                c32(COLOR_DESTRUCTIVE_PRESSED),
                c32(COLOR_DESTRUCTIVE_PRESSED_FG),
            ),
            t.surface,
        ),
    }
}

/// The colours of `variant` in `state` (sheet-a.html `.v-*` rules) in the current theme.
pub fn plate_look(variant: Variant, state: PlateState) -> PlateLook {
    plate_look_in(t(), variant, state)
}

/// The colours of `variant` in `state` in `theme`.
pub fn plate_look_in(theme: &Theme, variant: Variant, state: PlateState) -> PlateLook {
    let palette = palette(theme, variant);
    let rest = PlateLook {
        fill: palette.rest.0,
        hatch: false,
        stripes: false,
        text: palette.rest.1,
        key_rule: palette.key_rule,
        marks: false,
    };
    let filled = variant.is_filled();
    match state {
        PlateState::Default => rest,
        PlateState::Focus => PlateLook {
            marks: true,
            ..rest
        },
        PlateState::Hover => PlateLook {
            fill: Some(palette.hover.0),
            text: palette.hover.1,
            ..rest
        },
        PlateState::Pressed => PlateLook {
            fill: Some(palette.pressed.0),
            text: palette.pressed.1,
            ..rest
        },
        PlateState::Disabled if filled => PlateLook {
            fill: Some(theme.hatch_base),
            hatch: true,
            text: c32(COLOR_G5),
            key_rule: theme.rule,
            ..rest
        },
        PlateState::Disabled => PlateLook {
            fill: None,
            text: theme.disabled_text,
            ..rest
        },
        PlateState::Busy if filled => PlateLook {
            stripes: true,
            ..rest
        },
        PlateState::Busy => PlateLook {
            fill: None,
            hatch: true,
            ..rest
        },
    }
}

/// The state a live plate shows: busy, then disabled, pressed, hovered, focused, default.
pub fn resolve_state(
    enabled: bool,
    busy: bool,
    pressed: bool,
    hovered: bool,
    focused: bool,
) -> PlateState {
    if busy {
        PlateState::Busy
    } else if !enabled {
        PlateState::Disabled
    } else if pressed {
        PlateState::Pressed
    } else if hovered {
        PlateState::Hover
    } else if focused {
        PlateState::Focus
    } else {
        PlateState::Default
    }
}

/// Sizes of one plate size (regular 26 px or small 22 px).
struct Metrics {
    height: f32,
    pad: f32,
    gap: f32,
    icon: f32,
    label: f32,
    /// Letter spacing; CSS also adds it after the last letter, so the label advances by it.
    tracking: f32,
    icon_only: f32,
}

fn metrics(small: bool) -> Metrics {
    if small {
        Metrics {
            height: PLATE_SM_HEIGHT,
            pad: PLATE_SM_PAD,
            gap: PLATE_SM_GAP,
            icon: PLATE_SM_ICON,
            label: PLATE_SM_LABEL_SIZE,
            tracking: PLATE_SM_LABEL_SIZE * PLATE_TRACKING / PLATE_LABEL_SIZE,
            icon_only: PLATE_SM_ICON_ONLY,
        }
    } else {
        Metrics {
            height: PLATE_HEIGHT,
            pad: PLATE_PAD,
            gap: PLATE_GAP,
            icon: PLATE_ICON,
            label: PLATE_LABEL_SIZE,
            tracking: PLATE_TRACKING,
            icon_only: PLATE_ICON_ONLY,
        }
    }
}

/// A plate button. Build with [`PlateButton::new`], finish with [`PlateButton::show`];
/// [`plate_button`] is the one-call form.
#[must_use = "call .show(ui)"]
pub struct PlateButton<'a> {
    variant: Variant,
    label: &'a str,
    icon: Option<Icon>,
    shortcut: Option<&'a str>,
    small: bool,
    busy: bool,
    busy_label: Option<&'a str>,
    forced: Option<PlateState>,
}

impl<'a> PlateButton<'a> {
    /// A `variant` plate reading `label` (shown in CAPS; the accessible name of icon-only
    /// plates).
    pub fn new(variant: Variant, label: &'a str) -> Self {
        Self {
            variant,
            label,
            icon: None,
            shortcut: None,
            small: false,
            busy: false,
            busy_label: None,
            forced: None,
        }
    }

    /// The Lucide icon in front of the label (the only content of icon-only plates).
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The shortcut in the key sub-plate (`"↵"`, `"esc"`, `"⌘⌫"`); shown as given.
    pub fn shortcut(mut self, shortcut: &'a str) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    /// The 22 px size (pad 8, CAPS 10.5, icon 12).
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Busy: stripes (or hatch), a spinner icon, the busy label, no key, no clicks.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// The label while busy (`"stopping…"`); defaults to the label.
    pub fn busy_label(mut self, label: &'a str) -> Self {
        self.busy_label = Some(label);
        self
    }

    /// Paint `state` whatever the pointer and focus do (component sheets and tests).
    pub fn force_state(mut self, state: PlateState) -> Self {
        self.forced = Some(state);
        self
    }

    /// Allocate, paint and return the plate's response (`Sense::click`, or hover while busy).
    pub fn show(self, ui: &mut Ui) -> Response {
        let m = metrics(self.small);
        let busy = self.busy || self.forced == Some(PlateState::Busy);
        let (icon, label, shortcut) = if busy {
            let label = self.busy_label.unwrap_or(self.label);
            (Some(Icon::LoaderCircle), label, None)
        } else {
            (self.icon, self.label, self.shortcut)
        };
        let layout = |job: LayoutJob| ui.painter().layout_job(job);
        let icon_size = if self.variant.is_icon_only() {
            PLATE_ICON_ONLY_GLYPH
        } else {
            m.icon
        };
        let icon_galley = icon.map(|icon| {
            ui.painter().layout_no_wrap(
                icon.to_string(),
                fonts::icon(icon_size),
                Color32::PLACEHOLDER,
            )
        });
        let (label_galley, key_galley) = if self.variant.is_icon_only() {
            (None, None)
        } else {
            let label_job = tracked(
                &cap_text(label),
                fonts::strong(m.label),
                Color32::PLACEHOLDER,
                m.tracking,
            );
            let key = shortcut.map(|key| {
                ui.painter().layout_no_wrap(
                    key.to_owned(),
                    egui::FontId::monospace(m.label),
                    Color32::PLACEHOLDER,
                )
            });
            (Some(layout(label_job)), key)
        };

        let width = if self.variant.is_icon_only() {
            m.icon_only
        } else {
            let mut parts = Vec::new();
            if let Some(g) = &icon_galley {
                parts.push(g.size().x);
            }
            if let Some(g) = &label_galley {
                parts.push(g.size().x + m.tracking);
            }
            let content: f32 = parts.iter().sum::<f32>() + m.gap * (parts.len() as f32 - 1.0);
            let key = key_galley.as_ref().map_or(0.0, |g| {
                m.gap + PLATE_KEY_GAP + 1.0 + PLATE_KEY_PAD + g.size().x
            });
            // sheet-a keeps a gap after a busy label (its progress-bar slot).
            let busy_tail = if busy { m.gap } else { 0.0 };
            (m.pad * 2.0 + content.max(0.0) + key + busy_tail).round()
        };
        let sense = if busy { Sense::hover() } else { Sense::click() };
        let (rect, response) = ui.allocate_exact_size(vec2(width, m.height), sense);
        let enabled = ui.is_enabled() && !busy;
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, self.label));
        if !ui.is_rect_visible(rect.expand(PLATE_MARK_ARM)) {
            return response;
        }
        let state = self.forced.unwrap_or_else(|| {
            resolve_state(
                ui.is_enabled(),
                busy,
                response.is_pointer_button_down_on(),
                response.hovered(),
                response.has_focus(),
            )
        });
        let mut look = plate_look(self.variant, state);
        if self.forced.is_none() && response.has_focus() && enabled {
            look.marks = true;
        }
        let parts = Parts {
            icon: icon_galley,
            label: label_galley,
            key: key_galley,
        };
        paint_plate(
            ui.painter(),
            rect,
            &m,
            &look,
            parts,
            self.variant.is_icon_only(),
        );
        response
    }
}

/// A plate button: `variant` colours, an optional icon, `label` in CAPS and an optional
/// shortcut in the key sub-plate. Disable it with `ui.add_enabled_ui(false, ..)`; for small,
/// busy or icon-only plates use [`PlateButton`].
pub fn plate_button(
    ui: &mut Ui,
    variant: Variant,
    icon: Option<Icon>,
    label: &str,
    shortcut: Option<&str>,
) -> Response {
    let mut plate = PlateButton::new(variant, label);
    if let Some(icon) = icon {
        plate = plate.icon(icon);
    }
    if let Some(shortcut) = shortcut {
        plate = plate.shortcut(shortcut);
    }
    plate.show(ui)
}

struct Parts {
    icon: Option<Arc<Galley>>,
    label: Option<Arc<Galley>>,
    key: Option<Arc<Galley>>,
}

/// Top-left of a galley of `size` centred vertically in `rect` at `x`.
fn centred(rect: Rect, x: f32, height: f32) -> egui::Pos2 {
    pos2(x, rect.center().y - height / 2.0)
}

/// Lucide galleys are one em tall; undo the inline baseline tweak so the glyph is centred.
fn icon_pos(rect: Rect, x: f32, galley: &Galley) -> egui::Pos2 {
    let size = galley.size();
    let mut at = centred(rect, x, size.y);
    at.y -= ICON_BASELINE * size.y;
    at
}

fn paint_plate(
    painter: &Painter,
    rect: Rect,
    m: &Metrics,
    look: &PlateLook,
    parts: Parts,
    icon_only: bool,
) {
    if let Some(fill) = look.fill {
        painter.rect_filled(rect, 0.0, fill);
    }
    if look.hatch {
        hatch_clipped(painter, rect);
    }
    if look.stripes {
        stripes(
            painter,
            rect,
            PLATE_STRIPE_PITCH,
            PLATE_STRIPE_WIDTH,
            c32(COLOR_BUSY_STRIPE),
        );
    }
    if icon_only {
        if let Some(icon) = parts.icon {
            let x = rect.center().x - icon.size().x / 2.0;
            painter.galley(icon_pos(rect, x, &icon), icon, look.text);
        }
    } else {
        let mut x = rect.min.x + m.pad;
        if let Some(icon) = parts.icon {
            let w = icon.size().x;
            painter.galley(icon_pos(rect, x, &icon), icon, look.text);
            x += w + m.gap;
        }
        if let Some(label) = parts.label {
            let size = label.size();
            painter.galley(centred(rect, x, size.y), label, look.text);
            x += size.x + m.tracking;
        }
        if let Some(key) = parts.key {
            x += m.gap + PLATE_KEY_GAP;
            vline(painter, x, rect.y_range(), look.key_rule);
            x += 1.0 + PLATE_KEY_PAD;
            let y = key.size().y;
            painter.galley(
                centred(rect, x, y),
                key,
                look.text.gamma_multiply(PLATE_KEY_ALPHA),
            );
        }
    }
    if look.marks {
        corner_marks_outside(painter, rect, PLATE_MARK_ARM, PLATE_MARK_OUT, t().fg);
    }
}

//! Badges: the plates at 18 px (`sheet-a.html` `.tag`). A solid plate is a live fact, a
//! hatched one means unknown or absent; colour means one thing only (green live, yellow
//! waiting/degraded, red loses work, surface neutral, fg selected).

use egui::{pos2, vec2, Color32, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::color::c32;
use crate::fonts::{self, tracked};
use crate::icons::Icon;
use crate::paint::{hair_width, hatch_clipped};
use crate::theme::{t, Theme};
use crate::tokens::*;

use twenty2nd_design::status::BadgeFill as DesignFill;
pub use twenty2nd_design::status::{badge_text, AgentState, BadgeFont, BadgeKind};

/// A badge's block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BadgeFill {
    /// No block (`Δ0`).
    None,
    /// A solid flat block.
    Solid(Color32),
    /// The theme's `hatch_base` under the hatch, framed by the rule hairline: unknown or absent.
    Hatch,
}

/// How a badge paints.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BadgeLook {
    pub fill: BadgeFill,
    pub text: Color32,
    pub icon: Option<Icon>,
    /// A `BADGE_DOT` square after the icon (signed in).
    pub dot: Option<Color32>,
    pub font: BadgeFont,
}

/// The colours, icon and type of `kind` (the README's badge rows) in the current theme.
pub fn badge_look(kind: &BadgeKind) -> BadgeLook {
    badge_look_in(t(), kind)
}

/// The colours, icon and type of `kind` in `t`: design's table
/// ([`twenty2nd_design::status::badge_look_in`]) in egui colours.
pub fn badge_look_in(t: &Theme, kind: &BadgeKind) -> BadgeLook {
    let look = twenty2nd_design::status::badge_look_in(t.src, kind);
    BadgeLook {
        fill: match look.fill {
            DesignFill::None => BadgeFill::None,
            DesignFill::Solid(c) => BadgeFill::Solid(c32(c)),
            DesignFill::Hatch => BadgeFill::Hatch,
        },
        text: c32(look.text),
        icon: look.icon,
        dot: look.dot.map(c32),
        font: look.font,
    }
}

type Galleys = (
    std::sync::Arc<egui::Galley>,
    Option<std::sync::Arc<egui::Galley>>,
);

fn badge_galleys(painter: &egui::Painter, kind: &BadgeKind, look: &BadgeLook) -> (Galleys, f32) {
    let font = if look.font.strong {
        fonts::strong(look.font.size)
    } else {
        egui::FontId::monospace(look.font.size)
    };
    let label = painter.layout_job(tracked(
        &badge_text(kind),
        font,
        Color32::PLACEHOLDER,
        look.font.tracking,
    ));
    let icon = look.icon.map(|icon| {
        painter.layout_no_wrap(
            icon.to_string(),
            fonts::icon(BADGE_ICON),
            Color32::PLACEHOLDER,
        )
    });
    // CSS letter spacing also follows the last letter.
    let mut width = BADGE_PAD * 2.0 + label.size().x + look.font.tracking;
    if let Some(icon) = &icon {
        width += icon.size().x + BADGE_GAP;
    }
    if look.dot.is_some() {
        width += BADGE_DOT + BADGE_GAP;
    }
    ((label, icon), width.round())
}

/// Width [`badge`] allocates for `kind` (for layouts that measure before drawing).
pub fn badge_width(painter: &egui::Painter, kind: &BadgeKind) -> f32 {
    badge_galleys(painter, kind, &badge_look(kind)).1
}

/// Paint one 18 px badge for `kind` and return its response (`Sense::hover`).
pub fn badge(ui: &mut Ui, kind: BadgeKind) -> Response {
    let look = badge_look(&kind);
    let ((label, icon), width) = badge_galleys(ui.painter(), &kind, &look);
    let (rect, response) =
        ui.allocate_exact_size(vec2(width.round(), BADGE_HEIGHT), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter();
    match look.fill {
        BadgeFill::None => {}
        BadgeFill::Solid(fill) => {
            painter.rect_filled(rect, 0.0, fill);
        }
        BadgeFill::Hatch => {
            let hair = hair_width(painter.pixels_per_point());
            painter.rect(
                rect,
                0.0,
                t().hatch_base,
                Stroke::new(hair, t().rule),
                StrokeKind::Inside,
            );
            hatch_clipped(painter, rect.shrink(hair));
        }
    }
    let centred = |x: f32, size: Vec2| pos2(x, rect.center().y - size.y / 2.0);
    let mut x = rect.min.x + BADGE_PAD;
    if let Some(icon) = icon {
        let size = icon.size();
        let mut at = centred(x, size);
        at.y -= ICON_BASELINE * size.y;
        painter.galley(at, icon, look.text);
        x += size.x + BADGE_GAP;
    }
    if let Some(dot) = look.dot {
        let square =
            Rect::from_min_size(centred(x, Vec2::splat(BADGE_DOT)), Vec2::splat(BADGE_DOT));
        painter.rect_filled(square, 0.0, dot);
        x += BADGE_DOT + BADGE_GAP;
    }
    painter.galley(centred(x, label.size()), label, look.text);
    response
}

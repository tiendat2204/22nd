//! Tab group drag-and-drop overlay: the drop zone's tint or insertion mark and the dragged
//! tab's ghost. The group geometry and drop targeting are
//! `twenty2nd_core::models::group_geom`; the functions here take and give egui rects.

use eframe::egui::{self, pos2, vec2, Align2, Color32, Order, Painter, Pos2, Rect};
use twenty2nd_core::models::group_geom as model;
use twenty2nd_ui::fonts;
use twenty2nd_ui::paint::corner_marks;

use crate::egui_adapt::{ToCore, ToEgui};
use crate::settings::TabBarPosition;
use crate::theme::t;

#[cfg(test)]
pub use model::BAR_H;
#[cfg(test)]
pub use model::SIDE_TABS_W;
pub use model::{Drop, GroupGeom};

/// Padding either side of the ghost's label.
const GHOST_PAD: f32 = 8.0;

/// A group's bar and body in `rect` ([`model::bar_and_body`]).
pub fn bar_and_body(rect: Rect, position: TabBarPosition) -> (Rect, Rect) {
    let (bar, body) = model::bar_and_body(rect.to_core(), position);
    (bar.to_egui(), body.to_egui())
}

/// The drop target under `pos`, if any ([`model::drop_target`]).
pub fn drop_target(pos: Pos2, groups: &[GroupGeom]) -> Option<Drop> {
    model::drop_target(pos.to_core(), groups)
}

/// The area the overlay marks for `drop` ([`model::drop_zone`]).
pub fn drop_zone(drop: Drop, groups: &[GroupGeom]) -> Option<Rect> {
    model::drop_zone(drop, groups).map(ToEgui::to_egui)
}

/// Where a dragged tab lands: the theme's `fg` at 8 %.
pub fn drop_tint() -> Color32 {
    let [r, g, b, _] = t().fg.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, 0x14)
}

/// Paint the drop zone (a drop-zone tint with `+` marks at its corners, or the insertion
/// mark) and a ghost of the dragged tab at the pointer, above everything else.
pub fn paint_drop(ctx: &egui::Context, zone: Rect, mark: bool, pointer: Pos2, label: &str) {
    let painter = Painter::new(
        ctx.clone(),
        egui::LayerId::new(Order::Tooltip, egui::Id::unique("22nd-tab-drop")),
        ctx.content_rect(),
    );
    if mark {
        painter.rect_filled(zone, 0.0, t().fg);
    } else {
        painter.rect_filled(zone, 0.0, drop_tint());
        corner_marks(&painter, zone.shrink(6.0), t().fg);
    }
    ghost(&painter, pointer, label);
}

/// The dragged tab's label in a small surface plate right of the pointer.
fn ghost(painter: &Painter, pointer: Pos2, label: &str) {
    let g = painter.layout_no_wrap(label.to_owned(), fonts::body(), t().fg);
    let r = Rect::from_min_size(
        pointer + vec2(12.0, 8.0),
        g.size() + vec2(2.0 * GHOST_PAD, 10.0),
    );
    painter.rect_filled(r, 0.0, t().surface);
    painter.galley(
        Align2::LEFT_CENTER
            .anchor_size(pos2(r.min.x + GHOST_PAD, r.center().y), g.size())
            .min,
        g,
        t().fg,
    );
}

//! Usage-quota glue for egui: the quota logic (and the Accounts page's quota cell) lives in
//! `twenty2nd_core::accounts::quota`; this file paints the usage bars ([`draw_bar`]) the status
//! line and popover draw, and converts the level colour. Nothing in this file reads credentials.

use eframe::egui::{self, Color32, Painter, Rect};
use twenty2nd_ui::color::c32;
use twenty2nd_ui::theme::t;

pub use twenty2nd_core::accounts::quota::*;

/// Bar and percent colour by how full the window is (see the core `level_color`).
pub fn level_color(pct: u8) -> Color32 {
    c32(twenty2nd_core::accounts::quota::level_color(pct))
}

/// Tallest quota bar drawn (status line and popover).
#[cfg(test)]
pub const BAR_MAX_H: f32 = 6.0;

/// A bar: `surface` track, `level_color` fill, radius [`BAR_RADIUS`]. `None` is an empty track.
pub fn draw_bar(painter: &Painter, rect: Rect, pct: Option<u8>) {
    painter.rect_filled(rect, BAR_RADIUS, t().surface);
    if let Some(pct) = pct {
        let w = rect.width() * f32::from(pct.min(100)) / 100.0;
        if w > 0.0 {
            // At least a rounded dot wide, so a low percent still shows.
            let w = w.max(rect.height());
            let fill = Rect::from_min_size(rect.min, egui::vec2(w, rect.height()));
            painter.rect_filled(fill, BAR_RADIUS, level_color(pct));
        }
    }
}

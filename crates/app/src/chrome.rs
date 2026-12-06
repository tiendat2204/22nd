//! The terminal-native window frame (`ui-2-terminal-native`, `context-a`): a title cell over the
//! sidebar (native traffic lights, Doto `22nd`, version), the tab bar beside it, the sidebar,
//! the main column and the status line across the bottom. The layout is
//! `twenty2nd_core::models::frame`; this file draws the chrome in egui rects.

use eframe::egui::{self, pos2, Align2, CornerRadius, CursorIcon, Painter, Rect, Sense};
use twenty2nd_core::models::frame::{self as model, TITLE_GAP};
use twenty2nd_os::Platform;
use twenty2nd_ui::fonts::{self, tracked};
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::{hline, plus_mark, vline};
use twenty2nd_ui::tokens::{FONT_CAP_SIZE, FONT_CAP_TRACKING, LAYOUT_SIDE_PAD};

use crate::egui_adapt::{ToCore, ToEgui};
use crate::theme::t;

/// Where the frame stays opaque under Glass (the pane region and the status line); `None` in
/// Classic. Set by the view each frame.
fn glass_opaque_id() -> egui::Id {
    egui::Id::unique("22nd-glass-opaque")
}

/// Record this frame's Glass state for [`chrome_bg`]: `opaque` lists the regions that stay
/// opaque (Glass), `None` is Classic.
pub fn set_glass_opaque(ctx: &egui::Context, opaque: Option<[Rect; 2]>) {
    ctx.data_mut(|d| d.insert_temp(glass_opaque_id(), opaque));
}

/// The fill behind chrome drawn at `rect` (the sidebar, the title cell, a tab bar, a title
/// strip): the theme's `bg`, except under Glass outside the opaque regions, where it draws
/// nothing and the window-wide translucent tint shows instead. A tab bar inside the pane
/// region stays `bg` either way.
pub fn chrome_bg(ctx: &egui::Context, rect: Rect) -> egui::Color32 {
    let opaque = ctx
        .data(|d| d.get_temp::<Option<[Rect; 2]>>(glass_opaque_id()))
        .flatten();
    match opaque {
        Some(regions) if !regions.iter().any(|r| r.expand(0.5).contains_rect(rect)) => {
            egui::Color32::TRANSPARENT
        }
        _ => t().bg,
    }
}

pub use model::{
    title_strip_height, toggle_tooltip, TOGGLE_LEADING, TOGGLE_RADIUS, TRAFFIC_LIGHTS_WIDTH,
};
#[cfg(test)]
pub use model::{traffic_lights_width, HIDDEN_TITLE_WIDTH, TOGGLE_SIZE};

/// The frame's regions in egui rects ([`model::FrameLayout`]).
pub type FrameLayout = model::FrameLayout<Rect>;

/// Split `window` into the frame ([`model::frame_layout`]).
#[cfg(test)]
pub fn frame_layout(window: Rect, p: Platform, sidebar_hidden: bool) -> FrameLayout {
    model::frame_layout(window.to_core(), p, sidebar_hidden).map(ToEgui::to_egui)
}

/// [`frame_layout`] with a title strip `strip_h` tall ([`model::frame_layout_with`]).
pub fn frame_layout_with(
    window: Rect,
    p: Platform,
    sidebar_hidden: bool,
    strip_h: f32,
) -> FrameLayout {
    model::frame_layout_with(window.to_core(), p, sidebar_hidden, strip_h).map(ToEgui::to_egui)
}

/// Left edge of the Doto `22nd` in the title cell ([`model::title_x`]).
fn title_x(rect: Rect) -> f32 {
    model::title_x(rect.to_core())
}

/// The toggle's plate inside `slot` ([`model::toggle_rect`]).
pub fn toggle_rect(slot: Rect) -> Rect {
    model::toggle_rect(slot.to_core()).to_egui()
}

/// The Windows toggle's slot at the left end of `bar` ([`model::bar_toggle_slot`]).
pub fn bar_toggle_slot(bar: Rect) -> Rect {
    model::bar_toggle_slot(bar.to_core()).to_egui()
}

/// Where the toggle sits on `platform` ([`model::toggle_slot`]).
#[cfg(test)]
pub fn toggle_slot(layout: &FrameLayout, p: Platform) -> Rect {
    model::toggle_slot(&layout.map(ToCore::to_core), p).to_egui()
}

/// An icon-only chrome button at `rect` (a `TOGGLE_SIZE` square): the `icon` in `faint`, a
/// `surface` plate (radius `TOGGLE_RADIUS`) while hovered, `tip` on hover. Painted with
/// `painter` (whose clip decides what shows).
pub fn icon_button(
    ui: &mut egui::Ui,
    painter: &Painter,
    rect: Rect,
    id: egui::Id,
    icon: Icon,
    tip: &str,
) -> egui::Response {
    // Click and drag: a press that moves on the button stays the button's, never falling
    // through to a window drag area under it (the Mac title cell's toggle).
    let resp = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip);
    if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(TOGGLE_RADIUS), t().surface);
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon.char().to_string(),
        fonts::icon(ICON_GLYPH),
        t().faint,
    );
    resp
}

/// The chrome buttons' Lucide glyph size.
const ICON_GLYPH: f32 = 15.0;

/// The sidebar toggle: an [`icon_button`] with the panel icon. `rect` is the plate. Returns
/// true when clicked.
pub fn sidebar_toggle(ui: &mut egui::Ui, rect: Rect, p: Platform, sidebar_hidden: bool) -> bool {
    let painter = ui.painter_at(rect);
    let id = ui.scope_id().with("22nd-sidebar-toggle");
    let tip = toggle_tooltip(p, sidebar_hidden);
    icon_button(ui, &painter, rect, id, Icon::PanelLeft, &tip).clicked()
}

/// The title cell: empty at the left for the native traffic lights, then Doto `22nd`, the
/// version on the right in dim caps, rules right and bottom. The empty part drags the window;
/// the sidebar toggle after the traffic lights does not. Returns true when the toggle was
/// clicked.
pub fn title_cell(ui: &mut egui::Ui, rect: Rect, sidebar_hidden: bool) -> bool {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, chrome_bg(ui.ctx(), rect));
    let title = painter.layout_no_wrap("22nd".to_owned(), fonts::title(), t().fg);
    let y = rect.center().y - title.size().y / 2.0;
    let title_end = title_x(rect) + title.size().x;
    // The narrow cell of a hidden sidebar has no room for the words: rules and drag only.
    let words = title_end <= rect.max.x - LAYOUT_SIDE_PAD;
    if words {
        painter.galley(pos2(title_x(rect), y), title, t().fg);
    }
    let version = painter.layout_job(tracked(
        &format!("V{}", env!("CARGO_PKG_VERSION")),
        egui::FontId::monospace(FONT_CAP_SIZE),
        t().dim,
        FONT_CAP_TRACKING,
    ));
    let at = Align2::RIGHT_CENTER.anchor_size(
        pos2(rect.max.x - LAYOUT_SIDE_PAD, rect.center().y),
        version.size(),
    );
    if words && at.min.x >= title_end + TITLE_GAP {
        painter.galley(at.min, version, t().dim);
    }
    vline(&painter, rect.max.x - 0.5, rect.y_range(), t().rule);
    hline(&painter, rect.max.y - 0.5, rect.x_range(), t().rule);
    drag_area(ui, rect, egui::Id::unique("22nd-title-drag"));
    // After the drag area, so it wins the pointer where they overlap.
    let slot = Rect::from_min_max(
        pos2(rect.min.x + TRAFFIC_LIGHTS_WIDTH, rect.min.y),
        rect.max,
    );
    sidebar_toggle(ui, toggle_rect(slot), Platform::Mac, sidebar_hidden)
}

/// Pressing the primary button in `rect` (and not on a widget above it) drags the window.
pub fn drag_area(ui: &egui::Ui, rect: Rect, id: egui::Id) {
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    if resp.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if resp.double_clicked() {
        let zoomed = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Maximized(!zoomed));
    }
}

/// The spec sheet's two faint `+` marks where the sidebar's right rule meets the title row
/// and the status line.
pub fn sidebar_marks(painter: &Painter, layout: &FrameLayout) {
    let x = layout.sidebar.max.x - 0.5;
    plus_mark(painter, pos2(x, layout.sidebar.min.y - 0.5), t().faint);
    plus_mark(painter, pos2(x, layout.sidebar.max.y + 0.5), t().faint);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    fn window(w: f32, h: f32) -> Rect {
        Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h))
    }

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    fn run(ppp: f32, add: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::install_style(&ctx);
        let input = || egui::RawInput {
            screen_rect: Some(window(1440.0, 900.0)),
            viewports: std::iter::once((
                egui::ViewportId::ROOT,
                egui::ViewportInfo {
                    native_pixels_per_point: Some(ppp),
                    ..Default::default()
                },
            ))
            .collect(),
            ..Default::default()
        };
        let mut add = add;
        let mut out = ctx.run_ui(input(), &mut add);
        out.textures_delta.clear();
        let mut out = ctx.run_ui(input(), &mut add);
        out.textures_delta.clear();
        out
    }

    fn text_rects(out: &egui::FullOutput) -> Vec<(String, Rect)> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn title_cell_text_clears_traffic_lights() {
        let out = run(1.0, |ui| {
            title_cell(ui, r(0.0, 0.0, 300.0, 36.0), false);
        });
        let texts = text_rects(&out);
        let (_, title) = texts.iter().find(|(t, _)| t == "22nd").expect("22nd drawn");
        assert!(
            title.min.x > traffic_lights_width(Platform::CURRENT) + 14.0,
            "{title:?}"
        );
        assert!(title.max.x < 300.0);
    }

    #[test]
    fn narrow_title_cell_draws_no_words() {
        let out = run(1.0, |ui| {
            title_cell(ui, r(0.0, 0.0, HIDDEN_TITLE_WIDTH, 36.0), true);
        });
        // Only the toggle's icon glyph; no words.
        let icon = Icon::PanelLeft.char().to_string();
        let words: Vec<_> = text_rects(&out)
            .into_iter()
            .filter(|(t, _)| *t != icon)
            .collect();
        assert!(words.is_empty(), "{words:?}");
    }

    #[test]
    fn frame_passes_audit() {
        for ppp in [1.0, 1.5, 2.0] {
            let out = run(ppp, |ui| {
                let l = frame_layout(window(1440.0, 900.0), Platform::Mac, false);
                title_cell(ui, l.title_cell, false);
                sidebar_marks(ui.painter(), &l);
            });
            twenty2nd_ui::audit::assert_portfolio_shapes(&out.shapes);
        }
    }
}

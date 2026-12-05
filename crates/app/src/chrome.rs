//! The terminal-native window frame (`ui-2-terminal-native`, `context-a`): a title cell over the
//! sidebar (native traffic lights, Doto `22nd`, version), the tab bar beside it, the sidebar,
//! the main column and the status line across the bottom.

use eframe::egui::{self, pos2, vec2, Align2, CornerRadius, CursorIcon, Painter, Rect, Sense};
use twenty2nd_os::Platform;
use twenty2nd_ui::fonts::{self, tracked};
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::{hline, plus_mark, vline};
use twenty2nd_ui::tokens::{
    FONT_CAP_SIZE, FONT_CAP_TRACKING, LAYOUT_SIDEBAR_WIDTH, LAYOUT_SIDE_PAD, LAYOUT_STATUS_HEIGHT,
    LAYOUT_TITLE_HEIGHT,
};

use crate::settings::{TabBarPosition, Visibility};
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

/// Room the native traffic lights take at the left of the title row (macOS).
pub const TRAFFIC_LIGHTS_WIDTH: f32 = 62.0;

/// Room left free for the native window controls at the left of the title row: the traffic
/// lights on Mac; nothing on Windows (its caption buttons sit in the native title bar).
#[cfg(test)]
pub fn traffic_lights_width(p: Platform) -> f32 {
    match p {
        Platform::Mac => TRAFFIC_LIGHTS_WIDTH,
        Platform::Windows => 0.0,
    }
}
/// Width of the Mac title cell while the sidebar is hidden: the traffic lights and the
/// sidebar toggle.
pub const HIDDEN_TITLE_WIDTH: f32 = TRAFFIC_LIGHTS_WIDTH + 36.0;

/// The sidebar toggle's side (a square plate) and its hover plate's corner radius.
pub const TOGGLE_SIZE: f32 = 28.0;
pub const TOGGLE_RADIUS: u8 = 6;
/// Width a Windows tab bar reserves at its left for the toggle (`TabBarOptions::leading`).
pub const TOGGLE_LEADING: f32 = TOGGLE_SIZE + 12.0;

/// Gap between the traffic lights and the Doto `22nd` (context-a `.title .doto` margin).
const TITLE_GAP: f32 = 8.0;

/// The frame's regions, in window points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameLayout {
    pub title_cell: Rect,
    pub tabbar: Rect,
    pub sidebar: Rect,
    pub main: Rect,
    pub status: Rect,
}

/// Split `window` into the frame: a `LAYOUT_TITLE_HEIGHT` row (title cell over the sidebar,
/// tab bar beside it), the `LAYOUT_SIDEBAR_WIDTH` sidebar, the main column and the
/// `LAYOUT_STATUS_HEIGHT` status line. Never yields a negative rect.
///
/// On Windows the native title bar already sits above the window, so
/// the app draws no title cell: it is empty, and the sidebar runs from the top of the window.
/// The tab bar keeps its row beside the sidebar.
///
/// `sidebar_hidden`: the sidebar gets width 0 and the main column runs from the left edge. On
/// Mac the title cell keeps `HIDDEN_TITLE_WIDTH` for the traffic lights and the sidebar
/// toggle; on Windows the tab bar takes the whole row.
pub fn frame_layout(window: Rect, p: Platform, sidebar_hidden: bool) -> FrameLayout {
    frame_layout_with(window, p, sidebar_hidden, LAYOUT_TITLE_HEIGHT)
}

/// [`frame_layout`] with a title strip `strip_h` tall over the main column (see
/// [`title_strip_height`]): `tabbar` is that strip and `main` starts under it. The Mac title
/// cell over the sidebar keeps `LAYOUT_TITLE_HEIGHT` for the traffic lights.
pub fn frame_layout_with(
    window: Rect,
    p: Platform,
    sidebar_hidden: bool,
    strip_h: f32,
) -> FrameLayout {
    let side_w = if sidebar_hidden {
        0.0
    } else {
        LAYOUT_SIDEBAR_WIDTH.min(window.width()).max(0.0)
    };
    let title_h = LAYOUT_TITLE_HEIGHT.min(window.height());
    let strip_h = strip_h.clamp(0.0, window.height().max(0.0));
    let status_top = (window.max.y - LAYOUT_STATUS_HEIGHT).max(window.min.y + title_h.max(strip_h));
    let split_x = window.min.x + side_w;
    let cell_top = window.min.y + title_h;
    let top = window.min.y + strip_h;
    // Where the title cell ends and the tab bar starts.
    let cell_x = match p {
        Platform::Mac if sidebar_hidden => {
            window.min.x + HIDDEN_TITLE_WIDTH.min(window.width()).max(0.0)
        }
        _ => split_x,
    };
    let (title_cell, side_top) = match p {
        Platform::Mac => (
            Rect::from_min_max(window.min, pos2(cell_x, cell_top)),
            cell_top,
        ),
        Platform::Windows => (
            Rect::from_min_max(window.min, pos2(cell_x, window.min.y)),
            window.min.y,
        ),
    };
    FrameLayout {
        title_cell,
        tabbar: Rect::from_min_max(pos2(cell_x, window.min.y), pos2(window.max.x, top)),
        sidebar: Rect::from_min_max(pos2(window.min.x, side_top), pos2(split_x, status_top)),
        main: Rect::from_min_max(pos2(split_x, top), pos2(window.max.x, status_top)),
        status: Rect::from_min_max(pos2(window.min.x, status_top), window.max),
    }
}

/// Height of the title strip over the main column: the tab bar's row while it sits Above
/// (Always / On hover); a 36 px strip (sidebar toggle, eye and ⌘, drag area) while the tabs
/// sit Left / Right / Below; a 12 px drag strip while the bars are Hidden, except on Mac with
/// the sidebar hidden, where the traffic lights and the toggle keep 36 px.
pub fn title_strip_height(
    _position: TabBarPosition,
    behaviour: Visibility,
    p: Platform,
    sidebar_hidden: bool,
) -> f32 {
    match behaviour {
        Visibility::Hidden if !(p == Platform::Mac && sidebar_hidden) => HIDDEN_STRIP_H,
        // Above: the bar is the title row; elsewhere the strip keeps the bar's height.
        _ => LAYOUT_TITLE_HEIGHT,
    }
}

/// The title strip's height while the tab bars are hidden: a window drag strip.
pub const HIDDEN_STRIP_H: f32 = 12.0;

/// Left edge of the Doto `22nd` in the title cell.
pub fn title_x(rect: Rect) -> f32 {
    rect.min.x + HIDDEN_TITLE_WIDTH + TITLE_GAP
}

/// The toggle's plate inside `slot` (its left `TOGGLE_LEADING`-ish area): `TOGGLE_SIZE`
/// square, vertically centred, 4 points from the slot's left edge.
pub fn toggle_rect(slot: Rect) -> Rect {
    Rect::from_min_size(
        pos2(slot.min.x + 4.0, slot.center().y - TOGGLE_SIZE / 2.0),
        vec2(TOGGLE_SIZE, TOGGLE_SIZE),
    )
}

/// The Windows toggle's slot at the left end of `bar` (the title row's first tab bar, or the
/// CHANGES header over it): `TOGGLE_LEADING` wide, as tall as the bar.
pub fn bar_toggle_slot(bar: Rect) -> Rect {
    Rect::from_min_size(bar.min, vec2(TOGGLE_LEADING.min(bar.width()), bar.height()))
}

/// Where the toggle sits on `platform`: after the traffic lights in the Mac title cell, at the
/// left end of the tab bar on Windows.
#[cfg(test)]
pub fn toggle_slot(layout: &FrameLayout, p: Platform) -> Rect {
    match p {
        Platform::Mac => {
            let c = layout.title_cell;
            Rect::from_min_max(pos2(c.min.x + TRAFFIC_LIGHTS_WIDTH, c.min.y), c.max)
        }
        Platform::Windows => bar_toggle_slot(layout.tabbar),
    }
}

/// The toggle's hover tooltip.
pub fn toggle_tooltip(p: Platform, sidebar_hidden: bool) -> String {
    let verb = if sidebar_hidden { "Show" } else { "Hide" };
    format!(
        "{verb} sidebar {}",
        crate::shortcuts::hint(p, crate::shortcuts::Command::ToggleSidebar)
    )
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

    #[test]
    fn frame_layout_mockup() {
        let l = frame_layout(window(1440.0, 900.0), Platform::Mac, false);
        assert_eq!(l.title_cell, r(0.0, 0.0, 300.0, 36.0));
        assert_eq!(l.tabbar, r(300.0, 0.0, 1440.0, 36.0));
        assert_eq!(l.sidebar, r(0.0, 36.0, 300.0, 876.0));
        assert_eq!(l.main, r(300.0, 36.0, 1440.0, 876.0));
        assert_eq!(l.status, r(0.0, 876.0, 1440.0, 900.0));
    }

    #[test]
    fn frame_layout_windows_has_no_title_cell() {
        let l = frame_layout(window(1440.0, 900.0), Platform::Windows, false);
        assert_eq!(l.title_cell.height(), 0.0);
        assert_eq!(l.sidebar, r(0.0, 0.0, 300.0, 876.0));
        assert_eq!(l.tabbar, r(300.0, 0.0, 1440.0, 36.0));
        assert_eq!(l.main, r(300.0, 36.0, 1440.0, 876.0));
        assert_eq!(l.status, r(0.0, 876.0, 1440.0, 900.0));
        let tiny = frame_layout(window(100.0, 20.0), Platform::Windows, false);
        for rect in [
            tiny.title_cell,
            tiny.tabbar,
            tiny.sidebar,
            tiny.main,
            tiny.status,
        ] {
            assert!(rect.width() >= 0.0 && rect.height() >= 0.0, "{rect:?}");
        }
    }

    #[test]
    fn sidebar_hidden_frame_has_no_sidebar() {
        let mac = frame_layout(window(1440.0, 900.0), Platform::Mac, true);
        let cell = TRAFFIC_LIGHTS_WIDTH + 36.0;
        assert_eq!(mac.sidebar.width(), 0.0);
        assert_eq!(mac.title_cell, r(0.0, 0.0, cell, 36.0));
        assert_eq!(mac.tabbar, r(cell, 0.0, 1440.0, 36.0));
        assert_eq!(mac.main, r(0.0, 36.0, 1440.0, 876.0));
        assert_eq!(mac.status, r(0.0, 876.0, 1440.0, 900.0));
        let win = frame_layout(window(1440.0, 900.0), Platform::Windows, true);
        assert_eq!(win.sidebar.width(), 0.0);
        assert_eq!(win.title_cell.width(), 0.0);
        assert_eq!(win.title_cell.height(), 0.0);
        assert_eq!(win.tabbar, r(0.0, 0.0, 1440.0, 36.0));
        assert_eq!(win.main, r(0.0, 36.0, 1440.0, 876.0));
        assert_eq!(win.status, r(0.0, 876.0, 1440.0, 900.0));
        for p in [Platform::Mac, Platform::Windows] {
            let tiny = frame_layout(window(60.0, 20.0), p, true);
            for rect in [
                tiny.title_cell,
                tiny.tabbar,
                tiny.sidebar,
                tiny.main,
                tiny.status,
            ] {
                assert!(
                    rect.width() >= 0.0 && rect.height() >= 0.0,
                    "{p:?} {rect:?}"
                );
            }
        }
    }

    #[test]
    fn frame_layout_minimum() {
        let l = frame_layout(window(800.0, 500.0), Platform::Mac, false);
        assert_eq!(l.main.width(), 500.0);
        for rect in [l.title_cell, l.tabbar, l.sidebar, l.main, l.status] {
            assert!(rect.width() >= 0.0 && rect.height() >= 0.0, "{rect:?}");
        }
        // A window smaller than the frame still gives no negative rect.
        let tiny = frame_layout(window(100.0, 20.0), Platform::Mac, false);
        for rect in [
            tiny.title_cell,
            tiny.tabbar,
            tiny.sidebar,
            tiny.main,
            tiny.status,
        ] {
            assert!(rect.width() >= 0.0 && rect.height() >= 0.0, "{rect:?}");
        }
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
    fn traffic_lights_zero_on_windows() {
        assert_eq!(traffic_lights_width(Platform::Mac), TRAFFIC_LIGHTS_WIDTH);
        assert_eq!(traffic_lights_width(Platform::Windows), 0.0);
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

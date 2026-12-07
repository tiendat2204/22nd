//! The terminal-native window frame's layout (`ui-2-terminal-native`, `context-a`): a title
//! cell over the sidebar (native traffic lights and the sidebar toggle; egui also draws Doto
//! `22nd` and the version there, gpui does not since UX1), the tab bar beside
//! it, the sidebar, the main column and the status line across the bottom; plus the sidebar
//! toggle's slot. Geometry only: frontends draw the chrome.

use twenty2nd_design::tokens::{LAYOUT_SIDEBAR_WIDTH, LAYOUT_STATUS_HEIGHT, LAYOUT_TITLE_HEIGHT};

use crate::commands::{hint, Command, Platform};
use crate::geom::{pos2, vec2, Rect};
use crate::prefs::settings::Visibility;

/// Room the native traffic lights take at the left of the title row (macOS).
pub const TRAFFIC_LIGHTS_WIDTH: f32 = 62.0;

/// Room left free for the native window controls at the left of the title row: the traffic
/// lights on Mac; nothing on Windows (its caption buttons sit in the native title bar).
pub fn traffic_lights_width(p: Platform) -> f32 {
    match p {
        Platform::Mac => TRAFFIC_LIGHTS_WIDTH,
        Platform::Windows => 0.0,
    }
}

/// Width of the Mac title cell while the sidebar is hidden: the traffic lights and the
/// sidebar toggle.
pub const HIDDEN_TITLE_WIDTH: f32 = hidden_title_width(TRAFFIC_LIGHTS_WIDTH);

/// The hidden-sidebar title cell for a traffic-lights room of `lights`.
pub const fn hidden_title_width(lights: f32) -> f32 {
    lights + 36.0
}

/// A traffic light's side (macOS standard window buttons).
pub const TRAFFIC_LIGHT_SIZE: f32 = 14.0;
/// Where a frontend that places the traffic lights itself puts the close button (gpui's
/// `traffic_light_position`): 14 pt in, and vertically centred on the title row, so the
/// lights share their centre with the sidebar toggle (UX1, as Rex).
pub const PLACED_LIGHTS_ORIGIN: (f32, f32) =
    (14.0, (LAYOUT_TITLE_HEIGHT - TRAFFIC_LIGHT_SIZE) / 2.0);
/// The room such placed lights take: on macOS 26 three 14 pt buttons about 23.5 pt apart end
/// near x 75, and the toggle's glyph keeps about 12 pt clear of them (UX1).
pub const PLACED_LIGHTS_ROOM: f32 = 76.0;
/// The three placed lights' span on macOS 26 (three 14 pt buttons, ~9.5 pt apart).
pub const PLACED_LIGHTS_SPAN: f32 = 61.0;

/// The area the placed traffic lights cover, in window points.
pub fn placed_lights_rect() -> Rect {
    let (x, y) = PLACED_LIGHTS_ORIGIN;
    Rect::from_min_size(pos2(x, y), vec2(PLACED_LIGHTS_SPAN, TRAFFIC_LIGHT_SIZE))
}

/// The sidebar toggle's side (a square plate) and its hover plate's corner radius.
pub const TOGGLE_SIZE: f32 = 28.0;
pub const TOGGLE_RADIUS: u8 = 6;
/// Width a Windows tab bar reserves at its left for the toggle (the bar's leading slot).
pub const TOGGLE_LEADING: f32 = TOGGLE_SIZE + 12.0;

/// Gap between the traffic lights and the Doto `22nd` (context-a `.title .doto` margin).
pub const TITLE_GAP: f32 = 8.0;

/// The frame's regions, in window points: core [`Rect`]s or (through [`FrameLayout::map`])
/// the frontend's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameLayout<R = Rect> {
    pub title_cell: R,
    pub tabbar: R,
    pub sidebar: R,
    pub main: R,
    pub status: R,
}

impl<R> FrameLayout<R> {
    /// Every region through `f`.
    pub fn map<S>(self, f: impl Fn(R) -> S) -> FrameLayout<S> {
        FrameLayout {
            title_cell: f(self.title_cell),
            tabbar: f(self.tabbar),
            sidebar: f(self.sidebar),
            main: f(self.main),
            status: f(self.status),
        }
    }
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
    frame_layout_room(window, p, sidebar_hidden, strip_h, TRAFFIC_LIGHTS_WIDTH)
}

/// [`frame_layout_with`] with `lights` of room for the traffic lights (the hidden-sidebar
/// Mac title cell is [`hidden_title_width`] of it): [`TRAFFIC_LIGHTS_WIDTH`] for AppKit's own
/// placement, [`PLACED_LIGHTS_ROOM`] where the frontend places them.
pub fn frame_layout_room(
    window: Rect,
    p: Platform,
    sidebar_hidden: bool,
    strip_h: f32,
    lights: f32,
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
            window.min.x + hidden_title_width(lights).min(window.width()).max(0.0)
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
/// sit Left / Right / Below; a 12 px drag strip while the bars are Hidden, except with the
/// sidebar hidden, where the strip keeps 36 px for the toggle (and on the Mac the traffic
/// lights): the only mouse path back to the sidebar (ruling R7).
pub fn title_strip_height(behaviour: Visibility, sidebar_hidden: bool) -> f32 {
    match behaviour {
        Visibility::Hidden if !sidebar_hidden => HIDDEN_STRIP_H,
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
pub fn toggle_slot(layout: &FrameLayout, p: Platform) -> Rect {
    toggle_slot_room(layout, p, TRAFFIC_LIGHTS_WIDTH)
}

/// [`toggle_slot`] after `lights` of traffic-lights room (see [`frame_layout_room`]).
pub fn toggle_slot_room(layout: &FrameLayout, p: Platform, lights: f32) -> Rect {
    match p {
        Platform::Mac => {
            let c = layout.title_cell;
            Rect::from_min_max(pos2(c.min.x + lights, c.min.y), c.max)
        }
        Platform::Windows => bar_toggle_slot(layout.tabbar),
    }
}

/// The toggle's hover tooltip.
pub fn toggle_tooltip(p: Platform, sidebar_hidden: bool) -> String {
    let verb = if sidebar_hidden { "Show" } else { "Hide" };
    format!("{verb} sidebar {}", hint(p, Command::ToggleSidebar))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Pos2;

    fn window(w: f32, h: f32) -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(w, h))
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
    fn placed_lights_share_the_toggles_centre_and_clear_it() {
        let (x, y) = PLACED_LIGHTS_ORIGIN;
        let window = window(1440.0, 900.0);
        for hidden in [false, true] {
            let l = frame_layout_room(window, Platform::Mac, hidden, 36.0, PLACED_LIGHTS_ROOM);
            let toggle = toggle_rect(toggle_slot_room(&l, Platform::Mac, PLACED_LIGHTS_ROOM));
            assert_eq!(y + TRAFFIC_LIGHT_SIZE / 2.0, toggle.center().y, "{hidden}");
            // The toggle's plate never meets the lights (macOS 26 spacing).
            let lights = placed_lights_rect();
            assert_eq!(lights.min.x, x);
            assert!(toggle.min.x >= lights.max.x + 4.0, "{toggle:?}");
            assert!(!toggle.intersects(lights), "{toggle:?}");
            assert!(l.title_cell.contains_rect(toggle), "{hidden}: {toggle:?}");
        }
        // AppKit's own placement keeps egui's room.
        assert_eq!(
            frame_layout_with(window, Platform::Mac, true, 36.0)
                .title_cell
                .width(),
            HIDDEN_TITLE_WIDTH
        );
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

    #[test]
    fn traffic_lights_zero_on_windows() {
        assert_eq!(traffic_lights_width(Platform::Mac), TRAFFIC_LIGHTS_WIDTH);
        assert_eq!(traffic_lights_width(Platform::Windows), 0.0);
    }
}

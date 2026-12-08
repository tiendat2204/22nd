//! The Terminal page: font, contrast and cursor (egui's `settings_window/terminal.rs`), and the
//! gpui-only Selection section (Copy on selection) and Links section (G3: Links that open
//! apps, Rex's Settings > Terminal > Links).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
};
use twenty2nd_core::prefs::settings::{CursorStyle, LinksOpenApps};
use twenty2nd_core::settings_nav::{
    font_hint, font_size_options, COPY_ON_SELECTION, LINKS_OPEN_APPS,
};
use twenty2nd_design::theme::t;

use super::{dropdown, owned, set, PageCx};
use crate::color::hsla;
use crate::kit::radius::RADIUS_SM;
use crate::settings_window::rows::{block, card, dropdown_row, info_row, section, toggle_row};
use crate::settings_window::SettingsView;

/// The preview's cursor thickness (the terminal's own is 2 pt).
pub const CURSOR_THICKNESS: f32 = 2.0;
const PREVIEW_H: f32 = 44.0;
/// The preview text's size and its cell (Plex Mono advance at 14 pt ≈ 0.6 em).
const PREVIEW_SIZE: f32 = 14.0;

/// A static line `~/22nd $ ` with the chosen cursor shape on the terminal background.
fn preview(style: CursorStyle) -> gpui::AnyElement {
    let theme = t();
    let cell_w = PREVIEW_SIZE * 0.6;
    let cell_h = PREVIEW_SIZE * 1.2;
    let (w, h) = match style {
        CursorStyle::Block => (cell_w, cell_h),
        CursorStyle::Bar => (CURSOR_THICKNESS, cell_h),
        CursorStyle::Underline => (cell_w, CURSOR_THICKNESS),
    };
    div()
        .h(px(PREVIEW_H))
        .rounded(px(RADIUS_SM))
        .bg(hsla(theme.term_bg))
        .px(px(14.))
        .flex()
        .items_center()
        .text_size(px(PREVIEW_SIZE))
        .text_color(hsla(theme.term_fg))
        .child("~/22nd $ ")
        .child(
            div()
                .h(px(cell_h))
                .w(px(cell_w))
                .flex()
                .when(style == CursorStyle::Underline, |d| d.items_end())
                .child(
                    div()
                        .debug_selector(|| "cursor-preview-cursor".into())
                        .w(px(w))
                        .h(px(h))
                        .bg(hsla(theme.term_fg)),
                ),
        )
        .into_any_element()
}

pub fn show(p: &mut PageCx, cx: &mut Context<SettingsView>) {
    let s = p.settings.clone();
    let store = p.store.clone();
    let platform = p.platform;
    let dropdowns = &mut *p.dropdowns;
    section(p.rows, "Text");
    card(p.rows, |rows, c| {
        c.push(dropdown_row(
            rows,
            "Font size",
            Some(font_hint(platform)),
            || {
                dropdown(
                    dropdowns,
                    &store,
                    "Font size",
                    font_size_options(s.font_size),
                    &s.font_size,
                    |st, v| st.font_size = v,
                    cx,
                )
            },
        ));
        c.push(toggle_row(
            rows,
            "Improve text contrast",
            Some("Lifts text that is hard to read on its background"),
            s.improve_contrast,
            set(&store, |st, v| st.improve_contrast = v),
        ));
        c.push(info_row(rows, "Font", None, "IBM Plex Mono", None));
    });
    section(p.rows, "Cursor");
    card(p.rows, |rows, c| {
        c.push(block(rows, "Cursor preview", || preview(s.cursor_style)));
        c.push(dropdown_row(rows, "Cursor style", None, || {
            dropdown(
                dropdowns,
                &store,
                "Cursor style",
                owned(&[
                    (CursorStyle::Block, "Block"),
                    (CursorStyle::Bar, "Bar"),
                    (CursorStyle::Underline, "Underline"),
                ]),
                &s.cursor_style,
                |st, v| st.cursor_style = v,
                cx,
            )
        }));
        c.push(toggle_row(
            rows,
            "Blink",
            None,
            s.cursor_blink,
            set(&store, |st, v| st.cursor_blink = v),
        ));
    });
    section(p.rows, "Selection");
    card(p.rows, |rows, c| {
        c.push(toggle_row(
            rows,
            COPY_ON_SELECTION,
            Some("Selecting text with the mouse copies it"),
            s.copy_on_select,
            set(&store, |st, v| st.copy_on_select = v),
        ));
    });
    section(p.rows, "Links");
    card(p.rows, |rows, c| {
        c.push(dropdown_row(
            rows,
            LINKS_OPEN_APPS,
            Some("⌘-click on a file:// or mailto: link; web links always open"),
            || {
                dropdown(
                    dropdowns,
                    &store,
                    LINKS_OPEN_APPS,
                    owned(&[
                        (LinksOpenApps::Ask, "Ask"),
                        (LinksOpenApps::Always, "Always"),
                        (LinksOpenApps::Never, "Never"),
                    ]),
                    &s.links_open_apps,
                    |st, v| st.links_open_apps = v,
                    cx,
                )
            },
        ));
    });
}

//! The window's chrome: the left column (search field, "No results", the daemon row, the page
//! list with plates and group gaps) and the header over the page (back / forward pill, title),
//! then the page body (egui's `NavView`).
//!
//! Debug selectors: `settings-search`, `settings-back`, `settings-forward`, `nav-{slug}` per
//! page, `settings-daemon`, `settings-no-results-column`, `settings-no-results-page`.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Context, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;

use super::pages::{self, PageCx};
use super::rows::{normalize, slug, Rows};
use super::{platform, DaemonRow, Page, SettingsView, NO_RESULTS};
use crate::color::hsla;
use crate::kit::icon;

/// The left column's width.
pub const LEFT_W: f32 = 220.0;
/// Room above the search field for the traffic lights.
pub const TRAFFIC_LIGHTS: f32 = 28.0;
pub const LEFT_PAD_X: f32 = 10.0;
pub const LEFT_PAD_TOP: f32 = 12.0;
pub const SEARCH_H: f32 = 30.0;
pub const NAV_ROW_H: f32 = 30.0;
pub const PLATE: f32 = 22.0;
/// Space between page rows, and at a group break.
pub const NAV_GAP: f32 = 2.0;
pub const GROUP_GAP: f32 = 10.0;
/// The header strip over the page: pill and title.
pub const HEAD_H: f32 = 52.0;
/// The page content's side padding.
pub const CONTENT_PAD: f32 = 18.0;

/// A page's plate: its fill, its rule when it needs one, and the icon. The plates keep the
/// mockup's colours: each identifies its page (decision 11 allows colour that carries
/// meaning; the Themes and Interface plates share the accent).
pub fn plate(page: Page, th: &Theme) -> (Rgba, Option<Rgba>, Icon) {
    match page {
        Page::Accounts => (th.claude, None, Icon::UserRound),
        Page::General => (th.faint, None, Icon::Settings),
        Page::Interface => (th.accent, None, Icon::PanelLeft),
        Page::Themes => (th.accent, None, Icon::Eye),
        Page::Terminal => (th.term_bg, Some(th.rule), Icon::Terminal),
        Page::Shortcuts => (th.dim, None, Icon::Command),
        Page::Notifications => (th.error, None, Icon::BellDot),
    }
}

impl SettingsView {
    pub(super) fn left_column(
        &mut self,
        th: &Theme,
        daemon: DaemonRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let nav = self.nav.borrow();
        let q = normalize(nav.query());
        let current = nav.page();
        let hits = nav.hits();
        drop(nav);
        let no_hits = !q.is_empty() && !hits.iter().any(|(_, h)| *h);
        self.drawn.no_results_column = no_hits;
        let search_focus = self.search.read(cx).focus_handle();
        let mut col = div()
            .w(px(LEFT_W))
            .flex_none()
            .h_full()
            .bg(hsla(th.window))
            .border_r_1()
            .border_color(hsla(th.rule2))
            .flex()
            .flex_col()
            .px(px(LEFT_PAD_X))
            .pt(px(LEFT_PAD_TOP + TRAFFIC_LIGHTS))
            .child(
                // A click anywhere in the field focuses the text.
                div()
                    .id("settings-search")
                    .debug_selector(|| "settings-search".into())
                    .h(px(SEARCH_H))
                    .flex_none()
                    .rounded(px(8.))
                    .bg(hsla(th.surface))
                    .flex()
                    .items_center()
                    .pl(px(10.))
                    .pr(px(8.))
                    .gap(px(9.))
                    .on_click(move |_, window, cx| window.focus(&search_focus, cx))
                    .child(icon(Icon::Search, 13., hsla(th.faint)))
                    .child(self.search.clone()),
            );
        if no_hits {
            col = col.child(
                div()
                    .debug_selector(|| "settings-no-results-column".into())
                    .mt(px(10.))
                    .px(px(4.))
                    .text_size(px(12.))
                    .text_color(hsla(th.faint))
                    .child(NO_RESULTS),
            );
        }
        // The daemon row: an avatar in the state's colour (running / waiting carry meaning).
        let fill = daemon.color();
        col = col.child(
            div()
                .debug_selector(|| "settings-daemon".into())
                .mt(px(10.))
                .px(px(8.))
                .py(px(6.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(30.))
                        .flex_none()
                        .rounded_full()
                        .bg(hsla(fill))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(daemon.icon(), 14., hsla(th.ink_on(fill)))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(hsla(th.fg))
                                .child("Daemon"),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(hsla(fill))
                                .child(SharedString::from(daemon.text())),
                        ),
                ),
        );
        let mut list = div().mt(px(12.)).flex().flex_col().gap(px(NAV_GAP));
        for (page, hit) in hits {
            let selected = page == current;
            let (plate_fill, rule, glyph) = plate(page, th);
            let surface = hsla(th.surface);
            let id = format!("nav-{}", slug(page.title()));
            let selector = id.clone();
            let row = div()
                .id(ElementId::Name(id.into()))
                .debug_selector(move || selector)
                .h(px(NAV_ROW_H))
                .flex_none()
                .rounded(px(7.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .cursor_pointer()
                .when(selected, |d| d.bg(surface))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| this.go(page, window, cx)))
                .child(
                    div()
                        .size(px(PLATE))
                        .flex_none()
                        .rounded(px(6.))
                        .bg(hsla(plate_fill))
                        .when_some(rule, |d, r| d.border_1().border_color(hsla(r)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(glyph, 13., hsla(th.ink_on(plate_fill)))),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .text_color(hsla(if hit { th.fg } else { th.faint }))
                        .child(page.title()),
                );
            list = list.child(row);
            if page.group_break() {
                list = list.child(div().h(px(GROUP_GAP)).flex_none());
            }
        }
        col.child(list).into_any_element()
    }

    pub(super) fn right_side(&mut self, th: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (can_back, can_fwd, page, query) = {
            let nav = self.nav.borrow();
            (
                nav.can_back(),
                nav.can_forward(),
                nav.page(),
                nav.query().to_owned(),
            )
        };
        let half = |id: &'static str, glyph: &'static str, enabled: bool, left: bool| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .w(px(30.))
                .h_full()
                .flex()
                .items_center()
                .when(left, |d| d.justify_end().pr(px(9.)))
                .when(!left, |d| d.pl(px(9.)))
                .when(enabled, |d| d.cursor_pointer())
                .text_size(px(17.))
                .text_color(hsla(if enabled { th.dim } else { th.disabled_text }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(glyph)
        };
        let header = div()
            .h(px(HEAD_H))
            .flex_none()
            .flex()
            .items_center()
            .px(px(CONTENT_PAD))
            .gap(px(14.))
            .child(
                // The Lucide subset has no chevron-left: Plex Mono's angle quotes stand in.
                div()
                    .w(px(60.))
                    .h(px(26.))
                    .flex_none()
                    .rounded(px(16.))
                    .bg(hsla(th.surface))
                    .flex()
                    .child(
                        half("settings-back", "\u{2039}", can_back, true).when(can_back, |d| {
                            d.on_click(cx.listener(|this, _, w, cx| this.back(&super::Back, w, cx)))
                        }),
                    )
                    .child(half("settings-forward", "\u{203a}", can_fwd, false).when(
                        can_fwd,
                        |d| {
                            d.on_click(
                                cx.listener(|this, _, w, cx| this.forward(&super::Forward, w, cx)),
                            )
                        },
                    )),
            )
            .child(
                div()
                    .debug_selector(|| "settings-title".into())
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(hsla(th.fg))
                    .child(page.title()),
            );

        let settings = {
            let shared = self.store.read(cx).shared();
            let s = shared.lock().unwrap_or_else(|e| e.into_inner()).clone();
            s
        };
        let mut rows = Rows::new(&query);
        let data_root = self.data_root.clone();
        let store = self.store.clone();
        {
            let mut p = PageCx {
                settings,
                store,
                rows: &mut rows,
                dropdowns: &mut self.dropdowns,
                platform: platform(),
                data_root: &data_root,
            };
            pages::show(page, &mut p, cx);
        }
        // Its hits were labels it does not draw in this state: say so rather than leave the
        // page blank.
        let no_drawn = !rows.query.is_empty() && rows.hits == 0;
        self.drawn.recorded = rows.recorded.clone();
        self.drawn.hits = rows.hits;
        self.drawn.no_results_page = no_drawn;
        let body = div()
            .id("settings-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(CONTENT_PAD))
            .pt(px(2.))
            .pb(px(CONTENT_PAD))
            .flex()
            .flex_col()
            .children(rows.into_elements())
            .when(no_drawn, |d| {
                d.child(
                    div()
                        .debug_selector(|| "settings-no-results-page".into())
                        .text_size(px(13.))
                        .text_color(hsla(th.faint))
                        .child(NO_RESULTS),
                )
            });
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .into_any_element()
    }
}

//! The icon-only button (title bar, headers, tab bars), egui's `chrome::icon_button`: a
//! `TOGGLE_SIZE` (28 pt) square, radius `TOGGLE_RADIUS` (6), a 15 pt glyph in `faint` that never
//! changes colour, and a `surface` plate on hover. gpui adds a pressed state (the plate at 60 %
//! alpha) and, for [`icon_button_toggled`], the plate kept while "on".

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyView, App, AppContext as _, Context, ElementId, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::t;

use crate::color::hsla;
use crate::fonts::MONO;
use crate::kit::icon::icon;
use crate::kit::radius::RADIUS_SM;

/// The button's square, in points.
pub const SIZE: f32 = 28.0;
/// Its corner radius.
pub const RADIUS: f32 = RADIUS_SM;
/// The glyph size (egui's `ICON_GLYPH`).
pub const GLYPH: f32 = 15.0;

/// An icon button. Mouse down stops propagation (so a title bar under it never starts a window
/// drag); `on_click` runs on a click.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: Icon,
    tooltip: Option<SharedString>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    icon_button_toggled(id, icon, tooltip, false, on_click)
}

/// [`icon_button`] that shows an "on" state (its panel is open): the `surface` plate stays
/// without hover. The glyph stays `faint`.
pub fn icon_button_toggled(
    id: impl Into<ElementId>,
    glyph: Icon,
    tooltip: Option<SharedString>,
    on: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let theme = t();
    let surface = hsla(theme.surface);
    let mut pressed = surface;
    pressed.a *= 0.6;
    let ink = hsla(theme.faint);
    let mut button = div()
        .id(id)
        .flex_none()
        .size(px(SIZE))
        .rounded(px(RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| d.bg(surface))
        .hover(move |s| s.bg(surface))
        .active(move |s| s.bg(pressed))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx);
        })
        .child(icon(glyph, GLYPH, ink));
    if let Some(text) = tooltip {
        button = button.tooltip(move |_, cx| tip(text.clone(), cx));
    }
    button
}

/// A tooltip: one line of `fg` on `card`.
pub struct Tip(pub SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = t();
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(RADIUS_SM))
            .bg(hsla(theme.card))
            .border_1()
            .border_color(hsla(theme.rule))
            .font_family(MONO)
            .text_size(px(12.))
            .text_color(hsla(theme.fg))
            .child(self.0.clone())
    }
}

fn tip(text: SharedString, cx: &mut App) -> AnyView {
    cx.new(|_| Tip(text)).into()
}

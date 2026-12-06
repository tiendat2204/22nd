//! The icon-only button (title bar, headers, tab bars): a `dim` glyph on nothing, a `surface`
//! plate and an `fg` glyph on hover, a deeper plate while pressed, and an optional tooltip.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyView, App, AppContext as _, Context, ElementId, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::t;

use crate::color::hsla;
use crate::kit::icon::icon;

/// The button's square, in points.
pub const SIZE: f32 = 28.0;
/// Its corner radius.
pub const RADIUS: f32 = 6.0;
/// The glyph size (`plate.icon_only_glyph`).
pub const GLYPH: f32 = 14.0;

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

/// [`icon_button`] that shows an "on" state (its panel is open): the plate and the `fg` glyph
/// stay without hover.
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
    let ink = hsla(if on { theme.fg } else { theme.dim });
    let fg = hsla(theme.fg);
    let mut button = div()
        .id(id)
        .group("icon-button")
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
        .child(icon(glyph, GLYPH, ink).group_hover("icon-button", move |s| s.text_color(fg)));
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
            .rounded(px(6.))
            .bg(hsla(theme.card))
            .border_1()
            .border_color(hsla(theme.rule))
            .text_size(px(12.))
            .text_color(hsla(theme.fg))
            .child(self.0.clone())
    }
}

fn tip(text: SharedString, cx: &mut App) -> AnyView {
    cx.new(|_| Tip(text)).into()
}

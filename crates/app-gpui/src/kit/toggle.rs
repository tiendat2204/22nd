//! A switch (egui's `paint_toggle`): 34 × 20, `accent` when on and `surface` when off, with a
//! knob in the higher-contrast ink on that fill.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, App, ElementId, InteractiveElement as _, MouseButton, ParentElement as _, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_design::theme::t;

use crate::color::hsla;

/// The switch's size.
pub const WIDTH: f32 = 34.0;
pub const HEIGHT: f32 = 20.0;

/// A click calls `on_toggle` with the new value (`!on`).
pub fn toggle(
    id: impl Into<ElementId>,
    on: bool,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let theme = t();
    let fill = if on { theme.accent } else { theme.surface };
    let knob = HEIGHT - 4.0;
    div()
        .id(id)
        .flex_none()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .rounded_full()
        .bg(hsla(fill))
        .flex()
        .items_center()
        .px(px(2.))
        .when(on, |d| d.justify_end())
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| on_toggle(!on, window, cx))
        .child(
            div()
                .size(px(knob))
                .rounded_full()
                .bg(hsla(theme.ink_on(fill))),
        )
}

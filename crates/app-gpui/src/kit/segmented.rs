//! A segmented control (the mockup's `.seg`, egui's `segmented_row`): a `surface` track, the
//! selected segment on `card` in `fg` SemiBold, the others in `dim`.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, App, ElementId, FontWeight, InteractiveElement as _, MouseButton, ParentElement as _,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_design::theme::t;

use crate::color::hsla;
use crate::fonts::MONO;

/// The control's height.
pub const HEIGHT: f32 = 26.0;
/// The track's corner radius (`SEG_RADIUS`).
pub const RADIUS: f32 = 8.0;
/// A segment's corner radius (`SEG_INNER_RADIUS`).
pub const INNER_RADIUS: f32 = 6.0;
/// The labels' size (`CONTROL_SIZE`).
pub const TEXT_SIZE: f32 = 12.5;

/// One segment per option; a click on another one calls `on_select` with its value. Segment
/// ids (and debug selectors) are `{id}-{i}`.
pub fn segmented<T: Clone + PartialEq + 'static>(
    id: impl Into<SharedString>,
    options: &[(T, SharedString)],
    selected: &T,
    on_select: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Stateful<gpui::Div> {
    let id: SharedString = id.into();
    let theme = t();
    let (card, fg, dim) = (hsla(theme.card), hsla(theme.fg), hsla(theme.dim));
    let mut track = div()
        .id(ElementId::Name(id.clone()))
        .flex()
        .flex_none()
        .h(px(HEIGHT))
        .p(px(2.))
        .rounded(px(RADIUS))
        .bg(hsla(theme.surface))
        .font_family(MONO)
        .text_size(px(TEXT_SIZE));
    for (i, (value, label)) in options.iter().enumerate() {
        let on = value == selected;
        let seg_id = format!("{id}-{i}");
        let selector = seg_id.clone();
        let (cb, v) = (on_select.clone(), value.clone());
        track = track.child(
            div()
                .id(ElementId::Name(seg_id.into()))
                .debug_selector(move || selector)
                .h_full()
                .px(px(12.))
                .rounded(px(INNER_RADIUS))
                .flex()
                .items_center()
                .when(on, |d| {
                    d.bg(card)
                        .text_color(fg)
                        .font_weight(FontWeight::SEMIBOLD)
                        .shadow_sm()
                })
                .when(!on, |d| {
                    d.text_color(dim)
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, window, cx| cb(v.clone(), window, cx))
                })
                .child(label.clone()),
        );
    }
    track
}

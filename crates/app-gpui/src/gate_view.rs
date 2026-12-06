//! The daemon gate (its state is `core::daemon::gate::DaemonGate`): a full-width error band with
//! Retry and, only when no daemon runs at all, "Run without daemon". Never a silent fallback.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_core::daemon::gate::{DaemonGate, GateAction, RUN_WITHOUT_DAEMON};
use twenty2nd_core::daemon::wiring::FailureKind;
use twenty2nd_design::band::{BAND_ACCENT, BAND_BG, BAND_DETAIL, BAND_TEXT};
use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;

use crate::color::hsla;
use crate::running::{TITLE_ROW, TRAFFIC_LIGHTS_INSET};
use crate::title_drag::drag_area;

/// The band's button fill: a lighter red, still dark enough for the band's text.
pub const BUTTON_BG: Rgba = Rgba::from_rgb(0x5c, 0x1c, 0x1c);

/// Debug selectors of the buttons (tests find and click them).
pub const RETRY: &str = "gate-retry";
pub const RUN_WITHOUT: &str = "gate-run-without-daemon";

pub type OnAction = Rc<dyn Fn(GateAction, &mut Window, &mut App)>;

/// The Retry button's label.
pub fn retry_label(gate: &DaemonGate) -> &'static str {
    match (gate.failure_kind(), gate.busy()) {
        (_, true) => "Connecting…",
        (FailureKind::Unreachable, false) => "Retry",
        (FailureKind::Refused, false) => "Retry upgrade",
    }
}

fn button(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    action: GateAction,
    on: &OnAction,
) -> impl IntoElement {
    let on = Rc::clone(on);
    div()
        .id(ElementId::Name(id.into()))
        .debug_selector(|| id.to_owned())
        .h(px(26.))
        .px(px(12.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .bg(hsla(BUTTON_BG))
        .text_color(hsla(if enabled { BAND_TEXT } else { BAND_DETAIL }))
        .when(enabled, move |d| {
            d.cursor_pointer()
                .hover(|s| s.opacity(0.85))
                .on_click(move |_, window, cx| on(action, window, cx))
        })
        .child(label)
}

/// The whole window while the gate is up.
pub fn render(gate: &DaemonGate, theme: &Theme, on: OnAction) -> Div {
    let (headline, body) = gate.copy();
    let busy = gate.busy();
    let mut buttons = div().flex().gap(px(8.)).child(button(
        RETRY,
        retry_label(gate),
        !busy,
        GateAction::Retry,
        &on,
    ));
    if gate.offers_in_process() {
        buttons = buttons.child(button(
            RUN_WITHOUT,
            RUN_WITHOUT_DAEMON,
            !busy,
            GateAction::RunWithoutDaemon,
            &on,
        ));
    }
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(hsla(theme.bg))
        .child(
            drag_area(div())
                .h(px(TITLE_ROW))
                .flex_none()
                .pl(px(TRAFFIC_LIGHTS_INSET)),
        )
        .child(
            div()
                .mx(px(16.))
                .px(px(16.))
                .py(px(12.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .bg(hsla(BAND_BG))
                .border_1()
                .border_color(hsla(theme.surface))
                .rounded(px(8.))
                .text_size(px(13.))
                .child(div().text_color(hsla(BAND_ACCENT)).child(headline))
                .child(div().text_color(hsla(BAND_TEXT)).child(body))
                .child(
                    div()
                        .text_color(hsla(BAND_DETAIL))
                        .text_size(px(11.5))
                        .child(gate.failure_message().to_owned()),
                )
                .child(div().pt(px(6.)).child(buttons)),
        )
}

//! A popover under an anchor rectangle (the quota popover, the notify chip menu): a `card` panel
//! drawn over everything through `deferred(anchored())`, flipped above the anchor when it does
//! not fit below and kept 8 pt inside the window. A mouse-down outside it calls `on_dismiss`.
//! Esc calls it too, but only while the focus is inside the panel (the `Popover` key context),
//! which needs focusable content there; a `TextField` child takes Esc itself and emits
//! `Escaped`, which the owner routes (e.g. to dismiss). A mouse-down on the anchor
//! itself is left to the anchor (its own click toggles the popover; dismissing here too would
//! close it and reopen it on that click).

use std::rc::Rc;

use gpui::{
    actions, anchored, deferred, div, point, px, Anchor, AnyElement, App, Bounds,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Pixels, RenderOnce,
    Styled as _, Window,
};
use twenty2nd_design::theme::t;

use crate::color::hsla;
use crate::kit::radius::{RADIUS_MD, RADIUS_SM};

actions!(popover, [Dismiss]);

/// The popover's key context.
pub const CONTEXT: &str = "Popover";
/// Gap between the anchor and the panel.
pub const GAP: f32 = 4.0;
/// The panel's border.
pub const BORDER: f32 = 1.0;
/// The padding menu content keeps inside the panel's border: with the border it makes the rows
/// (`RADIUS_SM`) concentric with the panel (`RADIUS_MD`).
pub const PAD: f32 = RADIUS_MD - RADIUS_SM - BORDER;

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Dismiss, Some(CONTEXT))]);
}

type OnDismiss = Rc<dyn Fn(&mut Window, &mut App)>;

/// A popover; build it with [`popover`].
#[derive(gpui::IntoElement)]
pub struct Popover {
    anchor: Bounds<Pixels>,
    content: AnyElement,
    on_dismiss: Option<OnDismiss>,
}

/// `content` in a popover under `anchor` (window coordinates).
pub fn popover(anchor: Bounds<Pixels>, content: impl IntoElement) -> Popover {
    Popover {
        anchor,
        content: content.into_any_element(),
        on_dismiss: None,
    }
}

impl Popover {
    /// Called on a mouse-down outside the panel, or Esc inside it.
    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Popover {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let theme = t();
        let outside = self.on_dismiss.clone();
        let esc = self.on_dismiss;
        let anchor = self.anchor;
        let panel = div()
            .key_context(CONTEXT)
            .occlude()
            .on_mouse_down_out(move |ev, window, cx| {
                if anchor.contains(&ev.position) {
                    return;
                }
                if let Some(f) = &outside {
                    f(window, cx);
                }
            })
            .on_action(move |_: &Dismiss, window, cx| {
                if let Some(f) = &esc {
                    f(window, cx);
                }
            })
            .rounded(px(RADIUS_MD))
            .bg(hsla(theme.card))
            .border_1()
            .border_color(hsla(theme.rule))
            .shadow_lg()
            .text_color(hsla(theme.fg))
            .child(self.content);
        deferred(
            anchored()
                .attach(self.anchor, Anchor::BottomLeft)
                .offset(point(px(0.), px(GAP)))
                .snap_to_window_with_margin(px(8.))
                .child(panel),
        )
        .priority(2)
    }
}

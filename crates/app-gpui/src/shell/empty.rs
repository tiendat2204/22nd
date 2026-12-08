//! The empty pane area: a rounded pane card on the window background with a prompt line
//! `➜ ~ <hint>` and a block cursor (egui's `empty_state`): "⌘O add a repo", "⌘T new tab",
//! "reconnecting…". The hint is `dim` (egui's `faint` is below 4.5:1 on the pane).

use gpui::{
    div, px, AnyElement, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
};
use twenty2nd_core::geom::Rect;
use twenty2nd_design::theme::t;
use twenty2nd_design::tokens::{LAYOUT_PANE_PAD_X, LAYOUT_PANE_PAD_Y};

use super::{place, Recorder};
use crate::color::hsla;
use crate::fonts::MONO;
use crate::kit::radius::RADIUS_PANE;

/// The text size of the prompt line.
const SIZE: f32 = 13.0;

/// The empty state card filling `card`.
pub fn empty_card(card: Rect, hint: &'static str, rec: &mut Recorder) -> AnyElement {
    let theme = t();
    rec.frame.empty.push((card, hint.to_owned()));
    place(card)
        .debug_selector(|| "empty-state".to_owned())
        .rounded(px(RADIUS_PANE))
        .bg(hsla(theme.pane))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left(px(LAYOUT_PANE_PAD_X))
                .top(px(LAYOUT_PANE_PAD_Y))
                .h(px(24.))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .font_family(MONO)
                .text_size(px(SIZE))
                .child(div().text_color(hsla(theme.running)).child("➜"))
                .child(div().text_color(hsla(theme.dim)).child(" ~ "))
                .child(div().text_color(hsla(theme.dim)).child(hint))
                .child(div().ml(px(8.)).w(px(8.)).h(px(16.)).bg(hsla(theme.fg))),
        )
        .into_any_element()
}

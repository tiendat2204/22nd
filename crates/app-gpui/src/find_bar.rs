//! ⌘F find in a terminal pane, gpui side: the bar docked at the pane's top-right and the
//! adapter that turns what arrived since the bar's last update into one [`FindFrame`] for the
//! model in `twenty2nd_core::terminal::find` (debounced search, matches, highlight spans).
//! The highlights themselves are the terminal element's (G2, from `FindBar::matches` /
//! `current` / `spans`).
//!
//! The bar lives in the pane's [`TerminalView`]: its [`FindBar`] is `TerminalState::find` (the
//! core's in the workspace), its field a [`TextField`] the view owns while the bar is open.
//! gpui is retained, so "a frame" is one render of the view: [`update`] runs at the top of
//! `TerminalView::render`, before the frame is planned. Between renders the view gathers the
//! frame's inputs in [`FindInputs`]: Enter / Shift-Enter and Esc from the field
//! ([`FieldEvent::Submitted`] / [`FieldEvent::Escaped`]), ⌘G / ⇧⌘G (`FindNext` / `FindPrev`),
//! and whether input of the user's (keys, text, wheel, pointer) reached the terminal.
//!
//! `FindFrame::now` is the view's clock, which in the workspace is `WorkspaceCore::clock`
//! (the same clock as the cursor blink). The shell calls `FindBar::hidden` when a pane
//! leaves the screen (FW1's contract); a view that is merely not re-rendered is not hidden.
//!
//! Keys in the field never reach the PTY: the field takes text through its own input handler,
//! and the terminal's key handler ignores keys while the field holds the keyboard. Esc is the
//! field's (it closes the bar) and never reaches the terminal.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement as _, MouseButton, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
};
use twenty2nd_core::terminal::find::{FindBar, FindFrame};
use twenty2nd_design::fonts::{chrome_size, ui_text_size};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::t;
use twenty2nd_design::tokens::FONT_STATUS_SIZE;

use crate::color::hsla;
use crate::fonts::MONO;
use crate::keymap::FIND;
use crate::kit::icon_button;
use crate::kit::radius::RADIUS_MD;
use crate::kit::text_field::{FieldEvent, TextField};
use crate::terminal::view::TerminalView;

/// The bar's width, at most (narrower panes get a narrower bar).
pub const BAR_W: f32 = 400.0;
pub const BAR_H: f32 = 42.0;
/// From the pane's top and right edges.
pub const BAR_MARGIN: f32 = 8.0;
const BAR_PAD: f32 = 12.0;
const GAP: f32 = 6.0;
const CELL_H: f32 = 22.0;
const TOGGLE_W: f32 = 26.0;
const COUNTER_W: f32 = 72.0;
/// The field's placeholder.
pub const PLACEHOLDER: &str = "find";

/// What reached the bar since its last update: one [`FindFrame`]'s inputs.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FindInputs {
    /// Next (`true`) or previous (`false`) match: Enter / Shift-Enter in the field, ⌘G / ⇧⌘G.
    pub nav: Option<bool>,
    /// Esc in the field, or the bar's ×.
    pub close: bool,
    /// Input of the user's (keys, text, wheel, pointer) reached the terminal, or the query
    /// was typed; what the bar took for itself (Enter, Esc) is not counted.
    pub user_input: bool,
}

impl FindInputs {
    /// This frame's [`FindFrame`] at `now` (the view's clock); the inputs start over.
    pub fn take(&mut self, now: f64, focused: bool) -> FindFrame {
        let i = std::mem::take(self);
        FindFrame {
            now,
            focused,
            nav: i.nav,
            close: i.close,
            user_input: i.user_input,
        }
    }
}

/// The bar's field while the bar is open, and the view's subscription to it.
pub struct FindField {
    pub field: Entity<TextField>,
    _sub: Subscription,
}

impl FindField {
    /// A fresh field holding `query`, its events routed to the view.
    pub fn new(query: &str, cx: &mut Context<TerminalView>) -> FindField {
        let field = cx.new(|cx| {
            let mut f = TextField::new(cx, PLACEHOLDER);
            f.set_text(query, cx);
            f
        });
        let sub = cx.subscribe(&field, |view: &mut TerminalView, _, ev: &FieldEvent, cx| {
            view.find_field_event(ev, cx);
        });
        FindField { field, _sub: sub }
    }
}

/// One update of `bar` for this frame: the model's debounce, search, navigation and output
/// tracking. Returns whether the bar closes, whether the viewport scrolled, and when the next
/// frame is due.
pub fn update(
    bar: &mut FindBar,
    frame: FindFrame,
    backend: &dyn twenty2nd_client::Backend,
    id: twenty2nd_proto::SessionId,
    screen: &twenty2nd_term::Screen,
) -> twenty2nd_core::terminal::find::FindUpdate {
    bar.update(frame, backend, id, screen)
}

/// A timer that redraws the view after `after` (the debounced search, a lost search's retry);
/// `None` when no frame is due.
pub fn repaint_timer(after: Option<Duration>, cx: &mut Context<TerminalView>) -> Option<Task<()>> {
    let after = after?;
    Some(cx.spawn(async move |this, cx| {
        cx.background_executor().timer(after).await;
        this.update(cx, |_, cx| cx.notify()).ok();
    }))
}

/// What the bar shows this frame (read from the model by the view).
pub struct BarLook {
    pub counter: String,
    pub found_nothing: bool,
    pub case_sensitive: bool,
    /// The pane's width last frame (the bar shrinks to fit), if known.
    pub pane_w: Option<f32>,
}

/// The bar, docked at the top-right of the pane: the field, the match-case toggle, the
/// counter (`…` while the answer is awaited, a trailing `*` for a visible-screen-only
/// search, faint when nothing was found), previous / next and close. A press anywhere on it
/// stays off the terminal; on a pane without the keyboard it takes the pane and gives the
/// field the cursor.
pub fn find_bar(
    view: &TerminalView,
    field: &Entity<TextField>,
    look: BarLook,
    cx: &mut Context<TerminalView>,
) -> AnyElement {
    let theme = t();
    let id = view.session();
    let w = look
        .pane_w
        .map_or(BAR_W, |pw| BAR_W.min((pw - 2.0 * BAR_MARGIN).max(0.0)));
    let entity = cx.entity().downgrade();
    let button = |name: &str,
                  icon: Icon,
                  tip: &str,
                  act: fn(&mut TerminalView, &mut Context<TerminalView>)| {
        let entity = entity.clone();
        icon_button(
            SharedString::from(format!("find-{name}-{id}")),
            icon,
            Some(SharedString::from(tip.to_owned())),
            move |_, cx| {
                entity.update(cx, act).ok();
            },
        )
        .debug_selector({
            let name = format!("find-{name}-{id}");
            move || name.clone()
        })
    };
    let (fill, ink) = if look.case_sensitive {
        (Some(hsla(theme.fg)), hsla(theme.bg))
    } else {
        (None, hsla(theme.dim))
    };
    let surface = hsla(theme.surface);
    let case_entity = entity.clone();
    let toggle = div()
        .id(SharedString::from(format!("find-case-{id}")))
        .debug_selector(move || format!("find-case-{id}"))
        .flex_none()
        .w(px(TOGGLE_W))
        .h(px(CELL_H))
        .flex()
        .items_center()
        .justify_center()
        .font_family(MONO)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_size(px(chrome_size(11.0, ui_text_size())))
        .text_color(ink)
        .map(|d| match fill {
            Some(f) => d.bg(f),
            None => d.hover(move |s| s.bg(surface)),
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            case_entity.update(cx, |v, cx| v.find_toggle_case(cx)).ok();
        })
        .child("Aa");
    let counter = div()
        .flex_none()
        .w(px(COUNTER_W))
        .flex()
        .justify_end()
        .font_family(MONO)
        .text_size(px(chrome_size(FONT_STATUS_SIZE, ui_text_size())))
        .text_color(hsla(if look.found_nothing {
            theme.faint
        } else {
            theme.dim
        }))
        .debug_selector(move || format!("find-counter-{id}"))
        .child(look.counter);
    let rule = hsla(theme.rule);
    div()
        .id(SharedString::from(format!("find-bar-{id}")))
        .debug_selector(move || format!("find-bar-{id}"))
        .key_context(FIND)
        .absolute()
        .top(px(BAR_MARGIN))
        .right(px(BAR_MARGIN))
        .w(px(w))
        .h(px(BAR_H))
        .px(px(BAR_PAD))
        .flex()
        .items_center()
        .gap(px(GAP))
        .bg(hsla(theme.card))
        .rounded_l(px(RADIUS_MD))
        .border_t_1()
        .border_b_1()
        .border_l_1()
        .border_color(rule)
        .occlude()
        .capture_any_mouse_down(cx.listener(TerminalView::find_bar_takes_pane))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(TerminalView::find_bar_pressed),
        )
        .child(
            div()
                .debug_selector(move || format!("find-field-{id}"))
                .flex()
                .flex_1()
                .min_w(px(40.))
                .h(px(CELL_H))
                .items_center()
                .child(field.clone()),
        )
        .child(toggle)
        .child(counter)
        .child(button("prev", Icon::ArrowUp, "previous match", |v, cx| {
            v.find_step(false, cx)
        }))
        .child(button("next", Icon::ArrowDown, "next match", |v, cx| {
            v.find_step(true, cx)
        }))
        .child(button("close", Icon::X, "close find", |v, cx| {
            v.find_close(cx)
        }))
        .into_any_element()
}

/// Give the bar's field the window's keyboard.
pub fn focus_field(field: &Entity<TextField>, window: &mut Window, cx: &mut gpui::App) {
    let handle = field.read(cx).focus_handle();
    window.focus(&handle, cx);
}

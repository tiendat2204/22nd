//! A dropdown (the mockup's `.pick`): the value in `dim` with a chevron, and a popup list drawn
//! over everything through `deferred(anchored())`. The open list takes the focus and the
//! `Dropdown` key context, deeper than its window's, so Esc closes the popup only; ↑ ↓ move the
//! highlight, Enter or Space picks. Picking emits [`Selected`].

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    actions, anchored, canvas, deferred, div, px, Anchor, App, Bounds, Context, ElementId,
    EventEmitter, FocusHandle, InteractiveElement as _, IntoElement, KeyBinding, MouseButton,
    ParentElement as _, Pixels, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window,
};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::t;

use crate::color::hsla;
use crate::fonts::{ICON, MONO};
use crate::kit::icon::icon;
use crate::kit::radius::{RADIUS_MD, RADIUS_SM};

actions!(dropdown, [Close, Up, Down, Confirm]);

/// The open list's key context.
pub const CONTEXT: &str = "Dropdown";
/// The trigger's and the entries' text size (`LABEL_SIZE` in egui's settings rows).
pub const TEXT_SIZE: f32 = 13.0;
/// The trigger's and the entries' height.
pub const ROW_H: f32 = 26.0;

/// The menu's padding around its options inside its 1 pt border (the popover's: concentric).
pub const MENU_PAD: f32 = crate::kit::popover::PAD;

pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("escape", Close, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("enter", Confirm, c),
        KeyBinding::new("space", Confirm, c),
    ]);
}

/// Another entry was picked.
#[derive(Debug, Clone, PartialEq)]
pub struct Selected<T>(pub T);

pub struct Dropdown<T: Clone + PartialEq + 'static> {
    /// Element ids and debug selectors: `{id}-trigger`, `{id}-opt-{i}`.
    id: SharedString,
    options: Vec<(T, SharedString)>,
    selected: usize,
    /// The highlighted entry while open.
    open: Option<usize>,
    focus: FocusHandle,
    /// Who had the focus when the list opened (it gets it back on close).
    return_focus: Option<FocusHandle>,
    /// The trigger's bounds in the last frame: a mouse-down there while open is the trigger's
    /// own toggle, not an outside click (which would close, then reopen on the click).
    trigger_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl<T: Clone + PartialEq + 'static> EventEmitter<Selected<T>> for Dropdown<T> {}

impl<T: Clone + PartialEq + 'static> Dropdown<T> {
    /// `options` must not be empty; `value` not among them shows the first.
    pub fn new(
        id: impl Into<SharedString>,
        options: Vec<(T, SharedString)>,
        value: T,
        cx: &mut Context<Self>,
    ) -> Self {
        assert!(!options.is_empty(), "a dropdown needs options");
        let selected = options.iter().position(|(v, _)| *v == value).unwrap_or(0);
        Dropdown {
            id: id.into(),
            options,
            selected,
            open: None,
            focus: cx.focus_handle(),
            return_focus: None,
            trigger_bounds: Rc::default(),
        }
    }

    pub fn value(&self) -> &T {
        &self.options[self.selected].0
    }

    /// Show `value` (no [`Selected`]); ignored when it is not an option.
    pub fn set_value(&mut self, value: &T, cx: &mut Context<Self>) {
        if let Some(i) = self.options.iter().position(|(v, _)| v == value) {
            self.selected = i;
            cx.notify();
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.return_focus = window.focused(cx);
        self.open = Some(self.selected);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.take().is_none() {
            return;
        }
        match self.return_focus.take() {
            Some(f) => window.focus(&f, cx),
            None => window.blur(cx),
        }
        cx.notify();
    }

    fn pick(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let changed = i != self.selected;
        self.selected = i;
        self.close(window, cx);
        if changed {
            cx.emit(Selected(self.options[i].0.clone()));
        }
    }

    fn on_close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
    }

    fn on_up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(h) = &mut self.open {
            *h = h.saturating_sub(1);
            cx.notify();
        }
    }

    fn on_down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.options.len() - 1;
        if let Some(h) = &mut self.open {
            *h = (*h + 1).min(last);
            cx.notify();
        }
    }

    fn on_confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(h) = self.open {
            self.pick(h, window, cx);
        }
    }

    fn list(&self, highlight: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = t();
        let (fg, sel_bg) = (hsla(theme.fg), hsla(theme.selection));
        let trigger = Rc::clone(&self.trigger_bounds);
        let mut list = div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_close))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_confirm))
            .on_mouse_down_out(
                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                    if !trigger.get().is_some_and(|b| b.contains(&ev.position)) {
                        this.close(window, cx);
                    }
                }),
            )
            .occlude()
            .min_w(px(170.))
            .mt(px(4.))
            .p(px(MENU_PAD))
            .rounded(px(RADIUS_MD))
            .bg(hsla(theme.card))
            .border_1()
            .border_color(hsla(theme.rule))
            .shadow_lg()
            .flex()
            .flex_col();
        for (i, (_, text)) in self.options.iter().enumerate() {
            let id = format!("{}-opt-{i}", self.id);
            let selector = id.clone();
            list = list.child(
                div()
                    .id(ElementId::Name(id.into()))
                    .debug_selector(move || selector)
                    .h(px(ROW_H))
                    .px(px(8.))
                    .rounded(px(RADIUS_SM))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(fg)
                    .when(i == highlight, |d| d.bg(sel_bg))
                    .hover(move |s| s.bg(sel_bg))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| this.pick(i, window, cx)))
                    .child(
                        div()
                            .w(px(14.))
                            .font_family(ICON)
                            .text_color(fg)
                            .when(i == self.selected, |d| {
                                d.child(Icon::Check.char().to_string())
                            }),
                    )
                    .child(text.clone()),
            );
        }
        list
    }
}

impl<T: Clone + PartialEq + 'static> Render for Dropdown<T> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = t();
        let surface = hsla(theme.surface);
        let trigger_id = format!("{}-trigger", self.id);
        let selector = trigger_id.clone();
        let mut trigger = div()
            .id(ElementId::Name(trigger_id.into()))
            .debug_selector(move || selector)
            .relative()
            .h(px(ROW_H))
            .px(px(10.))
            .rounded(px(RADIUS_SM))
            .flex()
            .items_center()
            .gap(px(6.))
            .font_family(MONO)
            .text_size(px(TEXT_SIZE))
            .text_color(hsla(theme.dim))
            .cursor_pointer()
            .when(self.open.is_some(), |d| d.bg(surface))
            .hover(move |s| s.bg(surface))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                if this.is_open() {
                    this.close(window, cx);
                } else {
                    this.open(window, cx);
                }
            }))
            .child({
                let bounds = Rc::clone(&self.trigger_bounds);
                canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
            })
            .child(self.options[self.selected].1.clone())
            .child(icon(Icon::ChevronDown, 12., hsla(theme.dim)));
        if let Some(highlight) = self.open {
            let list = self.list(highlight, cx);
            trigger = trigger.child(
                div().absolute().top_full().right_0().child(
                    deferred(
                        anchored()
                            .anchor(Anchor::TopRight)
                            .snap_to_window_with_margin(px(8.))
                            .child(list),
                    )
                    .priority(1),
                ),
            );
        }
        trigger
    }
}

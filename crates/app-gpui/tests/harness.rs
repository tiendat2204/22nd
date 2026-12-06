//! The Harness itself: a mounted view gets keys, text, IME composition and mouse input.

mod support;

use std::ops::Range;

use gpui::{
    canvas, div, Bounds, Context, ElementInputHandler, EntityInputHandler, FocusHandle,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels, Point, Render,
    Styled as _, UTF16Selection, Window,
};
use support::Harness;
use twenty2nd_gpui::keymap::{CopySelection, TERMINAL};

struct Probe {
    focus: FocusHandle,
    text: String,
    marked: Option<String>,
    copies: usize,
    downs: usize,
    ups: usize,
    ups_outside: usize,
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.clone();
        let entity = cx.entity();
        div()
            .key_context(TERMINAL)
            .track_focus(&self.focus)
            .size_full()
            .on_action(cx.listener(|this, _: &CopySelection, _, _| this.copies += 1))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.downs += 1),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.ups += 1),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.ups_outside += 1),
            )
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        )
                    },
                )
                .size_full(),
            )
    }
}

impl EntityInputHandler for Probe {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        None
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|m| 0..m.encode_utf16().count())
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }
    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.marked = None;
        self.text.push_str(text);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.marked = Some(text.to_owned());
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        None
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

#[test]
fn harness_drives_a_mounted_view() {
    let mut h = Harness::new();
    let probe = h.mount(|window, cx| {
        let probe = gpui::AppContext::new(cx, |cx: &mut Context<Probe>| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            Probe {
                focus,
                text: String::new(),
                marked: None,
                copies: 0,
                downs: 0,
                ups: 0,
                ups_outside: 0,
            }
        });
        twenty2nd_gpui::ime_probe::register(&probe, cx);
        probe
    });
    let read = |h: &mut Harness| h.read_entity(&probe, |p| (p.text.clone(), p.marked.clone()));

    h.keys("cmd-c");
    assert_eq!(h.read_entity(&probe, |p| p.copies), 1, "Terminal binding");
    h.type_text("ab");
    assert_eq!(read(&mut h), ("ab".to_owned(), None));
    h.ime(&["v", "vi", "việ"], "việt");
    assert_eq!(read(&mut h), ("abviệt".to_owned(), None));

    h.click(20., 20.);
    assert_eq!(h.read_entity(&probe, |p| (p.downs, p.ups)), (1, 1));
    h.drag((20., 20.), (200., 120.));
    assert_eq!(h.read_entity(&probe, |p| (p.downs, p.ups)), (2, 2));
    h.release_outside();
    assert_eq!(h.read_entity(&probe, |p| p.ups_outside), 1);
}

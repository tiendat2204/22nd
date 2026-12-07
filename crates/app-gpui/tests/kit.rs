//! The widget kit through the Harness: the text field (typing, clipboard, IME and focus), the
//! dropdown, the popover, the spinner's frame requests and `GpuiMeasure`.

mod support;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    actions, div, point, px, size, AppContext as _, Bounds, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, Styled as _,
    Window,
};
use support::Harness;
use twenty2nd_core::models::measure::{fit_width, Measure, TextStyle};
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::t;
use twenty2nd_gpui::kit::dropdown::{Dropdown, Selected};
use twenty2nd_gpui::kit::measure::GpuiMeasure;
use twenty2nd_gpui::kit::popover::popover;
use twenty2nd_gpui::kit::spinner::{self, Spinner};
use twenty2nd_gpui::kit::text_field::{FieldEvent, NavKey, TextField};

actions!(kit_test, [HostEscape]);

/// The host's own Esc binding, standing in for "close the window".
const HOST: &str = "KitHost";

type Log = Rc<RefCell<Vec<String>>>;

/// Mount `build` in a window that is active (key), as the app's windows are when typed into:
/// gpui reports focus changes and the spinner animates only in an active window.
fn mount_active<V: Render + 'static>(
    h: &mut Harness,
    build: impl FnOnce(&mut Window, &mut gpui::App) -> Entity<V> + 'static,
) -> Entity<V> {
    let e = h.mount(build);
    h.activate_window();
    e
}

/// Two text fields (`field-a`, `field-b`) in a host that counts the Escs reaching it.
struct Fields {
    a: Entity<TextField>,
    b: Entity<TextField>,
    focus: FocusHandle,
    escapes: usize,
}

fn record(log: &Log, name: &'static str, cx: &mut Context<Fields>, field: &Entity<TextField>) {
    let log = Rc::clone(log);
    cx.subscribe(field, move |_, _, ev: &FieldEvent, _| {
        log.borrow_mut().push(format!("{name}:{ev:?}"));
    })
    .detach();
}

impl Fields {
    fn new(log: Log, window: &mut Window, cx: &mut Context<Self>) -> Fields {
        let a = cx.new(|cx| TextField::new(cx, "First"));
        let b = cx.new(|cx| TextField::new(cx, "Second"));
        record(&log, "a", cx, &a);
        record(&log, "b", cx, &b);
        let focus = cx.focus_handle();
        window.focus(&a.read(cx).focus_handle(), cx);
        Fields {
            a,
            b,
            focus,
            escapes: 0,
        }
    }
}

impl Render for Fields {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .key_context(HOST)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &HostEscape, _, _| this.escapes += 1))
            .flex()
            .flex_col()
            .gap(px(40.))
            .p(px(20.))
            .child(
                div()
                    .debug_selector(|| "field-a".into())
                    .w(px(300.))
                    .child(self.a.clone()),
            )
            .child(
                div()
                    .debug_selector(|| "field-b".into())
                    .w(px(300.))
                    .child(self.b.clone()),
            )
    }
}

fn mount_fields(h: &mut Harness) -> (Entity<Fields>, Log) {
    let log: Log = Rc::default();
    let l = Rc::clone(&log);
    let host = mount_active(h, move |window, cx| {
        cx.bind_keys([KeyBinding::new("escape", HostEscape, Some(HOST))]);
        cx.new(|cx| Fields::new(l, window, cx))
    });
    (host, log)
}

fn field_text(h: &mut Harness, host: &Entity<Fields>, b: bool) -> String {
    let field = h.read_entity(host, |f| if b { f.b.clone() } else { f.a.clone() });
    h.read_entity(&field, |f| f.text().to_owned())
}

#[test]
fn field_types_selects_copies_pastes() {
    let mut h = Harness::new();
    let (host, log) = mount_fields(&mut h);
    h.type_text("hello world");
    assert_eq!(field_text(&mut h, &host, false), "hello world");
    assert_eq!(
        log.borrow().last().map(String::as_str),
        Some(r#"a:Changed("hello world")"#)
    );

    h.keys("cmd-a cmd-c");
    assert_eq!(h.clipboard_text().as_deref(), Some("hello world"));

    h.set_clipboard("one\ntwo\r\nthree");
    h.keys("cmd-v");
    assert_eq!(field_text(&mut h, &host, false), "one two three");
    let a = h.read_entity(&host, |f| f.a.clone());
    assert!(h.read_entity(&a, |f| f.caret_at_end()));

    // Editing keys reach the field.
    h.keys("backspace alt-backspace");
    assert_eq!(field_text(&mut h, &host, false), "one two ");
    assert_eq!(
        field_text(&mut h, &host, true),
        "",
        "the other field is untouched"
    );
}

#[test]
fn field_emits_submit_and_nav() {
    let mut h = Harness::new();
    let (host, log) = mount_fields(&mut h);
    h.type_text("ab");
    log.borrow_mut().clear();
    h.keys("enter shift-enter up down tab");
    // At the end: → leaves the field, ← moves the caret.
    h.keys("right left");
    // Now inside: → moves; at the start ← leaves.
    h.keys("right home left");
    assert_eq!(
        *log.borrow(),
        [
            "a:Submitted { shift: false }",
            "a:Submitted { shift: true }",
            "a:Nav(Up)",
            "a:Nav(Down)",
            "a:Nav(Tab)",
            "a:Nav(Right)",
            "a:Nav(Left)",
        ]
    );
    assert_eq!(field_text(&mut h, &host, false), "ab");
    let _ = NavKey::Up;
}

#[test]
fn set_text_puts_the_caret_at_the_end() {
    let mut h = Harness::new();
    let (host, log) = mount_fields(&mut h);
    let a = h.read_entity(&host, |f| f.a.clone());
    h.update_entity(&a, |f, _, cx| f.set_text("preset", cx));
    assert_eq!(field_text(&mut h, &host, false), "preset");
    assert!(h.read_entity(&a, |f| f.caret_at_end()));
    assert!(log.borrow().is_empty(), "set_text is not an edit: {log:?}");
    h.type_text("!");
    assert_eq!(field_text(&mut h, &host, false), "preset!");
}

/// Review Focus 5: a composition, then a focus change. The composition is committed where it
/// was typed, no marked range is left, and the next field gets nothing of it.
#[test]
fn blur_ends_composition_in_field() {
    let mut h = Harness::new();
    let (host, _log) = mount_fields(&mut h);
    let (a, b) = h.read_entity(&host, |f| (f.a.clone(), f.b.clone()));
    h.ime_marks(&["v", "vi", "vie", "viê"]);
    assert_eq!(
        h.read_entity(&a, |f| f.marked_range()),
        Some(0.."viê".len())
    );

    h.click_on("field-b");
    assert!(h.with_window(|window, cx| b.read(cx).focus_handle().is_focused(window)));
    assert_eq!(field_text(&mut h, &host, false), "viê");
    assert_eq!(h.read_entity(&a, |f| f.marked_range()), None);
    assert_eq!(field_text(&mut h, &host, true), "");

    // Typing goes on in the new field only, with nothing doubled.
    h.type_text("x");
    assert_eq!(field_text(&mut h, &host, true), "x");
    assert_eq!(field_text(&mut h, &host, false), "viê");

    // A composition in the new field after the change lands there.
    h.ime(&["đ"], "đ");
    assert_eq!(field_text(&mut h, &host, true), "xđ");
    assert_eq!(field_text(&mut h, &host, false), "viê");
}

/// gpui runs a key binding with the marked range still open when the input method declines
/// the key: the edit applies to the selection / caret, and the composition is committed first.
#[test]
fn editing_keys_end_composition_and_act_on_the_selection() {
    let mut h = Harness::new();
    let (host, _log) = mount_fields(&mut h);
    let a = h.read_entity(&host, |f| f.a.clone());
    let marked = |h: &mut Harness| h.read_entity(&a, |f| f.marked_range());

    // Backspace deletes the grapheme before the caret, not the whole composition.
    h.type_text("abc ");
    h.ime_marks(&["v", "vi"]);
    h.keys("backspace");
    assert_eq!(field_text(&mut h, &host, false), "abc v");
    assert_eq!(marked(&mut h), None);

    // Paste inserts at the caret instead of replacing the composition.
    h.ime_marks(&["đ"]);
    h.set_clipboard("X");
    h.keys("cmd-v");
    assert_eq!(field_text(&mut h, &host, false), "abc vđX");
    assert_eq!(marked(&mut h), None);

    // Cut takes the selection and deletes that, leaving the composition as typed.
    h.ime_marks(&["c", "ch"]);
    h.update_entity(&a, |f, window, cx| {
        use gpui::EntityInputHandler as _;
        f.set_selected_text_range(0..3, window, cx)
    });
    h.keys("cmd-x");
    assert_eq!(h.clipboard_text().as_deref(), Some("abc"));
    assert_eq!(field_text(&mut h, &host, false), " vđXch");
    assert_eq!(marked(&mut h), None);

    // A click ends the composition too (the next one starts at the click).
    h.ime_marks(&["v"]);
    h.click_on("field-a");
    assert_eq!(marked(&mut h), None);
    // The cut left the caret at 0, where "v" was composed.
    assert_eq!(field_text(&mut h, &host, false), "v vđXch");

    // set_text drops an open composition.
    h.ime_marks(&["x"]);
    h.update_entity(&a, |f, _, cx| f.set_text("new", cx));
    assert_eq!(marked(&mut h), None);
}

/// ⌘⌫ deletes the selection when there is one (macOS), else back to the start.
#[test]
fn cmd_backspace_deletes_selection_else_to_start() {
    let mut h = Harness::new();
    let (host, _log) = mount_fields(&mut h);
    h.type_text("hello world");
    h.keys("shift-left shift-left shift-left shift-left shift-left cmd-backspace");
    assert_eq!(field_text(&mut h, &host, false), "hello ");
    h.keys("left cmd-backspace");
    assert_eq!(field_text(&mut h, &host, false), " ");
    h.keys("cmd-backspace");
    assert_eq!(
        field_text(&mut h, &host, false),
        " ",
        "nothing before the caret"
    );
}

#[test]
fn end_composition_commits_in_place() {
    let mut h = Harness::new();
    let (host, _log) = mount_fields(&mut h);
    let a = h.read_entity(&host, |f| f.a.clone());
    h.type_text("x ");
    h.ime_marks(&["c", "ch", "chà"]);
    h.update_entity(&a, |f, _, cx| f.end_composition(cx));
    assert_eq!(field_text(&mut h, &host, false), "x chà");
    assert_eq!(h.read_entity(&a, |f| f.marked_range()), None);
}

#[test]
fn escape_emits_escaped_not_window_close() {
    let mut h = Harness::new();
    let (host, log) = mount_fields(&mut h);
    h.keys("escape");
    assert_eq!(log.borrow().last().map(String::as_str), Some("a:Escaped"));
    assert_eq!(h.read_entity(&host, |f| f.escapes), 0);

    // With the host focused, the same Esc reaches the host's binding.
    let focus = h.read_entity(&host, |f| f.focus.clone());
    h.focus(&focus);
    h.keys("escape");
    assert_eq!(h.read_entity(&host, |f| f.escapes), 1);
}

/// A dropdown in a host with its own Esc binding.
struct Picker {
    dropdown: Entity<Dropdown<u8>>,
    focus: FocusHandle,
    escapes: usize,
    picked: Vec<u8>,
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .key_context(HOST)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &HostEscape, _, _| this.escapes += 1))
            .p(px(40.))
            .child(self.dropdown.clone())
    }
}

#[test]
fn dropdown_esc_closes_popup_only() {
    let mut h = Harness::new();
    let host = mount_active(&mut h, |window, cx| {
        cx.bind_keys([KeyBinding::new("escape", HostEscape, Some(HOST))]);
        cx.new(|cx| {
            let options = vec![(1, "One".into()), (2, "Two".into()), (3, "Three".into())];
            let dropdown = cx.new(|cx| Dropdown::new("dd", options, 1, cx));
            cx.subscribe(&dropdown, |this: &mut Picker, _, ev: &Selected<u8>, _| {
                this.picked.push(ev.0)
            })
            .detach();
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            Picker {
                dropdown,
                focus,
                escapes: 0,
                picked: Vec::new(),
            }
        })
    });
    let dd = h.read_entity(&host, |p| p.dropdown.clone());

    h.click_on("dd-trigger");
    assert!(h.read_entity(&dd, |d| d.is_open()));
    assert!(h.has_element("dd-opt-2"));
    h.keys("down escape");
    assert!(!h.read_entity(&dd, |d| d.is_open()), "Esc closes the popup");
    assert_eq!(h.read_entity(&host, |p| p.escapes), 0, "and only the popup");
    assert_eq!(h.read_entity(&dd, |d| *d.value()), 1);
    assert!(!h.has_element("dd-opt-2"));

    // ↓ ↓ Enter picks the third entry and closes.
    h.click_on("dd-trigger");
    h.keys("down down enter");
    assert!(!h.read_entity(&dd, |d| d.is_open()));
    assert_eq!(h.read_entity(&dd, |d| *d.value()), 3);
    assert_eq!(h.read_entity(&host, |p| p.picked.clone()), [3]);

    // A click on the trigger while open closes it (and does not reopen it).
    h.click_on("dd-trigger");
    assert!(h.read_entity(&dd, |d| d.is_open()));
    h.click_on("dd-trigger");
    assert!(!h.read_entity(&dd, |d| d.is_open()));

    // A click on an entry picks it.
    h.click_on("dd-trigger");
    h.click_on("dd-opt-0");
    assert_eq!(h.read_entity(&dd, |d| *d.value()), 1);
    assert!(!h.read_entity(&dd, |d| d.is_open()));

    // Focus went back to the host: its Esc works again.
    h.keys("escape");
    assert_eq!(h.read_entity(&host, |p| p.escapes), 1);
}

/// A popover under a fixed anchor while `open`.
struct Pop {
    open: bool,
}

impl Render for Pop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let anchor = Bounds::new(point(px(100.), px(100.)), size(px(80.), px(24.)));
        let mut root = div().size_full();
        if self.open {
            let this = cx.entity().downgrade();
            root = root.child(
                popover(
                    anchor,
                    div()
                        .debug_selector(|| "pop-content".into())
                        .w(px(200.))
                        .h(px(120.))
                        .child("Usage"),
                )
                .on_dismiss(move |_, cx| {
                    this.update(cx, |p, cx| {
                        p.open = false;
                        cx.notify();
                    })
                    .ok();
                }),
            );
        }
        root
    }
}

#[test]
fn popover_outside_click_dismisses() {
    let mut h = Harness::new();
    let pop = mount_active(&mut h, |_, cx| cx.new(|_| Pop { open: true }));
    let b = h.bounds_of("pop-content");
    assert!(b.top() >= px(124.), "below the anchor: {b:?}");
    h.click_on("pop-content");
    assert!(h.read_entity(&pop, |p| p.open), "a click inside keeps it");
    h.click(140., 112.);
    assert!(
        h.read_entity(&pop, |p| p.open),
        "a mouse-down on the anchor is left to the anchor"
    );
    h.click(900., 600.);
    assert!(
        !h.read_entity(&pop, |p| p.open),
        "a click outside dismisses"
    );
    assert!(!h.has_element("pop-content"));
}

/// One status mark, driving the spinner like the root view does.
struct Marks {
    kind: MarkKind,
    renders: usize,
}

impl Render for Marks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        spinner::drive(cx);
        let phase = cx
            .default_global::<Spinner>()
            .phase(std::time::Instant::now());
        div()
            .size_full()
            .p(px(20.))
            .child(twenty2nd_gpui::kit::status_mark(
                self.kind,
                t(),
                phase,
                None,
            ))
    }
}

#[test]
fn spinner_wants_frames_only_while_active_and_visible() {
    let mut h = Harness::new();
    let marks = mount_active(&mut h, |_, cx| {
        cx.new(|_| Marks {
            kind: MarkKind::Running,
            renders: 0,
        })
    });
    let frame = Some(Duration::from_millis(50));
    assert_eq!(h.read_global(|s: &Spinner| s.wants_frame()), frame);

    // Active and visible: a frame every 50 ms.
    let before = h.read_entity(&marks, |m| m.renders);
    h.advance(Duration::from_millis(50));
    h.advance(Duration::from_millis(50));
    assert!(h.read_entity(&marks, |m| m.renders) >= before + 2);

    // An inactive window: the mark is drawn still and no frames are asked for.
    h.deactivate_window();
    h.advance(Duration::from_millis(60));
    assert_eq!(h.read_global(|s: &Spinner| s.wants_frame()), None);
    let still = h.read_entity(&marks, |m| m.renders);
    h.advance(Duration::from_millis(500));
    assert_eq!(h.read_entity(&marks, |m| m.renders), still, "idle");

    // Active again: frames again.
    h.activate_window();
    assert_eq!(h.read_global(|s: &Spinner| s.wants_frame()), frame);

    // No Running mark: none.
    h.update_entity(&marks, |m, _, cx| {
        m.kind = MarkKind::Done;
        cx.notify();
    });
    h.advance(Duration::from_millis(60));
    assert_eq!(h.read_global(|s: &Spinner| s.wants_frame()), None);
    let still = h.read_entity(&marks, |m| m.renders);
    h.advance(Duration::from_millis(500));
    assert_eq!(h.read_entity(&marks, |m| m.renders), still, "idle");
}

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[test]
fn gpui_measure_agrees_with_fit_width() {
    let mut h = Harness::with_real_text();
    h.mount(|_, cx| cx.new(|_| Blank));
    let s = "abcdefghij";
    h.with_window(|window, _| {
        let m = GpuiMeasure(window);
        let full = m.width(s, TextStyle::Mono(13.0));
        assert!(full > 50.0, "Plex Mono 13 is about 7.8 pt a char: {full}");
        assert_eq!(fit_width(&m, s, TextStyle::Mono(13.0), full), s);
        let cut = fit_width(&m, s, TextStyle::Mono(13.0), full - 1.0);
        assert!(cut.ends_with('…'), "{cut}");
        assert!(m.width(&cut, TextStyle::Mono(13.0)) <= full - 1.0);

        // Monospace: twice the text, twice the width.
        let double = m.width(&s.repeat(2), TextStyle::Mono(13.0));
        assert!((double - 2.0 * full).abs() < 0.5, "{double} vs {full}");
        // Body is Plex Mono at the body size (13 at the default text size).
        assert!((m.width(s, TextStyle::Body) - full).abs() < 0.01);
        assert_eq!(m.width("", TextStyle::Body), 0.0);
        // The other faces measure too.
        for style in [TextStyle::Strong(13.0), TextStyle::SideHead, TextStyle::Cap] {
            assert!(m.width(s, style) > 0.0, "{style:?}");
        }
    });
}

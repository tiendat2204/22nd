//! A right-click menu (Rex's context menus: the sidebar's tab row and worktree header, the pane
//! header) on the kit [`popover`]: rows of 13 pt text with the shortcut right-aligned and
//! dim, separators, greyed entries, and one level of submenu (`›`, cascading to the right).
//!
//! **Keys.** While open, the menu holds the keyboard (its focus handle, the [`CONTEXT`] key
//! context inside the popover's): ↑ ↓ move the highlight over the enabled entries, Enter or
//! Space runs the highlighted one (or opens its submenu), → opens the submenu and ← closes
//! it, Esc closes the menu (the popover's `Dismiss`). A mouse-down outside closes it. Closing
//! gives the keyboard back to whatever had it before (if the menu still had it).
//!
//! **State.** The owner keeps a [`MenuSlot`] across frames and opens it with
//! [`MenuSlot::open_at`]; [`MenuSlot::render`] draws it while open. Entries carry an action
//! of the owner's type, sent to `on_pick` after the menu closed.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    actions, anchored, canvas, deferred, div, point, px, size, AnyElement, App, Bounds, ElementId,
    EntityId, FocusHandle, InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _,
    Pixels, Point, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window,
};
use twenty2nd_core::models::measure::TextStyle;
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::{t, Theme};
use twenty2nd_design::Rgba;

use crate::color::hsla;
use crate::kit::icon::icon;
use crate::kit::measure::font_for;
use crate::kit::popover::{popover, BORDER, PAD};
use crate::kit::radius::{RADIUS_MD, RADIUS_SM};

actions!(context_menu, [Up, Down, Confirm, OpenSub, CloseSub, Cancel]);

/// The open menu's key context (inside the popover's, which takes Esc).
pub const CONTEXT: &str = "ContextMenu";
/// A row's height and its text's left / right padding (Rex: 24 pt rows, text 15 pt in).
pub const ROW_H: f32 = 24.0;
pub const ROW_PAD_X: f32 = 10.0;
/// A separator's height and its rule's inset.
pub const SEP_H: f32 = 9.0;
/// The narrowest a menu is.
pub const MIN_W: f32 = 190.0;
/// The gap between a shortcut and its label.
const SHORTCUT_GAP: f32 = 24.0;

pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("enter", Confirm, c),
        KeyBinding::new("space", Confirm, c),
        KeyBinding::new("right", OpenSub, c),
        KeyBinding::new("left", CloseSub, c),
        // Deeper than the popover's Esc: closes the menu wherever the pointer is.
        KeyBinding::new("escape", Cancel, c),
    ]);
}

/// What a pick sends its entry's action to.
pub type OnPick<A> = Rc<dyn Fn(A, &mut Window, &mut App)>;

/// One row of a menu.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry<A> {
    Item(Item<A>),
    Separator,
}

/// A menu entry: its label, its shortcut hint, what it does (`None`: greyed) or its submenu.
#[derive(Debug, Clone, PartialEq)]
pub struct Item<A> {
    pub label: String,
    pub shortcut: Option<String>,
    pub action: Option<A>,
    pub sub: Vec<Entry<A>>,
}

impl<A> Entry<A> {
    /// An entry that runs `action`.
    pub fn item(label: impl Into<String>, action: A) -> Entry<A> {
        Entry::Item(Item {
            label: label.into(),
            shortcut: None,
            action: Some(action),
            sub: Vec::new(),
        })
    }

    /// An entry that runs `action` when `enabled`, greyed otherwise.
    pub fn item_if(label: impl Into<String>, enabled: bool, action: A) -> Entry<A> {
        Entry::Item(Item {
            label: label.into(),
            shortcut: None,
            action: enabled.then_some(action),
            sub: Vec::new(),
        })
    }

    /// An entry that opens `sub` (greyed when `sub` has no entry).
    pub fn submenu(label: impl Into<String>, sub: Vec<Entry<A>>) -> Entry<A> {
        Entry::Item(Item {
            label: label.into(),
            shortcut: None,
            action: None,
            sub,
        })
    }

    /// The same entry with `hint` shown at its right (nothing when empty).
    pub fn shortcut(self, hint: &str) -> Entry<A> {
        match self {
            Entry::Item(mut i) => {
                i.shortcut = (!hint.is_empty()).then(|| hint.to_owned());
                Entry::Item(i)
            }
            s => s,
        }
    }

    /// The entry, unless it is a separator.
    pub fn as_item(&self) -> Option<&Item<A>> {
        match self {
            Entry::Item(i) => Some(i),
            Entry::Separator => None,
        }
    }
}

impl<A> Item<A> {
    /// Runs something or opens a submenu.
    pub fn enabled(&self) -> bool {
        self.action.is_some() || !self.sub.is_empty()
    }
}

/// A menu while it is open.
struct Open<A> {
    at: Point<Pixels>,
    entries: Vec<Entry<A>>,
    /// The highlighted entry (an enabled item's index in `entries`).
    hi: Option<usize>,
    /// The open submenu: its entry's index and its own highlight.
    sub: Option<(usize, Option<usize>)>,
    /// What had the keyboard before the menu opened.
    restore: Option<FocusHandle>,
}

/// An owner's menu across frames: closed, or open at a point with its entries. Cheap to
/// clone (shared state).
pub struct MenuSlot<A> {
    open: Rc<RefCell<Option<Open<A>>>>,
    focus: Rc<RefCell<Option<FocusHandle>>>,
    /// Each row's bounds and the submenu's, as last painted (the submenu hangs off its row;
    /// a press inside the submenu is not outside the menu).
    rows: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
    sub_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The submenu's scroll: a long one (Move to Worktree ›) is capped to the window and
    /// scrolls, keeping the keyboard's row in view.
    sub_scroll: ScrollHandle,
    /// The row last scrolled into view: a frame asks again only when the highlight moved, so
    /// the user's own scrolling is never pulled back to it.
    sub_scrolled: Rc<Cell<Option<usize>>>,
}

impl<A> Clone for MenuSlot<A> {
    fn clone(&self) -> Self {
        MenuSlot {
            open: Rc::clone(&self.open),
            focus: Rc::clone(&self.focus),
            rows: Rc::clone(&self.rows),
            sub_bounds: Rc::clone(&self.sub_bounds),
            sub_scroll: self.sub_scroll.clone(),
            sub_scrolled: Rc::clone(&self.sub_scrolled),
        }
    }
}

impl<A> Default for MenuSlot<A> {
    fn default() -> Self {
        MenuSlot {
            open: Rc::default(),
            focus: Rc::default(),
            rows: Rc::default(),
            sub_bounds: Rc::default(),
            sub_scroll: ScrollHandle::new(),
            sub_scrolled: Rc::default(),
        }
    }
}

/// The next enabled item from `from` in direction `by` (wrapping), or the first / last.
fn step<A>(entries: &[Entry<A>], from: Option<usize>, by: isize) -> Option<usize> {
    let n = entries.len() as isize;
    if n == 0 {
        return None;
    }
    let mut i = match from {
        Some(i) => i as isize,
        None if by > 0 => -1,
        None => n,
    };
    for _ in 0..n {
        i = (i + by).rem_euclid(n);
        if entries[i as usize].as_item().is_some_and(Item::enabled) {
            return Some(i as usize);
        }
    }
    None
}

impl<A: Clone + 'static> MenuSlot<A> {
    /// A menu is open.
    pub fn is_open(&self) -> bool {
        self.open.borrow().is_some()
    }

    /// The open menu's top-level labels (tests and the owner's checks).
    pub fn labels(&self) -> Vec<String> {
        self.open.borrow().as_ref().map_or_else(Vec::new, |o| {
            o.entries
                .iter()
                .filter_map(|e| e.as_item().map(|i| i.label.clone()))
                .collect()
        })
    }

    fn focus_handle(&self, cx: &mut App) -> FocusHandle {
        self.focus
            .borrow_mut()
            .get_or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// Open `entries` at `at` (window coordinates); the menu takes the keyboard. Reopening
    /// keeps the focus that was there before the first menu.
    pub fn open_at(
        &self,
        at: Point<Pixels>,
        entries: Vec<Entry<A>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.focus_handle(cx);
        let restore = match self.open.borrow_mut().take() {
            Some(open) => open.restore,
            None => window.focused(cx).filter(|f| *f != focus),
        };
        *self.open.borrow_mut() = Some(Open {
            at,
            entries,
            hi: None,
            sub: None,
            restore,
        });
        self.sub_bounds.set(None);
        window.focus(&focus, cx);
    }

    /// Close without a choice; the keyboard goes back where it was if the menu still had it.
    pub fn close(&self, window: &mut Window, cx: &mut App) {
        let Some(closed) = self.open.borrow_mut().take() else {
            return;
        };
        self.sub_bounds.set(None);
        let held = self
            .focus
            .borrow()
            .as_ref()
            .is_some_and(|f| f.is_focused(window));
        if held {
            match closed.restore {
                Some(r) => window.focus(&r, cx),
                None => window.blur(cx),
            }
        }
    }

    /// Run `f` on the open menu; true when it changed anything worth a redraw.
    fn update(&self, f: impl FnOnce(&mut Open<A>) -> bool) -> bool {
        self.open.borrow_mut().as_mut().is_some_and(f)
    }

    /// ↑ / ↓: in the open submenu, else in the menu.
    fn key_step(&self, by: isize) -> bool {
        self.update(|o| {
            if let Some((k, hi)) = o.sub {
                let sub = sub_of(&o.entries, k);
                o.sub = Some((k, step(sub, hi, by)));
            } else {
                o.hi = step(&o.entries, o.hi, by);
            }
            true
        })
    }

    /// → (and Enter on a submenu entry): open the highlighted entry's submenu.
    fn open_sub(&self) -> bool {
        self.update(|o| match o.hi {
            Some(i) if !sub_of(&o.entries, i).is_empty() && o.sub.is_none() => {
                o.sub = Some((i, step(sub_of(&o.entries, i), None, 1)));
                true
            }
            _ => false,
        })
    }

    /// ←: close the submenu.
    fn close_sub(&self) -> bool {
        self.update(|o| o.sub.take().is_some())
    }

    /// Enter: the highlighted action (closing the menu first), or open its submenu.
    fn confirm(&self, window: &mut Window, cx: &mut App) -> Option<A> {
        let action = {
            let open = self.open.borrow();
            let o = open.as_ref()?;
            match o.sub {
                Some((k, Some(j))) => sub_of(&o.entries, k)
                    .get(j)
                    .and_then(|e| e.as_item())
                    .and_then(|i| i.action.clone()),
                _ => {
                    o.hi.and_then(|i| o.entries.get(i))
                        .and_then(|e| e.as_item())
                        .and_then(|i| i.action.clone())
                }
            }
        };
        match action {
            Some(a) => {
                self.close(window, cx);
                Some(a)
            }
            None => {
                self.open_sub();
                None
            }
        }
    }

    /// The pointer is over entry `i` of the menu: it is highlighted, its submenu opens (any
    /// other closes).
    fn hover(&self, i: usize) -> bool {
        self.update(|o| {
            let before = (o.hi, o.sub.map(|s| s.0));
            o.hi = Some(i);
            let has_sub = !sub_of(&o.entries, i).is_empty();
            match o.sub {
                Some((k, _)) if k == i => {}
                _ if has_sub => o.sub = Some((i, None)),
                _ => o.sub = None,
            }
            before != (o.hi, o.sub.map(|s| s.0))
        })
    }

    fn hover_sub(&self, j: usize) -> bool {
        self.update(|o| match &mut o.sub {
            Some((_, hi)) if *hi != Some(j) => {
                *hi = Some(j);
                true
            }
            _ => false,
        })
    }

    /// The menu while open: its entries' debug selectors are `{prefix}:{label}`; a pick
    /// closes it, then sends the entry's action to `on_pick`.
    pub fn render(
        &self,
        prefix: &'static str,
        on_pick: OnPick<A>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let (at, entries, hi, sub) = {
            let open = self.open.borrow();
            let o = open.as_ref()?;
            (o.at, o.entries.clone(), o.hi, o.sub)
        };
        let theme = t();
        let view = window.current_view();
        let focus = self.focus_handle(cx);
        self.rows.borrow_mut().resize(entries.len(), None);
        let notify = move |changed: bool, cx: &mut App| {
            if changed {
                cx.notify(view);
            }
        };
        let rows = entries.iter().enumerate().map(|(i, e)| {
            let Entry::Item(item) = e else {
                return separator(theme).into_any_element();
            };
            let slot = self.clone();
            let pick = Rc::clone(&on_pick);
            let hover = self.clone();
            let cell = Rc::clone(&self.rows);
            let has_sub = !item.sub.is_empty();
            let action = item.action.clone();
            row(
                prefix,
                item,
                hi == Some(i),
                has_sub,
                ElementId::NamedInteger(prefix.into(), i as u64),
                theme,
            )
            .on_mouse_move(move |_, _, cx| notify(hover.hover(i), cx))
            .on_click(move |_, window, cx| {
                if let Some(a) = action.clone() {
                    slot.close(window, cx);
                    pick(a, window, cx);
                } else if has_sub {
                    slot.hover(i);
                }
                cx.notify(view);
            })
            .child(
                canvas(
                    move |b, _, _| {
                        if let Some(r) = cell.borrow_mut().get_mut(i) {
                            *r = Some(b);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
        });
        let (up, down, enter, open_sub, close_sub) = (
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
        );
        let pick = Rc::clone(&on_pick);
        let cancel = self.clone();
        let content = div()
            .key_context(CONTEXT)
            .track_focus(&focus)
            .debug_selector(move || format!("{prefix}-menu"))
            .on_action(move |_: &Up, _, cx| notify(up.key_step(-1), cx))
            .on_action(move |_: &Down, _, cx| notify(down.key_step(1), cx))
            .on_action(move |_: &OpenSub, _, cx| notify(open_sub.open_sub(), cx))
            .on_action(move |_: &CloseSub, _, cx| notify(close_sub.close_sub(), cx))
            .on_action(move |_: &Cancel, window, cx| {
                cancel.close(window, cx);
                cx.notify(view);
            })
            .on_action(move |_: &Confirm, window, cx| {
                if let Some(a) = enter.confirm(window, cx) {
                    pick(a, window, cx);
                }
                cx.notify(view);
            })
            .p(px(PAD))
            .min_w(px(MIN_W))
            .flex()
            .flex_col()
            .children(rows);
        let dismiss = self.clone();
        let sub_bounds = Rc::clone(&self.sub_bounds);
        let menu = popover(Bounds::new(at, size(px(0.), px(0.))), content)
            .on_dismiss(move |window, cx| {
                // A press in the submenu is not outside the menu.
                let p = window.mouse_position();
                if sub_bounds.get().is_some_and(|b| b.contains(&p)) {
                    return;
                }
                dismiss.close(window, cx);
                cx.notify(view);
            })
            .into_any_element();
        let sub_el = sub.and_then(|(k, sub_hi)| {
            let anchor = self.rows.borrow().get(k).copied().flatten()?;
            let entries = sub_of(&entries, k).to_vec();
            let max_h = window.viewport_size().height - px(16.);
            Some(self.render_sub(prefix, &entries, sub_hi, (anchor, max_h), &on_pick, view))
        });
        if sub_el.is_none() {
            self.sub_bounds.set(None);
            self.sub_scrolled.set(None);
        }
        Some(div().child(menu).children(sub_el).into_any_element())
    }

    /// The open submenu, cascading from the right edge of its row `anchor`.
    fn render_sub(
        &self,
        prefix: &'static str,
        entries: &[Entry<A>],
        hi: Option<usize>,
        // The row it hangs off, and the tallest it may be (the window's height, less margins).
        (anchor, max_h): (Bounds<Pixels>, Pixels),
        on_pick: &OnPick<A>,
        view: EntityId,
    ) -> AnyElement {
        let theme = t();
        // A newly highlighted row (keyboard or pointer) is scrolled into view once: one child
        // per entry, separators included, so `j` is the child index.
        if hi != self.sub_scrolled.replace(hi) {
            if let Some(j) = hi {
                self.sub_scroll.scroll_to_item(j);
            }
        }
        let rows = entries.iter().enumerate().map(|(j, e)| {
            let Entry::Item(item) = e else {
                return separator(theme).into_any_element();
            };
            let slot = self.clone();
            let hover = self.clone();
            let pick = Rc::clone(on_pick);
            let action = item.action.clone();
            row(
                prefix,
                item,
                hi == Some(j),
                false,
                ElementId::NamedInteger(format!("{prefix}-sub").into(), j as u64),
                theme,
            )
            .on_mouse_move(move |_, _, cx| {
                if hover.hover_sub(j) {
                    cx.notify(view);
                }
            })
            .on_click(move |_, window, cx| {
                if let Some(a) = action.clone() {
                    slot.close(window, cx);
                    pick(a, window, cx);
                    cx.notify(view);
                }
            })
            .into_any_element()
        });
        let bounds = Rc::clone(&self.sub_bounds);
        let panel = div()
            .debug_selector(move || format!("{prefix}-submenu"))
            .occlude()
            .relative()
            .p(px(PAD))
            .min_w(px(MIN_W))
            .flex()
            .flex_col()
            .rounded(px(RADIUS_MD))
            .bg(hsla(theme.card))
            .border_1()
            .border_color(hsla(theme.rule))
            .shadow_lg()
            .child(
                div()
                    .id(format!("{prefix}-submenu-rows"))
                    .max_h(max_h - px(2. * (PAD + BORDER)))
                    .overflow_y_scroll()
                    .track_scroll(&self.sub_scroll)
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .child(
                canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            );
        let at = point(
            anchor.right() + px(PAD + BORDER),
            anchor.top() - px(PAD + BORDER),
        );
        deferred(
            anchored()
                .position(at)
                .snap_to_window_with_margin(px(8.))
                .child(panel),
        )
        .priority(3)
        .into_any_element()
    }
}

/// Entry `k`'s submenu (empty for a separator or a plain entry).
fn sub_of<A>(entries: &[Entry<A>], k: usize) -> &[Entry<A>] {
    entries
        .get(k)
        .and_then(Entry::as_item)
        .map_or(&[], |i| i.sub.as_slice())
}

/// The menu's colours in `theme` (the contrast pairs read them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuColors {
    pub bg: Rgba,
    pub text: Rgba,
    pub shortcut: Rgba,
    pub disabled: Rgba,
    /// The highlighted row (Rex: the accent fill, its text in the accent's ink).
    pub hi: Rgba,
    pub hi_text: Rgba,
    pub rule: Rgba,
}

impl MenuColors {
    pub fn of(theme: &Theme) -> MenuColors {
        MenuColors {
            bg: theme.card,
            text: theme.fg,
            shortcut: theme.dim,
            disabled: theme.faint,
            hi: theme.accent,
            hi_text: theme.ink_on(theme.accent),
            rule: theme.rule,
        }
    }
}

/// The menu's text/background pairs for `palette::contrast_pairs`.
pub fn contrast_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    let c = MenuColors::of(theme);
    vec![
        ("menu entry", c.text, c.bg),
        ("menu shortcut", c.shortcut, c.bg),
        ("menu entry greyed", c.disabled, c.bg),
        ("menu entry highlighted", c.hi_text, c.hi),
    ]
}

/// A separator: a hairline across the menu.
fn separator(theme: &Theme) -> gpui::Div {
    let c = MenuColors::of(theme);
    div()
        .flex_none()
        .h(px(SEP_H))
        .px(px(ROW_PAD_X))
        .flex()
        .items_center()
        .child(div().w_full().h(px(1.)).bg(hsla(c.rule)))
}

/// One entry: the label, the shortcut (or the submenu's `›`) at the right.
fn row<A>(
    prefix: &'static str,
    item: &Item<A>,
    hi: bool,
    has_sub: bool,
    id: ElementId,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let c = MenuColors::of(theme);
    let enabled = item.enabled();
    let (text, dim) = match (enabled, hi) {
        (false, _) => (c.disabled, c.disabled),
        (true, true) => (c.hi_text, c.hi_text),
        (true, false) => (c.text, c.shortcut),
    };
    let (font, size) = font_for(TextStyle::Side);
    let label = item.label.clone();
    let selector = format!("{prefix}:{label}");
    div()
        .id(id)
        .debug_selector(move || selector.clone())
        .relative()
        .flex_none()
        .h(px(ROW_H))
        .px(px(ROW_PAD_X))
        .rounded(px(RADIUS_SM))
        .flex()
        .items_center()
        .font(font)
        .text_size(px(size))
        .text_color(hsla(text))
        .when(hi && enabled, |d| d.bg(hsla(c.hi)))
        .when(enabled, |d| d.cursor_pointer())
        .child(
            div()
                .flex_1()
                .whitespace_nowrap()
                .child(SharedString::from(label)),
        )
        .when_some(item.shortcut.clone(), |d, s| {
            d.child(
                div()
                    .flex_none()
                    .ml(px(SHORTCUT_GAP))
                    .whitespace_nowrap()
                    .text_color(hsla(dim))
                    .child(s),
            )
        })
        .when(has_sub, |d| {
            d.child(div().flex_none().ml(px(SHORTCUT_GAP)).child(icon(
                Icon::ChevronRight,
                12.0,
                hsla(dim),
            )))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::{contrast, dark, light};

    #[test]
    fn step_skips_separators_and_greyed_entries_and_wraps() {
        let e: Vec<Entry<u8>> = vec![
            Entry::item("a", 1),
            Entry::Separator,
            Entry::item_if("b", false, 2),
            Entry::item("c", 3),
        ];
        assert_eq!(step(&e, None, 1), Some(0));
        assert_eq!(step(&e, Some(0), 1), Some(3));
        assert_eq!(step(&e, Some(3), 1), Some(0));
        assert_eq!(step(&e, None, -1), Some(3));
        assert_eq!(step(&e, Some(0), -1), Some(3));
        let none: Vec<Entry<u8>> = vec![Entry::Separator, Entry::item_if("x", false, 0)];
        assert_eq!(step(&none, None, 1), None);
    }

    #[test]
    fn a_submenu_entry_is_enabled_only_with_entries() {
        let empty: Entry<u8> = Entry::submenu("Move", vec![]);
        assert!(!empty.as_item().unwrap().enabled());
        let full = Entry::submenu("Move", vec![Entry::item("x", 1u8)]);
        assert!(full.as_item().unwrap().enabled());
        assert_eq!(
            Entry::item("Close", 1u8)
                .shortcut("⌘W")
                .as_item()
                .unwrap()
                .shortcut,
            Some("⌘W".into())
        );
        assert_eq!(
            Entry::item("Close", 1u8)
                .shortcut("")
                .as_item()
                .unwrap()
                .shortcut,
            None
        );
    }

    #[test]
    fn menu_pairs_meet_4_5() {
        for theme in [dark(), light()] {
            for (name, fg, bg) in contrast_pairs(theme) {
                let r = contrast(fg, bg);
                assert!(r >= 4.5, "{} {name}: {r:.2}", theme.name);
            }
        }
    }
}

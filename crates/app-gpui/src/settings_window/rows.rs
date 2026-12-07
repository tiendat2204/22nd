//! The row kit every Settings page draws with (egui's `settings_window/rows.rs`, the mockup's
//! `.card` / `.rw`): section titles, cards, and one kind of row per control.
//!
//! Every row has a `label` (what search matches) and an optional `sub` line. A row whose label
//! does not match the search draws nothing; a card none of whose rows shows draws nothing, and
//! its section title goes with it. Rows are at least 42 high with a `rule2` line between them.
//!
//! Debug selectors (tests): a row is `row-{slug}`, its toggle `{slug}-toggle`, its segments
//! `{slug}-seg-{i}`, its dropdown `{slug}-dd-trigger` / `{slug}-dd-opt-{i}`, its buttons
//! `{slug}-btn-{i}`, where `slug` is the label lowercased with non-alphanumerics as `-`.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, AppContext as _, Context, ElementId, Entity, FontWeight,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window,
};
use twenty2nd_design::theme::t;

use crate::color::hsla;
use crate::kit::dropdown::{Dropdown, Selected};
use crate::kit::radius::{RADIUS_MD, RADIUS_SM};
use crate::kit::{segmented, toggle};

pub use twenty2nd_core::settings_nav::{matches, normalize};

/// A row's least height.
pub const ROW_MIN_H: f32 = 42.0;
/// Space inside a row: left and right, and above and below its text.
pub const PAD_X: f32 = 14.0;
pub const PAD_Y: f32 = 10.0;
/// Between the text column and the control.
pub const GAP: f32 = 12.0;
/// Card corner radius (the rounded language: card 10).
pub const CARD_RADIUS: f32 = RADIUS_MD;
/// Buttons: 7.
pub const BUTTON_RADIUS: f32 = RADIUS_SM;
/// Space above a section title, and between it and its card.
pub const SECTION_TOP: f32 = 14.0;
pub const SECTION_BELOW: f32 = 8.0;
/// Between two cards with no title between them.
pub const CARD_GAP: f32 = 12.0;

pub const LABEL_SIZE: f32 = 13.0;
pub const SUB_SIZE: f32 = 11.5;
pub const CONTROL_SIZE: f32 = 12.5;

/// `label` as a debug-selector stem: lowercase, non-alphanumerics as `-`.
pub fn slug(label: &str) -> String {
    label
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// A section title waiting for its card.
struct Section {
    title: SharedString,
    sub: Option<SharedString>,
    mark: Option<SharedString>,
}

/// The search as the rows see it, what they did with it in this pass, and the page built so
/// far.
#[derive(Default)]
pub struct Rows {
    /// The search, trimmed and lowercased.
    pub query: String,
    /// Every label asked about this pass, shown or not.
    pub recorded: Vec<&'static str>,
    /// Rows shown this pass.
    pub hits: usize,
    section: Option<Section>,
    cards: usize,
    out: Vec<AnyElement>,
}

impl Rows {
    pub fn new(query: &str) -> Rows {
        Rows {
            query: normalize(query),
            ..Default::default()
        }
    }

    /// Record `label`; true when it shows (no search, or the label contains it).
    pub fn shows(&mut self, label: &'static str) -> bool {
        self.recorded.push(label);
        let shown = matches(&self.query, label);
        if shown {
            self.hits += 1;
        }
        shown
    }

    /// Cards drawn so far.
    pub fn cards(&self) -> usize {
        self.cards
    }

    /// Add a free element to the page (outside any card).
    pub fn push(&mut self, e: impl IntoElement) {
        self.out.push(e.into_any_element());
    }

    /// The page's elements, in order.
    pub fn into_elements(self) -> Vec<AnyElement> {
        self.out
    }
}

/// A section title over the next card; it shows only when that card does.
pub fn section(rows: &mut Rows, title: &str) {
    rows.section = Some(Section {
        title: SharedString::from(title.to_owned()),
        sub: None,
        mark: None,
    });
}

/// A section title with a faint note after it.
pub fn section_sub(rows: &mut Rows, title: &str, sub: &str) {
    section(rows, title);
    if let Some(s) = &mut rows.section {
        s.sub = Some(SharedString::from(sub.to_owned()));
    }
}

/// A section title followed by `mark` in `accent_text` (the Themes page's "· in use").
pub fn section_marked(rows: &mut Rows, title: &str, mark: Option<&str>) {
    section(rows, title);
    if let Some(s) = &mut rows.section {
        s.mark = mark.map(|m| SharedString::from(m.to_owned()));
    }
}

/// The rows of one card.
#[derive(Default)]
pub struct Card {
    rows: Vec<AnyElement>,
}

impl Card {
    /// Add a row (`None`: hidden by the search).
    pub fn push(&mut self, row: Option<AnyElement>) {
        if let Some(r) = row {
            self.rows.push(r);
        }
    }
}

/// A card around the rows `body` adds, with rules between them. Adds nothing (and takes no
/// room) when none of its rows shows.
pub fn card(rows: &mut Rows, body: impl FnOnce(&mut Rows, &mut Card)) {
    let title = rows.section.take();
    let mut c = Card::default();
    body(rows, &mut c);
    if c.rows.is_empty() {
        return;
    }
    let theme = t();
    let first = rows.cards == 0;
    rows.cards += 1;
    let mut wrap = div().flex().flex_col();
    match title {
        Some(s) => {
            // G9b: the mark has a selector (`section-mark-{slug}`) for the tests.
            let mark_selector = format!("section-mark-{}", slug(&s.title));
            wrap = wrap.child(
                div()
                    .pt(px(SECTION_TOP))
                    .pb(px(SECTION_BELOW))
                    .px(px(4.))
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .child(
                                div()
                                    .text_size(px(LABEL_SIZE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(hsla(theme.fg))
                                    .child(s.title),
                            )
                            .children(s.mark.map(|m| {
                                div()
                                    .debug_selector(move || mark_selector)
                                    .text_size(px(LABEL_SIZE))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(hsla(theme.accent_text))
                                    .child(m)
                            })),
                    )
                    .children(s.sub.map(|sub| {
                        div()
                            .text_size(px(SUB_SIZE))
                            .text_color(hsla(theme.faint))
                            .child(sub)
                    })),
            );
        }
        None if !first => wrap = wrap.pt(px(CARD_GAP)),
        None => {}
    }
    let rule = hsla(theme.rule2);
    let mut body = div()
        .flex()
        .flex_col()
        .rounded(px(CARD_RADIUS))
        .bg(hsla(theme.card))
        .border_1()
        .border_color(rule)
        .overflow_hidden();
    for (i, r) in c.rows.into_iter().enumerate() {
        body = body.child(
            div()
                .when(i > 0, |d| d.border_t_1().border_color(rule))
                .child(r),
        );
    }
    rows.out.push(wrap.child(body).into_any_element());
}

/// One shown row: the label (and sub line) on the left, wrapping before `control`, which sits
/// right-aligned and centred on the row's height.
pub fn row(
    label: &'static str,
    title: SharedString,
    sub: Option<SharedString>,
    control: impl IntoElement,
) -> AnyElement {
    let theme = t();
    let selector = format!("row-{}", slug(label));
    div()
        .debug_selector(move || selector)
        .min_h(px(ROW_MIN_H))
        .px(px(PAD_X))
        .py(px(PAD_Y))
        .flex()
        .items_center()
        .gap(px(GAP))
        .child(
            div()
                .flex_1()
                .min_w(px(40.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(LABEL_SIZE))
                        .text_color(hsla(theme.fg))
                        .child(title),
                )
                .children(sub.map(|s| {
                    div()
                        .text_size(px(SUB_SIZE))
                        .text_color(hsla(theme.faint))
                        .child(s)
                })),
        )
        .child(div().flex_none().flex().items_center().child(control))
        .into_any_element()
}

fn shared(s: Option<&str>) -> Option<SharedString> {
    s.map(|s| SharedString::from(s.to_owned()))
}

/// A switch; `on_toggle` gets the new value.
pub fn toggle_row(
    rows: &mut Rows,
    label: &'static str,
    sub: Option<&str>,
    value: bool,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Option<AnyElement> {
    if !rows.shows(label) {
        return None;
    }
    let s = slug(label);
    let selector = format!("{s}-toggle");
    let control = div().debug_selector(move || selector).child(toggle(
        ElementId::Name(format!("{s}-toggle").into()),
        value,
        on_toggle,
    ));
    Some(row(label, label.into(), shared(sub), control))
}

/// A segmented control; `on_select` gets the picked option.
pub fn segmented_row<T: Clone + PartialEq + 'static>(
    rows: &mut Rows,
    label: &'static str,
    sub: Option<&str>,
    value: T,
    options: &[(T, &str)],
    on_select: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Option<AnyElement> {
    if !rows.shows(label) {
        return None;
    }
    let options: Vec<(T, SharedString)> = options
        .iter()
        .map(|(v, s)| (v.clone(), SharedString::from((*s).to_owned())))
        .collect();
    let control = segmented(format!("{}-seg", slug(label)), &options, &value, on_select);
    Some(row(label, label.into(), shared(sub), control))
}

/// A dropdown made by `make` (only when the row shows): see [`Dropdowns::get`].
pub fn dropdown_row(
    rows: &mut Rows,
    label: &'static str,
    sub: Option<&str>,
    make: impl FnOnce() -> Entity<Dropdown<usize>>,
) -> Option<AnyElement> {
    if !rows.shows(label) {
        return None;
    }
    Some(row(label, label.into(), shared(sub), make()))
}

/// How a [`button_row`] button looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Accent fill.
    Primary,
    /// `surface` fill.
    Plain,
    /// `surface` fill, `dim` text, no hover and no click (a check already running).
    Disabled,
}

/// A row of buttons whose drawn `title` may differ from its search `label` (the update card:
/// "22nd is up to date" is found by searching "Updates"). `on_click` gets the button's index.
pub fn button_row(
    rows: &mut Rows,
    label: &'static str,
    title: &str,
    sub: Option<&str>,
    buttons: &[(&str, ButtonKind)],
    on_click: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Option<AnyElement> {
    if !rows.shows(label) {
        return None;
    }
    let theme = t();
    let s = slug(label);
    let on_click = Rc::new(on_click);
    let mut control = div().flex().gap(px(8.));
    for (i, (text, kind)) in buttons.iter().enumerate() {
        let (fill, hover) = match kind {
            ButtonKind::Primary => (theme.accent, theme.primary_hover),
            ButtonKind::Plain => (theme.surface, theme.secondary_hover),
            ButtonKind::Disabled => (theme.surface, theme.surface),
        };
        let ink = if *kind == ButtonKind::Disabled {
            theme.dim
        } else {
            theme.ink_on(fill)
        };
        let id = format!("{s}-btn-{i}");
        let selector = id.clone();
        let mut b = div()
            .id(ElementId::Name(id.into()))
            .debug_selector(move || selector)
            .h(px(26.))
            .px(px(12.))
            .rounded(px(BUTTON_RADIUS))
            .flex()
            .items_center()
            .bg(hsla(fill))
            .text_size(px(CONTROL_SIZE))
            .text_color(hsla(ink))
            .child(SharedString::from((*text).to_owned()));
        if *kind != ButtonKind::Disabled {
            let f = Rc::clone(&on_click);
            let hover = hsla(hover);
            b = b
                .cursor_pointer()
                .hover(move |st| st.bg(hover))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| f(i, window, cx));
        }
        control = control.child(b);
    }
    Some(row(
        label,
        SharedString::from(title.to_owned()),
        shared(sub),
        control,
    ))
}

/// A read-only value on the right, in `dim`, cut with `…` when long; a click on the row runs
/// `on_click` when given (the data folder reveals itself).
pub fn info_row(
    rows: &mut Rows,
    label: &'static str,
    sub: Option<&str>,
    value: &str,
    on_click: Option<OnClick>,
) -> Option<AnyElement> {
    if !rows.shows(label) {
        return None;
    }
    let theme = t();
    let value = div()
        .max_w(px(320.))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(px(LABEL_SIZE))
        .text_color(hsla(theme.dim))
        .child(SharedString::from(value.to_owned()));
    let r = row(label, label.into(), shared(sub), value);
    Some(match on_click {
        Some(f) => div()
            .id(ElementId::Name(format!("{}-info", slug(label)).into()))
            .cursor_pointer()
            .on_click(move |_, window, cx| f(window, cx))
            .child(r)
            .into_any_element(),
        None => r,
    })
}

/// A free-form row (the icon tiles): `body` in the card's width inside the row padding.
pub fn block(
    rows: &mut Rows,
    label: &'static str,
    body: impl FnOnce() -> AnyElement,
) -> Option<AnyElement> {
    if !rows.shows(label) {
        return None;
    }
    let selector = format!("row-{}", slug(label));
    Some(
        div()
            .debug_selector(move || selector)
            .px(px(PAD_X))
            .py(px(PAD_Y))
            .child(body())
            .into_any_element(),
    )
}

/// What a click on an info row does.
pub type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a dropdown row does with a picked entry index.
pub type Apply = Rc<dyn Fn(usize, &mut App)>;

struct Slot {
    dropdown: Entity<Dropdown<usize>>,
    labels: Vec<SharedString>,
    apply: Rc<std::cell::RefCell<Apply>>,
    _sub: Subscription,
}

/// The view's dropdown entities, one per row label, kept across frames (a dropdown holds its
/// open state and focus).
#[derive(Default)]
pub struct Dropdowns {
    slots: HashMap<&'static str, Slot>,
}

impl Dropdowns {
    /// The dropdown of row `label`, showing entry `selected` of `labels`; picking an entry runs
    /// `apply` with its index. Made again when its entries change.
    pub fn get<V: 'static>(
        &mut self,
        label: &'static str,
        labels: Vec<SharedString>,
        selected: usize,
        apply: Apply,
        cx: &mut Context<V>,
    ) -> Entity<Dropdown<usize>> {
        if let Some(slot) = self.slots.get(label).filter(|s| s.labels == labels) {
            *slot.apply.borrow_mut() = apply;
            let dd = slot.dropdown.clone();
            if *dd.read(cx).value() != selected {
                dd.update(cx, |d, cx| d.set_value(&selected, cx));
            }
            return dd;
        }
        let options: Vec<(usize, SharedString)> = labels.iter().cloned().enumerate().collect();
        let id = format!("{}-dd", slug(label));
        let dropdown = cx.new(|cx| Dropdown::new(id, options, selected, cx));
        let apply = Rc::new(std::cell::RefCell::new(apply));
        let a = Rc::clone(&apply);
        let sub = cx.subscribe(&dropdown, move |_, _, ev: &Selected<usize>, cx| {
            let f = a.borrow().clone();
            f(ev.0, cx);
        });
        self.slots.insert(
            label,
            Slot {
                dropdown: dropdown.clone(),
                labels,
                apply,
                _sub: sub,
            },
        );
        dropdown
    }

    /// Any dropdown's list is open.
    pub fn any_open(&self, cx: &App) -> bool {
        self.slots.values().any(|s| s.dropdown.read(cx).is_open())
    }

    /// Close every open list (their focus goes back).
    pub fn close_all(&self, window: &mut Window, cx: &mut App) {
        for s in self.slots.values() {
            s.dropdown.update(cx, |d, cx| d.close(window, cx));
        }
    }
}

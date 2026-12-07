//! The ⚙ popover, "Accounts & quota" (egui's `quota_popover.rs`): one section per installed
//! provider with its active login (a click opens the account picker inline) and every window
//! of that login as a full-width bar with its time to reset, then "Manage accounts" and
//! "Open Settings". Texts, geometry and what a section shows come from core
//! (`accounts::quota::popover`, `accounts::view`); [`model`] gathers them, the entity draws.
//!
//! - It takes the keyboard while open (the `Popover` key context), so typing never reaches a
//!   terminal; the focus goes back where it was when it closes.
//! - The first Esc folds an open picker, the next closes the popover; an outside click closes
//!   it (a click on the anchor is left to the anchor, which toggles it).
//! - The provider sections scroll inside the room between the anchor and the window's edge.
//! - Open and idle, it redraws once a minute ("refreshed …", "resets in …" move), never more.
//!
//! Account actions (a picked login, a refresh) go to the owner as [`PopoverEvent`]s at once;
//! it runs them on its panel in its subscription. The picker's fold / unfold is view state:
//! handlers queue it and it lands at the next [`QuotaPopover::render_with`]. Every handler and
//! the minute tick notify the view that drew the popover (`window.current_view()`), so a
//! `.cached()` owner that does not observe the entity still redraws.

use std::time::SystemTime;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, Bounds, Context, EntityId, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, WeakEntity, Window,
};
use twenty2nd_accounts::{Selection, Tool};
use twenty2nd_core::accounts::panel::AccountsPanel;
use twenty2nd_core::accounts::quota::popover::{
    self as texts, percent, section_bars, sections_height, tool_name, BAR_H, BAR_ROW_H, BTN_H,
    BUSY_H, GAP, HEAD_H, LABEL_H, LOGO, MARGIN, PAD, PCT_W, TICK, TOP_H, UPDATE_H, WIDTH,
};
use twenty2nd_core::accounts::quota::{refreshed_text, reset_text, ProviderUsage};
use twenty2nd_core::accounts::view::{
    account_badge, picker_rows, row_name, selected_label, AccountAction, ToolState, PICKER_NAME_X,
    PICKER_PAD, PICKER_ROW_H,
};
use twenty2nd_core::models::measure::{fit_width, Measure, TextStyle};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::logos::Logo;
use twenty2nd_design::status::BadgeKind;
use twenty2nd_design::theme::{t, Theme};
use twenty2nd_design::Rgba;

use crate::badge::{badge, badge_width};
use crate::color::hsla;
use crate::kit::icon;
use crate::kit::logo::logo;
use crate::kit::measure::{font_for, GpuiMeasure};
use crate::kit::popover::{popover, Dismiss};
use crate::kit::radius::RADIUS_SM;
use crate::status_line::bar;

/// What the owner runs. The buttons close the popover first; Refresh and Act keep it open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopoverEvent {
    /// "Manage accounts": Settings on its Accounts page.
    Manage,
    /// "Details" on the update row: Settings on its General page.
    OpenGeneral,
    /// "Open Settings": Settings on its last page.
    OpenSettings,
    /// The refresh button: the owner runs `panel.act(AccountAction::Refresh)` (fresh quota
    /// and login states).
    Refresh,
    /// An account action from the picker (a login picked): the owner runs `panel.act(a)`.
    Act(AccountAction),
}

/// One window of a section as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct BarRow {
    pub label: String,
    /// Time to reset; empty when unknown.
    pub reset: String,
    pub pct: Option<u8>,
    /// `42%`, or `—` when unknown.
    pub percent: String,
    /// The level colour, or `faint` for `—`.
    pub color: Rgba,
}

/// One row of an open picker.
#[derive(Debug, Clone, PartialEq)]
pub struct PickRow {
    pub name: String,
    /// The detail after the name (`system` only: the shared folder).
    pub detail: String,
    pub selected: bool,
    pub select: Selection,
    pub badge: BadgeKind<'static>,
}

/// One provider section.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub tool: Tool,
    pub name: &'static str,
    /// The active login.
    pub who: String,
    /// The active login is a 22nd account (shown in `fg`; the system login in `dim`).
    pub account: bool,
    /// The picker can open (accounts work here).
    pub pickable: bool,
    /// Its picker rows, when open.
    pub picker: Option<Vec<PickRow>>,
    pub bars: Vec<BarRow>,
}

/// Everything the popover draws, from the panel and the quota (also what tests read).
#[derive(Debug, Clone, PartialEq)]
pub struct PopoverModel {
    pub refreshed: String,
    pub update: Option<String>,
    pub busy: Option<String>,
    pub sections: Vec<Section>,
}

impl PopoverModel {
    pub fn section(&self, tool: Tool) -> Option<&Section> {
        self.sections.iter().find(|s| s.tool == tool)
    }
}

fn bar_row(b: &twenty2nd_core::accounts::quota::Bar, now: SystemTime) -> BarRow {
    let (percent, color) = percent(b.pct);
    BarRow {
        label: b.label.clone(),
        reset: reset_text(b.resets_at, now),
        pct: b.pct,
        percent,
        color,
    }
}

fn pick_rows(state: &ToolState) -> Vec<PickRow> {
    picker_rows(state)
        .into_iter()
        .map(|row| {
            let badge = match &row.select {
                Selection::System => BadgeKind::System,
                Selection::Account(id) => account_badge(state.statuses.get(id)),
            };
            PickRow {
                name: format!("{}{}", if row.selected { "▸ " } else { "" }, row_name(&row)),
                detail: if row.select == Selection::System {
                    row.detail.clone()
                } else {
                    String::new()
                },
                selected: row.selected,
                select: row.select,
                badge,
            }
        })
        .collect()
}

/// What the popover shows for `panel` with `usage` (the active accounts' quota).
pub fn model(
    panel: &AccountsPanel,
    usage: &[ProviderUsage],
    update: Option<&str>,
    now: SystemTime,
) -> PopoverModel {
    let pickable = panel.can_pick();
    let sections = panel
        .states()
        .into_iter()
        .filter(|s| s.installed)
        .map(|state| {
            let u = usage.iter().find(|u| u.tool == state.tool);
            Section {
                tool: state.tool,
                name: tool_name(state.tool),
                who: selected_label(&state),
                account: state.selection != Selection::System,
                pickable,
                picker: (pickable && panel.picker_open(state.tool)).then(|| pick_rows(&state)),
                bars: section_bars(u).iter().map(|b| bar_row(b, now)).collect(),
            }
        })
        .collect();
    PopoverModel {
        refreshed: refreshed_text(panel.quota_updated(), now),
        update: update.map(texts::update_text),
        busy: panel.busy().map(str::to_owned),
        sections,
    }
}

/// A queued panel change.
#[derive(Debug, Clone, PartialEq)]
enum Op {
    TogglePicker(Tool),
    ClosePicker,
}

/// The ⚙ popover's state; draw it with [`QuotaPopover::render_with`].
pub struct QuotaPopover {
    open: bool,
    anchor: Bounds<Pixels>,
    focus: FocusHandle,
    /// The popover should take the focus (it just opened).
    take_focus: bool,
    /// Where the focus goes back to when it closes.
    restore: Option<FocusHandle>,
    restore_pending: bool,
    pending: Vec<Op>,
    /// The picker open in the last frame.
    picker: Option<Tool>,
    scroll: ScrollHandle,
    tick: Option<Task<()>>,
    last: Option<PopoverModel>,
    /// The view that drew the popover last: notified after every change.
    host: Option<EntityId>,
}

impl EventEmitter<PopoverEvent> for QuotaPopover {}

impl QuotaPopover {
    pub fn new(cx: &mut Context<Self>) -> QuotaPopover {
        QuotaPopover {
            open: false,
            anchor: Bounds::default(),
            focus: cx.focus_handle(),
            take_focus: false,
            restore: None,
            restore_pending: false,
            pending: Vec::new(),
            picker: None,
            scroll: ScrollHandle::new(),
            tick: None,
            last: None,
            host: None,
        }
    }

    /// Open under (or above) `anchor`, window coordinates: the ⚙ button.
    pub fn open(&mut self, anchor: Bounds<Pixels>) {
        self.anchor = anchor;
        if !self.open {
            self.open = true;
            self.take_focus = true;
        }
    }

    /// Close and fold the picker, so it opens collapsed next time.
    pub fn close(&mut self) {
        if self.open {
            self.open = false;
            self.take_focus = false;
            self.restore_pending = true;
            self.pending.push(Op::ClosePicker);
        }
        self.tick = None;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Open when closed, close when open; `true` when now open.
    pub fn toggle(&mut self, anchor: Bounds<Pixels>) -> bool {
        if self.open {
            self.close();
        } else {
            self.open(anchor);
        }
        self.open
    }

    /// The model drawn last (while open).
    pub fn last_model(&self) -> Option<&PopoverModel> {
        self.last.as_ref().filter(|_| self.open)
    }

    /// The provider sections' scroll state.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Redraw: this entity and the view that draws it (which may be cached and not observe
    /// this entity).
    fn poke(&self, cx: &mut Context<Self>) {
        cx.notify();
        if let Some(host) = self.host {
            let app: &mut App = cx;
            app.notify(host);
        }
    }

    /// Run the queued panel changes.
    fn apply(&mut self, panel: &mut AccountsPanel) {
        for op in std::mem::take(&mut self.pending) {
            match op {
                Op::TogglePicker(tool) => panel.toggle_picker(tool),
                Op::ClosePicker => {
                    panel.close_picker();
                }
            }
        }
    }

    /// Esc: fold the open picker first, then close.
    fn escape(&mut self, cx: &mut Context<Self>) {
        if self.picker.is_some() {
            self.picker = None;
            self.pending.push(Op::ClosePicker);
        } else {
            self.close();
        }
        self.poke(cx);
    }

    /// Run what `panel` was asked, then the popover (an empty element while closed). The
    /// popover closes when an accounts band opens.
    pub fn render_with(
        &mut self,
        panel: &mut AccountsPanel,
        usage: &[ProviderUsage],
        update: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.host = Some(window.current_view());
        self.apply(panel);
        if self.open && panel.has_dialog() {
            self.close();
            self.apply(panel);
        }
        if self.restore_pending {
            self.restore_pending = false;
            let back = self.restore.take();
            let mine = self.focus.clone();
            window.defer(cx, move |window, cx| {
                // Only if the focus is still the popover's (a click elsewhere moved it).
                if mine.is_focused(window) || window.focused(cx).is_none() {
                    if let Some(back) = back {
                        window.focus(&back, cx);
                    } else {
                        window.blur(cx);
                    }
                }
            });
        }
        if !self.open {
            self.last = None;
            self.picker = None;
            return div().into_any_element();
        }
        if self.take_focus {
            self.take_focus = false;
            self.restore = window.focused(cx).filter(|f| f != &self.focus);
            let mine = self.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&mine, cx));
        }
        if self.tick.is_none() {
            self.tick = Some(cx.spawn(async move |this: WeakEntity<Self>, cx| loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |p, cx| p.poke(cx)).is_err() {
                    break;
                }
            }));
        }
        let m = model(panel, usage, update, SystemTime::now());
        self.picker = m
            .sections
            .iter()
            .find(|s| s.picker.is_some())
            .map(|s| s.tool);
        let el = self.draw(&m, window, cx);
        self.last = Some(m);
        el
    }

    fn draw(&self, m: &PopoverModel, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = t();
        let this = cx.entity().downgrade();
        // The room beside the anchor, on the side the popover opens to.
        let window_h = f32::from(window.viewport_size().height);
        let above = f32::from(self.anchor.top()) - GAP - MARGIN;
        let below = window_h - f32::from(self.anchor.bottom()) - GAP - MARGIN;
        let room = above.max(below);
        let sections_h = sections_height(room, m.update.is_some(), m.busy.is_some());

        let (body_font, body_size) = font_for(TextStyle::Body);
        let mut content = div()
            .track_focus(&self.focus)
            .debug_selector(|| "quota-popover".into())
            .on_action(cx.listener(|p, _: &Dismiss, _, cx| p.escape(cx)))
            .w(px(WIDTH))
            .flex()
            .flex_col()
            .font_family(body_font.family)
            .text_size(px(body_size))
            .child(self.header(m, theme, this.clone()));
        if let Some(text) = &m.update {
            content = content.child(update_row(text, theme, this.clone()));
        }
        if let Some(busy) = &m.busy {
            content = content.child(
                row(BUSY_H, theme.rule2)
                    .gap(px(6.))
                    .child(icon(Icon::LoaderCircle, 11.0, hsla(theme.faint)))
                    .child(mono(busy.clone(), theme.faint)),
            );
        }
        let measure = GpuiMeasure(window);
        let mut sections = div()
            .id("quota-sections")
            .debug_selector(|| "quota-sections".into())
            .flex()
            .flex_col()
            .max_h(px(sections_h))
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        for s in &m.sections {
            sections = sections.child(section(s, theme, &measure, this.clone(), window));
        }
        content = content.child(sections);
        if m.sections.is_empty() {
            content =
                content.child(row(36.0, theme.rule2).child(mono(texts::NO_TOOLS, theme.faint)));
        }
        content = content.child(
            div()
                .h(px(BTN_H + 20.0))
                .px(px(PAD))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(button(
                    "quota-manage",
                    texts::MANAGE,
                    theme,
                    this.clone(),
                    PopoverEvent::Manage,
                ))
                .child(button(
                    "quota-open-settings",
                    texts::OPEN_SETTINGS,
                    theme,
                    this.clone(),
                    PopoverEvent::OpenSettings,
                )),
        );
        let dismiss = this;
        popover(self.anchor, content)
            .on_dismiss(move |_, cx| {
                dismiss
                    .update(cx, |p, cx| {
                        p.close();
                        p.poke(cx);
                    })
                    .ok();
            })
            .into_any_element()
    }

    fn header(&self, m: &PopoverModel, theme: &Theme, this: WeakEntity<Self>) -> impl IntoElement {
        let (strong, strong_size) = font_for(TextStyle::Strong(13.0));
        let surface = hsla(theme.surface);
        row(HEAD_H, theme.rule)
            .justify_between()
            .child(
                div()
                    .font_family(strong.family)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(px(strong_size))
                    .text_color(hsla(theme.fg))
                    .child(texts::TITLE),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(mono(m.refreshed.clone(), theme.faint))
                    .child(
                        div()
                            .id("quota-refresh")
                            .debug_selector(|| "quota-refresh".into())
                            .size(px(22.))
                            .rounded(px(RADIUS_SM))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(hsla(theme.dim))
                            .hover(move |s| s.bg(surface))
                            .cursor_pointer()
                            .tooltip(|_, cx| tip(texts::REFRESH_TIP, cx))
                            .child(icon(Icon::RefreshCw, 13.0, hsla(theme.dim)))
                            .on_click(move |_, _, cx| {
                                this.update(cx, |p, cx| {
                                    cx.emit(PopoverEvent::Refresh);
                                    p.poke(cx);
                                })
                                .ok();
                            }),
                    ),
            )
    }
}

fn tip(text: &'static str, cx: &mut App) -> gpui::AnyView {
    use gpui::AppContext as _;
    cx.new(|_| crate::kit::button::Tip(text.into())).into()
}

/// A full-width row `h` tall with the side padding and a hairline under it.
fn row(h: f32, rule: Rgba) -> gpui::Div {
    div()
        .flex_none()
        .w_full()
        .h(px(h))
        .px(px(PAD))
        .flex()
        .items_center()
        .border_b_1()
        .border_color(hsla(rule))
}

/// Plex Mono 11 in `color`.
fn mono(text: impl Into<SharedString>, color: Rgba) -> gpui::Div {
    div()
        .flex_none()
        .text_size(px(11.))
        .text_color(hsla(color))
        .child(text.into())
}

/// A framed button: the card's fill (`surface` on hover) under the rule hairline.
fn button(
    id: &'static str,
    label: &'static str,
    theme: &Theme,
    this: WeakEntity<QuotaPopover>,
    event: PopoverEvent,
) -> impl IntoElement {
    let surface = hsla(theme.surface);
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .h(px(BTN_H))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(RADIUS_SM))
        .bg(hsla(theme.card))
        .border_1()
        .border_color(hsla(theme.rule))
        .text_color(hsla(theme.fg))
        .hover(move |s| s.bg(surface))
        .cursor_pointer()
        .child(label)
        .on_click(move |_, _, cx| {
            this.update(cx, |p, cx| {
                p.close();
                cx.emit(event.clone());
                p.poke(cx);
            })
            .ok();
        })
}

/// "Update available: <tag>" and its "Details" button.
fn update_row(text: &str, theme: &Theme, this: WeakEntity<QuotaPopover>) -> impl IntoElement {
    let surface = hsla(theme.surface);
    row(UPDATE_H, theme.rule2)
        .justify_between()
        .child(mono(text.to_owned(), theme.fg))
        .child(
            div()
                .id("quota-update-details")
                .debug_selector(|| "quota-update-details".into())
                .h(px(22.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(RADIUS_SM))
                .bg(hsla(theme.card))
                .border_1()
                .border_color(hsla(theme.rule))
                .text_color(hsla(theme.fg))
                .hover(move |s| s.bg(surface))
                .cursor_pointer()
                .child(texts::DETAILS)
                .on_click(move |_, _, cx| {
                    this.update(cx, |p, cx| {
                        p.close();
                        cx.emit(PopoverEvent::OpenGeneral);
                        p.poke(cx);
                    })
                    .ok();
                }),
        )
}

/// The debug selectors of the sections' login buttons and the picker rows.
pub const WHO: [&str; 2] = ["quota-who-claude", "quota-who-codex"];
pub const PICK: [&str; 8] = [
    "quota-pick-0",
    "quota-pick-1",
    "quota-pick-2",
    "quota-pick-3",
    "quota-pick-4",
    "quota-pick-5",
    "quota-pick-6",
    "quota-pick-7",
];

fn who_selector(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => WHO[0],
        Tool::Codex => WHO[1],
    }
}

fn section(
    s: &Section,
    theme: &Theme,
    measure: &GpuiMeasure,
    this: WeakEntity<QuotaPopover>,
    window: &Window,
) -> impl IntoElement {
    let (strong, strong_size) = font_for(TextStyle::Strong(13.0));
    let l = match s.tool {
        Tool::Claude => Logo::Claude,
        Tool::Codex => Logo::OpenAi,
    };
    let open = s.picker.is_some();
    let chevron_w = if s.pickable { 16.0 } else { 0.0 };
    let room = WIDTH - 2.0 * PAD - LOGO - 8.0 - 70.0 - chevron_w;
    let who = fit_width(measure, &s.who, TextStyle::Mono(11.0), room);
    let who_color = if open || s.account {
        theme.fg
    } else {
        theme.dim
    };
    let surface = hsla(theme.surface);
    let tool = s.tool;
    let mut who_el = div()
        .id(who_selector(tool))
        .debug_selector(move || who_selector(tool).to_owned())
        .h(px(TOP_H - 4.0))
        .px(px(6.))
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(px(RADIUS_SM))
        .child(mono(who, who_color));
    if s.pickable {
        let toggle = this.clone();
        who_el = who_el
            .when(open, |d| d.bg(surface))
            .hover(move |st| st.bg(surface))
            .cursor_pointer()
            .child(icon(
                if open {
                    Icon::ChevronUp
                } else {
                    Icon::ChevronDown
                },
                12.0,
                hsla(theme.dim),
            ))
            .on_click(move |_, _, cx| {
                toggle
                    .update(cx, |p, cx| {
                        p.pending.push(Op::TogglePicker(tool));
                        p.poke(cx);
                    })
                    .ok();
            });
    }
    let top = div()
        .flex_none()
        .h(px(TOP_H))
        .px(px(PAD))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(logo(l, LOGO, theme.fg, window.scale_factor()))
                .child(
                    div()
                        .font_family(strong.family)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_size(px(strong_size))
                        .text_color(hsla(theme.fg))
                        .child(s.name),
                ),
        )
        .child(who_el);
    let mut el = div()
        .flex_none()
        .flex()
        .flex_col()
        .pt(px(6.))
        .pb(px(10.))
        .border_b_1()
        .border_color(hsla(theme.rule2))
        .child(top);
    if let Some(rows) = &s.picker {
        let mut picker = div()
            .mt(px(4.))
            .mx(px(1.))
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(hsla(theme.rule2));
        for (i, r) in rows.iter().enumerate() {
            picker = picker.child(pick_row(i, r, tool, theme, measure, this.clone()));
        }
        el = el.child(picker);
    }
    el = el.child(div().h(px(2.)));
    for b in &s.bars {
        el = el.child(
            div()
                .h(px(LABEL_H))
                .px(px(PAD))
                .flex()
                .items_center()
                .justify_between()
                .child(mono(b.label.clone(), theme.dim))
                .when(!b.reset.is_empty(), |d| {
                    d.child(mono(b.reset.clone(), theme.faint))
                }),
        );
        el = el.child(
            div()
                .h(px(BAR_ROW_H))
                .px(px(PAD))
                .flex()
                .items_center()
                .justify_between()
                .child(bar(WIDTH - 2.0 * PAD - PCT_W, BAR_H, b.pct, theme))
                .child(mono(b.percent.clone(), b.color)),
        );
    }
    el
}

fn pick_row(
    i: usize,
    r: &PickRow,
    tool: Tool,
    theme: &Theme,
    measure: &GpuiMeasure,
    this: WeakEntity<QuotaPopover>,
) -> impl IntoElement {
    let selector = PICK.get(i).copied().unwrap_or("quota-pick-more");
    let lead = match (&r.select, r.selected) {
        (_, true) => Icon::Check,
        (Selection::System, false) => Icon::Monitor,
        (Selection::Account(_), false) => Icon::UserRound,
    };
    let badge_w = badge_width(measure, theme, &r.badge);
    let style = if r.selected {
        TextStyle::Strong(12.5)
    } else {
        TextStyle::Body
    };
    let room = WIDTH - 2.0 - 10.0 - badge_w - 8.0 - PICKER_NAME_X;
    let name = fit_width(measure, &r.name, style, room);
    let detail_room = room - measure.width(&name, style) - 8.0;
    let detail = (!r.detail.is_empty()
        && measure.width(&r.detail, TextStyle::Mono(11.0)) <= detail_room)
        .then(|| r.detail.clone());
    let (font, size) = font_for(style);
    let surface = hsla(theme.surface);
    let select = r.select.clone();
    div()
        .id(SharedString::from(format!("quota-pick-{i}")))
        .debug_selector(move || selector.to_owned())
        .relative()
        .flex_none()
        .h(px(PICKER_ROW_H))
        .pl(px(PICKER_PAD))
        .pr(px(10.))
        .flex()
        .items_center()
        .border_b_1()
        .border_color(hsla(theme.rule2))
        .when(r.selected, |d| {
            d.bg(hsla(theme.selection)).child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .w(px(2.))
                    .h_full()
                    .bg(hsla(theme.fg)),
            )
        })
        .when(!r.selected, |d| d.hover(move |s| s.bg(surface)))
        .cursor_pointer()
        .child(
            div()
                .w(px(PICKER_NAME_X - PICKER_PAD))
                .child(icon(lead, 13.0, hsla(theme.faint))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .font_family(font.family)
                        .when(r.selected, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
                        .text_size(px(size))
                        .text_color(hsla(if r.selected { theme.fg } else { theme.dim }))
                        .child(name),
                )
                .when_some(detail, |d, text| d.child(mono(text, theme.faint))),
        )
        .child(badge(&r.badge, theme, badge_w))
        .on_click(move |_, _, cx| {
            this.update(cx, |p, cx| {
                cx.emit(PopoverEvent::Act(AccountAction::Select(
                    tool,
                    select.clone(),
                )));
                p.poke(cx);
            })
            .ok();
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_panel_has_no_sections() {
        let panel = AccountsPanel::disabled();
        let m = model(&panel, &[], Some("v1.2"), SystemTime::now());
        assert!(m.sections.is_empty());
        assert_eq!(m.update.as_deref(), Some("Update available: v1.2"));
        assert_eq!(m.refreshed, "not refreshed yet");
        assert_eq!(m.busy, None);
    }
}

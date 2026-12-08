//! The quick-open launcher (the command palette ⇧⌘P, a group's `+`; Rex keys, batch 2), gpui
//! side: a square popup hung under the
//! focused group's `+` (or the top of its panes) with one search field, the ranked rows (QUICK
//! OPEN, TABS, WORKTREES, COMMANDS) and, beside an agent row, the account submenu. The model is
//! `twenty2nd_core::launcher`, kept by the workspace core as `core.launcher`; every step goes
//! through the core's commands, which rank before they act:
//! - typing → `WorkspaceCore::launcher_set_query`;
//! - ↑ ↓ Tab, → at the caret's end, ← (and → / ← while the submenu is open), Esc →
//!   `launcher_key`;
//! - Enter → `launcher_accept`; a click → `launcher_outcome`.
//!
//! What they return ([`Effects`]) goes to the shell ([`LauncherEvent`]), which applies it.
//! The shell mounts this view only while `WorkspaceCore::launcher_live` (a dialog or an
//! accounts band closes it), and focuses its field on `Effects::open_launcher`. An outside
//! click (not on the `+` it hangs under: that is the button's own toggle) and the window
//! losing the keyboard close it. Keys never reach a terminal: the field has them.
//!
//! Look (decision 11): `card` with `rule` hairlines; the selected row is `selection` with a
//! 2 pt `fg` edge; hints, details and the footer `faint`; colour only in the agent badges and
//! an account's status in the submenu.
//!
//! The full palette (Rex adopt G6, `Features::full_palette`): SETTINGS rows show the current
//! value as their detail (a choice's "current", a toggle's "on" / "off"); a TABS row of a
//! blocked agent is two lines high, its badge beside the label and what it asks under it in
//! `dim`; ⌃J / ⌃N move down and ⌃K / ⌃P up (`keymap::launcher_bindings`), as ↓ / ↑ do.
//!
//! Prompt mode (G6, Rename Tab / Rename Pane, Rex's `rex.ui.input`): while the core's launcher
//! holds a `Prompt`, the same popup is a caption (the prompt's title), the same field
//! (prefilled with the current label, all selected; the automatic title as its placeholder)
//! and a footer, with no list. Enter (`launcher_accept`) answers with the text, Esc cancels.
//!
//! Picker mode (⌘K, Rex's Change Session…, G15): while the core's launcher is a picker, the
//! same popup lists the worktrees, each followed by its tabs (indented), the current one
//! marked ✓, and New worktree ⌘N last (core's `worktree_picker_rows`); no section captions,
//! the field says "Filter or create…", and the footer names its keys.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
};
use twenty2nd_accounts::Tool;
use twenty2nd_core::accounts::view::picker_rows;
use twenty2nd_core::geom::{pos2, vec2, Pos2, Rect};
use twenty2nd_core::launcher::{pick_of, LauncherKey, Outcome, Row, Section, Target, WIDTH};
use twenty2nd_core::prefs::actions::SettingAction;
use twenty2nd_core::workspace::commands::lock_settings;
use twenty2nd_core::workspace::{Effects, WorkspaceCore};
use twenty2nd_design::fonts::{cap_text, chrome_size, ui_text_size};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::status::BadgeKind;
use twenty2nd_design::theme::t;
use twenty2nd_design::tokens::{FONT_BODY_SIZE, FONT_CAP_SIZE, FONT_CAP_TRACKING};

use crate::badge::{badge, badge_width};
use crate::color::hsla;
use crate::fonts::MONO;
use crate::kit::icon;
use crate::kit::measure::GpuiMeasure;
use crate::kit::radius::{RADIUS_MD, RADIUS_PANE, RADIUS_SM};
use crate::kit::text_field::{self, FieldEvent, NavKey, TextField};
use crate::shared_core::SharedCore;

/// The account submenu's width.
pub const SUB_WIDTH: f32 = 248.0;
const PAD: f32 = 12.0;
pub const ROW_H: f32 = 26.0;
/// A blocked tab's row: the label and, under it, what the agent asks.
pub const ROW_H2: f32 = 40.0;
pub const HEAD_H: f32 = 24.0;
const FIELD_H: f32 = 22.0;
/// The list scrolls past this height.
const LIST_MAX_H: f32 = 312.0;
/// A click this close to an agent row's right edge is on its `›`.
const CHEVRON_ZONE: f32 = 36.0;
pub const PLACEHOLDER: &str = "Search tabs, worktrees, commands";
/// The worktree picker's field (Rex's ⌘K "Filter or create…").
pub const PICKER_PLACEHOLDER: &str = "Filter or create…";
/// The worktree picker's footer.
pub const PICKER_FOOTER: &str = "↑↓ ⌃J⌃K move   ↵ go   esc close";
/// A tab row's indent under its worktree in the picker.
const PICKER_INDENT: f32 = 14.0;
/// The rename prompt (Rex, spec §3.2 / §6): about 330 × 88, its top 76 pt from the window's
/// top (69 below the panes' top in the Left layout), centred over the panes; the field a
/// 28 pt capsule 6 pt inside the panel, the hint centred in the rest.
pub const PROMPT_W: f32 = 330.0;
pub const PROMPT_H: f32 = 88.0;
pub const PROMPT_TOP: f32 = 69.0;
pub const PROMPT_PAD: f32 = 6.0;
pub const PROMPT_FIELD_H: f32 = 28.0;

/// Where the prompt goes over the panes' region `area` in a window `screen`: centred, near
/// the top, kept 8 pt inside the window.
pub fn prompt_rect(area: Rect, screen: Rect) -> Rect {
    let area = if area.width() > 0.0 { area } else { screen };
    let w = PROMPT_W.min(screen.width() - 16.0);
    let x = (area.center().x - w / 2.0)
        .min(screen.max.x - w - 8.0)
        .max(screen.min.x + 8.0);
    let y = (area.min.y + PROMPT_TOP)
        .min(screen.max.y - PROMPT_H - 8.0)
        .max(screen.min.y + 8.0);
    Rect::from_min_size(pos2(x, y), vec2(w, PROMPT_H))
}

/// The hint under the prompt's field (Rex: "Type a new session name"): "Rename tab" asks
/// for a new tab name.
pub fn prompt_hint(title: &str) -> String {
    let what = title.strip_prefix("Rename ").unwrap_or(title);
    format!("Type a new {} name", what.to_lowercase())
}

/// The prompt's colours (the contrast pairs read them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PromptColors {
    pub panel: twenty2nd_design::Rgba,
    pub field: twenty2nd_design::Rgba,
    pub text: twenty2nd_design::Rgba,
    pub hint: twenty2nd_design::Rgba,
    pub rule: twenty2nd_design::Rgba,
}

impl PromptColors {
    pub fn of(theme: &twenty2nd_design::theme::Theme) -> PromptColors {
        PromptColors {
            panel: theme.card,
            field: theme.surface,
            text: theme.fg,
            hint: theme.dim,
            rule: theme.rule,
        }
    }
}

/// The prompt's text/background pairs for `palette::contrast_pairs`.
pub fn prompt_contrast_pairs(
    theme: &twenty2nd_design::theme::Theme,
) -> Vec<(&'static str, twenty2nd_design::Rgba, twenty2nd_design::Rgba)> {
    let c = PromptColors::of(theme);
    vec![
        ("rename prompt text", c.text, c.field),
        ("rename prompt placeholder", c.hint, c.field),
        ("rename prompt hint", c.hint, c.panel),
    ]
}

/// The key context of the popup.
pub const CONTEXT: &str = "Launcher";

/// What the launcher asks of the shell: apply these effects (a pick ran, or it closed).
#[derive(Debug, Clone, PartialEq)]
pub enum LauncherEvent {
    Applied(Effects),
}

pub struct LauncherView {
    core: SharedCore,
    field: Entity<TextField>,
    scroll: ScrollHandle,
    /// The popup and the submenu as last drawn (window coordinates).
    popup: Rect,
    sub: Rect,
    /// Closes the launcher when the window loses the keyboard (made on the first render).
    activation: Option<Subscription>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<LauncherEvent> for LauncherView {}

/// How row `i` is drawn beyond its entry: the detail it shows (a toggle's state is not in the
/// entry, which is searched) and whether the detail is a blocked agent's message, drawn as a
/// second line.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub detail: String,
    pub msg_line: bool,
}

impl Shown {
    fn height(&self) -> f32 {
        if self.msg_line {
            ROW_H2
        } else {
            ROW_H
        }
    }
}

/// What each row shows (read in the render's one core step; tests read it too).
pub fn shown(c: &WorkspaceCore, rows: &[Row]) -> Vec<Shown> {
    rows.iter()
        .map(|row| match &row.entry.target {
            Target::Setting(SettingAction::Toggle(k)) => Shown {
                detail: if k.get(&lock_settings(&c.settings)) {
                    "on"
                } else {
                    "off"
                }
                .to_owned(),
                msg_line: false,
            },
            // The row's detail is core's `blocked_msg` exactly when it has one.
            Target::Tab { worktree, pane } => Shown {
                detail: row.entry.detail.clone(),
                msg_line: tab_session(c, worktree, *pane)
                    .is_some_and(|s| c.blocked_msg(s).is_some()),
            },
            _ => Shown {
                detail: row.entry.detail.clone(),
                msg_line: false,
            },
        })
        .collect()
}

/// The session of the tab whose first leaf is `pane` (the tab row's target, as
/// `launcher_input` makes it).
fn tab_session(
    c: &WorkspaceCore,
    worktree: &std::path::Path,
    pane: twenty2nd_core::workspace::panes::PaneId,
) -> Option<twenty2nd_proto::SessionId> {
    c.layout
        .worktrees
        .get(worktree)?
        .tabs()
        .filter_map(|t| t.leaves().first().copied())
        .find(|&(p, _)| p == pane)
        .map(|(_, s)| s)
}

/// One element of the list: a section caption or row `i`.
enum Item {
    Head(Section),
    Row(usize),
}

impl LauncherView {
    pub fn new(core: SharedCore, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| TextField::new(cx, PLACEHOLDER));
        let sub = cx.subscribe(&field, |this: &mut Self, field, ev: &FieldEvent, cx| {
            let caret_at_end = field.read(cx).caret_at_end();
            this.field_event(ev, caret_at_end, cx);
        });
        LauncherView {
            core,
            field,
            scroll: ScrollHandle::new(),
            popup: Rect::NOTHING,
            sub: Rect::NOTHING,
            activation: None,
            _subs: vec![sub],
        }
    }

    /// The search field (tests type into it; the shell focuses it).
    pub fn field(&self) -> &Entity<TextField> {
        &self.field
    }

    /// The popup and the submenu as last drawn (`Rect::NOTHING` when not shown).
    pub fn rects(&self) -> (Rect, Rect) {
        (self.popup, self.sub)
    }

    /// The core opened (or moved) the launcher: an empty query (a prompt: its value, all
    /// selected), the field has the keyboard.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (prompt, picker) = self.core.with(|c| {
            let l = c.launcher.as_ref();
            (
                l.and_then(|l| l.prompt().cloned()),
                l.is_some_and(|l| l.is_picker()),
            )
        });
        self.field.update(cx, |f, cx| match &prompt {
            Some(p) => {
                f.set_placeholder(&p.placeholder, cx);
                f.set_text(&p.value, cx);
                f.select_all_text(cx);
            }
            None => {
                f.set_placeholder(
                    if picker {
                        PICKER_PLACEHOLDER
                    } else {
                        PLACEHOLDER
                    },
                    cx,
                );
                f.set_text("", cx);
            }
        });
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        let handle = self.field.read(cx).focus_handle();
        window.focus(&handle, cx);
        cx.notify();
    }

    fn applied(&mut self, fx: Effects, cx: &mut Context<Self>) {
        cx.emit(LauncherEvent::Applied(fx));
        cx.notify();
    }

    fn key(&mut self, key: LauncherKey, caret_at_end: bool, cx: &mut Context<Self>) {
        let fx = self.core.with_mut(|c| c.launcher_key(key, caret_at_end));
        self.applied(fx, cx);
    }

    fn field_event(&mut self, ev: &FieldEvent, caret_at_end: bool, cx: &mut Context<Self>) {
        match ev {
            FieldEvent::Changed(q) => {
                self.core.with_mut(|c| c.launcher_set_query(q));
                cx.notify();
            }
            // Enter acts on what is listed now: the core ranks for the typed query first.
            FieldEvent::Submitted { .. } => {
                let fx = self.core.with_mut(|c| c.launcher_accept());
                self.applied(fx, cx);
            }
            FieldEvent::Escaped => self.key(LauncherKey::Escape, true, cx),
            FieldEvent::Nav(k) => {
                let key = match k {
                    NavKey::Up => LauncherKey::Up,
                    NavKey::Down => LauncherKey::Down,
                    NavKey::Left => LauncherKey::Left,
                    NavKey::Right => LauncherKey::Right,
                    NavKey::Tab => LauncherKey::Tab,
                };
                self.key(key, caret_at_end, cx);
            }
        }
    }

    /// While the submenu is open ← and → are the launcher's, wherever the caret is.
    fn sub_arrow(&mut self, key: LauncherKey, cx: &mut Context<Self>) -> bool {
        let open = self
            .core
            .with(|c| c.launcher.as_ref().is_some_and(|l| l.submenu_open()));
        if open {
            self.key(key, true, cx);
        }
        open
    }

    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        let open = self.core.with(|c| c.launcher.is_some());
        if open {
            self.key(LauncherKey::Escape, true, cx);
        }
    }

    /// A press outside the popup and the submenu closes it, except on the `+` it hangs
    /// under (that button toggles it itself).
    fn pressed_outside(&mut self, ev: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let p = Pos2::new(f32::from(ev.position.x), f32::from(ev.position.y));
        let anchor = self.core.with(|c| c.launcher.as_ref().map(|l| l.anchor()));
        let Some(anchor) = anchor else {
            return;
        };
        if self.popup.contains(p) || self.sub.contains(p) || anchor.contains(p) {
            return;
        }
        self.close(cx);
    }

    /// The pointer moved onto row `i`: it is selected, and an agent row opens its submenu.
    fn hover_row(&mut self, i: usize, cx: &mut Context<Self>) {
        let changed = self.core.with_mut(|c| {
            let rows = c.launcher_rows();
            let input = c.launcher_input();
            let l = c.launcher.as_mut()?;
            let before = (l.selected(), l.sub_row());
            l.select(i);
            match rows.get(i).and_then(|r| r.tool) {
                Some(_) if l.sub_row() != Some(i) => l.open_sub(i, &rows, &input),
                Some(_) => {}
                None => l.close_sub(),
            }
            Some(before != (l.selected(), l.sub_row()))
        });
        if changed == Some(true) {
            cx.notify();
        }
    }

    fn click_row(&mut self, i: usize, on_chevron: bool, cx: &mut Context<Self>) {
        let fx = self.core.with_mut(|c| {
            let rows = c.launcher_rows();
            let input = c.launcher_input();
            let row = rows.get(i)?;
            if on_chevron && row.tool.is_some() {
                let l = c.launcher.as_mut()?;
                l.select(i);
                l.open_sub(i, &rows, &input);
                return Some(Effects::default());
            }
            let pick = pick_of(row);
            Some(c.launcher_outcome(Some(Outcome::Pick(pick))))
        });
        if let Some(fx) = fx {
            self.applied(fx, cx);
        }
    }

    fn hover_sub(&mut self, i: usize, cx: &mut Context<Self>) {
        let changed = self.core.with_mut(|c| {
            let l = c.launcher.as_mut()?;
            (l.sub_selected().map(|s| s.1) != Some(i)).then(|| l.set_sub_selected(i))
        });
        if changed.is_some() {
            cx.notify();
        }
    }

    /// The launcher as a prompt (G6, Rex's rename prompt, spec §3.2 / §6): a [`PROMPT_W`]
    /// panel at the top centre of the panes, the field in a capsule with a magnifier, and
    /// under it the centred hint ("Type a new tab name"); no list. `area` is the panes'
    /// region. Its rectangle is kept for outside clicks, as the list's is.
    fn prompt_popup(
        &mut self,
        title: &str,
        area: Rect,
        screen: Rect,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let r = prompt_rect(area, screen);
        self.popup = r;
        self.sub = Rect::NOTHING;
        let c = PromptColors::of(t());
        let hint = prompt_hint(title);
        let selector = format!("launcher-hint:{hint}");
        let size = chrome_size(FONT_BODY_SIZE, ui_text_size());
        let popup = div()
            .id("launcher")
            .debug_selector(|| "launcher".to_owned())
            .key_context(CONTEXT)
            .absolute()
            .left(px(r.min.x))
            .top(px(r.min.y))
            .w(px(r.width()))
            .h(px(r.height()))
            .p(px(PROMPT_PAD))
            .flex()
            .flex_col()
            .bg(hsla(c.panel))
            .rounded(px(RADIUS_PANE))
            .border_1()
            .border_color(hsla(c.rule))
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(Self::pressed_outside))
            .child(
                div()
                    .debug_selector(|| "launcher-field".to_owned())
                    .flex_none()
                    .h(px(PROMPT_FIELD_H))
                    .px(px(10.))
                    .gap(px(8.))
                    .rounded_full()
                    .bg(hsla(c.field))
                    .text_color(hsla(c.text))
                    .flex()
                    .items_center()
                    .child(icon(Icon::Search, 13.0, hsla(c.hint)))
                    .child(self.field.clone()),
            )
            .child(
                div()
                    .debug_selector(move || selector.clone())
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .whitespace_nowrap()
                    .font_family(crate::shell::header::UI_FONT)
                    .text_size(px(size))
                    .text_color(hsla(c.hint))
                    .child(hint),
            );
        div().absolute().top_0().left_0().size_full().child(popup)
    }

    fn click_sub(&mut self, i: usize, cx: &mut Context<Self>) {
        let fx = self.core.with_mut(|c| {
            let input = c.launcher_input();
            let pick = c.launcher.as_ref()?.pick_sub(i, &input)?;
            Some(c.launcher_outcome(Some(Outcome::Pick(pick))))
        });
        if let Some(fx) = fx {
            self.applied(fx, cx);
        }
    }
}

/// A caption (section title, submenu title, a prompt's title): `cap` letters, tracked, `dim`.
fn caption(text: &str, width: f32) -> gpui::Div {
    let theme = t();
    let tracking = FONT_CAP_TRACKING;
    let selector = format!("launcher-head-{text}");
    div()
        .debug_selector(move || selector.clone())
        .flex_none()
        .w(px(width))
        .h(px(HEAD_H))
        .px(px(PAD))
        .flex()
        .items_center()
        .font_family(MONO)
        .text_size(px(chrome_size(FONT_CAP_SIZE, ui_text_size())))
        .text_color(hsla(theme.dim))
        .children(
            cap_text(text)
                .chars()
                .map(move |c| div().mr(px(tracking)).child(c.to_string())),
        )
}

/// A row's background: the active row is `selection` with a 2 pt `fg` edge.
fn row_bg(d: gpui::Stateful<gpui::Div>, active: bool) -> gpui::Stateful<gpui::Div> {
    let theme = t();
    let surface = hsla(theme.surface);
    if active {
        d.bg(hsla(theme.selection)).child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .w(px(2.))
                .h_full()
                .bg(hsla(theme.fg)),
        )
    } else {
        d.hover(move |s| s.bg(surface))
    }
}

/// A submenu row's background: rounded inside the panel, so no edge bar (the `selection` fill
/// marks the active row).
fn sub_row_bg(d: gpui::Stateful<gpui::Div>, active: bool) -> gpui::Stateful<gpui::Div> {
    let theme = t();
    let surface = hsla(theme.surface);
    if active {
        d.bg(hsla(theme.selection))
    } else {
        d.hover(move |s| s.bg(surface))
    }
}

/// The submenu's padding around its rows (the popover's): rows concentric with the panel.
pub const SUB_PAD: f32 = crate::kit::popover::PAD;

fn body_size() -> f32 {
    chrome_size(FONT_BODY_SIZE, ui_text_size())
}

impl Render for LauncherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = t();
        if self.activation.is_none() {
            self.activation = Some(cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.close(cx);
                }
            }));
        }
        let viewport = window.viewport_size();
        let screen = Rect::from_min_size(
            Pos2::ZERO,
            vec2(f32::from(viewport.width), f32::from(viewport.height)),
        );
        let state = self.core.with_mut(|c| {
            let rows = c.launcher_rows();
            let input = c.launcher_input();
            let shown = shown(c, &rows);
            let l = c.launcher.as_mut()?;
            let reveal = l.reveal_take();
            Some((
                (
                    l.anchor(),
                    l.selected(),
                    l.sub_row(),
                    l.sub_selected(),
                    reveal,
                ),
                rows,
                input,
                shown,
                l.prompt().map(|p| p.title.clone()),
                l.is_picker(),
                c.cache.groups_area,
            ))
        });
        let Some((
            (anchor, selected, sub_row, sub_selected, reveal),
            rows,
            input,
            shown,
            prompt,
            picker,
            area,
        )) = state
        else {
            self.popup = Rect::NOTHING;
            self.sub = Rect::NOTHING;
            return div().into_any_element();
        };
        // Typing never leaves the field while the launcher is open.
        let handle = self.field.read(cx).focus_handle();
        if !handle.is_focused(window) && window.is_window_active() {
            window.focus(&handle, cx);
        }

        if let Some(title) = prompt {
            return self
                .prompt_popup(&title, area, screen, cx)
                .into_any_element();
        }
        let width = WIDTH.min(screen.width() - 16.0);
        let x = anchor
            .min
            .x
            .min(screen.max.x - width - 8.0)
            .max(screen.min.x + 8.0);
        let y = anchor.max.y + 2.0;
        let list_h = LIST_MAX_H.min((screen.max.y - y - 110.0).max(ROW_H * 3.0));

        // The list: captions and rows, with each row's offset in it.
        let mut items = Vec::new();
        let mut offsets = Vec::new();
        let mut content_h = 0.0;
        let mut last = None;
        for (i, row) in rows.iter().enumerate() {
            // The picker has no captions (Rex's ⌘K list).
            if !picker && last != Some(row.section) {
                last = Some(row.section);
                items.push(Item::Head(row.section));
                content_h += HEAD_H;
            }
            offsets.push((items.len(), content_h));
            items.push(Item::Row(i));
            content_h += shown[i].height();
        }
        if rows.is_empty() {
            content_h = ROW_H;
        }
        if reveal && sub_row.is_none() {
            if let Some((item, _)) = offsets.get(selected) {
                self.scroll.scroll_to_item(*item);
            }
        }
        let list_top = y + PAD + FIELD_H + (PAD - 2.0) + 1.0;
        let shown_h = content_h.min(list_h);
        let popup_h = list_top - y + shown_h + 1.0 + ROW_H;
        self.popup = Rect::from_min_size(pos2(x, y), vec2(width, popup_h));

        let measure = GpuiMeasure(window);
        let mut list = div()
            .id("launcher-list")
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .max_h(px(list_h))
            .w(px(width));
        for item in &items {
            match item {
                Item::Head(s) => list = list.child(caption(s.title(), width)),
                Item::Row(i) => {
                    let active = selected == *i || sub_row == Some(*i);
                    let indent = picker && matches!(rows[*i].entry.target, Target::Tab { .. });
                    let row = self.row(
                        *i, &rows[*i], &shown[*i], width, active, indent, &measure, cx,
                    );
                    list = list.child(row);
                }
            }
        }
        if rows.is_empty() {
            list = list.child(
                div()
                    .h(px(ROW_H))
                    .px(px(PAD))
                    .flex()
                    .items_center()
                    .text_size(px(body_size()))
                    .text_color(hsla(theme.faint))
                    .child("No match"),
            );
        }
        let footer = if picker {
            PICKER_FOOTER
        } else if sub_row.is_some() {
            "↑↓ ⌃J⌃K move   ↵ run with account   ← back   esc close"
        } else {
            "↑↓ ⌃J⌃K move   ↵ open   → account   esc close"
        };
        let rule = hsla(theme.rule);
        let popup = div()
            .id("launcher")
            .debug_selector(|| "launcher".to_owned())
            .key_context(CONTEXT)
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .flex()
            .flex_col()
            .bg(hsla(theme.card))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(rule)
            .occlude()
            .font_family(MONO)
            .capture_action(cx.listener(|this, _: &text_field::Left, _, cx| {
                if this.sub_arrow(LauncherKey::Left, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &text_field::Right, _, cx| {
                if this.sub_arrow(LauncherKey::Right, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(Self::pressed_outside))
            .child(
                div()
                    .debug_selector(|| "launcher-field".to_owned())
                    .mt(px(PAD))
                    .mx(px(PAD))
                    .h(px(FIELD_H))
                    .flex()
                    .items_center()
                    .child(self.field.clone()),
            )
            .child(div().h(px(PAD - 2.0)))
            .child(div().h(px(1.)).bg(rule))
            .child(list)
            .child(div().h(px(1.)).bg(rule))
            .child(
                div()
                    .h(px(ROW_H))
                    .px(px(PAD))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(chrome_size(FONT_CAP_SIZE, ui_text_size())))
                    .text_color(hsla(theme.faint))
                    .child(footer),
            );

        let mut out = div().absolute().top_0().left_0().size_full().child(popup);
        self.sub = Rect::NOTHING;
        if let (Some((tool, sub_sel)), Some(row)) = (sub_selected, sub_row) {
            if let Some(state) = input.tools.iter().find(|s| s.tool == tool) {
                let choices = picker_rows(state);
                let row_y = offsets.get(row).map_or(y, |(_, off)| {
                    list_top + off + f32::from(self.scroll.offset().y)
                });
                let right = self.popup.max.x + 2.0;
                let sx = if right + SUB_WIDTH <= screen.max.x - 4.0 {
                    right
                } else {
                    (self.popup.min.x - 2.0 - SUB_WIDTH).max(screen.min.x + 4.0)
                };
                // Rows sit `SUB_PAD` inside the rounded panel (concentric with it).
                let sub_h = HEAD_H + ROW_H * choices.len() as f32 + 2.0 * SUB_PAD;
                let sy = (row_y - 1.0)
                    .min(screen.max.y - sub_h - 4.0)
                    .max(screen.min.y + 4.0);
                self.sub = Rect::from_min_size(pos2(sx, sy), vec2(SUB_WIDTH, sub_h));
                let title = match tool {
                    Tool::Claude => "CLAUDE ACCOUNT",
                    Tool::Codex => "CODEX ACCOUNT",
                };
                let mut sub = div()
                    .id("launcher-sub")
                    .debug_selector(|| "launcher-sub".to_owned())
                    .absolute()
                    .left(px(sx))
                    .top(px(sy))
                    .w(px(SUB_WIDTH))
                    .flex()
                    .flex_col()
                    .bg(hsla(theme.card))
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .border_color(rule)
                    .p(px(SUB_PAD))
                    .occlude()
                    .font_family(MONO)
                    .child(caption(title, SUB_WIDTH - 2.0 * SUB_PAD));
                for (i, choice) in choices.iter().enumerate() {
                    let name = format!("launcher-sub-{i}");
                    let d = div()
                        .id(SharedString::from(name.clone()))
                        .debug_selector(move || name.clone())
                        .relative()
                        .h(px(ROW_H))
                        .px(px(PAD - SUB_PAD))
                        .rounded(px(RADIUS_SM))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(body_size()))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| this.hover_sub(i, cx)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| this.click_sub(i, cx)))
                        .child(div().w(px(14.)).when(choice.selected, |d| {
                            d.child(icon(Icon::Check, 13.0, hsla(theme.fg)))
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_color(hsla(theme.fg))
                                .child(choice.text.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .max_w(px(SUB_WIDTH * 0.4))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_color(hsla(choice.detail_color))
                                .child(choice.detail.clone()),
                        );
                    sub = sub.child(sub_row_bg(d, sub_sel == i));
                }
                out = out.child(sub);
            }
        }
        out.into_any_element()
    }
}

impl LauncherView {
    /// One list row: icon, label, detail, badge, shortcut hint and (agent rows) the `›`. A
    /// blocked tab's message is a second line under the label instead of a detail.
    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        i: usize,
        row: &Row,
        shown: &Shown,
        width: f32,
        active: bool,
        indent: bool,
        measure: &GpuiMeasure,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = t();
        let ink = hsla(if active { theme.fg } else { theme.dim });
        let name = format!("launcher-row-{i}");
        let tool = row.tool.is_some();
        let faint = hsla(theme.faint);
        let mut d = div()
            .id(SharedString::from(name.clone()))
            .debug_selector(move || name.clone())
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(shown.height()))
            .px(px(PAD))
            .when(indent, |d| d.pl(px(PAD + PICKER_INDENT)))
            .flex()
            .items_center()
            .gap(px(10.))
            .text_size(px(body_size()))
            .on_mouse_move(cx.listener(move |this, _, _, cx| this.hover_row(i, cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                let right = this.popup.max.x - 1.0;
                let at = f32::from(ev.position().x);
                this.click_row(i, tool && at > right - CHEVRON_ZONE, cx);
            }))
            .child(div().w(px(14.)).child(icon(row.entry.icon, 13.0, ink)));
        let label = div()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_color(hsla(theme.fg))
            .child(row.entry.label.clone());
        if shown.msg_line {
            let msg = format!("launcher-msg-{i}");
            d = d.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(label)
                    .child(
                        div()
                            .debug_selector(move || msg.clone())
                            .text_size(px(chrome_size(FONT_CAP_SIZE, ui_text_size())))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(hsla(theme.dim))
                            .child(shown.detail.clone()),
                    ),
            );
        } else {
            d = d.child(label.flex_1().min_w_0());
        }
        if !shown.msg_line && !shown.detail.is_empty() {
            let name = format!("launcher-detail-{i}");
            d = d.child(
                div()
                    .debug_selector(move || name.clone())
                    .flex_none()
                    .max_w(px(width * 0.4))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(faint)
                    .child(shown.detail.clone()),
            );
        }
        if let Some(state) = row.entry.state {
            let kind = BadgeKind::Agent(state);
            let w = badge_width(measure, theme, &kind);
            let name = format!("launcher-badge-{i}");
            d = d.child(
                badge(&kind, theme, w)
                    .debug_selector(move || name.clone())
                    .flex_none(),
            );
        }
        if !row.entry.hint.is_empty() {
            d = d.child(
                div()
                    .flex_none()
                    .text_color(faint)
                    .child(row.entry.hint.clone()),
            );
        }
        if tool {
            d = d.child(icon(Icon::ChevronRight, 13.0, ink));
        }
        row_bg(d, active).into_any_element()
    }
}

/// Rex adopt (G6): the palette rows' text/background pairs for `palette::contrast_pairs`: a
/// blocked tab's message (`dim`) on the row's three backgrounds. A setting's value is a
/// detail (`faint`, "launcher detail …" there); the badges are the tab badges' own pairs.
pub fn contrast_pairs(
    theme: &twenty2nd_design::theme::Theme,
) -> Vec<(&'static str, twenty2nd_design::Rgba, twenty2nd_design::Rgba)> {
    vec![
        ("palette blocked msg", theme.dim, theme.card),
        ("palette blocked msg selected", theme.dim, theme.selection),
        ("palette blocked msg hovered", theme.dim, theme.surface),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::{contrast, dark, light};

    #[test]
    fn palette_pairs_meet_4_5() {
        for theme in [dark(), light()] {
            let pairs = contrast_pairs(theme);
            assert!(
                pairs
                    .iter()
                    .any(|(n, _, _)| n.starts_with("palette blocked msg")),
                "the blocked msg is listed"
            );
            for (name, text, bg) in pairs {
                let ratio = contrast(text, bg);
                assert!(ratio >= 4.5, "{} {name}: {ratio:.2}", theme.name);
            }
        }
    }
}

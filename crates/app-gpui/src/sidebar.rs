//! The repo → worktree sidebar over core's sidebar model (`core::models::sidebar`): the calm
//! head (UX1: a small `Worktrees` label over a line of counts and root), the column captions, the scrolling list (repo rows, worktree rows, the `other` group, the
//! add-repo row), the Running / Waiting / Done counts and the footer (⚙ with its badge, ?, the
//! active account per provider). Clicks are reported as [`SidebarAction`]s.
//!
//! The regions are core's `side_regions_with` with `CALM_HEAD_H` (fixed heights in a column, the list taking the rest)
//! and the rows are [`list_layout`]'s, in order and height. Inside a worktree row the Δ and mark
//! cells are [`worktree_cells`]; text is cut with core's [`fit_width`] through [`GpuiMeasure`].
//!
//! **Tabs in the sidebar** (F2, Rex B2; the `sidebar_tabs` setting): the selected worktree's
//! row is followed by one row per tab (`SidebarModel::tabs`, `ListRow::Tab`): the program
//! glyph under the branch text, the capsule's title, and the capsule's status mark (with its
//! pie and still frame from [`crate::tab_status::side_tabs`]) in the marks' column; the active
//! tab has the selected fill. A click reports `SidebarAction::SelectTab`.
//!
//! Colour only where it carries meaning (design decision 11): repo plates are the neutral
//! [`Palette::plate`] with a `dim` glyph, Δ is `dim` (`faint` at zero), names are `fg` / `dim`.
//! Colour is left to the status marks and counts, the selected row's `selection` fill, the
//! unread and gear-badge dots, a repo's read error and the trash glyph under the pointer.
//!
//! **Spinner.** A Running mark animates through [`crate::kit::spinner`]: its paint asks for the
//! next frame with `window.refresh()`. A view whose render is reused (`.cached()`) is not drawn
//! again, so the spinner would stop there: the host must not draw the sidebar inside a cached
//! view while [`holds_running`] is true (the sidebar itself caches nothing).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, size, AnyElement, App, Bounds, Div, ElementId, EntityId, FocusHandle,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels, Point,
    RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_accounts::Tool;
use twenty2nd_core::geom::{pos2, Rect};
use twenty2nd_core::models::measure::{fit_left_by, fit_width, fit_width_by, Measure, TextStyle};
use twenty2nd_core::models::sidebar::{
    branch_max_x, fit_widths, footer_buttons, list_layout, row_fill, tab_cells, tab_fill,
    tabs_worktree, worktree_cells, ListRow, RepoRow, SidebarAction, SidebarModel, TabRow,
    WorktreeRow, ACCT_GAP, ACCT_LOGO, ACCT_LOGO_GAP, COUNTS_H, COUNT_ROW_H, FOOT_BTN, FOOT_H,
    FOOT_PAD, GAP, GLYPH, MARK_W, PAD, ROW_INSET_X, ROW_PAD_L, SQUARE,
};
use twenty2nd_core::models::sidebar::{CALM_HEAD_H, COLS_H};
use twenty2nd_design::fonts::cap_text;
use twenty2nd_design::icons::Icon;
use twenty2nd_design::logos::Logo;
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::Theme;
use twenty2nd_design::tokens::LAYOUT_SIDEBAR_WIDTH;
use twenty2nd_design::Rgba;

use crate::color::hsla;
use crate::kit::measure::{font_for, GpuiMeasure};
use crate::kit::popover::popover;
use crate::kit::radius::RADIUS_SM;
use crate::kit::spinner::Spinner;
use crate::kit::status_mark::still_mark;
use crate::kit::{icon, icon_button, logo::logo, status_mark};
use crate::palette::Palette;
use crate::shell::tab_bar::{mute_mark, MUTE_W};
use crate::tab_status::{SideStill, TabStatus};

/// The sidebar's width unless the host says otherwise (the frame's `LAYOUT_SIDEBAR_WIDTH`).
pub const DEFAULT_WIDTH: f32 = LAYOUT_SIDEBAR_WIDTH;
/// The head's refresh button and the repo row's `+` (egui's 22 pt row buttons).
const ROW_BUTTON: f32 = 22.0;
/// The head's label and its size (Rex's small grey group labels), the meta line's size, and
/// the two lines' centres from the head's top.
const HEAD_LABEL: &str = "Worktrees";
const HEAD_LABEL_SIZE: f32 = 12.0;
const HEAD_META_SIZE: f32 = 11.0;
const HEAD_TITLE_Y: f32 = 17.0;
const HEAD_META_Y: f32 = 36.0;
/// The gear badge dot's diameter.
const BADGE: f32 = 6.0;
/// The unread dot's side.
const UNREAD: f32 = 5.0;

/// A sidebar action handler.
pub type OnAction = Rc<dyn Fn(SidebarAction, &mut Window, &mut App)>;

/// A right-click menu: where it opened and its entries.
#[derive(Clone)]
struct Menu {
    at: Point<Pixels>,
    items: Vec<(&'static str, SidebarAction)>,
    /// What had the keyboard focus before the menu opened; it gets it back on close.
    restore: Option<FocusHandle>,
}

/// What the sidebar keeps across frames; the host owns one and passes it to every
/// [`sidebar`] call.
#[derive(Clone)]
pub struct SidebarState {
    /// The list's scroll position.
    pub scroll: ScrollHandle,
    /// The sidebar's width in points ([`DEFAULT_WIDTH`]); text is cut to fit it.
    pub width: f32,
    /// The open right-click menu, if any.
    menu: Rc<RefCell<Option<Menu>>>,
    /// The menu's focus (made on the first render): while the menu is open it holds the
    /// keyboard, so Esc closes it (the `Popover` context) and never reaches a terminal.
    focus: Rc<RefCell<Option<FocusHandle>>>,
}

impl Default for SidebarState {
    fn default() -> SidebarState {
        SidebarState {
            scroll: ScrollHandle::new(),
            width: DEFAULT_WIDTH,
            menu: Rc::default(),
            focus: Rc::default(),
        }
    }
}

impl SidebarState {
    /// A right-click menu is open.
    pub fn menu_open(&self) -> bool {
        self.menu.borrow().is_some()
    }

    /// Close the right-click menu without a choice (the sidebar is no longer drawn, so its
    /// own Esc and outside-click handlers are gone); the keyboard goes back where it was if
    /// the menu still had it.
    pub fn close_menu(&self, window: &mut Window, cx: &mut App) {
        let Some(closed) = self.menu.borrow_mut().take() else {
            return;
        };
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
}

/// The sidebar's colours in `theme` (everything it draws, so the contrast pairs and the tests
/// read the same values the view paints).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SideColors {
    pub bg: Rgba,
    pub rule: Rgba,
    pub rule_soft: Rgba,
    pub title: Rgba,
    pub caption: Rgba,
    /// Repo plate (neutral) and its glyph.
    pub plate: Rgba,
    pub plate_glyph: Rgba,
    pub repo_name: Rgba,
    pub lang: Rgba,
    pub branch_glyph: Rgba,
    pub row_text: Rgba,
    pub row_text_selected: Rgba,
    pub row_fill_selected: Rgba,
    pub row_fill_hover: Rgba,
    pub delta: Rgba,
    pub delta_zero: Rgba,
    pub unread: Rgba,
    pub badge: Rgba,
    pub error_text: Rgba,
    pub trash: Rgba,
    pub trash_hover: Rgba,
    pub count_label: Rgba,
    pub account: Rgba,
    pub shortcut: Rgba,
}

impl SideColors {
    pub fn of(theme: &Theme) -> SideColors {
        let p = Palette::of(theme);
        SideColors {
            bg: theme.window,
            rule: theme.rule,
            rule_soft: theme.rule2,
            title: theme.fg,
            caption: theme.dim,
            plate: p.plate,
            plate_glyph: p.glyph,
            repo_name: theme.fg,
            lang: theme.faint,
            branch_glyph: theme.faint,
            row_text: theme.dim,
            row_text_selected: theme.fg,
            row_fill_selected: theme.selection,
            row_fill_hover: theme.surface,
            delta: p.delta,
            delta_zero: p.delta_zero,
            unread: theme.waiting,
            badge: theme.waiting,
            error_text: theme.waiting,
            trash: theme.faint,
            trash_hover: theme.error,
            count_label: theme.dim,
            account: theme.faint,
            shortcut: theme.faint,
        }
    }

    /// A Δ count's colour: `dim` above zero, `faint` at zero or unknown.
    pub fn delta_for(&self, dirty: Option<u32>) -> Rgba {
        if dirty.is_some_and(|d| d > 0) {
            self.delta
        } else {
            self.delta_zero
        }
    }
}

/// A count's value colour: its status colour while non-zero, `dim` at zero (no colour without
/// meaning).
pub fn count_color(kind: MarkKind, n: usize, theme: &Theme) -> Rgba {
    match (kind, n) {
        (_, 0) => theme.dim,
        (MarkKind::Running, _) => theme.running,
        (MarkKind::Waiting, _) => theme.waiting,
        _ => theme.fg,
    }
}

/// A Running mark is on screen (a worktree row's or the Running count's): the host must not
/// draw the sidebar from a cached view (see the module docs).
pub fn holds_running(model: &SidebarModel) -> bool {
    model.counts.running > 0
        || model
            .repos
            .iter()
            .filter(|r| !r.collapsed)
            .flat_map(|r| &r.worktrees)
            .chain(&model.other)
            .any(|w| w.mark == Some(MarkKind::Running))
}

/// A worktree row of `row_w` points: x of the branch text.
fn label_x() -> f32 {
    row_fill(row_rect(0.0)).min.x + ROW_PAD_L + GLYPH + GAP
}

fn row_rect(width: f32) -> Rect {
    Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2(width, twenty2nd_core::models::sidebar::ROW_H),
    )
}

/// The branch text a worktree row of `row_w` points shows: `label` cut with [`fit_width`] to
/// end before the Δ column.
pub fn branch_text(m: &dyn Measure, label: &str, row_w: f32) -> String {
    let room = branch_max_x(row_rect(row_w)) - label_x();
    fit_width(m, label, TextStyle::Side, room.max(0.0))
}

/// The sidebar for `model`, `state.width` wide and as tall as its parent.
pub fn sidebar(
    model: &SidebarModel,
    state: &SidebarState,
    theme: &Theme,
    on_action: OnAction,
) -> Sidebar {
    Sidebar {
        model: model.clone(),
        state: state.clone(),
        theme: theme.clone(),
        on_action,
        fill: None,
        list: None,
        blocked: BTreeMap::new(),
        still: SideStill::default(),
        tab_status: Vec::new(),
    }
}

/// The sidebar element; build it with [`sidebar`].
#[derive(IntoElement)]
pub struct Sidebar {
    model: SidebarModel,
    state: SidebarState,
    theme: Theme,
    on_action: OnAction,
    /// Its background, when not [`SideColors::bg`] (G10: Glass's translucent chrome).
    fill: Option<Rgba>,
    /// In place of the column captions and the worktree list (G7: the Activity list); the
    /// head, the counts and the footer stay.
    list: Option<AnyElement>,
    /// Each worktree's blocked program messages: its row's tooltip (G1).
    blocked: BTreeMap<PathBuf, Vec<String>>,
    /// The marks that stand still (every Running session they count is the watched one).
    still: SideStill,
    /// The tab rows' extras (F2), in `model.tabs` order (`tab_status::side_tabs`).
    tab_status: Vec<TabStatus>,
}

impl Sidebar {
    /// Fill the sidebar with `fill` (Glass: the theme's `bg` at `glass_alpha`).
    pub fn fill(mut self, fill: Rgba) -> Sidebar {
        self.fill = Some(fill);
        self
    }

    /// The worktrees' blocked messages (`tab_status::blocked_messages`): a row with any
    /// lists them in its tooltip (G1).
    pub fn blocked(mut self, blocked: BTreeMap<PathBuf, Vec<String>>) -> Sidebar {
        self.blocked = blocked;
        self
    }

    /// The marks that stand still (`tab_status::side_still`, G1).
    pub fn still(mut self, still: SideStill) -> Sidebar {
        self.still = still;
        self
    }

    /// The tab rows' progress, still marks and blocked messages (`tab_status::side_tabs`, F2).
    pub fn tab_status(mut self, tab_status: Vec<TabStatus>) -> Sidebar {
        self.tab_status = tab_status;
        self
    }

    /// Show `list` in place of the column captions and the worktree list (G7).
    pub fn list(mut self, list: AnyElement) -> Sidebar {
        self.list = Some(list);
        self
    }
}

/// The line height of `size`-point sidebar text (shared with the Activity list).
pub(crate) fn line_height(size: f32) -> f32 {
    (size + 4.0).round()
}

/// One line of text in `style`, as wide as its text.
fn text(s: impl Into<SharedString>, style: TextStyle, color: Rgba) -> Div {
    let (font, size) = font_for(style);
    div()
        .flex_none()
        .whitespace_nowrap()
        .font(font)
        .text_size(px(size))
        .line_height(px(line_height(size)))
        .text_color(hsla(color))
        .child(s.into())
}

/// Caption text (uppercase) at `size`.
fn caption(s: &str, size: f32, color: Rgba) -> Div {
    text(cap_text(s), TextStyle::Mono(size), color)
}

/// An absolutely placed box spanning its parent's height, its content centred vertically.
fn column(left: f32, width: f32) -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(left))
        .w(px(width))
        .flex()
        .items_center()
}

/// What one frame of the sidebar needs while building rows.
struct Ctx<'a> {
    m: &'a GpuiMeasure<'a>,
    c: SideColors,
    theme: &'a Theme,
    width: f32,
    phase: f32,
    /// Each worktree's blocked messages (its row's tooltip).
    blocked: &'a BTreeMap<PathBuf, Vec<String>>,
    still: &'a SideStill,
    /// The tab rows' extras (F2).
    tab_status: &'a [TabStatus],
    on_action: &'a OnAction,
    menu: &'a Rc<RefCell<Option<Menu>>>,
    /// The menu's focus handle.
    focus: FocusHandle,
    /// The window's scale factor (logo rasters).
    scale: f32,
    /// The view drawing the sidebar: notified when the menu opens or closes (a
    /// `window.refresh()` would not redraw a cached host).
    view: EntityId,
}

impl Ctx<'_> {
    fn emit(&self, action: SidebarAction) -> impl Fn(&mut Window, &mut App) + 'static {
        let on = Rc::clone(self.on_action);
        move |window, cx| on(action.clone(), window, cx)
    }

    /// Right-click opens `items` as a menu at the pointer.
    fn menu_on_right_click(
        &self,
        items: Vec<(&'static str, SidebarAction)>,
    ) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
        let menu = Rc::clone(self.menu);
        let focus = self.focus.clone();
        let view = self.view;
        move |ev, window, cx| {
            cx.stop_propagation();
            let mut slot = menu.borrow_mut();
            // Reopening keeps the focus that was there before the first menu.
            let restore = match slot.take() {
                Some(open) => open.restore,
                None => window.focused(cx).filter(|f| *f != focus),
            };
            *slot = Some(Menu {
                at: ev.position,
                items: items.clone(),
                restore,
            });
            drop(slot);
            window.focus(&focus, cx);
            cx.notify(view);
        }
    }
}

impl RenderOnce for Sidebar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let phase = cx.default_global::<Spinner>().phase(Instant::now());
        let Sidebar {
            model,
            state,
            theme,
            on_action,
            fill,
            list,
            blocked,
            still,
            tab_status,
        } = self;
        if model.reveal_selected {
            let selected = list_layout(0.0, &model)
                .iter()
                .position(|(row, _)| match *row {
                    ListRow::Worktree(i, j) => model.repos[i].worktrees[j].selected,
                    ListRow::Other(j) => model.other[j].selected,
                    _ => false,
                });
            if let Some(ix) = selected {
                state.scroll.scroll_to_item(ix);
            }
        }
        let width = state.width;
        let m = GpuiMeasure(window);
        let ctx = Ctx {
            m: &m,
            c: SideColors::of(&theme),
            theme: &theme,
            width,
            phase,
            blocked: &blocked,
            still: &still,
            tab_status: &tab_status,
            on_action: &on_action,
            menu: &state.menu,
            focus: state
                .focus
                .borrow_mut()
                .get_or_insert_with(|| cx.focus_handle())
                .clone(),
            view: window.current_view(),
            scale: window.scale_factor(),
        };
        let c = ctx.c;
        // The worktree rows, unless a list (G7) takes their place.
        let rows: Vec<AnyElement> = match list {
            Some(_) => Vec::new(),
            // No repo yet: one clear way in instead of an empty list.
            None if model.repos.is_empty() && model.other.is_empty() => {
                vec![empty_state(&ctx).into_any_element()]
            }
            None => list_layout(0.0, &model)
                .into_iter()
                .enumerate()
                .map(|(ix, (row, _))| list_row(&ctx, &model, ix, row))
                .collect(),
        };
        let menu = state
            .menu
            .borrow()
            .clone()
            .map(|menu| menu_popover(&ctx, menu));
        div()
            .debug_selector(|| "sidebar".into())
            .flex_none()
            .w(px(width))
            .h_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(hsla(fill.unwrap_or(c.bg)))
            .child(head(&ctx, &model))
            .map(|d| match list {
                Some(list) => d.child(list),
                None => d.child(cols(&ctx)).child(
                    div()
                        .id("side-list")
                        .debug_selector(|| "side-list".into())
                        .flex_1()
                        .flex_basis(px(0.))
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .track_scroll(&state.scroll)
                        .children(rows),
                ),
            })
            .child(counts_block(&ctx, &model))
            .child(footer(&ctx, &model))
            .children(menu)
    }
}

/// The head's counts in plain words (`3 repos · 1 tree`).
pub fn calm_counts(repos: usize, trees: usize) -> String {
    let plural = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    format!("{} · {}", plural(repos, "repo"), plural(trees, "tree"))
}

/// The head's meta line in `room` (measured by `w`): `counts · root`, the root cut from the
/// left; the root keeps at least `…/` and its last path component, the counts give way first.
pub fn head_meta(counts: &str, root: Option<&str>, room: f32, w: impl Fn(&str) -> f32) -> String {
    let Some(root) = root else {
        return fit_width_by(counts, room, &w);
    };
    let whole = format!("{counts} · {root}");
    if w(&whole) <= room {
        return whole;
    }
    let last = root
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(root);
    let tail = if last.len() < root.len() {
        format!("…/{last}")
    } else {
        last.to_owned()
    };
    let lead = format!("{counts} · ");
    let rest = room - w(&lead);
    if rest >= w(&tail) {
        format!("{lead}{}", fit_left_by(root, rest, &w))
    } else {
        // No room for the counts beside the root's last component: the root alone.
        fit_left_by(&tail, room, &w)
    }
}

/// The head, at Rex's scale (UX1): a small `Worktrees` label with the refresh button, and under
/// it one small `faint` line of the counts and the root (the full root in its tooltip). egui
/// keeps the Doto WORKTREES over a CAPS meta line.
fn head(ctx: &Ctx, model: &SidebarModel) -> Div {
    let c = ctx.c;
    let totals = model.totals();
    let counts = calm_counts(totals.repos, totals.trees);
    let title_style = TextStyle::Strong(HEAD_LABEL_SIZE);
    let meta_style = TextStyle::Mono(HEAD_META_SIZE);
    let room = (ctx.width - 2.0 * PAD).max(0.0);
    let meta = head_meta(&counts, model.root_label.as_deref(), room, |s: &str| {
        ctx.m.width(s, meta_style)
    });
    let full: Option<SharedString> = model.root_label.clone().map(Into::into);
    let refresh = icon_button(
        "side-refresh",
        Icon::RefreshCw,
        Some("Refresh repos".into()),
        ctx.emit(SidebarAction::Refresh),
    )
    .debug_selector(|| "side-refresh".into())
    .absolute()
    .size(px(ROW_BUTTON))
    .left(px(ctx.width - PAD - ROW_BUTTON))
    .top(px(HEAD_TITLE_Y - ROW_BUTTON / 2.0));
    let line = |y: f32, h: f32| {
        div()
            .absolute()
            .left(px(PAD))
            .top(px(y - h / 2.0))
            .h(px(h))
            .flex()
            .items_center()
    };
    let meta_el = text(meta, meta_style, c.lang)
        .id("side-meta")
        .debug_selector(|| "side-meta".into())
        .when_some(full, |d, root| {
            d.tooltip(move |_, cx| {
                use gpui::AppContext as _;
                cx.new(|_| crate::kit::button::Tip(root.clone())).into()
            })
        });
    div()
        .debug_selector(|| "side-head".into())
        .relative()
        .flex_none()
        .h(px(CALM_HEAD_H))
        .child(
            line(HEAD_TITLE_Y, ROW_BUTTON).child(
                text(HEAD_LABEL, title_style, c.caption).debug_selector(|| "side-title".into()),
            ),
        )
        .child(line(HEAD_META_Y, HEAD_META_SIZE + 4.0).child(meta_el))
        .child(refresh)
}

fn cols(ctx: &Ctx) -> Div {
    let c = ctx.c;
    let (delta, _) = worktree_cells(row_rect(ctx.width));
    let cap = font_for(TextStyle::Cap).1;
    div()
        .debug_selector(|| "side-cols".into())
        .relative()
        .flex_none()
        .h(px(COLS_H))
        .border_b_1()
        .border_color(hsla(c.rule_soft))
        .child(column(PAD, delta.min.x - PAD).child(caption("Branch", cap, c.caption)))
        .child(
            column(delta.min.x, delta.width())
                .justify_end()
                .child(caption("Δ", cap, c.caption)),
        )
}

fn list_row(ctx: &Ctx, model: &SidebarModel, ix: usize, row: ListRow) -> AnyElement {
    match row {
        ListRow::Repo(i) => repo_row(ctx, &model.repos[i], ix).into_any_element(),
        ListRow::RepoError(i) => {
            let repo = &model.repos[i];
            let name = repo.name.clone();
            let x = ROW_INSET_X + ROW_PAD_L;
            let err = repo.error.as_deref().unwrap_or("");
            let style = TextStyle::Cap;
            let err = fit_width(ctx.m, err, style, (ctx.width - PAD - x).max(0.0));
            div()
                .debug_selector(move || format!("repo-error:{name}"))
                .relative()
                .flex_none()
                .h(px(twenty2nd_core::models::sidebar::ROW_H))
                .child(column(x, ctx.width - PAD - x).child(text(err, style, ctx.c.error_text)))
                .into_any_element()
        }
        ListRow::Worktree(i, j) => {
            let repo = &model.repos[i];
            worktree_row(ctx, &repo.worktrees[j], Some(repo), ix).into_any_element()
        }
        ListRow::OtherHead => div()
            .debug_selector(|| "other-head".into())
            .relative()
            .flex_none()
            .h(px(twenty2nd_core::models::sidebar::REPO_H))
            .child(column(PAD, ctx.width - 2.0 * PAD).child(text(
                "other",
                TextStyle::Strong(font_for(TextStyle::Side).1),
                ctx.c.row_text,
            )))
            .into_any_element(),
        ListRow::Other(j) => worktree_row(ctx, &model.other[j], None, ix).into_any_element(),
        ListRow::AddRepo => add_repo_row(ctx).into_any_element(),
        ListRow::Tab(k) => tab_row(ctx, model, k, ix).into_any_element(),
    }
}

/// Tab `k` of the selected worktree (F2): its program glyph under the branch text, its title
/// cut to fit, and the capsule's status mark in the marks' column; the active tab has the
/// selected fill. A click focuses the tab.
fn tab_row(ctx: &Ctx, model: &SidebarModel, k: usize, ix: usize) -> impl IntoElement {
    let c = ctx.c;
    let tab: &TabRow = &model.tabs[k];
    let status = ctx.tab_status.get(k).cloned().unwrap_or_default();
    let group: SharedString = format!("side-tab-{ix}").into();
    let row = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2(ctx.width, twenty2nd_core::models::sidebar::TAB_H),
    );
    let fill = tab_fill(row);
    let (glyph, label, mark) = tab_cells(row);
    // A muted tab (E2) has the capsule's struck bell before its title.
    let muted = status.muted;
    let room = label.width() - if muted { MUTE_W } else { 0.0 };
    let shown = fit_width(ctx.m, &tab.label, TextStyle::Side, room.max(0.0));
    let text_color = if tab.selected {
        c.row_text_selected
    } else {
        c.row_text
    };
    // The capsule's tooltip: a blocked program's message, else the whole title when cut.
    let tip: Option<SharedString> = match &status.msg {
        Some(m) => Some(crate::tab_status::tooltip_text(std::slice::from_ref(m)).into()),
        None => (shown != tab.label).then(|| tab.label.clone().into()),
    };
    let select = tabs_worktree(model).map(|wt| {
        ctx.emit(SidebarAction::SelectTab {
            worktree: wt.to_owned(),
            pane: tab.pane,
        })
    });
    let hover_fill = hsla(c.row_fill_hover);
    let theme = ctx.theme.clone();
    let phase = ctx.phase;
    let still = status.still;
    let progress = status
        .progress
        .filter(|_| tab.mark == Some(MarkKind::Running));
    div()
        .id(ElementId::NamedInteger("side-tab".into(), ix as u64))
        .debug_selector(move || format!("side-tab:{k}"))
        .group(group.clone())
        .relative()
        .flex_none()
        .h(px(row.height()))
        .cursor_pointer()
        .when_some(select, |d, select| {
            d.on_click(move |_, window, cx| select(window, cx))
        })
        .when_some(tip, |d, text| {
            d.tooltip(move |_, cx| crate::shell::tip(text.clone(), cx))
        })
        .child(
            div()
                .debug_selector(move || format!("side-tab-fill:{k}"))
                .absolute()
                .left(px(fill.min.x))
                .top(px(fill.min.y))
                .w(px(fill.width()))
                .h(px(fill.height()))
                .rounded_full()
                .when(tab.selected, |d| d.bg(hsla(c.row_fill_selected)))
                .when(!tab.selected, |d| {
                    d.group_hover(group.clone(), move |s| s.bg(hover_fill))
                }),
        )
        .child(column(glyph.min.x, glyph.width()).child(icon(
            tab.icon,
            GLYPH,
            hsla(c.branch_glyph),
        )))
        .child(
            column(label.min.x, label.width())
                .overflow_hidden()
                .when(muted, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .debug_selector(move || format!("side-tab-muted:{k}"))
                            .child(mute_mark(ctx.theme)),
                    )
                })
                .child(
                    text(shown, TextStyle::Side, text_color)
                        .debug_selector(move || format!("side-tab-label:{k}")),
                ),
        )
        .when_some(tab.mark, |d, kind| {
            d.child(
                column(mark.min.x, mark.width())
                    .debug_selector(move || format!("side-tab-mark:{k}"))
                    .justify_center()
                    .child(if still {
                        still_mark(kind, &theme, progress).into_any_element()
                    } else {
                        status_mark(kind, &theme, phase, progress).into_any_element()
                    }),
            )
        })
}

fn repo_row(ctx: &Ctx, repo: &RepoRow, ix: usize) -> impl IntoElement {
    let c = ctx.c;
    let name = repo.name.clone();
    let group: SharedString = format!("side-repo-{ix}").into();
    let right = ctx.width - PAD;
    let cap = TextStyle::Cap;
    // The language sits at the right; the `+` takes its place under the pointer.
    let lang_w = repo.lang.map_or(0.0, |l| ctx.m.width(l, cap));
    let mut name_right = if repo.lang.is_some() {
        right - lang_w - 8.0
    } else {
        right
    };
    if repo.can_branch {
        name_right = name_right.min(right - ROW_BUTTON - 6.0);
    }
    let name_x = PAD + SQUARE + 9.0;
    let strong = TextStyle::Strong(font_for(TextStyle::Side).1);
    let shown = fit_width(ctx.m, &repo.name, strong, (name_right - name_x).max(0.0));
    let glyph = if repo.collapsed {
        Icon::ChevronRight
    } else {
        Icon::Folder
    };
    let mut items = Vec::new();
    if repo.can_branch {
        items.push((
            "New worktree…",
            SidebarAction::NewWorktree(repo.root.clone()),
        ));
    }
    items.push((
        "Remove repo from sidebar",
        SidebarAction::RemoveRepo(repo.root.clone()),
    ));
    let toggle = ctx.emit(SidebarAction::ToggleCollapse(repo.root.clone()));
    let (n1, n2, n3, n4) = (name.clone(), name.clone(), name.clone(), name.clone());
    div()
        .id(ElementId::NamedInteger("side-repo".into(), ix as u64))
        .debug_selector(move || format!("repo:{n1}"))
        .group(group.clone())
        .relative()
        .flex_none()
        .h(px(twenty2nd_core::models::sidebar::REPO_H))
        .cursor_pointer()
        .on_click(move |_, window, cx| toggle(window, cx))
        .on_mouse_down(MouseButton::Right, ctx.menu_on_right_click(items))
        .child(
            column(PAD, SQUARE).child(
                div()
                    .debug_selector(move || format!("repo-plate:{n2}"))
                    .size(px(SQUARE))
                    .rounded(px(RADIUS_SM))
                    .bg(hsla(c.plate))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(glyph, GLYPH, hsla(c.plate_glyph))),
            ),
        )
        .child(
            column(name_x, (name_right - name_x).max(0.0))
                .overflow_hidden()
                .child(
                    text(shown, strong, c.repo_name)
                        .debug_selector(move || format!("repo-name:{n3}")),
                ),
        )
        .when_some(repo.lang, |d, lang| {
            let g = group.clone();
            d.child(
                column(right - lang_w, lang_w)
                    .when(repo.can_branch, |d| d.group_hover(g, |s| s.opacity(0.)))
                    .child(
                        text(lang, cap, c.lang).debug_selector(move || format!("repo-lang:{n4}")),
                    ),
            )
        })
        .when(repo.can_branch, |d| {
            let n5 = name.clone();
            d.child(
                icon_button(
                    ElementId::NamedInteger("side-repo-plus".into(), ix as u64),
                    Icon::GitBranchPlus,
                    Some("New worktree (⌘N)".into()),
                    ctx.emit(SidebarAction::NewWorktree(repo.root.clone())),
                )
                .debug_selector(move || format!("repo-plus:{n5}"))
                .absolute()
                .size(px(ROW_BUTTON))
                .left(px(right - ROW_BUTTON))
                .top(px(
                    (twenty2nd_core::models::sidebar::REPO_H - ROW_BUTTON) / 2.0
                ))
                .opacity(0.)
                .group_hover(group.clone(), |s| s.opacity(1.)),
            )
        })
}

fn worktree_row(
    ctx: &Ctx,
    wt: &WorktreeRow,
    repo: Option<&RepoRow>,
    ix: usize,
) -> impl IntoElement {
    let c = ctx.c;
    let group: SharedString = format!("side-wt-{ix}").into();
    let row = row_rect(ctx.width);
    let fill = row_fill(row);
    let (delta, mark) = worktree_cells(row);
    let label = wt.label.clone();
    let shown = branch_text(ctx.m, &wt.label, ctx.width);
    let lx = label_x();
    let text_color = if wt.selected {
        c.row_text_selected
    } else {
        c.row_text
    };
    let can_delete = wt.deletable && repo.is_some_and(|r| r.can_branch);
    let delete = repo.map(|r| SidebarAction::DeleteWorktree {
        repo: r.root.clone(),
        worktree: wt.path.clone(),
    });
    let mut items = Vec::new();
    if let Some(r) = repo {
        if r.can_branch {
            items.push(("New worktree…", SidebarAction::NewWorktree(r.root.clone())));
        }
        if let (true, Some(d)) = (wt.deletable, delete.clone()) {
            items.push(("Delete worktree…", d));
        }
    }
    let select = ctx.emit(SidebarAction::Select(wt.path.clone()));
    let hover_fill = hsla(c.row_fill_hover);
    let delta_text = wt.dirty.map_or_else(|| "–".to_owned(), |d| format!("Δ{d}"));
    let dirty = wt.dirty.is_some_and(|d| d > 0);
    let (l1, l2, l3, l4, l5) = (
        label.clone(),
        label.clone(),
        label.clone(),
        label.clone(),
        label.clone(),
    );
    let mut delta_cell = div()
        .id(ElementId::NamedInteger("side-wt-delta".into(), ix as u64))
        .debug_selector(move || format!("wt-delta:{l3}"))
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(delta.min.x))
        .w(px(delta.width()))
        .flex()
        .items_center()
        .justify_end()
        .child(text(delta_text, TextStyle::Cap, c.delta_for(wt.dirty)));
    if dirty {
        let open = ctx.emit(SidebarAction::OpenChanges(wt.path.clone()));
        delta_cell = delta_cell
            .cursor_pointer()
            .tooltip(|_, cx| tip("Show changes", cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                open(window, cx);
            });
    }
    let mark_kind = wt.mark;
    let phase = ctx.phase;
    let mark_still = ctx.still.rows.contains(&wt.path);
    let theme = ctx.theme.clone();
    let mark_cell = div()
        .debug_selector(move || format!("wt-mark:{l4}"))
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(mark.min.x))
        .w(px(mark.width()))
        .flex()
        .items_center()
        .justify_center()
        .when_some(mark_kind, |d, kind| {
            d.child(
                div()
                    .when(can_delete, |d| {
                        d.group_hover(group.clone(), |s| s.opacity(0.))
                    })
                    .child(if mark_still {
                        still_mark(kind, &theme, None).into_any_element()
                    } else {
                        status_mark(kind, &theme, phase, None).into_any_element()
                    }),
            )
        })
        .when_some(delete.filter(|_| can_delete), |d, action| {
            let on = Rc::clone(ctx.on_action);
            let trash_hover = hsla(c.trash_hover);
            let surface = hsla(c.row_fill_hover);
            d.child(
                div()
                    .id(ElementId::NamedInteger("side-wt-trash".into(), ix as u64))
                    .debug_selector(move || format!("wt-trash:{l5}"))
                    .absolute()
                    .top(px((row.height() - MARK_W) / 2.0))
                    .left_0()
                    .size(px(MARK_W))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.)
                    .group_hover(group.clone(), move |s| s.opacity(1.).bg(surface))
                    .text_color(hsla(c.trash))
                    .hover(move |s| s.text_color(trash_hover))
                    .tooltip(|_, cx| tip("Delete worktree…", cx))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        on(action.clone(), window, cx);
                    })
                    .child(trash_glyph()),
            )
        });
    div()
        .id(ElementId::NamedInteger("side-wt".into(), ix as u64))
        .debug_selector(move || format!("wt:{l1}"))
        .group(group.clone())
        .relative()
        .flex_none()
        .h(px(row.height()))
        .cursor_pointer()
        .on_click(move |_, window, cx| select(window, cx))
        .when(!items.is_empty(), |d| {
            d.on_mouse_down(MouseButton::Right, ctx.menu_on_right_click(items))
        })
        // G1: the blocked programs' messages of this worktree.
        .when_some(
            ctx.blocked
                .get(&wt.path)
                .filter(|m| !m.is_empty())
                .map(|m| SharedString::from(crate::tab_status::tooltip_text(m))),
            |d, text| d.tooltip(move |_, cx| crate::shell::tip(text.clone(), cx)),
        )
        .child(
            div()
                .absolute()
                .left(px(fill.min.x))
                .top(px(fill.min.y))
                .w(px(fill.width()))
                .h(px(fill.height()))
                .rounded_full()
                .when(wt.selected, |d| d.bg(hsla(c.row_fill_selected)))
                .when(!wt.selected, |d| {
                    d.group_hover(group.clone(), move |s| s.bg(hover_fill))
                }),
        )
        .when(wt.unread, |d| {
            d.child(
                column(fill.min.x + ROW_PAD_L / 2.0 - UNREAD / 2.0, UNREAD).child(
                    div()
                        .debug_selector(|| "wt-unread".into())
                        .size(px(UNREAD))
                        .bg(hsla(c.unread)),
                ),
            )
        })
        .child(column(fill.min.x + ROW_PAD_L, GLYPH).child(icon(
            Icon::GitBranch,
            GLYPH,
            hsla(c.branch_glyph),
        )))
        .child(
            column(lx, (branch_max_x(row) - lx).max(0.0))
                .overflow_hidden()
                .child(
                    text(shown, TextStyle::Side, text_color)
                        .debug_selector(move || format!("wt-label:{l2}")),
                ),
        )
        .child(delta_cell)
        .child(mark_cell)
}

/// The trash glyph; its colour comes from the plate (faint, `error` under the pointer).
fn trash_glyph() -> Div {
    div()
        .flex_none()
        .font_family(crate::fonts::ICON)
        .text_size(px(GLYPH))
        .line_height(px(GLYPH))
        .child(SharedString::from(Icon::Trash2.char().to_string()))
}

fn tip(s: &'static str, cx: &mut App) -> gpui::AnyView {
    use gpui::AppContext as _;
    cx.new(|_| crate::kit::button::Tip(s.into())).into()
}

/// The empty state's button label (the folder picker opens on it).
pub const EMPTY_ADD: &str = "Add Repo…";

/// The list with no repo yet: a short line and the Add Repo… button (the folder picker, as
/// ⌘O), with its shortcut. Folders dropped on the sidebar are added too.
fn empty_state(ctx: &Ctx) -> impl IntoElement {
    let c = ctx.c;
    let add = ctx.emit(SidebarAction::AddRepo);
    let (side_font, side) = font_for(TextStyle::Side);
    let cap = font_for(TextStyle::Cap).1;
    let hover = hsla(c.row_fill_hover);
    let button = div()
        .id("side-empty-add")
        .debug_selector(|| "side-empty-add".into())
        .flex()
        .items_center()
        .gap(px(GAP))
        .h(px(28.))
        .px(px(10.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(hsla(c.rule))
        .bg(hsla(ctx.theme.card))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .on_click(move |_, window, cx| add(window, cx))
        .child(icon(Icon::FolderPlus, GLYPH, hsla(c.title)))
        .child(text(EMPTY_ADD, TextStyle::Side, c.title))
        .child(div().flex_1())
        .child(text("⌘O", TextStyle::Mono(cap), c.shortcut));
    div()
        .debug_selector(|| "side-empty".into())
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(PAD))
        .pt(px(14.))
        .child(text("No repos yet", TextStyle::Strong(side), c.title))
        .child(
            div()
                .font(side_font)
                .text_size(px(side))
                .line_height(px(line_height(side)))
                .text_color(hsla(c.caption))
                .child("Add a git repository or any folder, or drop folders here."),
        )
        .child(button)
}

fn add_repo_row(ctx: &Ctx) -> impl IntoElement {
    let c = ctx.c;
    let surface = hsla(c.row_fill_hover);
    let h = twenty2nd_core::models::sidebar::ADD_H;
    let add = ctx.emit(SidebarAction::AddRepo);
    let cap = font_for(TextStyle::Cap).1;
    div()
        .debug_selector(|| "add-repo-row".into())
        .relative()
        .flex_none()
        .h(px(h))
        .child(
            div()
                .id("side-add-repo")
                .debug_selector(|| "add-repo".into())
                .absolute()
                .left(px(ROW_INSET_X))
                .top(px(2.))
                .bottom(px(2.))
                .w(px((ctx.width - 40.0 - ROW_INSET_X).max(0.0)))
                .px(px(PAD - ROW_INSET_X))
                .rounded_full()
                .flex()
                .items_center()
                .gap(px(GAP))
                .cursor_pointer()
                .hover(move |s| s.bg(surface))
                .on_click(move |_, window, cx| add(window, cx))
                .child(icon(Icon::FolderPlus, GLYPH, hsla(c.caption)))
                .child(caption("Add repo", cap, c.caption)),
        )
        .child(
            column(ctx.width - 40.0, 40.0 - PAD)
                .justify_end()
                .child(caption("⌘O", cap, c.shortcut)),
        )
}

fn counts_block(ctx: &Ctx, model: &SidebarModel) -> Div {
    let c = ctx.c;
    let counts = model.counts;
    let side = font_for(TextStyle::Side).1;
    let rows = [
        (MarkKind::Running, "Running", counts.running),
        (MarkKind::Waiting, "Waiting", counts.waiting),
        (MarkKind::Done, "Done", counts.done),
    ];
    div()
        .debug_selector(|| "side-counts".into())
        .flex_grow(0.)
        .flex_shrink(1.)
        .h(px(COUNTS_H))
        .min_h_0()
        .overflow_hidden()
        .border_t_1()
        .border_color(hsla(c.rule))
        .pt(px(4.))
        .flex()
        .flex_col()
        .children(rows.into_iter().map(|(kind, label, n)| {
            // A zero count gets the faint idle dot (and no spinner).
            let mark = if n == 0 { MarkKind::Idle } else { kind };
            div()
                .relative()
                .flex_none()
                .h(px(COUNT_ROW_H))
                .child(column(PAD - 1.0, 14.0).child(if ctx.still.counts {
                    still_mark(mark, ctx.theme, None).into_any_element()
                } else {
                    status_mark(mark, ctx.theme, ctx.phase, None).into_any_element()
                }))
                .child(
                    column(PAD + 20.0, ctx.width - 2.0 * PAD - 20.0).child(
                        text(label, TextStyle::Side, c.count_label)
                            .debug_selector(move || format!("count:{label}")),
                    ),
                )
                .child(column(PAD, ctx.width - 2.0 * PAD).justify_end().child(text(
                    n.to_string(),
                    TextStyle::Strong(side),
                    count_color(kind, n, ctx.theme),
                )))
        }))
}

fn footer(ctx: &Ctx, model: &SidebarModel) -> Div {
    let c = ctx.c;
    let foot = Rect::from_min_max(pos2(0.0, 0.0), pos2(ctx.width, FOOT_H));
    let (gear, help) = footer_buttons(foot);
    let place = |b: Rect, el: gpui::Stateful<Div>| {
        el.absolute()
            .left(px(b.min.x))
            .top(px(b.min.y))
            .w(px(FOOT_BTN.x))
            .h(px(FOOT_BTN.y))
    };
    let gear_el = place(
        gear,
        icon_button(
            "side-gear",
            Icon::Settings,
            Some("Accounts & quota".into()),
            ctx.emit(SidebarAction::OpenSettingsPopover),
        )
        .debug_selector(|| "side-gear".into()),
    )
    .when(model.gear_badge, |d| {
        d.child(
            div()
                .debug_selector(|| "side-gear-badge".into())
                .absolute()
                .left(px(gear.width() - 7.0 - BADGE / 2.0))
                .top(px(7.0 - BADGE / 2.0))
                .size(px(BADGE))
                .rounded_full()
                .bg(hsla(c.badge)),
        )
    });
    let help_el = place(
        help,
        icon_button(
            "side-help",
            Icon::CircleHelp,
            Some("Commands and shortcuts".into()),
            ctx.emit(SidebarAction::Help),
        )
        .debug_selector(|| "side-help".into()),
    );
    div()
        .debug_selector(|| "side-foot".into())
        .relative()
        .flex_none()
        .h(px(FOOT_H))
        .border_t_1()
        .border_color(hsla(c.rule))
        .child(gear_el)
        .child(help_el)
        .children(accounts(ctx, model, help.max.x + FOOT_PAD))
}

/// The active account per provider, right-aligned between `left` and the footer's end; each
/// a monochrome logo and its name, cut to share the room ([`fit_widths`]).
fn accounts(ctx: &Ctx, model: &SidebarModel, left: f32) -> Vec<Div> {
    let right = ctx.width - FOOT_PAD - 4.0;
    let n = model.footer_accounts.len();
    if n == 0 || right <= left {
        return Vec::new();
    }
    let style = TextStyle::Cap;
    let natural: Vec<f32> = model
        .footer_accounts
        .iter()
        .map(|(_, name)| ACCT_LOGO + ACCT_LOGO_GAP + ctx.m.width(name, style))
        .collect();
    let gaps = ACCT_GAP * (n - 1) as f32;
    let widths = fit_widths(&natural, right - left - gaps);
    let mut x = right - widths.iter().sum::<f32>() - gaps;
    let mut out = Vec::new();
    for (k, ((tool, name), w)) in model.footer_accounts.iter().zip(widths).enumerate() {
        if w >= ACCT_LOGO {
            let mark = match tool {
                Tool::Claude => Logo::Claude,
                Tool::Codex => Logo::OpenAi,
            };
            let room = w - ACCT_LOGO - ACCT_LOGO_GAP;
            let name = fit_width_by(name, room, |s| ctx.m.width(s, style));
            out.push(
                column(x, w)
                    .debug_selector(move || format!("account:{k}"))
                    .gap(px(ACCT_LOGO_GAP))
                    .overflow_hidden()
                    .child(logo(mark, ACCT_LOGO, ctx.c.account, ctx.scale))
                    .when(room > 0.0 && !name.is_empty(), |d| {
                        d.child(text(name, style, ctx.c.account))
                    }),
            );
        }
        x += w + ACCT_GAP;
    }
    out
}

/// The open right-click menu under the pointer.
fn menu_popover(ctx: &Ctx, menu: Menu) -> AnyElement {
    let theme = ctx.theme;
    let highlight = hsla(theme.selection);
    let close = {
        let m = Rc::clone(ctx.menu);
        let focus = ctx.focus.clone();
        let view = ctx.view;
        move |window: &mut Window, cx: &mut App| {
            let Some(closed) = m.borrow_mut().take() else {
                return;
            };
            // Give the keyboard back only if the menu still has it (an outside click may
            // have focused something else on its way).
            if focus.is_focused(window) {
                match closed.restore {
                    Some(r) => window.focus(&r, cx),
                    None => window.blur(cx),
                }
            }
            cx.notify(view);
        }
    };
    let items = menu
        .items
        .into_iter()
        .enumerate()
        .map(|(i, (label, action))| {
            let on = Rc::clone(ctx.on_action);
            let close = close.clone();
            div()
                .id(ElementId::NamedInteger("side-menu".into(), i as u64))
                .debug_selector(move || format!("side-menu:{label}"))
                .px(px(10.))
                .py(px(5.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .hover(move |s| s.bg(highlight))
                .on_click(move |_, window, cx| {
                    close(window, cx);
                    on(action.clone(), window, cx);
                })
                .child(text(label, TextStyle::Side, theme.fg))
        });
    let anchor = Bounds::new(menu.at, size(px(0.), px(0.)));
    let dismiss = close.clone();
    popover(
        anchor,
        div()
            .track_focus(&ctx.focus)
            .p(px(crate::kit::popover::PAD))
            .min_w(px(180.))
            .flex()
            .flex_col()
            .children(items),
    )
    .on_dismiss(move |window, cx| dismiss(window, cx))
    .into_any_element()
}

/// The sidebar's text/background pairs for `palette::contrast_pairs`.
pub fn contrast_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    let c = SideColors::of(theme);
    let mut out = vec![
        ("sidebar title", c.title, c.bg),
        ("sidebar caption", c.caption, c.bg),
        ("sidebar head meta", c.lang, c.bg),
        ("sidebar repo name", c.repo_name, c.bg),
        ("sidebar repo language", c.lang, c.bg),
        ("sidebar row text", c.row_text, c.bg),
        ("sidebar row text hovered", c.row_text, c.row_fill_hover),
        (
            "sidebar row text selected",
            c.row_text_selected,
            c.row_fill_selected,
        ),
        ("sidebar repo error", c.error_text, c.bg),
        ("sidebar count label", c.count_label, c.bg),
        ("sidebar account", c.account, c.bg),
        ("sidebar shortcut", c.shortcut, c.bg),
        ("sidebar add repo hovered", c.caption, c.row_fill_hover),
        ("sidebar menu entry", theme.fg, theme.card),
        ("sidebar menu entry highlighted", theme.fg, theme.selection),
    ];
    for (name, fill) in [
        ("sidebar Δ", c.bg),
        ("sidebar Δ hovered", c.row_fill_hover),
        ("sidebar Δ selected", c.row_fill_selected),
    ] {
        out.push((name, c.delta, fill));
        out.push((name, c.delta_zero, fill));
    }
    for (kind, n) in [
        (MarkKind::Running, 1),
        (MarkKind::Waiting, 1),
        (MarkKind::Done, 1),
        (MarkKind::Done, 0),
    ] {
        out.push(("sidebar count value", count_color(kind, n, theme), c.bg));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::{dark, light};

    #[test]
    fn colours_are_neutral_except_status() {
        for theme in [dark(), light()] {
            let c = SideColors::of(theme);
            let p = Palette::of(theme);
            assert_eq!((c.plate, c.plate_glyph), (p.plate, p.glyph));
            assert_eq!(c.delta_for(Some(3)), theme.dim);
            assert_eq!(c.delta_for(Some(0)), theme.faint);
            assert_eq!(c.delta_for(None), theme.faint);
            for hue in theme.repo_hues {
                assert_ne!(c.plate, hue);
                assert_ne!(c.plate_glyph, hue);
            }
            assert_eq!(count_color(MarkKind::Running, 2, theme), theme.running);
            assert_eq!(count_color(MarkKind::Waiting, 0, theme), theme.dim);
            assert_eq!(count_color(MarkKind::Done, 4, theme), theme.fg);
        }
    }

    #[test]
    fn label_starts_after_the_branch_glyph() {
        assert_eq!(label_x(), ROW_INSET_X + ROW_PAD_L + GLYPH + GAP);
    }
}

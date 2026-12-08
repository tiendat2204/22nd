//! The Rex-style sidebar (spec §3, G3/G4/G5/G12) over core's [`SideList`]: per worktree a
//! small grey header (the branch, `· repo` only with several repos, a faint dot while it has
//! uncommitted changes), then one row per tab, tab groups flattened. Nothing else: no head, no
//! counts, no column captions, no Δ column, no add-repo row. The footer holds Rex's bottom
//! icons: the tab filter (left), New worktree and Add repo (right). Accounts and quota live in
//! Settings only (owner answer 4). Clicks are reported as [`SidebarAction`]s.
//!
//! **Rows** ([`side_cells`]): 32 pt pitch; a 22 pt icon tile, stacked behind when the tab
//! holds more than one pane; `program cwd` at 13 pt (the cwd dim), faded at the right edge
//! instead of an ellipsis; the selected row is a fully round capsule in
//! [`SideColors::capsule`] (Rex's `#45484b`, token `color.side_capsule`).
//!
//! **Status** (G9, from G1's [`TabStatus`]): Blocked and Done put a blue dot on the tile's
//! corner, Error a red one; a working tab shows `•••` at the row's right end; a working
//! program that reports progress turns the tile into the orange agent tile with a pie; a
//! blocked tab's title is its program's message (until the row is selected).
//!
//! Activity mode (G7) swaps the list for [`Sidebar::list`]; the footer stays.
//!
//! **Spinner.** The working dots animate through [`crate::kit::spinner`]: their paint asks for
//! the next frame. The host must not draw the sidebar inside a cached view while
//! [`holds_running`] is true (the sidebar itself caches nothing).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, linear_color_stop, linear_gradient, point, px, size, AnyElement, App,
    AppContext as _, Bounds, Div, ElementId, Entity, EntityId, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, PathBuilder, Pixels,
    Point, RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window,
};
use twenty2nd_core::geom::{pos2, Rect};
use twenty2nd_core::models::measure::{Measure, TextStyle};
use twenty2nd_core::models::sidebar::{
    side_cells, side_filter_field, side_footer, side_layout, tile_stack, SideList, SideRow,
    SideSection, SideTab, SidebarAction, GAP, GLYPH, PAD, SIDE_DOT, SIDE_DOT_RING, SIDE_FADE_W,
    SIDE_FOOT_BTN, SIDE_FOOT_H, SIDE_HEAD_H, SIDE_HEAD_SIZE, SIDE_HEAD_X, SIDE_ROW_H,
    SIDE_STACK_STEP, SIDE_TILE,
};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::Theme;
use twenty2nd_design::tokens::{
    COLOR_SIDE_CAPSULE, COLOR_SIDE_CAPSULE_EDGE, COLOR_SIDE_CAPSULE_LIGHT, COLOR_SIDE_TILE,
    COLOR_SIDE_TILE_LIGHT, LAYOUT_SIDEBAR_WIDTH,
};
use twenty2nd_design::Rgba;

use crate::color::hsla;
use crate::kit::measure::{font_for, GpuiMeasure};
use crate::kit::popover::popover;
use crate::kit::radius::RADIUS_SM;
use crate::kit::spinner::{self, Spinner};
use crate::kit::status_mark::pie_points;
use crate::kit::text_field::{FieldEvent, TextField};
use crate::kit::{icon, icon_button};
use crate::shell::tab_bar::{mute_mark, MUTE_W};
use crate::sidebar_dnd::{RowDrop, SideDnd};
use crate::tab_status::TabStatus;

/// The sidebar's width unless the host says otherwise (the frame's `LAYOUT_SIDEBAR_WIDTH`).
pub const DEFAULT_WIDTH: f32 = LAYOUT_SIDEBAR_WIDTH;
/// The filter field's placeholder.
pub const FILTER_PLACEHOLDER: &str = "Filter";
/// The working dots: three of this radius, this far apart (centre to centre).
const DOTS_R: f32 = 1.5;
const DOTS_PITCH: f32 = 5.0;
/// The pie in a tile.
const TILE_PIE: f32 = 12.0;
/// The dirty dot after a header label.
const DIRTY_DOT: f32 = 4.0;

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

/// The footer's tab filter: open or not, its field (made on first open) and what had the
/// keys before it.
#[derive(Default)]
struct Filter {
    open: bool,
    field: Option<Entity<TextField>>,
    restore: Option<FocusHandle>,
}

/// What the sidebar keeps across frames; the host owns one and passes it to every
/// [`sidebar`] call.
#[derive(Clone)]
pub struct SidebarState {
    /// The list's scroll position.
    pub scroll: ScrollHandle,
    /// The sidebar's width in points ([`DEFAULT_WIDTH`]).
    pub width: f32,
    /// The open right-click menu, if any.
    menu: Rc<RefCell<Option<Menu>>>,
    /// The menu's focus (made on the first render): while the menu is open it holds the
    /// keyboard, so Esc closes it (the `Popover` context) and never reaches a terminal.
    focus: Rc<RefCell<Option<FocusHandle>>>,
    filter: Rc<RefCell<Filter>>,
    /// G7: the dragged row and its target (`sidebar_dnd`).
    dnd: Rc<RefCell<RowDrop>>,
}

impl Default for SidebarState {
    fn default() -> SidebarState {
        SidebarState {
            scroll: ScrollHandle::new(),
            width: DEFAULT_WIDTH,
            menu: Rc::default(),
            focus: Rc::default(),
            filter: Rc::default(),
            dnd: Rc::default(),
        }
    }
}

impl SidebarState {
    /// A right-click menu is open.
    pub fn menu_open(&self) -> bool {
        self.menu.borrow().is_some()
    }

    /// The filter field is open.
    pub fn filter_open(&self) -> bool {
        self.filter.borrow().open
    }

    /// What the filter keeps rows by (empty while closed).
    pub fn filter_text(&self, cx: &App) -> String {
        let f = self.filter.borrow();
        match (&f.field, f.open) {
            (Some(field), true) => field.read(cx).text().to_owned(),
            _ => String::new(),
        }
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

/// Close the filter: its text goes, the keys go back where they were (if it had them).
fn close_filter(filter: &Rc<RefCell<Filter>>, window: &mut Window, cx: &mut App) {
    let (field, restore) = {
        let mut f = filter.borrow_mut();
        f.open = false;
        (f.field.clone(), f.restore.take())
    };
    if let Some(field) = field {
        let had_keys = field.read(cx).focus_handle().is_focused(window);
        field.update(cx, |f, cx| f.set_text("", cx));
        if had_keys {
            match restore {
                Some(r) => window.focus(&r, cx),
                None => window.blur(cx),
            }
        }
    }
}

/// `a` moved toward `b` by `t` (0: `a`, 1: `b`), opaque.
fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Rgba::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// The sidebar's colours in `theme` (everything it draws, so the contrast pairs and the tests
/// read the same values the view paints).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SideColors {
    pub bg: Rgba,
    pub rule: Rgba,
    pub rule_soft: Rgba,
    /// A worktree header's label and its `· repo` (Rex `#888d91`).
    pub head: Rgba,
    /// The dirty dot after a header label.
    pub dirty: Rgba,
    /// A row's title (Rex `#adb3b9`) and its cwd (dimmer).
    pub row_text: Rgba,
    pub row_cwd: Rgba,
    /// The selected row's title (Rex `#e6edf3`) and cwd, on [`Self::capsule`].
    pub row_text_selected: Rgba,
    pub row_cwd_selected: Rgba,
    /// The selected row's capsule (Rex `#45484b`) and its 1 pt top edge.
    pub capsule: Rgba,
    pub capsule_edge: Rgba,
    /// A row under the pointer.
    pub row_fill_hover: Rgba,
    /// The icon tile, the tiles stacked behind it and a shell's glyph.
    pub tile: Rgba,
    pub tile_back: Rgba,
    pub shell_glyph: Rgba,
    /// The agent tile (orange) and what sits on it (glyph, pie).
    pub agent_tile: Rgba,
    pub agent_ink: Rgba,
    /// The tile's corner dots: Blocked / Done, and Error.
    pub dot_attention: Rgba,
    pub dot_error: Rgba,
    /// The working dots.
    pub working: Rgba,
    pub working_selected: Rgba,
    /// The filter field's fill, text and placeholder.
    pub field: Rgba,
    pub field_text: Rgba,
    pub field_placeholder: Rgba,
    /// Empty state and footer.
    pub title: Rgba,
    pub caption: Rgba,
    pub shortcut: Rgba,
}

impl SideColors {
    pub fn of(theme: &Theme) -> SideColors {
        let (capsule, tile) = if theme.dark {
            (COLOR_SIDE_CAPSULE, COLOR_SIDE_TILE)
        } else {
            (COLOR_SIDE_CAPSULE_LIGHT, COLOR_SIDE_TILE_LIGHT)
        };
        SideColors {
            bg: theme.window,
            rule: theme.rule,
            rule_soft: theme.rule2,
            head: theme.faint,
            dirty: theme.faint,
            row_text: theme.dim,
            row_cwd: theme.faint,
            row_text_selected: theme.fg,
            row_cwd_selected: theme.dim,
            capsule,
            capsule_edge: if theme.dark {
                COLOR_SIDE_CAPSULE_EDGE
            } else {
                theme.card
            },
            row_fill_hover: theme.surface,
            tile,
            tile_back: mix(tile, theme.fg, 0.22),
            shell_glyph: theme.running,
            agent_tile: theme.claude,
            agent_ink: theme.ink_on(theme.claude),
            dot_attention: theme.accent,
            dot_error: theme.error,
            working: theme.faint,
            working_selected: theme.dim,
            field: theme.surface,
            field_text: theme.fg,
            field_placeholder: theme.dim,
            title: theme.fg,
            caption: theme.dim,
            shortcut: theme.faint,
        }
    }
}

/// What a tab's icon tile shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TileKind {
    /// A shell: the neutral tile with the green prompt glyph.
    Shell,
    /// An agent: the orange tile with the bot glyph.
    Agent,
    /// A working program with progress: the orange tile with a pie of `0–100`.
    Progress(u8),
}

/// The tile's corner dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CornerDot {
    /// Blocked or Done (blue).
    Attention,
    /// Error (red).
    Error,
}

/// How a tab row shows its status (G9): the tile, the corner dot, the working dots, and the
/// message that replaces the title. Pure, so the tests read what the view draws.
#[derive(Debug, Clone, PartialEq)]
pub struct RowLook {
    pub tile: TileKind,
    pub dot: Option<CornerDot>,
    pub working: bool,
    /// A blocked program's message, shown as the title.
    pub message: Option<String>,
}

/// The look of `tab` with its G1 extras `status`.
pub fn row_look(tab: &SideTab, status: &TabStatus) -> RowLook {
    let running = tab.mark == Some(MarkKind::Running);
    let progress = status.progress.filter(|_| running);
    let tile = match progress {
        Some(p) => TileKind::Progress(p),
        None if tab.agent => TileKind::Agent,
        None => TileKind::Shell,
    };
    let dot = match tab.mark {
        Some(MarkKind::Waiting | MarkKind::Done) => Some(CornerDot::Attention),
        Some(MarkKind::Error) => Some(CornerDot::Error),
        _ => None,
    };
    let message = status
        .msg
        .clone()
        .filter(|_| tab.mark == Some(MarkKind::Waiting) && !tab.selected);
    RowLook {
        tile,
        dot,
        working: running && progress.is_none(),
        message,
    }
}

/// A working tab is on screen: its dots animate, so the host must not draw the sidebar from
/// a cached view (see the module docs).
pub fn holds_running(list: &SideList) -> bool {
    list.sections
        .iter()
        .flat_map(|s| &s.rows)
        .any(|t| t.mark == Some(MarkKind::Running))
}

/// The header's text: the branch, and ` · repo` when the sidebar holds several repos.
pub fn header_text(s: &SideSection) -> (String, Option<String>) {
    (s.label.clone(), s.repo.as_ref().map(|r| format!(" · {r}")))
}

/// The sidebar for `list`, `state.width` wide and as tall as its parent.
pub fn sidebar(
    list: &SideList,
    state: &SidebarState,
    theme: &Theme,
    on_action: OnAction,
) -> Sidebar {
    Sidebar {
        list: list.clone(),
        state: state.clone(),
        theme: theme.clone(),
        on_action,
        fill: None,
        replace: None,
        status: Vec::new(),
    }
}

/// The sidebar element; build it with [`sidebar`].
#[derive(IntoElement)]
pub struct Sidebar {
    list: SideList,
    state: SidebarState,
    theme: Theme,
    on_action: OnAction,
    /// Its background, when not [`SideColors::bg`] (G10: Glass's translucent chrome).
    fill: Option<Rgba>,
    /// In place of the list (G7: the Activity list); the footer stays.
    replace: Option<AnyElement>,
    /// Each row's G1 extras, `[section][row]` (`tab_status::side_rows`).
    status: Vec<Vec<TabStatus>>,
}

impl Sidebar {
    /// Fill the sidebar with `fill` (Glass: the theme's `bg` at `glass_alpha`).
    pub fn fill(mut self, fill: Rgba) -> Sidebar {
        self.fill = Some(fill);
        self
    }

    /// The rows' progress, still marks, mute and blocked messages (`tab_status::side_rows`).
    pub fn tab_status(mut self, status: Vec<Vec<TabStatus>>) -> Sidebar {
        self.status = status;
        self
    }

    /// Show `list` in place of the worktree list (G7).
    pub fn list(mut self, list: AnyElement) -> Sidebar {
        self.replace = Some(list);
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

/// An absolutely placed box, its content centred vertically.
fn place(r: Rect) -> Div {
    div()
        .absolute()
        .left(px(r.min.x))
        .top(px(r.min.y))
        .w(px(r.width()))
        .h(px(r.height()))
        .flex()
        .items_center()
}

/// What one frame of the sidebar needs while building rows.
struct Ctx<'a> {
    m: &'a GpuiMeasure<'a>,
    c: SideColors,
    theme: &'a Theme,
    width: f32,
    /// The sidebar's fill (a corner dot's cut-out ring on an unselected row).
    fill: Rgba,
    phase: f32,
    on_action: &'a OnAction,
    menu: &'a Rc<RefCell<Option<Menu>>>,
    focus: FocusHandle,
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
            list,
            state,
            theme,
            on_action,
            fill,
            replace,
            status,
        } = self;
        let query = state.filter_text(cx);
        let shown = list.filtered(&query);
        // The rows keep their extras through the filter: look them up by pane.
        let extras = |pane| {
            list.sections
                .iter()
                .zip(&status)
                .flat_map(|(s, st)| s.rows.iter().zip(st))
                .find(|(t, _)| t.pane == pane)
                .map(|(_, st)| st.clone())
                .unwrap_or_default()
        };
        let layout = side_layout(0.0, &shown);
        if shown.reveal_selected {
            let selected = shown.selected();
            if let Some(ix) = layout
                .iter()
                .position(|(r, _)| matches!(*r, SideRow::Tab(i, j) if Some((i, j)) == selected))
            {
                state.scroll.scroll_to_item(ix);
            }
        }
        let width = state.width;
        // G7: row drag (`sidebar_dnd`): each row can be dragged and shows the drop's mark.
        let dnd = SideDnd::frame(
            &state.dnd,
            &state.scroll,
            &shown,
            &list,
            &on_action,
            width,
            &theme,
            window,
            cx,
        );
        let m = GpuiMeasure(window);
        let c = SideColors::of(&theme);
        let fill = fill.unwrap_or(c.bg);
        let ctx = Ctx {
            m: &m,
            c,
            theme: &theme,
            width,
            fill,
            phase,
            on_action: &on_action,
            menu: &state.menu,
            focus: state
                .focus
                .borrow_mut()
                .get_or_insert_with(|| cx.focus_handle())
                .clone(),
            view: window.current_view(),
        };
        let rows: Vec<AnyElement> = match replace {
            Some(_) => Vec::new(),
            // No repo yet: one clear way in instead of an empty list.
            None if list.is_empty() => vec![empty_state(&ctx).into_any_element()],
            None => layout
                .iter()
                .map(|(row, _)| match *row {
                    SideRow::Head(i) => header(&ctx, &shown.sections[i], i).into_any_element(),
                    SideRow::Tab(i, j) => {
                        let s = &shown.sections[i];
                        let tab = &s.rows[j];
                        tab_row(&ctx, s, tab, &extras(tab.pane), i, j).into_any_element()
                    }
                })
                .collect(),
        };
        let rows = dnd.rows(&layout, &shown, rows, replace.is_none() && !list.is_empty());
        let menu = state
            .menu
            .borrow()
            .clone()
            .map(|menu| menu_popover(&ctx, menu));
        let foot = footer(&ctx, &list, &state);
        div()
            .debug_selector(|| "sidebar".into())
            .flex_none()
            .w(px(width))
            .h_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(hsla(fill))
            .map(|d| match replace {
                Some(list) => d.child(list),
                None => d.child(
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
                        .map(|l| dnd.list(l))
                        .children(rows),
                ),
            })
            .child(foot)
            .children(menu)
    }
}

/// A worktree's header (G5): the branch in 11 pt semibold grey, ` · repo` when several repos
/// are listed, and a faint dot while it has uncommitted changes. Right-click: its menu.
fn header(ctx: &Ctx, s: &SideSection, i: usize) -> impl IntoElement {
    let c = ctx.c;
    let label = s.label.clone();
    let (name, repo) = header_text(s);
    let mut items = vec![("Show Changes", SidebarAction::OpenChanges(s.path.clone()))];
    if let Some(root) = &s.repo_root {
        if s.can_branch {
            items.push(("New Worktree…", SidebarAction::NewWorktree(root.clone())));
        }
        if s.deletable {
            items.push((
                "Delete Worktree…",
                SidebarAction::DeleteWorktree {
                    repo: root.clone(),
                    worktree: s.path.clone(),
                },
            ));
        }
        items.push((
            "Remove Repo from Sidebar",
            SidebarAction::RemoveRepo(root.clone()),
        ));
    }
    items.push(("Refresh Repos", SidebarAction::Refresh));
    let strong = TextStyle::Strong(SIDE_HEAD_SIZE);
    let (l1, l2, l3, l4) = (label.clone(), label.clone(), label.clone(), label.clone());
    div()
        .id(ElementId::NamedInteger("side-head".into(), i as u64))
        .debug_selector(move || format!("side-head:{l1}"))
        .relative()
        .flex_none()
        .h(px(SIDE_HEAD_H))
        .on_mouse_down(MouseButton::Right, ctx.menu_on_right_click(items))
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(SIDE_HEAD_X))
                .right(px(PAD))
                .overflow_hidden()
                .flex()
                .items_center()
                .child(
                    text(name, strong, c.head)
                        .debug_selector(move || format!("side-head-label:{l2}")),
                )
                .when_some(repo, |d, repo| {
                    d.child(
                        text(repo, TextStyle::Mono(font_for(strong).1), c.head)
                            .debug_selector(move || format!("side-head-repo:{l3}")),
                    )
                })
                .when(s.dirty, |d| {
                    d.child(
                        div()
                            .debug_selector(move || format!("side-dirty:{l4}"))
                            .flex_none()
                            .ml(px(5.))
                            .size(px(DIRTY_DOT))
                            .rounded_full()
                            .bg(hsla(c.dirty)),
                    )
                }),
        )
}

/// Row `j` of section `i` (G4/G9): tile (stacked), title and cwd faded at the right, the
/// working dots; the selected row is the capsule. A click selects the worktree and the tab.
fn tab_row(
    ctx: &Ctx,
    s: &SideSection,
    tab: &SideTab,
    status: &TabStatus,
    i: usize,
    j: usize,
) -> impl IntoElement {
    let c = ctx.c;
    let key = format!("{i}:{j}");
    let group: SharedString = format!("side-tab-{key}").into();
    let row = Rect::from_min_max(pos2(0.0, 0.0), pos2(ctx.width, SIDE_ROW_H));
    let cells = side_cells(row);
    let look = row_look(tab, status);
    let selected = tab.selected;
    let (title_c, cwd_c) = if selected {
        (c.row_text_selected, c.row_cwd_selected)
    } else {
        (c.row_text, c.row_cwd)
    };
    let under = if selected { c.capsule } else { ctx.fill };
    // The text: the message of a blocked program, else `title cwd`.
    let (title, cwd) = match &look.message {
        Some(m) => (m.clone(), None),
        None => (tab.title.clone(), tab.cwd.clone()),
    };
    let muted = status.muted;
    let room = cells.title.width() - if muted { MUTE_W } else { 0.0 };
    let whole = match &cwd {
        Some(d) => format!("{title} {d}"),
        None => title.clone(),
    };
    let overflows = ctx.m.width(&whole, TextStyle::Side) > room;
    let tip: Option<SharedString> = match &look.message {
        Some(m) => Some(crate::tab_status::tooltip_text(std::slice::from_ref(m)).into()),
        None => overflows.then(|| whole.clone().into()),
    };
    let select = ctx.emit(SidebarAction::SelectTab {
        worktree: s.path.clone(),
        pane: tab.pane,
    });
    let hover_fill = hsla(c.row_fill_hover);
    let k = key.clone();
    let capsule = cells.capsule;
    div()
        .id(ElementId::Name(format!("side-tab-{key}").into()))
        .debug_selector(move || format!("side-tab:{k}"))
        .group(group.clone())
        .relative()
        .flex_none()
        .h(px(SIDE_ROW_H))
        .cursor_pointer()
        .on_click(move |_, window, cx| select(window, cx))
        .when_some(tip, |d, text| {
            d.tooltip(move |_, cx| crate::shell::tip(text.clone(), cx))
        })
        .child({
            let k = key.clone();
            div()
                .absolute()
                .left(px(capsule.min.x))
                .top(px(capsule.min.y))
                .w(px(capsule.width()))
                .h(px(capsule.height()))
                .rounded_full()
                .when(selected, |d| {
                    d.debug_selector(move || format!("side-tab-capsule:{k}"))
                        .bg(hsla(c.capsule))
                        .border_t_1()
                        .border_color(hsla(c.capsule_edge))
                })
                .when(!selected, |d| {
                    d.group_hover(group.clone(), move |s| s.bg(hover_fill))
                })
        })
        .child(tile(ctx, tab, &look, under, &key, cells.tile))
        .child({
            let (k1, k2, k3) = (key.clone(), key.clone(), key.clone());
            place(cells.title)
                .overflow_hidden()
                .when(muted, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .debug_selector(move || format!("side-tab-muted:{k1}"))
                            .child(mute_mark(ctx.theme)),
                    )
                })
                .child(
                    text(title, TextStyle::Side, title_c)
                        .debug_selector(move || format!("side-tab-label:{k2}")),
                )
                .when_some(cwd, |d, cwd| {
                    d.child(
                        text(format!(" {cwd}"), TextStyle::Side, cwd_c)
                            .debug_selector(move || format!("side-tab-cwd:{k3}")),
                    )
                })
                .when(overflows, |d| {
                    let k = key.clone();
                    let mut clear = hsla(under);
                    clear.a = 0.0;
                    d.child(
                        div()
                            .debug_selector(move || format!("side-tab-fade:{k}"))
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .right_0()
                            .w(px(SIDE_FADE_W))
                            .bg(linear_gradient(
                                90.,
                                linear_color_stop(clear, 0.),
                                linear_color_stop(hsla(under), 1.),
                            )),
                    )
                })
        })
        .when(look.working, |d| {
            let k = key.clone();
            let color = hsla(if selected {
                c.working_selected
            } else {
                c.working
            });
            let still = status.still;
            let phase = ctx.phase;
            d.child(
                place(cells.trail)
                    .debug_selector(move || format!("side-tab-dots:{k}"))
                    .justify_center()
                    .child(working_dots(color, if still { None } else { Some(phase) })),
            )
        })
}

/// The icon tile in `r`: the tiles stacked behind it (one per extra pane, up to three), the
/// tile with its glyph or pie, and the corner dot cut out of `under`.
fn tile(
    ctx: &Ctx,
    tab: &SideTab,
    look: &RowLook,
    under: Rgba,
    key: &str,
    r: Rect,
) -> impl IntoElement {
    let c = ctx.c;
    let stack = tile_stack(tab.panes);
    let orange = !matches!(look.tile, TileKind::Shell);
    let front = if orange { c.agent_tile } else { c.tile };
    let mut el = div()
        .absolute()
        .left(px(r.min.x))
        .top(px(r.min.y))
        .size(px(SIDE_TILE));
    // Back to front: the farthest stacked tile first, each peeking out above the next.
    for n in (1..stack).rev() {
        let k = key.to_owned();
        let off = SIDE_STACK_STEP * n as f32;
        el = el.child(
            div()
                .debug_selector(move || format!("side-tab-stack:{k}:{n}"))
                .absolute()
                .left(px(off))
                .top(px(-off))
                .w(px(SIDE_TILE - 2.0 * off))
                .h(px(SIDE_TILE))
                .rounded(px(RADIUS_SM))
                .bg(hsla(c.tile_back)),
        );
    }
    let k = key.to_owned();
    let body = div()
        .debug_selector(move || format!("side-tab-tile:{k}"))
        .absolute()
        .inset_0()
        .rounded(px(RADIUS_SM))
        .bg(hsla(front))
        .flex()
        .items_center()
        .justify_center();
    let body = match look.tile {
        TileKind::Shell => body.child(icon(Icon::Terminal, GLYPH, hsla(c.shell_glyph))),
        TileKind::Agent => body.child(icon(Icon::Bot, GLYPH, hsla(c.agent_ink))),
        TileKind::Progress(p) => {
            let k = key.to_owned();
            body.child(
                tile_pie(p, hsla(c.agent_ink)).debug_selector(move || format!("side-tab-pie:{k}")),
            )
        }
    };
    el = el.child(body);
    if let Some(dot) = look.dot {
        let k = key.to_owned();
        let (color, name) = match dot {
            CornerDot::Attention => (c.dot_attention, "blue"),
            CornerDot::Error => (c.dot_error, "red"),
        };
        let outer = SIDE_DOT + 2.0 * SIDE_DOT_RING;
        el = el.child(
            div()
                .debug_selector(move || format!("side-tab-dot-{name}:{k}"))
                .absolute()
                .left(px(SIDE_TILE - outer / 2.0 - 1.0))
                .top(px(-outer / 2.0 + 1.0))
                .size(px(outer))
                .rounded_full()
                .bg(hsla(under))
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(SIDE_DOT)).rounded_full().bg(hsla(color))),
        );
    }
    el
}

/// A pie of `progress` (0–100) on a faint track of the same ink, for the orange tile.
fn tile_pie(progress: u8, ink: Hsla) -> Div {
    let fraction = f32::from(progress.min(100)) / 100.0;
    let mut track = ink;
    track.a *= 0.35;
    div().size(px(TILE_PIE)).child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let c = bounds.center();
                let r = TILE_PIE / 2.0;
                let b = Bounds::centered_at(c, size(px(2.0 * r), px(2.0 * r)));
                // radius: pill (the track is a disc of the pie's radius).
                window.paint_quad(gpui::fill(b, track).corner_radii(px(r)));
                if fraction >= 1.0 {
                    // radius: pill (a full pie).
                    window.paint_quad(gpui::fill(b, ink).corner_radii(px(r)));
                    return;
                }
                if fraction <= 0.0 {
                    return;
                }
                let pts = pie_points((f32::from(c.x), f32::from(c.y)), fraction);
                let scale = TILE_PIE / crate::kit::status_mark::PIE_SIZE;
                let (cx0, cy0) = (f32::from(c.x), f32::from(c.y));
                let mut path = PathBuilder::fill();
                for (n, &(x, y)) in pts.iter().enumerate() {
                    let p = point(px(cx0 + (x - cx0) * scale), px(cy0 + (y - cy0) * scale));
                    if n == 0 {
                        path.move_to(p);
                    } else {
                        path.line_to(p);
                    }
                }
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, ink);
                }
            },
        )
        .size_full(),
    )
}

/// Rex's working `•••`: three dots, the lit one moving with `phase` (still without one, for
/// the tab being watched).
fn working_dots(color: Hsla, phase: Option<f32>) -> impl IntoElement {
    let w = 2.0 * DOTS_PITCH + 2.0 * DOTS_R;
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let lit = match phase {
                Some(p) => {
                    spinner::painted(window, cx);
                    if window.is_window_active() {
                        Some(((p * 3.0) as usize).min(2))
                    } else {
                        None
                    }
                }
                None => None,
            };
            let c = bounds.center();
            for n in 0..3 {
                let x = f32::from(c.x) + (n as f32 - 1.0) * DOTS_PITCH;
                let mut col = color;
                if lit.is_some_and(|l| l != n) {
                    col.a *= 0.45;
                }
                let b = Bounds::centered_at(
                    point(px(x), c.y),
                    size(px(2.0 * DOTS_R), px(2.0 * DOTS_R)),
                );
                // radius: pill (a dot of radius DOTS_R).
                window.paint_quad(gpui::fill(b, col).corner_radii(px(DOTS_R)));
            }
        },
    )
    .flex_none()
    .w(px(w))
    .h(px(2.0 * DOTS_R + 2.0))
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

/// The footer (G12, Rex's bottom icons): the tab filter at the left (a glyph that opens a
/// capsule field), New worktree and Add repo at the right.
fn footer(ctx: &Ctx, list: &SideList, state: &SidebarState) -> Div {
    let c = ctx.c;
    let foot = Rect::from_min_max(pos2(0.0, 0.0), pos2(ctx.width, SIDE_FOOT_H));
    let (filter_r, new_r, add_r) = side_footer(foot);
    let at = |r: Rect, el: gpui::Stateful<Div>| {
        el.absolute()
            .left(px(r.min.x))
            .top(px(r.min.y))
            .size(px(SIDE_FOOT_BTN))
    };
    // The field is made by the click that opens it.
    let open_field = state
        .filter
        .borrow()
        .field
        .clone()
        .filter(|_| state.filter_open());
    let filter_el: AnyElement = if let Some(field) = open_field {
        let r = side_filter_field(foot);
        div()
            .debug_selector(|| "side-filter-field".into())
            .absolute()
            .left(px(r.min.x))
            .top(px(r.min.y))
            .w(px(r.width()))
            .h(px(r.height()))
            .rounded_full()
            .bg(hsla(c.field))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .overflow_hidden()
            .text_color(hsla(c.field_text))
            .child(icon(Icon::Search, GLYPH, hsla(c.field_placeholder)))
            .child(field)
            .into_any_element()
    } else {
        let filter = Rc::clone(&state.filter);
        let view = ctx.view;
        at(
            filter_r,
            icon_button("side-filter", Icon::Search, Some("Filter Tabs".into()), {
                move |window, cx| {
                    let field = {
                        let mut f = filter.borrow_mut();
                        f.open = true;
                        f.restore = window.focused(cx);
                        f.field.clone()
                    };
                    let field = field.unwrap_or_else(|| {
                        let made = new_filter_field(&filter, view, window, cx);
                        filter.borrow_mut().field = Some(made.clone());
                        made
                    });
                    let handle = field.read(cx).focus_handle();
                    window.focus(&handle, cx);
                    cx.notify(view);
                }
            })
            .debug_selector(|| "side-filter".into()),
        )
        .into_any_element()
    };
    let new_el = list.new_worktree.clone().map(|root| {
        at(
            new_r,
            icon_button(
                "side-new-worktree",
                Icon::GitBranchPlus,
                Some("New Worktree (⌘N)".into()),
                ctx.emit(SidebarAction::NewWorktree(root)),
            )
            .debug_selector(|| "side-new-worktree".into()),
        )
    });
    let add_el = at(
        add_r,
        icon_button(
            "side-add-repo",
            Icon::FolderPlus,
            Some("Add Repo… (⌘O)".into()),
            ctx.emit(SidebarAction::AddRepo),
        )
        .debug_selector(|| "side-add-repo".into()),
    );
    div()
        .debug_selector(|| "side-foot".into())
        .relative()
        .flex_none()
        .h(px(SIDE_FOOT_H))
        .child(filter_el)
        .children(new_el)
        .child(add_el)
}

/// The filter's field: typing redraws the host (the rows follow), Esc closes the filter.
fn new_filter_field(
    filter: &Rc<RefCell<Filter>>,
    view: EntityId,
    window: &mut Window,
    cx: &mut App,
) -> Entity<TextField> {
    let field = cx.new(|cx| TextField::new(cx, FILTER_PLACEHOLDER));
    let filter = Rc::downgrade(filter);
    window
        .subscribe(&field, cx, move |_, ev: &FieldEvent, window, cx| {
            let Some(filter) = filter.upgrade() else {
                return;
            };
            if *ev == FieldEvent::Escaped {
                close_filter(&filter, window, cx);
            }
            cx.notify(view);
        })
        .detach();
    field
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
    vec![
        ("sidebar header", c.head, c.bg),
        ("sidebar row title", c.row_text, c.bg),
        ("sidebar row cwd", c.row_cwd, c.bg),
        ("sidebar row title hovered", c.row_text, c.row_fill_hover),
        ("sidebar row cwd hovered", c.row_cwd, c.row_fill_hover),
        ("sidebar row title selected", c.row_text_selected, c.capsule),
        ("sidebar row cwd selected", c.row_cwd_selected, c.capsule),
        ("sidebar working dots", c.working, c.bg),
        (
            "sidebar working dots selected",
            c.working_selected,
            c.capsule,
        ),
        ("sidebar filter text", c.field_text, c.field),
        ("sidebar filter placeholder", c.field_placeholder, c.field),
        ("sidebar empty title", c.title, c.bg),
        ("sidebar empty caption", c.caption, c.bg),
        ("sidebar shortcut", c.shortcut, c.bg),
        ("sidebar menu entry", theme.fg, theme.card),
        ("sidebar menu entry highlighted", theme.fg, theme.selection),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_core::workspace::panes::PaneId;
    use twenty2nd_design::theme::{contrast, dark, light};

    fn tab(mark: Option<MarkKind>, agent: bool, selected: bool) -> SideTab {
        SideTab {
            pane: PaneId(1),
            title: "zsh".into(),
            cwd: Some("~".into()),
            agent,
            panes: 1,
            mark,
            selected,
        }
    }

    fn st(msg: Option<&str>, progress: Option<u8>) -> TabStatus {
        TabStatus {
            msg: msg.map(Into::into),
            progress,
            ..TabStatus::default()
        }
    }

    #[test]
    fn row_look_maps_status_to_rex_marks() {
        let none = st(None, None);
        // Idle shell: plain.
        let l = row_look(&tab(None, false, false), &none);
        assert_eq!(
            l,
            RowLook {
                tile: TileKind::Shell,
                dot: None,
                working: false,
                message: None
            }
        );
        // An idle agent: the orange tile, nothing else.
        assert_eq!(
            row_look(&tab(None, true, false), &none).tile,
            TileKind::Agent
        );
        // Working: the dots; with progress the pie in the orange tile instead.
        let l = row_look(&tab(Some(MarkKind::Running), false, false), &none);
        assert!(l.working && l.dot.is_none());
        let l = row_look(
            &tab(Some(MarkKind::Running), false, false),
            &st(None, Some(40)),
        );
        assert_eq!((l.tile, l.working), (TileKind::Progress(40), false));
        // Progress means nothing unless it is working.
        let l = row_look(
            &tab(Some(MarkKind::Done), false, false),
            &st(None, Some(40)),
        );
        assert_eq!(l.tile, TileKind::Shell);
        // Blocked and Done: the blue dot; Error: the red one.
        for (mark, dot) in [
            (MarkKind::Waiting, CornerDot::Attention),
            (MarkKind::Done, CornerDot::Attention),
            (MarkKind::Error, CornerDot::Error),
        ] {
            assert_eq!(
                row_look(&tab(Some(mark), false, false), &none).dot,
                Some(dot)
            );
        }
        // A blocked tab's title is its message, until it is selected.
        let msg = st(Some("Allow edit of main.rs?"), None);
        let l = row_look(&tab(Some(MarkKind::Waiting), true, false), &msg);
        assert_eq!(l.message.as_deref(), Some("Allow edit of main.rs?"));
        let l = row_look(&tab(Some(MarkKind::Waiting), true, true), &msg);
        assert_eq!(l.message, None);
        // An error's message is no title.
        let l = row_look(&tab(Some(MarkKind::Error), true, false), &msg);
        assert_eq!(l.message, None);
    }

    #[test]
    fn capsule_is_the_rex_token_in_dark() {
        let c = SideColors::of(dark());
        assert_eq!(c.capsule, Rgba::from_rgb(0x45, 0x48, 0x4b));
        assert_eq!(c.capsule, COLOR_SIDE_CAPSULE);
        assert_eq!(c.tile, COLOR_SIDE_TILE);
        assert_eq!(SideColors::of(light()).capsule, COLOR_SIDE_CAPSULE_LIGHT);
        // Blue and red dots are the theme's accent and error.
        for theme in [dark(), light()] {
            let c = SideColors::of(theme);
            assert_eq!((c.dot_attention, c.dot_error), (theme.accent, theme.error));
        }
    }

    #[test]
    fn sidebar_pairs_meet_4_5() {
        for theme in [dark(), light()] {
            for (name, fg, bg) in contrast_pairs(theme) {
                let r = contrast(fg, bg);
                assert!(r >= 4.5, "{} {name}: {r:.2}", theme.name);
            }
        }
    }

    #[test]
    fn header_names_the_repo_only_when_given() {
        let mut s = SideSection {
            path: "/r/x".into(),
            label: "feat/rex".into(),
            repo: None,
            dirty: false,
            repo_root: None,
            can_branch: false,
            deletable: false,
            rows: Vec::new(),
        };
        assert_eq!(header_text(&s), ("feat/rex".into(), None));
        s.repo = Some("22nd".into());
        assert_eq!(header_text(&s).1.as_deref(), Some(" · 22nd"));
    }
}

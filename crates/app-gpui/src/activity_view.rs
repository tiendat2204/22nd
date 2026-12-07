//! The sidebar's Activity mode (G7, ⌘.): the panes that need you (`core.activity_list`, V1's
//! rows: blocked, error, done, working) in place of the column captions and the worktree
//! list. Each row: its status mark, `worktree / tab`, the age, and the program's message on a
//! second line. Click or Enter focuses the pane (in whatever worktree) and the mode stays;
//! ↑ ↓ move the highlight; Esc leaves the mode (the [`ACTIVITY`] key context, whose focus the
//! shell gives the list on entry, so no key of the mode reaches a terminal). The sidebar's
//! head, counts and footer stay as they are.
//!
//! Colour (decision 11): the rows are neutral (the highlight is the `selection` plate, hover
//! the `surface` one); only the status marks carry colour. A Running row's mark animates like
//! the worktree rows' do (a static pie while its program reports progress); every other mark
//! is static, so an idle Activity list draws nothing.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    actions, div, px, AnyElement, App, Div, ElementId, FocusHandle, InteractiveElement as _,
    IntoElement as _, KeyBinding, ParentElement as _, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_core::models::activity::ActivityRow;
use twenty2nd_core::models::measure::TextStyle;
use twenty2nd_core::models::sidebar::{
    SidebarModel, COLS_H, GAP, MARK_W, PAD, ROW_INSET_X, ROW_INSET_Y, ROW_PAD_L, ROW_PAD_R,
};
use twenty2nd_design::fonts::cap_text;
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;
use twenty2nd_proto::SessionId;

use crate::color::hsla;
use crate::keymap::ACTIVITY;
use crate::kit::measure::font_for;
use crate::kit::radius::RADIUS_SM;
use crate::kit::status_mark::{status_mark, still_mark};
use crate::sidebar::{line_height, sidebar, OnAction, SideColors, SidebarState};
use crate::tab_status::SideStill;

actions!(activity, [Up, Down, Open, Leave]);

/// What the list says when no pane needs you.
pub const EMPTY_TEXT: &str = "Nothing needs you";
/// The list's caption.
const CAPTION: &str = "Activity";
/// A row with one line, and with the message under it.
pub const ROW_H: f32 = 30.0;
pub const ROW_H_MSG: f32 = 46.0;
/// The second line's offset from the first.
const LINE_GAP: f32 = 16.0;

/// The Activity keys: ↑ ↓ move, Enter opens, Esc leaves (`Activity` context, inside
/// `Workspace`: ⌘. still toggles from here).
pub fn bind_keys(cx: &mut App) {
    let c = Some(ACTIVITY);
    cx.bind_keys([
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("enter", Open, c),
        KeyBinding::new("escape", Leave, c),
    ]);
}

/// What the list asks of the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityIntent {
    /// ↑ (`-1`) / ↓ (`1`).
    Move(i8),
    /// Enter: the highlighted row.
    Enter,
    /// A click on a row.
    Open(SessionId),
    /// A click elsewhere on the list: it takes the keys back.
    Focus,
    /// Esc.
    Leave,
}

/// The shell's handler for [`ActivityIntent`]s.
pub type OnActivity = Rc<dyn Fn(ActivityIntent, &mut Window, &mut App)>;

/// The list for one frame: its rows (ordered, with ages), the highlighted one, the focus the
/// shell keeps for it, and where intents go.
pub struct ActivityList {
    pub rows: Vec<ActivityRow>,
    pub highlight: Option<usize>,
    pub focus: FocusHandle,
    pub on: OnActivity,
    /// The spinner's phase this frame (a Running row's mark).
    pub phase: f32,
    /// The watched session (`focused_session_now`): its row's mark stands still, as its tab's
    /// does (G1).
    pub watched: Option<SessionId>,
    /// The sidebar's still marks (G1): the Running count does not spin for the watched pane.
    pub still: SideStill,
    /// The rows' scroll (the shell scrolls the highlighted row into view).
    pub scroll: ScrollHandle,
}

/// The Activity colours in `theme` (what the view paints and the contrast pairs read).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActivityColors {
    pub bg: Rgba,
    pub caption: Rgba,
    pub shortcut: Rgba,
    pub place: Rgba,
    pub place_highlight: Rgba,
    pub msg: Rgba,
    pub age: Rgba,
    pub empty: Rgba,
    pub fill_hover: Rgba,
    pub fill_highlight: Rgba,
}

impl ActivityColors {
    pub fn of(theme: &Theme) -> ActivityColors {
        let c = SideColors::of(theme);
        ActivityColors {
            bg: c.bg,
            caption: c.caption,
            shortcut: c.shortcut,
            place: c.row_text,
            place_highlight: c.row_text_selected,
            msg: theme.dim,
            age: theme.dim,
            empty: theme.dim,
            fill_hover: c.row_fill_hover,
            fill_highlight: c.row_fill_selected,
        }
    }
}

/// The sidebar in Activity mode, filled with `fill`: its head, counts and footer as always,
/// `list` in place of the worktree list.
pub fn render(
    model: &SidebarModel,
    state: &SidebarState,
    theme: &Theme,
    on_action: OnAction,
    fill: Rgba,
    mut list: ActivityList,
) -> AnyElement {
    let width = state.width;
    let still = std::mem::take(&mut list.still);
    sidebar(model, state, theme, on_action)
        .fill(fill)
        .still(still)
        .list(list_element(list, theme, width))
        .into_any_element()
}

/// One line of text in `style`, cut with an ellipsis when it does not fit.
fn line(s: impl Into<SharedString>, style: TextStyle, color: Rgba) -> Div {
    let (font, size) = font_for(style);
    div()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .font(font)
        .text_size(px(size))
        .line_height(px(line_height(size)))
        .text_color(hsla(color))
        .child(s.into())
}

/// The caption row, the rows (or the empty text), focused for the Activity keys.
fn list_element(list: ActivityList, theme: &Theme, width: f32) -> AnyElement {
    let c = ActivityColors::of(theme);
    let ActivityList {
        rows,
        highlight,
        focus,
        on,
        phase,
        watched,
        still: _,
        scroll,
    } = list;
    let cap = font_for(TextStyle::Cap).1;
    let head = div()
        .debug_selector(|| "activity-head".into())
        .flex_none()
        .h(px(COLS_H))
        .px(px(PAD))
        .flex()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(hsla(SideColors::of(theme).rule_soft))
        .child(line(cap_text(CAPTION), TextStyle::Mono(cap), c.caption))
        .child(line("esc", TextStyle::Mono(cap), c.shortcut));
    let body: Vec<AnyElement> = if rows.is_empty() {
        vec![div()
            .debug_selector(|| "activity-empty".into())
            .flex_none()
            .h(px(ROW_H * 2.0))
            .flex()
            .items_center()
            .justify_center()
            .child(line(EMPTY_TEXT, TextStyle::Side, c.empty))
            .into_any_element()]
    } else {
        rows.iter()
            .enumerate()
            .map(|(ix, r)| {
                let phase = (Some(r.item.session) != watched).then_some(phase);
                row(r, ix, highlight == Some(ix), theme, width, phase, &on)
            })
            .collect()
    };
    let (up, down, open, leave, take) = (on.clone(), on.clone(), on.clone(), on.clone(), on);
    div()
        .id("activity")
        .debug_selector(|| "activity".into())
        .key_context(ACTIVITY)
        .track_focus(&focus)
        .on_action(move |_: &Up, window, cx| up(ActivityIntent::Move(-1), window, cx))
        .on_action(move |_: &Down, window, cx| down(ActivityIntent::Move(1), window, cx))
        .on_action(move |_: &Open, window, cx| open(ActivityIntent::Enter, window, cx))
        .on_action(move |_: &Leave, window, cx| leave(ActivityIntent::Leave, window, cx))
        // A click anywhere on the list but a row gives it the keys (a row's click hands them
        // to its pane and stops there: one frame either way).
        .on_click(move |_, window, cx| take(ActivityIntent::Focus, window, cx))
        .flex_1()
        .flex_basis(px(0.))
        .min_h_0()
        .flex()
        .flex_col()
        .child(head)
        .child(
            div()
                .id("activity-list")
                .debug_selector(|| "activity-list".into())
                .track_scroll(&scroll)
                .flex_1()
                .flex_basis(px(0.))
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .children(body),
        )
        .into_any_element()
}

/// One row: the mark, `worktree / tab` and the age, the message under them.
fn row(
    r: &ActivityRow,
    ix: usize,
    highlighted: bool,
    theme: &Theme,
    width: f32,
    phase: Option<f32>,
    on: &OnActivity,
) -> AnyElement {
    let c = ActivityColors::of(theme);
    let item = &r.item;
    let id = item.session;
    let h = if item.msg.is_some() { ROW_H_MSG } else { ROW_H };
    let place = format!("{} / {}", item.worktree_label, item.tab_label);
    let place_color = if highlighted {
        c.place_highlight
    } else {
        c.place
    };
    let kind: Option<MarkKind> = item.status.into();
    let text_x = ROW_INSET_X + ROW_PAD_L + MARK_W + GAP / 2.0;
    let text_w = (width - text_x - ROW_INSET_X - ROW_PAD_R).max(0.0);
    let hover = hsla(c.fill_hover);
    let group: SharedString = format!("activity-row-{ix}").into();
    let on = on.clone();
    div()
        .id(ElementId::NamedInteger("activity-row".into(), ix as u64))
        .debug_selector(move || format!("activity-row:{id}"))
        .group(group.clone())
        .relative()
        .flex_none()
        .h(px(h))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on(ActivityIntent::Open(id), window, cx)
        })
        .child(
            div()
                .absolute()
                .left(px(ROW_INSET_X))
                .right(px(ROW_INSET_X))
                .top(px(ROW_INSET_Y))
                .bottom(px(ROW_INSET_Y))
                .rounded(px(RADIUS_SM))
                .when(highlighted, |d| d.bg(hsla(c.fill_highlight)))
                .when(!highlighted, |d| d.group_hover(group, move |s| s.bg(hover))),
        )
        .child(
            div()
                .absolute()
                .left(px(ROW_INSET_X + ROW_PAD_L / 2.0))
                .top_0()
                .h(px(ROW_H))
                .w(px(MARK_W))
                .flex()
                .items_center()
                .justify_center()
                .when_some(kind, |d, k| {
                    // A Running program's progress makes the mark a pie (G37), as its tab's.
                    let pct = item.progress;
                    d.child(match phase {
                        Some(p) => status_mark(k, theme, p, pct).into_any_element(),
                        // The watched pane's mark: no spinner frames for it.
                        None => still_mark(k, theme, pct).into_any_element(),
                    })
                }),
        )
        .child(
            div()
                .absolute()
                .left(px(text_x))
                .w(px(text_w))
                .top_0()
                .h(px(ROW_H))
                .flex()
                .items_center()
                .gap(px(GAP))
                .child(line(place, TextStyle::Side, place_color).flex_1())
                .when(!r.age.is_empty(), |d| {
                    d.child(line(r.age.clone(), TextStyle::Cap, c.age).flex_none())
                }),
        )
        .when_some(item.msg.clone(), |d, msg| {
            d.child(
                div()
                    .absolute()
                    .left(px(text_x))
                    .w(px(text_w))
                    .top(px(LINE_GAP + 4.0))
                    .h(px(ROW_H_MSG - LINE_GAP - 4.0 - ROW_INSET_Y * 2.0))
                    .flex()
                    .items_center()
                    .child(line(msg, TextStyle::Cap, c.msg).flex_1()),
            )
        })
        .into_any_element()
}

/// G7's text/background pairs for `palette::contrast_pairs`.
pub fn contrast_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    let c = ActivityColors::of(theme);
    vec![
        ("activity caption", c.caption, c.bg),
        ("activity esc hint", c.shortcut, c.bg),
        ("activity place", c.place, c.bg),
        ("activity place hovered", c.place, c.fill_hover),
        (
            "activity place highlighted",
            c.place_highlight,
            c.fill_highlight,
        ),
        ("activity message", c.msg, c.bg),
        ("activity message hovered", c.msg, c.fill_hover),
        ("activity message highlighted", c.msg, c.fill_highlight),
        ("activity age", c.age, c.bg),
        ("activity age hovered", c.age, c.fill_hover),
        ("activity age highlighted", c.age, c.fill_highlight),
        ("activity empty", c.empty, c.bg),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::{dark, light};

    #[test]
    fn rows_are_neutral() {
        for theme in [dark(), light()] {
            let c = ActivityColors::of(theme);
            for colour in [c.place, c.place_highlight, c.msg, c.age, c.empty, c.caption] {
                assert!(
                    ![theme.running, theme.waiting, theme.error].contains(&colour),
                    "{}: text is neutral",
                    theme.name
                );
            }
            assert_eq!(c.fill_highlight, theme.selection);
        }
    }
}

//! Rex UI G7: drag a sidebar tab row (spec §3.2 "Drag a tab row").
//!
//! - Every tab row starts a [`DraggedRow`] drag ([`SideDnd::row`] wraps it: `sidebar.rs` only
//!   calls the hooks). gpui draws the [`RowGhost`], the row's capsule, under the pointer.
//! - The list follows the drag (`on_drag_move::<DraggedRow>`) and targets it with
//!   [`row_target`] over core's [`side_layout`] (gpui has no insert-between hit testing):
//!   - over a row's upper or lower half, an insertion line above or below it;
//!   - over its own worktree's header, the top of its list;
//!   - over another worktree's header, that header is tinted, and the tab goes to the end of
//!     its list (Rex's "Move to Session");
//!   - a drop that would change nothing (the row's own place): no target.
//! - The release on the list sends [`SidebarAction::MoveTab`]
//!   (`WorkspaceCore::drop_tab_row`: reorder, or move to another worktree; saved in
//!   `layout.json`). A release anywhere else drops nothing: the panes' and the shell's drops
//!   take other payload types (`DraggedTab`, Finder's `ExternalPaths`), so a row is never
//!   merged into a pane's split, and a Finder folder dropped on the sidebar still adds a repo.
//! - Esc stops it (the shell's capture-phase `drag_key` stops any drag) and the next render
//!   forgets the target, as it does after a release outside the window.
//! - Near the list's top or bottom edge the list scrolls ([`autoscroll_step`]), every frame
//!   while the pointer stays there.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    div, px, AnyElement, App, AppContext as _, Context, DragMoveEvent, ElementId, EntityId,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Point, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_core::models::measure::TextStyle;
use twenty2nd_core::models::sidebar::{
    side_layout, SideList, SideRow, SideSection, SidebarAction, SIDE_CAPSULE_H, SIDE_CAPSULE_INSET,
    SIDE_HEAD_H, SIDE_ROW_H, SIDE_TITLE_X,
};
use twenty2nd_core::workspace::panes::PaneId;
use twenty2nd_design::theme::{t, Theme};
use twenty2nd_design::Rgba;

use crate::color::hsla;
use crate::kit::measure::font_for;
use crate::sidebar::{OnAction, SideColors};

/// The insertion line's thickness.
pub const LINE_H: f32 = 2.0;
/// The list scrolls while the pointer is this close to its top or bottom edge (one row)...
pub const EDGE: f32 = 32.0;
/// ...by up to this much per frame (at the edge itself and beyond it).
pub const MAX_STEP: f32 = 12.0;
/// A tinted header (a drop moves the tab there): the accent at this alpha.
const HEAD_TINT: u8 = 0x33;

/// The gpui payload of a dragged sidebar row: its tab (by a pane of it) and its worktree.
#[derive(Debug, Clone)]
pub struct DraggedRow {
    pub worktree: PathBuf,
    pub pane: PaneId,
    pub label: SharedString,
    /// The sidebar's width (the ghost is the row's capsule).
    pub width: f32,
}

/// The dragged row's ghost: its capsule, where the row was relative to the pointer.
pub struct RowGhost {
    row: DraggedRow,
}

impl Render for RowGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = t();
        let c = SideColors::of(theme);
        let (font, size) = font_for(TextStyle::Side);
        let w = (self.row.width - 2.0 * SIDE_CAPSULE_INSET).max(SIDE_CAPSULE_H);
        div()
            .debug_selector(|| "side-drag-ghost".into())
            .pl(px(SIDE_CAPSULE_INSET))
            .pt(px((SIDE_ROW_H - SIDE_CAPSULE_H) / 2.0))
            .child(
                div()
                    .w(px(w))
                    .h(px(SIDE_CAPSULE_H))
                    .rounded_full()
                    .bg(hsla(c.capsule))
                    .border_t_1()
                    .border_color(hsla(c.capsule_edge))
                    .shadow_md()
                    .flex()
                    .items_center()
                    .pl(px(SIDE_TITLE_X - SIDE_CAPSULE_INSET))
                    .pr(px(12.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .font(font)
                    .text_size(px(size))
                    .text_color(hsla(c.row_text_selected))
                    .child(self.row.label.clone()),
            )
    }
}

/// Where a drop would land: row `at` of `worktree`'s whole list (counted before the move, as
/// `SidebarAction::MoveTab` takes it), and what marks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowTarget {
    pub worktree: PathBuf,
    pub at: usize,
    pub mark: Mark,
}

/// The drop's mark, on a row of the shown list (its index in [`side_layout`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// An insertion line along the row's top, or its bottom.
    Line { row: usize, below: bool },
    /// Another worktree's header, tinted.
    Head(usize),
}

/// The row being dragged and its target; empty while no row is dragged.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowDrop {
    /// The dragged row's worktree and pane, from the drag's start.
    pub drag: Option<(PathBuf, PaneId)>,
    pub target: Option<RowTarget>,
}

/// The row `at` of section `s` of the shown (maybe filtered) list is, in its worktree's whole
/// list (`full`): the same tab's index, past the last shown row the one after it.
fn full_at(full: &SideList, s: &SideSection, at: usize) -> usize {
    let Some(fs) = full.sections.iter().find(|f| f.path == s.path) else {
        return at;
    };
    let pos = |pane: PaneId| fs.rows.iter().position(|r| r.pane == pane);
    match (s.rows.get(at), s.rows.last()) {
        (Some(r), _) => pos(r.pane).unwrap_or(at),
        (None, Some(last)) => pos(last.pane).map_or(fs.rows.len(), |k| k + 1),
        (None, None) => fs.rows.len(),
    }
}

/// The target of the row of `pane` (in worktree `from`) dragged to `y` (from the top of the
/// list's content) over `shown`, the list as drawn; `full` is the unfiltered list. `None` for
/// an empty list or a drop on the row's own place.
pub fn row_target(
    shown: &SideList,
    full: &SideList,
    y: f32,
    from: &Path,
    pane: PaneId,
) -> Option<RowTarget> {
    let layout = side_layout(0.0, shown);
    // Below the last row: its lower half.
    let ix = layout
        .iter()
        .position(|(_, (_, b))| y < *b)
        .or_else(|| layout.len().checked_sub(1))?;
    let (row, (top, bottom)) = layout[ix];
    let lower = y >= (top + bottom) / 2.0;
    let (i, shown_at, mark) = match row {
        SideRow::Head(i) if shown.sections[i].path != from => {
            let s = &shown.sections[i];
            return Some(RowTarget {
                worktree: s.path.clone(),
                at: full_at(full, s, s.rows.len()),
                mark: Mark::Head(ix),
            });
        }
        // Its own header: the top of its list.
        SideRow::Head(i) => (
            i,
            0,
            Mark::Line {
                row: ix,
                below: true,
            },
        ),
        SideRow::Tab(i, j) => (
            i,
            j + usize::from(lower),
            Mark::Line {
                row: ix,
                below: lower,
            },
        ),
    };
    let s = &shown.sections[i];
    let at = full_at(full, s, shown_at);
    if s.path == from {
        let own = full
            .sections
            .iter()
            .find(|f| f.path == from)
            .and_then(|f| f.rows.iter().position(|r| r.pane == pane));
        if own.is_some_and(|k| at == k || at == k + 1) {
            return None;
        }
    }
    Some(RowTarget {
        worktree: s.path.clone(),
        at,
        mark,
    })
}

/// How far the list scrolls this frame (positive: towards its end) with the pointer at `y`
/// over a list from `top` to `bottom`: nothing outside the [`EDGE`] bands, up to
/// [`MAX_STEP`] at the edges and past them.
pub fn autoscroll_step(y: f32, top: f32, bottom: f32) -> f32 {
    if bottom - top < 2.0 * EDGE {
        return 0.0;
    }
    let depth = |d: f32| ((EDGE - d) / EDGE).clamp(0.0, 1.0);
    let up = depth(y - top);
    let down = depth(bottom - y);
    (down - up) * MAX_STEP
}

/// What the closures of one frame share.
struct Shared {
    state: Rc<RefCell<RowDrop>>,
    scroll: ScrollHandle,
    shown: SideList,
    full: SideList,
    on_action: OnAction,
    view: EntityId,
}

impl Shared {
    /// The pointer at `pos` (window coordinates): the target under it, if over the list.
    fn target_at(&self, pos: Point<Pixels>) -> Option<RowTarget> {
        let (from, pane) = self.state.borrow().drag.clone()?;
        let b = self.scroll.bounds();
        if !b.contains(&pos) {
            return None;
        }
        let y = f32::from(pos.y - b.origin.y - self.scroll.offset().y);
        row_target(&self.shown, &self.full, y, &from, pane)
    }

    /// Target the pointer at `pos`; true when the target changed.
    fn retarget(&self, pos: Point<Pixels>) -> bool {
        let target = self.target_at(pos);
        let mut st = self.state.borrow_mut();
        let changed = st.target != target;
        st.target = target;
        changed
    }

    /// The autoscroll step with the pointer at `pos` (0 when it is beside the list).
    fn step(&self, pos: Point<Pixels>) -> f32 {
        let b = self.scroll.bounds();
        let x = f32::from(pos.x);
        if x < f32::from(b.left()) || x >= f32::from(b.right()) {
            return 0.0;
        }
        autoscroll_step(f32::from(pos.y), f32::from(b.top()), f32::from(b.bottom()))
    }
}

/// One frame of the sidebar's row drag; [`SideDnd::frame`] makes it, `sidebar.rs` hooks it
/// into its list and rows.
pub(crate) struct SideDnd {
    shared: Rc<Shared>,
    width: f32,
    line: Rgba,
    head: Rgba,
}

impl SideDnd {
    /// The drag's state for this frame: forgotten when gpui's drag ended (dropped, Esc,
    /// released outside the window); else the list scrolls near its edges and the target
    /// follows the pointer.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn frame(
        state: &Rc<RefCell<RowDrop>>,
        scroll: &ScrollHandle,
        shown: &SideList,
        full: &SideList,
        on_action: &OnAction,
        width: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &App,
    ) -> SideDnd {
        let shared = Rc::new(Shared {
            state: Rc::clone(state),
            scroll: scroll.clone(),
            shown: shown.clone(),
            full: full.clone(),
            on_action: Rc::clone(on_action),
            view: window.current_view(),
        });
        let dragging = state.borrow().drag.is_some();
        if dragging && !cx.has_active_drag() {
            *state.borrow_mut() = RowDrop::default();
        } else if dragging {
            let pos = window.mouse_position();
            let step = shared.step(pos);
            if step != 0.0 {
                let mut offset = scroll.offset();
                let max = scroll.max_offset().y;
                let y = (offset.y - px(step)).max(-max).min(px(0.));
                if y != offset.y {
                    offset.y = y;
                    scroll.set_offset(offset);
                }
                // Keep scrolling while the pointer rests at the edge.
                window.request_animation_frame();
            }
            shared.retarget(pos);
        }
        let mut head = theme.accent;
        head = Rgba::from_rgba_unmultiplied(head.r(), head.g(), head.b(), HEAD_TINT);
        SideDnd {
            shared,
            width,
            line: theme.accent,
            head,
        }
    }

    /// The list follows a dragged row and takes its drop.
    pub(crate) fn list<E: gpui::InteractiveElement>(&self, el: E) -> E {
        let moved = Rc::clone(&self.shared);
        let dropped = Rc::clone(&self.shared);
        el.on_drag_move::<DraggedRow>(move |ev: &DragMoveEvent<DraggedRow>, _, cx| {
            let pos = ev.event.position;
            if moved.retarget(pos) || moved.step(pos) != 0.0 {
                cx.notify(moved.view);
            }
        })
        .on_drop::<DraggedRow>(move |row: &DraggedRow, window, cx| {
            dropped.retarget(window.mouse_position());
            let target = std::mem::take(&mut *dropped.state.borrow_mut()).target;
            if let Some(t) = target {
                (dropped.on_action)(
                    SidebarAction::MoveTab {
                        pane: row.pane,
                        worktree: t.worktree,
                        at: t.at,
                    },
                    window,
                    cx,
                );
            }
            cx.notify(dropped.view);
        })
    }

    /// The list's `rows`, drawn for `layout` over `shown` (`live`: they are its rows, not the
    /// empty state or another list), each wrapped by [`Self::row`].
    pub(crate) fn rows(
        &self,
        layout: &[(SideRow, (f32, f32))],
        shown: &SideList,
        rows: Vec<AnyElement>,
        live: bool,
    ) -> Vec<AnyElement> {
        if !live || rows.len() != layout.len() {
            return rows;
        }
        rows.into_iter()
            .zip(layout)
            .enumerate()
            .map(|(ix, (el, (row, _)))| {
                let tab = match *row {
                    SideRow::Tab(i, j) => {
                        let s = &shown.sections[i];
                        let t = &s.rows[j];
                        Some((s, t.pane, SharedString::from(t.title.clone())))
                    }
                    SideRow::Head(_) => None,
                };
                self.row(ix, *row, el, tab)
            })
            .collect()
    }

    /// Row `ix` of the list (`row`, drawn as `el`): a tab row starts a drag; the drop's mark
    /// is drawn over it.
    fn row(
        &self,
        ix: usize,
        row: SideRow,
        el: AnyElement,
        tab: Option<(&SideSection, PaneId, SharedString)>,
    ) -> AnyElement {
        let h = match row {
            SideRow::Head(_) => SIDE_HEAD_H,
            SideRow::Tab(..) => SIDE_ROW_H,
        };
        let mark = self
            .shared
            .state
            .borrow()
            .target
            .as_ref()
            .map(|t| t.mark)
            .filter(|m| match *m {
                Mark::Line { row, .. } | Mark::Head(row) => row == ix,
            });
        let inset = SIDE_CAPSULE_INSET;
        let w = (self.width - 2.0 * inset).max(0.0);
        let overlay = mark.map(|m| match m {
            Mark::Line { below, .. } => div()
                .debug_selector(|| "side-drop-line".into())
                .absolute()
                .left(px(inset))
                .w(px(w))
                .top(px(if below { h } else { 0.0 } - LINE_H / 2.0))
                .h(px(LINE_H))
                .rounded_full()
                .bg(hsla(self.line)),
            Mark::Head(_) => div()
                .debug_selector(|| "side-drop-head".into())
                .absolute()
                .left(px(inset))
                .w(px(w))
                .top(px((h - SIDE_CAPSULE_H) / 2.0))
                .h(px(SIDE_CAPSULE_H))
                .rounded_full()
                .bg(hsla(self.head)),
        });
        let wrap = div()
            .id(ElementId::NamedInteger("side-drag".into(), ix as u64))
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .child(el)
            .children(overlay);
        match tab {
            Some((s, pane, label)) => {
                let payload = DraggedRow {
                    worktree: s.path.clone(),
                    pane,
                    label,
                    width: self.width,
                };
                let state = Rc::clone(&self.shared.state);
                wrap.on_drag(payload, move |row: &DraggedRow, _, _, cx| {
                    *state.borrow_mut() = RowDrop {
                        drag: Some((row.worktree.clone(), row.pane)),
                        target: None,
                    };
                    let row = row.clone();
                    cx.new(|_| RowGhost { row })
                })
                .into_any_element()
            }
            None => wrap.into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_core::models::sidebar::SideTab;

    fn tab(pane: u64) -> SideTab {
        SideTab {
            pane: PaneId(pane),
            title: format!("t{pane}"),
            cwd: None,
            agent: false,
            panes: 1,
            mark: None,
            selected: false,
        }
    }

    fn section(path: &str, panes: &[u64]) -> SideSection {
        SideSection {
            path: path.into(),
            label: path.into(),
            repo: None,
            dirty: false,
            repo_root: None,
            can_branch: false,
            deletable: false,
            collapsed: false,
            rows: panes.iter().map(|p| tab(*p)).collect(),
        }
    }

    /// `/a`: header (0..32), rows 1, 2, 3 (32..128); `/b`: header (128..160), row 4.
    fn list() -> SideList {
        SideList {
            sections: vec![section("/a", &[1, 2, 3]), section("/b", &[4])],
            ..SideList::default()
        }
    }

    fn at(y: f32, from: &str, pane: u64) -> Option<RowTarget> {
        let l = list();
        row_target(&l, &l, y, Path::new(from), PaneId(pane))
    }

    #[test]
    fn a_rows_halves_put_the_line_above_or_below_it() {
        // Row 1 dragged over row 3's lower half: after it (slot 3), line below layout row 3.
        assert_eq!(
            at(120.0, "/a", 1),
            Some(RowTarget {
                worktree: "/a".into(),
                at: 3,
                mark: Mark::Line {
                    row: 3,
                    below: true
                },
            })
        );
        // Row 3 dragged over row 1's upper half: slot 0, line above layout row 1.
        assert_eq!(
            at(34.0, "/a", 3),
            Some(RowTarget {
                worktree: "/a".into(),
                at: 0,
                mark: Mark::Line {
                    row: 1,
                    below: false
                },
            })
        );
    }

    #[test]
    fn its_own_place_is_no_target() {
        // Row 2 over its own halves, row 1's lower half and row 3's upper half.
        for y in [70.0, 90.0, 60.0, 100.0] {
            assert_eq!(at(y, "/a", 2), None, "y {y}");
        }
        // Row 1 over its own header: already at the top.
        assert_eq!(at(10.0, "/a", 1), None);
        // Row 2 over its own header: to the top.
        assert_eq!(at(10.0, "/a", 2).map(|t| t.at), Some(0));
    }

    #[test]
    fn another_worktrees_header_tints_it_and_appends() {
        assert_eq!(
            at(140.0, "/a", 2),
            Some(RowTarget {
                worktree: "/b".into(),
                at: 1,
                mark: Mark::Head(4),
            })
        );
        // Over its row: before or after it.
        assert_eq!(
            at(165.0, "/a", 2).map(|t| (t.worktree, t.at)),
            Some(("/b".into(), 0))
        );
        // Below the list: after the last row.
        assert_eq!(
            at(500.0, "/a", 2).map(|t| (t.worktree, t.at)),
            Some(("/b".into(), 1))
        );
    }

    #[test]
    fn a_filtered_list_targets_the_whole_lists_rows() {
        let full = list();
        // Only rows 1 and 3 shown: row 3's upper half is before tab 3 (index 2 of /a).
        let shown = SideList {
            sections: vec![section("/a", &[1, 3])],
            ..SideList::default()
        };
        let t = row_target(&shown, &full, 70.0, Path::new("/a"), PaneId(1)).unwrap();
        assert_eq!(t.at, 2);
        // Past the last shown row: after tab 3.
        let t = row_target(&shown, &full, 90.0, Path::new("/a"), PaneId(1)).unwrap();
        assert_eq!(t.at, 3);
    }

    #[test]
    fn autoscroll_runs_only_near_the_edges() {
        assert_eq!(autoscroll_step(200.0, 0.0, 400.0), 0.0);
        assert!(autoscroll_step(390.0, 0.0, 400.0) > 0.0);
        assert!(autoscroll_step(5.0, 0.0, 400.0) < 0.0);
        assert_eq!(autoscroll_step(420.0, 0.0, 400.0), MAX_STEP);
        assert_eq!(autoscroll_step(-20.0, 0.0, 400.0), -MAX_STEP);
        // A list too short for two bands never scrolls.
        assert_eq!(autoscroll_step(5.0, 0.0, 40.0), 0.0);
    }
}

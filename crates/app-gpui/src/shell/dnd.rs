//! Tab drag and drop within and across groups, from spike 4's pattern over gpui's typed drags:
//! - each tab capsule starts a [`DraggedTab`] drag (`on_drag` in `tab_bar.rs`); gpui draws its
//!   [`Ghost`], a capsule, at the pointer;
//! - the shell's root follows every move of it (`on_drag_move::<DraggedTab>`, anywhere in the
//!   window) and asks core's `drop_target` over the last frame's groups ([`Shell::drag_moved`]):
//!   gpui has no edge, gap or insert-between hit testing, so the targeting is 22nd's own;
//! - [`overlay`] marks the target above the terminal views: a 2 px insertion mark for a bar
//!   slot, or a tinted zone with `+` marks for an edge split or the middle of another group
//!   (core's `drop_zone`);
//! - the release goes to `WorkspaceCore::drop_tab` ([`Shell::dropped`]); Esc stops the drag
//!   ([`Shell::drag_key`], before the terminal sees the key); a release outside the window ends
//!   gpui's drag without a drop, which [`Shell::sweep_drag`] notices in render.
//!
//! No Zed workspace or pane code is used.

use gpui::{
    div, px, AnyElement, App, AppContext as _, Context, DragMoveEvent, IntoElement, KeyDownEvent,
    ParentElement as _, Pixels, Point, Render, SharedString, Styled as _, Window,
};
use twenty2nd_core::geom::{pos2, vec2, Pos2, Rect};
use twenty2nd_core::models::group_geom::{drop_target, drop_zone, Drop, GroupGeom};
use twenty2nd_core::models::tabs::{Program, TabDrag, CAP_H, CAP_RADIUS, ICON_BOX, ICON_RADIUS};
use twenty2nd_core::workspace::groups::GroupId;
use twenty2nd_design::theme::t;
use twenty2nd_design::tokens::{MARK_ARM, MARK_STROKE};
use twenty2nd_design::Rgba;

use super::tab_bar::program_glyph;
use super::{place, Recorder, Shell};
use crate::color::hsla;
use crate::fonts::MONO;
use crate::palette::Palette;

/// The ghost sits this far right of and below the pointer (egui's ghost).
const GHOST_AT: (f32, f32) = (12.0, 8.0);
/// The widest ghost (its title is cut with `…`).
const GHOST_MAX_W: f32 = 260.0;
/// The `+` marks sit this far inside a drop zone's corners.
const MARK_INSET: f32 = 6.0;
/// The drop zone's tint: `fg` at this alpha (egui's `drop_tint`, 8 %).
const TINT_ALPHA: u8 = 0x14;

/// The gpui drag payload of a tab: core's [`TabDrag`] (its bar, index and key), its label and
/// program for the ghost.
#[derive(Debug, Clone)]
pub struct DraggedTab {
    pub drag: TabDrag,
    pub label: SharedString,
    pub program: Program,
}

impl DraggedTab {
    /// The ghost gpui draws at the pointer; `offset` is where the press was in the capsule.
    pub fn ghost(&self, offset: Point<Pixels>, cx: &mut App) -> gpui::Entity<Ghost> {
        let tab = self.clone();
        cx.new(|_| Ghost { tab, offset })
    }
}

/// The dragged tab's ghost: a capsule (its program plate and title) beside the pointer.
pub struct Ghost {
    tab: DraggedTab,
    offset: Point<Pixels>,
}

impl Render for Ghost {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = t();
        let p = Palette::of(theme);
        // gpui puts this view's origin at the pointer less the press offset: pad it back.
        div()
            .pl(self.offset.x + px(GHOST_AT.0))
            .pt(self.offset.y + px(GHOST_AT.1))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(CAP_H))
                    .max_w(px(GHOST_MAX_W))
                    .pl(px(5.))
                    .pr(px(12.))
                    .rounded(px(f32::from(CAP_RADIUS)))
                    .bg(hsla(theme.card))
                    .shadow_md()
                    .font_family(MONO)
                    .text_size(px(13.))
                    .text_color(hsla(theme.fg))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_none()
                            .size(px(ICON_BOX))
                            .rounded(px(f32::from(ICON_RADIUS)))
                            .bg(hsla(p.plate))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(program_glyph(self.tab.program, 14.0, p.glyph_on, window)),
                    )
                    .child(
                        div()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(self.tab.label.clone()),
                    ),
            )
    }
}

/// The tab being dragged and where it would land; empty while nothing is dragged.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DropState {
    pub target: Option<Drop>,
    /// The drag, once the pointer moved with it.
    pub drag: Option<TabDrag>,
}

impl DropState {
    /// `drag` is at `pos` over `geoms` (its own group `from`): the target is core's, less a
    /// drop that changes nothing (its own group's middle). True when anything changed.
    pub fn moved(
        &mut self,
        drag: &TabDrag,
        pos: Pos2,
        geoms: &[GroupGeom],
        from: Option<GroupId>,
    ) -> bool {
        let target =
            drop_target(pos, geoms).filter(|t| from.is_none_or(|from| !t.is_noop_for(from)));
        let next = DropState {
            target,
            drag: Some(drag.clone()),
        };
        let changed = *self != next;
        *self = next;
        changed
    }

    /// Forget the drag; true when there was one.
    pub fn clear(&mut self) -> bool {
        let was = *self != DropState::default();
        *self = DropState::default();
        was
    }
}

/// The drop overlay for `state` over `geoms`, recorded in the frame; `None` without a target.
pub fn overlay(state: &DropState, geoms: &[GroupGeom], rec: &mut Recorder) -> Option<AnyElement> {
    let target = state.target?;
    let zone = drop_zone(target, geoms)?;
    let mark = matches!(target, Drop::Insert { .. });
    rec.frame.drop = Some((zone, mark));
    let theme = t();
    if mark {
        return Some(place(zone).bg(hsla(theme.fg)).into_any_element());
    }
    let fg = theme.fg;
    let tint = Rgba::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), TINT_ALPHA);
    let inner = zone.shrink(MARK_INSET);
    let mut el = place(zone).bg(hsla(tint));
    for c in [
        inner.min,
        pos2(inner.max.x, inner.min.y),
        pos2(inner.min.x, inner.max.y),
        inner.max,
    ] {
        // Zone-local: the `+` mark's two strokes.
        let c = pos2(c.x - zone.min.x, c.y - zone.min.y);
        let h = MARK_ARM / 2.0;
        for r in [
            Rect::from_min_size(
                pos2(c.x - h, c.y - MARK_STROKE / 2.0),
                vec2(MARK_ARM, MARK_STROKE),
            ),
            Rect::from_min_size(
                pos2(c.x - MARK_STROKE / 2.0, c.y - h),
                vec2(MARK_STROKE, MARK_ARM),
            ),
        ] {
            el = el.child(place(r).bg(hsla(fg)));
        }
    }
    Some(el.into_any_element())
}

impl Shell {
    /// The tab being dragged and its target (tests).
    pub fn drop_state(&self) -> &DropState {
        &self.dnd
    }

    /// The pointer moved with a tab: target it (repainting only when the target changed).
    pub(crate) fn drag_moved(
        &mut self,
        ev: &DragMoveEvent<DraggedTab>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = ev.dragged_item().downcast_ref::<DraggedTab>() else {
            return;
        };
        let pos = Pos2::new(
            f32::from(ev.event.position.x),
            f32::from(ev.event.position.y),
        );
        let changed = self.retarget(&tab.drag, pos);
        if changed {
            cx.notify();
        }
    }

    /// Target `drag` at `pos` (nothing while the epoch is unknown).
    fn retarget(&mut self, drag: &TabDrag, pos: Pos2) -> bool {
        let (from, pending) = self
            .core
            .with(|core| (core.drag_source_group(drag), core.epoch_pending));
        let geoms: &[GroupGeom] = if pending { &[] } else { &self.ui.geoms };
        self.dnd.moved(drag, pos, geoms, from)
    }

    /// The tab was released in the window: move it to the target under the pointer.
    pub(crate) fn dropped(
        &mut self,
        tab: &DraggedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = window.mouse_position();
        self.retarget(&tab.drag, Pos2::new(f32::from(at.x), f32::from(at.y)));
        let target = self.dnd.target;
        self.dnd.clear();
        if let Some(target) = target {
            self.core.with_mut(|core| {
                if !core.epoch_pending {
                    core.drop_tab(&tab.drag, target);
                    // A pump turn schedules the layout save (none when nothing moved).
                    core.waker.wake();
                }
            });
        }
        cx.notify();
    }

    /// Esc while a tab is dragged stops the drag; the key goes no further (never to the
    /// terminal). Runs in the capture phase, before the focused view.
    pub(crate) fn drag_key(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ev.keystroke.key != "escape" || !cx.has_active_drag() {
            return;
        }
        cx.stop_active_drag(window);
        self.dnd.clear();
        cx.stop_propagation();
        cx.notify();
    }

    /// The window lost activation (another app came forward): stop any tab drag.
    pub(crate) fn drag_window_activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_window_active() {
            return;
        }
        let stopped = cx.stop_active_drag(window);
        if self.dnd.clear() || stopped {
            cx.notify();
        }
    }

    /// A drag that ended without a drop (released outside the window): forget it.
    pub(crate) fn sweep_drag(&mut self, cx: &App) {
        if !cx.has_active_drag() {
            self.dnd.clear();
        }
    }
}

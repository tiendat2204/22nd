//! Dividers: nothing is drawn (the gap shows the window background); a strip over the gap and
//! a little of each side takes the press and resizes. The drag itself runs on the shell's
//! root (`Shell::divider_moved`): the pointer's place in the split becomes a ratio
//! (core's `divider_ratio`), which the core clamps (`drag_group_divider` keeps every group
//! usable; `drag_pane_divider` keeps the ratio's bounds). A press in the gap also keeps the
//! click from any pane.

use gpui::{
    AnyElement, CursorStyle, InteractiveElement as _, IntoElement, MouseButton, Styled as _,
};
use twenty2nd_core::geom::Pos2;
use twenty2nd_core::models::group_geom::divider_ratio;
use twenty2nd_core::workspace::panes::Dir;
use twenty2nd_core::workspace::WorkspaceCore;

use super::groups::{DividerKind, DividerPlan};
use super::{place, Act, Intent, Recorder};

/// The divider's drag strip; `name` is its debug selector.
pub fn divider(plan: &DividerPlan, name: String, act: &Act, rec: &mut Recorder) -> AnyElement {
    rec.frame.dividers.push((name.clone(), plan.hit));
    let act = act.clone();
    let start = plan.clone();
    let cursor = match plan.dir {
        Dir::Right => CursorStyle::ResizeLeftRight,
        Dir::Down => CursorStyle::ResizeUpDown,
    };
    place(plan.hit)
        .debug_selector(move || name.clone())
        .cursor(cursor)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
            act(Intent::DividerStart(start.clone()), window, cx);
        })
        .into_any_element()
}

/// Move divider `d` so the gap's middle sits at `pos`.
pub fn drag_to(core: &mut WorkspaceCore, d: &DividerPlan, pos: Pos2) {
    match &d.kind {
        DividerKind::Group { path, area } => {
            if let Some(a) = area {
                core.drag_group_divider(path, d.dir, Some(*a), divider_ratio(pos, d.dir, *a));
            }
        }
        DividerKind::Pane { group, path, area } => {
            if let Some(a) = area {
                core.drag_pane_divider(*group, path, divider_ratio(pos, d.dir, *a));
            }
        }
    }
}

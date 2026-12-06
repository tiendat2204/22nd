//! [`FrameCache`]: the layout the frontend drew last frame, which the core's operations read
//! (splits check the room they would leave, the launcher hangs under a `+` plate), and the
//! minimum sizes a split or a divider drag must leave.

use std::collections::HashMap;

use twenty2nd_design::tokens::{LAYOUT_PANE_GAP, LAYOUT_PANE_HEADER_HEIGHT};

use crate::commands::Platform;
use crate::geom::{vec2, Pos2, Rect, Vec2};
use crate::models::frame::{frame_layout, FrameLayout};
use crate::models::group_geom::{BAR_H, SIDE_TABS_MAX};
use crate::models::tabs::TabBarRects;
use crate::prefs::settings::TabBarPosition;
use crate::workspace::core::WorkspaceCore;
use crate::workspace::groups::GroupId;

pub const PANE_HEAD_H: f32 = LAYOUT_PANE_HEADER_HEIGHT;
/// Smallest pane a split may create (about 20 columns by 4 rows plus the header).
pub const MIN_PANE: Vec2 = vec2(180.0, PANE_HEAD_H + 80.0);
/// Smallest tab group a group split may create: a minimum pane under a tab bar.
/// Narrowest a group may be dragged to: its bar keeps `…` and a slice of the active tab.
pub const MIN_GROUP_W: f32 = 140.0;
/// A group's smallest size: its bar over a minimum pane with the pane gap around it.
pub const MIN_GROUP: Vec2 = vec2(
    MIN_PANE.x + 2.0 * LAYOUT_PANE_GAP,
    BAR_H + MIN_PANE.y + 2.0 * LAYOUT_PANE_GAP,
);

/// A group's smallest size with its tabs at `position`: with a Left / Right column (at most
/// `SIDE_TABS_MAX` of the group) the group is wide enough for a minimum pane beside it
/// (review B4); its column is then over 120 px.
pub fn min_group(position: TabBarPosition) -> Vec2 {
    match position {
        TabBarPosition::Above | TabBarPosition::Below => MIN_GROUP,
        TabBarPosition::Left | TabBarPosition::Right => {
            vec2(MIN_GROUP.x / (1.0 - SIDE_TABS_MAX), MIN_GROUP.y - BAR_H)
        }
    }
}

/// Narrowest a group may be dragged to with its tabs at `position`.
pub fn min_group_w(position: TabBarPosition) -> f32 {
    match position {
        TabBarPosition::Above | TabBarPosition::Below => MIN_GROUP_W,
        TabBarPosition::Left | TabBarPosition::Right => min_group(position).x,
    }
}

/// `ratio` kept so that neither side of a split `extent` long is under `min` (no limit when
/// `extent` cannot hold two of them).
pub fn min_extent_ratio(ratio: f32, extent: f32, min: f32) -> f32 {
    if extent < 2.0 * min {
        return ratio;
    }
    ratio.clamp(min / extent, 1.0 - min / extent)
}

/// What the frontend laid out last frame (window points). It writes these after its layout
/// ([`WorkspaceCore::frame_mut`]); the core reads them for the next operations.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameCache {
    /// Pane area of the last frame, used to check splits.
    pub panes_area: Rect,
    /// The main column (tab bars and panes) of the last frame, which the groups divide.
    pub groups_area: Rect,
    /// Each group's body (beside its bar) in the last frame.
    pub group_bodies: Vec<(GroupId, Rect)>,
    /// Each group's tab bar in the last frame (`Rect::NOTHING` while the bars are hidden).
    pub group_bars: Vec<(GroupId, Rect)>,
    /// Each group's pane area (its body inside the gap) in the last frame, used to check
    /// in-tab splits.
    pub pane_areas: Vec<(GroupId, Rect)>,
    /// The window frame as last drawn (its title strip follows the tab bar settings).
    pub frame: FrameLayout,
    /// Each group bar's rects as last drawn. A bar drawn this frame replaces its entry as a
    /// whole (`new_plate: None` when it drew no `+` plate); bars not drawn keep theirs.
    pub tab_rects: HashMap<GroupId, TabBarRects>,
}

impl Default for FrameCache {
    fn default() -> Self {
        FrameCache {
            panes_area: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            groups_area: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 636.0)),
            group_bodies: Vec::new(),
            group_bars: Vec::new(),
            pane_areas: Vec::new(),
            frame: frame_layout(Rect::default(), Platform::CURRENT, false),
            tab_rects: HashMap::new(),
        }
    }
}

impl WorkspaceCore {
    /// The layout cache the frontend writes after its layout each frame.
    pub fn frame_mut(&mut self) -> &mut FrameCache {
        &mut self.cache
    }

    pub fn frame(&self) -> &FrameCache {
        &self.cache
    }

    /// The focused group's pane area in the last frame (the whole pane area before one is
    /// drawn).
    pub fn focused_body(&self) -> Rect {
        let focused = self
            .layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .map(|w| w.focused);
        self.cache
            .pane_areas
            .iter()
            .find(|(g, _)| Some(*g) == focused)
            .map_or(self.cache.panes_area, |(_, r)| *r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_group_holds_a_min_pane_beside_a_side_column() {
        let side = min_group(TabBarPosition::Left);
        assert!(side.x * (1.0 - SIDE_TABS_MAX) >= MIN_GROUP.x - 0.01);
        assert_eq!(side.y, MIN_GROUP.y - BAR_H);
        assert_eq!(min_group(TabBarPosition::Below), MIN_GROUP);
        assert_eq!(min_group_w(TabBarPosition::Above), MIN_GROUP_W);
        assert_eq!(min_group_w(TabBarPosition::Right), side.x);
    }

    #[test]
    fn min_extent_ratio_keeps_both_sides_usable() {
        assert_eq!(min_extent_ratio(0.01, 1000.0, 100.0), 0.1);
        assert_eq!(min_extent_ratio(0.99, 1000.0, 100.0), 0.9);
        assert_eq!(min_extent_ratio(0.5, 1000.0, 100.0), 0.5);
        // Too small for two: no limit.
        assert_eq!(min_extent_ratio(0.01, 150.0, 100.0), 0.01);
    }
}

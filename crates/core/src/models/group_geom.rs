//! Tab group geometry and drag-and-drop targeting: each group is a tab bar over a body;
//! a dragged tab lands in a bar (at a slot), in a body's middle (end of that group), or on a
//! body's edge (a new group on that side), or in the pane gap between groups (the nearer
//! one). Geometry only: the frontend hit-tests with these and paints the zone.

use twenty2nd_design::tokens::{LAYOUT_PANE_GAP, LAYOUT_TITLE_HEIGHT};

use crate::geom::{pos2, vec2, Pos2, Rect};
use crate::models::tabs;
use crate::prefs::settings::TabBarPosition;
use crate::workspace::groups::{GroupId, Side};
use crate::workspace::panes::{Dir, DIVIDER, DIVIDER_HIT};

/// Height of a group's tab bar (the title row's height, so one group looks as before).
pub const BAR_H: f32 = LAYOUT_TITLE_HEIGHT;
/// Share of a body's width / height, from each edge, that splits instead of joining.
pub const EDGE: f32 = 0.25;
/// Width of the insertion mark in a bar (its height in a vertical one).
const MARK_W: f32 = 2.0;

/// Width of a Left / Right tab column (at most 40 % of its group).
pub const SIDE_TABS_W: f32 = 200.0;

/// A Left / Right column never takes more than this share of its group's width.
pub const SIDE_TABS_MAX: f32 = 0.4;

/// A group's bar and body in `rect`, the bar at `position`: a `BAR_H` row over (Above) or
/// under (Below) the body, or a `SIDE_TABS_W` column (at most 40 % of the group) beside it.
pub fn bar_and_body(rect: Rect, position: TabBarPosition) -> (Rect, Rect) {
    let side_w = SIDE_TABS_W.min(rect.width() * SIDE_TABS_MAX).max(0.0);
    match position {
        TabBarPosition::Above => {
            let split = (rect.min.y + BAR_H).min(rect.max.y);
            (
                Rect::from_min_max(rect.min, pos2(rect.max.x, split)),
                Rect::from_min_max(pos2(rect.min.x, split), rect.max),
            )
        }
        TabBarPosition::Below => {
            let split = (rect.max.y - BAR_H).max(rect.min.y);
            (
                Rect::from_min_max(pos2(rect.min.x, split), rect.max),
                Rect::from_min_max(rect.min, pos2(rect.max.x, split)),
            )
        }
        TabBarPosition::Left => {
            let split = rect.min.x + side_w;
            (
                Rect::from_min_max(rect.min, pos2(split, rect.max.y)),
                Rect::from_min_max(pos2(split, rect.min.y), rect.max),
            )
        }
        TabBarPosition::Right => {
            let split = rect.max.x - side_w;
            (
                Rect::from_min_max(pos2(split, rect.min.y), rect.max),
                Rect::from_min_max(rect.min, pos2(split, rect.max.y)),
            )
        }
    }
}

/// Where a group's panes go in its `body`: inside the pane gap, except along an edge that
/// meets another group, where the group divider already is that gap. `column` is the area
/// the groups share; `bar` the group's tab bar (`Rect::NOTHING` when hidden), whose edge
/// keeps the gap.
pub fn pane_area(body: Rect, column: Rect, bar: Rect) -> Rect {
    let gap = LAYOUT_PANE_GAP;
    // A gap on the column's outer edges and on the edge the group's bar is on.
    let outer = |edge: f32, of_column: f32, of_bar: f32| {
        if (edge - of_column).abs() <= 0.5 || (edge - of_bar).abs() <= 0.5 {
            gap
        } else {
            0.0
        }
    };
    let min = pos2(
        body.min.x + outer(body.min.x, column.min.x, bar.max.x),
        body.min.y + outer(body.min.y, column.min.y, bar.max.y),
    );
    let max = pos2(
        body.max.x - outer(body.max.x, column.max.x, bar.min.x),
        body.max.y - outer(body.max.y, column.max.y, bar.min.y),
    );
    Rect::from_min_max(min, pos2(max.x.max(min.x), max.y.max(min.y)))
}

/// The parts of `body` around `area` (inside it): top, bottom, left, right. A click there
/// (the pane gap) focuses no pane.
pub fn gap_strips(body: Rect, area: Rect) -> [Rect; 4] {
    [
        Rect::from_min_max(body.min, pos2(body.max.x, area.min.y)),
        Rect::from_min_max(pos2(body.min.x, area.max.y), body.max),
        Rect::from_min_max(pos2(body.min.x, area.min.y), pos2(area.min.x, area.max.y)),
        Rect::from_min_max(pos2(area.max.x, area.min.y), pos2(body.max.x, area.max.y)),
    ]
}

/// A divider's drag strip: the whole gap `div` and a little of the panes either side.
pub fn divider_hit(div: Rect, dir: Dir) -> Rect {
    let half = (DIVIDER_HIT - DIVIDER) / 2.0;
    match dir {
        Dir::Right => Rect::from_min_max(
            pos2(div.min.x - half, div.min.y),
            pos2(div.max.x + half, div.max.y),
        ),
        Dir::Down => Rect::from_min_max(
            pos2(div.min.x, div.min.y - half),
            pos2(div.max.x, div.max.y + half),
        ),
    }
}

/// The ratio a divider dragged to `pos` asks for in its `dir` split of `split`: the pointer
/// holds the middle of the gap (`split_rect` puts the gap's start at
/// `min + (extent - DIVIDER) * ratio`).
pub fn divider_ratio(pos: Pos2, dir: Dir, split: Rect) -> f32 {
    let half = DIVIDER / 2.0;
    match dir {
        Dir::Right => (pos.x - split.min.x - half) / (split.width() - DIVIDER).max(1.0),
        Dir::Down => (pos.y - split.min.y - half) / (split.height() - DIVIDER).max(1.0),
    }
}

/// Whether `pos` is level with `g`'s bar: in its column (vertical) or its row (inclusive).
fn beside_bar(g: &GroupGeom, pos: Pos2) -> bool {
    let ((lo, hi), at) = if g.vertical {
        (g.bar.x_range(), pos.x)
    } else {
        (g.bar.y_range(), pos.y)
    };
    lo <= at && at <= hi
}

/// One group on screen, as the drop targeting needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupGeom {
    pub id: GroupId,
    pub bar: Rect,
    pub body: Rect,
    /// Tabs the bar shows: (index, visible rect) ([`tabs::TabBarRects::visible`]).
    pub tabs: Vec<(usize, Rect)>,
    pub count: usize,
    /// A Left / Right column: slots run top to bottom.
    pub vertical: bool,
}

/// Where a dragged tab would land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drop {
    /// Into `group` at `slot`.
    Insert { group: GroupId, slot: usize },
    /// Into a new group on `side` of `group`.
    Split { group: GroupId, side: Side },
    /// The middle of `group`'s body: to the end of that group (nothing, for its own group).
    Join { group: GroupId },
}

impl Drop {
    /// Whether dropping a tab of group `from` here would change nothing (a body's middle of
    /// its own group). Own-slot bar drops are refused by the model instead.
    pub fn is_noop_for(self, from: GroupId) -> bool {
        matches!(self, Drop::Join { group } if group == from)
    }
}

/// The drop target under `pos`, if any.
pub fn drop_target(pos: Pos2, groups: &[GroupGeom]) -> Option<Drop> {
    for g in groups {
        if g.bar.contains(pos) {
            return Some(Drop::Insert {
                group: g.id,
                slot: tabs::drop_slot_at(&g.tabs, g.count, pos, g.vertical),
            });
        }
        if g.body.contains(pos) {
            let b = g.body;
            let fx = (pos.x - b.min.x) / b.width().max(1.0);
            let fy = (pos.y - b.min.y) / b.height().max(1.0);
            // The nearest edge, if within `EDGE` of it.
            let edges = [
                (fx, Side::Left),
                (1.0 - fx, Side::Right),
                (fy, Side::Top),
                (1.0 - fy, Side::Bottom),
            ];
            let (d, side) = edges
                .into_iter()
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .expect("four edges");
            return Some(if d < EDGE {
                Drop::Split { group: g.id, side }
            } else {
                Drop::Join { group: g.id }
            });
        }
    }
    gap_target(pos, groups)
}

/// A pointer in the pane gap between groups (in no bar or body): the nearer group, in its bar
/// row at the nearest slot, else a split on its edge facing the pointer.
fn gap_target(pos: Pos2, groups: &[GroupGeom]) -> Option<Drop> {
    // Only between groups: never outside the column they share (the sidebar, the status line).
    let all = groups
        .iter()
        .map(|g| g.bar.union(g.body))
        .reduce(Rect::union)?;
    if !all.contains(pos) {
        return None;
    }
    let g = groups
        .iter()
        .map(|g| (g.bar.union(g.body).distance_to_pos(pos), g))
        .filter(|(d, _)| *d <= LAYOUT_PANE_GAP)
        .min_by(|a, b| a.0.total_cmp(&b.0))?
        .1;
    if beside_bar(g, pos) {
        return Some(Drop::Insert {
            group: g.id,
            slot: tabs::drop_slot_at(&g.tabs, g.count, pos, g.vertical),
        });
    }
    let b = g.body;
    let side = if pos.x < b.min.x {
        Side::Left
    } else if pos.x > b.max.x {
        Side::Right
    } else if pos.y > b.max.y {
        Side::Bottom
    } else {
        Side::Top
    };
    Some(Drop::Split { group: g.id, side })
}

/// The area the overlay marks for `drop`: the half of the body a split gives the new group,
/// the whole body for joining a group's end from its body, an insertion mark in a bar.
pub fn drop_zone(drop: Drop, groups: &[GroupGeom]) -> Option<Rect> {
    match drop {
        Drop::Split { group, side } => {
            let b = groups.iter().find(|g| g.id == group)?.body;
            let c = b.center();
            Some(match side {
                Side::Left => Rect::from_min_max(b.min, pos2(c.x, b.max.y)),
                Side::Right => Rect::from_min_max(pos2(c.x, b.min.y), b.max),
                Side::Top => Rect::from_min_max(b.min, pos2(b.max.x, c.y)),
                Side::Bottom => Rect::from_min_max(pos2(b.min.x, c.y), b.max),
            })
        }
        Drop::Insert { group, slot } if groups.iter().any(|g| g.id == group && g.vertical) => {
            let g = groups.iter().find(|g| g.id == group)?;
            let y = tabs::slot_pos(&g.tabs, slot, g.bar, true);
            let h = MARK_W.min(g.bar.height().max(0.0));
            let y = y.clamp(g.bar.min.y, (g.bar.max.y - h).max(g.bar.min.y));
            Some(Rect::from_min_size(
                pos2(g.bar.min.x, y),
                vec2(g.bar.width().max(0.0), h),
            ))
        }
        Drop::Insert { group, slot } => {
            let g = groups.iter().find(|g| g.id == group)?;
            let x = tabs::slot_x(&g.tabs, slot, g.bar);
            // A bar narrower than the mark gets a mark as wide as the bar: clamp needs min <= max.
            let w = MARK_W.min(g.bar.width().max(0.0));
            // An inverted bar (min past max) gets a zero-width mark at its left edge.
            let x = x.clamp(g.bar.min.x, (g.bar.max.x - w).max(g.bar.min.x));
            Some(Rect::from_min_size(
                pos2(x, g.bar.min.y),
                vec2(w, g.bar.height()),
            ))
        }
        Drop::Join { group } => Some(groups.iter().find(|g| g.id == group)?.body),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_area_keeps_the_gap_on_outer_and_bar_edges_only() {
        let column = Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 600.0));
        let (bar, body) = bar_and_body(
            Rect::from_min_max(pos2(0.0, 0.0), pos2(500.0, 600.0)),
            TabBarPosition::Above,
        );
        let g = LAYOUT_PANE_GAP;
        let area = pane_area(body, column, bar);
        // Left (column edge) and top (the bar's edge) and bottom keep the gap; the right edge
        // meets the next group, whose divider is the gap.
        assert_eq!(
            area,
            Rect::from_min_max(pos2(g, BAR_H + g), pos2(500.0, 600.0 - g))
        );
        let [top, bottom, left, right] = gap_strips(body, area);
        assert_eq!(top.height(), g);
        assert_eq!(bottom.height(), g);
        assert_eq!(left.width(), g);
        assert_eq!(right.width(), 0.0);
    }

    #[test]
    fn divider_ratio_inverts_split_rect() {
        let split = Rect::from_min_max(pos2(100.0, 50.0), pos2(900.0, 650.0));
        for (dir, ratio) in [(Dir::Right, 0.3), (Dir::Down, 0.7)] {
            let (_, _, div) = crate::workspace::panes::split_rect(split, dir, ratio);
            let got = divider_ratio(div.center(), dir, split);
            assert!((got - ratio).abs() < 1e-4, "{dir:?}: {got}");
            let hit = divider_hit(div, dir);
            assert!(hit.contains_rect(div));
            assert_eq!(
                hit.width() * hit.height() > div.width() * div.height(),
                true
            );
        }
    }

    fn bar_and_body_above(rect: Rect) -> (Rect, Rect) {
        bar_and_body(rect, TabBarPosition::Above)
    }

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    /// Two groups side by side, 0..500 and 501..1000; tabs 100 wide.
    fn geoms() -> Vec<GroupGeom> {
        let g = |id: u64, x0: f32, x1: f32, n: usize| {
            let (bar, body) = bar_and_body_above(r(x0, 0.0, x1, 600.0));
            GroupGeom {
                id: GroupId(id),
                bar,
                body,
                tabs: (0..n)
                    .map(|i| {
                        let x = x0 + i as f32 * 100.0;
                        (i, r(x, 0.0, x + 100.0, BAR_H))
                    })
                    .collect(),
                count: n,
                vertical: false,
            }
        };
        vec![g(1, 0.0, 500.0, 3), g(2, 501.0, 1000.0, 1)]
    }

    #[test]
    fn a_drop_in_the_gap_between_groups_targets_the_nearer_group() {
        use twenty2nd_design::tokens::LAYOUT_PANE_GAP as GAP;
        let g = |id: u64, x0: f32, x1: f32| {
            let (bar, body) = bar_and_body_above(r(x0, 0.0, x1, 600.0));
            GroupGeom {
                id: GroupId(id),
                bar,
                body,
                tabs: vec![(0, r(x0, 0.0, x0 + 100.0, BAR_H))],
                count: 1,
                vertical: false,
            }
        };
        // 0..500, the gap, then 508..1000.
        let geoms = vec![g(1, 0.0, 500.0), g(2, 500.0 + GAP, 1000.0)];
        let at = |x, y| drop_target(pos2(x, y), &geoms);
        assert_eq!(
            at(502.0, 300.0),
            Some(Drop::Split {
                group: GroupId(1),
                side: Side::Right
            })
        );
        assert_eq!(
            at(506.0, 300.0),
            Some(Drop::Split {
                group: GroupId(2),
                side: Side::Left
            })
        );
        // In the bar row: the nearer bar, at its nearest slot.
        assert_eq!(
            at(506.0, 10.0),
            Some(Drop::Insert {
                group: GroupId(2),
                slot: 0
            })
        );
        // Farther out than a gap: nothing.
        assert_eq!(at(1100.0, 300.0), None);
    }

    #[test]
    fn bar_sits_over_body() {
        let (bar, body) = bar_and_body_above(r(0.0, 0.0, 100.0, 300.0));
        assert_eq!(bar, r(0.0, 0.0, 100.0, BAR_H));
        assert_eq!(body, r(0.0, BAR_H, 100.0, 300.0));
        let (bar, body) = bar_and_body_above(r(0.0, 0.0, 100.0, 10.0));
        assert_eq!(bar.height(), 10.0);
        assert_eq!(body.height(), 0.0);
    }

    #[test]
    fn bar_drops_insert_at_the_slot_under_the_pointer() {
        let g = geoms();
        let at = |x| drop_target(pos2(x, 10.0), &g);
        assert_eq!(
            at(10.0),
            Some(Drop::Insert {
                group: GroupId(1),
                slot: 0
            })
        );
        assert_eq!(
            at(160.0),
            Some(Drop::Insert {
                group: GroupId(1),
                slot: 2
            })
        );
        assert_eq!(
            at(480.0),
            Some(Drop::Insert {
                group: GroupId(1),
                slot: 3
            })
        );
        assert_eq!(
            at(700.0),
            Some(Drop::Insert {
                group: GroupId(2),
                slot: 1
            })
        );
        assert_eq!(
            at(520.0),
            Some(Drop::Insert {
                group: GroupId(2),
                slot: 0
            })
        );
    }

    #[test]
    fn body_edges_split_and_the_middle_joins() {
        let g = geoms();
        let at = |x, y| drop_target(pos2(x, y), &g);
        assert_eq!(
            at(20.0, 300.0),
            Some(Drop::Split {
                group: GroupId(1),
                side: Side::Left
            })
        );
        assert_eq!(
            at(480.0, 300.0),
            Some(Drop::Split {
                group: GroupId(1),
                side: Side::Right
            })
        );
        assert_eq!(
            at(250.0, 60.0),
            Some(Drop::Split {
                group: GroupId(1),
                side: Side::Top
            })
        );
        assert_eq!(
            at(750.0, 590.0),
            Some(Drop::Split {
                group: GroupId(2),
                side: Side::Bottom
            })
        );
        assert_eq!(at(750.0, 300.0), Some(Drop::Join { group: GroupId(2) }));
        assert_eq!(at(750.0, 700.0), None);
        // The middle of a tab's own group changes nothing; another group's middle does.
        assert!(Drop::Join { group: GroupId(2) }.is_noop_for(GroupId(2)));
        assert!(!Drop::Join { group: GroupId(2) }.is_noop_for(GroupId(1)));
        assert!(!Drop::Split {
            group: GroupId(2),
            side: Side::Left
        }
        .is_noop_for(GroupId(2)));
    }

    #[test]
    fn zones_cover_the_half_a_split_gives() {
        let g = geoms();
        let body = g[0].body;
        let left = drop_zone(
            Drop::Split {
                group: GroupId(1),
                side: Side::Left,
            },
            &g,
        )
        .unwrap();
        assert_eq!(left.min, body.min);
        assert_eq!(left.max.x, body.center().x);
        let bottom = drop_zone(
            Drop::Split {
                group: GroupId(2),
                side: Side::Bottom,
            },
            &g,
        )
        .unwrap();
        assert_eq!(bottom.max, g[1].body.max);
        let mark = drop_zone(
            Drop::Insert {
                group: GroupId(1),
                slot: 1,
            },
            &g,
        )
        .unwrap();
        assert_eq!((mark.min.x, mark.width()), (100.0, MARK_W));
        let end = drop_zone(
            Drop::Insert {
                group: GroupId(1),
                slot: 3,
            },
            &g,
        )
        .unwrap();
        assert_eq!(end.min.x, 300.0);
        assert_eq!(
            drop_zone(Drop::Join { group: GroupId(2) }, &g),
            Some(g[1].body)
        );
    }

    #[test]
    fn an_insertion_mark_in_a_bar_narrower_than_the_mark_stays_inside_it() {
        for w in [0.0, 1.0] {
            let bar = r(50.0, 0.0, 50.0 + w, BAR_H);
            let g = vec![GroupGeom {
                id: GroupId(1),
                bar,
                body: r(50.0, BAR_H, 50.0 + w, 600.0),
                tabs: vec![],
                count: 0,
                vertical: false,
            }];
            let mark = drop_zone(
                Drop::Insert {
                    group: GroupId(1),
                    slot: 0,
                },
                &g,
            )
            .unwrap();
            assert_eq!((mark.min.x, mark.max.x), (bar.min.x, bar.max.x));
        }
    }

    #[test]
    fn an_insertion_mark_in_an_inverted_bar_does_not_panic() {
        // A squeezed left group under the Mac title cell: the bar's left edge passed its right.
        let bar = r(98.0, 0.0, 93.0, BAR_H);
        let g = vec![GroupGeom {
            id: GroupId(1),
            bar,
            body: r(50.0, BAR_H, 93.0, 600.0),
            tabs: vec![],
            count: 0,
            vertical: false,
        }];
        let mark = drop_zone(
            Drop::Insert {
                group: GroupId(1),
                slot: 0,
            },
            &g,
        )
        .unwrap();
        assert_eq!(mark.width(), 0.0);
    }

    #[test]
    fn below_puts_bar_under_body() {
        let group = r(0.0, 36.0, 800.0, 600.0);
        let (bar, body) = bar_and_body(group, TabBarPosition::Below);
        assert_eq!(bar, r(0.0, 600.0 - BAR_H, 800.0, 600.0));
        assert_eq!(body, r(0.0, 36.0, 800.0, 600.0 - BAR_H));
        // A group shorter than a bar: all bar, no negative body.
        let (bar, body) = bar_and_body(r(0.0, 0.0, 100.0, 10.0), TabBarPosition::Below);
        assert_eq!((bar.height(), body.height()), (10.0, 0.0));
        // A drop in a Below bar inserts at the slot under the pointer.
        let (bar, body) = bar_and_body(group, TabBarPosition::Below);
        let g = vec![GroupGeom {
            id: GroupId(1),
            bar,
            body,
            tabs: vec![],
            count: 2,
            vertical: false,
        }];
        assert_eq!(
            drop_target(pos2(400.0, 590.0), &g),
            Some(Drop::Insert {
                group: GroupId(1),
                slot: 2
            })
        );
        // The body's bottom edge (just over the bar) splits below.
        assert_eq!(
            drop_target(pos2(400.0, 550.0), &g),
            Some(Drop::Split {
                group: GroupId(1),
                side: Side::Bottom
            })
        );
    }
}

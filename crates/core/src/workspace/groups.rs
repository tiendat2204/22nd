//! Tab groups (Orca-style): per worktree, the main column is a split tree of groups, each with
//! its own tab bar, ordered tabs and an active tab. The pane split tree of `panes` stays inside
//! each tab. Pure model: no egui state, no backend.

use crate::geom::{self, Rect};
use serde::{Deserialize, Serialize};

use std::collections::BTreeSet;

use crate::workspace::panes::{split_rect, Dir, Node, PaneId, Tab};
use twenty2nd_proto::SessionId;

/// Split ratios stay inside this range (as pane splits do).
pub const MIN_RATIO: f32 = 0.1;
pub const MAX_RATIO: f32 = 0.9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GroupId(pub u64);

/// One group: its tab bar shows `tabs`, its body the active one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: GroupId,
    #[serde(default)]
    pub active: usize,
    #[serde(default)]
    pub tabs: Vec<Tab>,
}

impl Group {
    pub fn new(id: GroupId) -> Group {
        Group {
            id,
            active: 0,
            tabs: Vec::new(),
        }
    }

    fn clamp_active(&mut self) {
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
    }
}

/// The group split tree: `Right` puts `a` left of `b`, `Down` puts `a` above `b`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupNode {
    Group(Group),
    Split {
        dir: Dir,
        /// Share of the space (minus the divider) given to `a`.
        ratio: f32,
        a: Box<GroupNode>,
        b: Box<GroupNode>,
    },
}

impl GroupNode {
    fn groups<'a>(&'a self, out: &mut Vec<&'a Group>) {
        match self {
            GroupNode::Group(g) => out.push(g),
            GroupNode::Split { a, b, .. } => {
                a.groups(out);
                b.groups(out);
            }
        }
    }

    fn groups_mut<'a>(&'a mut self, out: &mut Vec<&'a mut Group>) {
        match self {
            GroupNode::Group(g) => out.push(g),
            GroupNode::Split { a, b, .. } => {
                a.groups_mut(out);
                b.groups_mut(out);
            }
        }
    }

    fn first(&self) -> GroupId {
        match self {
            GroupNode::Group(g) => g.id,
            GroupNode::Split { a, .. } => a.first(),
        }
    }

    fn last(&self) -> GroupId {
        match self {
            GroupNode::Group(g) => g.id,
            GroupNode::Split { b, .. } => b.last(),
        }
    }

    fn rects(&self, area: Rect, out: &mut Vec<(GroupId, Rect)>) {
        match self {
            GroupNode::Group(g) => out.push((g.id, area)),
            GroupNode::Split { dir, ratio, a, b } => {
                let (ra, rb, _) = split_rect(area, *dir, *ratio);
                a.rects(ra, out);
                b.rects(rb, out);
            }
        }
    }

    fn dividers(&self, area: Rect, path: &mut Vec<bool>, out: &mut Vec<(Vec<bool>, Rect, Dir)>) {
        if let GroupNode::Split { dir, ratio, a, b } = self {
            let (ra, rb, div) = split_rect(area, *dir, *ratio);
            out.push((path.clone(), div, *dir));
            path.push(false);
            a.dividers(ra, path, out);
            path.pop();
            path.push(true);
            b.dividers(rb, path, out);
            path.pop();
        }
    }

    /// Replace group `id` with `with(group)`; true when found.
    fn replace_group(&mut self, id: GroupId, with: &mut dyn FnMut(GroupNode) -> GroupNode) -> bool {
        match self {
            GroupNode::Group(g) if g.id == id => {
                let old = std::mem::replace(self, GroupNode::Group(Group::new(id)));
                *self = with(old);
                true
            }
            GroupNode::Group(_) => false,
            GroupNode::Split { a, b, .. } => a.replace_group(id, with) || b.replace_group(id, with),
        }
    }

    fn clamp_ratios(&mut self) {
        if let GroupNode::Split { ratio, a, b, .. } = self {
            *ratio = clamp_ratio(*ratio);
            a.clamp_ratios();
            b.clamp_ratios();
        }
    }
}

fn clamp_ratio(r: f32) -> f32 {
    if r.is_finite() {
        r.clamp(MIN_RATIO, MAX_RATIO)
    } else {
        0.5
    }
}

/// Remove group `id` from `node`. Returns the remaining tree (None when `node` was that group)
/// and, when found, the removed group plus the group next to where it was (the sibling side
/// nearest to it), which takes its tabs.
fn remove_group(
    node: GroupNode,
    id: GroupId,
) -> (Option<GroupNode>, Option<(Group, Option<GroupId>)>) {
    match node {
        GroupNode::Group(g) if g.id == id => (None, Some((g, None))),
        leaf @ GroupNode::Group(_) => (Some(leaf), None),
        GroupNode::Split { dir, ratio, a, b } => {
            let (na, hit) = remove_group(*a, id);
            if let Some((g, next)) = hit {
                return match na {
                    None => {
                        let next = next.or(Some(b.first()));
                        (Some(*b), Some((g, next)))
                    }
                    Some(na) => (
                        Some(GroupNode::Split {
                            dir,
                            ratio,
                            a: Box::new(na),
                            b,
                        }),
                        Some((g, next)),
                    ),
                };
            }
            let na = na.expect("a subtree without the group is kept");
            let (nb, hit) = remove_group(*b, id);
            match (nb, hit) {
                (None, Some((g, next))) => {
                    let next = next.or(Some(na.last()));
                    (Some(na), Some((g, next)))
                }
                (Some(nb), hit) => (
                    Some(GroupNode::Split {
                        dir,
                        ratio,
                        a: Box::new(na),
                        b: Box::new(nb),
                    }),
                    hit,
                ),
                (None, None) => unreachable!("a subtree disappears only when it held the group"),
            }
        }
    }
}

/// Where a new group goes next to an existing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    /// The split direction, and whether the new group comes first (`a`).
    pub fn split(self) -> (Dir, bool) {
        match self {
            Side::Left => (Dir::Right, true),
            Side::Right => (Dir::Right, false),
            Side::Top => (Dir::Down, true),
            Side::Bottom => (Dir::Down, false),
        }
    }
}

/// One worktree's tabs: a group tree and the focused group. Serialized as
/// `{"groups": <tree>, "focused": <id>}`; a version-1 entry (`{"active", "tabs"}`) loads as
/// one group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawWorktreeTabs")]
pub struct WorktreeTabs {
    pub groups: GroupNode,
    pub focused: GroupId,
}

/// Either layout of a worktree entry, as found on disk.
#[derive(Deserialize)]
struct RawWorktreeTabs {
    #[serde(default)]
    groups: Option<GroupNode>,
    #[serde(default)]
    focused: Option<GroupId>,
    /// Version 1: one tab list and its active index.
    #[serde(default)]
    active: usize,
    #[serde(default)]
    tabs: Vec<Tab>,
}

impl From<RawWorktreeTabs> for WorktreeTabs {
    fn from(raw: RawWorktreeTabs) -> Self {
        let mut wt = match raw.groups {
            Some(groups) => WorktreeTabs {
                focused: raw.focused.unwrap_or_else(|| groups.first()),
                groups,
            },
            None => WorktreeTabs::single(raw.tabs, raw.active),
        };
        wt.normalize();
        wt
    }
}

impl Default for WorktreeTabs {
    fn default() -> Self {
        WorktreeTabs::single(Vec::new(), 0)
    }
}

impl WorktreeTabs {
    /// One group holding `tabs` (the version-1 layout).
    pub fn single(tabs: Vec<Tab>, active: usize) -> Self {
        let mut g = Group {
            id: GroupId(1),
            active,
            tabs,
        };
        g.clamp_active();
        WorktreeTabs {
            groups: GroupNode::Group(g),
            focused: GroupId(1),
        }
    }

    /// Repair what a hand-edited or older file may hold: duplicate group ids, ratios out of
    /// range, active indexes past the end, empty groups next to others, a focus on no group.
    pub fn normalize(&mut self) {
        let mut seen = std::collections::BTreeSet::new();
        let mut next = self.groups().iter().map(|g| g.id.0).max().unwrap_or(0) + 1;
        for g in self.groups_mut() {
            if !seen.insert(g.id) {
                g.id = GroupId(next);
                seen.insert(g.id);
                next += 1;
            }
            g.clamp_active();
        }
        self.groups.clamp_ratios();
        self.collapse_empty();
        self.fix_focus();
    }

    /// Make pane ids and sessions unique across everything `panes` / `sessions` have seen
    /// (shared over all worktrees of a file): a repeated pane id gets `alloc()`'s fresh one, a
    /// leaf repeating a session goes (and its tab, when it was the tab's last pane). True
    /// when anything changed.
    pub fn dedupe(
        &mut self,
        panes: &mut BTreeSet<PaneId>,
        sessions: &mut BTreeSet<SessionId>,
        alloc: &mut dyn FnMut() -> PaneId,
    ) -> bool {
        fn leaves_mut(node: &mut Node, f: &mut dyn FnMut(&mut PaneId)) {
            match node {
                Node::Leaf { pane, .. } => f(pane),
                Node::Split { a, b, .. } => {
                    leaves_mut(a, f);
                    leaves_mut(b, f);
                }
            }
        }
        let mut changed = false;
        self.retain_tabs(|tab| {
            for (pane, session) in tab.leaves() {
                if !sessions.insert(session) {
                    changed = true;
                    if tab.close(pane).is_some_and(|c| c.tab_now_empty) {
                        return false;
                    }
                }
            }
            // In reading order: a pane id seen before (in this tab or anywhere) is renamed.
            let mut renamed = Vec::new();
            leaves_mut(&mut tab.root, &mut |pane| {
                if !panes.insert(*pane) {
                    let new = alloc();
                    panes.insert(new);
                    renamed.push((*pane, new));
                    *pane = new;
                }
            });
            changed |= !renamed.is_empty();
            let leaves = tab.leaves();
            if !leaves.iter().any(|(p, _)| *p == tab.focused) {
                tab.focused = renamed
                    .iter()
                    .find(|(old, _)| *old == tab.focused)
                    .map_or(leaves[0].0, |(_, new)| *new);
                changed = true;
            }
            true
        });
        changed
    }

    fn fix_focus(&mut self) {
        if self.group(self.focused).is_none() {
            self.focused = self.groups.first();
        }
    }

    /// Groups in reading order (left to right, top to bottom).
    pub fn groups(&self) -> Vec<&Group> {
        let mut out = Vec::new();
        self.groups.groups(&mut out);
        out
    }

    pub fn groups_mut(&mut self) -> Vec<&mut Group> {
        let mut out = Vec::new();
        self.groups.groups_mut(&mut out);
        out
    }

    pub fn group_count(&self) -> usize {
        self.groups().len()
    }

    pub fn group(&self, id: GroupId) -> Option<&Group> {
        self.groups().into_iter().find(|g| g.id == id)
    }

    pub fn group_mut(&mut self, id: GroupId) -> Option<&mut Group> {
        self.groups_mut().into_iter().find(|g| g.id == id)
    }

    /// The focused group (the first one if the focus is stale).
    pub fn focused_group(&self) -> &Group {
        let groups = self.groups();
        let i = groups
            .iter()
            .position(|g| g.id == self.focused)
            .unwrap_or(0);
        groups[i]
    }

    pub fn focused_group_mut(&mut self) -> &mut Group {
        self.fix_focus();
        let id = self.focused;
        self.group_mut(id).expect("focus fixed above")
    }

    /// Every tab, group by group.
    pub fn tabs(&self) -> impl Iterator<Item = &Tab> {
        self.groups().into_iter().flat_map(|g| g.tabs.iter())
    }

    pub fn tabs_mut(&mut self) -> impl Iterator<Item = &mut Tab> {
        self.groups_mut()
            .into_iter()
            .flat_map(|g| g.tabs.iter_mut())
    }

    pub fn is_empty(&self) -> bool {
        self.tabs().next().is_none()
    }

    /// The focused group's active tab.
    pub fn active_tab(&self) -> Option<&Tab> {
        let g = self.focused_group();
        g.tabs.get(g.active)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let g = self.focused_group_mut();
        let i = g.active;
        g.tabs.get_mut(i)
    }

    /// Add `tab` at the end of the focused group without activating it.
    pub fn push_tab(&mut self, tab: Tab) {
        self.focused_group_mut().tabs.push(tab);
    }

    /// Add `tab` at the end of the focused group and make it active.
    pub fn open_tab(&mut self, tab: Tab) {
        let g = self.focused_group_mut();
        g.tabs.push(tab);
        g.active = g.tabs.len() - 1;
    }

    /// Keep the tabs `keep` says to (it may change them, e.g. close panes); empty groups
    /// collapse into their neighbours afterwards.
    pub fn retain_tabs(&mut self, mut keep: impl FnMut(&mut Tab) -> bool) {
        for g in self.groups_mut() {
            let active = g.active;
            let mut i = 0;
            let mut removed_before = 0;
            g.tabs.retain_mut(|t| {
                let k = keep(t);
                if !k && i < active {
                    removed_before += 1;
                }
                i += 1;
                k
            });
            // The active tab stays active when tabs before it go.
            g.active = active.saturating_sub(removed_before);
            g.clamp_active();
        }
        self.collapse_empty();
    }

    /// Group and index of the tab holding `pane`.
    pub fn locate_pane(&self, pane: PaneId) -> Option<(GroupId, usize)> {
        self.groups().into_iter().find_map(|g| {
            g.tabs
                .iter()
                .position(|t| t.leaves().iter().any(|(p, _)| *p == pane))
                .map(|i| (g.id, i))
        })
    }

    /// A group id no group has yet.
    fn alloc_group(&self) -> GroupId {
        GroupId(self.groups().iter().map(|g| g.id.0).max().unwrap_or(0) + 1)
    }

    /// Area of each group in `area`, reading order.
    pub fn rects(&self, area: Rect) -> Vec<(GroupId, Rect)> {
        let mut out = Vec::new();
        self.groups.rects(area, &mut out);
        out
    }

    /// Every divider between groups: path to its split, hairline rect, direction.
    pub fn dividers(&self, area: Rect) -> Vec<(Vec<bool>, Rect, Dir)> {
        let mut out = Vec::new();
        self.groups.dividers(area, &mut Vec::new(), &mut out);
        out
    }

    /// The area the split at `path` divides.
    pub fn split_area(&self, path: &[bool], area: Rect) -> Option<Rect> {
        let mut node = &self.groups;
        let mut area = area;
        for &side in path {
            match node {
                GroupNode::Split { dir, ratio, a, b } => {
                    let (ra, rb, _) = split_rect(area, *dir, *ratio);
                    (node, area) = if side { (&**b, rb) } else { (&**a, ra) };
                }
                GroupNode::Group(_) => return None,
            }
        }
        matches!(node, GroupNode::Split { .. }).then_some(area)
    }

    /// Set the ratio of the split at `path`, clamped to `MIN_RATIO..=MAX_RATIO`.
    pub fn set_ratio(&mut self, path: &[bool], ratio: f32) {
        let mut node = &mut self.groups;
        for &side in path {
            match node {
                GroupNode::Split { a, b, .. } => node = if side { b } else { a },
                GroupNode::Group(_) => return,
            }
        }
        if let GroupNode::Split { ratio: r, .. } = node {
            *r = clamp_ratio(ratio);
        }
    }

    /// Put a new group holding `tab` on `side` of group `target` and focus it. Refused (None)
    /// when `target` is unknown or either half of its rect in `area` would be smaller than
    /// `min` along the split.
    pub fn split_group(
        &mut self,
        target: GroupId,
        side: Side,
        tab: Tab,
        area: Rect,
        min: geom::Vec2,
    ) -> Option<GroupId> {
        let rect = self.rects(area).into_iter().find(|(g, _)| *g == target)?.1;
        let (dir, first) = side.split();
        let (a, b, _) = split_rect(rect, dir, 0.5);
        let fits = match dir {
            Dir::Right => a.width() >= min.x && b.width() >= min.x,
            Dir::Down => a.height() >= min.y && b.height() >= min.y,
        };
        if !fits {
            return None;
        }
        let id = self.alloc_group();
        let mut new = Some(GroupNode::Group(Group {
            id,
            active: 0,
            tabs: vec![tab],
        }));
        let done = self.groups.replace_group(target, &mut |old| {
            let new = Box::new(new.take().expect("replaced once"));
            let old = Box::new(old);
            let (a, b) = if first { (new, old) } else { (old, new) };
            GroupNode::Split {
                dir,
                ratio: 0.5,
                a,
                b,
            }
        });
        done.then(|| {
            self.focused = id;
            id
        })
    }

    /// Move tab `index` of group `from` into a new group on `side` of group `target` (drag
    /// onto a group's edge). The source group collapses when that leaves it empty. Refused
    /// when it would only move a group's one tab next to itself, or the split does not fit.
    pub fn move_tab_to_new_group(
        &mut self,
        from: GroupId,
        index: usize,
        target: GroupId,
        side: Side,
        area: Rect,
        min: geom::Vec2,
    ) -> Option<GroupId> {
        let src = self.group(from)?;
        if index >= src.tabs.len() || (from == target && src.tabs.len() == 1) {
            return None;
        }
        // Check the fit before taking the tab out.
        let mut trial = self.clone();
        let placeholder = trial.group(from)?.tabs[index].clone();
        trial.split_group(target, side, placeholder, area, min)?;
        let tab = self.take_tab(from, index)?;
        let id = self
            .split_group(target, side, tab, area, min)
            .expect("fit checked on a copy");
        self.collapse_empty();
        self.focused = id;
        Some(id)
    }

    /// Remove the tab holding `pane` (an emptied group collapses into its neighbour; the
    /// last group stays, empty). The tab that was active stays active.
    pub fn remove_tab(&mut self, pane: PaneId) -> Option<Tab> {
        let (g, i) = self.locate_pane(pane)?;
        let tab = self.take_tab(g, i)?;
        self.collapse_empty();
        Some(tab)
    }

    /// Remove tab `index` from group `from` (no collapse).
    fn take_tab(&mut self, from: GroupId, index: usize) -> Option<Tab> {
        let g = self.group_mut(from)?;
        if index >= g.tabs.len() {
            return None;
        }
        let tab = g.tabs.remove(index);
        if g.active > index {
            g.active -= 1;
        }
        g.clamp_active();
        Some(tab)
    }

    /// Move tab `index` of group `from` to position `at` of group `to` (`at` counts the
    /// destination's tabs before the move; past the end appends). Within one group this
    /// reorders; a drop on its own slot is refused (false, nothing changes). The moved tab becomes active and its group focused; an emptied source
    /// group collapses.
    pub fn move_tab(&mut self, from: GroupId, index: usize, to: GroupId, at: usize) -> bool {
        if self.group(to).is_none() || self.group(from).is_none_or(|g| index >= g.tabs.len()) {
            return false;
        }
        // Its own slot (just before or just after itself): nothing moves.
        if from == to && (at == index || at == index + 1) {
            return false;
        }
        let Some(tab) = self.take_tab(from, index) else {
            return false;
        };
        // Dropping right of itself in its own group: the slots after it moved left by one.
        let at = if from == to && at > index { at - 1 } else { at };
        let g = self.group_mut(to).expect("checked above");
        let at = at.min(g.tabs.len());
        g.tabs.insert(at, tab);
        g.active = at;
        self.focused = to;
        self.collapse_empty();
        true
    }

    /// Where row `at` of the sidebar's flat list (every group's tabs in reading order, as
    /// [`Self::tabs`] lists them) is: its group and slot. Past the end: the end of the last
    /// group.
    pub fn flat_slot(&self, at: usize) -> (GroupId, usize) {
        let groups = self.groups();
        let mut at = at;
        for g in &groups {
            if at < g.tabs.len() {
                return (g.id, at);
            }
            at -= g.tabs.len();
        }
        let last = groups.last().expect("a worktree has a group");
        (last.id, last.tabs.len())
    }

    /// Put `tab` at slot `at` of group `to` (past the end appends) as its active tab, the
    /// group focused. False when there is no such group.
    pub fn insert_tab(&mut self, to: GroupId, at: usize, tab: Tab) -> bool {
        let Some(g) = self.group_mut(to) else {
            return false;
        };
        let at = at.min(g.tabs.len());
        g.tabs.insert(at, tab);
        g.active = at;
        self.focused = to;
        true
    }

    /// Close group `id`: its tabs move, in order, to the end of the group next to it (which
    /// gets the focus, with the closed group's active tab active). No session stops. Refused
    /// for the last group.
    pub fn close_group(&mut self, id: GroupId) -> bool {
        if self.group_count() < 2 || self.group(id).is_none() {
            return false;
        }
        let root = std::mem::replace(&mut self.groups, GroupNode::Group(Group::new(id)));
        let (rest, hit) = remove_group(root, id);
        self.groups = rest.expect("two groups: one is left");
        let Some((closed, Some(next))) = hit else {
            return false;
        };
        let g = self.group_mut(next).expect("the neighbour is in the tree");
        let base = g.tabs.len();
        let had = !closed.tabs.is_empty();
        g.tabs.extend(closed.tabs);
        if had {
            g.active = base + closed.active;
        }
        g.clamp_active();
        self.focused = next;
        true
    }

    /// Remove empty groups while another group exists; the focus moves to a neighbour.
    pub fn collapse_empty(&mut self) {
        loop {
            let groups = self.groups();
            if groups.len() < 2 {
                break;
            }
            let Some(empty) = groups.iter().find(|g| g.tabs.is_empty()).map(|g| g.id) else {
                break;
            };
            let focused = self.focused == empty;
            let root = std::mem::replace(&mut self.groups, GroupNode::Group(Group::new(empty)));
            let (rest, hit) = remove_group(root, empty);
            self.groups = rest.expect("two groups: one is left");
            if focused {
                if let Some((_, Some(next))) = hit {
                    self.focused = next;
                }
            }
        }
        self.fix_focus();
    }

    /// Focus the group `by` steps away in reading order (wrapping).
    pub fn focus_step(&mut self, by: isize) {
        let ids: Vec<GroupId> = self.groups().iter().map(|g| g.id).collect();
        let n = ids.len() as isize;
        let i = ids.iter().position(|g| *g == self.focused).unwrap_or(0) as isize;
        self.focused = ids[(i + by).rem_euclid(n) as usize];
    }

    /// Rex tabs (G20, §11.3): one tab list. The groups' tabs, in reading order (left to
    /// right, top to bottom), become the first group's; the focused group's active tab stays
    /// active and every tab keeps its pane splits, labels and focus. The group split ratios
    /// go. False (nothing changed) when there is one group already, so it is idempotent.
    pub fn flatten(&mut self) -> bool {
        if self.group_count() < 2 {
            return false;
        }
        let focused = self.focused;
        let mut tabs = Vec::new();
        let mut active = 0;
        let mut id = None;
        for g in self.groups_mut() {
            id.get_or_insert(g.id);
            if g.id == focused {
                active = tabs.len() + g.active;
            }
            tabs.append(&mut g.tabs);
        }
        let id = id.expect("two groups or more");
        let mut g = Group { id, active, tabs };
        g.clamp_active();
        self.groups = GroupNode::Group(g);
        self.focused = id;
        true
    }

    /// Make tab `i` of the focused group active; false when there is no such tab.
    pub fn select_tab(&mut self, i: usize) -> bool {
        let g = self.focused_group_mut();
        if i < g.tabs.len() {
            g.active = i;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(1000.0, 600.0))
    }

    const MIN: geom::Vec2 = geom::vec2(200.0, 100.0);

    fn tab(n: u64) -> Tab {
        Tab::new(PaneId(n), n * 10)
    }

    /// Sessions of each group's tabs, reading order.
    fn shape(wt: &WorktreeTabs) -> Vec<Vec<u64>> {
        wt.groups()
            .iter()
            .map(|g| g.tabs.iter().map(|t| t.leaves()[0].1).collect())
            .collect()
    }

    /// Group 1 = tabs 1, 2, 3 (active 1); group 2 (right of it) = tab 4.
    fn two() -> WorktreeTabs {
        let mut wt = WorktreeTabs::single(vec![tab(1), tab(2), tab(3)], 1);
        let g2 = wt
            .split_group(GroupId(1), Side::Right, tab(4), area(), MIN)
            .unwrap();
        assert_eq!(g2, GroupId(2));
        wt
    }

    #[test]
    fn single_group_holds_v1_tabs() {
        let wt = WorktreeTabs::single(vec![tab(1), tab(2)], 5);
        assert_eq!(shape(&wt), vec![vec![10, 20]]);
        assert_eq!(wt.focused_group().active, 1);
        assert_eq!(wt.active_tab(), Some(&tab(2)));
    }

    #[test]
    fn split_group_adds_a_focused_group_beside() {
        let wt = two();
        assert_eq!(wt.focused, GroupId(2));
        assert_eq!(shape(&wt), vec![vec![10, 20, 30], vec![40]]);
        let rects = wt.rects(area());
        assert_eq!(rects[0].1.width(), 496.0);
        assert!(rects[1].1.min.x > rects[0].1.max.x);
        assert_eq!(wt.dividers(area()).len(), 1);
        // On the left / top the new group comes first.
        let mut wt = WorktreeTabs::single(vec![tab(1)], 0);
        wt.split_group(GroupId(1), Side::Top, tab(2), area(), MIN)
            .unwrap();
        assert_eq!(shape(&wt), vec![vec![20], vec![10]]);
        assert!(matches!(wt.groups, GroupNode::Split { dir: Dir::Down, .. }));
    }

    #[test]
    fn split_refused_when_too_small() {
        let mut wt = WorktreeTabs::single(vec![tab(1)], 0);
        let small = Rect::from_min_size(geom::Pos2::ZERO, geom::vec2(300.0, 150.0));
        assert_eq!(
            wt.split_group(GroupId(1), Side::Right, tab(2), small, MIN),
            None
        );
        assert_eq!(
            wt.split_group(GroupId(1), Side::Bottom, tab(2), small, MIN),
            None
        );
        assert_eq!(
            wt.split_group(GroupId(9), Side::Right, tab(2), area(), MIN),
            None
        );
        assert_eq!(wt, WorktreeTabs::single(vec![tab(1)], 0));
    }

    #[test]
    fn close_group_moves_its_tabs_to_the_sibling() {
        let mut wt = two();
        assert!(wt.close_group(GroupId(1)));
        assert_eq!(shape(&wt), vec![vec![40, 10, 20, 30]]);
        assert_eq!(wt.focused, GroupId(2));
        // Its active tab (2) stays the active one.
        assert_eq!(wt.active_tab(), Some(&tab(2)));
        // The last group cannot be closed.
        assert!(!wt.close_group(GroupId(2)));
        assert_eq!(wt.group_count(), 1);
    }

    #[test]
    fn close_group_goes_to_the_nearest_side_of_a_split_sibling() {
        // [1 | [2 / 3]]: closing 1 hands its tabs to 2 (the first of the right side).
        let mut wt = two();
        wt.split_group(GroupId(2), Side::Bottom, tab(5), area(), MIN)
            .unwrap();
        assert_eq!(shape(&wt), vec![vec![10, 20, 30], vec![40], vec![50]]);
        assert!(wt.close_group(GroupId(1)));
        assert_eq!(shape(&wt), vec![vec![40, 10, 20, 30], vec![50]]);
    }

    #[test]
    fn move_tab_between_groups_and_collapse_the_empty_one() {
        let mut wt = two();
        // Tab 4 (the only tab of group 2) to slot 0 of group 1.
        assert!(wt.move_tab(GroupId(2), 0, GroupId(1), 0));
        assert_eq!(shape(&wt), vec![vec![40, 10, 20, 30]]);
        assert_eq!(wt.group_count(), 1);
        assert_eq!(wt.focused, GroupId(1));
        assert_eq!(wt.active_tab(), Some(&tab(4)));
    }

    #[test]
    fn move_tab_keeps_both_groups_when_neither_empties() {
        let mut wt = two();
        assert!(wt.move_tab(GroupId(1), 2, GroupId(2), 99));
        assert_eq!(shape(&wt), vec![vec![10, 20], vec![40, 30]]);
        assert_eq!(wt.focused, GroupId(2));
        assert_eq!(wt.active_tab(), Some(&tab(3)));
        // Bad indexes and groups are refused.
        assert!(!wt.move_tab(GroupId(1), 7, GroupId(2), 0));
        assert!(!wt.move_tab(GroupId(1), 0, GroupId(9), 0));
    }

    #[test]
    fn reorder_within_a_group() {
        let mut wt = WorktreeTabs::single(vec![tab(1), tab(2), tab(3)], 0);
        // Tab 1 dropped in the slot after tab 3.
        assert!(wt.move_tab(GroupId(1), 0, GroupId(1), 3));
        assert_eq!(shape(&wt), vec![vec![20, 30, 10]]);
        assert_eq!(wt.focused_group().active, 2);
        // Tab 3 (now index 1) dropped before tab 2.
        assert!(wt.move_tab(GroupId(1), 1, GroupId(1), 0));
        assert_eq!(shape(&wt), vec![vec![30, 20, 10]]);
        // Dropped on its own slot (before or right after itself): refused, nothing changes,
        // not even the active tab or the focus.
        let before = wt.clone();
        assert!(!wt.move_tab(GroupId(1), 1, GroupId(1), 1));
        assert!(!wt.move_tab(GroupId(1), 1, GroupId(1), 2));
        assert_eq!(wt, before);
        let mut two = two();
        two.focused = GroupId(2);
        let before = two.clone();
        assert!(!two.move_tab(GroupId(1), 2, GroupId(1), 3));
        assert_eq!(two, before);
    }

    /// A file where a pane id or a session shows up twice (hand edits, an old bug): the
    /// second pane gets a fresh id, the second leaf showing a session goes (its tab too, when
    /// that was its only pane), and focus never points at a pane the tab lacks.
    #[test]
    fn dedupe_reallocates_panes_and_drops_repeated_sessions() {
        let area = Rect::from_min_size(geom::Pos2::ZERO, geom::vec2(800.0, 600.0));
        let mut split = Tab::new(PaneId(1), 10);
        assert!(split.split(Dir::Right, PaneId(2), 20, area, geom::vec2(10.0, 10.0)));
        // Pane 1 again (session 30), and session 20 again (pane 4) as a tab of its own.
        let mut wt = WorktreeTabs::single(
            vec![split, Tab::new(PaneId(1), 30), Tab::new(PaneId(4), 20)],
            0,
        );
        let mut panes = std::collections::BTreeSet::new();
        let mut sessions = std::collections::BTreeSet::new();
        let mut next = 100;
        let changed = wt.dedupe(&mut panes, &mut sessions, &mut || {
            next += 1;
            PaneId(next)
        });
        assert!(changed);
        let tabs: Vec<Vec<(PaneId, u64)>> = wt.tabs().map(|t| t.leaves()).collect();
        assert_eq!(
            tabs,
            vec![
                vec![(PaneId(1), 10), (PaneId(2), 20)],
                vec![(PaneId(101), 30)],
            ]
        );
        assert!(wt
            .tabs()
            .all(|t| t.leaves().iter().any(|(p, _)| *p == t.focused)));
        // Ids seen across worktrees count too; a clean entry is left alone.
        let mut other = WorktreeTabs::single(vec![Tab::new(PaneId(7), 70)], 0);
        let before = other.clone();
        assert!(!other.dedupe(&mut panes, &mut sessions, &mut || PaneId(999)));
        assert_eq!(other, before);
    }

    #[test]
    fn drag_to_an_edge_makes_a_new_group() {
        let mut wt = WorktreeTabs::single(vec![tab(1), tab(2)], 0);
        let id = wt
            .move_tab_to_new_group(GroupId(1), 1, GroupId(1), Side::Bottom, area(), MIN)
            .unwrap();
        assert_eq!(shape(&wt), vec![vec![10], vec![20]]);
        assert_eq!(wt.focused, id);
        // A group's one tab cannot be split off next to itself.
        assert_eq!(
            wt.move_tab_to_new_group(id, 0, id, Side::Left, area(), MIN),
            None
        );
        // Moving the only tab of a group next to another group collapses the source.
        let g1 = GroupId(1);
        let new = wt
            .move_tab_to_new_group(id, 0, g1, Side::Left, area(), MIN)
            .unwrap();
        assert_eq!(shape(&wt), vec![vec![20], vec![10]]);
        assert_eq!(wt.group_count(), 2);
        assert_eq!(wt.focused, new);
        assert!(wt.group(id).is_none());
    }

    #[test]
    fn retain_collapses_empty_groups_and_keeps_the_active_tab() {
        let mut wt = two();
        wt.focused = GroupId(1);
        // Tab 1 goes (before the active tab 2): tab 2 stays active.
        wt.retain_tabs(|t| t.leaves()[0].1 != 10);
        assert_eq!(wt.active_tab(), Some(&tab(2)));
        // Group 2 loses its only tab and collapses.
        wt.focused = GroupId(2);
        wt.retain_tabs(|t| t.leaves()[0].1 != 40);
        assert_eq!(shape(&wt), vec![vec![20, 30]]);
        assert_eq!(wt.focused, GroupId(1));
        // The last group stays, empty.
        wt.retain_tabs(|_| false);
        assert!(wt.is_empty());
        assert_eq!(wt.group_count(), 1);
    }

    #[test]
    fn ratios_are_clamped() {
        let mut wt = two();
        wt.set_ratio(&[], 0.0);
        assert!(matches!(wt.groups, GroupNode::Split { ratio, .. } if ratio == MIN_RATIO));
        wt.set_ratio(&[], 7.0);
        assert!(matches!(wt.groups, GroupNode::Split { ratio, .. } if ratio == MAX_RATIO));
        wt.set_ratio(&[], f32::NAN);
        assert!(matches!(wt.groups, GroupNode::Split { ratio, .. } if ratio == 0.5));
        // A path into a group is ignored.
        wt.set_ratio(&[true], 0.3);
        assert_eq!(wt.split_area(&[], area()), Some(area()));
        assert_eq!(wt.split_area(&[false], area()), None);
    }

    #[test]
    fn focus_steps_in_reading_order_and_tabs_index_the_focused_group() {
        let mut wt = two();
        assert_eq!(wt.focused, GroupId(2));
        wt.focus_step(1);
        assert_eq!(wt.focused, GroupId(1));
        assert!(wt.select_tab(2));
        assert_eq!(wt.active_tab(), Some(&tab(3)));
        assert!(!wt.select_tab(3));
        wt.focus_step(-1);
        assert_eq!(wt.focused, GroupId(2));
        assert!(wt.select_tab(0));
        assert!(!wt.select_tab(1));
    }

    #[test]
    fn locate_and_open() {
        let mut wt = two();
        assert_eq!(wt.locate_pane(PaneId(3)), Some((GroupId(1), 2)));
        assert_eq!(wt.locate_pane(PaneId(4)), Some((GroupId(2), 0)));
        assert_eq!(wt.locate_pane(PaneId(9)), None);
        wt.open_tab(tab(5));
        assert_eq!(wt.active_tab(), Some(&tab(5)));
        wt.push_tab(tab(6));
        assert_eq!(wt.active_tab(), Some(&tab(5)));
        assert_eq!(wt.tabs().count(), 6);
    }

    #[test]
    fn v1_entry_loads_as_one_group() {
        let v1 = serde_json::json!({
            "active": 1,
            "tabs": [tab(1), tab(2)],
        });
        let wt: WorktreeTabs = serde_json::from_value(v1).unwrap();
        assert_eq!(wt, WorktreeTabs::single(vec![tab(1), tab(2)], 1));
    }

    /// G20: flattening concatenates the groups' tabs in reading order into the first group,
    /// keeps the focused group's active tab active and each tab's pane tree; a second run
    /// changes nothing.
    #[test]
    fn flatten_keeps_order_active_tab_and_pane_trees() {
        let mut wt = two();
        // Group 2 (focused) gets a second tab, active, holding a split.
        let mut split = tab(5);
        assert!(split.split(Dir::Down, PaneId(6), 60, area(), MIN));
        wt.open_tab(split.clone());
        // A third group under group 1: reading order is 1, 3 (below it), then 2 (right).
        wt.split_group(GroupId(1), Side::Bottom, tab(7), area(), MIN)
            .unwrap();
        wt.focused = GroupId(2);
        assert_eq!(shape(&wt), vec![vec![10, 20, 30], vec![70], vec![40, 50]]);
        assert!(wt.flatten());
        assert_eq!(wt.group_count(), 1);
        assert_eq!(shape(&wt), vec![vec![10, 20, 30, 70, 40, 50]]);
        assert_eq!(wt.focused, GroupId(1));
        assert_eq!(
            wt.active_tab(),
            Some(&split),
            "the active tab, splits and all"
        );
        let before = wt.clone();
        assert!(!wt.flatten(), "idempotent");
        assert_eq!(wt, before);
        // One group: nothing to do.
        let mut one = WorktreeTabs::single(vec![tab(1)], 0);
        assert!(!one.flatten());
    }

    /// G20: a focused group that is not the first keeps its active tab at its new index.
    #[test]
    fn flatten_maps_the_focused_groups_active_index() {
        let mut wt = two();
        wt.focused = GroupId(1);
        assert!(wt.flatten());
        assert_eq!(wt.focused_group().active, 1, "group 1's active tab 2");
        let mut wt = two();
        assert!(wt.flatten());
        assert_eq!(wt.focused_group().active, 3, "group 2's tab 4");
    }

    #[test]
    fn serde_round_trip_and_repair() {
        let wt = two();
        let json = serde_json::to_value(&wt).unwrap();
        assert!(json.get("groups").is_some() && json.get("tabs").is_none());
        let back: WorktreeTabs = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(back, wt);
        // A hand-edited file: duplicate ids, a wild ratio, a stale focus, an empty group.
        let bad = serde_json::json!({
            "groups": {"split": {"dir": "Right", "ratio": 3.0,
                "a": {"group": {"id": 1, "active": 9, "tabs": [tab(1)]}},
                "b": {"split": {"dir": "Down", "ratio": 0.5,
                    "a": {"group": {"id": 1, "tabs": [tab(2)]}},
                    "b": {"group": {"id": 3, "tabs": []}}}}}},
            "focused": 42,
        });
        let wt: WorktreeTabs = serde_json::from_value(bad).unwrap();
        assert_eq!(shape(&wt), vec![vec![10], vec![20]]);
        let ids: Vec<GroupId> = wt.groups().iter().map(|g| g.id).collect();
        assert_ne!(ids[0], ids[1]);
        assert_eq!(wt.focused, ids[0]);
        assert_eq!(wt.groups()[0].active, 0);
        assert!(matches!(wt.groups, GroupNode::Split { ratio, .. } if ratio == MAX_RATIO));
    }
}

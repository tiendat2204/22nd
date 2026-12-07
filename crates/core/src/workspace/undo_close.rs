//! Undo Close (R1 pure part, R5 flow): a closed pane or tab whose session the daemon parked
//! can be reopened with ⇧⌘T until its deadline (`Settings::undo_close_secs`). Off
//! (`Features::undo_close`): closing kills as today.
//!
//! Scaffold (A0): the entry points, no-ops; R1 / R5 fill them (acting only with the flag on).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use twenty2nd_proto::SessionId;

use crate::workspace::commands::Effects;
use crate::workspace::core::WorkspaceCore;
use crate::workspace::groups::{GroupId, WorktreeTabs};
use crate::workspace::panes::{Dir, Node, PaneId, Tab};

/// Most closed items kept; the oldest is pushed out (and its session released) past this.
pub const UNDO_CAP: usize = 10;
/// Most sessions parked at once, over all kept items. The daemon's parking cap (R4's
/// `MAX_PARKED`) must use this same value.
pub const MAX_PARKED: usize = 16;

/// Where a closed pane goes back.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// It was alone in its tab: a tab of its own.
    OwnTab,
    /// Next to the panes that took its space: the restored pane and the smallest subtree
    /// holding `sibling` become the two halves of a split in `dir` with the old `ratio`; the
    /// restored pane is the second half when `after`. `neighbour` is one sibling pane (the
    /// nearest to the old spot). A restore follows the neighbour's tab and group, wherever
    /// they are now.
    Beside {
        neighbour: PaneId,
        dir: Dir,
        after: bool,
        sibling: Vec<PaneId>,
        ratio: f32,
    },
}

/// A closed pane or tab whose session is parked.
#[derive(Debug, Clone, PartialEq)]
pub enum Closed {
    Pane {
        session: SessionId,
        worktree: PathBuf,
        group: GroupId,
        tab_index: usize,
        place: Place,
        label: String,
    },
    Tab {
        worktree: PathBuf,
        group: GroupId,
        tab_index: usize,
        tab: Tab,
        label: String,
    },
}

impl Closed {
    /// Every parked session this item would bring back.
    pub fn sessions(&self) -> Vec<SessionId> {
        match self {
            Closed::Pane { session, .. } => vec![*session],
            Closed::Tab { tab, .. } => tab.leaves().into_iter().map(|(_, s)| s).collect(),
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Closed::Pane { label, .. } | Closed::Tab { label, .. } => label,
        }
    }
}

#[derive(Debug)]
struct Entry {
    closed: Closed,
    epoch: u64,
    deadline: Instant,
}

/// Closed items, newest last.
#[derive(Debug, Default)]
pub struct UndoStack {
    items: Vec<Entry>,
}

impl UndoStack {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Keep `c` until `deadline`. Oldest items are pushed out while there are more than
    /// [`UNDO_CAP`] items or more than [`MAX_PARKED`] sessions in all (the newest item always
    /// stays); returns the sessions of the pushed-out items.
    pub fn push(&mut self, c: Closed, epoch: u64, deadline: Instant) -> Vec<SessionId> {
        self.items.push(Entry {
            closed: c,
            epoch,
            deadline,
        });
        let mut total: usize = self.items.iter().map(|e| e.closed.sessions().len()).sum();
        let mut out = Vec::new();
        while self.items.len() > 1 && (self.items.len() > UNDO_CAP || total > MAX_PARKED) {
            let gone = self.items.remove(0).closed.sessions();
            total -= gone.len();
            out.extend(gone);
        }
        out
    }

    /// The newest item still valid (not past its deadline, from `epoch`). Stale items met on
    /// the way are dropped without releasing their sessions: callers run `expire_undo` first
    /// (which reports them), or accept the daemon's own deadline as the only reaper.
    pub fn pop(&mut self, now: Instant, epoch: u64) -> Option<Closed> {
        while let Some(e) = self.items.pop() {
            if e.epoch == epoch && e.deadline > now {
                return Some(e.closed);
            }
        }
        None
    }

    /// Drop items past their deadline: their sessions, and the earliest deadline left.
    pub fn expire(&mut self, now: Instant) -> (Vec<SessionId>, Option<Instant>) {
        let mut gone = Vec::new();
        self.items.retain(|e| {
            let keep = e.deadline > now;
            if !keep {
                gone.extend(e.closed.sessions());
            }
            keep
        });
        (gone, self.items.iter().map(|e| e.deadline).min())
    }

    /// The daemon (epoch) changed: every parked session is gone with it.
    pub fn forget_epoch(&mut self) {
        self.items.clear();
    }
}

fn leaf_panes(n: &Node) -> Vec<PaneId> {
    fn go(n: &Node, out: &mut Vec<PaneId>) {
        match n {
            Node::Leaf { pane, .. } => out.push(*pane),
            Node::Split { a, b, .. } => {
                go(a, out);
                go(b, out);
            }
        }
    }
    let mut out = Vec::new();
    go(n, &mut out);
    out
}

/// Where `pane` sits in `tab`, to put it back after it closes.
pub fn place_of(tab: &Tab, pane: PaneId) -> Place {
    fn go(n: &Node, pane: PaneId) -> Option<Place> {
        let Node::Split { dir, ratio, a, b } = n else {
            return None;
        };
        let leaf = |n: &Node| matches!(n, Node::Leaf { pane: p, .. } if *p == pane);
        let (sibling, after) = if leaf(a) {
            (leaf_panes(b), false)
        } else if leaf(b) {
            (leaf_panes(a), true)
        } else {
            return go(a, pane).or_else(|| go(b, pane));
        };
        // The nearest sibling pane: the first leaf when the pane was first, else the last.
        let neighbour = if after {
            sibling[sibling.len() - 1]
        } else {
            sibling[0]
        };
        Some(Place::Beside {
            neighbour,
            dir: *dir,
            after,
            sibling,
            ratio: *ratio,
        })
    }
    go(&tab.root, pane).unwrap_or(Place::OwnTab)
}

/// Wrap the smallest subtree holding every pane of `set` with `new` as one half; false when
/// no subtree holds them all.
fn wrap_sibling(
    n: &mut Node,
    set: &[PaneId],
    dir: Dir,
    ratio: f32,
    after: bool,
    new: Node,
) -> bool {
    let has_all = |n: &Node| {
        let l = leaf_panes(n);
        set.iter().all(|p| l.contains(p))
    };
    if !has_all(n) {
        return false;
    }
    if let Node::Split { a, b, .. } = n {
        if has_all(a) {
            return wrap_sibling(a, set, dir, ratio, after, new);
        }
        if has_all(b) {
            return wrap_sibling(b, set, dir, ratio, after, new);
        }
    }
    let old = std::mem::replace(n, new.clone());
    let (a, b) = if after { (old, new) } else { (new, old) };
    *n = Node::Split {
        dir,
        ratio,
        a: Box::new(a),
        b: Box::new(b),
    };
    true
}

/// Give every leaf of `n` a fresh pane id from `alloc`; returns the new id of `old_focus`
/// (the first leaf's if it is not in the tree).
fn remap(n: &mut Node, alloc: &mut dyn FnMut() -> PaneId, old_focus: PaneId) -> PaneId {
    fn go(
        n: &mut Node,
        alloc: &mut dyn FnMut() -> PaneId,
        old_focus: PaneId,
        hit: &mut Option<PaneId>,
        first: &mut Option<PaneId>,
    ) {
        match n {
            Node::Leaf { pane, .. } => {
                let new = alloc();
                if *pane == old_focus {
                    *hit = Some(new);
                }
                first.get_or_insert(new);
                *pane = new;
            }
            Node::Split { a, b, .. } => {
                go(a, alloc, old_focus, hit, first);
                go(b, alloc, old_focus, hit, first);
            }
        }
    }
    let (mut hit, mut first) = (None, None);
    go(n, alloc, old_focus, &mut hit, &mut first);
    hit.or(first).expect("a tree has a leaf")
}

/// Put a closed item back and focus it; returns the pane to focus.
///
/// A pane goes back beside its old siblings, in whichever tab and group they are in now
/// (the smallest subtree holding them is wrapped with the old direction, side and ratio);
/// with none of them left, into a tab of its own in the old group, or the focused group if
/// that is gone; the tab index is clamped. A closed tab comes back whole with every pane id
/// renumbered through `alloc`, so it cannot clash with live panes.
///
/// `None` only when the worktree has no group at all; nothing was changed, so R5 must push
/// the item back on the stack (its sessions are still parked).
pub fn restore(
    wt: &mut WorktreeTabs,
    c: &Closed,
    alloc: &mut dyn FnMut() -> PaneId,
) -> Option<PaneId> {
    let (group, tab_index) = match c {
        Closed::Pane {
            group, tab_index, ..
        }
        | Closed::Tab {
            group, tab_index, ..
        } => (*group, *tab_index),
    };
    if let Closed::Pane {
        session,
        place:
            Place::Beside {
                neighbour,
                dir,
                after,
                sibling,
                ratio,
            },
        ..
    } = c
    {
        // The tab holding the neighbour, else any surviving sibling.
        let host = std::iter::once(neighbour)
            .chain(sibling.iter())
            .find_map(|p| wt.locate_pane(*p));
        if let Some((gid, ti)) = host {
            let g = wt.group_mut(gid)?;
            let tab = g.tabs.get_mut(ti)?;
            let live: Vec<PaneId> = sibling
                .iter()
                .chain(std::iter::once(neighbour))
                .copied()
                .filter(|p| leaf_panes(&tab.root).contains(p))
                .collect();
            let pane = alloc();
            let new = Node::Leaf {
                pane,
                session: *session,
            };
            if wrap_sibling(&mut tab.root, &live, *dir, *ratio, *after, new) {
                tab.focused = pane;
                tab.zoomed = None;
                g.active = ti;
                wt.focused = gid;
                return Some(pane);
            }
        }
    }
    let gid = if wt.group(group).is_some() {
        group
    } else {
        wt.groups().first()?.id
    };
    let (tab, pane) = match c {
        Closed::Pane { session, .. } => {
            let pane = alloc();
            (Tab::new(pane, *session), pane)
        }
        Closed::Tab { tab, .. } => {
            let mut tab = tab.clone();
            tab.zoomed = None;
            tab.focused = remap(&mut tab.root, alloc, tab.focused);
            let focused = tab.focused;
            (tab, focused)
        }
    };
    let g = wt.group_mut(gid)?;
    let at = tab_index.min(g.tabs.len());
    g.tabs.insert(at, tab);
    g.active = at;
    wt.focused = gid;
    Some(pane)
}

/// What Undo Close keeps between closes (R1 / R5 fill it).
#[derive(Debug, Default)]
pub struct UndoState {}

impl WorkspaceCore {
    /// ⇧⌘T: reopen the newest closed pane or tab still parked.
    pub fn undo_close(&mut self) -> Effects {
        Effects::default()
    }

    /// A new daemon epoch (called from `on_new_epoch` with `Features::undo_close` on): the
    /// old lineage's parked sessions cannot be reopened, so R5 clears the stack here.
    pub(crate) fn undo_on_new_epoch(&mut self) {}

    /// Forget closed items past their deadline (called from `tick`); returns when to look
    /// again.
    pub(crate) fn expire_undo(&mut self, _now: Instant) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::groups::{Group, GroupNode};

    fn leaf(p: u64) -> Node {
        Node::Leaf {
            pane: PaneId(p),
            session: p * 10,
        }
    }

    fn split(dir: Dir, a: Node, b: Node) -> Node {
        Node::Split {
            dir,
            ratio: 0.5,
            a: Box::new(a),
            b: Box::new(b),
        }
    }

    fn tab(root: Node) -> Tab {
        let focused = leaf_panes(&root)[0];
        Tab {
            root,
            focused,
            zoomed: None,
        }
    }

    fn pane_closed(group: u64, tab_index: usize, place: Place) -> Closed {
        Closed::Pane {
            session: 99,
            worktree: PathBuf::from("/w"),
            group: GroupId(group),
            tab_index,
            place,
            label: "zsh".into(),
        }
    }

    fn beside(neighbour: u64, dir: Dir, after: bool, sibling: &[u64], ratio: f32) -> Place {
        Place::Beside {
            neighbour: PaneId(neighbour),
            dir,
            after,
            sibling: sibling.iter().map(|p| PaneId(*p)).collect(),
            ratio,
        }
    }

    fn alloc_from(n: u64) -> impl FnMut() -> PaneId {
        let mut next = n;
        move || {
            next += 1;
            PaneId(next)
        }
    }

    fn new_leaf(p: u64) -> Node {
        Node::Leaf {
            pane: PaneId(p),
            session: 99,
        }
    }

    #[test]
    fn place_of_left_and_right_children() {
        let t = tab(split(
            Dir::Right,
            leaf(1),
            split(Dir::Down, leaf(2), leaf(3)),
        ));
        assert_eq!(
            place_of(&t, PaneId(1)),
            beside(2, Dir::Right, false, &[2, 3], 0.5)
        );
        assert_eq!(
            place_of(&t, PaneId(3)),
            beside(2, Dir::Down, true, &[2], 0.5)
        );
        assert_eq!(
            place_of(&t, PaneId(2)),
            beside(3, Dir::Down, false, &[3], 0.5)
        );
        assert_eq!(place_of(&tab(leaf(1)), PaneId(1)), Place::OwnTab);
    }

    #[test]
    fn restore_beside_neighbour_same_dir_and_side() {
        let mut wt = WorktreeTabs::single(vec![tab(leaf(1))], 0);
        let c = pane_closed(1, 0, beside(1, Dir::Down, true, &[1], 0.5));
        let p = restore(&mut wt, &c, &mut alloc_from(10)).unwrap();
        assert_eq!(p, PaneId(11));
        let t = wt.active_tab().unwrap();
        assert_eq!(t.focused, PaneId(11));
        assert_eq!(t.root, split(Dir::Down, leaf(1), new_leaf(11)));
        // before side
        let mut wt = WorktreeTabs::single(vec![tab(leaf(1))], 0);
        let c = pane_closed(1, 0, beside(1, Dir::Right, false, &[1], 0.5));
        restore(&mut wt, &c, &mut alloc_from(10)).unwrap();
        let Node::Split { dir, a, .. } = &wt.active_tab().unwrap().root else {
            panic!("split")
        };
        assert_eq!(*dir, Dir::Right);
        assert!(matches!(**a, Node::Leaf { session: 99, .. }));
    }

    #[test]
    fn restore_round_trips_a_nested_tree_and_ratio() {
        let mut root = split(Dir::Right, leaf(1), split(Dir::Down, leaf(2), leaf(3)));
        if let Node::Split { ratio, .. } = &mut root {
            *ratio = 0.7;
        }
        let mut t = tab(root.clone());
        let place = place_of(&t, PaneId(1));
        t.close(PaneId(1)).unwrap();
        assert_eq!(t.root, split(Dir::Down, leaf(2), leaf(3)));
        let mut wt = WorktreeTabs::single(vec![t], 0);
        let c = pane_closed(1, 0, place);
        restore(&mut wt, &c, &mut alloc_from(10)).unwrap();
        let mut want = split(Dir::Right, new_leaf(11), split(Dir::Down, leaf(2), leaf(3)));
        if let Node::Split { ratio, .. } = &mut want {
            *ratio = 0.7;
        }
        assert_eq!(wt.active_tab().unwrap().root, want);
    }

    #[test]
    fn restore_follows_neighbour_into_another_tab_and_group() {
        let g1 = Group {
            id: GroupId(1),
            active: 0,
            tabs: vec![tab(leaf(1))],
        };
        let g2 = Group {
            id: GroupId(2),
            active: 0,
            tabs: vec![tab(leaf(2)), tab(leaf(3))],
        };
        let mut wt = WorktreeTabs {
            groups: GroupNode::Split {
                dir: Dir::Right,
                ratio: 0.5,
                a: Box::new(GroupNode::Group(g1)),
                b: Box::new(GroupNode::Group(g2)),
            },
            focused: GroupId(1),
        };
        // closed in group 1 tab 0, but its neighbour now lives in group 2, tab 1
        let c = pane_closed(1, 0, beside(3, Dir::Right, true, &[3], 0.5));
        let p = restore(&mut wt, &c, &mut alloc_from(10)).unwrap();
        assert_eq!(wt.focused, GroupId(2));
        let g = wt.group(GroupId(2)).unwrap();
        assert_eq!(g.active, 1);
        assert_eq!(g.tabs[1].focused, p);
        assert_eq!(g.tabs[1].root, split(Dir::Right, leaf(3), new_leaf(11)));
        assert_eq!(wt.group(GroupId(1)).unwrap().tabs.len(), 1);
    }

    #[test]
    fn restore_resets_zoom() {
        let mut t = tab(split(Dir::Right, leaf(1), leaf(2)));
        t.zoomed = Some(PaneId(1));
        let mut wt = WorktreeTabs::single(vec![t], 0);
        let c = pane_closed(1, 0, beside(1, Dir::Down, true, &[1], 0.5));
        restore(&mut wt, &c, &mut alloc_from(10)).unwrap();
        assert_eq!(wt.active_tab().unwrap().zoomed, None);
    }

    #[test]
    fn restore_falls_back_to_own_tab_then_focused_group() {
        let mut wt = WorktreeTabs::single(vec![tab(leaf(1)), tab(leaf(2))], 0);
        let gone = beside(77, Dir::Right, true, &[77], 0.5);
        // neighbour gone: own tab in the old group at the (clamped) index
        let p = restore(&mut wt, &pane_closed(1, 5, gone), &mut alloc_from(10)).unwrap();
        let g = wt.focused_group();
        assert_eq!(g.tabs.len(), 3);
        assert_eq!(g.active, 2);
        assert_eq!(g.tabs[2].focused, p);
        // group gone: focused group, exact index
        let p = restore(
            &mut wt,
            &pane_closed(42, 1, Place::OwnTab),
            &mut alloc_from(20),
        )
        .unwrap();
        let g = wt.focused_group();
        assert_eq!(g.tabs.len(), 4);
        assert_eq!(g.active, 1);
        assert_eq!(g.tabs[1].focused, p);
    }

    #[test]
    fn restore_into_an_empty_group_at_index_zero() {
        let mut wt = WorktreeTabs::single(vec![], 0);
        let c = pane_closed(1, 0, Place::OwnTab);
        let p = restore(&mut wt, &c, &mut alloc_from(10)).unwrap();
        let g = wt.focused_group();
        assert_eq!((g.tabs.len(), g.active), (1, 0));
        assert_eq!(g.tabs[0].focused, p);
    }

    #[test]
    fn tab_restores_whole_tree_at_index() {
        let mut wt = WorktreeTabs::single(vec![tab(leaf(1)), tab(leaf(2))], 1);
        let closed_tab = tab(split(Dir::Right, leaf(5), leaf(6)));
        let c = Closed::Tab {
            worktree: PathBuf::from("/w"),
            group: GroupId(1),
            tab_index: 1,
            tab: closed_tab.clone(),
            label: "t".into(),
        };
        assert_eq!(c.sessions(), vec![50, 60]);
        let p = restore(&mut wt, &c, &mut alloc_from(10)).unwrap();
        let g = wt.focused_group();
        assert_eq!(g.tabs.len(), 3);
        assert_eq!(g.active, 1);
        // same shape and sessions, panes renumbered, focus on the first leaf
        let want = split(Dir::Right, new_leaf_s(11, 50), new_leaf_s(12, 60));
        assert_eq!(g.tabs[1].root, want);
        assert_eq!((p, g.tabs[1].focused), (PaneId(11), PaneId(11)));
    }

    fn new_leaf_s(p: u64, s: u64) -> Node {
        Node::Leaf {
            pane: PaneId(p),
            session: s,
        }
    }

    #[test]
    fn tab_with_clashing_ids_restores_and_stale_focus_is_repaired() {
        let mut wt = WorktreeTabs::single(vec![tab(split(Dir::Right, leaf(5), leaf(6)))], 0);
        let mut closed_tab = tab(split(Dir::Right, leaf(5), leaf(6)));
        closed_tab.focused = PaneId(404);
        let c = Closed::Tab {
            worktree: PathBuf::from("/w"),
            group: GroupId(1),
            tab_index: 0,
            tab: closed_tab,
            label: "t".into(),
        };
        let p = restore(&mut wt, &c, &mut alloc_from(10)).unwrap();
        let t = &wt.focused_group().tabs[0];
        assert_eq!(p, PaneId(11));
        assert!(leaf_panes(&t.root).contains(&t.focused));
        assert_eq!(wt.focused_group().tabs.len(), 2);
    }

    fn pane_tab(first: u64, n: u64) -> Tab {
        let mut root = leaf(first);
        for i in 1..n {
            root = split(Dir::Right, root, leaf(first + i));
        }
        tab(root)
    }

    #[test]
    fn session_cap_pushes_out_oldest_tabs() {
        let now = Instant::now();
        let mut st = UndoStack::default();
        let mk = |t: Tab| Closed::Tab {
            worktree: PathBuf::from("/w"),
            group: GroupId(1),
            tab_index: 0,
            tab: t,
            label: "t".into(),
        };
        assert!(st.push(mk(pane_tab(100, 12)), 1, at(now, 30)).is_empty());
        let out = st.push(mk(pane_tab(200, 6)), 1, at(now, 30));
        assert_eq!(out.len(), 12);
        assert_eq!(st.len(), 1);
        assert_eq!(st.pop(now, 1).unwrap().sessions().len(), 6);
    }

    #[test]
    fn pop_with_only_other_epoch_items_is_none() {
        let now = Instant::now();
        let mut st = UndoStack::default();
        st.push(pane_closed(1, 0, Place::OwnTab), 1, at(now, 30));
        st.push(pane_closed(1, 0, Place::OwnTab), 2, at(now, 30));
        assert!(st.pop(now, 3).is_none());
        assert!(st.is_empty());
    }

    fn at(base: Instant, s: u64) -> Instant {
        base + Duration::from_secs(s)
    }

    #[test]
    fn cap_pushes_out_oldest() {
        let now = Instant::now();
        let mut st = UndoStack::default();
        for i in 0..UNDO_CAP as u64 {
            let mut c = pane_closed(1, 0, Place::OwnTab);
            if let Closed::Pane { session, .. } = &mut c {
                *session = i;
            }
            assert!(st.push(c, 1, at(now, 30)).is_empty());
        }
        let mut c = pane_closed(1, 0, Place::OwnTab);
        if let Closed::Pane { session, .. } = &mut c {
            *session = 100;
        }
        assert_eq!(st.push(c, 1, at(now, 30)), vec![0]);
        assert_eq!(st.len(), UNDO_CAP);
        let Some(Closed::Pane { session, .. }) = st.pop(now, 1) else {
            panic!("newest")
        };
        assert_eq!(session, 100);
    }

    #[test]
    fn pop_skips_expired_and_other_epoch() {
        let now = Instant::now();
        let mut st = UndoStack::default();
        let mk = |s| match pane_closed(1, 0, Place::OwnTab) {
            Closed::Pane {
                worktree,
                group,
                tab_index,
                place,
                label,
                ..
            } => Closed::Pane {
                session: s,
                worktree,
                group,
                tab_index,
                place,
                label,
            },
            c => c,
        };
        st.push(mk(1), 1, at(now, 30));
        st.push(mk(2), 1, at(now, 5)); // expires first
        st.push(mk(3), 2, at(now, 30)); // other epoch
        let got = st.pop(at(now, 10), 1).unwrap();
        assert_eq!(got.sessions(), vec![1]);
        assert!(st.pop(at(now, 10), 1).is_none());
        assert!(st.is_empty());
    }

    #[test]
    fn expire_reports_next_deadline() {
        let now = Instant::now();
        let mut st = UndoStack::default();
        st.push(pane_closed(1, 0, Place::OwnTab), 1, at(now, 5));
        st.push(pane_closed(1, 0, Place::OwnTab), 1, at(now, 20));
        st.push(pane_closed(1, 0, Place::OwnTab), 1, at(now, 30));
        let (gone, next) = st.expire(at(now, 5));
        assert_eq!(gone, vec![99]);
        assert_eq!(next, Some(at(now, 20)));
        let (gone, next) = st.expire(at(now, 100));
        assert_eq!(gone.len(), 2);
        assert_eq!(next, None);
        st.push(pane_closed(1, 0, Place::OwnTab), 1, at(now, 30));
        st.forget_epoch();
        assert!(st.is_empty());
    }
}

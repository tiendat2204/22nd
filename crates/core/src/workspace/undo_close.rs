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

/// Where a closed pane goes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// It was alone in its tab: a tab of its own.
    OwnTab,
    /// Next to the pane that took its space: split `neighbour` in `dir`; the restored pane is
    /// the second half when `after`, the first otherwise.
    Beside {
        neighbour: PaneId,
        dir: Dir,
        after: bool,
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

    /// Keep `c` until `deadline`; returns the sessions of items pushed out by the cap.
    pub fn push(&mut self, c: Closed, epoch: u64, deadline: Instant) -> Vec<SessionId> {
        self.items.push(Entry {
            closed: c,
            epoch,
            deadline,
        });
        let mut out = Vec::new();
        while self.items.len() > UNDO_CAP {
            out.extend(self.items.remove(0).closed.sessions());
        }
        out
    }

    /// The newest item still valid (not past its deadline, from `epoch`). Stale items met on
    /// the way are dropped; the daemon releases their sessions itself.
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

/// Where `pane` sits in `tab`, to put it back after it closes.
pub fn place_of(tab: &Tab, pane: PaneId) -> Place {
    fn go(n: &Node, pane: PaneId) -> Option<Place> {
        let Node::Split { dir, a, b, .. } = n else {
            return None;
        };
        let leaf = |n: &Node| matches!(n, Node::Leaf { pane: p, .. } if *p == pane);
        if leaf(a) {
            return Some(Place::Beside {
                neighbour: first(b),
                dir: *dir,
                after: false,
            });
        }
        if leaf(b) {
            return Some(Place::Beside {
                neighbour: last(a),
                dir: *dir,
                after: true,
            });
        }
        go(a, pane).or_else(|| go(b, pane))
    }
    fn first(n: &Node) -> PaneId {
        match n {
            Node::Leaf { pane, .. } => *pane,
            Node::Split { a, .. } => first(a),
        }
    }
    fn last(n: &Node) -> PaneId {
        match n {
            Node::Leaf { pane, .. } => *pane,
            Node::Split { b, .. } => last(b),
        }
    }
    go(&tab.root, pane).unwrap_or(Place::OwnTab)
}

/// Split the leaf `at` into `at` and the new leaf; false if `at` is not in `n`.
fn split_leaf(n: &mut Node, at: PaneId, dir: Dir, after: bool, new: Node) -> bool {
    match n {
        Node::Leaf { pane, .. } if *pane == at => {
            let old = std::mem::replace(n, new.clone());
            let (a, b) = if after { (old, new) } else { (new, old) };
            *n = Node::Split {
                dir,
                ratio: 0.5,
                a: Box::new(a),
                b: Box::new(b),
            };
            true
        }
        Node::Leaf { .. } => false,
        Node::Split { a, b, .. } => {
            split_leaf(a, at, dir, after, new.clone()) || split_leaf(b, at, dir, after, new)
        }
    }
}

/// Put a closed item back and focus it; returns the pane to focus. A pane goes beside its
/// old neighbour if that still exists, else into a tab of its own in the old group; a
/// missing group means the focused group; the tab index is clamped. `None` when a restored
/// tab's panes clash with ids already in use.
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
        place: Place::Beside {
            neighbour,
            dir,
            after,
        },
        ..
    } = c
    {
        if let Some((gid, ti)) = wt.locate_pane(*neighbour) {
            let pane = alloc();
            let leaf = Node::Leaf {
                pane,
                session: *session,
            };
            let g = wt.group_mut(gid)?;
            let tab = g.tabs.get_mut(ti)?;
            if split_leaf(&mut tab.root, *neighbour, *dir, *after, leaf) {
                tab.focused = pane;
                tab.zoomed = None;
                g.active = ti;
                wt.focused = gid;
                return Some(pane);
            }
            return None;
        }
    }
    let (tab, pane) = match c {
        Closed::Pane { session, .. } => {
            let pane = alloc();
            (Tab::new(pane, *session), pane)
        }
        Closed::Tab { tab, .. } => {
            let taken = |p: PaneId| wt.locate_pane(p).is_some();
            if tab.leaves().iter().any(|(p, _)| taken(*p)) {
                return None;
            }
            let mut tab = tab.clone();
            tab.zoomed = None;
            let focused = tab.focused;
            (tab, focused)
        }
    };
    let gid = if wt.group(group).is_some() {
        group
    } else {
        wt.focused_group().id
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

    /// Forget closed items past their deadline (called from `tick`); returns when to look
    /// again.
    pub(crate) fn expire_undo(&mut self, _now: Instant) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let focused = match &root {
            Node::Leaf { pane, .. } => *pane,
            Node::Split { .. } => PaneId(1),
        };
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

    fn alloc_from(n: u64) -> impl FnMut() -> PaneId {
        let mut next = n;
        move || {
            next += 1;
            PaneId(next)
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
            Place::Beside {
                neighbour: PaneId(2),
                dir: Dir::Right,
                after: false
            }
        );
        assert_eq!(
            place_of(&t, PaneId(3)),
            Place::Beside {
                neighbour: PaneId(2),
                dir: Dir::Down,
                after: true
            }
        );
        assert_eq!(
            place_of(&t, PaneId(2)),
            Place::Beside {
                neighbour: PaneId(3),
                dir: Dir::Down,
                after: false
            }
        );
        assert_eq!(place_of(&tab(leaf(1)), PaneId(1)), Place::OwnTab);
    }

    #[test]
    fn restore_beside_neighbour_same_dir_and_side() {
        let mut wt = WorktreeTabs::single(vec![tab(leaf(1))], 0);
        let c = pane_closed(
            1,
            0,
            Place::Beside {
                neighbour: PaneId(1),
                dir: Dir::Down,
                after: true,
            },
        );
        let p = restore(&mut wt, &c, &mut alloc_from(10)).unwrap();
        assert_eq!(p, PaneId(11));
        let t = wt.active_tab().unwrap();
        assert_eq!(t.focused, PaneId(11));
        assert_eq!(
            t.root,
            split(
                Dir::Down,
                leaf(1),
                Node::Leaf {
                    pane: PaneId(11),
                    session: 99
                }
            )
        );
        // before side
        let mut wt = WorktreeTabs::single(vec![tab(leaf(1))], 0);
        let c = pane_closed(
            1,
            0,
            Place::Beside {
                neighbour: PaneId(1),
                dir: Dir::Right,
                after: false,
            },
        );
        restore(&mut wt, &c, &mut alloc_from(10)).unwrap();
        let Node::Split { dir, a, .. } = &wt.active_tab().unwrap().root else {
            panic!("split")
        };
        assert_eq!(*dir, Dir::Right);
        assert!(matches!(**a, Node::Leaf { session: 99, .. }));
    }

    #[test]
    fn restore_falls_back_to_own_tab_then_focused_group() {
        let mut wt = WorktreeTabs::single(vec![tab(leaf(1)), tab(leaf(2))], 0);
        let gone = Place::Beside {
            neighbour: PaneId(77),
            dir: Dir::Right,
            after: true,
        };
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
        assert_eq!(p, closed_tab.focused);
        let g = wt.focused_group();
        assert_eq!(g.tabs.len(), 3);
        assert_eq!(g.active, 1);
        assert_eq!(g.tabs[1].root, closed_tab.root);
        // restoring again would clash with the live panes
        assert!(restore(&mut wt, &c, &mut alloc_from(10)).is_none());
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

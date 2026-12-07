//! Split tree of terminal panes inside one tab.

use crate::geom::{self, Rect};
use serde::{Deserialize, Serialize};
use twenty2nd_proto::SessionId;

/// Gap between two panes (and between two tab groups), in points: the window background
/// shows through it.
pub const DIVIDER: f32 = twenty2nd_design::tokens::LAYOUT_PANE_GAP;
/// Width of the invisible strip that can be dragged to move a divider: the gap and a point
/// into the pane on either side.
pub const DIVIDER_HIT: f32 = DIVIDER + 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PaneId(pub u64);

/// Split direction: `Right` puts the halves side by side, `Down` stacks them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dir {
    Right,
    Down,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Node {
    Leaf {
        pane: PaneId,
        session: SessionId,
        /// The user's name for the pane (Rename Pane, G6): its header's title, and its tab's
        /// while focused. Kept with the leaf, so it moves with the pane, survives a rebuild
        /// (a new session in the same leaf) and Undo Close. Never written while `None`.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "lenient_label"
        )]
        label: Option<String>,
    },
    Split {
        dir: Dir,
        /// Share of the space (minus the divider) given to `a`.
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    pub root: Node,
    pub focused: PaneId,
    /// The pane shown alone over the whole tab area, while zoomed. A drawing override only:
    /// the tree keeps every pane. Not saved; cleared by a split, any close, moving the focus
    /// to another pane and the zoomed session exiting.
    #[serde(skip)]
    pub zoomed: Option<PaneId>,
    /// The user's name for the tab (Rename Tab, G6): its capsule's title before any pane's.
    /// Never written while `None`, so older files and unlabeled layouts are unchanged.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_label"
    )]
    pub label: Option<String>,
}

/// A saved label, cleaned again (`clean_label`: the file may be hand-edited); a value that is
/// not a string loads as no label instead of failing the whole layout.
fn lenient_label<'de, D>(d: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(d)?;
    Ok(value.as_str().and_then(crate::models::tabs::clean_label))
}

/// What `Tab::close` removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed {
    pub session: SessionId,
    /// The closed pane was the last one; the caller drops the tab.
    pub tab_now_empty: bool,
}

/// `rect` cut for a split: (a, b, divider).
pub fn split_rect(rect: Rect, dir: Dir, ratio: f32) -> (Rect, Rect, Rect) {
    match dir {
        Dir::Right => {
            let x = rect.min.x + (rect.width() - DIVIDER).max(0.0) * ratio;
            let a = Rect::from_min_max(rect.min, geom::pos2(x, rect.max.y));
            let div = Rect::from_min_max(
                geom::pos2(x, rect.min.y),
                geom::pos2(x + DIVIDER, rect.max.y),
            );
            let b = Rect::from_min_max(geom::pos2(x + DIVIDER, rect.min.y), rect.max);
            (a, b, div)
        }
        Dir::Down => {
            let y = rect.min.y + (rect.height() - DIVIDER).max(0.0) * ratio;
            let a = Rect::from_min_max(rect.min, geom::pos2(rect.max.x, y));
            let div = Rect::from_min_max(
                geom::pos2(rect.min.x, y),
                geom::pos2(rect.max.x, y + DIVIDER),
            );
            let b = Rect::from_min_max(geom::pos2(rect.min.x, y + DIVIDER), rect.max);
            (a, b, div)
        }
    }
}

impl Node {
    /// An unlabeled leaf.
    pub fn leaf(pane: PaneId, session: SessionId) -> Node {
        Node::Leaf {
            pane,
            session,
            label: None,
        }
    }

    /// The label of leaf `pane` (`None` for a split or another pane): a mutable slot.
    fn label_slot(&mut self, pane: PaneId) -> Option<&mut Option<String>> {
        match self {
            Node::Leaf { pane: p, label, .. } if *p == pane => Some(label),
            Node::Leaf { .. } => None,
            Node::Split { a, b, .. } => a.label_slot(pane).or_else(|| b.label_slot(pane)),
        }
    }

    /// The label of the first leaf matching `hit`.
    fn label_where(&self, hit: &dyn Fn(PaneId, SessionId) -> bool) -> Option<&str> {
        match self {
            Node::Leaf {
                pane,
                session,
                label,
            } if hit(*pane, *session) => label.as_deref(),
            Node::Leaf { .. } => None,
            Node::Split { a, b, .. } => a.label_where(hit).or_else(|| b.label_where(hit)),
        }
    }

    fn leaves(&self, out: &mut Vec<(PaneId, SessionId)>) {
        match self {
            Node::Leaf { pane, session, .. } => out.push((*pane, *session)),
            Node::Split { a, b, .. } => {
                a.leaves(out);
                b.leaves(out);
            }
        }
    }

    fn first(&self) -> PaneId {
        match self {
            Node::Leaf { pane, .. } => *pane,
            Node::Split { a, .. } => a.first(),
        }
    }

    fn last(&self) -> PaneId {
        match self {
            Node::Leaf { pane, .. } => *pane,
            Node::Split { b, .. } => b.last(),
        }
    }

    fn rects(&self, area: Rect, out: &mut Vec<(PaneId, Rect)>) {
        match self {
            Node::Leaf { pane, .. } => out.push((*pane, area)),
            Node::Split { dir, ratio, a, b } => {
                let (ra, rb, _) = split_rect(area, *dir, *ratio);
                a.rects(ra, out);
                b.rects(rb, out);
            }
        }
    }

    fn dividers(&self, area: Rect, path: &mut Vec<bool>, out: &mut Vec<(Vec<bool>, Rect, Dir)>) {
        if let Node::Split { dir, ratio, a, b } = self {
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

    /// How many slots this node fills along `dir`: a split in `dir` adds up its halves,
    /// anything else (a pane, a split the other way) is one.
    fn span(&self, dir: Dir) -> usize {
        match self {
            Node::Split { dir: d, a, b, .. } if *d == dir => a.span(dir) + b.span(dir),
            _ => 1,
        }
    }

    /// Give every slot of each same-direction run an equal share; true when a ratio changed.
    fn balance(&mut self) -> bool {
        let Node::Split { dir, ratio, a, b } = self else {
            return false;
        };
        let (na, nb) = (a.span(*dir), b.span(*dir));
        let even = na as f32 / (na + nb) as f32;
        let changed = *ratio != even;
        *ratio = even;
        let ca = a.balance();
        let cb = b.balance();
        changed || ca || cb
    }

    /// Replace the leaf `pane` with `with(leaf)`; true when found.
    fn replace_leaf(&mut self, pane: PaneId, with: &mut dyn FnMut(Node) -> Node) -> bool {
        match self {
            Node::Leaf { pane: p, .. } if *p == pane => {
                let old = std::mem::replace(self, Node::leaf(pane, 0));
                *self = with(old);
                true
            }
            Node::Leaf { .. } => false,
            Node::Split { a, b, .. } => a.replace_leaf(pane, with) || b.replace_leaf(pane, with),
        }
    }
}

/// Removal result: the remaining subtree (None if it was the removed leaf), and the removed
/// session plus the pane that should take focus.
type Removed = (Option<Node>, Option<(SessionId, Option<PaneId>)>);

fn remove(node: Node, pane: PaneId) -> Removed {
    match node {
        Node::Leaf {
            pane: p, session, ..
        } if p == pane => (None, Some((session, None))),
        leaf @ Node::Leaf { .. } => (Some(leaf), None),
        Node::Split { dir, ratio, a, b } => {
            let (na, hit) = remove(*a, pane);
            if let Some((session, next)) = hit {
                return match na {
                    None => {
                        let next = next.or(Some(b.first()));
                        (Some(*b), Some((session, next)))
                    }
                    Some(na) => (
                        Some(Node::Split {
                            dir,
                            ratio,
                            a: Box::new(na),
                            b,
                        }),
                        Some((session, next)),
                    ),
                };
            }
            let na = na.expect("subtree without the pane is kept");
            let (nb, hit) = remove(*b, pane);
            match (nb, hit) {
                (None, Some((session, next))) => {
                    let next = next.or(Some(na.last()));
                    (Some(na), Some((session, next)))
                }
                (Some(nb), hit) => (
                    Some(Node::Split {
                        dir,
                        ratio,
                        a: Box::new(na),
                        b: Box::new(nb),
                    }),
                    hit,
                ),
                (None, None) => unreachable!("a subtree disappears only when it held the pane"),
            }
        }
    }
}

impl Tab {
    pub fn new(pane: PaneId, session: SessionId) -> Tab {
        Tab {
            root: Node::leaf(pane, session),
            focused: pane,
            zoomed: None,
            label: None,
        }
    }

    /// Split the focused pane in `dir`, putting `pane` (running `session`) in the new half and
    /// focusing it. Refuses (false) when either half would be smaller than `min` along `dir`.
    /// A zoomed tab is restored first, and the size check is against the restored split
    /// (exactly as a split after un-zooming); a refusal leaves it restored.
    pub fn split(
        &mut self,
        dir: Dir,
        pane: PaneId,
        session: SessionId,
        area: Rect,
        min: geom::Vec2,
    ) -> bool {
        self.zoomed = None;
        let Some(rect) = self.rect_of(self.focused, area) else {
            return false;
        };
        let (a, b, _) = split_rect(rect, dir, 0.5);
        let fits = match dir {
            Dir::Right => a.width() >= min.x && b.width() >= min.x,
            Dir::Down => a.height() >= min.y && b.height() >= min.y,
        };
        if !fits {
            return false;
        }
        let new = Node::leaf(pane, session);
        let mut new = Some(new);
        let done = self
            .root
            .replace_leaf(self.focused, &mut |old| Node::Split {
                dir,
                ratio: 0.5,
                a: Box::new(old),
                b: Box::new(new.take().expect("replaced once")),
            });
        if done {
            self.focused = pane;
        }
        done
    }

    /// Remove `pane`; its sibling takes the parent's place (and the focus, if `pane` had it).
    pub fn close(&mut self, pane: PaneId) -> Option<Closed> {
        if let Node::Leaf {
            pane: p, session, ..
        } = self.root
        {
            return (p == pane).then_some(Closed {
                session,
                tab_now_empty: true,
            });
        }
        let root = std::mem::replace(&mut self.root, Node::leaf(pane, 0));
        let (rest, hit) = remove(root, pane);
        self.root = rest.expect("a split root keeps at least one side");
        let (session, next) = hit?;
        self.zoomed = None;
        if self.focused == pane {
            self.focused = next.unwrap_or_else(|| self.root.first());
        }
        Some(Closed {
            session,
            tab_now_empty: false,
        })
    }

    pub fn rects(&self, area: Rect) -> Vec<(PaneId, Rect)> {
        let mut out = Vec::new();
        self.root.rects(area, &mut out);
        out
    }

    /// The panes to draw in `area`: only the zoomed pane, over all of it, while zoomed;
    /// otherwise every pane as [`Tab::rects`] cuts them.
    pub fn layout(&self, area: Rect) -> Vec<(PaneId, Rect)> {
        match self.zoomed {
            Some(z) if self.leaves().iter().any(|(p, _)| *p == z) => vec![(z, area)],
            _ => self.rects(area),
        }
    }

    /// Zoom the focused pane, or restore the split when zoomed. A tab of one pane has
    /// nothing to zoom.
    pub fn toggle_zoom(&mut self) {
        self.zoomed = match self.zoomed {
            None if self.leaves().len() > 1 => Some(self.focused),
            _ => None,
        };
    }

    /// Balance Splits: within each run of same-direction splits every pane (or cross-direction
    /// block) gets an equal share of the space minus the dividers. Panes keep their order, the
    /// focus and the zoom. True when a ratio changed. Not clamped to the drag range: a run of
    /// more than 10 panes gets an outer ratio under 0.1, and its first drag snaps to 0.1.
    pub fn balance(&mut self) -> bool {
        self.root.balance()
    }

    /// Split Best Fit: the direction that cuts the focused pane across its longer side in
    /// `area` (side by side when it is at least as wide as tall), measured on the restored
    /// layout as [`Tab::split`] does. `None` when the tab has no focused pane.
    pub fn best_fit_dir(&self, area: Rect) -> Option<Dir> {
        let rect = self.rect_of(self.focused, area)?;
        Some(if rect.width() >= rect.height() {
            Dir::Right
        } else {
            Dir::Down
        })
    }

    fn rect_of(&self, pane: PaneId, area: Rect) -> Option<Rect> {
        self.rects(area)
            .into_iter()
            .find(|(p, _)| *p == pane)
            .map(|(_, r)| r)
    }

    /// Every divider: path to its split (`false` = `a`, `true` = `b`), hairline rect, direction.
    pub fn dividers(&self, area: Rect) -> Vec<(Vec<bool>, Rect, Dir)> {
        let mut out = Vec::new();
        self.root.dividers(area, &mut Vec::new(), &mut out);
        out
    }

    /// The area the split at `path` divides, or `None` when `path` does not lead to a split.
    pub fn split_area(&self, path: &[bool], area: Rect) -> Option<Rect> {
        let mut node = &self.root;
        let mut area = area;
        for &side in path {
            match node {
                Node::Split { dir, ratio, a, b } => {
                    let (ra, rb, _) = split_rect(area, *dir, *ratio);
                    (node, area) = if side { (&**b, rb) } else { (&**a, ra) };
                }
                Node::Leaf { .. } => return None,
            }
        }
        matches!(node, Node::Split { .. }).then_some(area)
    }

    /// Set the ratio of the split at `path`, clamped to 0.1..=0.9.
    pub fn set_ratio(&mut self, path: &[bool], ratio: f32) {
        let mut node = &mut self.root;
        for &side in path {
            match node {
                Node::Split { a, b, .. } => node = if side { b } else { a },
                Node::Leaf { .. } => return,
            }
        }
        if let Node::Split { ratio: r, .. } = node {
            *r = ratio.clamp(0.1, 0.9);
        }
    }

    pub fn focus_next(&mut self) {
        self.step_focus(1);
    }

    pub fn focus_prev(&mut self) {
        self.step_focus(-1);
    }

    fn step_focus(&mut self, by: isize) {
        let leaves = self.leaves();
        let n = leaves.len() as isize;
        let i = leaves
            .iter()
            .position(|(p, _)| *p == self.focused)
            .unwrap_or(0) as isize;
        let next = leaves[(i + by).rem_euclid(n) as usize].0;
        if next != self.focused {
            self.zoomed = None;
        }
        self.focused = next;
    }

    /// Panes in reading order (left to right, top to bottom).
    pub fn leaves(&self) -> Vec<(PaneId, SessionId)> {
        let mut out = Vec::new();
        self.root.leaves(&mut out);
        out
    }

    /// Point the pane showing session `from` at session `to`. False when no pane shows `from`.
    pub fn replace_session(&mut self, from: SessionId, to: SessionId) -> bool {
        fn walk(node: &mut Node, from: SessionId, to: SessionId) -> bool {
            match node {
                Node::Leaf { session, .. } if *session == from => {
                    *session = to;
                    true
                }
                Node::Leaf { .. } => false,
                Node::Split { a, b, .. } => walk(a, from, to) || walk(b, from, to),
            }
        }
        walk(&mut self.root, from, to)
    }

    /// Point pane `pane` at session `to`. False when the tab has no such pane.
    pub fn set_session(&mut self, pane: PaneId, to: SessionId) -> bool {
        fn walk(node: &mut Node, pane: PaneId, to: SessionId) -> bool {
            match node {
                Node::Leaf {
                    pane: p, session, ..
                } if *p == pane => {
                    *session = to;
                    true
                }
                Node::Leaf { .. } => false,
                Node::Split { a, b, .. } => walk(a, pane, to) || walk(b, pane, to),
            }
        }
        walk(&mut self.root, pane, to)
    }

    /// Pane `pane`'s user label (Rename Pane), if it has one.
    pub fn pane_label(&self, pane: PaneId) -> Option<&str> {
        self.root.label_where(&|p, _| p == pane)
    }

    /// The user label of the pane showing `session`, if it has one.
    pub fn session_label(&self, session: SessionId) -> Option<&str> {
        self.root.label_where(&|_, s| s == session)
    }

    /// Set (or, `None`, clear) pane `pane`'s label. False when the tab has no such pane.
    pub fn set_pane_label(&mut self, pane: PaneId, label: Option<String>) -> bool {
        match self.root.label_slot(pane) {
            Some(slot) => {
                *slot = label;
                true
            }
            None => false,
        }
    }

    /// Session of the focused pane.
    pub fn focused_session(&self) -> Option<SessionId> {
        self.leaves()
            .into_iter()
            .find(|(p, _)| *p == self.focused)
            .map(|(_, s)| s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(800.0, 600.0))
    }

    const MIN: geom::Vec2 = geom::vec2(40.0, 20.0);

    /// A | (B / C), focus on C.
    fn three() -> Tab {
        let mut t = Tab::new(PaneId(1), 10);
        assert!(t.split(Dir::Right, PaneId(2), 20, area(), MIN));
        assert!(t.split(Dir::Down, PaneId(3), 30, area(), MIN));
        t
    }

    #[test]
    fn split_creates_sibling_and_focuses_new() {
        let mut t = Tab::new(PaneId(1), 10);
        assert!(t.split(Dir::Right, PaneId(2), 20, area(), MIN));
        assert_eq!(t.focused, PaneId(2));
        assert_eq!(t.leaves(), vec![(PaneId(1), 10), (PaneId(2), 20)]);
        assert!(matches!(
            t.root,
            Node::Split {
                dir: Dir::Right,
                ..
            }
        ));
    }

    #[test]
    fn close_collapses_parent() {
        let mut t = three();
        t.focused = PaneId(2);
        let closed = t.close(PaneId(2)).unwrap();
        assert_eq!(
            closed,
            Closed {
                session: 20,
                tab_now_empty: false
            }
        );
        assert_eq!(t.leaves(), vec![(PaneId(1), 10), (PaneId(3), 30)]);
        assert_eq!(t.focused, PaneId(3));
        // The collapsed split is gone: A | C directly.
        match &t.root {
            Node::Split {
                dir: Dir::Right,
                a,
                b,
                ..
            } => {
                assert!(matches!(
                    **a,
                    Node::Leaf {
                        pane: PaneId(1),
                        ..
                    }
                ));
                assert!(matches!(
                    **b,
                    Node::Leaf {
                        pane: PaneId(3),
                        ..
                    }
                ));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn close_last_pane_empties_tab() {
        let mut t = Tab::new(PaneId(1), 10);
        assert_eq!(t.close(PaneId(9)), None);
        assert_eq!(
            t.close(PaneId(1)),
            Some(Closed {
                session: 10,
                tab_now_empty: true
            })
        );
    }

    #[test]
    fn rects_partition_area_with_divider() {
        let mut t = Tab::new(PaneId(1), 10);
        assert!(t.split(Dir::Right, PaneId(2), 20, area(), MIN));
        let rects = t.rects(area());
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].1.width(), 396.0);
        assert_eq!(rects[1].1.width(), 396.0);
        assert_eq!(rects[0].1.union(rects[1].1), area());
        let divs = t.dividers(area());
        assert_eq!(divs.len(), 1);
        assert_eq!(divs[0].0, Vec::<bool>::new());
        assert_eq!(divs[0].1.width(), 8.0);
    }

    #[test]
    fn panes_are_separated_by_the_gap() {
        use twenty2nd_design::tokens::LAYOUT_PANE_GAP;
        assert_eq!(DIVIDER, LAYOUT_PANE_GAP);
        const { assert!(DIVIDER_HIT >= DIVIDER) };
        let t = three();
        let r = t.rects(area());
        // A | B side by side, B over C: the gap between each neighbour pair, and the divider
        // fills exactly that gap.
        assert_eq!(r[1].1.min.x - r[0].1.max.x, LAYOUT_PANE_GAP);
        assert_eq!(r[2].1.min.y - r[1].1.max.y, LAYOUT_PANE_GAP);
        let divs = t.dividers(area());
        assert_eq!(divs[0].1.min.x, r[0].1.max.x);
        assert_eq!(divs[0].1.max.x, r[1].1.min.x);
        assert_eq!(divs[1].1.min.y, r[1].1.max.y);
        assert_eq!(divs[1].1.max.y, r[2].1.min.y);
    }

    #[test]
    fn focus_next_wraps_in_reading_order() {
        let mut t = three();
        assert_eq!(t.focused, PaneId(3));
        t.focus_next();
        assert_eq!(t.focused, PaneId(1));
        t.focus_next();
        assert_eq!(t.focused, PaneId(2));
        t.focus_prev();
        t.focus_prev();
        assert_eq!(t.focused, PaneId(3));
    }

    #[test]
    fn split_area_follows_path() {
        let t = three();
        assert_eq!(t.split_area(&[], area()), Some(area()));
        let right = t.rects(area())[1].1.union(t.rects(area())[2].1);
        assert_eq!(t.split_area(&[true], area()), Some(right));
        assert_eq!(t.split_area(&[false], area()), None);
    }

    #[test]
    fn ratio_clamped() {
        let mut t = three();
        t.set_ratio(&[], 0.0);
        t.set_ratio(&[true], 5.0);
        match &t.root {
            Node::Split { ratio, b, .. } => {
                assert_eq!(*ratio, 0.1);
                assert!(matches!(**b, Node::Split { ratio, .. } if ratio == 0.9));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn min_pane_size_refuses_split() {
        let small = Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(70.0, 30.0));
        let mut t = Tab::new(PaneId(1), 10);
        assert!(!t.split(Dir::Right, PaneId(2), 20, small, MIN));
        assert!(!t.split(Dir::Down, PaneId(2), 20, small, MIN));
        assert_eq!(t, Tab::new(PaneId(1), 10));
    }

    #[test]
    fn zoom_shows_only_the_focused_pane() {
        let mut t = three();
        t.toggle_zoom();
        assert_eq!(t.zoomed, Some(PaneId(3)));
        assert_eq!(t.layout(area()), vec![(PaneId(3), area())]);
        // The tree itself is untouched: the unzoomed rects still hold all three.
        assert_eq!(t.rects(area()).len(), 3);
        assert_eq!(t.leaves().len(), 3);
    }

    #[test]
    fn toggle_zoom_restores() {
        let mut t = three();
        let before = t.layout(area());
        assert_eq!(before, t.rects(area()));
        t.toggle_zoom();
        t.toggle_zoom();
        assert_eq!(t.zoomed, None);
        assert_eq!(t.layout(area()), before);
        // One pane: nothing to zoom.
        let mut one = Tab::new(PaneId(1), 10);
        one.toggle_zoom();
        assert_eq!(one.zoomed, None);
    }

    #[test]
    fn split_or_close_clears_zoom() {
        let mut t = three();
        t.toggle_zoom();
        assert!(t.split(Dir::Right, PaneId(4), 40, area(), MIN));
        assert_eq!(t.zoomed, None);
        // Closing any pane, not only the zoomed one.
        t.toggle_zoom();
        assert_eq!(t.zoomed, Some(PaneId(4)));
        t.close(PaneId(1)).unwrap();
        assert_eq!(t.zoomed, None);
        // Moving the focus to another pane.
        t.toggle_zoom();
        t.focus_next();
        assert_eq!(t.zoomed, None);
        t.toggle_zoom();
        t.focus_prev();
        assert_eq!(t.zoomed, None);
        // A zoom on a pane the tree no longer holds shows the whole tree.
        t.zoomed = Some(PaneId(99));
        assert_eq!(t.layout(area()), t.rects(area()));
    }

    #[test]
    fn split_while_zoomed_unzooms_then_splits_normally() {
        let mut t = three();
        let mut after_unzoom = t.clone();
        t.toggle_zoom();
        assert!(t.split(Dir::Down, PaneId(4), 40, area(), MIN));
        assert!(after_unzoom.split(Dir::Down, PaneId(4), 40, area(), MIN));
        assert_eq!(t, after_unzoom);
        assert_eq!(t.zoomed, None);
        // Pane 4 is a quarter-height slice: too small to split again unzoomed, so the zoomed
        // split is refused too, and the zoom does not stay on.
        let tall = geom::vec2(MIN.x, 200.0);
        t.toggle_zoom();
        assert_eq!(t.zoomed, Some(PaneId(4)));
        let before = t.root.clone();
        assert!(!t.split(Dir::Down, PaneId(5), 50, area(), tall));
        assert_eq!(t.zoomed, None);
        assert_eq!(t.root, before);
    }

    #[test]
    fn zoom_is_not_persisted() {
        let mut t = three();
        t.toggle_zoom();
        let json = serde_json::to_string(&t).unwrap();
        assert!(!json.contains("zoomed"), "{json}");
        let back: Tab = serde_json::from_str(&json).unwrap();
        assert_eq!(back.zoomed, None);
        assert_eq!(back.root, t.root);
    }

    #[test]
    fn tab_serde_round_trip() {
        let t = three();
        let json = serde_json::to_string(&t).unwrap();
        let back: Tab = serde_json::from_str(&json).unwrap();
        assert_eq!(back, t);
    }

    /// G6: a tab's and a pane's label are saved only when set, read back cleaned, and a file
    /// without them (or with a malformed one) loads as unlabeled.
    #[test]
    fn labels_round_trip_and_stay_optional() {
        let mut t = three();
        let json = serde_json::to_string(&t).unwrap();
        assert!(!json.contains("label"), "{json}");
        assert!(t.set_pane_label(PaneId(2), Some("logs".into())));
        assert!(!t.set_pane_label(PaneId(9), Some("x".into())));
        t.label = Some("auth".into());
        assert_eq!(t.pane_label(PaneId(2)), Some("logs"));
        assert_eq!(t.pane_label(PaneId(1)), None);
        assert_eq!(t.session_label(20), Some("logs"));
        assert_eq!(t.session_label(10), None);
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(json.matches("label").count(), 2, "{json}");
        let back: Tab = serde_json::from_str(&json).unwrap();
        assert_eq!(back, t);
        // Old files: no label keys.
        let old = r#"{"root":{"Leaf":{"pane":1,"session":10}},"focused":1}"#;
        let back: Tab = serde_json::from_str(old).unwrap();
        assert_eq!(back, Tab::new(PaneId(1), 10));
        // A hand-edited label is cleaned; one of the wrong type is dropped, not fatal.
        let edited = r#"{"root":{"Leaf":{"pane":1,"session":10,"label":" a\u001bb "}},
            "focused":1,"label":7}"#;
        let back: Tab = serde_json::from_str(edited).unwrap();
        assert_eq!(back.pane_label(PaneId(1)), Some("a b"));
        assert_eq!(back.label, None);
        // Clearing.
        assert!(t.set_pane_label(PaneId(2), None));
        assert_eq!(t.pane_label(PaneId(2)), None);
    }

    /// A split keeps the old pane's label on the old pane; the new one starts unlabeled.
    #[test]
    fn split_and_close_keep_labels_on_their_panes() {
        let mut t = Tab::new(PaneId(1), 10);
        t.set_pane_label(PaneId(1), Some("a".into()));
        assert!(t.split(Dir::Right, PaneId(2), 20, area(), MIN));
        assert_eq!(t.pane_label(PaneId(1)), Some("a"));
        assert_eq!(t.pane_label(PaneId(2)), None);
        t.set_pane_label(PaneId(2), Some("b".into()));
        assert!(t.split(Dir::Down, PaneId(3), 30, area(), MIN));
        t.close(PaneId(1));
        assert_eq!(t.pane_label(PaneId(2)), Some("b"));
        assert!(t.set_session(PaneId(2), 99));
        assert_eq!(
            t.session_label(99),
            Some("b"),
            "a new session keeps the pane's label"
        );
    }

    fn leaf(p: u64) -> Node {
        Node::leaf(PaneId(p), p * 10)
    }

    fn sp(dir: Dir, ratio: f32, a: Node, b: Node) -> Node {
        Node::Split {
            dir,
            ratio,
            a: Box::new(a),
            b: Box::new(b),
        }
    }

    fn tab_of(root: Node, focused: u64) -> Tab {
        Tab {
            root,
            focused: PaneId(focused),
            zoomed: None,
            label: None,
        }
    }

    fn ratio_at(t: &Tab, path: &[bool]) -> f32 {
        let mut node = &t.root;
        for &side in path {
            match node {
                Node::Split { a, b, .. } => node = if side { b } else { a },
                Node::Leaf { .. } => panic!("no split at {path:?}"),
            }
        }
        match node {
            Node::Split { ratio, .. } => *ratio,
            Node::Leaf { .. } => panic!("no split at {path:?}"),
        }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn balance_one_pane_is_a_no_op() {
        let mut t = Tab::new(PaneId(1), 10);
        assert!(!t.balance());
        assert_eq!(t, Tab::new(PaneId(1), 10));
        // Already balanced: nothing changes either.
        let mut two = tab_of(sp(Dir::Right, 0.5, leaf(1), leaf(2)), 2);
        let before = two.clone();
        assert!(!two.balance());
        assert_eq!(two, before);
    }

    /// A | B | (C / D / E) | F, built with skewed ratios and a chain nested on both sides:
    /// the four columns share the width, C, D and E share their column's height, and a
    /// cross-direction split counts as one slot of its parent's run.
    #[test]
    fn balance_nested_mixed_directions() {
        let column = sp(
            Dir::Down,
            0.8,
            leaf(3),
            sp(Dir::Down, 0.2, leaf(4), leaf(5)),
        );
        let root = sp(
            Dir::Right,
            0.7,
            sp(Dir::Right, 0.1, leaf(1), leaf(2)),
            sp(Dir::Right, 0.9, column, leaf(6)),
        );
        let mut t = tab_of(root, 4);
        t.zoomed = Some(PaneId(4));
        let leaves = t.leaves();
        assert!(t.balance());
        assert_eq!(t.leaves(), leaves, "panes keep their order");
        assert_eq!(t.focused, PaneId(4), "and the focus");
        assert_eq!(t.zoomed, Some(PaneId(4)));
        // Root: 2 columns of 4 on the left.
        assert!(near(ratio_at(&t, &[]), 0.5), "{}", ratio_at(&t, &[]));
        assert!(near(ratio_at(&t, &[false]), 0.5));
        assert!(near(ratio_at(&t, &[true]), 0.5));
        // The column: C over (D / E), so C gets a third.
        assert!(near(ratio_at(&t, &[true, false]), 1.0 / 3.0));
        assert!(near(ratio_at(&t, &[true, false, true]), 0.5));
        let r = t.rects(area());
        let w: Vec<f32> = [0, 1, 2, 5].iter().map(|&i| r[i].1.width()).collect();
        let h: Vec<f32> = [2, 3, 4].iter().map(|&i| r[i].1.height()).collect();
        for x in &w {
            assert!((x - w[0]).abs() <= DIVIDER, "columns {w:?}");
        }
        for y in &h {
            assert!((y - h[0]).abs() <= DIVIDER, "rows {h:?}");
        }
        // The A | B pair is a chain of its own direction: weights 1 : 3 would be wrong.
        let mut lopsided = tab_of(
            sp(
                Dir::Right,
                0.5,
                leaf(1),
                sp(
                    Dir::Down,
                    0.5,
                    leaf(2),
                    sp(Dir::Down, 0.5, leaf(3), leaf(4)),
                ),
            ),
            1,
        );
        lopsided.balance();
        assert!(
            near(ratio_at(&lopsided, &[]), 0.5),
            "a Down run is one column"
        );
        assert!(near(ratio_at(&lopsided, &[true]), 1.0 / 3.0));
    }

    /// Splitting the newest pane again and again nests a chain in `b`; splitting the first
    /// pane nests it in `a`. Balanced, every pane of the chain gets the same width.
    #[test]
    fn balance_deep_chain() {
        let wide = Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(4000.0, 600.0));
        for first in [false, true] {
            let mut t = Tab::new(PaneId(1), 10);
            for p in 2..=7 {
                if first {
                    t.focused = PaneId(1);
                }
                assert!(t.split(Dir::Right, PaneId(p), p * 10, wide, MIN));
            }
            let focused = t.focused;
            let leaves = t.leaves();
            assert!(t.balance());
            assert_eq!(t.leaves(), leaves);
            assert_eq!(t.focused, focused);
            let widths: Vec<f32> = t.rects(wide).iter().map(|(_, r)| r.width()).collect();
            assert_eq!(widths.len(), 7);
            for x in &widths {
                assert!(
                    (x - widths[0]).abs() <= 2.0 * DIVIDER,
                    "first={first}: {widths:?}"
                );
            }
            // A second balance changes nothing.
            assert!(!t.balance());
        }
    }

    #[test]
    fn balanced_ratios_persist() {
        let mut t = three();
        t.set_ratio(&[], 0.8);
        t.balance();
        let json = serde_json::to_string(&t).unwrap();
        let back: Tab = serde_json::from_str(&json).unwrap();
        assert_eq!(back, t);
    }

    #[test]
    fn best_fit_follows_the_focused_panes_longer_side() {
        // One pane over the whole 800 x 600 area: wider than tall.
        let mut t = Tab::new(PaneId(1), 10);
        assert_eq!(t.best_fit_dir(area()), Some(Dir::Right));
        // Side by side: each half is 396 x 600.
        assert!(t.split(Dir::Right, PaneId(2), 20, area(), MIN));
        assert_eq!(t.best_fit_dir(area()), Some(Dir::Down));
        // A square splits side by side.
        let square = Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(300.0, 300.0));
        assert_eq!(
            Tab::new(PaneId(1), 10).best_fit_dir(square),
            Some(Dir::Right)
        );
        // Zoomed: the restored layout counts, as for a split.
        t.toggle_zoom();
        assert_eq!(t.best_fit_dir(area()), Some(Dir::Down));
        // A focus on a pane the tree does not hold: no answer.
        t.focused = PaneId(9);
        assert_eq!(t.best_fit_dir(area()), None);
    }
}

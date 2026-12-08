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
        /// A divider drag set `ratio` (G8, only with `Features::autobalance_splits`):
        /// Autobalance Splits keeps it, Balance Splits clears it. Absent in older files and
        /// not written while false, so files without drags are unchanged.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        user_sized: bool,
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
            Node::Split {
                dir, ratio, a, b, ..
            } => {
                let (ra, rb, _) = split_rect(area, *dir, *ratio);
                a.rects(ra, out);
                b.rects(rb, out);
            }
        }
    }

    fn dividers(&self, area: Rect, path: &mut Vec<bool>, out: &mut Vec<(Vec<bool>, Rect, Dir)>) {
        if let Node::Split {
            dir, ratio, a, b, ..
        } = self
        {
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

    /// Give every slot of each same-direction run an equal share and clear every drag mark;
    /// true when anything changed.
    fn balance(&mut self) -> bool {
        let Node::Split {
            dir,
            ratio,
            user_sized,
            a,
            b,
        } = self
        else {
            return false;
        };
        let (na, nb) = (a.span(*dir), b.span(*dir));
        let even = na as f32 / (na + nb) as f32;
        let changed = *ratio != even || *user_sized;
        *ratio = even;
        *user_sized = false;
        let ca = a.balance();
        let cb = b.balance();
        changed || ca || cb
    }

    /// A split in `dir`: part of the same-direction run its parent heads.
    fn splits_in(&self, dir: Dir) -> bool {
        matches!(self, Node::Split { dir: d, .. } if *d == dir)
    }

    /// The slots of the `dir` run this node heads (each maximal subtree that is not a `dir`
    /// split), in order, cut from `area` by the current ratios; and, for the divider between
    /// slot `i` and `i + 1`, where a dragged one must stay (its place in `pins`, else where it
    /// is now) or `None` for an undragged one.
    fn run_slots(
        &self,
        dir: Dir,
        area: Rect,
        pins: &[Pin],
        slots: &mut Vec<Rect>,
        marks: &mut Vec<Option<f32>>,
    ) {
        match self {
            Node::Split {
                ratio,
                user_sized,
                a,
                b,
                ..
            } if self.splits_in(dir) => {
                let (ra, rb, div) = split_rect(area, dir, *ratio);
                a.run_slots(dir, ra, pins, slots, marks);
                // The pin of this split: the one with a pane on each side of it (in a tree,
                // panes on either side of a split have that split as their lowest common one,
                // whatever was added or closed since).
                marks.push(user_sized.then(|| {
                    let (al, bl): (Vec<PaneId>, Vec<PaneId>) =
                        (leaf_ids(a).collect(), leaf_ids(b).collect());
                    pins.iter()
                        .find(|p| {
                            p.dir == dir
                                && al.iter().any(|q| p.a.contains(q))
                                && bl.iter().any(|q| p.b.contains(q))
                        })
                        .map_or(along(div, dir).0, |p| p.at)
                }));
                b.run_slots(dir, rb, pins, slots, marks);
            }
            _ => slots.push(area),
        }
    }

    /// Where each dragged divider of this subtree, laid out in `area`, is now.
    fn pins(&self, area: Rect, out: &mut Vec<Pin>) {
        if let Node::Split {
            dir,
            ratio,
            user_sized,
            a,
            b,
        } = self
        {
            let (ra, rb, div) = split_rect(area, *dir, *ratio);
            if *user_sized {
                let mut pin = Pin {
                    dir: *dir,
                    a: Vec::new(),
                    b: Vec::new(),
                    at: along(div, *dir).0,
                };
                pin.a.extend(leaf_ids(a));
                pin.b.extend(leaf_ids(b));
                out.push(pin);
            }
            a.pins(ra, out);
            b.pins(rb, out);
        }
    }

    /// The slots of the `dir` run this node heads, in order.
    fn run_slots_mut<'s>(&'s mut self, dir: Dir, out: &mut Vec<&'s mut Node>) {
        if !self.splits_in(dir) {
            out.push(self);
        } else if let Node::Split { a, b, .. } = self {
            a.run_slots_mut(dir, out);
            b.run_slots_mut(dir, out);
        }
    }

    /// Even the `dir` run this node heads by slot count (as Balance Splits does), slots
    /// untouched.
    fn even_run(&mut self, dir: Dir) {
        if !self.splits_in(dir) {
            return;
        }
        if let Node::Split { ratio, a, b, .. } = self {
            let (na, nb) = (a.span(dir), b.span(dir));
            *ratio = na as f32 / (na + nb) as f32;
            a.even_run(dir);
            b.even_run(dir);
        }
    }

    /// Set the ratios of the `dir` run this node heads so its slots get `sizes` (along `dir`,
    /// in order from `next`); returns the run's extent, dividers included.
    fn size_run(&mut self, dir: Dir, sizes: &[f32], next: &mut usize) -> f32 {
        if !self.splits_in(dir) {
            let w = sizes[*next];
            *next += 1;
            return w;
        }
        let Node::Split { ratio, a, b, .. } = self else {
            unreachable!("a split in dir");
        };
        let wa = a.size_run(dir, sizes, next);
        let wb = b.size_run(dir, sizes, next);
        // `split_rect` gives `a` the share `ratio` of the extent minus the divider.
        if wa + wb > 0.0 {
            *ratio = wa / (wa + wb);
        }
        wa + DIVIDER + wb
    }

    /// Autobalance Splits for this subtree, laid out in `old` by its current ratios and in
    /// `new` once evened. Each same-direction run is one row: a run without a dragged divider
    /// is evened by slot count (as Balance Splits does); in a run with some, every dragged
    /// divider keeps its place in the row (its place in `pins`, taken before a close moved
    /// it; scaled when evening an outer row changed this row's length) and the slots between
    /// two of them, or a dragged divider and the row's end, share that space evenly. Then
    /// each slot is autobalanced in turn, from its old place to its new one.
    fn autobalance(&mut self, old: Rect, new: Rect, pins: &[Pin]) {
        let dir = match self {
            Node::Split { dir, .. } => *dir,
            Node::Leaf { .. } => return,
        };
        let (mut old_slots, mut marks) = (Vec::new(), Vec::new());
        self.run_slots(dir, old, pins, &mut old_slots, &mut marks);
        if marks.iter().any(Option::is_some) {
            let sizes = pinned_sizes(dir, old, new, &marks);
            self.size_run(dir, &sizes, &mut 0);
        } else {
            self.even_run(dir);
        }
        let mut new_slots = Vec::new();
        self.run_slots(dir, new, &[], &mut new_slots, &mut Vec::new());
        let mut slots = Vec::new();
        self.run_slots_mut(dir, &mut slots);
        for ((slot, o), n) in slots.into_iter().zip(old_slots).zip(new_slots) {
            slot.autobalance(o, n, pins);
        }
    }

    /// The same shape with every ratio within `eps`.
    fn same_ratios(&self, other: &Node, eps: f32) -> bool {
        match (self, other) {
            (
                Node::Split {
                    ratio: r1,
                    a: a1,
                    b: b1,
                    ..
                },
                Node::Split {
                    ratio: r2,
                    a: a2,
                    b: b2,
                    ..
                },
            ) => (r1 - r2).abs() <= eps && a1.same_ratios(a2, eps) && b1.same_ratios(b2, eps),
            (Node::Leaf { .. }, Node::Leaf { .. }) => true,
            _ => false,
        }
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

/// `rect`'s start and length along `dir`.
fn along(rect: Rect, dir: Dir) -> (f32, f32) {
    match dir {
        Dir::Right => (rect.min.x, rect.width()),
        Dir::Down => (rect.min.y, rect.height()),
    }
}

/// Where a dragged divider was (`at`: its start along `dir`, on screen) and which panes were
/// on its `a` and `b` sides, to find its split again after a close reshaped the tree: the
/// split whose halves start with a pane of `a` and a pane of `b`.
#[derive(Debug, Clone)]
struct Pin {
    dir: Dir,
    a: Vec<PaneId>,
    b: Vec<PaneId>,
    at: f32,
}

fn leaf_ids(n: &Node) -> impl Iterator<Item = PaneId> {
    let mut out = Vec::new();
    n.leaves(&mut out);
    out.into_iter().map(|(p, _)| p)
}

/// Slot sizes along `dir` for a run that is laid out in `old` now and goes to `new`, its
/// dividers `marks` in order (`Some(at)`: dragged, to stay at `at` on screen, mapped from
/// `old` to `new` when evening an outer row changed them): the slots between two dragged
/// dividers (or one and the run's end) share that space evenly, less their dividers.
fn pinned_sizes(dir: Dir, old: Rect, new: Rect, marks: &[Option<f32>]) -> Vec<f32> {
    let (start, len_old) = along(old, dir);
    let len_new = along(new, dir).1;
    let scale = if len_old > 0.0 {
        len_new / len_old
    } else {
        1.0
    };
    let mut sizes = Vec::with_capacity(marks.len() + 1);
    let (mut lo, mut first) = (0.0, 0);
    for i in 0..=marks.len() {
        let hi = match marks.get(i) {
            None => len_new,
            Some(None) => continue,
            // Never before the previous pin, never past the end (a zero or too-short row
            // gives zero-size slots, not a panic: `f32::clamp` panics when min > max).
            Some(Some(at)) => ((at - start) * scale).max(lo).min(len_new.max(lo)),
        };
        let n = i + 1 - first;
        let size = ((hi - lo - (n - 1) as f32 * DIVIDER) / n as f32).max(0.0);
        sizes.extend(std::iter::repeat_n(size, n));
        lo = hi + DIVIDER;
        first = i + 1;
    }
    sizes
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
        Node::Split {
            dir,
            ratio,
            user_sized,
            a,
            b,
        } => {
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
                            user_sized,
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
                        user_sized,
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
                user_sized: false,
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
    /// focus and the zoom. True when a ratio (or a drag mark) changed. Not clamped to the drag
    /// range: a run of more than 10 panes gets an outer ratio under 0.1, and its first drag
    /// snaps to 0.1. An explicit reset: it evens dragged splits too and clears their marks.
    pub fn balance(&mut self) -> bool {
        self.root.balance()
    }

    /// Autobalance Splits (G8, after a split or a close; Rex: "Evenly resize a tab's panes
    /// when one opens or closes, keeping dividers you drag"), for the tab laid out in `area`:
    /// [`Tab::balance`], except that every dragged divider (`user_sized`) keeps its place on
    /// screen and the panes between dragged dividers share their space evenly (see
    /// `Node::autobalance`). Marks are kept. True when a ratio changed; a recomputation that
    /// moves nothing (float noise) leaves the ratios exactly as they were.
    pub fn autobalance(&mut self, area: Rect) -> bool {
        let before = self.clone();
        self.autobalance_from(&before, area)
    }

    /// [`Tab::autobalance`] after a close: each dragged divider stays where it was in
    /// `before` (this tab before the close, in the same `area`), not where the close moved it
    /// (the closed pane's sibling takes its space, carrying its dividers along).
    pub fn autobalance_from(&mut self, before: &Tab, area: Rect) -> bool {
        let mut pins = Vec::new();
        before.root.pins(area, &mut pins);
        let old = self.root.clone();
        self.root.autobalance(area, area, &pins);
        if self.root.same_ratios(&old, 1e-5) {
            self.root = old;
            return false;
        }
        true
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
                Node::Split {
                    dir, ratio, a, b, ..
                } => {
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
        self.set_ratio_marked(path, ratio, false);
    }

    /// A divider drag (G8): [`Tab::set_ratio`], and the split is marked `user_sized` so
    /// [`Tab::autobalance`] keeps it.
    pub fn drag_ratio(&mut self, path: &[bool], ratio: f32) {
        self.set_ratio_marked(path, ratio, true);
    }

    fn set_ratio_marked(&mut self, path: &[bool], ratio: f32, mark: bool) {
        let mut node = &mut self.root;
        for &side in path {
            match node {
                Node::Split { a, b, .. } => node = if side { b } else { a },
                Node::Leaf { .. } => return,
            }
        }
        if let Node::Split {
            ratio: r,
            user_sized,
            ..
        } = node
        {
            *r = ratio.clamp(0.1, 0.9);
            *user_sized |= mark;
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
            user_sized: false,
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

    // G8: Autobalance Splits.

    fn marked_at(t: &Tab, path: &[bool]) -> bool {
        let mut node = &t.root;
        for &side in path {
            match node {
                Node::Split { a, b, .. } => node = if side { b } else { a },
                Node::Leaf { .. } => panic!("no split at {path:?}"),
            }
        }
        match node {
            Node::Split { user_sized, .. } => *user_sized,
            Node::Leaf { .. } => panic!("no split at {path:?}"),
        }
    }

    fn widths(t: &Tab) -> Vec<f32> {
        t.rects(area()).iter().map(|(_, r)| r.width()).collect()
    }

    fn even(xs: &[f32]) -> bool {
        xs.iter().all(|x| (x - xs[0]).abs() <= DIVIDER)
    }

    /// Splitting the newest pane twice, autobalanced after each split: three equal columns.
    #[test]
    fn autobalanced_splits_give_thirds() {
        let mut t = Tab::new(PaneId(1), 10);
        for p in 2..=3 {
            assert!(t.split(Dir::Right, PaneId(p), p * 10, area(), MIN));
            t.autobalance(area());
        }
        let w = widths(&t);
        assert_eq!(w.len(), 3);
        assert!(even(&w), "{w:?}");
        assert!(near(ratio_at(&t, &[]), 1.0 / 3.0));
        assert!(near(ratio_at(&t, &[true]), 0.5));
        assert_eq!(t.focused, PaneId(3), "the new pane keeps the focus");
    }

    /// Without autobalance (the setting off) a split halves the focused pane, as before.
    #[test]
    fn plain_splits_still_halve_the_focused_pane() {
        let mut t = Tab::new(PaneId(1), 10);
        assert!(t.split(Dir::Right, PaneId(2), 20, area(), MIN));
        assert!(t.split(Dir::Right, PaneId(3), 30, area(), MIN));
        assert_eq!(ratio_at(&t, &[]), 0.5);
        assert_eq!(ratio_at(&t, &[true]), 0.5);
        let w = widths(&t);
        assert_eq!(w[0], 396.0);
        assert!(w[1] < 200.0 && (w[1] - w[2]).abs() < 1.0, "{w:?}");
        assert!(!marked_at(&t, &[]) && !marked_at(&t, &[true]));
    }

    /// A dragged divider keeps its place when a split elsewhere autobalances the tab; the
    /// dragged split's halves are still balanced inside.
    #[test]
    fn a_dragged_divider_survives_autobalance() {
        let mut t = Tab::new(PaneId(1), 10);
        assert!(t.split(Dir::Right, PaneId(2), 20, area(), MIN));
        t.drag_ratio(&[], 0.3);
        assert!(marked_at(&t, &[]));
        // Split B (right of the divider) twice, the same direction: the run's other splits
        // even out, the dragged one stays at 0.3.
        assert!(t.split(Dir::Right, PaneId(3), 30, area(), MIN));
        t.autobalance(area());
        assert!(t.split(Dir::Right, PaneId(4), 40, area(), MIN));
        assert!(t.autobalance(area()));
        assert!(near(ratio_at(&t, &[]), 0.3));
        assert!(near(ratio_at(&t, &[true, true]), 0.5));
        assert!(!marked_at(&t, &[true]), "a split made since is not marked");
        let w = widths(&t);
        assert!(even(&w[1..]), "B, C and D share the right part: {w:?}");
        // A split on the dragged split's left side: still 0.3.
        t.focused = PaneId(1);
        assert!(t.split(Dir::Down, PaneId(5), 50, area(), MIN));
        t.autobalance(area());
        assert!(near(ratio_at(&t, &[]), 0.3));
        assert!(near(ratio_at(&t, &[false]), 0.5));
        // A plain `set_ratio` (not a drag) marks nothing.
        let mut plain = Tab::new(PaneId(1), 10);
        assert!(plain.split(Dir::Right, PaneId(2), 20, area(), MIN));
        plain.set_ratio(&[], 0.3);
        assert!(!marked_at(&plain, &[]));
        assert!(plain.autobalance(area()));
        assert_eq!(ratio_at(&plain, &[]), 0.5);
    }

    /// Closing a pane of four autobalanced columns leaves three equal ones.
    #[test]
    fn close_then_autobalance_evens_the_rest() {
        let mut t = Tab::new(PaneId(1), 10);
        for p in 2..=4 {
            assert!(t.split(Dir::Right, PaneId(p), p * 10, area(), MIN));
            t.autobalance(area());
        }
        assert!(even(&widths(&t)));
        t.close(PaneId(2)).unwrap();
        // Without the rebalance the closed pane's quarter goes to its sibling alone.
        assert!(!even(&widths(&t)), "{:?}", widths(&t));
        assert!(t.autobalance(area()));
        let w = widths(&t);
        assert_eq!(w.len(), 3);
        assert!(even(&w), "{w:?}");
    }

    /// (A | B) / C, focus on C.
    fn ab_over_c() -> Tab {
        let ab = sp(Dir::Right, 0.5, leaf(1), leaf(2));
        tab_of(sp(Dir::Down, 0.5, ab, leaf(3)), 3)
    }

    /// A close that collapses a split drops that split's mark; a split that survives (its
    /// own halves intact, or merely moved up) keeps its own.
    #[test]
    fn close_keeps_a_mark_only_on_the_same_split() {
        // (A | B) / C, both dividers dragged. Close C: the root collapses and the dragged
        // A | B split moves up as the root, its mark and ratio kept.
        let mut t = ab_over_c();
        t.drag_ratio(&[false], 0.3);
        t.drag_ratio(&[], 0.7);
        t.close(PaneId(3)).unwrap();
        assert_eq!(ratio_at(&t, &[]), 0.3);
        assert!(
            marked_at(&t, &[]),
            "the surviving split is the dragged A | B"
        );
        t.autobalance(area());
        assert_eq!(ratio_at(&t, &[]), 0.3);
        // The same tree, closing B instead: the dragged A | B split collapses (its mark goes
        // with it); the root keeps its own mark and ratio, A now in its top half.
        let mut t = ab_over_c();
        t.drag_ratio(&[false], 0.3);
        t.drag_ratio(&[], 0.7);
        t.close(PaneId(2)).unwrap();
        assert!(matches!(t.root, Node::Split { ref a, .. } if matches!(**a, Node::Leaf { .. })));
        assert!(marked_at(&t, &[]));
        t.autobalance(area());
        assert_eq!(ratio_at(&t, &[]), 0.7);
        // With the root not dragged, the new A / C is evened.
        let mut t = ab_over_c();
        t.drag_ratio(&[false], 0.3);
        t.set_ratio(&[], 0.7);
        t.close(PaneId(2)).unwrap();
        assert!(!marked_at(&t, &[]));
        t.autobalance(area());
        assert_eq!(ratio_at(&t, &[]), 0.5);
    }

    /// Balance Splits is the explicit reset: it evens dragged splits too and clears every
    /// mark, so the next autobalance moves them again.
    #[test]
    fn manual_balance_clears_drag_marks() {
        let mut t = three();
        t.drag_ratio(&[], 0.3);
        t.drag_ratio(&[true], 0.8);
        assert!(
            !t.autobalance(area()),
            "both splits dragged: nothing to even"
        );
        assert!(t.balance());
        assert!(near(ratio_at(&t, &[]), 0.5));
        assert!(near(ratio_at(&t, &[true]), 0.5));
        assert!(!marked_at(&t, &[]) && !marked_at(&t, &[true]));
        // A mark on an already even split still counts as a change (the layout is saved).
        t.drag_ratio(&[], 0.5);
        assert!(t.balance());
        assert!(!marked_at(&t, &[]));
        assert!(!t.balance());
    }

    /// The mark is saved with the ratios (layout.json), only while set; files without it
    /// load unmarked.
    #[test]
    fn drag_marks_round_trip_and_are_optional() {
        let mut t = three();
        let json = serde_json::to_string(&t).unwrap();
        assert!(!json.contains("user_sized"), "{json}");
        t.drag_ratio(&[true], 0.7);
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(json.matches("\"user_sized\":true").count(), 1, "{json}");
        let back: Tab = serde_json::from_str(&json).unwrap();
        assert_eq!(back, t);
        assert!(marked_at(&back, &[true]) && !marked_at(&back, &[]));
        // Written before G8: no field at all.
        let old = r#"{"root":{"Split":{"dir":"Right","ratio":0.4,
            "a":{"Leaf":{"pane":1,"session":10}},"b":{"Leaf":{"pane":2,"session":20}}}},
            "focused":2}"#;
        let old: Tab = serde_json::from_str(old).unwrap();
        assert_eq!(ratio_at(&old, &[]), 0.4);
        assert!(!marked_at(&old, &[]));
    }

    /// The left edge (or top) of the divider of the split at `path`.
    fn divider_at(t: &Tab, area: Rect, path: &[bool]) -> f32 {
        let (_, r, dir) = t
            .dividers(area)
            .into_iter()
            .find(|(p, _, _)| p == path)
            .unwrap_or_else(|| panic!("no divider at {path:?}"));
        match dir {
            Dir::Right => r.min.x,
            Dir::Down => r.min.y,
        }
    }

    /// The width of pane `p` in `area`.
    fn width_of(t: &Tab, area: Rect, p: u64) -> f32 {
        t.rects(area)
            .into_iter()
            .find(|(q, _)| *q == PaneId(p))
            .map(|(_, r)| r.width())
            .unwrap()
    }

    /// Review I1: ⌘D nests, so a dragged divider is usually not at the root. A | (B | C) with
    /// B | C dragged: splitting A leaves that divider where it was on screen, and A, A' and B
    /// share the space left of it evenly.
    #[test]
    fn a_nested_dragged_divider_stays_put_when_a_pane_opens() {
        let wide = Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(1200.0, 600.0));
        let mut t = Tab::new(PaneId(1), 10);
        for p in 2..=3 {
            assert!(t.split(Dir::Right, PaneId(p), p * 10, wide, MIN));
            t.autobalance(wide);
        }
        t.drag_ratio(&[true], 0.3);
        let x = divider_at(&t, wide, &[true]);
        t.focused = PaneId(1);
        assert!(t.split(Dir::Right, PaneId(4), 40, wide, MIN));
        assert!(t.autobalance(wide));
        assert!((divider_at(&t, wide, &[true]) - x).abs() < 1e-3);
        assert!(marked_at(&t, &[true]));
        let r = t.rects(wide);
        let left: Vec<f32> = r[..3].iter().map(|(_, r)| r.width()).collect();
        assert!(even(&left), "A, A' and B share the left part: {left:?}");
        // Splitting C (right of the divider) keeps it too.
        t.focused = PaneId(3);
        assert!(t.split(Dir::Right, PaneId(5), 50, wide, MIN));
        t.autobalance(wide);
        assert!((divider_at(&t, wide, &[true]) - x).abs() < 1e-3);
        assert!(
            (width_of(&t, wide, 3) - width_of(&t, wide, 5)).abs() < 1e-3,
            "C and C' share the right part"
        );
        // Nothing moved: a second run changes nothing.
        let before = t.clone();
        assert!(!t.autobalance(wide));
        assert_eq!(t, before);
    }

    /// The close variant: in A | (B | (C | D)) with C | D dragged, closing B collapses B's
    /// split; the dragged divider moves up the tree but stays where it was on screen.
    #[test]
    fn a_nested_dragged_divider_stays_put_when_a_pane_closes() {
        let wide = Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(1200.0, 600.0));
        let mut t = Tab::new(PaneId(1), 10);
        for p in 2..=4 {
            assert!(t.split(Dir::Right, PaneId(p), p * 10, wide, MIN));
            t.autobalance(wide);
        }
        t.drag_ratio(&[true, true], 0.7);
        let x = divider_at(&t, wide, &[true, true]);
        let before = t.clone();
        t.close(PaneId(2)).unwrap();
        assert!(marked_at(&t, &[true]), "C | D is now the root's right half");
        assert!(
            (divider_at(&t, wide, &[true]) - x).abs() > 50.0,
            "the close itself moved it"
        );
        assert!(t.autobalance_from(&before, wide));
        assert!((divider_at(&t, wide, &[true]) - x).abs() < 1e-3);
        assert!(
            (width_of(&t, wide, 1) - width_of(&t, wide, 3)).abs() < 1e-3,
            "A and C share the space left of the divider"
        );
    }

    /// Review I1, scenario 2: a pane next to a dragged divider is not squeezed under the
    /// minimum by a split elsewhere (plain halving would leave it as it was).
    #[test]
    fn autobalance_does_not_squeeze_a_pane_beside_a_dragged_divider() {
        let wide = Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(1800.0, 600.0));
        let min = geom::vec2(180.0, 20.0);
        let mut t = Tab::new(PaneId(1), 10);
        for p in 2..=3 {
            assert!(t.split(Dir::Right, PaneId(p), p * 10, wide, min));
            t.autobalance(wide);
        }
        t.drag_ratio(&[true], 0.82);
        let c = width_of(&t, wide, 3);
        assert!(c >= min.x, "{c}");
        let mut plain = t.clone();
        t.focused = PaneId(1);
        assert!(t.split(Dir::Right, PaneId(4), 40, wide, min));
        t.autobalance(wide);
        plain.focused = PaneId(1);
        assert!(plain.split(Dir::Right, PaneId(4), 40, wide, min));
        assert!((width_of(&t, wide, 3) - c).abs() < 1e-3);
        for (p, r) in t.rects(wide) {
            let halved = plain
                .rects(wide)
                .into_iter()
                .find(|(q, _)| *q == p)
                .unwrap()
                .1;
            assert!(
                r.width() >= min.x.min(halved.width()) - 1e-3,
                "{p:?}: {} vs halving {}",
                r.width(),
                halved.width()
            );
        }
    }

    /// Mixed directions: (A | (B | C)) / D with B | C dragged. Splitting D sideways, or C
    /// downwards (a cross-direction block in the dragged run), leaves the divider in place;
    /// the top and bottom rows still share the height evenly.
    #[test]
    fn a_dragged_divider_stays_put_across_directions() {
        let wide = Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(1200.0, 800.0));
        let top = sp(
            Dir::Right,
            0.5,
            leaf(1),
            sp(Dir::Right, 0.5, leaf(2), leaf(3)),
        );
        let mut t = tab_of(sp(Dir::Down, 0.5, top, leaf(4)), 4);
        t.autobalance(wide);
        t.drag_ratio(&[false, true], 0.25);
        let x = divider_at(&t, wide, &[false, true]);
        assert!(t.split(Dir::Right, PaneId(5), 50, wide, MIN));
        t.autobalance(wide);
        assert!((divider_at(&t, wide, &[false, true]) - x).abs() < 1e-3);
        assert!(near(ratio_at(&t, &[true]), 0.5), "D | E evened");
        t.focused = PaneId(3);
        assert!(t.split(Dir::Down, PaneId(6), 60, wide, MIN));
        t.autobalance(wide);
        assert!((divider_at(&t, wide, &[false, true]) - x).abs() < 1e-3);
        assert!(near(ratio_at(&t, &[]), 0.5), "rows share the height");
        assert!(
            near(ratio_at(&t, &[false, true, true]), 0.5),
            "C / F evened"
        );
        // A dragged Down divider in a Down run nested in a Right block: the same rule.
        t.drag_ratio(&[false, true, true], 0.8);
        let y = divider_at(&t, wide, &[false, true, true]);
        t.focused = PaneId(1);
        assert!(t.split(Dir::Right, PaneId(7), 70, wide, MIN));
        t.autobalance(wide);
        assert!((divider_at(&t, wide, &[false, true, true]) - y).abs() < 1e-3);
        assert!((divider_at(&t, wide, &[false, true]) - x).abs() < 1e-3);
    }

    /// Review R2: a row with two dragged dividers in a zero (or too short) area gives zero
    /// slots instead of panicking.
    #[test]
    fn autobalance_in_a_zero_area_does_not_panic() {
        let row = sp(
            Dir::Right,
            0.3,
            leaf(1),
            sp(
                Dir::Right,
                0.6,
                leaf(2),
                sp(Dir::Right, 0.5, leaf(3), leaf(4)),
            ),
        );
        let mut t = tab_of(row, 4);
        t.drag_ratio(&[], 0.3);
        t.drag_ratio(&[true], 0.6);
        let before = t.clone();
        let zero = Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(0.0, 0.0));
        let narrow = Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(10.0, 0.0));
        for area in [zero, narrow] {
            t.autobalance(area);
            t.autobalance_from(&before, area);
            assert_eq!(t.leaves(), before.leaves());
            assert!(marked_at(&t, &[]) && marked_at(&t, &[true]));
        }
    }
}

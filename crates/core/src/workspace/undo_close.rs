//! Undo Close (R1 pure part, R5 flow): a closed pane or tab whose session the daemon parked
//! can be reopened with ⇧⌘T until its deadline (`Settings::undo_close_secs`). Off
//! (`Features::undo_close`): closing kills as today.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use twenty2nd_proto::SessionId;

use crate::jobs::{JobHandle, JobPoll};
use crate::models::tabs::session_name;
use crate::workspace::commands::{lock_settings, Effects};
use crate::workspace::core::WorkspaceCore;
use crate::workspace::dialogs::already_gone;
use crate::workspace::groups::{GroupId, WorktreeTabs};
use crate::workspace::panes::{Dir, Node, PaneId, Tab};

/// Most closed items kept; the oldest is pushed out (and its session released) past this.
pub const UNDO_CAP: usize = 10;
/// Most sessions parked at once, over all kept items: the daemon's parking cap.
pub const MAX_PARKED: usize = twenty2nd_proto::MAX_PARKED;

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
        /// Its pane id when it closed: it comes back under the same id when that is free
        /// (ids are never handed out twice), so later items placed beside it find it.
        pane: PaneId,
        worktree: PathBuf,
        group: GroupId,
        tab_index: usize,
        place: Place,
        label: String,
        /// Its user label (Rename Pane, G6), which comes back with it.
        pane_label: Option<String>,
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

    pub fn worktree(&self) -> &std::path::Path {
        match self {
            Closed::Pane { worktree, .. } | Closed::Tab { worktree, .. } => worktree,
        }
    }

    /// The pane ids it had, in the order `restore` asks `alloc` for new ones.
    fn old_panes(&self) -> Vec<PaneId> {
        match self {
            Closed::Pane { pane, .. } => vec![*pane],
            Closed::Tab { tab, .. } => tab.leaves().into_iter().map(|(p, _)| p).collect(),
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
        self.pop_entry(now, epoch).map(|(c, _)| c)
    }

    /// [`Self::pop`] with the item's deadline (to push it back unchanged).
    pub fn pop_entry(&mut self, now: Instant, epoch: u64) -> Option<(Closed, Instant)> {
        while let Some(e) = self.items.pop() {
            if e.epoch == epoch && e.deadline > now {
                return Some((e.closed, e.deadline));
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
        let Node::Split {
            dir, ratio, a, b, ..
        } = n
        else {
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
        user_sized: false,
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
        pane_label,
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
                label: pane_label.clone(),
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
        Closed::Pane {
            session,
            pane_label,
            ..
        } => {
            let pane = alloc();
            let mut tab = Tab::new(pane, *session);
            tab.set_pane_label(pane, pane_label.clone());
            (tab, pane)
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

/// Parks asked for one tab (a pane closed, or each pane of a closed tab), with the tab as it
/// was when the first was asked; the panes leave the layout once every park has answered.
struct Parking {
    worktree: PathBuf,
    group: GroupId,
    tab_index: usize,
    tab: Tab,
    epoch: Option<u64>,
    deadline: Instant,
    /// Each session's name when its close was asked (a sessions poll may drop its info
    /// before the park answers).
    labels: Vec<(SessionId, String)>,
    jobs: Vec<(SessionId, JobHandle<anyhow::Result<()>>)>,
    done: Vec<(SessionId, anyhow::Result<()>)>,
}

/// An item being reopened: its sessions are unparked off the UI thread.
struct Unparking {
    closed: Closed,
    deadline: Instant,
    epoch: Option<u64>,
    job: JobHandle<Vec<(SessionId, anyhow::Result<()>)>>,
}

/// What Undo Close keeps between closes.
#[derive(Default)]
pub struct UndoState {
    stack: UndoStack,
    parking: Vec<Parking>,
    unparking: Vec<Unparking>,
    /// The newest item that expired unopened: ⇧⌘T on an empty stack says it is gone.
    expired: Option<String>,
    /// The newest close asked to park: its session and label.
    last_asked: Option<(SessionId, String)>,
    /// ⇧⌘T came while a park was on its way: it aims at the newest close then. Once the parks
    /// have answered, that close is reopened if its park became an item (`want_parked`); else
    /// it is gone (an older close is not reopened in its place).
    want_undo: Option<(SessionId, String)>,
    want_parked: bool,
}

impl UndoState {
    /// Closed items that can be reopened.
    pub fn len(&self) -> usize {
        self.stack.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    /// A park or unpark is on its way.
    pub fn busy(&self) -> bool {
        !self.parking.is_empty() || !self.unparking.is_empty()
    }

    /// Drop everything of worktree `wt` (it is being deleted); returns the sessions to stop.
    pub(crate) fn forget_worktree(&mut self, wt: &std::path::Path) -> Vec<SessionId> {
        let mut ids = self.stack.remove_worktree(wt);
        self.parking.retain(|p| {
            let keep = p.worktree != wt;
            if !keep {
                ids.extend(p.jobs.iter().map(|(id, _)| *id));
                ids.extend(p.done.iter().map(|(id, _)| *id));
            }
            keep
        });
        self.unparking.retain(|u| {
            let keep = u.closed.worktree() != wt;
            if !keep {
                ids.extend(u.closed.sessions());
            }
            keep
        });
        ids
    }

    fn asked(&self, id: SessionId) -> bool {
        self.parking
            .iter()
            .any(|p| p.jobs.iter().any(|(s, _)| *s == id) || p.done.iter().any(|(s, _)| *s == id))
    }
}

impl UndoStack {
    /// Drop every item of worktree `wt`; returns their sessions.
    fn remove_worktree(&mut self, wt: &std::path::Path) -> Vec<SessionId> {
        let mut gone = Vec::new();
        self.items.retain(|e| {
            let keep = e.closed.worktree() != wt;
            if !keep {
                gone.extend(e.closed.sessions());
            }
            keep
        });
        gone
    }

    /// Move the item holding `session` to the top; false when no item holds it.
    fn raise(&mut self, session: SessionId) -> bool {
        let Some(i) = self
            .items
            .iter()
            .position(|e| e.closed.sessions().contains(&session))
        else {
            return false;
        };
        let e = self.items.remove(i);
        self.items.push(e);
        true
    }

    /// The label of the newest item past its deadline.
    fn newest_expired(&self, now: Instant) -> Option<String> {
        self.items
            .iter()
            .rev()
            .find(|e| e.deadline <= now)
            .map(|e| e.closed.label().to_owned())
    }
}

/// The tab holding `session`: its worktree, group, index and a copy.
fn find_tab(
    layout: &crate::workspace::layout::LayoutFile,
    session: SessionId,
) -> Option<(PathBuf, GroupId, usize, Tab)> {
    layout.worktrees.iter().find_map(|(path, wt)| {
        wt.groups().into_iter().find_map(|g| {
            let i = g
                .tabs
                .iter()
                .position(|t| t.leaves().iter().any(|(_, s)| *s == session))?;
            Some((path.clone(), g.id, i, g.tabs[i].clone()))
        })
    })
}

impl WorkspaceCore {
    /// Closing `id` with Undo Close on (`kill` checks `Features::undo_close` first): park it
    /// for `Settings::undo_close_secs` on `kill_jobs` instead of killing it. False when it
    /// must be killed as today: the setting is 0, the epoch is unknown, the session has
    /// exited or is not in the layout, or a kill is already on its way.
    pub(crate) fn try_park(&mut self, id: SessionId) -> bool {
        let secs = lock_settings(&self.settings).undo_close_secs;
        if secs == 0 || self.epoch.is_none() || self.closing.iter().any(|c| c.id == id) {
            return false;
        }
        if self.undo.asked(id) {
            return true;
        }
        if self.infos.get(&id).is_some_and(|i| i.exit.is_some()) {
            return false;
        }
        let Some((worktree, group, tab_index, tab)) = find_tab(&self.layout, id) else {
            return false;
        };
        let ttl = Duration::from_secs(secs.into());
        let backend = Arc::clone(&self.scoped);
        let job = self.kill_jobs.spawn(move || backend.park(id, ttl));
        let leaf = tab.leaves().into_iter().find(|(_, s)| *s == id);
        let label = (id, session_name(self.infos.get(&id), &self.shell));
        self.undo.last_asked = Some(label.clone());
        // Another pane of the same tab being parked (a tab close parks each pane): one item.
        let batch = self.undo.parking.iter_mut().find(|p| {
            p.worktree == worktree
                && p.epoch == self.epoch
                && p.tab.leaves().iter().any(|l| Some(*l) == leaf)
        });
        match batch {
            Some(p) => {
                p.jobs.push((id, job));
                p.labels.push(label);
            }
            None => self.undo.parking.push(Parking {
                worktree,
                group,
                tab_index,
                tab,
                epoch: self.epoch,
                deadline: Instant::now() + ttl,
                labels: vec![label],
                jobs: vec![(id, job)],
                done: Vec::new(),
            }),
        }
        self.sessions_gen += 1;
        self.typing.retain(|t| t.id != id);
        true
    }

    /// Finish parks and unparks (from `poll_closing`, with `Features::undo_close` on).
    pub(crate) fn poll_undo(&mut self) {
        for p in &mut self.undo.parking {
            let Parking { jobs, done, .. } = p;
            jobs.retain_mut(|(id, h)| match h.poll() {
                JobPoll::Pending => true,
                JobPoll::Ready(r) => {
                    done.push((*id, r));
                    false
                }
                JobPoll::Gone => {
                    done.push((*id, Err(anyhow::anyhow!("the park did not finish"))));
                    false
                }
            });
        }
        let (finished, waiting): (Vec<Parking>, Vec<Parking>) =
            std::mem::take(&mut self.undo.parking)
                .into_iter()
                .partition(|p| p.jobs.is_empty());
        self.undo.parking = waiting;
        for p in finished {
            self.finish_park(p);
        }
        if self.undo.parking.is_empty() {
            if let Some((id, label)) = self.undo.want_undo.take() {
                if std::mem::take(&mut self.undo.want_parked) && self.undo.stack.raise(id) {
                    self.undo_close();
                } else {
                    self.set_info(format!("{label} is gone"));
                }
            }
        }
        if self.undo.unparking.is_empty() {
            return;
        }
        // A sessions poll in flight may list a session as it comes back, before it is in
        // the layout again (it would be adopted as a tab of its own): drop such polls.
        self.sessions_gen += 1;
        let mut ready = Vec::new();
        self.undo.unparking.retain_mut(|u| match u.job.poll() {
            JobPoll::Pending => true,
            JobPoll::Ready(r) => {
                ready.push((u.closed.clone(), u.deadline, u.epoch, r));
                false
            }
            JobPoll::Gone => {
                let r = u
                    .closed
                    .sessions()
                    .into_iter()
                    .map(|id| (id, Err(anyhow::anyhow!("the unpark did not finish"))))
                    .collect();
                ready.push((u.closed.clone(), u.deadline, u.epoch, r));
                false
            }
        });
        for (closed, deadline, epoch, results) in ready {
            if epoch == self.epoch {
                self.finish_unpark(closed, deadline, results);
            }
        }
    }

    /// Every park of `p` answered: parked panes leave the layout and become one item (the
    /// whole tab) or one per pane; a refused park falls back to a kill.
    fn finish_park(&mut self, p: Parking) {
        let Some(epoch) = p.epoch.filter(|_| p.epoch == self.epoch) else {
            return;
        };
        let mut parked = Vec::new();
        for (id, r) in p.done {
            match r {
                Ok(()) => parked.push(id),
                Err(_) => self.stop_session(id),
            }
        }
        if parked.is_empty() {
            return;
        }
        if let Some((want, _)) = &self.undo.want_undo {
            self.undo.want_parked |= parked.contains(want);
        }
        let labels = p.labels;
        let shell = self.shell.clone();
        let label = |_: &WorkspaceCore, id: SessionId| {
            labels
                .iter()
                .find(|(s, _)| *s == id)
                .map_or_else(|| shell.clone(), |(_, l)| l.clone())
        };
        let leaves = p.tab.leaves();
        let items: Vec<Closed> = if leaves.iter().all(|(_, s)| parked.contains(s)) {
            let shown = p.tab.focused_session().unwrap_or(leaves[0].1);
            vec![Closed::Tab {
                worktree: p.worktree.clone(),
                group: p.group,
                tab_index: p.tab_index,
                label: label(self, shown),
                tab: p.tab.clone(),
            }]
        } else {
            leaves
                .iter()
                .filter(|(_, s)| parked.contains(s))
                .map(|(pane, s)| Closed::Pane {
                    session: *s,
                    pane: *pane,
                    worktree: p.worktree.clone(),
                    group: p.group,
                    tab_index: p.tab_index,
                    place: place_of(&p.tab, *pane),
                    label: label(self, *s),
                    pane_label: p.tab.pane_label(*pane).map(str::to_owned),
                })
                .collect()
        };
        for id in parked {
            self.forget_pane(id);
            self.attached.remove(&id);
            self.terminals.remove(&id);
            self.infos.remove(&id);
            self.fresh_spawns.remove(&id);
        }
        self.sessions_gen += 1;
        self.infos_at = None;
        let mut last = String::new();
        for c in items {
            last = c.label().to_owned();
            for gone in self.undo.stack.push(c, epoch, p.deadline) {
                self.stop_session(gone);
            }
        }
        self.undo.expired = None;
        self.set_info(format!("Closed {last} — ⇧⌘T to undo"));
    }

    /// Clear the "Closed … — ⇧⌘T to undo" hint if the status line still shows it (any other
    /// message stays).
    fn clear_undo_hint(&mut self) {
        let hint = self.message.as_deref().is_some_and(|m| {
            self.info_message.as_deref() == Some(m)
                && m.starts_with("Closed ")
                && m.ends_with(" — ⇧⌘T to undo")
        });
        if hint {
            self.message = None;
            self.info_message = None;
        }
    }

    /// A neutral notice (Undo Close's, Copy Debug Info's): the status line shows it as
    /// `Notice::Info`.
    pub fn set_info(&mut self, text: String) {
        self.info_message = Some(text.clone());
        self.message = Some(text);
    }

    /// The unpark of `closed` answered: put back what came back and focus it.
    fn finish_unpark(
        &mut self,
        closed: Closed,
        deadline: Instant,
        results: Vec<(SessionId, anyhow::Result<()>)>,
    ) {
        let label = closed.label().to_owned();
        let mut back = Vec::new();
        let mut lost = Vec::new();
        let mut refused = None;
        for (id, r) in results {
            match r {
                Ok(()) => back.push(id),
                Err(e) => {
                    if !already_gone(&e, id) {
                        refused.get_or_insert(e);
                    }
                    lost.push(id);
                }
            }
        }
        if back.is_empty() {
            match (refused, self.epoch) {
                // Still parked (the daemon did not answer): it can be tried again.
                (Some(e), Some(epoch)) => {
                    for gone in self.undo.stack.push(closed, epoch, deadline) {
                        self.stop_session(gone);
                    }
                    self.message = Some(format!("could not reopen {label}: {e:#}"));
                }
                _ => self.set_info(format!("{label} is gone")),
            }
            return;
        }
        let worktree = closed.worktree().to_owned();
        // Its worktree is gone (a delete in 22nd also drops its items: `undo_forget_worktree`):
        // the snapshot does not know it and its directory is gone. A worktree only the layout
        // knows (its entry went with its last tab) comes back while its directory is there.
        if self.snapshot.loaded && self.snapshot.find(&worktree).is_none() && !worktree.is_dir() {
            for id in back {
                self.stop_session(id);
            }
            self.set_info(format!("{label} is gone"));
            return;
        }
        let mut wt = self.layout.worktrees.remove(&worktree).unwrap_or_default();
        // The tabs as they were, so autobalance can keep dragged dividers where they were
        // before the restore moved them (G8, review R1).
        let wt_before = self.autobalance_on().then(|| wt.clone());
        // The old pane ids where free, else fresh ones (one per `alloc` call, leaf order).
        let mut used: std::collections::BTreeSet<PaneId> = self
            .layout
            .worktrees
            .values()
            .chain(std::iter::once(&wt))
            .flat_map(|w| w.tabs().flat_map(|t| t.leaves()).map(|(p, _)| p))
            .collect();
        let mut old = closed.old_panes().into_iter();
        let layout = &mut self.layout;
        let mut alloc = || match old.next() {
            Some(p) if used.insert(p) => p,
            _ => layout.alloc_pane(),
        };
        let pane = match restore(&mut wt, &closed, &mut alloc) {
            Some(p) => p,
            // Unreachable: a `WorktreeTabs` always has a group (`restore` is `None` only
            // without one). Kept safe anyway: each session gets a tab of its own.
            None => {
                let mut first = None;
                for &id in &back {
                    let p = self.layout.alloc_pane();
                    wt.open_tab(Tab::new(p, id));
                    first.get_or_insert(p);
                }
                first.expect("back is not empty")
            }
        };
        // A pane back beside its siblings opens in that tab: Autobalance Splits (G8) evens it,
        // as for a split, each dragged divider kept where it was before the restore (putting
        // the pane back wraps its sibling subtree, which moves dividers inside it). A whole
        // tab comes back with its own ratios.
        if let (Closed::Pane { .. }, Some(wt_before)) = (&closed, &wt_before) {
            if let Some((gid, ti)) = wt.locate_pane(pane) {
                let area = self.tab_area(&worktree, gid);
                if let Some(tab) = wt.group_mut(gid).and_then(|g| g.tabs.get_mut(ti)) {
                    // The same tab before: the one holding a pane it shares (none when the
                    // pane came back into a tab of its own).
                    let old = tab
                        .leaves()
                        .into_iter()
                        .filter(|(p, _)| *p != pane)
                        .find_map(|(p, _)| {
                            let (g, i) = wt_before.locate_pane(p)?;
                            wt_before.group(g)?.tabs.get(i).cloned()
                        });
                    match old {
                        Some(old) => tab.autobalance_from(&old, area),
                        None => tab.autobalance(area),
                    };
                }
            }
        }
        self.layout.worktrees.insert(worktree.clone(), wt);
        // Sessions that did not come back leave the restored tab.
        for id in lost {
            self.forget_pane(id);
        }
        self.focus_tab(&worktree, pane);
        for &id in &back {
            self.attach(id);
        }
        // Back in a tab: each takes that tab's mute now (E2).
        self.mute_takes_tab(&back);
        self.sessions_gen += 1;
        self.infos_at = None;
        self.reveal_selected = true;
        self.mark_changed();
        if self
            .message
            .as_deref()
            .is_some_and(|m| m.starts_with("Closed "))
        {
            self.message = None;
        }
    }

    /// ⇧⌘T: reopen the newest closed pane or tab still parked.
    pub fn undo_close(&mut self) -> Effects {
        let fx = Effects::default();
        if !self.features.undo_close || self.refuse_while_pending() {
            return fx;
        }
        let now = Instant::now();
        self.expire_undo(now);
        // A close still parking is newer than every stacked item: reopen it (not an older
        // item) once its park has answered (`poll_undo`).
        if !self.undo.parking.is_empty() {
            if self.undo.want_undo != self.undo.last_asked {
                self.undo.want_undo = self.undo.last_asked.clone();
                self.undo.want_parked = false;
            }
            return fx;
        }
        let popped = self.epoch.and_then(|e| self.undo.stack.pop_entry(now, e));
        let Some((closed, deadline)) = popped else {
            let text = match self.undo.expired.take() {
                Some(label) => format!("{label} is gone"),
                None => "Nothing to undo".to_owned(),
            };
            self.set_info(text);
            return fx;
        };
        let ids = closed.sessions();
        let backend = Arc::clone(&self.scoped);
        let job = self
            .kill_jobs
            .spawn(move || ids.into_iter().map(|id| (id, backend.unpark(id))).collect());
        self.undo.unparking.push(Unparking {
            closed,
            deadline,
            epoch: self.epoch,
            job,
        });
        self.sessions_gen += 1;
        fx
    }

    /// Worktree `wt` is being deleted (with `Features::undo_close` on): its closed items and
    /// parks or unparks on their way are dropped and their sessions killed. The delete flow
    /// stops them with the worktree's other sessions instead (`UndoState::forget_worktree`).
    pub fn undo_forget_worktree(&mut self, wt: &std::path::Path) {
        if !self.features.undo_close {
            return;
        }
        // The hint names the newest item: it goes with it.
        if self
            .undo
            .stack
            .items
            .last()
            .is_some_and(|e| e.closed.worktree() == wt)
        {
            self.clear_undo_hint();
        }
        for id in self.undo.forget_worktree(wt) {
            self.stop_session(id);
        }
    }

    /// How long a close can be undone, in seconds: 0 when Undo Close is off (the close
    /// band then says the agents stop).
    pub fn undo_window_secs(&self) -> u32 {
        if !self.features.undo_close {
            return 0;
        }
        lock_settings(&self.settings).undo_close_secs
    }

    /// A new daemon epoch (called from `on_new_epoch` with `Features::undo_close` on): the
    /// old lineage's parked sessions cannot be reopened, so the stack is cleared here.
    pub(crate) fn undo_on_new_epoch(&mut self) {
        self.undo = UndoState::default();
        self.clear_undo_hint();
    }

    /// Forget closed items past their deadline (called from `tick`); returns when to look
    /// again. Their sessions are the daemon's to reap (it holds the same deadline).
    pub(crate) fn expire_undo(&mut self, now: Instant) -> Option<Duration> {
        if !self.features.undo_close {
            return None;
        }
        if let Some(label) = self.undo.stack.newest_expired(now) {
            self.undo.expired = Some(label);
        }
        // The "⇧⌘T to undo" hint names the newest item: it goes with it (an empty stack has
        // lost it some other way).
        if self
            .undo
            .stack
            .items
            .last()
            .is_none_or(|e| e.deadline <= now)
        {
            self.clear_undo_hint();
        }
        let (_, next) = self.undo.stack.expire(now);
        next.map(|at| at.saturating_duration_since(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::groups::{Group, GroupNode};

    fn leaf(p: u64) -> Node {
        Node::leaf(PaneId(p), p * 10)
    }

    fn split(dir: Dir, a: Node, b: Node) -> Node {
        Node::Split {
            dir,
            ratio: 0.5,
            user_sized: false,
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
            label: None,
        }
    }

    fn pane_closed(group: u64, tab_index: usize, place: Place) -> Closed {
        Closed::Pane {
            session: 99,
            pane: PaneId(9),
            worktree: PathBuf::from("/w"),
            group: GroupId(group),
            tab_index,
            place,
            label: "zsh".into(),
            pane_label: None,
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
        Node::leaf(PaneId(p), 99)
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
        Node::leaf(PaneId(p), s)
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
                pane: PaneId(s),
                worktree,
                group,
                tab_index,
                place,
                label,
                pane_label: None,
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

//! Focus history and prompt jumps (R3 pure part, R7 flow): ⌥⌘[ / ⌥⌘] walk the panes focused
//! before, ⌘↑ / ⌘↓ scroll the focused terminal to the previous / next shell prompt. Off
//! (`Features::focus_history`, `Features::prompt_jumps`): the commands do nothing.
//!
//! Call-order contract for R7 (the wiring), all of it behind `Features::focus_history`:
//! - `track_focus`, every tick: `visit(actual spot)`; idempotent on the current spot.
//! - `navigate(dir)`: (1) build `alive`; (2) call `back` / `forward`; (3) on `Some(s)` focus `s`
//!   synchronously, including any worktree switch, then `visit(actual focus)` at once, with no
//!   `track_focus` in between; (4) on `None` do nothing.
//! - `prune`: call on pane / worktree close or on a slow tick; correctness does not need it.
//! - Hazard: if focus lands somewhere other than `s`, visiting the actual spot records it and
//!   truncates the forward history. This is accepted behaviour.
//!
//! The entry points on `WorkspaceCore` act only with their flag on.

use std::path::PathBuf;

use crate::workspace::core::WorkspaceCore;
use crate::workspace::panes::PaneId;

/// How many spots the history keeps; the oldest fall off.
pub const HISTORY_CAP: usize = 50;

/// One place focus has been: a pane in a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusSpot {
    pub worktree: PathBuf,
    pub pane: PaneId,
}

/// A bounded back/forward ring of focused spots, browser style.
#[derive(Debug, Default)]
pub struct FocusHistory {
    spots: Vec<FocusSpot>,
    /// Index of the current spot in `spots` (meaningless when empty).
    cursor: usize,
}

impl FocusHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.spots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.spots.is_empty()
    }

    pub fn current(&self) -> Option<&FocusSpot> {
        self.spots.get(self.cursor)
    }

    /// Record that focus is now on `s`. Repeats collapse (visiting the current spot is a
    /// no-op, which is what keeps the forward history after `back`); a visit of a different
    /// spot drops the forward part.
    pub fn visit(&mut self, s: FocusSpot) {
        if self.current() == Some(&s) {
            return;
        }
        if !self.spots.is_empty() {
            self.spots.truncate(self.cursor + 1);
        }
        self.spots.push(s);
        if self.spots.len() > HISTORY_CAP {
            self.spots.remove(0);
        }
        self.cursor = self.spots.len() - 1;
    }

    /// Step to the nearest older live spot; `None` (cursor unchanged) when there is none.
    pub fn back(&mut self, alive: &dyn Fn(&FocusSpot) -> bool) -> Option<FocusSpot> {
        let i = (0..self.cursor.min(self.spots.len()))
            .rev()
            .find(|&i| alive(&self.spots[i]))?;
        self.land(i)
    }

    /// Step to the nearest newer live spot; `None` (cursor unchanged) when there is none.
    pub fn forward(&mut self, alive: &dyn Fn(&FocusSpot) -> bool) -> Option<FocusSpot> {
        let i = (self.cursor + 1..self.spots.len()).find(|&i| alive(&self.spots[i]))?;
        self.land(i)
    }

    fn land(&mut self, i: usize) -> Option<FocusSpot> {
        self.cursor = i;
        Some(self.spots[i].clone())
    }

    /// Drop dead spots (the current one stays), then re-collapse neighbours that became equal.
    pub fn prune(&mut self, alive: &dyn Fn(&FocusSpot) -> bool) {
        if self.spots.is_empty() {
            return;
        }
        let cur = self.cursor.min(self.spots.len() - 1);
        let mut kept: Vec<FocusSpot> = Vec::with_capacity(self.spots.len());
        let mut new_cursor = 0;
        for (i, s) in std::mem::take(&mut self.spots).into_iter().enumerate() {
            if i != cur && !alive(&s) {
                continue;
            }
            if kept.last() == Some(&s) {
                if i == cur {
                    new_cursor = kept.len() - 1;
                }
                continue;
            }
            if i == cur {
                new_cursor = kept.len();
            }
            kept.push(s);
        }
        self.spots = kept;
        self.cursor = new_cursor;
    }
}

/// Ticks between prunes of dead spots (correctness does not need it; it only bounds memory
/// held by spots of long-closed panes, and the cap does that too).
const PRUNE_EVERY: u32 = 64;

/// What the focus history keeps between ticks.
#[derive(Debug, Default)]
pub struct FocusTrack {
    pub history: FocusHistory,
    ticks: u32,
}

impl WorkspaceCore {
    /// The spot that has focus now: the selected worktree's focused group's active tab's
    /// focused pane.
    fn focus_spot(&self) -> Option<FocusSpot> {
        let sel = self.layout.selected.as_ref()?;
        let pane = self.layout.worktrees.get(sel)?.active_tab()?.focused;
        Some(FocusSpot {
            worktree: sel.clone(),
            pane,
        })
    }

    /// Whether `s` can still be focused: its worktree has the pane in some tab.
    pub(crate) fn spot_alive(&self, s: &FocusSpot) -> bool {
        self.layout
            .worktrees
            .get(&s.worktree)
            .is_some_and(|w| w.locate_pane(s.pane).is_some())
    }

    /// Record the focused spot (called from `tick`), and now and then drop dead spots.
    pub(crate) fn track_focus(&mut self) {
        if !self.features.focus_history {
            return;
        }
        if let Some(spot) = self.focus_spot() {
            self.focus_track.history.visit(spot);
        }
        self.focus_track.ticks += 1;
        if self.focus_track.ticks >= PRUNE_EVERY {
            self.focus_track.ticks = 0;
            self.prune_focus_history();
        }
    }

    /// Drop spots whose pane or worktree is gone (the current spot stays).
    pub fn prune_focus_history(&mut self) {
        let mut history = std::mem::take(&mut self.focus_track.history);
        history.prune(&|s| self.spot_alive(s));
        self.focus_track.history = history;
    }

    /// Walk the focus history: `-1` back, `1` forward. Focuses the spot at once (switching
    /// worktree and tab when needed) and visits where focus actually landed, so the next
    /// `track_focus` does not truncate the forward history.
    pub fn navigate(&mut self, dir: i8) {
        if !self.features.focus_history || dir == 0 {
            return;
        }
        let mut history = std::mem::take(&mut self.focus_track.history);
        let alive = |s: &FocusSpot| self.spot_alive(s);
        let target = if dir < 0 {
            history.back(&alive)
        } else {
            history.forward(&alive)
        };
        self.focus_track.history = history;
        if let Some(spot) = target {
            self.land_on(&spot);
        }
    }

    /// Focus `spot` at once (switching worktree and tab when needed) and visit where focus
    /// actually landed, so the next `track_focus` does not truncate the forward history.
    pub(crate) fn land_on(&mut self, spot: &FocusSpot) {
        // Not `focus_session`: pane id, keeps CHANGES open, handles placeholders and a gone pane.
        self.select(&spot.worktree);
        if let Some(wt) = self.layout.worktrees.get_mut(&spot.worktree) {
            if let Some((group, tab)) = wt.locate_pane(spot.pane) {
                if let Some(g) = wt.group_mut(group) {
                    g.active = tab;
                }
                self.focus_pane(group, spot.pane);
            }
        }
        self.mark_changed();
        if let Some(actual) = self.focus_spot() {
            self.focus_track.history.visit(actual);
        }
    }

    /// Scroll the focused terminal to the previous (`-1`) or next (`1`) prompt. Send-only:
    /// the new screen arrives as usual. Nothing while CHANGES covers the terminals
    /// or while the epoch is pending (session ids are stale).
    pub fn prompt_jump(&mut self, dir: i8) {
        if !self.features.prompt_jumps || dir == 0 || self.epoch_pending {
            return;
        }
        if let Some(id) = self.focused_session_now() {
            self.scoped.jump_prompt(id, dir.signum());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(n: u64) -> FocusSpot {
        FocusSpot {
            worktree: PathBuf::from("/wt"),
            pane: PaneId(n),
        }
    }

    fn all(_: &FocusSpot) -> bool {
        true
    }

    fn hist(ns: &[u64]) -> FocusHistory {
        let mut h = FocusHistory::new();
        for &n in ns {
            h.visit(spot(n));
        }
        h
    }

    #[test]
    fn back_and_forward_walk() {
        let mut h = hist(&[1, 2, 3]);
        assert_eq!(h.back(&all), Some(spot(2)));
        assert_eq!(h.back(&all), Some(spot(1)));
        assert_eq!(h.back(&all), None);
        assert_eq!(h.forward(&all), Some(spot(2)));
        assert_eq!(h.forward(&all), Some(spot(3)));
        assert_eq!(h.forward(&all), None);
        assert_eq!(h.current(), Some(&spot(3)));
    }

    #[test]
    fn visit_after_back_truncates_forward() {
        let mut h = hist(&[1, 2, 3]);
        h.back(&all);
        h.visit(spot(9)); // landing on 2 latched, 9 is a new spot
        assert_eq!(h.forward(&all), None);
        assert_eq!(h.back(&all), Some(spot(2)));
        assert_eq!(h.len(), 3);
    }

    #[test]
    fn repeats_collapse() {
        let h = hist(&[1, 1, 2, 2, 2]);
        assert_eq!(h.len(), 2);
    }

    #[test]
    fn dead_spots_skipped_and_pruned() {
        let mut h = hist(&[1, 2, 3, 4]);
        let alive = |s: &FocusSpot| s.pane != PaneId(2) && s.pane != PaneId(3);
        assert_eq!(h.back(&alive), Some(spot(1)));
        assert_eq!(h.forward(&alive), Some(spot(4)));
        h.prune(&alive);
        assert_eq!(h.len(), 2);
        assert_eq!(h.current(), Some(&spot(4)));
        assert_eq!(h.back(&all), Some(spot(1)));
        // The current spot survives a prune even if dead; neighbours that become equal merge.
        let mut h = hist(&[1, 2, 1]);
        h.prune(&|s: &FocusSpot| s.pane != PaneId(2));
        assert_eq!(h.len(), 1);
        assert_eq!(h.current(), Some(&spot(1)));
    }

    #[test]
    fn cap_drops_oldest() {
        let mut h = FocusHistory::new();
        for n in 0..(HISTORY_CAP as u64 + 10) {
            h.visit(spot(n));
        }
        assert_eq!(h.len(), HISTORY_CAP);
        assert_eq!(h.current(), Some(&spot(HISTORY_CAP as u64 + 9)));
        let mut last = None;
        while let Some(s) = h.back(&all) {
            last = Some(s);
        }
        assert_eq!(last, Some(spot(10)));
    }

    #[test]
    fn navigation_does_not_record() {
        let mut h = hist(&[1, 2, 3]);
        assert_eq!(h.back(&all), Some(spot(2)));
        h.visit(spot(2)); // the focus change back caused
        h.visit(spot(2));
        assert_eq!(h.len(), 3);
        assert_eq!(h.forward(&all), Some(spot(3)));
    }

    #[test]
    fn prune_with_cursor_in_the_middle() {
        let mut h = hist(&[1, 2, 3, 4, 5]);
        h.back(&all);
        h.back(&all); // cursor on 3
        h.prune(&|s: &FocusSpot| s.pane == PaneId(1) || s.pane == PaneId(3) || s.pane == PaneId(5));
        assert_eq!(h.len(), 3);
        assert_eq!(h.current(), Some(&spot(3)));
        assert_eq!(h.back(&all), Some(spot(1)));
        assert_eq!(h.forward(&all), Some(spot(3)));
        assert_eq!(h.forward(&all), Some(spot(5)));
    }

    #[test]
    fn visit_after_prune() {
        let mut h = hist(&[1, 2, 3]);
        h.back(&all);
        h.prune(&|s: &FocusSpot| s.pane != PaneId(1));
        h.visit(spot(7));
        // [2, 3] with the cursor on 2; the visit truncates 3: [2, 7].
        assert_eq!(h.len(), 2);
        assert_eq!(h.forward(&all), None);
        assert_eq!(h.back(&all), Some(spot(2)));
    }

    #[test]
    fn back_when_current_is_dead() {
        let mut h = hist(&[1, 2, 3]);
        let alive = |s: &FocusSpot| s.pane != PaneId(3);
        assert_eq!(h.back(&alive), Some(spot(2)));
        assert_eq!(h.forward(&alive), None);
        assert_eq!(h.current(), Some(&spot(2)));
    }

    #[test]
    fn cap_with_truncation() {
        let mut h = FocusHistory::new();
        for n in 0..HISTORY_CAP as u64 {
            h.visit(spot(n));
        }
        h.back(&all);
        h.back(&all);
        h.visit(spot(100)); // truncates 2 forward spots, appends: still 49 + 1
        assert_eq!(h.len(), HISTORY_CAP - 1);
        for n in 200..205 {
            h.visit(spot(n));
        }
        assert_eq!(h.len(), HISTORY_CAP);
        assert_eq!(h.current(), Some(&spot(204)));
        let mut last = None;
        while let Some(s) = h.back(&all) {
            last = Some(s);
        }
        assert_eq!(last, Some(spot(4)));
    }
}

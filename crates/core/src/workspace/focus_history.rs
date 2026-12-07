//! Focus history and prompt jumps (R3 pure part, R7 flow): ⌥⌘[ / ⌥⌘] walk the panes focused
//! before, ⌘↑ / ⌘↓ scroll the focused terminal to the previous / next shell prompt. Off
//! (`Features::focus_history`, `Features::prompt_jumps`): the commands do nothing.
//!
//! Scaffold (A0): the entry points, no-ops; R3 / R7 fill them (acting only with the flags on).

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
    /// Set by `back` / `forward`: the focus change they cause must not be recorded.
    navigating: bool,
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

    /// Record that focus is now on `s`. Repeats collapse; a visit after `back` drops the
    /// forward part. The spot a `back` / `forward` just landed on is not re-recorded.
    pub fn visit(&mut self, s: FocusSpot) {
        if self.navigating {
            if self.current() == Some(&s) {
                return;
            }
            self.navigating = false;
        }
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
        self.navigating = true;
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

/// What the focus history keeps between ticks (R3 / R7 fill it).
#[derive(Debug, Default)]
pub struct FocusTrack {}

impl WorkspaceCore {
    /// Record the focused spot (called from `tick`).
    pub(crate) fn track_focus(&mut self) {}

    /// Walk the focus history: `-1` back, `1` forward.
    pub fn navigate(&mut self, _dir: i8) {}

    /// Scroll the focused terminal to the previous (`-1`) or next (`1`) prompt.
    pub fn prompt_jump(&mut self, _dir: i8) {}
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
        h.back(&all);
        h.visit(spot(2)); // the focus change back caused
        h.visit(spot(2));
        assert_eq!(h.len(), 3);
        assert_eq!(h.forward(&all), Some(spot(3)));
        // Latch clears on a different spot; going back to a spot then records normally.
        h.visit(spot(5));
        h.visit(spot(3));
        assert_eq!(h.len(), 5);
    }
}

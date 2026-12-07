//! Program status (S8): each live session's program report (OSC 7501 / 9;4, read through
//! `Backend::report`) becomes its pane status and attention, and its OSC 7 directory is kept in
//! `LayoutFile::pane_cwd`. Off (`Features::program_status`): the detector's status as today.
//!
//! Mapping from the folded [`ProgramView`] (the daemon's fold already surfaces a descendant
//! blocked / error record over a calmer root):
//! - Blocked → `Waiting` (with `kind` / `msg` in [`Attention`]);
//! - Error → `Error`;
//! - Working → `Running` (with `progress`);
//! - Done → `Done`, latched until the pane is focused, then `Idle` until the program reports
//!   another state (as the detector's latch). A Done that is the first view seen for a session
//!   (attach, app start, a reconnect or a new daemon epoch) counts as already seen, so the badge
//!   does not fill up with old Dones after every restart. The trade-off: a program that finished
//!   while the app was closed is not announced;
//! - Idle → `Idle`.
//!
//! A session without a view keeps the detector's status.
//!
//! Reports are sampled once per tick: a Done → Working → Done cycle that happens between two
//! ticks is seen as one Done (already seen, if it was), so that run is missed.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use twenty2nd_proto::{BlockKind, ProgramState, ProgramView, SessionId};

use crate::workspace::core::WorkspaceCore;
use crate::workspace::pane_status::PaneStatus;

/// What program tracking keeps between ticks.
#[derive(Debug, Default)]
pub struct ProgramTrack {
    /// The latest folded program view per live session that has one.
    views: HashMap<SessionId, ProgramView>,
    /// Sessions whose reported Done was seen (focused): shown `Idle` until the state changes.
    done_seen: HashSet<SessionId>,
    /// Each session's status and when it entered it (the run clock of `update_pane_statuses`).
    since: HashMap<SessionId, (PaneStatus, f64)>,
    /// The daemon epoch the ids above belong to.
    epoch: Option<u64>,
}

/// What a pane asks of the user, for the Activity list and notifications.
#[derive(Debug, Clone, PartialEq)]
pub struct Attention {
    pub status: PaneStatus,
    /// Why it is blocked (only while `Waiting` from a report).
    pub kind: Option<BlockKind>,
    pub msg: Option<String>,
    pub title: Option<String>,
    pub progress: Option<u8>,
    /// When the pane entered `status` (the run clock, [`WorkspaceCore::clock`]), seconds.
    pub since: Option<f64>,
}

/// The pane status a program view stands for (`seen`: its Done was already focused).
fn status_of_view(view: &ProgramView, seen: bool) -> PaneStatus {
    match view.state {
        ProgramState::Blocked => PaneStatus::Waiting,
        ProgramState::Error => PaneStatus::Error,
        ProgramState::Working => PaneStatus::Running,
        ProgramState::Done if seen => PaneStatus::Idle,
        ProgramState::Done => PaneStatus::Done,
        ProgramState::Idle => PaneStatus::Idle,
    }
}

impl WorkspaceCore {
    /// Read the live sessions' program reports (called from `tick`): keep each program view,
    /// save each pane's OSC 7 directory in `layout.pane_cwd` and drop the entries of panes
    /// that are gone (`mark_changed` only when the map changed). Only with
    /// `Features::program_status`.
    pub(crate) fn poll_program(&mut self, _now: Instant) {
        if !self.features.program_status {
            return;
        }
        let pane_of: HashMap<SessionId, u64> = self
            .layout
            .worktrees
            .values()
            .flat_map(|wt| wt.tabs())
            .flat_map(|t| t.leaves())
            .map(|(p, s)| (s, p.0))
            .collect();
        if self.program.epoch != self.epoch {
            // Other ids from now on: nothing carries over.
            self.program = ProgramTrack {
                epoch: self.epoch,
                ..ProgramTrack::default()
            };
        }
        let mut changed = false;
        let had_view = std::mem::take(&mut self.program.views);
        for &id in self.infos.keys() {
            let Some(report) = self.scoped.report(id) else {
                continue;
            };
            if let Some(view) = report.program {
                // A Done first seen now finished before we looked: count it as seen.
                if view.state == ProgramState::Done && !had_view.contains_key(&id) {
                    self.program.done_seen.insert(id);
                }
                self.program.views.insert(id, view);
            }
            let (Some(cwd), Some(&pane)) = (report.cwd, pane_of.get(&id)) else {
                continue;
            };
            if cwd.is_empty() {
                continue;
            }
            let cwd = PathBuf::from(cwd);
            if self.layout.pane_cwd.get(&pane) != Some(&cwd) {
                self.layout.pane_cwd.insert(pane, cwd);
                changed = true;
            }
        }
        if !self.layout.pane_cwd.is_empty() {
            let live: BTreeSet<u64> = pane_of.values().copied().collect();
            let before = self.layout.pane_cwd.len();
            self.layout.pane_cwd.retain(|pane, _| live.contains(pane));
            changed |= self.layout.pane_cwd.len() != before;
        }
        if changed {
            self.mark_changed();
        }
    }

    /// `update_pane_statuses`' program step (only with `Features::program_status`): a session
    /// with a program view takes its status from it; every status's start is stamped on the
    /// run clock `now` for [`Attention::since`].
    pub(crate) fn apply_program_statuses(
        &mut self,
        next: &mut HashMap<SessionId, PaneStatus>,
        focused: Option<SessionId>,
        now: f64,
    ) {
        if !self.features.program_status {
            return;
        }
        let track = &mut self.program;
        track.done_seen.retain(|id| {
            track
                .views
                .get(id)
                .is_some_and(|v| v.state == ProgramState::Done)
        });
        for (id, status) in next.iter_mut() {
            let Some(view) = track.views.get(id) else {
                continue;
            };
            if view.state == ProgramState::Done && focused == Some(*id) {
                track.done_seen.insert(*id);
            }
            *status = status_of_view(view, track.done_seen.contains(id));
        }
        track.since.retain(|id, _| next.contains_key(id));
        for (id, status) in next.iter() {
            match track.since.get(id) {
                Some((s, _)) if s == status => {}
                _ => {
                    track.since.insert(*id, (*status, now));
                }
            }
        }
    }

    /// What session `id`'s pane asks of the user: its status (`None` without an agent or a
    /// report), the blocked reason, message, title and progress from its program report (with
    /// `Features::program_status`), and when it entered that status.
    pub fn attention(&self, id: SessionId) -> Option<Attention> {
        let status = self.pane_statuses.get(&id).copied()?;
        if status == PaneStatus::None {
            return None;
        }
        let view = self
            .program
            .views
            .get(&id)
            .filter(|_| self.features.program_status);
        let since = match self.program.since.get(&id) {
            Some((s, t)) if *s == status => Some(*t),
            _ => self.run_since.get(&id).copied(),
        };
        Some(Attention {
            status,
            kind: view
                .filter(|v| v.state == ProgramState::Blocked)
                .and_then(|v| v.kind),
            msg: view.and_then(|v| v.msg.clone()),
            title: view.and_then(|v| v.title.clone()),
            progress: view
                .filter(|v| matches!(v.state, ProgramState::Working | ProgramState::Blocked))
                .and_then(|v| v.progress),
            since,
        })
    }

    /// Panes per program phase for the Dock badge and Activity, in the order of the notify
    /// matrix rows: `[blocked, error, done-unseen, working]`. Not `status_counts`: that one is
    /// the status line's `StatusCounts`, unchanged for egui.
    pub fn phase_counts(&self) -> [u32; 4] {
        let mut c = [0; 4];
        for s in self.pane_statuses.values() {
            match s {
                PaneStatus::Waiting => c[0] += 1,
                PaneStatus::Error => c[1] += 1,
                PaneStatus::Done => c[2] += 1,
                PaneStatus::Running => c[3] += 1,
                PaneStatus::Idle | PaneStatus::None => {}
            }
        }
        c
    }
}

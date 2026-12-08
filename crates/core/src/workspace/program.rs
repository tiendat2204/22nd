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
//!
//! Terminal notices (N3, `Features::osc_notices`): the notices the backend received (OSC 9 /
//! 777, `Backend::take_notices`) are taken every tick and handed to the notify glue, titled
//! with the pane's name and its worktree's. Taken and dropped while the flag is off, so none
//! is replayed when it comes on; notices of sessions this view does not know are dropped.
//!
//! Mute Tab and Mark as Unread (E2, gpui palette commands, `Features::program_status`):
//! - a muted tab's sessions announce nothing (phase, notice, detector, bell: the notify policy
//!   drops them), play no sound and leave the Dock badge (`phase_counts`); their status still
//!   shows on the tab, the panes and in Activity. Mute is per tab: kept as the tab's sessions,
//!   and a tab is muted while any of its panes is, so a pane split into it is muted too
//!   (`sync_muted`, every notify tick); a pane moved into another tab (today: reopened by
//!   Undo Close) takes that tab's state and carries none of its own (`mute_takes_tab`), and a
//!   shell that was starting keeps its tab's mute (spawn). In memory only, forgotten on a new daemon epoch (the
//!   ids name other sessions then; a rebuilt layout comes back unmuted);
//! - Mark as Unread latches the focused tab's latest seen Done again (by when it was seen;
//!   the focused pane on a tie). It stays Done while that pane is still watched; the first
//!   update it is not watched (another pane, tab or worktree, or the window losing the focus)
//!   ends the hold, and the next watch sees it as usual. An Error is never seen (it shows
//!   until the program reports another state), so it has nothing to mark.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use twenty2nd_proto::{AgentKind, BlockKind, ProgramState, ProgramView, SessionId, TermNotice};

use crate::notify::NoticeFact;
use crate::workspace::core::WorkspaceCore;
use crate::workspace::pane_status::PaneStatus;
use crate::workspace::panes::Tab;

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
    /// The sessions of muted tabs (Mute Tab): every session of a tab with a muted pane.
    pub muted: HashSet<SessionId>,
    /// Dones marked unread while watched: not seen until an update finds them unwatched.
    unread_hold: HashSet<SessionId>,
    /// The Activity eye's dot (G11): the blocked / error / done status each session was last
    /// seen in (focused, or listed by the Activity mode). Dropped once the status changes.
    attention_seen: HashMap<SessionId, PaneStatus>,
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

/// The agent a program report names (`app`), if it is one we know.
fn agent_of_app(app: Option<&str>) -> Option<AgentKind> {
    match app {
        Some(a) if a.eq_ignore_ascii_case("claude") => Some(AgentKind::Claude),
        Some(a) if a.eq_ignore_ascii_case("codex") => Some(AgentKind::Codex),
        _ => None,
    }
}

/// A notice's text: OSC 777's title and body as "title: body", else whichever is there.
fn notice_text(n: TermNotice) -> String {
    match n.title.filter(|t| !t.trim().is_empty()) {
        Some(t) if n.body.is_empty() => t,
        Some(t) => format!("{t}: {}", n.body),
        None => n.body,
    }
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
    /// `Features::program_status`. First the terminal notices (`poll_notices`; `window_focused`:
    /// the main window has the focus, so its watched pane is not told).
    pub(crate) fn poll_program(&mut self, now: Instant, window_focused: bool) {
        self.poll_notices(now, window_focused);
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
            // Other ids from now on: nothing carries over. (Mute is cleared by
            // `on_new_epoch` itself, so a tab muted before the first report stays muted.)
            self.program = ProgramTrack {
                epoch: self.epoch,
                muted: std::mem::take(&mut self.program.muted),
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
        // After the directories: a conversation is kept with its pane's directory (F1).
        changed |= self.record_resume(&pane_of);
        if changed {
            self.mark_changed();
        }
    }

    /// Take the backend's terminal notices and, with `Features::osc_notices`, hand them to
    /// the notify glue (which applies `osc_notify`, the switches and the rate limits).
    fn poll_notices(&mut self, now: Instant, window_focused: bool) {
        let taken = self.scoped.take_notices();
        if taken.is_empty() || !self.features.osc_notices {
            return;
        }
        let facts: Vec<NoticeFact> = taken
            .into_iter()
            .filter_map(|(id, n)| {
                let info = self.infos.get(&id)?;
                let text = notice_text(n);
                if text.trim().is_empty() {
                    return None;
                }
                let kind = info.status.agent.or_else(|| {
                    let report = self.scoped.report(id)?;
                    agent_of_app(report.program?.app.as_deref())
                });
                Some(NoticeFact {
                    id,
                    worktree: info.tag.clone(),
                    label: format!("{} · {}", self.name_of(id), self.worktree_label(&info.tag)),
                    kind,
                    text,
                })
            })
            .collect();
        let focused = self.focused_session_now();
        self.notify.notices(now, facts, focused, window_focused);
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
        let done = |views: &HashMap<SessionId, ProgramView>, id: &SessionId| {
            views.get(id).is_some_and(|v| v.state == ProgramState::Done)
        };
        track.done_seen.retain(|id| done(&track.views, id));
        track
            .unread_hold
            .retain(|id| focused == Some(*id) && done(&track.views, id));
        for (id, status) in next.iter_mut() {
            let Some(view) = track.views.get(id) else {
                continue;
            };
            if view.state == ProgramState::Done
                && focused == Some(*id)
                && !track.unread_hold.contains(id)
            {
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

    /// The title session `id`'s program reported (OSC 7501 `title`, raw; with
    /// `Features::program_status` only), while its folded view is live (idle, working,
    /// blocked: what the prompt or exit drops). A Done or Error view keeps its mark but no
    /// longer names the tab, so a finished tool's title does not stick and an old Error's
    /// does not beat the agent's own title.
    pub fn program_title(&self, id: SessionId) -> Option<&str> {
        if !self.features.program_status {
            return None;
        }
        let view = self.program.views.get(&id)?;
        if matches!(view.state, ProgramState::Done | ProgramState::Error) {
            return None;
        }
        view.title.as_deref()
    }

    /// Panes per program phase for the Dock badge, in the order of the notify matrix rows:
    /// `[blocked, error, done-unseen, working]`; muted tabs' panes are left out. Not
    /// `status_counts`: that one is the status line's `StatusCounts`, unchanged for egui.
    pub fn phase_counts(&self) -> [u32; 4] {
        let mut c = [0; 4];
        for (id, s) in &self.pane_statuses {
            if self.program.muted.contains(id) {
                continue;
            }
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

    /// G11: the title row's Activity eye gets its dot: a pane of an unmuted tab is blocked,
    /// in error or done, and that status has not been seen. A status is seen while the 22nd
    /// window has the keyboard (the last `tick`'s `window_focused`; Codex #5) and its pane
    /// has the focus (CHANGES not covering it) or the Activity list shows (Rex's eye has no
    /// dot over its own list); a new status is unseen again. A window in the background sees
    /// nothing. Only with `Features::activity`.
    pub fn activity_dot(&mut self) -> bool {
        if !self.features.activity {
            return false;
        }
        let here = self.window_focused();
        let wants = |s: PaneStatus| {
            matches!(
                s,
                PaneStatus::Waiting | PaneStatus::Error | PaneStatus::Done
            )
        };
        let listed = here && self.activity_mode() && !self.sidebar_hidden();
        let focused = self.focused_session_now().filter(|_| here);
        let statuses = &self.pane_statuses;
        let seen = &mut self.program.attention_seen;
        seen.retain(|id, s| statuses.get(id) == Some(s));
        for (id, &s) in statuses {
            if wants(s) && (listed || focused == Some(*id)) {
                seen.insert(*id, s);
            }
        }
        statuses
            .iter()
            .any(|(id, s)| wants(*s) && !self.program.muted.contains(id) && seen.get(id) != Some(s))
    }

    /// The selected worktree's focused tab (what the palette's tab commands act on).
    fn focused_tab(&self) -> Option<&Tab> {
        self.layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .and_then(|w| w.active_tab())
    }

    /// Tab `tab` is muted (any of its panes is).
    pub fn tab_muted(&self, tab: &Tab) -> bool {
        !self.program.muted.is_empty()
            && tab
                .leaves()
                .iter()
                .any(|(_, s)| self.program.muted.contains(s))
    }

    /// The focused tab is muted (the palette then offers "Unmute tab").
    pub fn focused_tab_muted(&self) -> bool {
        self.focused_tab().is_some_and(|t| self.tab_muted(t))
    }

    /// Mute Tab: mute the focused tab's panes, or unmute them all when it is muted.
    pub(crate) fn toggle_mute_tab(&mut self) {
        if let Some(tab) = self.focused_tab().cloned() {
            self.toggle_mute_of(&tab);
        }
    }

    /// Mute `tab`'s panes, or unmute them all when it is muted (Mute Tab on any tab: the
    /// sidebar row menu).
    pub(crate) fn toggle_mute_of(&mut self, tab: &Tab) {
        let muted = self.tab_muted(tab);
        let ids: Vec<SessionId> = tab.leaves().into_iter().map(|(_, s)| s).collect();
        for id in ids {
            if muted {
                self.program.muted.remove(&id);
            } else {
                self.program.muted.insert(id);
            }
        }
    }

    /// Sessions `ids` were put into a tab they were not in (a pane moved, or reopened by
    /// Undo Close): each takes that tab's mute, carrying none of its own. A tab muted when
    /// one of its other panes is; a tab of only `ids` (a tab reopened whole) comes back
    /// unmuted. Every path that moves an existing session into a tab calls this.
    pub(crate) fn mute_takes_tab(&mut self, ids: &[SessionId]) {
        for &id in ids {
            let muted = self
                .layout
                .worktrees
                .values()
                .flat_map(|w| w.tabs())
                .find(|t| t.leaves().iter().any(|(_, s)| *s == id))
                .is_some_and(|t| {
                    t.leaves()
                        .iter()
                        .any(|(_, s)| !ids.contains(s) && self.program.muted.contains(s))
                });
            if muted {
                self.program.muted.insert(id);
            } else {
                self.program.muted.remove(&id);
            }
        }
    }

    /// The muted set as every session of each tab with a muted pane (a pane split into a
    /// muted tab joins it; sessions in no tab drop out), handed to the notify glue.
    pub(crate) fn sync_muted(&mut self) {
        if !self.program.muted.is_empty() {
            let mut all = HashSet::new();
            for tab in self.layout.worktrees.values().flat_map(|w| w.tabs()) {
                if self.tab_muted(tab) {
                    all.extend(tab.leaves().into_iter().map(|(_, s)| s));
                }
            }
            self.program.muted = all;
        }
        self.notify.set_silenced(&self.program.muted);
    }

    /// Session `id` has a Done the user has seen (Mark as Unread can latch it again): from
    /// its program report when it has one, else from the detector.
    fn seen_done(&self, id: SessionId) -> bool {
        match self.program.views.get(&id) {
            Some(v) => v.state == ProgramState::Done && self.program.done_seen.contains(&id),
            None => self.pane_tracker.can_mark_unread(id),
        }
    }

    /// Mark as Unread: the focused tab's latest seen Done (by when its pane went Idle; the
    /// focused pane on a tie) is Done again, held while that pane stays watched.
    pub(crate) fn mark_tab_unread(&mut self) {
        if let Some(tab) = self.focused_tab().cloned() {
            self.mark_unread_of(&tab);
        }
    }

    /// Mark as Unread on `tab` (any tab: the sidebar row menu).
    pub(crate) fn mark_unread_of(&mut self, tab: &Tab) {
        let focused = tab.focused_session();
        let when = |id: SessionId| self.program.since.get(&id).map_or(f64::MIN, |s| s.1);
        let Some(id) = tab
            .leaves()
            .into_iter()
            .map(|(_, s)| s)
            .filter(|s| self.seen_done(*s))
            .max_by(|a, b| {
                when(*a)
                    .total_cmp(&when(*b))
                    .then((Some(*a) == focused).cmp(&(Some(*b) == focused)))
            })
        else {
            return;
        };
        if self.program.views.contains_key(&id) {
            self.program.done_seen.remove(&id);
            self.program.unread_hold.insert(id);
        } else {
            self.pane_tracker.mark_unread(id);
        }
        self.pane_statuses.insert(id, PaneStatus::Done);
    }
}

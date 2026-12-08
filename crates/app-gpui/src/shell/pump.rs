//! The pump: what keeps `WorkspaceCore` going whether or not a frame is drawn (Review
//! Focus 2). gpui draws nothing while the window is hidden, occluded or minimised, so the
//! core is ticked from wakes (a job finished: the core's waker) and from one timer, never
//! from `render`. Each turn:
//! 1. `tick(now, window_active)` (sessions, epoch, accounts, start gate, notifications,
//!    saves), then what the core leaves to the frontend outside drawing: the dialog's jobs
//!    (`poll_dialog` → `apply_dialog_outcome`), CHANGES following the selection
//!    (`changes_follow`), the selected worktree's diff stat (`want_diff`) and the Settings
//!    window's state (`settings_shown`);
//! 2. the views of sessions the core dropped go, and the tick's effects are applied;
//! 3. the window is asked to draw only when what it shows changed (a fingerprint of the
//!    models it draws), so an idle workspace renders nothing;
//! 4. one pending timer at the tick's `repaint_after`; never a periodic one. (A Running
//!    mark's spinner asks its own frames; the brief's spinner deadline is left out on
//!    review, so the core is not ticked every 50 ms while one shows.)
//!
//! Rex adopt (A2): after step 1, notification clicks (`notify_mac::deliver_clicks`), queued
//! sounds (`sound::play_pending`) and the Dock badge (`app_icon::sync_badge`) are handled.
//!
//! Time is the executor's clock: the real one in the app, the fake one in tests.

use std::time::{Duration, Instant};

use gpui::{Context, Task, Window};
use twenty2nd_core::models::clock::{local_time, now_unix};
use twenty2nd_core::models::sidebar::SidebarModel;
use twenty2nd_core::models::status::StatusModel;
use twenty2nd_core::prefs::update_check::UpdateState;
use twenty2nd_core::settings_nav::DaemonRow;
use twenty2nd_core::workspace::layout::LayoutFile;
use twenty2nd_core::workspace::pane_status::PaneStatus;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_proto::{SessionId, SessionInfo};

use super::Shell;

/// What the window shows, as of a tick: when it changes the window draws again.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    layout: LayoutFile,
    infos: Vec<SessionInfo>,
    statuses: Vec<(SessionId, PaneStatus)>,
    /// G1: each session's program message and progress (a report that changes only these
    /// still redraws the tab title, the header text or the pie).
    program: Vec<(SessionId, Option<String>, Option<u8>)>,
    sidebar: SidebarModel,
    status: StatusModel,
    epoch_pending: bool,
    dialog: bool,
    launcher: bool,
    changes_gen: u64,
    terminals: Vec<SessionId>,
    /// F6: each drawn session's listening ports (the header's chip).
    ports: Vec<(SessionId, Vec<u16>)>,
    /// G8: what the dialog band shows (a preview or a job landing redraws it).
    band: Option<crate::band::Body>,
}

impl Seen {
    fn of(core: &WorkspaceCore, window_active: bool) -> Seen {
        let mut sidebar = core.sidebar_model();
        // The reveal is taken by the frame that draws it: not a change on its own.
        sidebar.reveal_selected = false;
        // The clock moves only while someone can see it (as egui's minute repaint).
        let (h, m) = if window_active {
            let (h, m, _) = local_time();
            (h, m)
        } else {
            (0, 0)
        };
        let status =
            core.status_line_model(&sidebar, if window_active { now_unix() } else { 0 }, (h, m));
        let mut statuses: Vec<_> = core.pane_statuses.iter().map(|(k, v)| (*k, *v)).collect();
        statuses.sort_by_key(|(k, _)| *k);
        let program = statuses
            .iter()
            .filter_map(|(id, _)| core.attention(*id).map(|a| (*id, a.msg, a.progress)))
            .collect();
        let mut terminals: Vec<_> = core.terminal_ids().collect();
        terminals.sort_unstable();
        let ports = terminals
            .iter()
            .map(|&id| (id, core.pane_ports(id)))
            .collect();
        Seen {
            ports,
            layout: core.layout.clone(),
            infos: core.infos.values().cloned().collect(),
            statuses,
            program,
            sidebar,
            status,
            epoch_pending: core.epoch_pending,
            dialog: core.dialog.is_some(),
            launcher: core.launcher.is_some(),
            changes_gen: core.changes_gen,
            terminals,
            band: core
                .dialog()
                .map(|d| crate::band::body(d, twenty2nd_design::theme::t())),
        }
    }
}

/// The pump's state (one per shell).
#[derive(Default)]
pub struct Pump {
    /// The one pending timer and when it fires.
    timer: Option<(Instant, Task<()>)>,
    seen: Option<Seen>,
    /// What the Settings window's hooks read, last turn (it redraws when they change).
    settings_seen: Option<(UpdateState, DaemonRow)>,
    /// What the Settings Accounts page draws from the panel, last turn (G11: it redraws only
    /// when this changes, not on every turn).
    accounts_seen: Option<AccountsSeen>,
    /// Turns run so far (tests).
    pub turns: u64,
    /// Rex adopt (A2 mounts): notification clicks (G3), the sound slot (G3) and the Dock
    /// badge (G2), each acted on once per turn after the core step.
    pub(crate) clicks: crate::notify_mac::Clicks,
    pub(crate) sounds: crate::sound::Player,
    pub(crate) badge: crate::app_icon::Badge,
}

/// A wake (a core job finished).
pub fn on_wake(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    turn(shell, window, cx);
}

/// The timer fired.
pub fn on_timer(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    shell.pump.timer = None;
    turn(shell, window, cx);
}

/// One turn of the pump.
pub fn turn(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    shell.pump.turns += 1;
    let now = cx.background_executor().now();
    let active = window.is_window_active();
    let settings_page = crate::settings_window::shown_page(cx);
    let on_accounts = settings_page == Some(twenty2nd_core::settings_nav::Page::Accounts);
    let minute = crate::wall_clock::minute(cx);
    let (tick, removed, seen, settings_now, accounts_now) = shell.core.with_mut(|core| {
        core.refresh_prefs();
        // Settings is its own window here, never a sheet over this one.
        core.settings_shown(false, settings_page);
        let mut tick = core.tick(now, active);
        let mut removed = std::mem::take(&mut tick.removed);
        if let Some(outcome) = core.poll_dialog() {
            // A dialog's outcome can drop terminals too (a deleted worktree's).
            let before: Vec<SessionId> = core.terminal_ids().collect();
            core.apply_dialog_outcome(outcome);
            removed.extend(before.into_iter().filter(|id| core.terminal(*id).is_none()));
        }
        if core.changes.is_some() {
            if let Some(d) = core.changes_follow(now) {
                tick.repaint_after = Some(tick.repaint_after.map_or(d, |r| r.min(d)));
            }
        }
        if let Some(sel) = core.layout.selected.clone() {
            core.want_diff(&sel, active);
        }
        let settings_now = (core.updates.state(), core.daemon_row());
        let accounts_now = on_accounts.then(|| AccountsSeen::of(&core.accounts, minute));
        (
            tick,
            removed,
            Seen::of(core, active),
            settings_now,
            accounts_now,
        )
    });
    // The Dock icon follows a changed pick or scheme even while nothing is drawn.
    shell.sync_icon();
    // Rex adopt: notification clicks, sounds and the Dock badge, each read out of the core in
    // its own step (the SharedCore rule), then acted on.
    let clicked =
        crate::notify_mac::deliver_clicks(&mut shell.pump.clicks, &shell.core, window, cx);
    crate::sound::play_pending(&mut shell.pump.sounds, &shell.core);
    crate::app_icon::sync_badge(&mut shell.pump.badge, &shell.core);
    // Views of sessions whose state the core dropped (this tick, or a dialog's outcome).
    let removed = shell.drop_views(&removed);
    // F5: the Quick Terminal's window follows its session.
    let core = shell.core.clone();
    shell.quick.after_turn(&core, cx);
    let changed = shell.pump.seen.as_ref() != Some(&seen);
    shell.pump.seen = Some(seen);
    if shell.pump.settings_seen.as_ref() != Some(&settings_now) {
        shell.pump.settings_seen = Some(settings_now);
        cx.defer(crate::settings_window::refresh);
    }
    // G9b: the Accounts page draws the panel, which this turn polled (jobs, quota reports).
    // G11: only when what it draws changed (an idle page drew once per turn before), or the
    // minute moved on (its reset times age; one frame a minute, like the status-line clock).
    if accounts_now.is_some() && shell.pump.accounts_seen != accounts_now {
        cx.defer(crate::settings_window::refresh);
    }
    shell.pump.accounts_seen = accounts_now;
    let effects = tick.effects.clone();
    let mut notify = changed || removed || clicked || !tick.messages.is_empty();
    if effects != Default::default() {
        super::effects::apply(shell, effects, window, cx);
        notify = true;
    }
    // G8: the CHANGES view takes what its git jobs finished (it redraws only on a change).
    if let Some(view) = shell.changes_view().cloned() {
        view.update(cx, |v, cx| v.poll(cx));
    }
    // Only the core's deadline: a Running mark's spinner asks its own frames (kit::spinner),
    // so the pump does not tick the core at 50 ms while one shows (a deviation from the
    // brief, which named the spinner's `wants_frame` too).
    schedule(shell, tick.repaint_after, now, window, cx);
    if notify {
        cx.notify();
    }
}

/// What the Settings Accounts page reads from the panel (its `Snapshot`, the open band and
/// the quota time), plus the wall-clock minute (its "resets in …" text ages): compared turn to
/// turn with `PartialEq`, so the panel's fresh `HashMap`s compare by content, not order.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AccountsSeen {
    states: Vec<twenty2nd_core::accounts::view::ToolState>,
    usage: Option<twenty2nd_core::accounts::screen::UsageModel>,
    busy: Option<String>,
    notice: Option<String>,
    problem: Option<String>,
    dialog: bool,
    can_pick: bool,
    quota_updated: Option<std::time::SystemTime>,
    minute: u64,
}

impl AccountsSeen {
    fn of(panel: &twenty2nd_core::accounts::panel::AccountsPanel, minute: u64) -> AccountsSeen {
        AccountsSeen {
            states: panel.states(),
            usage: panel.usage_model(),
            busy: panel.busy().map(str::to_owned),
            notice: panel.screen_notice().map(str::to_owned),
            problem: panel.problem().map(str::to_owned),
            dialog: panel.has_dialog(),
            can_pick: panel.can_pick(),
            quota_updated: panel.quota_updated(),
            minute,
        }
    }
}

/// Keep one pending timer, at `after` from `now` (an earlier one already pending stays).
fn schedule(
    shell: &mut Shell,
    after: Option<Duration>,
    now: Instant,
    window: &mut Window,
    cx: &mut Context<Shell>,
) {
    let Some(after) = after else {
        return;
    };
    let at = now + after;
    if shell.pump.timer.as_ref().is_some_and(|(due, _)| *due <= at) {
        return;
    }
    let task = cx.spawn_in(window, async move |this, cx| {
        cx.background_executor().timer(after).await;
        this.update_in(cx, on_timer).ok();
    });
    shell.pump.timer = Some((at, task));
}

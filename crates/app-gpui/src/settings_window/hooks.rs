//! [`SettingsHooks`]: what the Settings window reads from and asks of the workspace shell. A
//! `Global` the shell fills in G5a; until then (and in view tests) its defaults are inert.

use std::rc::Rc;

use gpui::{App, Global};
use twenty2nd_core::notify::{NotifyChip, StatusAction};
use twenty2nd_core::prefs::update_check::{UpdateChannel, UpdateState};
use twenty2nd_core::settings_nav::{DaemonRow, DaemonState};
use twenty2nd_notify::NotifyConfig;

/// A change to `notify.json`'s config, for the shell's `NotifyGlue::update_config`.
pub type NotifyEdit = Box<dyn FnOnce(&mut NotifyConfig)>;
/// The update-check hook.
pub type CheckFn = Rc<dyn Fn(UpdateChannel, &mut App)>;
/// The notify-config writer hook.
pub type NotifyFn = Rc<dyn Fn(NotifyEdit, &mut App)>;

/// Redraw contract: the hooks are read on each Settings frame, and nothing here watches them.
/// The shell calls [`settings_window::refresh`](super::refresh) whenever what a reader
/// returns changes: the update state (a check started or ended) or the daemon row (state,
/// Reconnecting included, or terminal count). The notify hook's writes redraw by themselves
/// (`set_notify` refreshes).
pub struct SettingsHooks {
    /// The left column's daemon row.
    pub daemon_row: Box<dyn Fn(&App) -> DaemonRow>,
    /// The update checker's state (the General page's update card).
    pub update_state: Box<dyn Fn(&App) -> UpdateState>,
    /// Start an update check for the channel now ("Check now", a channel switch).
    pub check_updates_now: CheckFn,
    /// The notification settings as they are.
    pub notify_chip: Box<dyn Fn(&App) -> NotifyChip>,
    /// Change the notification / keep-awake config (applied at once and saved to
    /// `notify.json` by the shell's `NotifyGlue`).
    pub notify: NotifyFn,
    /// The window showed another page or closed (the shell then cancels an accounts band
    /// left off its page at once).
    pub shown_changed: Rc<dyn Fn(&mut App)>,
}

impl Global for SettingsHooks {}

impl Default for SettingsHooks {
    /// Inert: no daemon facts, no checks, no notify writes.
    fn default() -> Self {
        SettingsHooks {
            daemon_row: Box::new(|_| DaemonRow {
                state: DaemonState::Running,
                terminals: 0,
            }),
            update_state: Box::new(|_| UpdateState::NotChecked),
            check_updates_now: Rc::new(|_, _| {}),
            notify_chip: Box::new(|_| {
                let c = NotifyConfig::default();
                NotifyChip {
                    held: false,
                    keep_awake: c.keep_awake,
                    notifications: c.notifications_enabled,
                    claude: c.notify_claude,
                    codex: c.notify_codex,
                }
            }),
            notify: Rc::new(|_, _| {}),
            shown_changed: Rc::new(|_| {}),
        }
    }
}

fn hooks(cx: &App) -> Option<&SettingsHooks> {
    cx.try_global::<SettingsHooks>()
}

pub fn daemon_row(cx: &App) -> DaemonRow {
    match hooks(cx) {
        Some(h) => (h.daemon_row)(cx),
        None => (SettingsHooks::default().daemon_row)(cx),
    }
}

pub fn update_state(cx: &App) -> UpdateState {
    hooks(cx).map_or(UpdateState::NotChecked, |h| (h.update_state)(cx))
}

pub fn notify_chip(cx: &App) -> NotifyChip {
    match hooks(cx) {
        Some(h) => (h.notify_chip)(cx),
        None => (SettingsHooks::default().notify_chip)(cx),
    }
}

pub fn check_updates_now(channel: UpdateChannel, cx: &mut App) {
    if let Some(f) = hooks(cx).map(|h| Rc::clone(&h.check_updates_now)) {
        f(channel, cx);
    }
}

/// Settings showed another page or closed.
pub fn shown_changed(cx: &mut App) {
    if let Some(f) = hooks(cx).map(|h| Rc::clone(&h.shown_changed)) {
        f(cx);
    }
}

/// Set one notify config field (a Notifications or General switch).
pub fn set_notify(field: StatusAction, on: bool, cx: &mut App) {
    let Some(f) = hooks(cx).map(|h| Rc::clone(&h.notify)) else {
        return;
    };
    f(Box::new(move |c| apply(c, field, on)), cx);
    super::refresh(cx);
}

/// `field` of `c` set to `on`.
pub fn apply(c: &mut NotifyConfig, field: StatusAction, on: bool) {
    match field {
        StatusAction::KeepAwake => c.keep_awake = on,
        StatusAction::Notifications => c.notifications_enabled = on,
        StatusAction::Claude => c.notify_claude = on,
        StatusAction::Codex => c.notify_codex = on,
    }
}

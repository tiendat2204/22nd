//! [`WorkspaceCore`]'s Quick Terminal session (F5, `Features::quick_terminal`; the pure parts
//! are `crate::quick_terminal`).
//!
//! The session is the daemon's like any other, spawned with [`QUICK_TAG`] in `$HOME`, but it
//! is kept out of [`WorkspaceCore::infos`] (in [`QuickState::info`] instead), so nothing that
//! walks the sessions sees it: no layout tab or `layout.json` entry (`reconcile` never adopts
//! it), no sidebar row, no rebuild, no pane status, Activity row, badge count, notification or
//! unread mark, and no undo-close item (it is never closed through `kill`). Its terminal state
//! and attachment are kept while it lives.
//!
//! - Hidden is alive: hiding (the toggle, or the window losing focus) only clears `shown`.
//! - A new daemon lineage forgets it (its id names another session there); while shown, a
//!   fresh one starts at once, else on the next toggle.
//! - An exited shell is stopped and replaced by the next toggle, which shows the new one.
//! - Nothing starts before a settled sessions list has been seen in this lineage: a live quick
//!   session from an earlier run of the app (the daemon kept it) is taken back, never replaced.
//!   A toggle before that list shows the window ("starting…") and waits for it.
//! - With two or more live ones (rare: a race, or a lineage change mid-spawn), the oldest is
//!   taken back and the rest are kept, never stopped (a live shell may hold work): each one
//!   comes back in turn when the shown one exits. An exited one is stopped.
//! - A shell that cannot start is tried again on the next show, not on every tick; the panel
//!   shows why meanwhile, and a press hides it.
//!
//! With the feature off (the egui app) none of this runs: such a session is a tab as before.

use std::path::PathBuf;

use twenty2nd_proto::{SessionId, SessionInfo, SpawnSpec};

use crate::quick_terminal::QUICK_TAG;
use crate::workspace::core::{WorkspaceCore, SPAWN_SIZE};
use crate::workspace::spawn::Spawned;

/// The quick session as the core knows it.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct QuickState {
    /// Its id once its shell has started (an exited one included, until replaced).
    pub session: Option<SessionId>,
    /// The placeholder while its shell starts.
    pub placeholder: Option<SessionId>,
    /// Its entry in the last sessions list (never in `infos`).
    pub info: Option<SessionInfo>,
    /// The window should show (the frontend hides it on focus loss and says so).
    pub shown: bool,
    /// A settled sessions list has been seen in this lineage (before it, nothing starts: an
    /// earlier run's shell may be there).
    pub listed: bool,
    /// The last start failed, and why: the panel says so, the next show tries again, ticks do
    /// not.
    pub failed: Option<String>,
    /// Other live quick sessions, oldest first: never stopped, taken back in turn.
    pub kept: Vec<SessionInfo>,
}

/// What the frontend does with the window after a toggle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickToggle {
    Show,
    Hide,
}

impl WorkspaceCore {
    /// The hotkey or the palette: hide the window when it shows a live shell; else show it,
    /// with a shell (a new one when there is none or it has exited). `None` with the feature
    /// off.
    pub fn toggle_quick(&mut self) -> Option<QuickToggle> {
        if !self.features.quick_terminal {
            return None;
        }
        let exited = self.quick_exited();
        // Shown with a live shell, one on its way, or a failed start's error: hide.
        if self.quick.shown && !exited {
            self.quick.shown = false;
            return Some(QuickToggle::Hide);
        }
        if exited {
            if let Some(old) = self.quick.session.take() {
                self.quick.info = None;
                // Never parked (`kill` would): an exited shell has nothing to reopen.
                self.stop_session(old);
            }
        }
        self.quick.shown = true;
        self.quick.failed = None;
        self.start_quick();
        Some(QuickToggle::Show)
    }

    /// The window lost focus and hid itself.
    pub fn quick_hidden(&mut self) {
        self.quick.shown = false;
    }

    /// Why its shell could not start (the panel shows it until the next show retries).
    pub fn quick_error(&self) -> Option<&str> {
        self.quick.failed.as_deref()
    }

    /// The window should show.
    pub fn quick_shown(&self) -> bool {
        self.quick.shown
    }

    /// The session the window draws (`None` while its shell starts or after it went).
    pub fn quick_session(&self) -> Option<SessionId> {
        self.quick.session
    }

    /// Its shell has exited (it stays on screen with its exit line until the next toggle).
    pub fn quick_exited(&self) -> bool {
        let Some(id) = self.quick.session else {
            return false;
        };
        self.quick.info.as_ref().is_some_and(|i| i.exit.is_some())
            || self.scoped.info(id).is_some_and(|i| i.exit.is_some())
    }

    /// Start its shell in `$HOME` unless one is there or starting, the epoch is unknown, or no
    /// settled list has been seen yet. A kept one is taken back instead.
    fn start_quick(&mut self) {
        if self.quick.session.is_some()
            || self.quick.placeholder.is_some()
            || self.epoch_pending
            || !self.quick.listed
            || self.quick.failed.is_some()
        {
            return;
        }
        if !self.quick.kept.is_empty() {
            let info = self.quick.kept.remove(0);
            self.quick.session = Some(info.id);
            self.attach(info.id);
            self.quick.info = Some(info);
            return;
        }
        let source = self.accounts.source().clone();
        let feature_env = self.feature_env();
        let codex_env = self.codex_hook_env();
        let cwd = self.home.clone().unwrap_or_else(|| PathBuf::from("/"));
        let placeholder = self.spawn_session(QUICK_TAG.to_owned(), move |backend| {
            let mut command = source.spec(&cwd);
            command.env.extend(feature_env);
            command.env.extend(codex_env);
            let spec = SpawnSpec {
                command,
                tag: QUICK_TAG.to_owned(),
            };
            let id = backend.spawn(spec, SPAWN_SIZE)?;
            Ok(Spawned {
                id,
                type_when_ready: None,
                launch: None,
                resume_cwd: None,
            })
        });
        self.quick.placeholder = Some(placeholder);
    }

    /// Each tick: while the window shows and has no shell (a new lineage forgot it, the daemon
    /// dropped it, or the first list has just come), start one (not after a failed start).
    pub(crate) fn tick_quick(&mut self) {
        if self.features.quick_terminal && self.quick.shown {
            self.start_quick();
        }
    }

    /// Take the quick sessions out of a sessions list (feature on only; the rest is returned
    /// for `infos`): ours updates [`QuickState::info`]; with none of ours and none starting,
    /// the oldest live one is taken back (an earlier run's). Other live ones are kept (never
    /// stopped); exited ones are stopped. Ours missing from the list means the daemon dropped
    /// it. A settled list marks the lineage listed (starts may go ahead).
    pub(crate) fn take_quick(&mut self, sessions: Vec<SessionInfo>) -> Vec<SessionInfo> {
        if !self.features.quick_terminal {
            return sessions;
        }
        let (quick, rest): (Vec<_>, Vec<_>) =
            sessions.into_iter().partition(|s| s.tag == QUICK_TAG);
        // Before the epoch is known the ids may name another lineage's sessions: hide them,
        // touch nothing.
        let settled = self.epoch.is_some() && !self.epoch_pending;
        let ours = self.quick.session;
        self.quick.info = None;
        let mut others = Vec::new();
        for s in quick {
            if Some(s.id) == ours {
                self.quick.info = Some(s);
            } else {
                others.push(s);
            }
        }
        if !settled {
            return rest;
        }
        self.quick.listed = true;
        if ours.is_some() && self.quick.info.is_none() {
            self.quick.session = None;
        }
        // Ours listed but not attached (its attach failed, e.g. the link dropped between the
        // list and the attach): try again on each settled list (`attach` skips an attached id).
        if let (Some(id), Some(_)) = (self.quick.session, &self.quick.info) {
            self.attach(id);
        }
        if self.quick.placeholder.is_some() {
            // Ours may be one of these, still on its way back from the spawn.
            return rest;
        }
        // Oldest first (ids grow within a lineage).
        others.sort_by_key(|s| s.id);
        let (gone, mut live): (Vec<_>, Vec<_>) = others.into_iter().partition(|s| s.exit.is_some());
        for s in gone {
            // An exited shell holds nothing to lose.
            self.stop_session(s.id);
        }
        if self.quick.session.is_none() && !live.is_empty() {
            let s = live.remove(0);
            self.quick.session = Some(s.id);
            self.attach(s.id);
            self.quick.info = Some(s);
        }
        self.quick.kept = live;
        rest
    }

    /// A finished spawn whose placeholder is the quick one's: true when it was (and is now
    /// handled).
    pub(crate) fn quick_spawned(
        &mut self,
        placeholder: SessionId,
        result: anyhow::Result<SessionId>,
        keep: bool,
    ) -> bool {
        if self.quick.placeholder != Some(placeholder) {
            return false;
        }
        self.quick.placeholder = None;
        match result {
            Ok(id) if keep => {
                self.quick.session = Some(id);
                self.attach(id);
            }
            // Another epoch now: the id may not be ours; a list of this one keeps it if it is
            // (`kept`, never stopped while live).
            Ok(_) => {}
            Err(e) => {
                let error = format!("could not start a shell: {e:#}");
                self.quick.failed = Some(error.clone());
                self.message = Some(error);
            }
        }
        true
    }

    /// A new daemon lineage: its ids are not ours.
    pub(crate) fn forget_quick(&mut self) {
        let shown = self.quick.shown;
        self.quick = QuickState {
            shown,
            ..QuickState::default()
        };
    }

    /// A kill of `id` was confirmed.
    pub(crate) fn quick_killed(&mut self, id: SessionId) {
        if self.quick.session == Some(id) {
            self.quick.session = None;
            self.quick.info = None;
        }
        self.quick.kept.retain(|s| s.id != id);
    }

    /// The quick sessions count among the live terminals (quitting closes them in process).
    pub(crate) fn quick_live(&self) -> usize {
        usize::from(self.quick.session.is_some() && !self.quick_exited()) + self.quick.kept.len()
    }
}

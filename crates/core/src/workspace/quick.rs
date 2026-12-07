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
//! - A live quick session from an earlier run of the app (the daemon kept it) is taken back;
//!   any other one is stopped.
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
        self.start_quick();
        Some(QuickToggle::Show)
    }

    /// The window lost focus and hid itself.
    pub fn quick_hidden(&mut self) {
        self.quick.shown = false;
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

    /// Start its shell in `$HOME` unless one is there or starting, or the epoch is unknown.
    fn start_quick(&mut self) {
        if self.quick.session.is_some() || self.quick.placeholder.is_some() || self.epoch_pending {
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

    /// Each tick: while the window shows and has no shell (a new lineage forgot it, or the
    /// daemon dropped it), start one.
    pub(crate) fn tick_quick(&mut self) {
        if self.features.quick_terminal && self.quick.shown {
            self.start_quick();
        }
    }

    /// Take the quick sessions out of a sessions list (feature on only; the rest is returned
    /// for `infos`): ours updates [`QuickState::info`]; with none of ours and none starting,
    /// the first live one is taken back (an earlier run's) and any other is stopped. Ours
    /// missing from the list means the daemon dropped it.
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
        for s in quick {
            if Some(s.id) == ours {
                self.quick.info = Some(s);
                continue;
            }
            if !settled || self.quick.placeholder.is_some() {
                // Ours may be this one, still on its way back from the spawn.
                continue;
            }
            if self.quick.session.is_none() && s.exit.is_none() {
                self.quick.session = Some(s.id);
                self.attach(s.id);
                self.quick.info = Some(s);
            } else {
                self.stop_session(s.id);
            }
        }
        if ours.is_some() && self.quick.info.is_none() && settled {
            self.quick.session = None;
        }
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
            // Another epoch now: the id may not be ours; a list of this one stops it if it is.
            Ok(_) => {}
            Err(e) => self.message = Some(format!("could not start a shell: {e:#}")),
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
    }

    /// The quick session counts among the live terminals (quitting closes it in process).
    pub(crate) fn quick_live(&self) -> usize {
        usize::from(self.quick.session.is_some() && !self.quick_exited())
    }
}

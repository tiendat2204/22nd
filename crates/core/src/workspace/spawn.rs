//! [`WorkspaceCore`]'s spawns: shells started off the UI thread behind placeholder ids, and
//! lines typed into a new shell once its prompt shows.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use twenty2nd_accounts::{AccountId, AccountsHome, Tool};
use twenty2nd_client::Backend;
use twenty2nd_proto::{SessionId, SpawnSpec};

use crate::accounts::session_accounts::Launched;
use crate::daemon::wiring;
use crate::jobs::JobHandle;
use crate::workspace::commands::lock_settings;
use crate::workspace::core::{WorkspaceCore, PROVISIONAL_BASE, SPAWN_SIZE};
use crate::workspace::panes::Tab;
use crate::workspace::snapshot::tag_of;

/// True for a placeholder id given to a pane before its shell exists.
pub fn is_provisional(id: SessionId) -> bool {
    id >= PROVISIONAL_BASE
}

/// A shell being started on `session_jobs`; its pane shows `placeholder` meanwhile.
pub struct PendingSpawn {
    pub placeholder: SessionId,
    pub epoch: Option<u64>,
    /// Tag (worktree) the session is spawned with: a delete of it waits for the spawn.
    pub tag: String,
    /// The pane was closed before the shell came up: stop the shell when it does.
    pub cancelled: bool,
    pub job: SpawnJob,
}

/// What starts a session: a spawn and maybe writes, run on `session_jobs`.
pub type StartFn = Box<dyn FnOnce(&dyn Backend) -> anyhow::Result<Spawned> + Send>;

pub enum SpawnJob {
    /// Waiting for the account shims to install, so the shell gets the env it must keep for
    /// life (success: shims; failure: plain shell).
    Queued(StartFn),
    Running(JobHandle<anyhow::Result<Spawned>>),
}

/// A line to type into a new shell, and the agent and account it starts.
pub type Typed = (Vec<u8>, Tool, Launched);

/// A started session, and what to type into it once its shell has printed something.
pub struct Spawned {
    pub id: SessionId,
    pub type_when_ready: Option<Vec<u8>>,
    /// An agent this view started on purpose and the account it was started with, so the
    /// status line shows that account whatever the picker says later.
    pub launch: Option<(Tool, Launched)>,
    /// `type_when_ready` is a resume line (F1): it is typed only once the shell reports (OSC 7)
    /// that it sits at its prompt in this directory, and dropped at the deadline instead.
    pub resume_cwd: Option<PathBuf>,
}

/// Input waiting for a new shell's first output (its prompt), so it is neither echoed
/// before the prompt nor swallowed by the rc files.
pub struct PendingTyping {
    pub id: SessionId,
    pub bytes: Vec<u8>,
    /// Type anyway after this (a prompt that prints nothing we can see).
    pub deadline: Instant,
}

/// The shell has printed something (the screen is not blank any more).
pub fn has_output(screen: &twenty2nd_term::Screen) -> bool {
    screen.cells.iter().any(|c| c.ch != ' ')
}

/// Open a login shell in `cwd` (shim env included) for logging an account in, and return it
/// with the line to type into it once its prompt shows, so the owner sees exactly what runs:
/// `TWENTY2ND_CLAUDE_ACCOUNT=<id> claude auth login` or
/// `TWENTY2ND_CODEX_ACCOUNT=<id> codex login`. Blocking (spawn is a daemon round trip): run
/// it on a job thread. The caller shows the session as a new, focused tab. `env` is what every
/// new tab gets on top (`feature_env`, `codex_hook_env`).
#[allow(clippy::too_many_arguments)]
pub fn login_in_new_tab(
    backend: &dyn Backend,
    accounts: &AccountsHome,
    user_path: Option<&OsStr>,
    tool: Tool,
    account: &AccountId,
    cwd: &Path,
    tag: &str,
    env: Vec<(String, String)>,
) -> anyhow::Result<Spawned> {
    let mut command = wiring::shell_spec(cwd, Some(accounts), user_path);
    command.env.extend(env);
    let spec = SpawnSpec {
        command,
        tag: tag.to_owned(),
    };
    let id = backend.spawn(spec, SPAWN_SIZE)?;
    let line = format!("{}\r", accounts.login_command(tool, account));
    Ok(Spawned {
        id,
        type_when_ready: Some(line.into_bytes()),
        launch: None,
        resume_cwd: None,
    })
}

impl WorkspaceCore {
    /// `TWENTY2ND_CODEX_HOOK=1` for a spawned session only when agent hooks are on
    /// (`Features::agent_hooks`) and the owner opted Codex in (`Settings::codex_hook`, G9's
    /// toggle); the shim (S9) reads it. Kept beside [`Self::feature_env`] rather than in it
    /// because it also reads the settings (and so S3 / S9 fill `feature_env` without touching
    /// it).
    pub fn codex_hook_env(&self) -> Option<(String, String)> {
        let on = self.features.agent_hooks && lock_settings(&self.settings).codex_hook;
        on.then(|| ("TWENTY2ND_CODEX_HOOK".to_owned(), "1".to_owned()))
    }

    pub fn spawn_shell(&mut self, wt: &Path) -> Option<SessionId> {
        self.spawn_shell_typing(wt, None)
    }

    /// A shell in `wt`; `typed` is a line to type once its prompt shows (an agent command)
    /// with the agent and account it starts.
    pub fn spawn_shell_typing(&mut self, wt: &Path, typed: Option<Typed>) -> Option<SessionId> {
        self.spawn_shell_in(wt, wt, typed)
    }

    /// A shell of worktree `wt` (its tag) started in `cwd`.
    fn spawn_shell_in(&mut self, wt: &Path, cwd: &Path, typed: Option<Typed>) -> Option<SessionId> {
        if self.epoch_pending {
            self.message = Some("waiting for the daemon".to_owned());
            return None;
        }
        let source = self.accounts.source().clone();
        let feature_env = self.feature_env();
        let codex_env = self.codex_hook_env();
        let cwd = cwd.to_owned();
        let tag = tag_of(wt);
        Some(self.spawn_session(tag.clone(), move |backend| {
            let mut command = source.spec(&cwd);
            command.env.extend(feature_env);
            command.env.extend(codex_env);
            let spec = SpawnSpec { command, tag };
            let id = backend.spawn(spec, SPAWN_SIZE)?;
            Ok(match typed {
                Some((line, tool, launched)) => Spawned {
                    id,
                    type_when_ready: Some(line),
                    launch: Some((tool, launched)),
                    resume_cwd: None,
                },
                None => Spawned {
                    id,
                    type_when_ready: None,
                    launch: None,
                    resume_cwd: None,
                },
            })
        }))
    }

    /// Run `start` (a spawn, maybe followed by writes) on `session_jobs` and return the
    /// placeholder id its pane shows until the real id arrives (`poll_spawns`). Spawn is a
    /// request/response with the daemon, so it never runs on the UI thread.
    pub fn spawn_session(
        &mut self,
        tag: String,
        start: impl FnOnce(&dyn Backend) -> anyhow::Result<Spawned> + Send + 'static,
    ) -> SessionId {
        let placeholder = self.next_placeholder;
        self.next_placeholder -= 1;
        let mut job = SpawnJob::Queued(Box::new(start));
        if self.accounts.settled() {
            job = self.start_job(job);
        }
        self.pending_spawns.push(PendingSpawn {
            placeholder,
            epoch: self.epoch,
            tag,
            cancelled: false,
            job,
        });
        self.sessions_gen += 1;
        placeholder
    }

    /// Run a queued spawn on `session_jobs`.
    pub(crate) fn start_job(&self, job: SpawnJob) -> SpawnJob {
        match job {
            SpawnJob::Queued(start) => {
                let backend = Arc::clone(&self.backend);
                SpawnJob::Running(self.session_jobs.spawn(move || start(&*backend)))
            }
            running => running,
        }
    }

    /// Start queued spawns once account install has settled, and swap placeholders for the
    /// ids of shells that have started.
    pub fn poll_spawns(&mut self) {
        if self.accounts.settled() {
            let pending = std::mem::take(&mut self.pending_spawns);
            self.pending_spawns = pending
                .into_iter()
                // A pane closed while its shell waited: never start it.
                .filter(|p| !(p.cancelled && matches!(p.job, SpawnJob::Queued(_))))
                .map(|mut p| {
                    p.job = self.start_job(p.job);
                    p
                })
                .collect();
        }
        let mut done = Vec::new();
        self.pending_spawns.retain_mut(|p| match &mut p.job {
            SpawnJob::Running(h) => match h.try_take() {
                Some(r) => {
                    done.push((p.placeholder, p.epoch, p.cancelled, r));
                    false
                }
                None => true,
            },
            SpawnJob::Queued(_) => true,
        });
        for (placeholder, epoch, cancelled, result) in done {
            self.sessions_gen += 1;
            self.infos_at = None;
            let stale = epoch != self.epoch || self.epoch_pending;
            // F5: the Quick Terminal's shell has no pane.
            if self.quick.placeholder == Some(placeholder) {
                self.quick_spawned(placeholder, result.map(|s| s.id), !cancelled && !stale);
                continue;
            }
            match result {
                Ok(Spawned {
                    id,
                    type_when_ready,
                    launch,
                    resume_cwd,
                }) if !cancelled && !stale => {
                    let shown = self
                        .layout
                        .worktrees
                        .values_mut()
                        .flat_map(|w| w.tabs_mut())
                        .any(|t| t.replace_session(placeholder, id));
                    if shown {
                        // A tab muted while its shell started stays muted (E2).
                        if self.program.muted.remove(&placeholder) {
                            self.program.muted.insert(id);
                        }
                        self.fresh_spawns.insert(id);
                        self.attach(id);
                        self.mark_changed();
                        match (resume_cwd, type_when_ready, launch) {
                            // A resume line waits for its own gate (`poll_resume_typing`),
                            // and its launch is recorded only if it is typed.
                            (Some(cwd), Some(bytes), Some(launch)) => {
                                self.queue_resume(id, bytes, cwd, launch);
                            }
                            (_, type_when_ready, launch) => {
                                if let Some((tool, launched)) = launch {
                                    self.agent_accounts.expect(id, tool, launched);
                                }
                                if let Some(bytes) = type_when_ready {
                                    self.typing.push(PendingTyping {
                                        id,
                                        bytes,
                                        deadline: Instant::now() + self.type_wait,
                                    });
                                }
                            }
                        }
                    } else {
                        self.stop_session(id);
                    }
                }
                // The pane was closed meanwhile: the shell is not wanted.
                Ok(Spawned { id, .. }) if cancelled && !stale => self.stop_session(id),
                // Another epoch now: the id may not be ours; the poll adopts it if it is.
                Ok(_) => self.forget_pane(placeholder),
                Err(e) => {
                    self.message = Some(format!("could not start a shell: {e:#}"));
                    self.forget_pane(placeholder);
                }
            }
        }
    }

    /// Type waiting login commands once their shell shows its prompt (or after `type_wait`).
    /// `screen` reads the local mirror and `write` is send-only, so this never blocks a frame.
    /// Returns when to look again while a line still waits.
    pub fn poll_typing(&mut self) -> Option<Duration> {
        if self.typing.is_empty() || self.epoch_pending {
            return None;
        }
        let now = Instant::now();
        let mut ready = Vec::new();
        self.typing.retain(|t| {
            let shown = self.scoped.screen(t.id).is_some_and(|s| has_output(&s));
            if shown || now >= t.deadline {
                ready.push((t.id, t.bytes.clone()));
                false
            } else {
                true
            }
        });
        for (id, bytes) in ready {
            if let Err(e) = self.scoped.write(id, &bytes) {
                self.message = Some(format!("could not type the login command: {e:#}"));
            }
        }
        if !self.typing.is_empty() {
            return Some(Duration::from_millis(50));
        }
        None
    }

    /// New Tab (⌘T's command, the title row's `+`): a shell at the end of the selected
    /// worktree's focused group. With `Features::program_status` (Rex: a new tab inherits the
    /// focused pane's directory) it starts in the focused pane's last OSC 7 directory while
    /// that is an absolute path that still exists, else in the worktree, as before.
    pub fn new_tab(&mut self) {
        let cwd = self.focused_pane_cwd();
        self.open_tab_in(cwd.as_deref(), None);
    }

    /// The focused pane's directory (`layout.pane_cwd`, with `Features::program_status`
    /// only) while it is absolute and still a directory.
    fn focused_pane_cwd(&self) -> Option<PathBuf> {
        if !self.features.program_status {
            return None;
        }
        let pane = self
            .layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .and_then(|w| w.active_tab())?
            .focused;
        self.layout
            .pane_cwd
            .get(&pane.0)
            .filter(|p| p.is_absolute() && p.is_dir())
            .cloned()
    }

    /// A new tab in the focused group of the selected worktree: a plain shell, or one that
    /// then types `typed` (an agent command).
    pub fn open_shell_tab(&mut self, typed: Option<Typed>) {
        self.open_tab_in(None, typed);
    }

    /// [`Self::open_shell_tab`] started in `cwd` (`None`: the worktree).
    fn open_tab_in(&mut self, cwd: Option<&Path>, typed: Option<Typed>) {
        let Some(sel) = self.layout.selected.clone() else {
            return;
        };
        let Some(id) = self.spawn_shell_in(&sel, cwd.unwrap_or(&sel), typed) else {
            return;
        };
        let pane = self.layout.alloc_pane();
        self.layout
            .worktrees
            .entry(sel)
            .or_default()
            .open_tab(Tab::new(pane, id));
        self.mark_changed();
    }
}

//! [`WorkspaceCore`]: the workspace controller without a UI framework. It owns the sessions
//! (and their epoch), the layout and its saving, the spawns, typing and kills in flight, the
//! session details and each terminal's state; a frontend draws it and calls [`WorkspaceCore::tick`]
//! once per frame.
//!
//! Part 1 (this file, `sessions.rs`, `spawn.rs`, `closing.rs`): sessions, epoch, spawn, typing,
//! closing, details and `tick`. Commands, tab and group operations, dialogs and the view-models
//! join it in part 2.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use twenty2nd_accounts::Tool;
use twenty2nd_client::{Backend, Workspace, WorkspaceError};
use twenty2nd_proto::{AgentKind, SessionDetail, SessionId, SessionInfo};
use twenty2nd_term::Size;

use crate::accounts::panel::AccountsPanel;
use crate::accounts::session_accounts::AgentAccounts;
use crate::commands::Platform;
use crate::daemon::scope::{identity_scope, EpochFn, ScopeFn};
use crate::features::Features;
use crate::jobs::{refresh_due, JobHandle, Jobs, REFRESH_INTERVAL};
use crate::keybindings::Keymap;
use crate::launcher::Launcher;
use crate::models::activity::ActivityState;
use crate::notify::NotifyGlue;
use crate::prefs::settings::{scheme_override, Prefs, Settings, SharedSettings};
use crate::prefs::update_check::{self, UpdateChecker};
use crate::terminal::input::EditKeys;
use crate::terminal::TerminalState;
use crate::waker::Waker;
use crate::workspace::closing::Closing;
use crate::workspace::commands::{ChangesTarget, Effects};
use crate::workspace::dialogs_flow::Dialog;
use crate::workspace::focus_history::FocusTrack;
use crate::workspace::frame_cache::FrameCache;
use crate::workspace::groups::GroupId;
use crate::workspace::layout::{self, LayoutFile};
use crate::workspace::pane_status::{self, PaneStatus, StatusTracker};
use crate::workspace::program::ProgramTrack;
use crate::workspace::quick::QuickState;
use crate::workspace::rebuild::RebuildState;
use crate::workspace::snapshot::{load_snapshot, tag_of, Snapshot};
use crate::workspace::spawn::{PendingSpawn, PendingTyping};
use crate::workspace::undo_close::UndoState;
use twenty2nd_client::workspace::DiffStat;
use twenty2nd_design::theme::Scheme;

pub const SESSIONS_POLL: Duration = Duration::from_millis(500);
pub const AGENT_POLL: Duration = Duration::from_secs(1);
/// How often the selected worktree's sessions' foreground detail is refreshed.
pub const DETAIL_POLL: Duration = Duration::from_secs(1);
pub const SAVE_DEBOUNCE: Duration = Duration::from_secs(1);
pub const SPAWN_SIZE: Size = Size { cols: 80, rows: 24 };
/// While the daemon epoch is unknown, look again this often.
pub const EPOCH_RETRY: Duration = Duration::from_millis(250);

/// One `Backend::detail` round for several sessions.
pub type Details = Vec<(SessionId, Option<SessionDetail>)>;
/// In-flight [`Details`], tagged with the epoch and `sessions_gen` it was asked under.
pub type DetailsPoll = ((Option<u64>, u64), JobHandle<Details>);

pub type SessionsPoll = JobHandle<anyhow::Result<Vec<SessionInfo>>>;

/// Placeholder session ids (a pane whose shell is still starting) count down from here;
/// real ids from a daemon never get this high.
pub const PROVISIONAL_BASE: SessionId = 1 << 62;

/// Delete refused because a shell for the worktree is still being started by the daemon.
pub const STARTING_NOTE: &str = "a terminal is still starting; press Delete again";

/// How long a login command waits for the new shell's prompt before it is typed anyway.
pub const TYPE_WAIT: Duration = Duration::from_secs(3);

type WsResult<T> = Result<T, WorkspaceError>;

/// What one [`WorkspaceCore::tick`] asks of the frontend.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Tick {
    /// Run the next frame within this long, even with no input (a poll or debounce is due).
    pub repaint_after: Option<Duration>,
    /// Sessions whose terminal state went this tick: the frontend drops their views.
    pub removed: Vec<SessionId>,
    /// The latest status-line message, if it changed this tick (it is also in `message`).
    pub messages: Vec<String>,
    /// What this tick's work asks of the frontend (a login tab raises the window).
    pub effects: Effects,
}

impl Tick {
    /// Keep the sooner of the deadline so far and `d`.
    fn wait(&mut self, d: Option<Duration>) {
        self.repaint_after = soonest(self.repaint_after, d);
    }
}

/// The sooner of two optional deadlines.
pub fn soonest(a: Option<Duration>, b: Option<Duration>) -> Option<Duration> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, None) => a,
        (None, b) => b,
    }
}

pub struct WorkspaceCore {
    pub backend: Arc<dyn Backend>,
    pub ws: Arc<dyn Workspace>,
    pub jobs: Jobs,
    pub layout: LayoutFile,
    pub layout_path: PathBuf,
    pub changed_at: Option<Instant>,
    pub snapshot: Snapshot,
    pub refreshing: Option<JobHandle<Snapshot>>,
    pub last_refresh: Option<Instant>,
    pub infos: BTreeMap<SessionId, SessionInfo>,
    pub infos_at: Option<Instant>,
    /// Each shown session's terminal state (selection, find, size, look); the frontend keeps
    /// only what it needs to draw beside it.
    pub terminals: HashMap<SessionId, TerminalState>,
    pub attached: BTreeSet<SessionId>,
    /// Last error worth showing, in the status line.
    pub message: Option<String>,
    /// The `message` text when it is neutral information (an Undo Close notice, set by
    /// `set_info`), shown as `Notice::Info`. Any other text in `message` is a warning, so a
    /// writer that replaces `message` needs no change.
    pub info_message: Option<String>,
    pub shell: String,
    pub home: Option<PathBuf>,
    /// The first worktree selection after the snapshot loads also opens its shell.
    pub started: bool,
    /// Select this worktree once the next snapshot arrives (after create or add).
    pub pending_select: Option<PathBuf>,
    /// G3: a link the Open link band confirmed, for the frontend to open
    /// ([`Self::take_link_to_open`]).
    pub link_to_open: Option<String>,
    /// Unregistering a repo, then refreshing.
    pub removing: Option<JobHandle<WsResult<()>>>,
    /// Folders from the folder picker or a drop (`Features::folder_picker`), each being
    /// added on the job thread ([`Self::add_picked_repos`]).
    pub picked_adds: Vec<(PathBuf, JobHandle<WsResult<twenty2nd_client::Repo>>)>,
    /// Per-session Done latches for the status marks; updated every frame.
    pub pane_tracker: StatusTracker,
    /// Each session's status mark as of this frame.
    pub pane_statuses: HashMap<SessionId, PaneStatus>,
    /// When (frontend clock, seconds) each running agent's current run started, as first
    /// seen: the pane header's `running · 4m`. Kept while it asks for you mid-run.
    pub run_since: HashMap<SessionId, f64>,
    /// Zoomed panes' sessions seen alive last frame: one of them exiting clears its zoom.
    pub zoomed_alive: BTreeSet<SessionId>,
    pub epoch_fn: EpochFn,
    pub scope_fn: ScopeFn,
    /// `backend` scoped to `epoch`: every command naming a session id goes through it.
    pub scoped: Arc<dyn Backend>,
    /// Epoch the layout's session ids belong to.
    pub epoch: Option<u64>,
    /// The saved layout has been matched to the live sessions under a known epoch.
    pub bound: bool,
    /// The epoch is unknown right now: no session id may be used (it could name a session
    /// of a new daemon), so terminals, commands and spawns wait.
    pub epoch_pending: bool,
    /// `Backend::sessions` runs here, off the UI thread.
    pub session_jobs: Jobs,
    /// In-flight session list, tagged with the epoch and `sessions_gen` it was asked under.
    pub sessions_poll: Option<((Option<u64>, u64), SessionsPoll)>,
    /// Bumped whenever this view spawns, kills or forgets sessions, so an older list cannot
    /// undo it.
    pub sessions_gen: u64,
    /// Foreground program, pid and start time per session (`Backend::detail`), refreshed on
    /// `session_jobs` for the selected worktree's sessions; basename only, never argv.
    pub details: HashMap<SessionId, SessionDetail>,
    /// In-flight detail request, tagged like `sessions_poll`.
    pub details_poll: Option<DetailsPoll>,
    pub details_at: Option<Instant>,
    pub detail_every: Duration,
    /// Persistent one-line warning in the status line (e.g. the daemon is unavailable).
    pub banner: Option<String>,
    /// Shells being started; their panes show a placeholder id.
    pub pending_spawns: Vec<PendingSpawn>,
    /// Sessions whose spawn just succeeded: counted by `terminal_count` until a sessions
    /// refresh (which postdates the spawn) lists them, or a confirmed kill drops them. Without
    /// this the count dips to 0 for a frame between leaving `pending_spawns` and the refresh.
    pub fresh_spawns: BTreeSet<SessionId>,
    pub next_placeholder: SessionId,
    /// Login commands waiting for their shell's prompt.
    pub typing: Vec<PendingTyping>,
    /// Resume lines (F1) waiting for their shell's prompt in the recorded directory.
    pub resume_typing: Vec<crate::workspace::resume::PendingResume>,
    /// Kills run here, one after another, so a slow or refused kill never stalls a frame,
    /// a spawn or the sessions poll.
    pub kill_jobs: Jobs,
    pub closing: Vec<Closing>,
    pub type_wait: Duration,
    /// Claude/Codex accounts: the shell env every spawn gets, and the picker.
    pub accounts: AccountsPanel,
    /// The account each running agent was launched with (the status line shows it).
    pub agent_accounts: AgentAccounts,
    /// Wakes the frontend when a job finishes (each `Jobs` holds a clone).
    pub waker: Waker,
    /// What the frontend laid out last frame (it writes this after its layout).
    pub cache: FrameCache,
    /// `settings.json`, shared with the Settings window; read once per frame into `prefs`.
    pub settings: SharedSettings,
    /// Where `settings.json` is saved; `None` until `set_settings` (nothing is written).
    pub settings_root: Option<PathBuf>,
    /// The settings as of the top of this frame (scheme resolved through `scheme_override`).
    pub prefs: Prefs,
    /// `TWENTY2ND_SCHEME` when set: it beats the saved scheme. Tests clear it.
    pub scheme_override: Option<Scheme>,
    /// When a settings change started the save debounce.
    pub settings_changed_at: Option<Instant>,
    /// The update check (General's card, the ⚙ badge and popover row).
    pub updates: UpdateChecker,
    /// The terminals run in this process (no daemon): the Settings daemon row says so.
    pub in_process: bool,
    /// Glass shows this frame (the window clears to transparent over the blur): the sidebar
    /// and title row take the translucent tint, the pane region an opaque fill. Set by the app.
    pub glass: bool,
    /// The Settings window is a sheet over this window (not a window of its own), so its
    /// accounts bands take this window's keys. The frontend says which.
    pub settings_sheet: bool,
    /// The selection moved by keyboard: scroll the sidebar to it on the next draw.
    pub reveal_selected: bool,
    /// The modal dialog on screen, if any.
    pub dialog: Option<Dialog>,
    /// The quick-open launcher, while open.
    pub launcher: Option<Launcher>,
    /// The group whose `+` it hangs under.
    pub launcher_group: Option<GroupId>,
    /// CHANGES over the main column, while open.
    pub changes: Option<ChangesTarget>,
    /// Bumped whenever `changes` is set (opened, moved or closed): the frontend's diff view
    /// follows it.
    pub changes_gen: u64,
    /// Views opened so far (tests count them).
    pub changes_opens: u64,
    /// The one worker every CHANGES view reads git on (made on first use).
    pub changes_jobs: Option<Jobs>,
    /// The worktree CHANGES should move to, and since when: it retargets once the selection
    /// has rested for `CHANGES_DEBOUNCE` (stepping through worktrees reads no git).
    pub changes_retarget: Option<(PathBuf, Instant)>,
    /// Diff stat of the selected worktree (the status line's fact), and when it was read.
    pub diff: Option<(PathBuf, Instant, Option<DiffStat>)>,
    pub diff_job: Option<JobHandle<(PathBuf, Option<DiffStat>)>>,
    /// Notifications and keep-awake (inert until `set_notify`).
    pub notify: NotifyGlue,
    /// The Rex-adopt behaviours that are on; [`Features::NONE`] (today's behaviour) until the
    /// gpui app calls [`Self::set_features`]. The egui app never does.
    pub features: Features,
    /// Program status tracking (`workspace::program`).
    pub program: ProgramTrack,
    /// Closed panes and tabs that can be reopened (`workspace::undo_close`).
    pub undo: UndoState,
    /// Focus history (`workspace::focus_history`).
    pub focus_track: FocusTrack,
    /// Rex tabs: the selected tab as the last tick saw it (`workspace::rex_tabs`).
    pub rex_watch: Option<crate::workspace::rex_tabs::Watched>,
    /// A layout rebuild waiting or in progress (`workspace::rebuild`, R6).
    pub rebuild: RebuildState,
    /// The Activity sidebar mode (`models::activity`).
    pub activity: ActivityState,
    /// F4: the effective shortcuts (`keybindings.json` over the macOS table; the table alone
    /// until [`Self::load_keymap`] runs with `Features::keybindings`).
    pub keymap: Arc<Keymap>,
    /// F5: the Quick Terminal's session (`workspace::quick`; never in `infos`).
    pub quick: QuickState,
    /// Where [`WorkspaceCore::tick`]'s clock (seconds) starts.
    tick_origin: Instant,
    /// The window's focus as of the last `tick` (a change to focused forces a refresh).
    window_was_focused: bool,
}

impl WorkspaceCore {
    pub fn new(
        backend: Arc<dyn Backend>,
        ws: Arc<dyn Workspace>,
        layout_path: PathBuf,
        reopen: bool,
        waker: Waker,
    ) -> Self {
        // Matched to `sessions` only once the epoch is known (`bind_layout`). With `reopen`
        // off the saved tabs are not read; live terminals still come back as tabs.
        let layout = layout::load_for_launch(&layout_path, reopen);
        let sessions = backend.sessions().unwrap_or_default();
        let shell = std::env::var("SHELL")
            .ok()
            .and_then(|s| s.rsplit('/').next().map(str::to_owned))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "zsh".to_owned());
        let scoped = Arc::clone(&backend);
        let mut core = WorkspaceCore {
            backend,
            ws,
            jobs: Jobs::new(waker.clone()),
            layout,
            layout_path,
            changed_at: None,
            snapshot: Snapshot::default(),
            refreshing: None,
            last_refresh: None,
            infos: sessions.into_iter().map(|s| (s.id, s)).collect(),
            infos_at: None,
            terminals: HashMap::new(),
            attached: BTreeSet::new(),
            message: None,
            info_message: None,
            shell,
            home: std::env::var_os("HOME").map(PathBuf::from),
            started: false,
            pending_select: None,
            link_to_open: None,
            removing: None,
            picked_adds: Vec::new(),
            pane_tracker: StatusTracker::default(),
            pane_statuses: HashMap::new(),
            run_since: HashMap::new(),
            zoomed_alive: BTreeSet::new(),
            epoch_fn: Arc::new(|| Some(0)),
            scope_fn: identity_scope(Arc::clone(&scoped)),
            scoped,
            epoch: None,
            bound: false,
            epoch_pending: false,
            session_jobs: Jobs::new(waker.clone()),
            sessions_poll: None,
            sessions_gen: 0,
            details: HashMap::new(),
            details_poll: None,
            details_at: None,
            detail_every: DETAIL_POLL,
            banner: None,
            pending_spawns: Vec::new(),
            fresh_spawns: BTreeSet::new(),
            next_placeholder: SessionId::MAX,
            typing: Vec::new(),
            resume_typing: Vec::new(),
            kill_jobs: Jobs::new(waker.clone()),
            closing: Vec::new(),
            type_wait: TYPE_WAIT,
            accounts: AccountsPanel::disabled(),
            agent_accounts: Default::default(),
            waker,
            cache: FrameCache::default(),
            settings: Arc::new(Mutex::new(Settings::default())),
            settings_root: None,
            prefs: Prefs::default(),
            scheme_override: scheme_override(),
            settings_changed_at: None,
            // No network until the app hands over the real source (`set_updates`).
            updates: UpdateChecker::new(Arc::new(update_check::NoSource)),
            in_process: false,
            glass: false,
            settings_sheet: false,
            reveal_selected: false,
            dialog: None,
            launcher: None,
            launcher_group: None,
            changes: None,
            changes_gen: 0,
            changes_opens: 0,
            changes_jobs: None,
            changes_retarget: None,
            diff: None,
            diff_job: None,
            notify: NotifyGlue::inert(),
            features: Features::NONE,
            program: ProgramTrack::default(),
            undo: UndoState::default(),
            focus_track: FocusTrack::default(),
            rex_watch: None,
            rebuild: RebuildState::default(),
            activity: ActivityState::default(),
            keymap: Arc::new(Keymap::default()),
            quick: QuickState::default(),
            tick_origin: Instant::now(),
            window_was_focused: true,
        };
        core.start_refresh();
        // Agents already running were launched before this run: their account is unknown.
        let running: Vec<(SessionId, Option<Tool>)> = core
            .infos
            .values()
            .filter_map(|i| {
                let tool = match i.status.agent? {
                    AgentKind::Claude => Tool::Claude,
                    AgentKind::Codex => Tool::Codex,
                };
                Some((i.id, Some(tool)))
            })
            .collect();
        core.agent_accounts.adopt(running);
        core
    }

    /// F4: read `keybindings.json` from the settings root (with `Features::keybindings`; else,
    /// or with no root, nothing changes). True when the effective table changed.
    pub fn load_keymap(&mut self) -> bool {
        let Some(root) = self
            .settings_root
            .as_ref()
            .filter(|_| self.features.keybindings)
        else {
            return false;
        };
        let keymap = Keymap::load(root);
        for w in keymap.warnings() {
            eprintln!("22nd: {}: {w}", crate::keybindings::FILE);
        }
        let changed = *self.keymap != keymap;
        self.keymap = Arc::new(keymap);
        self.refresh_edit_keys();
        changed
    }

    /// G1: every terminal types the text-editing chords the features and keymap allow.
    fn refresh_edit_keys(&mut self) {
        let keys = EditKeys::effective(self.features, &self.keymap);
        for st in self.terminals.values_mut() {
            st.edit_keys = keys.clone();
        }
    }

    /// Turn the Rex-adopt behaviours in `f` on (the gpui app, once at start).
    pub fn set_features(&mut self, f: Features) {
        if f.osc_notices && !self.features.osc_notices {
            // Notices raised while they were off are not announced now (`poll_program`, which
            // takes them, may not have run: it needs `program_status` or `osc_notices`).
            self.scoped.take_notices();
        }
        let quick_on = f.quick_terminal && !self.features.quick_terminal;
        self.features = f;
        if quick_on {
            // F5: a quick session already listed is never a tab (`take_quick`).
            let infos = std::mem::take(&mut self.infos);
            let rest = self.take_quick(infos.into_values().collect());
            self.infos = rest.into_iter().map(|s| (s.id, s)).collect();
        }
        self.refresh_edit_keys();
        // G7: the Activity mode ends with its feature.
        if !f.activity {
            self.leave_activity();
        }
        // The glue follows (N2: the per-state matrix with `program_status`).
        self.notify.set_features(&f);
        self.start_agent_hooks();
    }

    /// Variables every spawned session gets for the features that are on (none with
    /// [`Features::NONE`]); appended to the shell's env at spawn. S3 adds
    /// `TWENTY2ND_SHELL_MARKS`, S9 `TWENTY2ND_AGENT_HOOKS` only: the hook socket and token are
    /// the daemon's (issued per session at spawn when this variable or `TWENTY2ND_CODEX_HOOK`
    /// is in the spawn env, S7) and inherited untouched by the shim and the agent (plan ruling
    /// 2026-12-07, hook transport); never set here.
    pub fn feature_env(&self) -> Vec<(String, String)> {
        let mut env = Vec::new();
        if self.features.shell_marks {
            env.push(("TWENTY2ND_SHELL_MARKS".to_owned(), "1".to_owned()));
        }
        if let Some(file) = self.agent_hooks_file() {
            env.push(("TWENTY2ND_AGENT_HOOKS".to_owned(), file));
        }
        env
    }

    /// `<root>/agent-hooks/claude-settings.json` of the accounts home (where the shims are)
    /// when `Features::agent_hooks` is on; `None` without accounts or with a root that is not
    /// UTF-8 (the shim compares the path byte for byte). The shim checks the file is there.
    #[cfg(unix)]
    fn agent_hooks_file(&self) -> Option<String> {
        if !self.features.agent_hooks {
            return None;
        }
        let home = self.accounts.source().home()?;
        let file = twenty2nd_accounts::hooks::claude_settings_path(home.layout());
        file.to_str().map(str::to_owned)
    }

    /// Windows: no shims yet (W3), so no hook file.
    #[cfg(windows)]
    fn agent_hooks_file(&self) -> Option<String> {
        None
    }

    /// With `Features::agent_hooks` and accounts: write the hook files for the daemon binary
    /// beside this app (`22nd-daemon hook …`) on the accounts job thread. Once per run; does
    /// nothing when the daemon binary is not there (tests, a broken bundle).
    pub(crate) fn start_agent_hooks(&mut self) {
        #[cfg(unix)]
        if self.features.agent_hooks {
            if let Some(exe) = crate::daemon::wiring::daemon_exe()
                .ok()
                .filter(|p| p.is_file())
            {
                self.accounts.install_agent_hooks(exe);
            }
        }
    }

    /// Terminals open in this view (live or starting): what quitting closes when they run
    /// in the app process.
    pub fn terminal_count(&self) -> usize {
        let listed = self.infos.values().filter(|i| i.exit.is_none()).count();
        let fresh = self
            .fresh_spawns
            .iter()
            .filter(|id| !self.infos.contains_key(id))
            .count();
        listed + fresh + self.pending_spawns.len() + self.quick_live()
    }

    /// Where the daemon epoch comes from, and how to scope the backend to one (default: a
    /// constant and the backend itself, as for in-process sessions).
    pub fn set_epoch_source(&mut self, f: EpochFn, scope: ScopeFn) {
        self.scope_fn = scope;
        self.epoch_fn = f;
        let e = (self.epoch_fn)();
        self.set_epoch(e);
        if let Some(e) = e {
            self.bind_layout(e);
        }
    }

    /// Match the saved layout to the live sessions, now that the daemon's epoch is `e`. Saved
    /// ids are trusted only when the layout was saved under the same epoch: a different (or
    /// unrecorded) epoch means another daemon lineage, whose equal ids name other sessions,
    /// so the saved panes are dropped and the tabs rebuilt from the live sessions' tags.
    pub(crate) fn bind_layout(&mut self, e: u64) {
        if self.features.rebuild_layout {
            self.rebuild_on_bind(e);
        }
        let before = self.layout.clone();
        if self.layout.epoch != Some(e) {
            layout::reconcile(&mut self.layout, &[]);
        }
        self.layout.epoch = Some(e);
        let sessions: Vec<SessionInfo> = self.infos.values().cloned().collect();
        layout::reconcile(&mut self.layout, &sessions);
        self.bound = true;
        if self.layout != before {
            self.mark_changed();
        }
    }

    /// The view now believes in epoch `e`: session commands are scoped to it.
    pub(crate) fn set_epoch(&mut self, e: Option<u64>) {
        if self.epoch != e {
            // Ids name other sessions in another epoch.
            self.details.clear();
            self.details_poll = None;
        }
        self.epoch = e;
        self.scoped = match e {
            Some(e) => (self.scope_fn)(e),
            None => Arc::clone(&self.backend),
        };
    }

    pub fn set_banner(&mut self, banner: Option<String>) {
        self.banner = banner;
    }

    /// Learn the current epoch; on a change, every session id the view holds is dead. While
    /// the epoch is unknown, returns when to look again.
    pub fn check_epoch(&mut self) -> Option<Duration> {
        match (self.epoch_fn)() {
            None => {
                self.epoch_pending = true;
                // Unknown lineage: no pid or uptime may stay on screen.
                self.details.clear();
                self.details_poll = None;
                return Some(EPOCH_RETRY);
            }
            Some(e) => {
                let changed = self.epoch.is_some_and(|old| old != e);
                if self.epoch != Some(e) {
                    self.set_epoch(Some(e));
                }
                if !self.bound {
                    self.bind_layout(e);
                    return None;
                }
                self.epoch_pending = false;
                if changed {
                    self.on_new_epoch();
                }
            }
        }
        None
    }

    /// A different daemon lineage: its sessions are not ours, even where ids match. Drop
    /// every pane's session (never detach or kill them: those ids now name other sessions),
    /// reconcile, and give the selected worktree a fresh shell.
    pub(crate) fn on_new_epoch(&mut self) {
        self.terminals.clear();
        self.attached.clear();
        self.infos.clear();
        self.details.clear();
        self.details_poll = None;
        self.sessions_poll = None;
        // Shells still starting may land in either lineage; the next poll adopts any that
        // exists in the new one as an orphan tab.
        self.pending_spawns.clear();
        self.fresh_spawns.clear();
        self.typing.clear();
        self.resume_typing.clear();
        // Kills under the old epoch: whatever they report is about another lineage.
        self.closing.clear();
        // Another lineage reuses ids: no launch record may carry over to a new session.
        self.agent_accounts = Default::default();
        // Nor what notifications knew of them (the agent each last ran: G43).
        self.notify.forget_sessions();
        // Nor may a muted tab (E2): a rebuilt layout comes back unmuted.
        self.program.muted.clear();
        // Nor the Quick Terminal's session (F5): a fresh one starts when it shows.
        self.forget_quick();
        self.sessions_gen += 1;
        // Closed items of the old lineage cannot be reopened (R5).
        if self.features.undo_close {
            self.undo_on_new_epoch();
        }
        if self.features.rebuild_layout && self.rebuild_on_new_epoch() {
            return;
        }
        layout::reconcile(&mut self.layout, &[]);
        self.layout.epoch = self.epoch;
        self.mark_changed();
        self.infos_at = None;
        self.message = Some("the daemon restarted: earlier terminals are gone".to_owned());
        if let Some(sel) = self.layout.selected.clone() {
            if self.snapshot.find(&sel).is_some() {
                self.new_tab();
            }
        }
    }

    pub fn start_refresh(&mut self) {
        let ws = Arc::clone(&self.ws);
        self.refreshing = Some(self.jobs.spawn(move || load_snapshot(&*ws)));
        self.last_refresh = Some(Instant::now());
    }

    pub fn mark_changed(&mut self) {
        self.changed_at = Some(Instant::now());
    }

    /// A tab zoomed on a pane whose session exits while zoomed shows its split again. A pane
    /// that had already exited can be zoomed (to read its output) and stays so.
    pub fn clear_exited_zooms(&mut self) {
        let infos = &self.infos;
        let was_alive = &self.zoomed_alive;
        let mut alive = BTreeSet::new();
        for wt in self.layout.worktrees.values_mut() {
            for tab in wt.tabs_mut() {
                let Some(zoomed) = tab.zoomed else { continue };
                let Some(session) = tab
                    .leaves()
                    .into_iter()
                    .find(|(p, _)| *p == zoomed)
                    .map(|(_, s)| s)
                else {
                    continue;
                };
                match infos.get(&session).map(|i| i.exit.is_some()) {
                    Some(false) => {
                        alive.insert(session);
                    }
                    Some(true) if was_alive.contains(&session) => tab.zoomed = None,
                    _ => {}
                }
            }
        }
        self.zoomed_alive = alive;
    }

    /// Save `layout.json` once a change has rested for `SAVE_DEBOUNCE`; until then, returns
    /// when it is due.
    pub fn maybe_save(&mut self, now: Instant) -> Option<Duration> {
        if let Some(at) = self.changed_at {
            let due = at + SAVE_DEBOUNCE;
            if now >= due {
                self.save_now();
            } else {
                return Some(due - now);
            }
        }
        None
    }

    pub fn save_now(&mut self) {
        if self.rebuild.holds_save() {
            return;
        }
        if let Err(e) = layout::save(&self.layout_path, &self.layout) {
            eprintln!("22nd: saving layout failed: {e}");
        }
        self.changed_at = None;
    }

    pub fn poll_jobs(&mut self) {
        if let Some(h) = &mut self.refreshing {
            if let Some(snapshot) = h.try_take() {
                self.snapshot = snapshot;
                self.refreshing = None;
                if let Some(path) = self.pending_select.take() {
                    self.select(&path);
                }
                let gone = self.layout.selected.as_ref().is_some_and(|s| {
                    self.snapshot.find(s).is_none() && !self.layout.worktrees.contains_key(s)
                });
                if self.started && (self.layout.selected.is_none() || gone) {
                    // Rex tabs: the tab viewed before, else the first worktree as today.
                    let lost = self.rex_watch.as_ref().map(|w| w.worktree.clone());
                    if !(self.features.rex_tabs && self.fall_back(lost.as_deref())) {
                        self.initial_selection();
                    }
                }
            }
        }
        if let Some(h) = &mut self.removing {
            if let Some(result) = h.try_take() {
                self.removing = None;
                if let Err(e) = result {
                    self.message = Some(e.to_string());
                }
                self.start_refresh();
            }
        }
    }

    /// Feed every session's agent status to the tracker (it latches Done on unwatched panes)
    /// and forget sessions that are gone. `focused` is the watched session: the one with
    /// keyboard focus, not behind CHANGES, in a focused window (the frontend decides). `now`
    /// must come from [`WorkspaceCore::clock`] (what [`Self::tick`] passes), the clock
    /// [`Self::run_age`] is given too. (The egui app, which does not call `tick`, feeds both
    /// egui's time instead: one clock for the two is what matters.)
    pub fn update_pane_statuses(&mut self, focused: Option<SessionId>, now: f64) {
        let mut next = HashMap::with_capacity(self.infos.len());
        for (id, info) in &self.infos {
            let status = self
                .pane_tracker
                .update(*id, &info.status, Some(*id) == focused);
            next.insert(*id, status);
        }
        for id in self.pane_statuses.keys() {
            if !next.contains_key(id) {
                self.pane_tracker.forget(*id);
            }
        }
        if self.features.program_status {
            self.apply_program_statuses(&mut next, focused, now);
        }
        for (id, s) in &next {
            if *s == PaneStatus::Running {
                self.run_since.entry(*id).or_insert(now);
            }
        }
        self.run_since.retain(|id, _| {
            matches!(
                next.get(id),
                Some(PaneStatus::Running | PaneStatus::Waiting)
            )
        });
        self.pane_statuses = next;
    }

    /// The worktree's status: the most urgent of its sessions'.
    pub fn status_of(&self, wt: &Path) -> PaneStatus {
        let tag = tag_of(wt);
        pane_status::most_urgent(
            self.infos
                .values()
                .filter(|i| i.tag == tag)
                .filter_map(|i| self.pane_statuses.get(&i.id).copied()),
        )
    }

    /// How long `session`'s run has gone (seconds), for `running · 4m`: since its foreground
    /// process started when its detail is known, else since the run was first seen. `now`
    /// must come from [`WorkspaceCore::clock`]: the run start it is measured against was
    /// stamped by [`Self::update_pane_statuses`] on that clock. `now_unix` is the wall clock.
    pub fn run_age(&self, session: SessionId, now: f64, now_unix: u64) -> Option<f64> {
        match self.details.get(&session) {
            Some(d) => Some(now_unix.saturating_sub(d.fg_started_unix) as f64),
            None => self.run_since.get(&session).map(|t| (now - t).max(0.0)),
        }
    }

    /// Session `id`'s terminal state, once its pane has been drawn.
    pub fn terminal(&self, id: SessionId) -> Option<&TerminalState> {
        self.terminals.get(&id)
    }

    pub fn terminal_mut(&mut self, id: SessionId) -> Option<&mut TerminalState> {
        self.terminals.get_mut(&id)
    }

    /// Session `id`'s terminal state, made (for `platform`) when its pane is first drawn.
    pub fn terminal_or_insert(&mut self, id: SessionId, platform: Platform) -> &mut TerminalState {
        self.terminals.entry(id).or_insert_with(|| {
            let mut s = TerminalState::new(id);
            s.set_platform(platform);
            s.edit_keys = EditKeys::effective(self.features, &self.keymap);
            s
        })
    }

    /// The first selection (and its shell) once the snapshot is in, the epoch known and the
    /// account shims settled, so the first shell gets them too. Runs once.
    pub fn maybe_start(&mut self) {
        if self.features.rebuild_layout {
            self.run_due_rebuild();
        }
        if self.snapshot.loaded && !self.started && !self.epoch_pending && self.accounts.settled() {
            self.started = true;
            self.initial_selection();
        }
    }

    /// The run clock [`Self::tick`] uses (seconds since this core was made): build `now` for
    /// [`Self::run_age`] with it.
    pub fn clock(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.tick_origin).as_secs_f64()
    }

    /// The sessions that have a terminal state (the frontend keeps a view for each).
    pub fn terminal_ids(&self) -> impl Iterator<Item = SessionId> + '_ {
        self.terminals.keys().copied()
    }

    /// The jobs and polls due at the top of a frame, in the egui frame's order: the epoch,
    /// spawns, kills, typing, then the snapshot and repo jobs. Returns when to run again.
    pub fn tick_jobs(&mut self) -> Option<Duration> {
        let retry = self.check_epoch();
        self.poll_spawns();
        self.poll_closing();
        let typing = soonest(self.poll_typing(), self.poll_resume_typing());
        self.poll_jobs();
        soonest(retry, typing)
    }

    /// The refresh (when due, or on `focus_gained`), the sessions poll, exited zooms and the
    /// details poll, in the egui frame's order. Returns when to run again.
    pub fn tick_sessions(&mut self, now: Instant, focus_gained: bool) -> Option<Duration> {
        if self.refreshing.is_none() && refresh_due(self.last_refresh, now, focus_gained) {
            self.start_refresh();
        }
        let agents = self.poll_sessions(now);
        self.clear_exited_zooms();
        self.poll_details(now);
        soonest(Some(REFRESH_INTERVAL), agents)
    }

    /// Whether the window had the keyboard at the last [`Self::tick`] (true before the
    /// first).
    pub fn window_focused(&self) -> bool {
        self.window_was_focused
    }

    /// One frame's work, in the order the egui frame runs it: [`Self::tick_jobs`], the
    /// accounts ([`Self::poll_accounts`]; the window gaining focus tells them and forces a
    /// refresh), [`Self::tick_sessions`], [`Self::notify_tick`], [`Self::maybe_start`], the
    /// accounts' agent counts, the program reports (`poll_program`),
    /// [`Self::update_pane_statuses`] (the watched session is [`Self::focused_session_now`],
    /// and only while the window is focused), Rex tabs (`tick_rex_tabs`: flatten, selection
    /// fallback), the focus history (`track_focus`) and Undo Close
    /// expiry (`expire_undo`), a finished update check, then the settings and layout saves.
    /// The run clock is [`Self::clock`]. The Rex-adopt steps act only with their `Features`
    /// flag on, and only here: the egui frame never runs them.
    ///
    /// Not run here, because they belong to drawing: the frontend wires them itself.
    /// - [`Self::changes_follow`] while it shows CHANGES (then follow `changes_gen`);
    /// - [`Self::poll_dialog`] before drawing the dialog, [`Self::apply_dialog_outcome`] after;
    /// - [`Self::want_diff`] for the selected worktree while drawing the status line;
    /// - [`Self::launcher_live`] before drawing the launcher (it closes under a dialog);
    /// - [`Self::frame_mut`] after its layout, and [`Self::refresh_prefs`] at the top of a
    ///   frame;
    /// - [`Self::run_shortcut`] (not [`Self::run`]) for key chords: it holds them while the
    ///   epoch is unknown or the launcher is open;
    /// - [`Self::take_reveal`] right after [`Self::sidebar_model`] (the scroll is asked once);
    /// - [`Self::settings_shown`] with the Settings window's state (whether it is a sheet, the
    ///   page it shows), which cancels an accounts band left behind;
    /// - [`Self::popover_opened`] when its ⚙ popover opens (`Effects::toggle_popover`).
    ///
    /// (The egui app does not call `tick`: it runs these steps in place, in this order.)
    pub fn tick(&mut self, now: Instant, window_focused: bool) -> Tick {
        let before: BTreeSet<SessionId> = self.terminals.keys().copied().collect();
        let message = self.message.clone();
        let mut tick = Tick::default();
        tick.wait(self.tick_jobs());
        tick.effects.merge(self.poll_accounts());
        let focus_gained = window_focused && !self.window_was_focused;
        self.window_was_focused = window_focused;
        if focus_gained {
            self.accounts.on_focus_gained();
        }
        tick.wait(self.tick_sessions(now, focus_gained));
        if let Some(at) = self.notify_tick(now, window_focused) {
            tick.wait(Some(at.saturating_duration_since(now)));
        }
        self.maybe_start();
        // F5: a shown Quick Terminal without a shell gets one.
        self.tick_quick();
        self.sync_agent_counts();
        // Each Rex-adopt step runs only with its flag (S8 reports, N3 notices).
        if self.features.program_status || self.features.osc_notices {
            self.poll_program(now, window_focused);
        }
        let clock = self.clock(now);
        let focused = self.focused_session_now().filter(|_| window_focused);
        self.update_pane_statuses(focused, clock);
        // Rex tabs: flatten (sidebar layout) and follow a selected tab that went, before the
        // focus history records where focus is now.
        self.tick_rex_tabs();
        if self.features.focus_history {
            self.track_focus();
        }
        if self.features.undo_close {
            tick.wait(self.expire_undo(now));
        }
        if self.features.folder_picker {
            self.poll_picked_repos();
        }
        self.save_finished_update_check();
        tick.wait(self.maybe_save_settings(now));
        tick.wait(self.maybe_save(now));
        tick.removed = before
            .into_iter()
            .filter(|id| !self.terminals.contains_key(id))
            .collect();
        if self.message != message {
            tick.messages.extend(self.message.clone());
        }
        tick
    }
}

impl Drop for WorkspaceCore {
    /// A layout or settings change still inside its save debounce is on disk for the next
    /// launch (the layout first).
    fn drop(&mut self) {
        if self.changed_at.is_some() {
            self.save_now();
        }
        if self.settings_changed_at.is_some() {
            self.save_settings_now();
        }
    }
}

//! The app window: sidebar, tab bar, split panes, agent info panel and status line.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CursorIcon, Event, Rect, Sense};
use twenty2nd_accounts::{AccountId, AccountsHome, Selection, Tool};
use twenty2nd_client::{
    Backend, BranchSource, ConnectionState, DeletePreview, Repo, RepoKind, Workspace,
    WorkspaceError, Worktree, WorktreeStatus,
};
use twenty2nd_core::daemon::scope::{identity_scope, EpochFn, ScopeFn};
use twenty2nd_proto::{AgentKind, SessionDetail, SessionId, SessionInfo, SpawnSpec};
use twenty2nd_term::Size;

use crate::accounts_panel::{self, AccountsPanel};
use crate::band;
use crate::chrome;
use crate::controls;
use crate::dialogs;
use crate::diff_view::{DiffView, Outcome};
use crate::draw::{self, mono, spans};
use crate::egui_adapt::{ToCore, ToEgui};
use crate::group_view::{self, Drop as TabDrop, GroupGeom};
use crate::groups::{GroupId, Side};
use crate::jobs::{refresh_due, JobHandle, JobPoll, Jobs, REFRESH_INTERVAL};
use crate::launcher::{self, Launcher};
use crate::layout::{self, LayoutFile};
use crate::pane_status::{self, PaneStatus, StatusTracker};
use crate::panes::{Dir, PaneId, Tab, DIVIDER, DIVIDER_HIT};
use crate::quota_popover::QuotaPopover;
use crate::settings::{
    Outline, PaneStyle, Prefs, Settings, SharedSettings, TabBarPosition, Visibility,
};
use crate::settings_window::rows::Rows;
use crate::settings_window::{DaemonRow, DaemonState, Page, PageCx, SettingsWindow};
use crate::shortcuts::{command_for_on, Command, Platform};
use crate::sidebar::{self, RepoRow, SidebarAction, SidebarModel, StatusCounts, WorktreeRow};
use crate::status_line::{self, Notice, StatusModel};
use crate::tabs::{self, TabAction};
use crate::terminal_view::{TermLook, TerminalView};
use crate::theme::{self, t, Scheme};
use crate::theme_store::ThemeStore;
use crate::update_check::{self, UpdateChecker, UpdateState};
use twenty2nd_client::workspace::DiffStat;
use twenty2nd_ui::badge::AgentState as BadgeAgent;
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::tokens::{LAYOUT_PANE_PAD_X, LAYOUT_PANE_PAD_Y};

const PANE_HEAD_H: f32 = twenty2nd_ui::tokens::LAYOUT_PANE_HEADER_HEIGHT;
#[cfg(test)]
const STATUS_H: f32 = twenty2nd_ui::tokens::LAYOUT_STATUS_HEIGHT;
/// The info column's diff stat is re-read after this long.
const DIFF_MAX_AGE: Duration = REFRESH_INTERVAL;
/// Smallest pane a split may create (about 20 columns by 4 rows plus the header).
const MIN_PANE: egui::Vec2 = egui::vec2(180.0, PANE_HEAD_H + 80.0);
/// Smallest tab group a group split may create: a minimum pane under a tab bar.
/// Narrowest a group may be dragged to: its bar keeps `…` and a slice of the active tab.
const MIN_GROUP_W: f32 = 140.0;
/// A group's smallest size: its bar over a minimum pane with the pane gap around it.
const MIN_GROUP: egui::Vec2 = egui::vec2(
    MIN_PANE.x + 2.0 * twenty2nd_ui::tokens::LAYOUT_PANE_GAP,
    group_view::BAR_H + MIN_PANE.y + 2.0 * twenty2nd_ui::tokens::LAYOUT_PANE_GAP,
);

/// A group's smallest size with its tabs at `position`: with a Left / Right column (at most
/// `SIDE_TABS_MAX` of the group) the group is wide enough for a minimum pane beside it
/// (review B4); its column is then over 120 px.
fn min_group(position: TabBarPosition) -> egui::Vec2 {
    match position {
        TabBarPosition::Above | TabBarPosition::Below => MIN_GROUP,
        TabBarPosition::Left | TabBarPosition::Right => egui::vec2(
            MIN_GROUP.x / (1.0 - group_view::SIDE_TABS_MAX),
            MIN_GROUP.y - group_view::BAR_H,
        ),
    }
}

/// Narrowest a group may be dragged to with its tabs at `position`.
fn min_group_w(position: TabBarPosition) -> f32 {
    match position {
        TabBarPosition::Above | TabBarPosition::Below => MIN_GROUP_W,
        TabBarPosition::Left | TabBarPosition::Right => min_group(position).x,
    }
}
const SESSIONS_POLL: Duration = Duration::from_millis(500);
const AGENT_POLL: Duration = Duration::from_secs(1);
/// How often the selected worktree's sessions' foreground detail is refreshed.
const DETAIL_POLL: Duration = Duration::from_secs(1);
/// How long the selection must rest before an open CHANGES view moves to it.
const CHANGES_DEBOUNCE: Duration = Duration::from_millis(200);
const SAVE_DEBOUNCE: Duration = Duration::from_secs(1);
/// How long the settings rest before `settings.json` is written.
pub(crate) const SETTINGS_SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
/// The launcher's inset from the top left of the group's panes when it does not hang from a
/// `+` plate.
const LAUNCHER_INSET: f32 = 12.0;
/// After a failed `settings.json` save, the next try (one wake, not a repaint loop).
const SETTINGS_SAVE_RETRY: Duration = Duration::from_secs(5);

fn lock_settings(settings: &SharedSettings) -> MutexGuard<'_, Settings> {
    settings.lock().unwrap_or_else(|e| e.into_inner())
}
const SPAWN_SIZE: Size = Size { cols: 80, rows: 24 };
/// While the daemon epoch is unknown, look again this often.
const EPOCH_RETRY: Duration = Duration::from_millis(250);

/// One `Backend::detail` round for several sessions.
type Details = Vec<(SessionId, Option<SessionDetail>)>;
/// In-flight [`Details`], tagged with the epoch and `sessions_gen` it was asked under.
type DetailsPoll = ((Option<u64>, u64), JobHandle<Details>);

type SessionsPoll = JobHandle<anyhow::Result<Vec<SessionInfo>>>;

/// Placeholder session ids (a pane whose shell is still starting) count down from here;
/// real ids from a daemon never get this high.
const PROVISIONAL_BASE: SessionId = 1 << 62;

/// Delete refused because a shell for the worktree is still being started by the daemon.
const STARTING_NOTE: &str = "a terminal is still starting; press Delete again";

/// True for a placeholder id given to a pane before its shell exists.
pub fn is_provisional(id: SessionId) -> bool {
    id >= PROVISIONAL_BASE
}

/// A shell being started on `session_jobs`; its pane shows `placeholder` meanwhile.
struct PendingSpawn {
    placeholder: SessionId,
    epoch: Option<u64>,
    /// Tag (worktree) the session is spawned with: a delete of it waits for the spawn.
    tag: String,
    /// The pane was closed before the shell came up: stop the shell when it does.
    cancelled: bool,
    job: SpawnJob,
}

/// What starts a session: a spawn and maybe writes, run on `session_jobs`.
type StartFn = Box<dyn FnOnce(&dyn Backend) -> anyhow::Result<Spawned> + Send>;

enum SpawnJob {
    /// Waiting for the account shims to install, so the shell gets the env it must keep for
    /// life (success: shims; failure: plain shell).
    Queued(StartFn),
    Running(JobHandle<anyhow::Result<Spawned>>),
}

/// A line to type into a new shell, and the agent and account it starts.
type Typed = (Vec<u8>, Tool, crate::session_accounts::Launched);

/// A started session, and what to type into it once its shell has printed something.
pub struct Spawned {
    pub id: SessionId,
    pub type_when_ready: Option<Vec<u8>>,
    /// An agent this view started on purpose and the account it was started with, so the
    /// status line shows that account whatever the picker says later.
    pub launch: Option<(Tool, crate::session_accounts::Launched)>,
}

/// Input waiting for a new shell's first output (its prompt), so it is neither echoed
/// before the prompt nor swallowed by the rc files.
struct PendingTyping {
    id: SessionId,
    bytes: Vec<u8>,
    /// Type anyway after this (a prompt that prints nothing we can see).
    deadline: Instant,
}

/// How long a login command waits for the new shell's prompt before it is typed anyway.
const TYPE_WAIT: Duration = Duration::from_secs(3);

/// The shell has printed something (the screen is not blank any more).
fn has_output(screen: &twenty2nd_term::Screen) -> bool {
    screen.cells.iter().any(|c| c.ch != ' ')
}

/// A session being killed off the UI thread (a daemon kill waits for its acknowledgement);
/// its pane stays until the kill is confirmed.
struct Closing {
    id: SessionId,
    epoch: Option<u64>,
    job: JobHandle<anyhow::Result<()>>,
}

/// Stopping a worktree's terminals before deleting it; returns the sessions stopped.
type StopJob = JobHandle<Result<Vec<SessionId>, String>>;

/// Open a login shell in `cwd` (shim env included) for logging an account in, and return it
/// with the line to type into it once its prompt shows, so the owner sees exactly what runs:
/// `TWENTY2ND_CLAUDE_ACCOUNT=<id> claude auth login` or
/// `TWENTY2ND_CODEX_ACCOUNT=<id> codex login`. Blocking (spawn is a daemon round trip): run
/// it on a job thread. The caller shows the session as a new, focused tab.
pub fn login_in_new_tab(
    backend: &dyn Backend,
    accounts: &AccountsHome,
    user_path: Option<&OsStr>,
    tool: Tool,
    account: &AccountId,
    cwd: &Path,
    tag: &str,
) -> anyhow::Result<Spawned> {
    let spec = SpawnSpec {
        command: crate::wiring::shell_spec(cwd, Some(accounts), user_path),
        tag: tag.to_owned(),
    };
    let id = backend.spawn(spec, SPAWN_SIZE)?;
    let line = format!("{}\r", accounts.login_command(tool, account));
    Ok(Spawned {
        id,
        type_when_ready: Some(line.into_bytes()),
        launch: None,
    })
}

/// Repos, worktrees and their status as last read from the `Workspace`.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub loaded: bool,
    pub repos: Vec<RepoSnap>,
}

#[derive(Debug, Clone)]
pub struct RepoSnap {
    pub repo: Repo,
    pub worktrees: Vec<WorktreeSnap>,
    pub error: Option<String>,
    /// Main language from marker files (read on the job thread).
    pub lang: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct WorktreeSnap {
    pub worktree: Worktree,
    pub status: Option<WorktreeStatus>,
}

/// Read everything the sidebar shows. Runs on the job thread (git may block).
pub fn load_snapshot(ws: &dyn Workspace) -> Snapshot {
    let repos = ws
        .repos()
        .into_iter()
        .map(|repo| match ws.worktrees(&repo.root) {
            Ok(wts) => RepoSnap {
                lang: sidebar::repo_language(&repo.root),
                worktrees: wts
                    .into_iter()
                    .map(|w| WorktreeSnap {
                        status: (repo.kind == RepoKind::Git)
                            .then(|| ws.status(&w.path).ok())
                            .flatten(),
                        worktree: w,
                    })
                    .collect(),
                repo,
                error: None,
            },
            Err(e) => RepoSnap {
                lang: None,
                worktrees: Vec::new(),
                error: Some(e.to_string()),
                repo,
            },
        })
        .collect();
    Snapshot {
        loaded: true,
        repos,
    }
}

impl Snapshot {
    /// The repo and worktree at `path`, if known.
    pub fn find(&self, path: &Path) -> Option<(&RepoSnap, &WorktreeSnap)> {
        self.repos.iter().find_map(|r| {
            r.worktrees
                .iter()
                .find(|w| w.worktree.path == path)
                .map(|w| (r, w))
        })
    }
}

/// Session tag for a worktree path.
pub fn tag_of(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `path` with `$HOME` replaced by `~`.
pub fn tilde(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home.filter(|h| !h.as_os_str().is_empty()) {
        if let Ok(rest) = path.strip_prefix(home) {
            return if rest.as_os_str().is_empty() {
                "~".to_owned()
            } else {
                format!("~/{}", rest.display())
            };
        }
    }
    path.display().to_string()
}

/// Deepest directory containing every path's parent.
pub fn common_parent<'a>(paths: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    let mut common: Option<PathBuf> = None;
    for p in paths {
        let parent = p.parent().unwrap_or(p).to_path_buf();
        common = Some(match common {
            None => parent,
            Some(c) => {
                let mut out = PathBuf::new();
                for (a, b) in c.components().zip(parent.components()) {
                    if a != b {
                        break;
                    }
                    out.push(a.as_os_str());
                }
                out
            }
        });
    }
    common.filter(|c| !c.as_os_str().is_empty())
}

type WsResult<T> = Result<T, WorkspaceError>;

/// The modal dialog on screen, if any. Workspace calls run on the job thread.
enum Dialog {
    AddRepo {
        /// Focus the field on the first frame.
        fresh: bool,
        input: String,
        error: Option<String>,
        busy: Option<JobHandle<WsResult<Repo>>>,
    },
    NewWorktree {
        fresh: bool,
        repo: PathBuf,
        repo_name: String,
        existing: bool,
        name: String,
        base: String,
        filter: String,
        branches: Option<WsResult<Vec<String>>>,
        loading: Option<JobHandle<WsResult<Vec<String>>>>,
        error: Option<String>,
        busy: Option<JobHandle<WsResult<Worktree>>>,
    },
    Delete {
        repo: PathBuf,
        worktree: PathBuf,
        terminals: usize,
        preview: Option<WsResult<DeletePreview>>,
        loading: Option<JobHandle<WsResult<DeletePreview>>>,
        /// Fresh preview taken after Delete was pressed, compared with the one shown.
        verifying: Option<JobHandle<WsResult<DeletePreview>>>,
        /// Terminals of the worktree being stopped (off the UI thread) before git runs, under
        /// the epoch their ids belong to.
        stopping: Option<(Option<u64>, StopJob)>,
        /// The worktree changed after the preview: shown above the buttons, Delete stays on.
        note: Option<String>,
        error: Option<String>,
        busy: Option<JobHandle<WsResult<()>>>,
    },
    Close {
        /// What was asked to close, by identity: the panes of the tab (or the one pane) when
        /// the band opened, so a layout that shifts meanwhile cannot redirect the Enter. A
        /// pane keeps its id when its starting shell gets a real session, so panes, not
        /// session ids, are what is remembered.
        panes: Vec<PaneId>,
        /// A whole tab (false: one pane); only the caption and button differ.
        tab: bool,
        /// The daemon epoch those session ids belong to.
        epoch: Option<u64>,
        /// Agents among them when it opened: more at confirm asks again.
        agents: usize,
    },
}

/// What a dialog asks the view to do after drawing it.
enum DialogOutcome {
    Keep,
    Cancel,
    /// Repo added or worktree created: refresh, then select this path.
    Created(PathBuf),
    DeleteConfirmed,
    /// A fresh preview matches the one the user confirmed: stop its terminals and delete.
    DeleteVerified,
    /// The worktree's terminals are stopped: forget its layout and run git.
    TerminalsStopped(Vec<SessionId>),
    Deleted,
    CloseConfirmed,
}

#[path = "notify_glue.rs"]
pub mod notify_glue;

pub struct WorkspaceView {
    /// Whose shortcut table applies (always `Platform::CURRENT` outside tests, which pin the
    /// Mac so their Cmd chords mean the same on any host).
    platform: Platform,
    /// `settings.json`, shared with the Settings window; read once per frame into `prefs`.
    settings: SharedSettings,
    /// Where `settings.json` is saved; `None` until `set_settings` (nothing is written).
    settings_root: Option<PathBuf>,
    /// The settings as of the top of this frame (scheme resolved through `scheme_override`).
    prefs: Prefs,
    /// Applies the chosen app icon once per change (never once per frame).
    icon_sync: crate::app_icon::IconSync,
    /// Glass shows this frame (the window clears to transparent over the blur): the sidebar
    /// and title row take the translucent tint, the pane region an opaque fill. Set by `App`.
    glass: bool,
    /// `TWENTY2ND_SCHEME` when set: it beats the saved scheme. Tests clear it.
    scheme_override: Option<Scheme>,
    /// When a settings change started the save debounce.
    settings_changed_at: Option<Instant>,
    backend: Arc<dyn Backend>,
    ws: Arc<dyn Workspace>,
    jobs: Jobs,
    layout: LayoutFile,
    layout_path: PathBuf,
    changed_at: Option<Instant>,
    snapshot: Snapshot,
    refreshing: Option<JobHandle<Snapshot>>,
    last_refresh: Option<Instant>,
    infos: BTreeMap<SessionId, SessionInfo>,
    infos_at: Option<Instant>,
    views: HashMap<SessionId, TerminalView>,
    attached: BTreeSet<SessionId>,
    /// Pane area of the last frame, used to check splits.
    panes_area: Rect,
    /// The main column (tab bars and panes) of the last frame, which the groups divide.
    groups_area: Rect,
    /// Each group's body (beside its bar) in the last frame.
    group_bodies: Vec<(GroupId, Rect)>,
    /// Each group's tab bar in the last frame (`Rect::NOTHING` while the bars are hidden).
    group_bars: Vec<(GroupId, Rect)>,
    /// The window frame as last drawn (its title strip follows the tab bar settings).
    frame: chrome::FrameLayout,
    /// Each group's pane area (its body inside the gap) in the last frame, used to check
    /// in-tab splits.
    pane_areas: Vec<(GroupId, Rect)>,
    /// Last error worth showing, in the status line.
    message: Option<String>,
    shell: String,
    home: Option<PathBuf>,
    /// The first worktree selection after the snapshot loads also opens its shell.
    started: bool,
    dialog: Option<Dialog>,
    /// Select this worktree once the next snapshot arrives (after create or add).
    pending_select: Option<PathBuf>,
    /// Unregistering a repo, then refreshing.
    removing: Option<JobHandle<WsResult<()>>>,
    /// The selection moved by keyboard: scroll the sidebar to it on the next draw.
    reveal_selected: bool,
    /// Per-session Done latches for the status marks; updated every frame.
    pane_tracker: StatusTracker,
    /// Each session's status mark as of this frame.
    pane_statuses: HashMap<SessionId, PaneStatus>,
    /// When (egui time, seconds) each running agent's current run started, as first seen:
    /// the pane header's `running · 4m`. Kept while it asks for you mid-run.
    run_since: HashMap<SessionId, f64>,
    /// Zoomed panes' sessions seen alive last frame: one of them exiting clears its zoom.
    zoomed_alive: BTreeSet<SessionId>,
    epoch_fn: EpochFn,
    scope_fn: ScopeFn,
    /// `backend` scoped to `epoch`: every command naming a session id goes through it.
    scoped: Arc<dyn Backend>,
    /// Epoch the layout's session ids belong to.
    epoch: Option<u64>,
    /// The saved layout has been matched to the live sessions under a known epoch.
    bound: bool,
    /// The epoch is unknown right now: no session id may be used (it could name a session
    /// of a new daemon), so terminals, commands and spawns wait.
    epoch_pending: bool,
    /// `Backend::sessions` runs here, off the UI thread.
    session_jobs: Jobs,
    /// In-flight session list, tagged with the epoch and `sessions_gen` it was asked under.
    sessions_poll: Option<((Option<u64>, u64), SessionsPoll)>,
    /// Bumped whenever this view spawns, kills or forgets sessions, so an older list cannot
    /// undo it.
    sessions_gen: u64,
    /// Foreground program, pid and start time per session (`Backend::detail`), refreshed on
    /// `session_jobs` for the selected worktree's sessions; basename only, never argv.
    details: HashMap<SessionId, SessionDetail>,
    /// In-flight detail request, tagged like `sessions_poll`.
    details_poll: Option<DetailsPoll>,
    details_at: Option<Instant>,
    detail_every: Duration,
    /// Persistent one-line warning in the status line (e.g. the daemon is unavailable).
    banner: Option<String>,
    /// Shells being started; their panes show a placeholder id.
    pending_spawns: Vec<PendingSpawn>,
    /// Sessions whose spawn just succeeded: counted by `terminal_count` until a sessions
    /// refresh (which postdates the spawn) lists them, or a confirmed kill drops them. Without
    /// this the count dips to 0 for a frame between leaving `pending_spawns` and the refresh.
    fresh_spawns: BTreeSet<SessionId>,
    next_placeholder: SessionId,
    /// Login commands waiting for their shell's prompt.
    typing: Vec<PendingTyping>,
    /// Kills run here, one after another, so a slow or refused kill never stalls a frame,
    /// a spawn or the sessions poll.
    kill_jobs: Jobs,
    closing: Vec<Closing>,
    type_wait: Duration,
    /// Claude/Codex accounts: the shell env every spawn gets, and the picker.
    accounts: AccountsPanel,
    /// Diff stat of a worktree with a visible agent info column, and when it was read.
    diff: Option<(PathBuf, Instant, Option<DiffStat>)>,
    diff_job: Option<JobHandle<(PathBuf, Option<DiffStat>)>>,
    /// The CHANGES view over the main column, while open.
    changes: Option<DiffView>,
    /// The one worker every CHANGES view reads git on (made on first use).
    changes_jobs: Option<Jobs>,
    /// The worktree CHANGES should move to, and since when: it retargets once the selection
    /// has rested for `CHANGES_DEBOUNCE` (stepping through worktrees reads no git).
    changes_retarget: Option<(PathBuf, Instant)>,
    /// Views opened so far (tests count them).
    changes_opens: u64,
    /// The account each running agent was launched with (the status line shows it).
    agent_accounts: crate::session_accounts::AgentAccounts,
    /// Notifications and keep-awake (inert until `set_notify`).
    notify: notify_glue::NotifyGlue,
    /// The quick-open launcher, while open.
    launcher: Option<Launcher>,
    /// The ⚙ popover (accounts and quota).
    popover: QuotaPopover,
    /// The group whose `+` it hangs under.
    launcher_group: Option<GroupId>,
    /// The Settings window (drawn last in `ui`, while open).
    settings_window: SettingsWindow,
    /// The update check (General's card, the ⚙ badge and popover row).
    updates: UpdateChecker,
    /// The terminals run in this process (no daemon): the Settings daemon row says so.
    in_process: bool,
    ctx: egui::Context,
}

impl WorkspaceView {
    pub fn new(
        ctx: &egui::Context,
        backend: Arc<dyn Backend>,
        ws: Arc<dyn Workspace>,
        layout_path: PathBuf,
        reopen: bool,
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
        let mut view = WorkspaceView {
            platform: Platform::CURRENT,
            settings: Arc::new(Mutex::new(Settings::default())),
            settings_root: None,
            prefs: Prefs::default(),
            icon_sync: crate::app_icon::IconSync::default(),
            glass: false,
            scheme_override: theme::scheme_override(),
            settings_changed_at: None,
            backend,
            ws,
            jobs: Jobs::new(crate::egui_adapt::waker(ctx)),
            layout,
            layout_path,
            changed_at: None,
            snapshot: Snapshot::default(),
            refreshing: None,
            last_refresh: None,
            infos: sessions.into_iter().map(|s| (s.id, s)).collect(),
            infos_at: None,
            views: HashMap::new(),
            attached: BTreeSet::new(),
            panes_area: Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)),
            groups_area: Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 636.0)),
            group_bodies: Vec::new(),
            group_bars: Vec::new(),
            frame: chrome::frame_layout(Rect::ZERO, Platform::CURRENT, false),
            pane_areas: Vec::new(),
            message: None,
            shell,
            home: std::env::var_os("HOME").map(PathBuf::from),
            started: false,
            dialog: None,
            pending_select: None,
            removing: None,
            reveal_selected: false,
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
            session_jobs: Jobs::new(crate::egui_adapt::waker(ctx)),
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
            kill_jobs: Jobs::new(crate::egui_adapt::waker(ctx)),
            closing: Vec::new(),
            type_wait: TYPE_WAIT,
            accounts: AccountsPanel::disabled(),
            diff: None,
            diff_job: None,
            changes: None,
            changes_jobs: None,
            changes_retarget: None,
            changes_opens: 0,
            agent_accounts: Default::default(),
            notify: notify_glue::NotifyGlue::inert(),
            launcher: None,
            popover: QuotaPopover::default(),
            launcher_group: None,
            settings_window: SettingsWindow::new(),
            // No network until the app hands over the real source (`set_updates`).
            updates: UpdateChecker::new(Arc::new(update_check::NoSource)),
            in_process: false,
            ctx: ctx.clone(),
        };
        // Screenshots and `scripts/measure-rss.sh`: Settings open from the first frame.
        if std::env::var_os("TWENTY2ND_OPEN_SETTINGS").is_some_and(|v| v == "1") {
            view.settings_window.open_at_launch();
        }
        view.start_refresh();
        // Agents already running were launched before this run: their account is unknown.
        let running: Vec<(SessionId, Option<Tool>)> = view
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
        view.agent_accounts.adopt(running);
        view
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
        listed + fresh + self.pending_spawns.len()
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
    fn bind_layout(&mut self, e: u64) {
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
    fn set_epoch(&mut self, e: Option<u64>) {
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

    /// Accounts for this run (default: none, shells are plain login shells).
    pub fn set_accounts(&mut self, accounts: AccountsPanel) {
        self.accounts = accounts;
    }

    /// Learn the current epoch; on a change, every session id the view holds is dead.
    fn check_epoch(&mut self, ctx: &egui::Context) {
        match (self.epoch_fn)() {
            None => {
                self.epoch_pending = true;
                // Unknown lineage: no pid or uptime may stay on screen.
                self.details.clear();
                self.details_poll = None;
                ctx.request_repaint_after(EPOCH_RETRY);
            }
            Some(e) => {
                let changed = self.epoch.is_some_and(|old| old != e);
                if self.epoch != Some(e) {
                    self.set_epoch(Some(e));
                }
                if !self.bound {
                    self.bind_layout(e);
                    return;
                }
                self.epoch_pending = false;
                if changed {
                    self.on_new_epoch();
                }
            }
        }
    }

    /// A different daemon lineage: its sessions are not ours, even where ids match. Drop
    /// every pane's session (never detach or kill them: those ids now name other sessions),
    /// reconcile, and give the selected worktree a fresh shell.
    fn on_new_epoch(&mut self) {
        self.views.clear();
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
        // Kills under the old epoch: whatever they report is about another lineage.
        self.closing.clear();
        // Another lineage reuses ids: no launch record may carry over to a new session.
        self.agent_accounts = Default::default();
        self.sessions_gen += 1;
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

    fn start_refresh(&mut self) {
        let ws = Arc::clone(&self.ws);
        self.refreshing = Some(self.jobs.spawn(move || load_snapshot(&*ws)));
        self.last_refresh = Some(Instant::now());
    }

    fn mark_changed(&mut self) {
        self.changed_at = Some(Instant::now());
    }

    /// The sidebar is hidden (saved in `layout.json`).
    pub fn sidebar_hidden(&self) -> bool {
        self.layout.sidebar_hidden
    }

    /// A tab zoomed on a pane whose session exits while zoomed shows its split again. A pane
    /// that had already exited can be zoomed (to read its output) and stays so.
    fn clear_exited_zooms(&mut self) {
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

    /// Use `settings` (loaded from `root/settings.json`) from the next frame on.
    pub fn set_settings(&mut self, settings: SharedSettings, root: PathBuf) {
        self.settings = settings;
        self.settings_root = Some(root);
    }

    /// Use `updates` (the app's checker over `curl`; tests pass a fake source).
    pub fn set_updates(&mut self, updates: UpdateChecker) {
        self.updates = updates;
    }

    /// At launch, after `set_settings`: run the check when automatic checks are on and one is
    /// due, else show the stored result without a request (only a result for the chosen
    /// channel counts).
    pub fn start_update_check(&mut self, now_unix: u64) {
        let (auto, channel, last) = {
            let s = lock_settings(&self.settings);
            (
                s.auto_update_check,
                s.update_channel,
                s.last_update_check.clone(),
            )
        };
        match update_check::launch_action(auto, last.as_ref(), channel, now_unix) {
            update_check::LaunchAction::Check => {
                let ctx = self.ctx.clone();
                self.updates.check(channel, now_unix, move || {
                    ctx.request_repaint_of(egui::ViewportId::ROOT)
                });
            }
            update_check::LaunchAction::Restore => {
                self.updates.restore_for(last.as_ref(), channel);
            }
        }
    }

    /// A finished check goes into `settings.json` (once, never a failure).
    fn save_finished_update_check(&mut self) {
        if let Some(done) = self.updates.take_finished() {
            lock_settings(&self.settings).last_update_check = Some(done);
            self.settings_changed();
        }
    }

    /// The terminals run in this process (`--in-process`, Windows today).
    pub fn set_in_process(&mut self, in_process: bool) {
        self.in_process = in_process;
    }

    /// The Settings window's daemon row.
    pub fn daemon_row(&self) -> DaemonRow {
        let state = if self.epoch_pending {
            DaemonState::Reconnecting
        } else if self.in_process {
            DaemonState::InProcess
        } else {
            DaemonState::Running
        };
        DaemonRow {
            state,
            terminals: self.terminal_count(),
        }
    }

    /// A setting changed: save `settings.json` after `SETTINGS_SAVE_DEBOUNCE` of quiet.
    pub(crate) fn settings_changed(&mut self) {
        self.settings_changed_at = Some(Instant::now());
    }

    fn save_settings_now(&mut self) {
        self.settings_changed_at = None;
        let Some(root) = &self.settings_root else {
            return;
        };
        let settings = lock_settings(&self.settings).clone();
        if settings.unreadable {
            // The owner's file could not be read at launch: these are defaults, and writing
            // them would replace it (review A1).
            return;
        }
        if let Err(e) = settings.save(root) {
            eprintln!("22nd: saving settings failed: {e}; trying again shortly");
            // Due again `SETTINGS_SAVE_RETRY` from now (review A8).
            self.settings_changed_at =
                Some(Instant::now() + SETTINGS_SAVE_RETRY - SETTINGS_SAVE_DEBOUNCE);
        }
    }

    fn save_now(&mut self) {
        if let Err(e) = layout::save(&self.layout_path, &self.layout) {
            eprintln!("22nd: saving layout failed: {e}");
        }
        self.changed_at = None;
    }

    /// Draw the frame for Glass (`on`: the window clears to transparent this frame) or
    /// Classic.
    pub fn set_glass(&mut self, on: bool) {
        self.glass = on;
    }

    /// The owner chose Glass (as of the last frame's settings; `App` gates it on support).
    pub fn glass_wanted(&self) -> bool {
        self.prefs.interface_style == crate::settings::InterfaceStyle::Glass
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        let ctx = ui.ctx().clone();
        self.prefs = lock_settings(&self.settings).prefs(self.scheme_override);
        theme::apply_with(&ctx, self.prefs.scheme, self.prefs.themes);
        twenty2nd_ui::style::set_glass(&ctx, theme::t(), self.glass);
        let want = crate::app_icon::effective(self.prefs.app_icon, theme::t().dark);
        self.icon_sync
            .sync(&ctx, want, &mut crate::app_icon::PlatformSink);
        fonts::set_ui_text_size(self.prefs.ui_text_size);
        self.check_epoch(&ctx);
        self.poll_spawns();
        self.poll_closing();
        self.poll_typing(&ctx);
        self.poll_jobs();
        self.poll_accounts(&ctx);
        let focus_gained = ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::WindowFocused(true)))
        });
        if focus_gained {
            self.accounts.on_focus_gained();
        }
        if self.refreshing.is_none() && refresh_due(self.last_refresh, now, focus_gained) {
            self.start_refresh();
        }
        ctx.request_repaint_after(REFRESH_INTERVAL);
        self.poll_sessions(now, &ctx);
        self.clear_exited_zooms();
        self.poll_details(now);
        self.notify_tick(&ctx, now);
        // The first shell waits for the account shims (a quick install), so it gets them too.
        if self.snapshot.loaded && !self.started && !self.epoch_pending && self.accounts.settled() {
            self.started = true;
            self.initial_selection();
        }

        // Cmd+Q quits from anywhere, dialog or not.
        if ui.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, Event::Key { key: egui::Key::Q, pressed: true, modifiers, .. } if modifiers.mac_cmd)
            })
        }) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.accounts.set_agent_counts(
            self.agent_accounts.counts(),
            self.agent_accounts.unknown_counts(),
        );
        self.update_pane_statuses(ui.ctx());
        if self.dialog.is_none() && !self.accounts_band_here() {
            // While the launcher is open the shortcuts are still taken (the field and the
            // terminals must not see them): ⌘T / ⌘K close it, the rest do nothing.
            for command in take_commands(ui, self.platform) {
                // Settings and the font size name no session: they work while reconnecting.
                let sessionless = matches!(
                    command,
                    Command::OpenSettings | Command::TermFontBigger | Command::TermFontSmaller
                );
                if self.epoch_pending && !sessionless {
                    continue;
                }
                if self.launcher.is_some() {
                    if command == Command::OpenLauncher {
                        self.launcher = None;
                    }
                    continue;
                }
                self.run(command);
            }
        }

        let hidden = self.sidebar_hidden();
        let strip_h = chrome::title_strip_height(self.prefs.tab_bar_behaviour, hidden);
        let frame = chrome::frame_layout_with(ui.max_rect(), self.platform, hidden, strip_h);
        self.frame = frame;
        chrome::set_glass_opaque(&ctx, self.glass.then_some([frame.main, frame.status]));
        if self.glass {
            // Over the blur: the translucent tint behind the sidebar and title row (Classic
            // shows the opaque clear colour there). The status line stays opaque, and
            // `groups_ui` fills the pane region opaquely.
            let tint = ctx.global_style().visuals.panel_fill;
            ui.painter().rect_filled(ui.max_rect(), 0.0, tint);
            ui.painter().rect_filled(frame.status, 0.0, t().bg);
        }
        if self.platform == Platform::Mac {
            // Windows keeps its native title bar: no second title row.
            if chrome::title_cell(ui, frame.title_cell, hidden) && !self.epoch_pending {
                self.run(Command::ToggleSidebar);
            }
        }
        let side = frame.sidebar;
        let model = self.sidebar_model();
        // A pending reveal is dropped while hidden too (nothing to scroll).
        self.reveal_selected = false;
        if !hidden {
            for action in sidebar::show(ui, side, &model) {
                if !self.epoch_pending {
                    self.sidebar_action(action);
                }
            }
        }
        let panes = frame.main;
        self.panes_area = panes;
        if !self.changes_ui(ui, Rect::from_min_max(frame.tabbar.min, panes.max)) {
            if self.bars_in_title_row() {
                self.groups_ui(ui, frame.tabbar, panes);
            } else {
                // Only the tabs move (spec call 3): the title row keeps its strip.
                self.title_strip_ui(ui, frame.tabbar);
                let top = Rect::from_min_max(panes.min, egui::pos2(panes.max.x, panes.min.y));
                self.groups_ui(ui, top, panes);
            }
        }
        self.status_line(ui, frame.status, &model);
        if !hidden {
            chrome::sidebar_marks(ui.painter(), &frame);
        }
        self.dialog_ui(&ctx);
        self.popover_ui(&ctx, side, &model.quota);
        self.launcher_ui(&ctx);
        self.save_finished_update_check();
        self.maybe_save(now, &ctx);
        self.settings_window_ui(&ctx);
        // The accounts bands belong to the Settings Accounts page (it draws them); leaving
        // the page or closing Settings cancels an open one.
        let accounts_page =
            self.settings_window.is_open() && self.settings_window.page() == Page::Accounts;
        if self.accounts.has_dialog() && !accounts_page {
            self.accounts.cancel_dialog();
        }
    }

    /// An accounts band (add, remove, log out) is open over this window, so it takes the
    /// keyboard. The bands live on the Settings Accounts page: in Settings' own native window
    /// they leave the main window's keys alone; the in-window sheet covers this window.
    fn accounts_band_here(&self) -> bool {
        self.accounts.has_dialog()
            && self.settings_window.host() == crate::settings_window::host::Host::Sheet
    }

    /// The Settings window, last so it draws over everything. A changed setting is saved
    /// after the debounce and applies from the next frame on (asked for now).
    fn settings_window_ui(&mut self, ctx: &egui::Context) {
        if !self.settings_window.is_open() {
            return;
        }
        let daemon = self.daemon_row();
        let shared = Arc::clone(&self.settings);
        let mut settings = lock_settings(&shared);
        let mut rows = Rows::default();
        let data_root = self.settings_root.clone().unwrap_or_default();
        // No root known: no store folder, never a relative `themes/` (review C4).
        let themes = self
            .settings_root
            .as_deref()
            .map_or_else(ThemeStore::none, ThemeStore::new);
        let mut cx = PageCx {
            settings: &mut settings,
            rows: &mut rows,
            accounts: &mut self.accounts,
            notify: &mut self.notify,
            data_root: &data_root,
            platform: self.platform,
            updates: &self.updates,
            themes: &themes,
        };
        let changed = self.settings_window.show(ctx, daemon, &mut cx);
        drop(settings);
        if changed {
            self.settings_changed();
            ctx.request_repaint();
        }
    }

    fn maybe_save(&mut self, now: Instant, ctx: &egui::Context) {
        if let Some(at) = self.settings_changed_at {
            let due = at + SETTINGS_SAVE_DEBOUNCE;
            if now >= due {
                self.save_settings_now();
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
        if let Some(at) = self.changed_at {
            let due = at + SAVE_DEBOUNCE;
            if now >= due {
                self.save_now();
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
    }

    fn poll_jobs(&mut self) {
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
                    self.initial_selection();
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

    fn poll_accounts(&mut self, ctx: &egui::Context) {
        self.accounts.poll();
        if let Some(m) = self.accounts.take_messages().pop() {
            self.message = Some(m);
        }
        for (tool, id) in self.accounts.take_logins() {
            // An accepted login brings the main window (its new tab) in front of Settings,
            // which stays open; a refusal leaves the reason on the Accounts page.
            match self.login_tab(tool, id) {
                Ok(()) => {
                    self.accounts.login_started();
                    self.changes = None; // the login tab's prompts must be visible
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                }
                Err(why) => {
                    self.message = Some(why.clone());
                    self.accounts.login_failed(why);
                }
            }
        }
    }

    /// A new, focused tab in the selected worktree (no worktree: `$HOME`) that types the
    /// account's login command.
    fn login_tab(&mut self, tool: Tool, id: AccountId) -> Result<(), String> {
        if self.epoch_pending {
            return Err("waiting for the daemon".to_owned());
        }
        if self.accounts.source().installed_home().is_none() {
            return Err(format!("{}: cannot log in", accounts_panel::UNAVAILABLE));
        }
        let Some(cwd) = self.layout.selected.clone().or_else(|| self.home.clone()) else {
            return Err("no folder to open the login tab in".to_owned());
        };
        let source = self.accounts.source().clone();
        let tag = tag_of(&cwd);
        let dir = cwd.clone();
        let placeholder = self.spawn_session(tag.clone(), move |backend| {
            let home = source
                .installed_home()
                .ok_or_else(|| anyhow::anyhow!(accounts_panel::UNAVAILABLE))?;
            login_in_new_tab(backend, home, source.user_path(), tool, &id, &dir, &tag)
        });
        let pane = self.layout.alloc_pane();
        self.layout
            .worktrees
            .entry(cwd.clone())
            .or_default()
            .open_tab(Tab::new(pane, placeholder));
        self.mark_changed();
        if self.layout.selected.as_deref() != Some(cwd.as_path()) {
            self.select(&cwd);
        }
        Ok(())
    }

    /// Ask the backend for its sessions on `session_jobs` (at most every 500 ms, on frames
    /// that happen anyway) and reconcile with the answer, unless the epoch or this view's
    /// own sessions changed while it was on its way.
    fn poll_sessions(&mut self, now: Instant, ctx: &egui::Context) {
        if let Some((tag, h)) = &mut self.sessions_poll {
            let tag = *tag;
            if let Some(result) = h.try_take() {
                self.sessions_poll = None;
                let current = (self.epoch, self.sessions_gen);
                if let (Ok(sessions), false) = (result, self.epoch_pending || tag != current) {
                    self.apply_sessions(sessions, ctx);
                }
            }
        }
        if self.epoch_pending || self.sessions_poll.is_some() {
            return;
        }
        if self.infos_at.is_some_and(|t| now - t < SESSIONS_POLL) {
            return;
        }
        self.infos_at = Some(now);
        let backend = Arc::clone(&self.scoped);
        let tag = (self.epoch, self.sessions_gen);
        self.sessions_poll = Some((tag, self.session_jobs.spawn(move || backend.sessions())));
    }

    /// The session's foreground program (basename), pid and start time, as of the last
    /// refresh (at most about a second old); `None` while unknown, after the program or
    /// session is gone, or for a session this view does not fetch (not in the selected
    /// worktree).
    pub fn session_detail(&self, id: SessionId) -> Option<&SessionDetail> {
        self.details.get(&id)
    }

    /// Ask the (epoch-scoped) backend for the selected worktree's sessions' details on
    /// `session_jobs`, once per `DETAIL_POLL`, and keep the answer unless the epoch or this
    /// view's own sessions changed while it was on its way.
    fn poll_details(&mut self, now: Instant) {
        if let Some((tag, h)) = &mut self.details_poll {
            let tag = *tag;
            match h.poll() {
                JobPoll::Pending => return,
                JobPoll::Gone => self.details_poll = None,
                JobPoll::Ready(list) => {
                    self.details_poll = None;
                    if !self.epoch_pending && tag == (self.epoch, self.sessions_gen) {
                        for (id, d) in list {
                            match d {
                                Some(d) => self.details.insert(id, d),
                                None => self.details.remove(&id),
                            };
                        }
                    }
                }
            }
        }
        if self.epoch_pending || self.details_at.is_some_and(|t| now - t < self.detail_every) {
            return;
        }
        let ids: Vec<SessionId> = self
            .layout
            .selected
            .as_deref()
            .map(|wt| self.sessions_of(wt))
            .unwrap_or_default()
            .into_iter()
            .filter(|id| self.infos.contains_key(id))
            .collect();
        self.details.retain(|id, _| ids.contains(id));
        if ids.is_empty() {
            return;
        }
        self.details_at = Some(now);
        let backend = Arc::clone(&self.scoped);
        let tag = (self.epoch, self.sessions_gen);
        self.details_poll = Some((
            tag,
            self.session_jobs
                .spawn(move || ids.into_iter().map(|id| (id, backend.detail(id))).collect()),
        ));
    }

    fn apply_sessions(&mut self, sessions: Vec<SessionInfo>, ctx: &egui::Context) {
        let before = self.layout.clone();
        let starting: BTreeSet<SessionId> =
            self.pending_spawns.iter().map(|p| p.placeholder).collect();
        layout::reconcile_keeping(&mut self.layout, &sessions, &starting);
        if self.layout != before {
            self.mark_changed();
        }
        self.infos = sessions.into_iter().map(|s| (s.id, s)).collect();
        // The list postdates every spawn counted so far (a refresh from before one is dropped).
        self.fresh_spawns.clear();
        let accounts = &self.accounts;
        self.agent_accounts.observe(
            self.infos.values().map(|i| {
                let tool = i.status.agent.map(|a| match a {
                    AgentKind::Claude => Tool::Claude,
                    AgentKind::Codex => Tool::Codex,
                });
                (i.id, tool)
            }),
            |tool| accounts.selection_of(tool),
            Instant::now(),
        );
        let infos = &self.infos;
        self.views.retain(|id, _| infos.contains_key(id));
        self.details.retain(|id, _| infos.contains_key(id));
        self.attached.retain(|id| infos.contains_key(id));
        // Agent state can change without output (running → waiting), so poll while any runs.
        if self.infos.values().any(|i| i.status.agent.is_some()) {
            ctx.request_repaint_after(AGENT_POLL);
        }
    }

    /// Worktree paths in sidebar order (collapsed repos skipped), then `other` entries.
    fn worktree_order(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self
            .snapshot
            .repos
            .iter()
            .filter(|r| !self.layout.collapsed.contains(&r.repo.root))
            .flat_map(|r| r.worktrees.iter().map(|w| w.worktree.path.clone()))
            .collect();
        out.extend(self.other_keys());
        out
    }

    fn other_keys(&self) -> Vec<PathBuf> {
        self.layout
            .worktrees
            .keys()
            .filter(|k| self.snapshot.find(k).is_none())
            .cloned()
            .collect()
    }

    fn initial_selection(&mut self) {
        let selected =
            self.layout.selected.clone().filter(|p| {
                self.snapshot.find(p).is_some() || self.layout.worktrees.contains_key(p)
            });
        let target = selected.or_else(|| self.worktree_order().into_iter().next());
        self.layout.selected = None;
        if let Some(path) = target {
            self.select(&path);
        }
    }

    fn sessions_of(&self, wt: &Path) -> Vec<SessionId> {
        self.layout
            .worktrees
            .get(wt)
            .map(|w| {
                w.tabs()
                    .flat_map(|t| t.leaves().into_iter().map(|(_, s)| s))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Make `path` the selected worktree: detach the old one's sessions, attach the new one's,
    /// and open a shell if it has no tabs.
    fn select(&mut self, path: &Path) {
        if self.layout.selected.as_deref() == Some(path) {
            return;
        }
        if let Some(old) = self.layout.selected.clone() {
            for id in self.sessions_of(&old) {
                if self.attached.remove(&id) && !self.epoch_pending {
                    self.scoped.detach(id);
                }
            }
        }
        self.layout.selected = Some(path.to_owned());
        for id in self.sessions_of(path) {
            self.attach(id);
        }
        self.mark_changed();
        let has_tabs = self
            .layout
            .worktrees
            .get(path)
            .is_some_and(|w| !w.is_empty());
        if !has_tabs && self.snapshot.find(path).is_some() {
            self.new_tab();
        }
    }

    /// Attach is send-only on the daemon client: at worst one write timeout per frame (a
    /// failed write drops the connection, and later sends fail at once).
    fn attach(&mut self, id: SessionId) {
        if self.attached.contains(&id) || self.epoch_pending || is_provisional(id) {
            return;
        }
        match self.scoped.attach(id) {
            Ok(()) => {
                self.attached.insert(id);
            }
            Err(e) => self.message = Some(format!("attach failed: {e:#}")),
        }
    }

    fn spawn_shell(&mut self, wt: &Path) -> Option<SessionId> {
        self.spawn_shell_typing(wt, None)
    }

    /// A shell in `wt`; `typed` is a line to type once its prompt shows (an agent command)
    /// with the agent and account it starts.
    fn spawn_shell_typing(&mut self, wt: &Path, typed: Option<Typed>) -> Option<SessionId> {
        if self.epoch_pending {
            self.message = Some("waiting for the daemon".to_owned());
            return None;
        }
        let source = self.accounts.source().clone();
        let cwd = wt.to_owned();
        let tag = tag_of(wt);
        Some(self.spawn_session(tag.clone(), move |backend| {
            let spec = SpawnSpec {
                command: source.spec(&cwd),
                tag,
            };
            let id = backend.spawn(spec, SPAWN_SIZE)?;
            Ok(match typed {
                Some((line, tool, launched)) => Spawned {
                    id,
                    type_when_ready: Some(line),
                    launch: Some((tool, launched)),
                },
                None => Spawned {
                    id,
                    type_when_ready: None,
                    launch: None,
                },
            })
        }))
    }

    /// Run `start` (a spawn, maybe followed by writes) on `session_jobs` and return the
    /// placeholder id its pane shows until the real id arrives (`poll_spawns`). Spawn is a
    /// request/response with the daemon, so it never runs on the UI thread.
    fn spawn_session(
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
    fn start_job(&self, job: SpawnJob) -> SpawnJob {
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
    fn poll_spawns(&mut self) {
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
            match result {
                Ok(Spawned {
                    id,
                    type_when_ready,
                    launch,
                }) if !cancelled && !stale => {
                    let shown = self
                        .layout
                        .worktrees
                        .values_mut()
                        .flat_map(|w| w.tabs_mut())
                        .any(|t| t.replace_session(placeholder, id));
                    if shown {
                        self.fresh_spawns.insert(id);
                        self.attach(id);
                        self.mark_changed();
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
    fn poll_typing(&mut self, ctx: &egui::Context) {
        if self.typing.is_empty() || self.epoch_pending {
            return;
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
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    /// Remove the pane showing `session` from the layout (no backend call).
    fn forget_pane(&mut self, session: SessionId) {
        for wt in self.layout.worktrees.values_mut() {
            wt.retain_tabs(|tab| {
                let pane = tab.leaves().into_iter().find(|(_, s)| *s == session);
                match pane {
                    Some((pane, _)) => !tab.close(pane).is_some_and(|c| c.tab_now_empty),
                    None => true,
                }
            });
        }
        self.layout.worktrees.retain(|_, w| !w.is_empty());
        self.mark_changed();
    }

    fn selected_tabs_mut(&mut self) -> Option<&mut crate::layout::WorktreeTabs> {
        let sel = self.layout.selected.clone()?;
        self.layout.worktrees.get_mut(&sel)
    }

    /// The focused group's active tab.
    fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.selected_tabs_mut()?.active_tab_mut()
    }

    /// Group `group`'s active tab.
    fn group_tab_mut(&mut self, group: GroupId) -> Option<&mut Tab> {
        let g = self.selected_tabs_mut()?.group_mut(group)?;
        let i = g.active;
        g.tabs.get_mut(i)
    }

    /// Focus group `group` and, in its active tab, `pane`.
    fn focus_pane(&mut self, group: GroupId, pane: PaneId) {
        if let Some(wt) = self.selected_tabs_mut() {
            if wt.group(group).is_some() {
                wt.focused = group;
            }
        }
        if let Some(t) = self.group_tab_mut(group) {
            if t.focused != pane {
                t.zoomed = None;
            }
            t.focused = pane;
        }
    }

    /// The focused group's pane area in the last frame.
    fn focused_body(&self) -> Rect {
        let focused = self
            .layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .map(|w| w.focused);
        self.pane_areas
            .iter()
            .find(|(g, _)| Some(*g) == focused)
            .map_or(self.panes_area, |(_, r)| *r)
    }

    fn new_tab(&mut self) {
        self.open_shell_tab(None);
    }

    /// A new tab in the focused group of the selected worktree: a plain shell, or one that
    /// then types `typed` (an agent command).
    fn open_shell_tab(&mut self, typed: Option<Typed>) {
        let Some(sel) = self.layout.selected.clone() else {
            return;
        };
        let Some(id) = self.spawn_shell_typing(&sel, typed) else {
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

    /// A new tab group with a fresh shell on `side` of the focused group (⌘\, ⌘⇧\, the
    /// bar's split plates).
    fn split_group(&mut self, side: Side) {
        let area = self.groups_area;
        let position = self.prefs.tab_bar_position;
        let Some(sel) = self.layout.selected.clone() else {
            return;
        };
        // No layout yet (as for ⌘T): start with one empty group, which the split fills and
        // which then collapses into the new one.
        let wt = self.layout.worktrees.entry(sel.clone()).or_default();
        let target = wt.focused;
        let mut trial = wt.clone();
        let probe = Tab::new(PaneId(u64::MAX), 0);
        if trial
            .split_group(
                target,
                side,
                probe,
                area.to_core(),
                min_group(position).to_core(),
            )
            .is_none()
        {
            self.message = Some("group too small to split".to_owned());
            return;
        }
        let Some(id) = self.spawn_shell(&sel) else {
            return;
        };
        let pane = self.layout.alloc_pane();
        if let Some(wt) = self.layout.worktrees.get_mut(&sel) {
            wt.split_group(
                target,
                side,
                Tab::new(pane, id),
                area.to_core(),
                min_group(position).to_core(),
            );
            wt.collapse_empty();
        }
        self.mark_changed();
    }

    /// Close group `group`: its tabs join the group beside it; no session stops.
    fn close_group(&mut self, group: GroupId) {
        if let Some(wt) = self.selected_tabs_mut() {
            if wt.close_group(group) {
                self.mark_changed();
            }
        }
    }

    fn step_group(&mut self, by: isize) {
        if let Some(wt) = self.selected_tabs_mut() {
            wt.focus_step(by);
            self.mark_changed();
        }
    }

    fn split(&mut self, dir: Dir) {
        let area = self.focused_body();
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        // A split while zoomed is a split of the restored layout, refused or not.
        tab.zoomed = None;
        let mut trial = tab.clone();
        if !trial.split(dir, PaneId(u64::MAX), 0, area.to_core(), MIN_PANE.to_core()) {
            self.message = Some("pane too small to split".to_owned());
            return;
        }
        let Some(sel) = self.layout.selected.clone() else {
            return;
        };
        let Some(id) = self.spawn_shell(&sel) else {
            return;
        };
        let pane = self.layout.alloc_pane();
        if let Some(tab) = self.active_tab_mut() {
            tab.split(dir, pane, id, area.to_core(), MIN_PANE.to_core());
        }
        self.mark_changed();
    }

    /// Close the pane showing `id` and stop its session. Callers check `epoch_pending` first:
    /// with the epoch unknown an id may name another daemon's session. A shell still starting
    /// is cancelled and its pane goes at once; a running session is killed off the UI thread
    /// and its pane goes only once the kill is confirmed (`poll_closing`).
    fn kill(&mut self, id: SessionId) {
        if is_provisional(id) {
            for p in self
                .pending_spawns
                .iter_mut()
                .filter(|p| p.placeholder == id)
            {
                p.cancelled = true;
            }
            self.forget_pane(id);
            self.sessions_gen += 1;
        } else {
            self.stop_session(id);
        }
    }

    /// Kill `id` on `kill_jobs` (once, however often it is asked).
    fn stop_session(&mut self, id: SessionId) {
        if self.closing.iter().any(|c| c.id == id) {
            return;
        }
        let backend = Arc::clone(&self.scoped);
        let job = self.kill_jobs.spawn(move || backend.kill(id));
        self.closing.push(Closing {
            id,
            epoch: self.epoch,
            job,
        });
        self.sessions_gen += 1;
        self.typing.retain(|t| t.id != id);
    }

    /// Finish kills: a confirmed one drops the session's pane; a refused or unanswered one
    /// keeps it (the program may still be running) and says so.
    fn poll_closing(&mut self) {
        let mut done = Vec::new();
        self.closing.retain_mut(|c| match c.job.poll() {
            JobPoll::Pending => true,
            JobPoll::Ready(r) => {
                done.push((c.id, c.epoch, r));
                false
            }
            JobPoll::Gone => {
                done.push((
                    c.id,
                    c.epoch,
                    Err(anyhow::anyhow!("the kill did not finish")),
                ));
                false
            }
        });
        for (id, epoch, result) in done {
            if epoch != self.epoch {
                continue;
            }
            self.sessions_gen += 1;
            self.infos_at = None;
            match result {
                Err(e) if !dialogs::already_gone(&e, id) => {
                    self.message = Some(format!(
                        "could not stop session {id}; it may still be running: {e:#}"
                    ));
                }
                _ => {
                    self.forget_pane(id);
                    self.attached.remove(&id);
                    self.views.remove(&id);
                    self.infos.remove(&id);
                    self.fresh_spawns.remove(&id);
                }
            }
        }
    }

    fn agents_in(&self, sessions: impl Iterator<Item = SessionId>) -> usize {
        sessions
            .filter_map(|id| self.infos.get(&id))
            .filter(|i| dialogs::close_needs_confirm(std::slice::from_ref(&i.status)))
            .count()
    }

    /// Close the focused pane, asking first when an agent runs in it.
    fn request_close_pane(&mut self) {
        let Some(tab) = self.active_tab_mut().map(|t| t.clone()) else {
            return;
        };
        let agents = self.agents_in(tab.focused_session().into_iter());
        if agents > 0 {
            self.dialog = Some(Dialog::Close {
                panes: vec![tab.focused],
                tab: false,
                epoch: self.epoch,
                agents,
            });
        } else {
            self.close_pane();
        }
    }

    /// Close tab `index` (default: active), asking first when agents run in it.
    fn request_close_tab(&mut self, index: Option<usize>) {
        let Some(wt) = self
            .layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
        else {
            return;
        };
        let g = wt.focused_group();
        let i = index.unwrap_or(g.active);
        let Some(tab) = g.tabs.get(i) else {
            return;
        };
        let agents = self.agents_in(tab.leaves().into_iter().map(|(_, s)| s));
        if agents > 0 {
            self.dialog = Some(Dialog::Close {
                panes: tab.leaves().into_iter().map(|(p, _)| p).collect(),
                tab: true,
                epoch: self.epoch,
                agents,
            });
        } else {
            self.close_tab(Some(i));
        }
    }

    /// The sessions the panes `panes` show now (a starting pane's placeholder may have become
    /// a real session), in any worktree and group; panes that are gone give nothing.
    fn sessions_of_panes(&self, panes: &[PaneId]) -> Vec<SessionId> {
        self.layout
            .worktrees
            .values()
            .flat_map(|w| w.tabs())
            .flat_map(|t| t.leaves())
            .filter(|(p, _)| panes.contains(p))
            .map(|(_, s)| s)
            .collect()
    }

    /// Enter on the Close band: stop the sessions it was opened for, those still in the
    /// layout, under the same epoch. A target that is gone (or an unknown or new epoch) does
    /// nothing; more agents than were confirmed asks again.
    fn close_confirmed(
        &mut self,
        panes: Vec<PaneId>,
        tab: bool,
        epoch: Option<u64>,
        agents: usize,
    ) {
        if self.refuse_while_pending() {
            return;
        }
        if self.epoch != epoch {
            self.message = Some("the daemon restarted: nothing was closed".to_owned());
            return;
        }
        let live = self.sessions_of_panes(&panes);
        if live.is_empty() {
            return;
        }
        let now = self.agents_in(live.iter().copied());
        if now > agents {
            self.dialog = Some(Dialog::Close {
                panes,
                tab,
                epoch,
                agents: now,
            });
            return;
        }
        for id in live {
            self.kill(id);
        }
    }

    /// Closing needs a known epoch; otherwise the pane would be forgotten while its session
    /// lives on (and is adopted again by the next poll).
    fn refuse_while_pending(&mut self) -> bool {
        if self.epoch_pending {
            self.message = Some("waiting for the daemon".to_owned());
        }
        self.epoch_pending
    }

    fn close_pane(&mut self) {
        if self.refuse_while_pending() {
            return;
        }
        let Some(sel) = self.layout.selected.clone() else {
            return;
        };
        let Some(wt) = self.layout.worktrees.get_mut(&sel) else {
            return;
        };
        let Some(tab) = wt.active_tab() else {
            return;
        };
        let Some(session) = tab.focused_session() else {
            return;
        };
        self.kill(session);
    }

    fn close_tab(&mut self, index: Option<usize>) {
        if self.refuse_while_pending() {
            return;
        }
        let Some(sel) = self.layout.selected.clone() else {
            return;
        };
        let Some(wt) = self.layout.worktrees.get_mut(&sel) else {
            return;
        };
        let g = wt.focused_group();
        let i = index.unwrap_or(g.active);
        let Some(tab) = g.tabs.get(i) else {
            return;
        };
        // Each pane goes once its session is stopped; the tab goes with its last pane.
        for (_, id) in tab.leaves() {
            self.kill(id);
        }
    }

    fn step_tab(&mut self, by: isize) {
        if let Some(wt) = self.selected_tabs_mut() {
            let g = wt.focused_group_mut();
            let n = g.tabs.len() as isize;
            if n > 0 {
                g.active = (g.active as isize + by).rem_euclid(n) as usize;
                self.mark_changed();
            }
        }
    }

    fn step_worktree(&mut self, by: isize) {
        let order = self.worktree_order();
        if order.is_empty() {
            return;
        }
        let i = self
            .layout
            .selected
            .as_ref()
            .and_then(|s| order.iter().position(|p| p == s))
            .map_or(0, |i| {
                (i as isize + by).rem_euclid(order.len() as isize) as usize
            });
        let path = order[i].clone();
        self.select(&path);
        self.reveal_selected = true;
    }

    fn run(&mut self, command: Command) {
        // CHANGES hides the panes: a close shortcut only dismisses it (never closes a pane
        // the user cannot see), and other pane commands reveal the panes they act on.
        if self.changes.is_some() {
            match command {
                Command::CloseTab | Command::ClosePane => {
                    self.changes = None;
                    return;
                }
                Command::ToggleChanges
                | Command::NextWorktree
                | Command::PrevWorktree
                | Command::AddRepo
                | Command::NewWorktree
                | Command::OpenLauncher
                | Command::OpenSettings
                | Command::TermFontBigger
                | Command::TermFontSmaller
                | Command::ToggleSidebar => {}
                _ => self.changes = None,
            }
        }
        match command {
            Command::NewTab => self.new_tab(),
            Command::OpenLauncher => self.open_launcher(None),
            Command::NewClaudeTab => self.launch_agent(Tool::Claude, None),
            Command::NewCodexTab => self.launch_agent(Tool::Codex, None),
            Command::CloseTab => self.request_close_tab(None),
            Command::ClosePane => self.request_close_pane(),
            Command::SplitRight => self.split(Dir::Right),
            Command::SplitDown => self.split(Dir::Down),
            Command::FocusNextPane | Command::FocusPrevPane => {
                if let Some(tab) = self.active_tab_mut() {
                    if command == Command::FocusNextPane {
                        tab.focus_next();
                    } else {
                        tab.focus_prev();
                    }
                    self.mark_changed();
                }
            }
            Command::NextTab => self.step_tab(1),
            Command::PrevTab => self.step_tab(-1),
            Command::SelectTab(i) => {
                if self.selected_tabs_mut().is_some_and(|wt| wt.select_tab(i)) {
                    self.mark_changed();
                }
            }
            Command::SplitGroupRight => self.split_group(Side::Right),
            Command::SplitGroupDown => self.split_group(Side::Bottom),
            Command::FocusNextGroup => self.step_group(1),
            Command::FocusPrevGroup => self.step_group(-1),
            Command::NextWorktree => self.step_worktree(1),
            Command::PrevWorktree => self.step_worktree(-1),
            Command::AddRepo => self.open_add_repo(),
            Command::ToggleChanges if self.changes.is_some() => self.changes = None,
            Command::ToggleChanges => self.open_changes(),
            Command::OpenSettings => self.settings_window.open(None),
            Command::TermFontBigger | Command::TermFontSmaller => {
                let by = if command == Command::TermFontBigger {
                    1.0
                } else {
                    -1.0
                };
                if lock_settings(&self.settings).step_font_size(by) {
                    self.settings_changed();
                }
            }
            Command::ZoomPane => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.toggle_zoom();
                }
            }
            Command::ToggleSidebar => {
                self.layout.sidebar_hidden = !self.layout.sidebar_hidden;
                // The ⚙ popover hangs off the sidebar's footer.
                self.popover.close();
                self.mark_changed();
            }
            Command::NewWorktree => {
                let repo = self
                    .layout
                    .selected
                    .as_ref()
                    .and_then(|s| self.snapshot.find(s))
                    .map(|(r, _)| r.repo.clone())
                    .or_else(|| {
                        self.snapshot
                            .repos
                            .iter()
                            .find(|r| r.repo.kind == RepoKind::Git)
                            .map(|r| r.repo.clone())
                    });
                if let Some(repo) = repo.filter(|r| r.kind == RepoKind::Git) {
                    self.open_new_worktree(&repo.root);
                }
            }
        }
    }

    /// Open the launcher under group `group`'s `+` (default: the focused group's).
    fn open_launcher(&mut self, group: Option<GroupId>) {
        if self.epoch_pending {
            return;
        }
        let group = group.or_else(|| {
            self.layout
                .selected
                .as_ref()
                .and_then(|s| self.layout.worktrees.get(s))
                .map(|w| w.focused)
        });
        let plate = group.and_then(|g| {
            tabs::new_plate(
                &self.ctx,
                &tabs::TabBarOptions::new(("22nd-group-bar", g.0)),
            )
        });
        // The `+` sits in a bar at the group's top: hang the list under it. A bar Below, a
        // side column or a lower group's bar would leave a cramped list at the bottom or in
        // the column (review B2): hang it from the top of the group's panes instead.
        let vertical = matches!(
            self.prefs.tab_bar_position,
            TabBarPosition::Left | TabBarPosition::Right
        );
        let hidden_bars = self.prefs.tab_bar_behaviour == Visibility::Hidden;
        let plate = plate
            .filter(|p| !vertical && !hidden_bars && p.center().y <= self.groups_area.center().y);
        let body = group.and_then(|g| {
            self.group_bodies
                .iter()
                .find(|(id, _)| *id == g)
                .map(|(_, body)| *body)
        });
        let anchor = plate.unwrap_or_else(|| match body {
            Some(body) => Rect::from_min_size(
                body.min + egui::vec2(LAUNCHER_INSET, 0.0),
                egui::vec2(28.0, LAUNCHER_INSET),
            ),
            // Not drawn yet (or CHANGES covers the bars): hang it from the top of the column.
            None => Rect::from_min_size(
                self.groups_area.min + egui::vec2(160.0, 0.0),
                egui::vec2(28.0, group_view::BAR_H),
            ),
        });
        self.launcher_group = group;
        self.launcher = Some(Launcher::new(anchor));
    }

    /// What the launcher searches: every worktree's tabs, the worktrees, the tools.
    fn launcher_input(&self) -> launcher::Input {
        let mut order = self.worktree_order();
        // The selected worktree's tabs first, then the rest in sidebar order.
        if let Some(sel) = &self.layout.selected {
            order.retain(|p| p != sel);
            order.insert(0, sel.clone());
        }
        let mut tabs = Vec::new();
        let mut worktrees = Vec::new();
        for path in &order {
            let (repo, branch, _) = self.header_parts(path);
            let place = match &branch {
                Some(b) => format!("{repo}:{b}"),
                None => repo.clone(),
            };
            if let Some(wt) = self.layout.worktrees.get(path) {
                for tab in wt.tabs() {
                    let info = self.tab_info(tab);
                    let Some(&(pane, session)) = tab.leaves().first() else {
                        continue;
                    };
                    let state = self.pane_badge(session);
                    tabs.push(launcher::Entry {
                        target: launcher::Target::Tab {
                            worktree: path.clone(),
                            pane,
                        },
                        icon: tabs::tab_icon(&info),
                        label: info.name,
                        detail: place.clone(),
                        hint: String::new(),
                        state,
                    });
                }
            }
            let state = controls::agent_badge(self.status_of(path));
            worktrees.push(launcher::Entry {
                target: launcher::Target::Worktree(path.clone()),
                icon: Icon::FolderGit2,
                label: branch.unwrap_or_else(|| dir_name(path)),
                detail: repo,
                hint: String::new(),
                state,
            });
        }
        launcher::Input {
            tabs,
            worktrees,
            tools: self.accounts.states(),
        }
    }

    /// Draw the launcher and act on what it reports. It closes when something else takes the
    /// keyboard (a dialog) or the daemon's epoch is unknown.
    fn launcher_ui(&mut self, ctx: &egui::Context) {
        if self.launcher.is_none() {
            return;
        }
        if self.dialog.is_some() || self.accounts_band_here() || self.epoch_pending {
            self.launcher = None;
            return;
        }
        let input = self.launcher_input();
        let Some(launcher) = &mut self.launcher else {
            return;
        };
        match launcher.ui(ctx, &input) {
            None => {}
            Some(launcher::Outcome::Close) => self.launcher = None,
            Some(launcher::Outcome::Pick(pick)) => {
                self.launcher = None;
                self.launcher_pick(pick);
            }
        }
    }

    fn launcher_pick(&mut self, pick: launcher::Pick) {
        use launcher::{Pick, Quick, Target};
        match pick {
            Pick::Target(Target::Command(c)) => self.run(c),
            Pick::Target(Target::Worktree(path)) => {
                self.select(&path);
                self.reveal_selected = true;
            }
            Pick::Target(Target::Tab { worktree, pane }) => {
                self.changes = None;
                self.focus_tab(&worktree, pane);
            }
            Pick::Target(Target::Quick(Quick::Terminal)) => {
                self.changes = None;
                self.new_tab();
            }
            Pick::Target(Target::Quick(Quick::Agent(tool))) => self.launch_agent(tool, None),
            Pick::Account(tool, account) => self.launch_agent(tool, Some(account)),
        }
    }

    /// Switch to worktree `worktree` and focus the tab holding `pane`, in whatever group.
    fn focus_tab(&mut self, worktree: &Path, pane: PaneId) {
        self.select(worktree);
        let Some(wt) = self.layout.worktrees.get_mut(worktree) else {
            return;
        };
        let Some((group, index)) = wt.locate_pane(pane) else {
            return;
        };
        wt.focused = group;
        if let Some(g) = wt.group_mut(group) {
            g.active = index;
        }
        self.mark_changed();
    }

    /// A new tab in the focused group of the selected worktree that runs `tool`: with
    /// `account` when given (the one-shot override the shim reads), else with whatever the
    /// sidebar has selected. Either way the launch is recorded, so the status line shows the
    /// account this agent started with.
    fn launch_agent(&mut self, tool: Tool, account: Option<Selection>) {
        self.changes = None;
        let installed = self
            .accounts
            .states()
            .iter()
            .any(|s| s.tool == tool && s.installed);
        if !installed {
            self.message = Some(format!("{} is not installed", tool.name()));
            return;
        }
        // No accounts on this platform yet (Windows before W3): the bare command, which runs
        // with the system login.
        if self.accounts.deferred() {
            let line = crate::wiring::deferred_launch_line(tool, self.accounts.tool_exe(tool));
            self.open_shell_tab(Some((line.into_bytes(), tool, Selection::System.into())));
            return;
        }
        // One Selection decides both what is typed and what is recorded: the picker may move
        // before the shim runs, so the line always names the account explicitly.
        let chosen = account.or_else(|| self.accounts.selection_of(tool));
        // The id reaches a shell line: only a valid one (lowercase letters, digits, `-`), and
        // quoted anyway.
        if let Some(Selection::Account(id)) = &chosen {
            if AccountId::parse(id.as_str()).is_err() {
                self.message = Some("invalid account id".to_owned());
                return;
            }
        }
        let (line, launched) = match &chosen {
            Some(sel) => {
                let name = match sel {
                    Selection::Account(id) => id.as_str(),
                    Selection::System => "system",
                };
                // The shim, by its absolute path: whatever PATH a shell's rc files leave, the
                // account override reaches the shim and not a stray `claude`. `env` takes the
                // assignment as an argument, so csh-family and fish shells work as well as
                // POSIX ones. A missing shim cancels the launch: nothing is typed or recorded.
                let shim = match self.accounts.source().installed_home() {
                    Some(home) => home.layout().shim(tool),
                    None => {
                        self.message = Some("accounts are not ready: nothing was launched".into());
                        return;
                    }
                };
                let shown = shim.to_string_lossy().into_owned();
                if !shim.is_file() {
                    self.message = Some(format!(
                        "the {} shim is missing ({shown}): nothing was launched",
                        tool.name()
                    ));
                    return;
                }
                if shown.contains(['\'', '\n', '\r']) {
                    self.message = Some("the shim path cannot be typed safely".into());
                    return;
                }
                (
                    format!(
                        "/usr/bin/env {}='{}' '{}'\r",
                        tool.override_env(),
                        name,
                        shown
                    ),
                    sel.clone().into(),
                )
            }
            // Accounts not loaded yet: the shim reads the selection; the account is unknown.
            None => (
                crate::wiring::bare_launch_line(tool),
                crate::session_accounts::Launched::Unknown,
            ),
        };
        self.open_shell_tab(Some((line.into_bytes(), tool, launched)));
    }

    /// Show the changes of the selected worktree over the main column.
    fn open_changes(&mut self) {
        let Some(wt) = self.layout.selected.clone() else {
            return;
        };
        if self.changes.as_ref().map(DiffView::worktree) == Some(wt.as_path()) {
            return;
        }
        let (_, branch, _) = self.header_parts(&wt);
        let label = branch.unwrap_or_else(|| wt.display().to_string());
        let jobs = self
            .changes_jobs
            .get_or_insert_with(|| self.jobs.sibling())
            .clone();
        self.changes_opens += 1;
        self.changes = Some(DiffView::open(jobs, wt, label));
    }

    /// Draw the CHANGES view when open (true), following the selected worktree; it closes
    /// on Esc or its back button and drops its buffers. On Windows its header keeps the
    /// sidebar toggle at its left end.
    fn changes_ui(&mut self, ui: &mut egui::Ui, rect: Rect) -> bool {
        if self.changes.is_none() {
            return false;
        }
        if self.layout.selected.as_deref() != self.changes.as_ref().map(DiffView::worktree) {
            // Wait for the selection to rest: each step would otherwise start a git run.
            let now = Instant::now();
            let Some(target) = self.layout.selected.clone() else {
                self.changes = None;
                return false;
            };
            let since = match &self.changes_retarget {
                Some((p, t)) if *p == target => *t,
                _ => {
                    self.changes_retarget = Some((target, now));
                    now
                }
            };
            if now.saturating_duration_since(since) >= CHANGES_DEBOUNCE {
                self.changes_retarget = None;
                self.changes = None;
                self.open_changes();
            } else {
                ui.ctx()
                    .request_repaint_after(CHANGES_DEBOUNCE - now.saturating_duration_since(since));
            }
        } else {
            self.changes_retarget = None;
        }
        let keys = self.dialog.is_none()
            && !self.accounts_band_here()
            && self.launcher.is_none()
            && !self.popover.is_open();
        let windows = self.platform == Platform::Windows;
        let Some(view) = &mut self.changes else {
            return false;
        };
        // Windows: the view covers the tab bar row, so the sidebar toggle moves to the left
        // end of its header (the slot the first tab bar keeps for it).
        view.set_leading(if windows { chrome::TOGGLE_LEADING } else { 0.0 });
        if view.ui(ui, rect, keys) == Outcome::Close {
            self.changes = None;
        }
        if windows {
            let head = Rect::from_min_size(
                rect.min,
                egui::vec2(rect.width(), twenty2nd_ui::tokens::LAYOUT_TITLE_HEIGHT),
            );
            let slot = chrome::toggle_rect(chrome::bar_toggle_slot(head));
            let hidden = self.sidebar_hidden();
            if chrome::sidebar_toggle(ui, slot, self.platform, hidden) && !self.epoch_pending {
                self.run(Command::ToggleSidebar);
            }
        }
        true
    }

    fn sidebar_action(&mut self, action: SidebarAction) {
        match action {
            SidebarAction::Select(path) => self.select(&path),
            SidebarAction::ToggleCollapse(root) => {
                if let Some(i) = self.layout.collapsed.iter().position(|p| *p == root) {
                    self.layout.collapsed.remove(i);
                } else {
                    self.layout.collapsed.push(root);
                }
                self.mark_changed();
            }
            SidebarAction::NewWorktree(root) => self.open_new_worktree(&root),
            SidebarAction::DeleteWorktree { repo, worktree } => self.open_delete(&repo, &worktree),
            SidebarAction::OpenChanges(path) => {
                self.select(&path);
                self.open_changes();
            }
            SidebarAction::RemoveRepo(root) => {
                let ws = Arc::clone(&self.ws);
                self.removing = Some(self.jobs.spawn(move || ws.remove_repo(&root)));
            }
            SidebarAction::AddRepo => self.open_add_repo(),
            SidebarAction::Refresh => {
                if self.refreshing.is_none() {
                    self.start_refresh();
                }
            }
            SidebarAction::OpenSettingsPopover => {
                if self.popover.toggle() {
                    // Opens with every picker folded, over a closed launcher.
                    self.accounts.close_picker();
                    self.launcher = None;
                }
            }
            // The launcher lists every command with its shortcut.
            SidebarAction::Help => {
                if self.launcher.is_none() {
                    self.run(Command::OpenLauncher);
                }
            }
        }
    }

    /// The ⚙ popover above the sidebar's ⚙ button, when open. The launcher or a dialog band
    /// (workspace or accounts), when one opens over it, closes it: the band is then the only
    /// thing on top and takes the Esc alone.
    fn popover_ui(
        &mut self,
        ctx: &egui::Context,
        side: Rect,
        usage: &[crate::quota::ProviderUsage],
    ) {
        if self.launcher.is_some() || self.dialog.is_some() || self.accounts.has_dialog() {
            self.popover.close();
            self.accounts.close_picker();
        }
        let gear = sidebar::footer_buttons(sidebar::side_regions(side).foot).0;
        let update = match self.updates.state() {
            UpdateState::Available { tag, .. } => Some(tag),
            _ => None,
        };
        let out = self
            .popover
            .ui(ctx, gear, &mut self.accounts, usage, update.as_deref());
        if out.update_details {
            self.settings_window.open(Some(Page::General));
        } else if out.manage {
            self.settings_window.open(Some(Page::Accounts));
        } else if out.open_settings {
            self.settings_window.open(None);
        }
        if out.manage || out.open_settings || out.update_details {
            ctx.request_repaint();
        }
    }

    /// Feed every session's agent status to the tracker (it latches Done on unwatched panes)
    /// and forget sessions that are gone. A pane is watched when it has keyboard focus, is not
    /// behind CHANGES, and the window is focused (unknown counts as
    /// focused, as for notifications).
    fn update_pane_statuses(&mut self, ctx: &egui::Context) {
        let window = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        let focused = self.focused_session_now().filter(|_| window);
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
        let now = ctx.input(|i| i.time);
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
    fn status_of(&self, wt: &Path) -> PaneStatus {
        let tag = tag_of(wt);
        pane_status::most_urgent(
            self.infos
                .values()
                .filter(|i| i.tag == tag)
                .filter_map(|i| self.pane_statuses.get(&i.id).copied()),
        )
    }

    /// The worktree's mark: the most urgent of its sessions'.
    fn mark_of(&self, wt: &Path) -> Option<twenty2nd_ui::status_mark::MarkKind> {
        self.status_of(wt).into()
    }

    /// The agent badge of session `id`'s pane (pane header, status-line fact, launcher), from
    /// the same tracked status as the sidebar marks; `None` without an agent.
    fn pane_badge(&self, id: SessionId) -> Option<BadgeAgent> {
        self.pane_statuses
            .get(&id)
            .copied()
            .and_then(controls::agent_badge)
    }

    fn status_counts(&self) -> StatusCounts {
        let mut c = StatusCounts::default();
        for s in self.pane_statuses.values() {
            match s {
                PaneStatus::Running => c.running += 1,
                PaneStatus::Waiting => c.waiting += 1,
                PaneStatus::Done => c.done += 1,
                PaneStatus::Idle | PaneStatus::None => {}
            }
        }
        c
    }

    fn sidebar_model(&self) -> SidebarModel {
        let selected = self.layout.selected.as_deref();
        let row = |path: &Path, label: String, dirty: Option<u32>, deletable: bool| WorktreeRow {
            path: path.to_owned(),
            label,
            dirty,
            mark: self.mark_of(path),
            selected: selected == Some(path),
            unread: self.notify.has_unread(&tag_of(path)),
            deletable,
        };
        let repos = self
            .snapshot
            .repos
            .iter()
            .map(|r| RepoRow {
                name: r.repo.name.clone(),
                root: r.repo.root.clone(),
                collapsed: self.layout.collapsed.contains(&r.repo.root),
                can_branch: r.repo.kind == RepoKind::Git,
                error: r.error.clone(),
                lang: r.lang,
                worktrees: r
                    .worktrees
                    .iter()
                    .map(|w| {
                        let label = w
                            .worktree
                            .branch
                            .clone()
                            .unwrap_or_else(|| dir_name(&w.worktree.path));
                        row(
                            &w.worktree.path,
                            label,
                            w.status.as_ref().map(|s| s.dirty_files),
                            r.repo.kind == RepoKind::Git && !w.worktree.is_main,
                        )
                    })
                    .collect(),
            })
            .collect();
        let other = self
            .other_keys()
            .iter()
            .map(|p| row(p, tilde(p, self.home.as_deref()), None, false))
            .collect();
        let quota = self.accounts.active_usage();
        let root_label = common_parent(self.snapshot.repos.iter().map(|r| r.repo.root.as_path()))
            .map(|p| tilde(&p, self.home.as_deref()));
        SidebarModel {
            repos,
            other,
            root_label,
            reveal_selected: self.reveal_selected,
            counts: self.status_counts(),
            footer_accounts: self.accounts.footer_accounts(),
            gear_badge: crate::quota::needs_attention(&quota, self.prefs.quota_warning_level)
                || self.accounts.needs_attention()
                || self.updates.update_available(),
            quota,
        }
    }

    fn name_of(&self, id: SessionId) -> String {
        tabs::session_name(self.infos.get(&id), &self.shell)
    }

    /// What a tab's bar cell shows; its key is its first pane (pane ids are unique).
    /// Its title and program follow the focused session; its status is the most urgent of its
    /// sessions'.
    fn tab_info(&self, t: &Tab) -> tabs::TabInfo {
        let focused = t.focused_session();
        let name = focused.map_or_else(String::new, |s| self.name_of(s));
        let focused_info = focused.and_then(|s| self.infos.get(&s));
        let title = focused.map_or_else(String::new, |_| {
            tabs::display_title(focused_info, &self.shell)
        });
        let leaves = t.leaves();
        let statuses: Vec<_> = leaves
            .iter()
            .filter_map(|(_, s)| self.infos.get(s))
            .map(|i| i.status)
            .collect();
        tabs::TabInfo {
            key: leaves.first().map_or(0, |(p, _)| p.0),
            name,
            title,
            program: tabs::Program::of(focused_info.and_then(|i| i.status.agent)),
            status: pane_status::most_urgent(
                leaves
                    .iter()
                    .filter_map(|(_, s)| self.pane_statuses.get(s).copied()),
            ),
            agent_running: dialogs::close_needs_confirm(&statuses),
        }
    }

    /// Whether the top groups' tab bars are the title row (tab bar Above, shown).
    fn bars_in_title_row(&self) -> bool {
        self.prefs.tab_bar_position == TabBarPosition::Above
            && self.prefs.tab_bar_behaviour != Visibility::Hidden
    }

    /// The title strip while the tab bars are not the title row: Left / Right / Below keep a
    /// bar-high strip with the sidebar toggle (Windows: at its left), the eye and ⌘ at its
    /// right and a drag area elsewhere; Hidden keeps a plain drag strip.
    fn title_strip_ui(&mut self, ui: &mut egui::Ui, strip: Rect) {
        if self.prefs.tab_bar_behaviour == Visibility::Hidden {
            ui.painter_at(strip)
                .rect_filled(strip, 0.0, chrome::chrome_bg(ui.ctx(), strip));
            let hidden = self.sidebar_hidden();
            // Windows with the sidebar hidden: the strip (36 px then) holds the toggle at its
            // left end, the only mouse path back to the sidebar (ruling R7); the Mac's sits
            // in the title cell.
            let toggle = self.platform == Platform::Windows && hidden;
            let mut drag = strip;
            if toggle {
                let slot = chrome::bar_toggle_slot(strip);
                drag.min.x = slot.max.x;
                if chrome::sidebar_toggle(ui, chrome::toggle_rect(slot), self.platform, hidden)
                    && !self.epoch_pending
                {
                    self.run(Command::ToggleSidebar);
                }
            }
            chrome::drag_area(ui, drag, egui::Id::unique("22nd-title-strip-drag"));
            return;
        }
        let toggle = self.platform == Platform::Windows;
        let mut opts = tabs::TabBarOptions::new("22nd-title-strip");
        opts.new_tab_plate = false;
        opts.platform = self.platform;
        opts.title_buttons = Some(tabs::TitleButtons {
            changes_dot: self
                .layout
                .selected
                .as_deref()
                .is_some_and(|wt| self.header_parts(wt).2),
        });
        if toggle {
            opts.leading = chrome::TOGGLE_LEADING;
        }
        let action = tabs::title_strip(ui, strip, &opts);
        if toggle {
            let slot = chrome::bar_toggle_slot(strip);
            let hidden = self.sidebar_hidden();
            if chrome::sidebar_toggle(ui, chrome::toggle_rect(slot), self.platform, hidden)
                && !self.epoch_pending
            {
                self.run(Command::ToggleSidebar);
            }
        }
        // Window-wide: the keyboard stays with the group that had it.
        if let Some(action) = action.filter(|_| !self.epoch_pending) {
            match action {
                TabAction::Changes => self.run(Command::ToggleChanges),
                TabAction::Launcher if self.launcher.is_none() => self.run(Command::OpenLauncher),
                _ => {}
            }
        }
    }

    /// The main column: the selected worktree's tab groups, each a tab bar beside its panes
    /// (at the tab bar position; none while hidden), the dividers between groups, then tab
    /// drag-and-drop on top. `bar_row` is the title row when the top bars are in it.
    fn groups_ui(&mut self, ui: &mut egui::Ui, bar_row: Rect, main: Rect) {
        let column = bar_row.union(main);
        self.groups_area = column;
        // The window background shows in the gaps between and around the panes. Under Glass
        // the title row's bars sit on the translucent tint and only the panes' region is
        // opaque.
        let opaque = if self.glass { main } else { column };
        ui.painter_at(column).rect_filled(opaque, 0.0, t().window);
        let wt = self
            .layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .filter(|_| !self.epoch_pending);
        let (rects, focused, n) = match wt {
            Some(wt) => (
                wt.rects(column.to_core())
                    .into_iter()
                    .map(|(g, r)| (g, r.to_egui()))
                    .collect(),
                wt.focused,
                wt.group_count(),
            ),
            None => (vec![(GroupId(1), column)], GroupId(1), 1),
        };
        let mut geoms = Vec::new();
        let mut actions = Vec::new();
        let mut pane_clicks = Vec::new();
        let title_row = self.bars_in_title_row();
        let hidden_bars = self.prefs.tab_bar_behaviour == Visibility::Hidden;
        for (id, rect) in rects {
            let (mut bar, body) = if hidden_bars {
                // No bars at all: the body is the whole group; shortcuts still switch tabs.
                (Rect::NOTHING, rect)
            } else {
                group_view::bar_and_body(rect, self.prefs.tab_bar_position)
            };
            let top_row = title_row && bar.min.y <= column.min.y + 0.5;
            if top_row {
                // Mac with the sidebar hidden: the title cell (traffic lights, toggle) holds
                // the top row's left end; the bar starts after it, the body keeps full width.
                bar.min.x = bar.min.x.max(bar_row.min.x).min(bar.max.x);
            }
            // Windows: the first group's bar holds the sidebar toggle at its left; the title
            // row's top-right bar holds the eye and ⌘ at its right.
            let toggle =
                self.platform == Platform::Windows && top_row && bar.min.x <= column.min.x + 0.5;
            let corner = top_row && bar.max.x >= column.max.x - 0.5;
            let (visible, count, vertical) = if hidden_bars {
                tabs::forget_new_plate(
                    ui.ctx(),
                    &tabs::TabBarOptions::new(("22nd-group-bar", id.0)),
                );
                (Vec::new(), self.group_tab_count(id), false)
            } else {
                let (opts, count, action) =
                    self.group_bar(ui, bar, id, n, id == focused, (top_row, toggle, corner));
                if let Some(a) = action {
                    actions.push((id, a));
                }
                (
                    tabs::tab_bar_rects(ui.ctx(), &opts).visible,
                    count,
                    opts.vertical,
                )
            };
            #[cfg(test)]
            let before = self.group_shape();
            let clicks = self.panes(ui, body, pane_area(body, column, bar), id, id == focused);
            #[cfg(test)]
            assert_eq!(self.group_shape(), before, "group {id:?} changed mid-frame");
            pane_clicks.push((id, clicks));
            geoms.push(GroupGeom {
                id,
                bar: bar.to_core(),
                body: body.to_core(),
                tabs: visible,
                count,
                vertical,
            });
        }
        self.group_bodies = geoms.iter().map(|g| (g.id, g.body.to_egui())).collect();
        self.group_bars = geoms.iter().map(|g| (g.id, g.bar.to_egui())).collect();
        self.pane_areas = geoms
            .iter()
            .map(|g| (g.id, pane_area(g.body.to_egui(), column, g.bar.to_egui())))
            .collect();
        self.group_dividers(ui, column);
        // Bar actions and pane clicks run after every group is drawn, so no group changes
        // mid-frame.
        for (group, clicks) in pane_clicks {
            if let Some((pane, cmd)) = clicks.header {
                // The buttons act on their own pane: focus it, then run the command.
                self.focus_pane(group, pane);
                self.mark_changed();
                self.run(cmd);
            }
            if let Some(pane) = clicks.focus {
                self.focus_pane(group, pane);
                self.mark_changed();
            }
        }
        for (id, action) in actions {
            self.group_action(id, action);
        }
        self.tab_drop(ui, &geoms);
    }

    /// Group `group`'s tab bar; the `corner` one (top-right of the title row) carries the eye
    /// and ⌘ buttons. Returns its options (for the drop targeting), its tab count and what was
    /// clicked.
    fn group_bar(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        group: GroupId,
        groups: usize,
        focused: bool,
        (top_row, toggle, corner): (bool, bool, bool),
    ) -> (tabs::TabBarOptions, usize, Option<TabAction>) {
        let (infos, active) = match self
            .layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .and_then(|w| w.group(group))
            .filter(|_| !self.epoch_pending)
        {
            Some(g) => (
                g.tabs.iter().map(|t| self.tab_info(t)).collect::<Vec<_>>(),
                g.active,
            ),
            None => (Vec::new(), 0),
        };
        let mut opts = tabs::TabBarOptions::new(("22nd-group-bar", group.0));
        opts.close_plate = groups > 1;
        opts.platform = self.platform;
        opts.title_buttons = corner.then(|| tabs::TitleButtons {
            changes_dot: self
                .layout
                .selected
                .as_deref()
                .is_some_and(|wt| self.header_parts(wt).2),
        });
        opts.drag_source = (!self.epoch_pending).then_some(group.0);
        opts.drag_window = top_row;
        opts.show_status = self.prefs.status_on_tabs;
        opts.icons = self.prefs.coloured_tab_icons;
        opts.vertical = matches!(
            self.prefs.tab_bar_position,
            TabBarPosition::Left | TabBarPosition::Right
        );
        opts.focus = match (groups, focused) {
            (0 | 1, _) => tabs::BarFocus::Only,
            (_, true) => tabs::BarFocus::Focused,
            (_, false) => tabs::BarFocus::Unfocused,
        };
        if toggle {
            opts.leading = chrome::TOGGLE_LEADING;
        }
        // "Show on hover": the room stays reserved (the grid never resizes); the tabs show
        // while the pointer is in it or a tab is being dragged.
        let action = if tabs::bar_shown(ui, rect, self.prefs.tab_bar_behaviour) {
            tabs::show(ui, rect, &infos, active, &opts)
        } else {
            tabs::show_idle(ui, rect, &opts)
        };
        if toggle {
            let slot = chrome::bar_toggle_slot(rect);
            let hidden = self.sidebar_hidden();
            if chrome::sidebar_toggle(ui, chrome::toggle_rect(slot), self.platform, hidden)
                && !self.epoch_pending
            {
                self.run(Command::ToggleSidebar);
            }
        }
        (opts, infos.len(), action)
    }

    /// How many tabs group `group` of the selected worktree holds.
    fn group_tab_count(&self, group: GroupId) -> usize {
        self.layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .and_then(|w| w.group(group))
            .map_or(0, |g| g.tabs.len())
    }

    /// A click on group `group`'s bar: it takes the focus, then the action runs there.
    fn group_action(&mut self, group: GroupId, action: TabAction) {
        if self.epoch_pending {
            return;
        }
        // The eye and ⌘ are window-wide: the keyboard stays with the group that had it.
        match action {
            TabAction::Changes => return self.run(Command::ToggleChanges),
            TabAction::Launcher => {
                if self.launcher.is_none() {
                    self.run(Command::OpenLauncher);
                }
                return;
            }
            _ => {}
        }
        if let Some(wt) = self.selected_tabs_mut() {
            if wt.group(group).is_some() && wt.focused != group {
                wt.focused = group;
                self.mark_changed();
            }
        }
        match action {
            TabAction::Select(i) => self.run(Command::SelectTab(i)),
            TabAction::Close(i) => self.request_close_tab(Some(i)),
            TabAction::New => {
                // The `+` toggles the launcher under its own group; from another group's `+`
                // it moves there.
                let same = self.launcher.is_some() && self.launcher_group == Some(group);
                self.launcher = None;
                if !same {
                    self.open_launcher(Some(group));
                }
            }
            TabAction::CloseGroup => self.close_group(group),
            // Window-wide; run above without moving the focus.
            TabAction::Changes | TabAction::Launcher => {}
        }
    }

    /// Hairlines between groups, each with a drag strip that moves it.
    fn group_dividers(&mut self, ui: &egui::Ui, column: Rect) {
        let position = self.prefs.tab_bar_position;
        let Some(wt) = self
            .layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .filter(|_| !self.epoch_pending)
        else {
            return;
        };
        let wt = wt.clone();
        // A gap like the panes': the window background, nothing drawn.
        for (path, div, dir) in wt.dividers(column.to_core()) {
            let id = egui::Id::unique(("22nd-group-divider", &path));
            let area = wt.split_area(&path, column.to_core()).map(ToEgui::to_egui);
            if let Some(ratio) = divider_drag(ui, div.to_egui(), dir, id, area) {
                // A group never shrinks below a usable size: its bar keeps `…` and a tab.
                let ratio = match (dir, area) {
                    // The ratio shares out the extent less the gap.
                    (Dir::Right, Some(a)) => {
                        min_extent_ratio(ratio, a.width() - DIVIDER, min_group_w(position))
                    }
                    (Dir::Down, Some(a)) => {
                        min_extent_ratio(ratio, a.height() - DIVIDER, min_group(position).y)
                    }
                    _ => ratio,
                };
                if let Some(w) = self.selected_tabs_mut() {
                    w.set_ratio(&path, ratio);
                }
                self.mark_changed();
            }
        }
    }

    /// A dragged tab: mark where it would land while it moves (the overlay repaints only on
    /// pointer events, so nothing ticks while it rests); on release, move it there.
    fn tab_drop(&mut self, ui: &egui::Ui, geoms: &[GroupGeom]) {
        let ctx = ui.ctx();
        let Some(drag) = egui::DragAndDrop::payload::<tabs::TabDrag>(ctx) else {
            return;
        };
        let Some(pos) = ctx.pointer_latest_pos() else {
            return;
        };
        // Over its own group's middle a drop does nothing, so nothing is marked there.
        let from = self
            .layout
            .selected
            .as_ref()
            .and_then(|s| self.layout.worktrees.get(s))
            .and_then(|w| w.locate_pane(PaneId(drag.key)))
            .map(|(g, _)| g);
        let target = group_view::drop_target(pos, geoms)
            .filter(|t| from.is_none_or(|from| !t.is_noop_for(from)));
        if !ctx.input(|i| i.pointer.any_released()) {
            if let Some(t) = target {
                if let Some(zone) = group_view::drop_zone(t, geoms) {
                    let mark = matches!(t, TabDrop::Insert { .. });
                    group_view::paint_drop(ctx, zone, mark, pos, &drag.label);
                }
            }
            return;
        }
        egui::DragAndDrop::clear_payload(ctx);
        if let (Some(target), false) = (target, self.epoch_pending) {
            self.drop_tab(&drag, target);
        }
    }

    /// Move the dragged tab to `target`. The tab is found by its key (a pane id), since
    /// indexes may have shifted while it was dragged.
    fn drop_tab(&mut self, drag: &tabs::TabDrag, target: TabDrop) {
        let area = self.groups_area;
        let position = self.prefs.tab_bar_position;
        let Some(wt) = self.selected_tabs_mut() else {
            return;
        };
        let Some((from, index)) = wt.locate_pane(PaneId(drag.key)) else {
            return;
        };
        let moved = match target {
            TabDrop::Insert { group, slot } => wt.move_tab(from, index, group, slot),
            TabDrop::Join { group } if group == from => false,
            TabDrop::Join { group } => wt.move_tab(from, index, group, usize::MAX),
            TabDrop::Split { group, side } => wt
                .move_tab_to_new_group(
                    from,
                    index,
                    group,
                    side,
                    area.to_core(),
                    min_group(position).to_core(),
                )
                .is_some(),
        };
        if moved {
            self.mark_changed();
        }
    }

    /// Group `group`'s body: its active tab's panes, laid out in `area` (the body inside the
    /// gap), each a rounded card on the window background; the focused one is outlined in
    /// the accent and the others are dimmed. Only the focused group's focused pane takes the
    /// keyboard; a click elsewhere focuses that pane (and its group). Returns the clicks for
    /// the caller to act on once every group is drawn.
    fn panes(
        &mut self,
        ui: &mut egui::Ui,
        body: Rect,
        area: Rect,
        group: GroupId,
        group_focused: bool,
    ) -> PaneClicks {
        let painter = ui.painter_at(body);
        if self.epoch_pending {
            // No session id is safe to draw, resize or scroll until the epoch is known.
            empty_state(&painter, area, "reconnecting…");
            return PaneClicks::default();
        }
        let Some(sel) = self.layout.selected.clone() else {
            empty_state(&painter, area, "⌘O add a repo");
            return PaneClicks::default();
        };
        let Some(tab) = self
            .layout
            .worktrees
            .get(&sel)
            .and_then(|w| w.group(group))
            .and_then(|g| g.tabs.get(g.active))
            .cloned()
        else {
            empty_state(&painter, area, "⌘T new tab");
            return PaneClicks::default();
        };
        let painter = ui.painter_at(area);
        // The outer gap swallows clicks: they focus no pane (see `divider_drag`).
        for (i, strip) in gap_strips(body, area).into_iter().enumerate() {
            if strip.is_positive() {
                ui.interact(
                    strip,
                    egui::Id::unique(("22nd-pane-gap", group.0, i)),
                    Sense::click(),
                );
            }
        }
        let mut out = PaneClicks::default();
        let prefs = self.prefs;
        let metrics = pane_metrics(prefs.pane_style);
        let zoomable = tab.leaves().len() > 1;
        for (pane, rect) in tab
            .layout(area.to_core())
            .into_iter()
            .map(|(p, r)| (p, r.to_egui()))
        {
            let Some(session) = tab
                .leaves()
                .into_iter()
                .find(|(p, _)| *p == pane)
                .map(|(_, s)| s)
            else {
                continue;
            };
            let focused = pane == tab.focused && group_focused;
            let fill = if focused { t().pane } else { t().pane_inactive };
            painter.rect_filled(rect, pane_radius(), fill);
            // Hidden gives the terminal the whole pane; OnHover keeps the row so the grid
            // never resizes when the pointer comes and goes.
            let head_h = if prefs.pane_header == Visibility::Hidden {
                0.0
            } else {
                metrics.header_h
            };
            let head = Rect::from_min_size(rect.min, egui::vec2(rect.width(), head_h));
            let body = Rect::from_min_max(egui::pos2(rect.min.x, head.max.y), rect.max);
            let zoomed = tab.zoomed == Some(pane);
            let show_head = match prefs.pane_header {
                Visibility::Always => true,
                Visibility::OnHover => ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| {
                    rect.contains(p) && ui.ctx().layer_id_at(p).is_none_or(|l| l == ui.layer_id())
                }),
                Visibility::Hidden => false,
            };
            if show_head {
                if let Some(cmd) = self.pane_header(
                    ui,
                    head,
                    (group, pane),
                    session,
                    focused,
                    (zoomed, zoomable),
                ) {
                    out.header = Some((pane, cmd));
                }
            }
            if is_provisional(session) {
                if focused {
                    outline_pane(&painter, rect, prefs.active_outline);
                }
                painter.text(
                    body.center(),
                    Align2::CENTER_CENTER,
                    "starting…",
                    mono(draw::ui_size()),
                    t().faint,
                );
                continue;
            }
            // The terminal takes the whole body; the agent facts live in the status line.
            let term_rect = body;
            let backend = Arc::clone(&self.scoped);
            let platform = self.platform;
            let band_here = self.accounts_band_here();
            let view = self.views.entry(session).or_insert_with(|| {
                let mut v = TerminalView::new(backend, session);
                v.set_platform(platform);
                v
            });
            // The open ⚙ popover keeps the keys (its Esc must not reach the shell).
            let keyboard = self.dialog.is_none()
                && !band_here
                && self.launcher.is_none()
                && !self.popover.is_open();
            let level = if focused {
                1.0
            } else {
                prefs.dim_level(t().src)
            };
            view.set_pane(fill, level, metrics.pad);
            view.set_look(TermLook {
                font_size: prefs.font_size,
                improve_contrast: prefs.improve_contrast,
                cursor: prefs.cursor_style,
                blink: prefs.cursor_blink,
            });
            let resp = view.ui(ui, term_rect, focused && keyboard);
            if !focused && (resp.clicked() || resp.drag_started() || view.bar_pressed()) {
                out.focus = Some(pane);
            }
            if focused {
                // Over the terminal, which draws to the same layer.
                outline_pane(&painter, rect, prefs.active_outline);
            }
        }
        // Dividers last so their drag strips sit above the terminals. Nothing is drawn: the
        // gap shows the window background. A zoomed tab has none.
        let dividers = if tab.zoomed.is_some() {
            Vec::new()
        } else {
            tab.dividers(area.to_core())
        };
        for (path, div, dir) in dividers {
            let id = egui::Id::unique(("22nd-divider", group.0, &path));
            if let Some(ratio) = divider_drag(
                ui,
                div.to_egui(),
                dir,
                id,
                tab.split_area(&path, area.to_core()).map(ToEgui::to_egui),
            ) {
                if let Some(t) = self.group_tab_mut(group) {
                    t.set_ratio(&path, ratio);
                }
                self.mark_changed();
            }
        }
        out
    }

    /// How long `session`'s run has gone (seconds), for `running · 4m`: since its foreground
    /// process started when its detail is known, else since the run was first seen. `now` is
    /// egui time, `now_unix` the wall clock.
    fn run_age(&self, session: SessionId, now: f64, now_unix: u64) -> Option<f64> {
        match self.details.get(&session) {
            Some(d) => Some(now_unix.saturating_sub(d.fg_started_unix) as f64),
            None => self.run_since.get(&session).map(|t| (now - t).max(0.0)),
        }
    }

    /// The selected worktree's groups, tabs, panes and focus (not the split ratios), to check
    /// that drawing one group changes none.
    #[cfg(test)]
    fn group_shape(&self) -> Option<String> {
        let wt = self.layout.selected.as_ref()?;
        let wt = self.layout.worktrees.get(wt)?;
        let groups: Vec<_> = wt
            .groups()
            .iter()
            .map(|g| {
                let tabs: Vec<_> = g
                    .tabs
                    .iter()
                    .map(|t| (t.leaves(), t.focused, t.zoomed))
                    .collect();
                (g.id, g.active, tabs)
            })
            .collect();
        Some(format!("{:?} {groups:?}", wt.focused))
    }

    /// `(repo name, branch, dirty)` for a worktree's pane headers.
    fn header_parts(&self, wt: &Path) -> (String, Option<String>, bool) {
        match self.snapshot.find(wt) {
            Some((r, w)) => (
                r.repo.name.clone(),
                w.worktree.branch.clone(),
                w.status.as_ref().is_some_and(|s| s.dirty_files > 0),
            ),
            None => (dir_name(wt), None, false),
        }
    }

    /// The Rex pane header, on the pane's own background: program icon and title on the left;
    /// status text and mark, then split right / split down / maximize (restore; only when
    /// `zoomable`, a tab of more than one pane) / close on the right. A narrow pane drops buttons from the left (see [`header_fit`]) before its
    /// title is cut. Returns the command of the button clicked, for `pane` (in `group`).
    fn pane_header(
        &self,
        ui: &mut egui::Ui,
        head: Rect,
        (group, pane): (GroupId, PaneId),
        session: SessionId,
        focused: bool,
        (zoomed, zoomable): (bool, bool),
    ) -> Option<Command> {
        let painter = ui.painter_at(head);
        let info = self.infos.get(&session);
        let status = if is_provisional(session) {
            PaneStatus::None
        } else {
            self.pane_statuses
                .get(&session)
                .copied()
                .unwrap_or(PaneStatus::None)
        };
        let now = ui.input(|i| i.time);
        let age = self.run_age(session, now, status_line::now_unix());
        let status_text = pane_header_right(status, age);
        // Idle and no agent show nothing, as on the tab capsule.
        let mark = Option::<twenty2nd_ui::status_mark::MarkKind>::from(status)
            .filter(|_| status.shows_mark());
        let title = tabs::display_title(info, &self.shell);
        let title_font = twenty2nd_ui::fonts::strong(HEADER_TITLE_SIZE);
        let status_font = mono(HEADER_STATUS_SIZE);
        let title_w = draw::width(&painter, &title, title_font.clone());
        let status_w = status_text.as_ref().map_or(0.0, |(s, _)| {
            draw::width(&painter, reserved_status(s), status_font.clone())
        });
        let fit = header_fit(head.width(), title_w, status_w, mark.is_some(), zoomable);
        let y = head.center().y;

        // Right to left: buttons, mark, status text.
        let mut x = head.max.x - HEADER_RIGHT_INSET;
        let mut clicked = None;
        for (i, b) in fit.buttons.iter().rev().enumerate() {
            if i > 0 {
                x -= HEADER_BTN_GAP;
            }
            let r = Rect::from_min_size(
                egui::pos2(x - HEADER_BTN, y - HEADER_BTN / 2.0),
                egui::Vec2::splat(HEADER_BTN),
            );
            x = r.min.x;
            let (icon, tip, cmd) = b.spec(zoomed, self.platform);
            let id = egui::Id::unique(("22nd-pane-header", group.0, pane.0, *b as u8));
            let resp = ui
                .interact(r, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tip);
            let color = if resp.hovered() {
                painter.rect_filled(r, HEADER_BTN_RADIUS, t().surface);
                t().fg
            } else {
                t().faint
            };
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                icon.to_string(),
                twenty2nd_ui::fonts::icon(HEADER_ICON_GLYPH),
                color,
            );
            if resp.clicked() {
                clicked = Some(cmd);
            }
        }
        if !fit.buttons.is_empty() {
            x -= HEADER_BTN_LEAD;
        }
        if let Some(kind) = mark {
            let c = egui::pos2(x - HEADER_MARK / 2.0, y);
            twenty2nd_ui::status_mark::status_mark(&painter, c, kind, now, t());
            x -= HEADER_MARK + HEADER_MARK_GAP;
        }
        if let (true, Some((text, color))) = (fit.status, status_text) {
            let g = painter.layout_no_wrap(text, status_font, color);
            painter.galley(egui::pos2(x - g.size().x, y - g.size().y / 2.0), g, color);
            // The title keeps clear of the reserved width, so it is not re-cut as the age ticks.
            x -= status_w.max(0.0);
        }
        // The title keeps clear of whatever is rightmost of it (as `header_fit` counts).
        x -= HEADER_STATUS_GAP;

        // Left: program icon, then the title cut to what is left.
        let left = head.min.x + LAYOUT_PANE_PAD_X;
        let icon_r = Rect::from_center_size(
            egui::pos2(left + HEADER_ICON / 2.0, y),
            egui::Vec2::splat(HEADER_ICON),
        );
        tabs::paint_logo(
            &painter,
            icon_r,
            tabs::Program::of(info.and_then(|i| i.status.agent)),
            HEADER_ICON,
            None,
        );
        let title_x = icon_r.max.x + HEADER_ICON_GAP;
        let room = x - title_x;
        if room > 0.0 {
            let shown = draw::fit_width(&painter, &title, title_font.clone(), room);
            let color = if focused { t().fg } else { t().dim };
            painter.text(
                egui::pos2(title_x, y),
                Align2::LEFT_CENTER,
                shown,
                title_font,
                color,
            );
        }
        clicked
    }

    /// Read `wt`'s diff stat on the job thread when the cached one is missing or older than
    /// `REFRESH_INTERVAL`, only while the window is focused.
    fn want_diff(&mut self, ui: &egui::Ui, wt: &Path) {
        if let Some(h) = &mut self.diff_job {
            if let Some((path, d)) = h.try_take() {
                self.diff = Some((path, Instant::now(), d));
                self.diff_job = None;
            }
        }
        let fresh = self
            .diff
            .as_ref()
            .is_some_and(|(p, at, _)| p == wt && at.elapsed() < DIFF_MAX_AGE);
        if fresh || self.diff_job.is_some() || !ui.input(|i| i.focused) {
            return;
        }
        let ws = Arc::clone(&self.ws);
        let path = wt.to_owned();
        self.diff_job = Some(self.jobs.spawn(move || {
            let d = ws.diffstat(&path).ok();
            (path, d)
        }));
    }

    /// Facts about the focused pane of the selected worktree for the status line.
    fn focus_facts(&self, now_unix: u64) -> status_line::Focus {
        let mut f = status_line::Focus::default();
        let Some(sel) = self.layout.selected.as_deref() else {
            return f;
        };
        let wt = self.snapshot.find(sel).and_then(|(_, w)| w.status.as_ref());
        f.branch = wt.and_then(|w| w.branch.clone());
        f.diff = self
            .diff
            .as_ref()
            .filter(|(p, _, _)| p == sel)
            .and_then(|(_, _, d)| *d)
            .filter(|d| d.files > 0)
            .map(|d| status_line::diff_text(d.insertions, d.deletions, d.files));
        if f.diff.is_none() {
            // No diffstat yet (or it failed): the dirty-file count stands in.
            f.diff = wt
                .filter(|w| w.dirty_files > 0)
                .map(|w| status_line::changed_text(w.dirty_files));
        }
        f.sync = wt.filter(|w| w.has_upstream).map(|w| (w.ahead, w.behind));
        // The focused group's active tab's focused pane.
        let Some(id) = self.focused_pane_session() else {
            return f;
        };
        if let Some(info) = self.infos.get(&id) {
            f.state = self.pane_badge(id);
            if let Some(agent) = info.status.agent {
                let (name, tool) = match agent {
                    AgentKind::Claude => ("claude", Tool::Claude),
                    AgentKind::Codex => ("codex", Tool::Codex),
                };
                f.agent = Some(name);
                // The account the agent was launched with, not the picker's current one.
                (f.account, f.account_ref) = self.launched_account(tool, id);
            }
        }
        // pid and uptime belong to the agent (an uptime ticks every second, so a plain shell
        // does not get one: idle stays idle).
        if let (Some(d), Some(_)) = (self.session_detail(id), f.agent) {
            f.pid = Some(d.fg_pid);
            f.uptime = Some(status_line::uptime(d.fg_started_unix, now_unix));
        }
        f
    }

    /// The status-line account fact and the quota account of the agent running in session
    /// `id`: what it was launched with, or `—` when that cannot be established.
    fn launched_account(
        &self,
        tool: Tool,
        id: SessionId,
    ) -> (Option<Option<String>>, Option<twenty2nd_usage::AccountRef>) {
        use crate::session_accounts::Launched;
        match self.agent_accounts.get(id) {
            // Not recorded: the accounts are off, or not loaded yet. No badge.
            None => (None, None),
            Some(Launched::Unknown) => (Some(Some("—".to_owned())), None),
            Some(Launched::System) => (Some(None), Some(twenty2nd_usage::AccountRef::System)),
            Some(Launched::Account(a)) => {
                let label = self
                    .accounts
                    .states()
                    .into_iter()
                    .find(|s| s.tool == tool)
                    .and_then(|s| s.accounts.into_iter().find(|x| &x.id == a))
                    .map_or_else(|| a.to_string(), |x| x.label);
                (
                    Some(Some(label)),
                    Some(twenty2nd_usage::AccountRef::Account(a.clone())),
                )
            }
        }
    }

    fn status_model(&self, model: &SidebarModel) -> StatusModel {
        let mut m = StatusModel {
            running: model.counts.running,
            waiting: model.counts.waiting,
            done: model.counts.done,
            ptys: self.infos.len(),
            ..StatusModel::default()
        };
        if let Some(sel) = &self.layout.selected {
            let (repo, branch, _) = self.header_parts(sel);
            m.location = Some(match branch {
                Some(b) => format!("{repo}:{b}"),
                None => repo,
            });
            if let Some(wt) = self.layout.worktrees.get(sel) {
                // The focused group's tabs.
                let wt = wt.focused_group();
                m.tabs = wt
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        let name = t
                            .focused_session()
                            .map_or_else(String::new, |s| self.name_of(s));
                        tabs::tab_label(i, &name, i == wt.active)
                    })
                    .collect();
            }
        }
        if self.epoch_pending || matches!(self.backend.connection(), ConnectionState::Reconnecting)
        {
            m.notices.push(Notice::Reconnecting);
        }
        if let ConnectionState::Lost(why) = self.backend.connection() {
            m.notices.push(Notice::Lost(why));
        }
        for text in [
            self.message.as_deref(),
            self.banner.as_deref(),
            self.accounts.banner(),
        ]
        .into_iter()
        .flatten()
        {
            m.notices.push(Notice::Warning(text.to_owned()));
        }
        m
    }

    fn status_line(&mut self, ui: &mut egui::Ui, rect: Rect, model: &SidebarModel) {
        if let Some(sel) = self.layout.selected.clone() {
            self.want_diff(ui, &sel);
        }
        let mut m = self.status_model(model);
        m.notify = Some(self.notify.chip());
        m.focus = self.focus_facts(status_line::now_unix());
        m.quota = model.quota.clone();
        m.show_quota = self.prefs.show_quota_in_status_bar;
        let (hour, minute, second) = status_line::local_time();
        m.clock = status_line::clock_text(hour, minute);
        // The clock (and an uptime) only move while someone can see them.
        if ui.input(|i| i.focused) {
            let wait = if m.focus.uptime.is_some() {
                1
            } else {
                u64::from(60 - second.min(59))
            };
            ui.ctx().request_repaint_after(Duration::from_secs(wait));
        }
        let (diff_clicked, actions) = status_line::status_line(ui, rect, &m);
        self.notify_status_actions(&actions);
        if diff_clicked {
            self.open_changes();
        }
    }
}

impl WorkspaceView {
    fn open_add_repo(&mut self) {
        self.dialog = Some(Dialog::AddRepo {
            fresh: true,
            input: String::new(),
            error: None,
            busy: None,
        });
    }

    fn open_new_worktree(&mut self, root: &Path) {
        let Some(r) = self.snapshot.repos.iter().find(|r| r.repo.root == root) else {
            return;
        };
        let ws = Arc::clone(&self.ws);
        let repo = root.to_owned();
        let loading = self.jobs.spawn(move || ws.branches(&repo));
        self.dialog = Some(Dialog::NewWorktree {
            fresh: true,
            repo: root.to_owned(),
            repo_name: r.repo.name.clone(),
            existing: false,
            name: String::new(),
            base: String::new(),
            filter: String::new(),
            branches: None,
            loading: Some(loading),
            error: None,
            busy: None,
        });
    }

    fn open_delete(&mut self, repo: &Path, worktree: &Path) {
        let ws = Arc::clone(&self.ws);
        let (root, wt) = (repo.to_owned(), worktree.to_owned());
        let loading = self
            .jobs
            .spawn(move || dialogs::delete_preview(&*ws, &root, &wt));
        let terminals = self.terminals_in(worktree);
        self.dialog = Some(Dialog::Delete {
            repo: repo.to_owned(),
            worktree: worktree.to_owned(),
            terminals,
            preview: None,
            loading: Some(loading),
            verifying: None,
            stopping: None,
            note: None,
            error: None,
            busy: None,
        });
    }

    /// Terminals open in `wt`, from what the view already knows (no backend call): its panes
    /// plus live sessions tagged with it.
    fn terminals_in(&self, wt: &Path) -> usize {
        let mut ids: BTreeSet<SessionId> = dialogs::layout_sessions(&self.layout, wt)
            .into_iter()
            .collect();
        let tag = tag_of(wt);
        ids.extend(self.infos.values().filter(|i| i.tag == tag).map(|i| i.id));
        ids.len()
    }

    /// Delete was pressed: take a fresh preview first. Only when it still shows what the user
    /// saw (same branch, same commit) do terminals stop and git delete (`delete_verified`).
    fn confirm_delete(&mut self) {
        if let Some(Dialog::Delete {
            repo,
            worktree,
            verifying,
            note,
            ..
        }) = &mut self.dialog
        {
            *note = None;
            let ws = Arc::clone(&self.ws);
            let (root, wt) = (repo.clone(), worktree.clone());
            *verifying = Some(
                self.jobs
                    .spawn(move || dialogs::delete_preview(&*ws, &root, &wt)),
            );
        }
    }

    /// Stop the worktree's terminals, then delete it on the job thread, passing the confirmed
    /// branch and commit so git refuses if they changed meanwhile.
    fn delete_verified(&mut self) {
        let Some(Dialog::Delete {
            worktree,
            preview: Some(Ok(_)),
            stopping,
            note,
            ..
        }) = &mut self.dialog
        else {
            return;
        };
        if self.epoch_pending {
            // A note, not an error: Delete works again once the daemon answers.
            *note = Some("waiting for the daemon; press Delete again".to_owned());
            return;
        }
        // A shell already on its way to the daemon would start in a worktree being deleted,
        // after its sessions were looked up: wait until it exists (it is then stopped with the
        // others). One still queued here never starts once cancelled below.
        let tag = tag_of(worktree);
        if self
            .pending_spawns
            .iter()
            .any(|p| p.tag == tag && matches!(p.job, SpawnJob::Running(_)))
        {
            *note = Some(STARTING_NOTE.to_owned());
            return;
        }
        // Sessions die first (they may hold files open in the worktree); if one cannot be
        // stopped the delete does not start. The kills (and the session lookup) run off the
        // UI thread; `terminals_stopped` continues.
        let wt = worktree.clone();
        let ids = dialogs::layout_sessions(&self.layout, &wt);
        let (starting, live): (Vec<SessionId>, Vec<SessionId>) =
            ids.into_iter().partition(|id| is_provisional(*id));
        for p in &mut self.pending_spawns {
            if starting.contains(&p.placeholder) || p.tag == tag {
                p.cancelled = true;
            }
        }
        let backend = Arc::clone(&self.scoped);
        // On `kill_jobs`, after every pane close this view already started: a closed pane's
        // agent may still be exiting in the worktree, and the delete must wait for it.
        *stopping = Some((
            self.epoch,
            self.kill_jobs
                .spawn(move || dialogs::stop_worktree_sessions(&*backend, live, &wt)),
        ));
        self.sessions_gen += 1;
    }

    /// The worktree's terminals are stopped: let git delete it with the confirmed branch and
    /// commit, so git refuses if they changed meanwhile. Its layout entry is forgotten only
    /// once git has deleted it (`DialogOutcome::Deleted`).
    fn terminals_stopped(&mut self, ids: Vec<SessionId>) {
        let Some(Dialog::Delete {
            repo,
            worktree,
            preview: Some(Ok(shown)),
            busy,
            ..
        }) = &mut self.dialog
        else {
            return;
        };
        let shown = shown.clone();
        for id in ids {
            self.attached.remove(&id);
            self.views.remove(&id);
            self.infos.remove(&id);
        }
        self.sessions_gen += 1;
        self.infos_at = None;
        let ws = Arc::clone(&self.ws);
        let (repo, wt) = (repo.clone(), worktree.clone());
        *busy = Some(
            self.jobs
                .spawn(move || dialogs::delete_if_still_confirmed(&*ws, &repo, &wt, &shown)),
        );
    }

    fn dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let home = self.home.clone().unwrap_or_else(|| PathBuf::from("/"));
        let caption = match &dialog {
            Dialog::AddRepo { .. } => "git repo or folder".to_owned(),
            Dialog::NewWorktree { repo_name, .. } => format!("in {repo_name}"),
            Dialog::Delete { .. } => "worktree + branch".to_owned(),
            Dialog::Close { tab: true, .. } => "tab".to_owned(),
            Dialog::Close { tab: false, .. } => "pane".to_owned(),
        };
        let spec = match &dialog {
            Dialog::AddRepo { .. } => band::BandSpec {
                tone: band::Tone::Primary,
                icon: Icon::FolderPlus,
                kind: "add",
                title: "add repo",
                caption: &caption,
            },
            Dialog::NewWorktree { .. } => band::BandSpec {
                tone: band::Tone::Primary,
                icon: Icon::GitBranchPlus,
                kind: "create",
                title: "worktree",
                caption: &caption,
            },
            Dialog::Delete { .. } => band::BandSpec {
                tone: band::Tone::Destructive,
                icon: Icon::Trash2,
                kind: "destructive",
                title: "delete",
                caption: &caption,
            },
            Dialog::Close { .. } => band::BandSpec {
                tone: band::Tone::Destructive,
                icon: Icon::CircleStop,
                kind: "destructive",
                title: "close",
                caption: &caption,
            },
        };
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let area = self.panes_area;
        let inner = band::band(ctx, area, "22nd-dialog", &spec, |ui| {
            match &mut dialog {
                Dialog::AddRepo {
                    fresh,
                    input,
                    error,
                    busy,
                } => {
                    let out = add_repo_ui(
                        ui,
                        (&self.jobs, &self.ws),
                        &home,
                        *fresh,
                        input,
                        error,
                        busy,
                    );
                    *fresh = false;
                    out
                }
                Dialog::NewWorktree {
                    fresh,
                    repo,
                    repo_name: _,
                    existing,
                    name,
                    base,
                    filter,
                    branches,
                    loading,
                    error,
                    busy,
                } => {
                    if let Some(r) = loading.as_mut().and_then(|h| h.try_take()) {
                        *branches = Some(r);
                        *loading = None;
                    }
                    let first = std::mem::take(fresh);
                    new_worktree_ui(
                        ui,
                        &self.jobs,
                        &self.ws,
                        NewWorktreeFields {
                            fresh: first,
                            repo,
                            existing,
                            name,
                            base,
                            filter,
                            branches,
                            error,
                            busy,
                        },
                    )
                }
                Dialog::Delete {
                    repo,
                    worktree,
                    terminals,
                    preview,
                    loading,
                    verifying,
                    stopping,
                    note,
                    error,
                    busy,
                    ..
                } => {
                    if let Some(r) = loading.as_mut().and_then(|h| h.try_take()) {
                        *preview = Some(r);
                        *loading = None;
                    }
                    let mut verified = false;
                    if let Some(fresh) = verifying.as_mut().and_then(|h| h.try_take()) {
                        *verifying = None;
                        match preview.as_ref().and_then(|p| p.as_ref().ok()) {
                            Some(shown) => match dialogs::still_confirmed(shown, fresh) {
                                Ok(()) => verified = true,
                                Err(fresh) => {
                                    *preview = Some(fresh);
                                    *note = Some(dialogs::CHANGED_NOTE.to_owned());
                                    *terminals = self.terminals_in(worktree);
                                }
                            },
                            None => *preview = Some(fresh),
                        }
                    }
                    let mut deleted = false;
                    if let Some(r) = busy.as_mut().and_then(|h| h.try_take()) {
                        *busy = None;
                        match r {
                            Ok(()) => deleted = true,
                            // git refused: the worktree changed between the check and
                            // the delete. Show what it is now.
                            Err(WorkspaceError::ChangedSinceConfirmed(_)) => {
                                *preview = None;
                                *note = Some(dialogs::CHANGED_NOTE.to_owned());
                                *terminals = self.terminals_in(worktree);
                                let ws = Arc::clone(&self.ws);
                                let (root, wt) = (repo.clone(), worktree.clone());
                                *loading = Some(
                                    self.jobs
                                        .spawn(move || dialogs::delete_preview(&*ws, &root, &wt)),
                                );
                            }
                            Err(e) => *error = Some(e.to_string()),
                        }
                    }
                    let mut stopped = None;
                    if let Some((epoch, r)) = stopping
                        .as_mut()
                        .and_then(|(e, h)| h.try_take().map(|r| (*e, r)))
                    {
                        *stopping = None;
                        match r {
                            // The ids were another lineage's by now: what was stopped is
                            // not known, so git must not run.
                            Ok(_) if epoch != self.epoch || self.epoch_pending => {
                                *error = Some(dialogs::DAEMON_CHANGED.to_owned());
                            }
                            Ok(ids) => stopped = Some(ids),
                            Err(e) => *error = Some(e),
                        }
                    }
                    if deleted {
                        DialogOutcome::Deleted
                    } else if let Some(ids) = stopped {
                        DialogOutcome::TerminalsStopped(ids)
                    } else if verified {
                        DialogOutcome::DeleteVerified
                    } else {
                        let pending = verifying.is_some() || loading.is_some();
                        let status = if stopping.is_some() {
                            Some("stopping terminals…")
                        } else if busy.is_some() {
                            Some("deleting…")
                        } else {
                            None
                        };
                        delete_ui(ui, *terminals, preview, note, error, status, pending)
                    }
                }
                Dialog::Close { tab, agents, .. } => close_ui(ui, *tab, *agents),
            }
        });
        let busy = match &dialog {
            Dialog::AddRepo { busy, .. } => busy.is_some(),
            Dialog::NewWorktree { busy, .. } => busy.is_some(),
            Dialog::Delete {
                busy,
                verifying,
                stopping,
                ..
            } => busy.is_some() || verifying.is_some() || stopping.is_some(),
            Dialog::Close { .. } => false,
        };
        let wants_close = matches!(inner, DialogOutcome::Keep) && !busy && escape;
        let mut outcome = inner;
        if wants_close {
            outcome = DialogOutcome::Cancel;
        }
        match outcome {
            DialogOutcome::Keep => self.dialog = Some(dialog),
            DialogOutcome::Cancel => {}
            DialogOutcome::Created(path) => {
                self.pending_select = Some(path);
                self.start_refresh();
            }
            DialogOutcome::DeleteConfirmed => {
                self.dialog = Some(dialog);
                self.confirm_delete();
            }
            DialogOutcome::DeleteVerified => {
                self.dialog = Some(dialog);
                self.delete_verified();
            }
            DialogOutcome::TerminalsStopped(ids) => {
                self.dialog = Some(dialog);
                self.terminals_stopped(ids);
            }
            DialogOutcome::Deleted => {
                if let Dialog::Delete { worktree, .. } = &dialog {
                    dialogs::forget_worktree(&mut self.layout, worktree);
                    self.mark_changed();
                }
                self.start_refresh();
            }
            DialogOutcome::CloseConfirmed => {
                if let Dialog::Close {
                    panes,
                    tab,
                    epoch,
                    agents,
                } = dialog
                {
                    self.close_confirmed(panes, tab, epoch, agents);
                }
            }
        }
    }
}

fn error_line(ui: &mut egui::Ui, error: &Option<String>) {
    if let Some(e) = error {
        band::line(ui, Icon::TriangleAlert, t().waiting, e, t().waiting);
    }
}

/// A full-width frameless field (hairline underline, block cursor, `+` focus marks).
fn wide_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().text_edit_width = ui.available_width().min(560.0);
        twenty2nd_ui::widgets::field(ui, text, hint)
    })
    .inner
}

/// How the foot's buttons look this frame.
struct Foot<'a> {
    hint: &'a str,
    act: controls::Action,
    label: Option<&'a str>,
    key: Option<&'a str>,
    enabled: bool,
    /// Busy label (`stopping…`): the action plate is striped and takes no clicks.
    busy: Option<&'a str>,
    /// Focus Cancel when nothing has focus (destructive bands start there).
    focus_cancel: bool,
}

/// True during the first few passes after a band's foot appears (a band's first pass may be
/// discarded while it measures itself, so one pass is not enough to move focus).
fn band_opened_now(ui: &egui::Ui) -> bool {
    let key = egui::Id::unique("22nd-band-foot-pass");
    let pass = ui.ctx().cumulative_pass_nr();
    let first = ui.data_mut(|d| {
        let first = match d.get_temp::<(u64, u64)>(key) {
            Some((first, last)) if last + 1 >= pass => first,
            _ => pass,
        };
        d.insert_temp(key, (first, pass));
        first
    });
    pass <= first + 2
}

/// Cancel (`esc`) and the action, right-aligned. Returns (cancel, act).
fn buttons(ui: &mut egui::Ui, f: Foot<'_>) -> (bool, bool) {
    band::foot(ui, f.hint, |ui| {
        let mut plate = controls::plate(f.act, f.label);
        if let Some(key) = f.key {
            plate = plate.shortcut(key);
        }
        if let Some(busy) = f.busy {
            plate = plate.busy(true).busy_label(busy);
        }
        let act = ui
            .add_enabled_ui(f.enabled || f.busy.is_some(), |ui| plate.show(ui))
            .inner
            .clicked();
        let cancel = controls::plate(controls::Action::Cancel, None)
            .shortcut("esc")
            .show(ui);
        if f.focus_cancel && band_opened_now(ui) {
            cancel.request_focus();
        }
        (cancel.clicked(), act)
    })
}

fn add_repo_ui(
    ui: &mut egui::Ui,
    (jobs, ws): (&Jobs, &Arc<dyn Workspace>),
    home: &Path,
    fresh: bool,
    input: &mut String,
    error: &mut Option<String>,
    busy: &mut Option<JobHandle<WsResult<Repo>>>,
) -> DialogOutcome {
    if let Some(r) = busy.as_mut().and_then(|h| h.try_take()) {
        *busy = None;
        match r {
            Ok(repo) => return DialogOutcome::Created(repo.root),
            Err(e) => *error = Some(e.to_string()),
        }
    }
    band::line(
        ui,
        Icon::Folder,
        t().faint,
        "Path to a git repository or folder",
        t().dim,
    );
    let edit = wide_field(ui, input, "~/code/project");
    if fresh {
        edit.request_focus();
    }
    error_line(ui, error);
    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let (cancel, act) = buttons(
        ui,
        Foot {
            hint: "esc cancels · enter adds",
            act: controls::Action::AddRepo,
            label: None,
            key: Some("↵"),
            enabled: busy.is_none() && !input.trim().is_empty(),
            busy: busy.is_some().then_some("adding…"),
            focus_cancel: false,
        },
    );
    if cancel {
        return DialogOutcome::Cancel;
    }
    if (act || enter) && busy.is_none() && !input.trim().is_empty() {
        let path = dialogs::expand_tilde(input, home);
        let ws = Arc::clone(ws);
        *error = None;
        *busy = Some(jobs.spawn(move || ws.add_repo(&path)));
    }
    DialogOutcome::Keep
}

struct NewWorktreeFields<'a> {
    fresh: bool,
    repo: &'a PathBuf,
    existing: &'a mut bool,
    name: &'a mut String,
    base: &'a mut String,
    filter: &'a mut String,
    branches: &'a Option<WsResult<Vec<String>>>,
    error: &'a mut Option<String>,
    busy: &'a mut Option<JobHandle<WsResult<Worktree>>>,
}

fn new_worktree_ui(
    ui: &mut egui::Ui,
    jobs: &Jobs,
    ws: &Arc<dyn Workspace>,
    f: NewWorktreeFields<'_>,
) -> DialogOutcome {
    if let Some(r) = f.busy.as_mut().and_then(|h| h.try_take()) {
        *f.busy = None;
        match r {
            Ok(wt) => return DialogOutcome::Created(wt.path),
            Err(e) => *f.error = Some(e.to_string()),
        }
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (existing, label) in [(false, "new branch"), (true, "existing branch")] {
            let variant = if *f.existing == existing {
                twenty2nd_ui::plate::Variant::Secondary
            } else {
                twenty2nd_ui::plate::Variant::Ghost
            };
            let resp = twenty2nd_ui::plate::PlateButton::new(variant, label)
                .icon(if existing {
                    Icon::GitBranch
                } else {
                    Icon::GitBranchPlus
                })
                .small()
                .show(ui);
            if resp.clicked() {
                *f.existing = existing;
            }
        }
    });
    let mut enter = false;
    if !*f.existing {
        let edit = wide_field(ui, f.name, "branch name");
        if f.fresh {
            edit.request_focus();
        }
        enter |= edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        wide_field(ui, f.base, "base (empty = HEAD)");
    } else {
        wide_field(ui, f.filter, "filter branches");
        match f.branches {
            None => {
                band::line(
                    ui,
                    Icon::LoaderCircle,
                    t().faint,
                    "loading branches…",
                    t().faint,
                );
            }
            Some(Err(e)) => error_line(ui, &Some(e.to_string())),
            Some(Ok(list)) => {
                let needle = f.filter.to_lowercase();
                egui::ScrollArea::vertical()
                    .max_height(132.0)
                    .show(ui, |ui| {
                        for b in list.iter().filter(|b| b.to_lowercase().contains(&needle)) {
                            if branch_row(ui, b, *f.name == *b).clicked() {
                                *f.name = b.clone();
                            }
                        }
                    });
            }
        }
    }
    let valid = dialogs::validate_branch_name(f.name);
    if let (Err(why), false) = (valid, f.name.is_empty()) {
        error_line(ui, &Some(why.to_owned()));
    }
    error_line(ui, f.error);
    let ready = f.busy.is_none() && valid.is_ok();
    let (cancel, act) = buttons(
        ui,
        Foot {
            hint: "esc cancels · enter creates",
            act: controls::Action::CreateWorktree,
            label: None,
            key: Some("↵"),
            enabled: ready,
            busy: f.busy.is_some().then_some("creating…"),
            focus_cancel: false,
        },
    );
    if cancel {
        return DialogOutcome::Cancel;
    }
    if (act || enter) && ready {
        let source = if *f.existing {
            BranchSource::Existing {
                name: f.name.clone(),
            }
        } else {
            let base = f.base.trim();
            BranchSource::New {
                name: f.name.clone(),
                base: (!base.is_empty()).then(|| base.to_owned()),
            }
        };
        let ws = Arc::clone(ws);
        let repo = f.repo.clone();
        *f.error = None;
        *f.busy = Some(jobs.spawn(move || ws.create_worktree(&repo, &source)));
    }
    DialogOutcome::Keep
}

/// A branch in the existing-branch list: spec-sheet row, selected with the bar and fill.
fn branch_row(ui: &mut egui::Ui, name: &str, selected: bool) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, 0.0, t().selection);
            painter.rect_filled(
                Rect::from_min_size(rect.min, egui::vec2(2.0, rect.height())),
                0.0,
                t().fg,
            );
        } else if resp.hovered() {
            painter.rect_filled(rect, 0.0, t().surface);
        }
        painter.text(
            egui::pos2(rect.min.x + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            name,
            mono(draw::ui_size()),
            if selected { t().fg } else { t().dim },
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Icon and colour of one line of the delete preview (`dialogs::delete_message` copy).
fn delete_line_style(index: usize, line: &str) -> (Icon, Color32, Color32) {
    if index == 0 {
        (Icon::Folder, t().faint, t().fg)
    } else if line.starts_with("Branch ") || line.starts_with("Detached") {
        (Icon::GitBranch, t().faint, t().dim)
    } else if line.contains("terminal") {
        (Icon::CircleStop, t().error, t().error)
    } else if line.contains("will be lost") {
        (Icon::TriangleAlert, t().waiting, t().waiting)
    } else {
        (Icon::Check, t().faint, t().dim)
    }
}

fn delete_ui(
    ui: &mut egui::Ui,
    terminals: usize,
    preview: &Option<WsResult<DeletePreview>>,
    note: &Option<String>,
    error: &mut Option<String>,
    status: Option<&str>,
    pending: bool,
) -> DialogOutcome {
    let ready = match preview {
        None => {
            band::line(ui, Icon::LoaderCircle, t().faint, "checking…", t().faint);
            false
        }
        Some(Err(e)) => {
            error_line(ui, &Some(e.to_string()));
            false
        }
        Some(Ok(p)) => {
            for (i, line) in dialogs::delete_message(p, terminals).iter().enumerate() {
                let (icon, icon_color, color) = delete_line_style(i, line);
                band::line(ui, icon, icon_color, line, color);
            }
            true
        }
    };
    error_line(ui, note);
    error_line(ui, error);
    let label = (terminals > 0).then(|| {
        format!(
            "stop {terminals} terminal{} & delete",
            if terminals == 1 { "" } else { "s" }
        )
    });
    let (cancel, act) = buttons(
        ui,
        Foot {
            hint: "esc cancels · focus starts on cancel",
            act: controls::Action::DeleteWorktree,
            label: label.as_deref(),
            key: None,
            enabled: ready && !pending && status.is_none() && error.is_none(),
            busy: status,
            focus_cancel: true,
        },
    );
    if cancel && status.is_none() {
        return DialogOutcome::Cancel;
    }
    if act && status.is_none() {
        return DialogOutcome::DeleteConfirmed;
    }
    DialogOutcome::Keep
}

fn close_ui(ui: &mut egui::Ui, tab: bool, agents: usize) -> DialogOutcome {
    band::line(
        ui,
        Icon::CircleStop,
        t().error,
        &dialogs::close_message(agents),
        t().error,
    );
    let (cancel, act) = buttons(
        ui,
        Foot {
            hint: "esc cancels · enter stops and closes",
            act: controls::Action::StopAgentTerminal,
            label: Some(if tab {
                "stop & close tab"
            } else {
                "stop & close pane"
            }),
            key: Some("↵"),
            enabled: true,
            busy: None,
            // Enter confirms here (as before the restyle), so focus stays off Cancel.
            focus_cancel: false,
        },
    );
    if cancel {
        return DialogOutcome::Cancel;
    }
    if act || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        return DialogOutcome::CloseConfirmed;
    }
    DialogOutcome::Keep
}

impl Drop for WorkspaceView {
    fn drop(&mut self) {
        if self.changed_at.is_some() {
            self.save_now();
        }
        if self.settings_changed_at.is_some() {
            self.save_settings_now();
        }
    }
}

fn dir_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A divider's drag strip: the resize cursor on hover, and while dragged the ratio of the
/// pointer's place in `split` (the area the divider cuts).
/// `ratio` kept so that neither side of a split `extent` long is under `min` (no limit when
/// `extent` cannot hold two of them).
fn min_extent_ratio(ratio: f32, extent: f32, min: f32) -> f32 {
    if extent < 2.0 * min {
        return ratio;
    }
    ratio.clamp(min / extent, 1.0 - min / extent)
}

fn divider_drag(
    ui: &egui::Ui,
    div: Rect,
    dir: Dir,
    id: egui::Id,
    split: Option<Rect>,
) -> Option<f32> {
    // The strip covers the whole gap and a little of the panes either side.
    let hit = match dir {
        Dir::Right => div.expand2(egui::vec2((DIVIDER_HIT - DIVIDER) / 2.0, 0.0)),
        Dir::Down => div.expand2(egui::vec2(0.0, (DIVIDER_HIT - DIVIDER) / 2.0)),
    };
    // It takes clicks too, so a click in the gap focuses no pane (egui would otherwise give
    // it to the nearest terminal within its interact radius).
    let resp = ui.interact(hit, id, Sense::click_and_drag());
    let icon = match dir {
        Dir::Right => CursorIcon::ResizeHorizontal,
        Dir::Down => CursorIcon::ResizeVertical,
    };
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(icon);
    }
    if !resp.dragged() {
        return None;
    }
    // The pointer holds the middle of the gap: `split_rect` puts the gap's start at
    // `min + (extent - DIVIDER) * ratio`.
    let (pos, split) = (resp.interact_pointer_pos()?, split?);
    let half = DIVIDER / 2.0;
    Some(match dir {
        Dir::Right => (pos.x - split.min.x - half) / (split.width() - DIVIDER).max(1.0),
        Dir::Down => (pos.y - split.min.y - half) / (split.height() - DIVIDER).max(1.0),
    })
}

/// A pane's corner radius.
fn pane_radius() -> egui::CornerRadius {
    egui::CornerRadius::same(twenty2nd_ui::tokens::LAYOUT_PANE_RADIUS as u8)
}

/// Pane sizes that follow the pane style (spec §5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaneMetrics {
    /// The header row's height.
    pub header_h: f32,
    /// The terminal grid's inset inside the pane body.
    pub pad: f32,
}

/// Comfortable 36 / 16, Compact 26 / 8.
pub fn pane_metrics(style: PaneStyle) -> PaneMetrics {
    match style {
        PaneStyle::Comfortable => PaneMetrics {
            header_h: PANE_HEAD_H,
            pad: twenty2nd_ui::tokens::LAYOUT_PANE_PAD,
        },
        PaneStyle::Compact => PaneMetrics {
            header_h: 26.0,
            pad: 8.0,
        },
    }
}

/// The keyboard focus: a 1.5 pt line just inside the pane's rounded edge, in the chosen colour.
fn outline_pane(painter: &egui::Painter, rect: Rect, outline: Outline) {
    let color = match outline {
        Outline::Accent => t().accent,
        Outline::White => t().fg,
        Outline::Off => return,
    };
    painter.rect_stroke(
        rect,
        pane_radius(),
        egui::Stroke::new(1.5, color),
        egui::StrokeKind::Inside,
    );
}

/// The parts of `body` around `area` (inside it): top, bottom, left, right.
fn gap_strips(body: Rect, area: Rect) -> [Rect; 4] {
    let pos2 = egui::pos2;
    [
        Rect::from_min_max(body.min, pos2(body.max.x, area.min.y)),
        Rect::from_min_max(pos2(body.min.x, area.max.y), body.max),
        Rect::from_min_max(pos2(body.min.x, area.min.y), pos2(area.min.x, area.max.y)),
        Rect::from_min_max(pos2(area.max.x, area.min.y), pos2(body.max.x, area.max.y)),
    ]
}

/// Where a group's panes go in its `body`: inside the pane gap, except along an edge that
/// meets another group, where the group divider already is that gap. `column` is the area
/// the groups share; `bar` the group's tab bar (`Rect::NOTHING` when hidden), whose edge
/// keeps the gap.
fn pane_area(body: Rect, column: Rect, bar: Rect) -> Rect {
    let gap = twenty2nd_ui::tokens::LAYOUT_PANE_GAP;
    // A gap on the column's outer edges and on the edge the group's bar is on.
    let outer = |edge: f32, of_column: f32, of_bar: f32| {
        if (edge - of_column).abs() <= 0.5 || (edge - of_bar).abs() <= 0.5 {
            gap
        } else {
            0.0
        }
    };
    let min = egui::pos2(
        body.min.x + outer(body.min.x, column.min.x, bar.max.x),
        body.min.y + outer(body.min.y, column.min.y, bar.max.y),
    );
    let max = egui::pos2(
        body.max.x - outer(body.max.x, column.max.x, bar.min.x),
        body.max.y - outer(body.max.y, column.max.y, bar.min.y),
    );
    Rect::from_min_max(min, max.max(min))
}

/// Empty pane area: a pane card (no hatch: square diagonals would cut its rounded corners)
/// on the window background, with a prompt line `➜ ~ <hint>` and a block cursor.
fn empty_state(painter: &egui::Painter, card: Rect, hint: &str) {
    painter.rect_filled(card, pane_radius(), t().pane);
    let parts: [(&str, Color32, bool); 3] = [
        ("➜", t().running, false),
        (" ~ ", t().dim, false),
        (hint, t().faint, false),
    ];
    let w = parts
        .iter()
        .map(|(t, _, _)| draw::width(painter, t, mono(draw::ui_size())))
        .sum::<f32>();
    let cell = draw::width(painter, "M", mono(draw::ui_size()));
    let line = Rect::from_min_size(
        card.min + egui::vec2(LAYOUT_PANE_PAD_X - 8.0, LAYOUT_PANE_PAD_Y),
        egui::vec2(w + cell + 24.0, 24.0),
    );
    if !card.contains_rect(line) {
        return;
    }
    let end = spans(
        painter,
        egui::pos2(line.min.x + 8.0, line.center().y),
        &parts,
    );
    painter.rect_filled(
        Rect::from_min_size(
            egui::pos2(end + cell, line.center().y - 8.0),
            egui::vec2(cell, 16.0),
        ),
        0.0,
        t().fg,
    );
}

/// Pane header button: 26 x 26, radius 6, `surface` plate on hover.
pub(crate) const HEADER_BTN: f32 = 26.0;
pub(crate) const HEADER_BTN_RADIUS: u8 = 6;
/// Space between two header buttons.
const HEADER_BTN_GAP: f32 = 2.0;
/// Space between the status mark (or text) and the first button.
const HEADER_BTN_LEAD: f32 = 8.0;
/// The buttons' Lucide glyph size.
const HEADER_ICON_GLYPH: f32 = 15.0;
/// From the last button's plate to the pane's right edge.
const HEADER_RIGHT_INSET: f32 = 10.0;
/// The program icon (16 px logo or terminal glyph) and the space after it.
const HEADER_ICON: f32 = 16.0;
const HEADER_ICON_GAP: f32 = 8.0;
/// The status mark's box (the spinner's diameter) and the space before it.
const HEADER_MARK: f32 = 11.0;
const HEADER_MARK_GAP: f32 = 6.0;
/// Space between the title and whatever is right of it (status text, mark or a button).
const HEADER_STATUS_GAP: f32 = 12.0;
const HEADER_TITLE_SIZE: f32 = 14.0;
const HEADER_STATUS_SIZE: f32 = 11.0;
/// A title is cut only below this width (or its own, when shorter); buttons go first.
const HEADER_TITLE_MIN: f32 = 96.0;
/// Close stays on a pane at least this wide.
const HEADER_CLOSE_MIN_W: f32 = 120.0;

/// What a click in a group's panes asks for, run once every group is drawn.
#[derive(Debug, Default)]
struct PaneClicks {
    /// A header button's command, for its pane.
    header: Option<(PaneId, Command)>,
    /// A click on an unfocused pane focuses it.
    focus: Option<PaneId>,
}

/// A pane header button, in the order they sit left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeaderButton {
    SplitRight,
    SplitDown,
    Zoom,
    Close,
}

impl HeaderButton {
    /// Glyph, tooltip (with the command's shortcut on `platform`) and command; the zoom
    /// button restores a `zoomed` pane.
    fn spec(self, zoomed: bool, platform: Platform) -> (Icon, String, Command) {
        let (icon, tip, cmd) = match self {
            HeaderButton::SplitRight => (Icon::Columns2, "Split right", Command::SplitRight),
            HeaderButton::SplitDown => (Icon::Rows2, "Split down", Command::SplitDown),
            HeaderButton::Zoom if zoomed => (Icon::Minimize2, "Restore", Command::ZoomPane),
            HeaderButton::Zoom => (Icon::Maximize2, "Maximize", Command::ZoomPane),
            HeaderButton::Close => (Icon::X, "Close pane", Command::ClosePane),
        };
        let key = crate::shortcuts::hint(platform, cmd);
        let tip = if key.is_empty() {
            tip.to_owned()
        } else {
            format!("{tip} {key}")
        };
        (icon, tip, cmd)
    }
}

/// What a pane header of a given width shows besides its icon and (possibly cut) title.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HeaderFit {
    buttons: Vec<HeaderButton>,
    /// The status text (the mark always stays).
    status: bool,
}

/// Fit a header `width` wide whose title is `title_w` and status text `status_w` wide
/// (0: none), with a status mark or not, and a maximize button when `zoom` (a tab of one
/// pane has none). While the title would be cut below
/// [`HEADER_TITLE_MIN`] (or its own width), split right, split down and maximize go in that
/// order, then the status text; close stays on a pane at least [`HEADER_CLOSE_MIN_W`] wide.
fn header_fit(width: f32, title_w: f32, status_w: f32, mark: bool, zoom: bool) -> HeaderFit {
    use HeaderButton as B;
    let fixed = LAYOUT_PANE_PAD_X + HEADER_ICON + HEADER_ICON_GAP + HEADER_RIGHT_INSET;
    let mark_w = if mark {
        HEADER_MARK + HEADER_MARK_GAP
    } else {
        0.0
    };
    let want = title_w.min(HEADER_TITLE_MIN);
    let close = width >= HEADER_CLOSE_MIN_W;
    let all: &[HeaderButton] = if zoom {
        &[B::SplitRight, B::SplitDown, B::Zoom, B::Close]
    } else {
        &[B::SplitRight, B::SplitDown, B::Close]
    };
    let has_status = status_w > 0.0;
    let mut tries: Vec<HeaderFit> = (0..all.len())
        .map(|drop| HeaderFit {
            buttons: all[drop..].to_vec(),
            status: has_status,
        })
        .collect();
    if has_status {
        tries.push(HeaderFit {
            buttons: vec![B::Close],
            status: false,
        });
    }
    let right = |f: &HeaderFit| {
        let n = f.buttons.len() as f32;
        let buttons = if n > 0.0 {
            n * HEADER_BTN + (n - 1.0) * HEADER_BTN_GAP + HEADER_BTN_LEAD
        } else {
            0.0
        };
        let status = if f.status {
            status_w + HEADER_STATUS_GAP
        } else {
            HEADER_STATUS_GAP
        };
        buttons + mark_w + status
    };
    let mut fit = tries
        .iter()
        .find(|f| width - fixed - right(f) >= want)
        .unwrap_or_else(|| tries.last().expect("at least one try"))
        .clone();
    if !close {
        fit.buttons.retain(|b| *b != B::Close);
    }
    fit
}

/// The header's status text and its colour (ruling R7 via [`PaneStatus`]): `running`, with
/// the run's age when known (`running · 4m`); `needs you`; `done`; nothing when quiet or
/// without an agent.
fn pane_header_right(status: PaneStatus, age_secs: Option<f64>) -> Option<(String, Color32)> {
    match status {
        PaneStatus::Running => Some((
            match age_secs {
                Some(a) => format!("running · {}", short_age(a)),
                None => "running".to_owned(),
            },
            t().running,
        )),
        PaneStatus::Waiting => Some(("needs you".to_owned(), t().waiting)),
        PaneStatus::Done => Some(("done".to_owned(), t().running)),
        PaneStatus::Idle | PaneStatus::None => None,
    }
}

/// The widest running text the header's fit reserves room for while the age ticks (monospace,
/// so the character count is the width).
const RUNNING_TEMPLATE: &str = "running · 59m";

/// What the header's fit measures for status `text`: a running text no wider than
/// [`RUNNING_TEMPLATE`] counts as the template, so the buttons do not come and go as the age
/// ticks (only past an hour can the text grow).
fn reserved_status(text: &str) -> &str {
    if text.starts_with("running") && text.chars().count() <= RUNNING_TEMPLATE.chars().count() {
        RUNNING_TEMPLATE
    } else {
        text
    }
}

/// `42s`, `4m`, `1h 2m`.
fn short_age(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        _ => format!("{}h {}m", s / 3600, s / 60 % 60),
    }
}

/// Remove this frame's app shortcuts from the input (so terminals never see them) and return
/// them.
fn take_commands(ui: &egui::Ui, platform: Platform) -> Vec<Command> {
    ui.ctx().input_mut(|i| {
        let mut out = Vec::new();
        // Windows: winit also reports the character of a left-Alt chord (Alt+Shift+= types
        // `+`), and egui-winit drops it only while Ctrl is held. A command taken from an Alt
        // chord takes that `Text` too, so nothing is typed.
        let mut drop_text = false;
        i.events.retain(|e| match e {
            Event::Key {
                key,
                physical_key,
                pressed: true,
                repeat,
                modifiers,
            } => {
                drop_text = false;
                let command = command_for_on(
                    platform,
                    // macOS Option changes the logical key (⌥T types `†`): with Option held the
                    // physical key is the one the shortcut names. Windows chords use the
                    // logical key.
                    if platform == Platform::Mac && modifiers.alt {
                        physical_key.unwrap_or(*key)
                    } else {
                        *key
                    },
                    *modifiers,
                );
                if command.is_some() {
                    drop_text = platform == Platform::Windows && modifiers.alt && !modifiers.ctrl;
                }
                match command {
                    // A held key must not close pane after pane, nor open or start tab after
                    // tab: only a fresh press counts.
                    Some(
                        Command::CloseTab
                        | Command::ClosePane
                        | Command::OpenLauncher
                        | Command::NewClaudeTab
                        | Command::NewCodexTab,
                    ) if *repeat => false,
                    Some(c) => {
                        out.push(c);
                        false
                    }
                    None => true,
                }
            }
            Event::Text(_) if drop_text => {
                drop_text = false;
                false
            }
            _ => true,
        });
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_proto::AgentState;

    /// R5 whole-app shape audit (`visual_check.rs`; needs this module's harness).
    mod visual_check {
        include!("visual_check.rs");
    }
    /// M5 tab groups through the whole view (`group_tests.rs`; needs this module's harness).
    mod group_tests {
        include!("group_tests.rs");
    }
    mod notify_view_tests {
        include!("notify_glue_tests.rs");
    }
    /// The final-review fix wave (`fix_tests.rs`).
    mod fix_tests {
        include!("fix_tests.rs");
    }
    /// The quick-open launcher through the whole view (`launcher_tests.rs`).
    mod launcher_tests {
        include!("launcher_tests.rs");
    }
    use twenty2nd_client::MemoryWorkspace;

    #[cfg(unix)]
    use crate::accounts_view::AccountAction;
    use crate::fake_backend::{lock, Call, FakeBackend};
    #[cfg(unix)]
    use std::ffi::OsStr;
    use twenty2nd_accounts::{AccountId, AccountsHome, SharedDirs, Tool};

    struct Harness {
        ctx: egui::Context,
        backend: Arc<FakeBackend>,
        view: WorkspaceView,
        _dir: tempfile::TempDir,
        time: f64,
        /// The window size every frame runs at.
        size: egui::Vec2,
        /// Held by the one test that runs a non-default UI text size (it is process-wide):
        /// every other Harness frame waits for it (ruling R1 pattern).
        text_size: Option<std::sync::RwLockWriteGuard<'static, ()>>,
    }

    /// Every Harness frame reads under this lock; [`Harness::large_text`] writes under it.
    static TEXT_SIZE_LOCK: std::sync::RwLock<()> = std::sync::RwLock::new(());

    fn wt(path: &str, branch: &str, is_main: bool) -> Worktree {
        Worktree {
            path: path.into(),
            branch: Some(branch.into()),
            head: "0".into(),
            is_main,
            locked: false,
            prunable: false,
        }
    }

    impl Harness {
        fn new() -> Harness {
            let ws = MemoryWorkspace::new(vec![(
                Repo {
                    name: "app".into(),
                    root: "/r/app".into(),
                    kind: RepoKind::Git,
                },
                vec![
                    Worktree {
                        path: "/r/app".into(),
                        branch: Some("main".into()),
                        head: "0".into(),
                        is_main: true,
                        locked: false,
                        prunable: false,
                    },
                    Worktree {
                        path: "/r/app-x".into(),
                        branch: Some("x".into()),
                        head: "0".into(),
                        is_main: false,
                        locked: false,
                        prunable: false,
                    },
                ],
            )]);
            Harness::with(ws)
        }

        fn with(ws: MemoryWorkspace) -> Harness {
            Harness::with_shared(Arc::new(ws))
        }

        fn with_shared(ws: Arc<MemoryWorkspace>) -> Harness {
            Harness::with_accounts(ws, None)
        }

        /// `accounts`: a home in a temp root (fake `$HOME`); its login `PATH` is a temp dir
        /// with no `claude`/`codex` in it, so nothing real ever runs.
        fn with_accounts(ws: Arc<MemoryWorkspace>, accounts: Option<Arc<AccountsHome>>) -> Harness {
            Harness::with_startup(ws, accounts, crate::accounts_panel::Startup::default())
        }

        fn with_startup(
            ws: Arc<MemoryWorkspace>,
            accounts: Option<Arc<AccountsHome>>,
            startup: crate::accounts_panel::Startup,
        ) -> Harness {
            Harness::seeded(ws, accounts, startup, |_, _| {})
        }

        /// `with_startup` where the panel's login `PATH` is `bin` (a dir holding fake tools).
        fn with_startup_on_path(
            ws: Arc<MemoryWorkspace>,
            accounts: Option<Arc<AccountsHome>>,
            startup: crate::accounts_panel::Startup,
            bin: PathBuf,
        ) -> Harness {
            let mut h = Harness::unstarted_on(ws, accounts, startup, |_, _| {}, Some(bin));
            let deadline = Instant::now() + Duration::from_secs(15);
            while !h.view.started && Instant::now() < deadline {
                h.frame(vec![]);
            }
            assert!(h.view.started, "snapshot never loaded");
            h.settle();
            h
        }

        /// `seed` gets the layout path and the backend (epoch 1) before the view starts.
        fn seeded(
            ws: Arc<MemoryWorkspace>,
            accounts: Option<Arc<AccountsHome>>,
            startup: crate::accounts_panel::Startup,
            seed: impl FnOnce(&Path, &FakeBackend),
        ) -> Harness {
            let mut h = Harness::unstarted(ws, accounts, startup, seed);
            let deadline = Instant::now() + Duration::from_secs(15);
            while !h.view.started && Instant::now() < deadline {
                h.frame(vec![]);
            }
            assert!(h.view.started, "snapshot never loaded");
            h.settle();
            h
        }

        /// The view before its first worktree is selected (no frame run yet).
        fn unstarted(
            ws: Arc<MemoryWorkspace>,
            accounts: Option<Arc<AccountsHome>>,
            startup: crate::accounts_panel::Startup,
            seed: impl FnOnce(&Path, &FakeBackend),
        ) -> Harness {
            Harness::unstarted_on(ws, accounts, startup, seed, None)
        }

        /// `login_path`: the dir the panel reads as the owner's login `PATH` (default: an
        /// empty one, so nothing real is ever found or run).
        fn unstarted_on(
            ws: Arc<MemoryWorkspace>,
            accounts: Option<Arc<AccountsHome>>,
            startup: crate::accounts_panel::Startup,
            seed: impl FnOnce(&Path, &FakeBackend),
            login_path: Option<PathBuf>,
        ) -> Harness {
            crate::test_env::isolate_git();
            let dir = crate::test_env::tempdir();
            let ctx = egui::Context::default();
            let backend = Arc::new(FakeBackend::default());
            backend.set_epoch(Some(1));
            seed(&dir.path().join("layout.json"), &backend);
            let epoch_of = Arc::clone(&backend);
            let mut view = WorkspaceView::new(
                &ctx,
                backend.clone(),
                ws,
                dir.path().join("layout.json"),
                true,
            );
            // The tests press Mac chords: pin the Mac table whatever the host.
            view.platform = Platform::Mac;
            // Tests see 22nd Dark whatever `TWENTY2ND_SCHEME` says.
            view.scheme_override = None;
            let settings = Settings {
                scheme: Scheme::Dark,
                ..Default::default()
            };
            view.set_settings(Arc::new(Mutex::new(settings)), dir.path().to_path_buf());
            let scope_of = Arc::clone(&backend);
            view.set_epoch_source(
                Arc::new(move || *lock(&epoch_of.epoch)),
                Arc::new(move |epoch| {
                    Arc::new(crate::fake_backend::ScopedFake {
                        inner: Arc::clone(&scope_of),
                        epoch,
                    }) as Arc<dyn Backend>
                }),
            );
            if let Some(home) = accounts {
                // Shells print a prompt at once, so login commands are typed right away.
                *lock(&backend.prompt_on_spawn) = true;
                let login_bin = login_path.unwrap_or_else(|| {
                    let empty_bin = dir.path().join("empty-bin");
                    std::fs::create_dir_all(&empty_bin).unwrap();
                    empty_bin
                });
                let probe: crate::accounts_panel::PathProbe =
                    Arc::new(move || Some(login_bin.clone().into_os_string()));
                view.set_accounts(AccountsPanel::start_with(
                    crate::egui_adapt::waker(&ctx),
                    home,
                    probe,
                    startup,
                ));
            }
            Harness {
                ctx,
                backend,
                view,
                _dir: dir,
                time: 0.0,
                size: egui::vec2(1280.0, 800.0),
                text_size: None,
            }
        }

        /// From now on this harness draws with `size` (saved in its settings), holding the
        /// text-size lock until it drops so no other Harness frame runs meanwhile; after each
        /// of its frames the process-wide size goes back to Medium.
        fn ui_text_size(&mut self, size: fonts::UiTextSize) {
            if self.text_size.is_none() {
                self.text_size = Some(TEXT_SIZE_LOCK.write().unwrap_or_else(|e| e.into_inner()));
            }
            lock_settings(&self.view.settings).ui_text_size = size;
        }

        fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
            let _read = self
                .text_size
                .is_none()
                .then(|| TEXT_SIZE_LOCK.read().unwrap_or_else(|e| e.into_inner()));
            let out = self.frame_unlocked(events);
            if self.text_size.is_some() {
                fonts::set_ui_text_size(fonts::UiTextSize::Medium);
            }
            out
        }

        fn frame_unlocked(&mut self, events: Vec<Event>) -> egui::FullOutput {
            self.time += 0.1;
            let input = egui::RawInput {
                events,
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                ..Default::default()
            };
            let view = &mut self.view;
            let mut out = self.ctx.run_ui(input, |ui| view.ui(ui));
            out.textures_delta.clear();
            out
        }

        fn click(&mut self, pos: egui::Pos2) {
            self.frame(vec![Event::PointerMoved(pos)]);
            let button = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
            self.frame(vec![]);
        }

        /// Run frames until every shell being started has its id (≤ 15 s).
        fn settle(&mut self) {
            let deadline = Instant::now() + Duration::from_secs(15);
            while !self.view.pending_spawns.is_empty() && Instant::now() < deadline {
                self.frame(vec![]);
                std::thread::sleep(Duration::from_millis(1));
            }
            self.frame(vec![]);
        }

        /// Press the chord that runs `c` on the view's platform (pinned to Mac in tests).
        fn command(&mut self, c: Command) {
            let (key, modifiers) = crate::shortcuts::chord_for(self.view.platform, c)
                .unwrap_or_else(|| panic!("{c:?} has no shortcut"));
            self.press(key, modifiers);
        }

        fn cmd(&mut self, key: egui::Key, shift: bool) {
            let modifiers = egui::Modifiers {
                mac_cmd: true,
                command: true,
                shift,
                ..Default::default()
            };
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            }]);
        }

        /// One key press with `modifiers`, then a frame without events.
        fn press(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
            // The release: egui reads a second press of a key still down as a repeat.
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            }]);
        }

        /// ⌘T, then Enter on the launcher's default row (Terminal): a new shell, as ⌘T was
        /// before the launcher.
        fn new_tab(&mut self) {
            self.command(Command::OpenLauncher);
            self.press(egui::Key::Enter, egui::Modifiers::NONE);
        }

        /// Run frames until `done` or 2 s pass.
        fn until(&mut self, mut done: impl FnMut(&WorkspaceView) -> bool) {
            // Generous: it only matters when the condition is never reached.
            let deadline = Instant::now() + Duration::from_secs(15);
            while !done(&self.view) && Instant::now() < deadline {
                self.frame(vec![]);
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(done(&self.view), "condition not reached within 15 s");
        }

        /// Wait out a sessions refresh already on its way. It was asked before the edit a test
        /// is about to make to `view.infos` and the backend, so applying it afterwards would
        /// overwrite the view's copy with the old answer (under load it can land many frames
        /// late). Any refresh started after this returns reads the edited backend.
        fn no_refresh_in_flight(&mut self) {
            self.until(|v| v.sessions_poll.is_none());
        }

        fn tab(&self) -> Tab {
            let sel = self.view.layout.selected.clone().unwrap();
            self.view.layout.worktrees[&sel]
                .active_tab()
                .unwrap()
                .clone()
        }
    }

    fn memory_ws() -> Arc<MemoryWorkspace> {
        Arc::new(MemoryWorkspace::new(vec![(
            Repo {
                name: "app".into(),
                root: "/r/app".into(),
                kind: RepoKind::Git,
            },
            vec![wt("/r/app", "main", true), wt("/r/app-x", "x", false)],
        )]))
    }

    fn delete_dialog(view: &WorkspaceView) -> Option<(Option<&DeletePreview>, Option<&str>, bool)> {
        match &view.dialog {
            Some(Dialog::Delete {
                preview,
                note,
                verifying,
                loading,
                stopping,
                busy,
                ..
            }) => Some((
                preview.as_ref().and_then(|p| p.as_ref().ok()),
                note.as_deref(),
                verifying.is_none() && loading.is_none() && stopping.is_none() && busy.is_none(),
            )),
            _ => None,
        }
    }

    /// A tab's capsule carries its focused session's display title and program, and the most
    /// urgent status of all its sessions.
    #[test]
    fn tab_info_carries_title_program_and_status() {
        let mut h = Harness::with_shared(memory_ws());
        h.view.select(Path::new("/r/app-x"));
        h.settle();
        let first = h.tab().leaves()[0].1;
        let running = twenty2nd_proto::AgentStatus {
            agent: Some(AgentKind::Codex),
            state: AgentState::Running,
            attention: false,
        };
        let set = |i: &mut SessionInfo| {
            i.status = running;
            i.title = Some("⠋ Theme colours".into());
        };
        h.no_refresh_in_flight();
        if let Some(i) = lock(&h.backend.infos).get_mut(&first) {
            set(i);
        }
        if let Some(i) = h.view.infos.get_mut(&first) {
            set(i);
        }
        h.frame(vec![]);
        let info = h.view.tab_info(&h.tab());
        assert_eq!(info.title, "Theme colours");
        assert_eq!(info.program, tabs::Program::Codex);
        assert_eq!(info.status, PaneStatus::Running);
        assert!(info.agent_running);
        // A shell split off and focused: its title and icon, the agent's status.
        h.cmd(egui::Key::D, true);
        h.settle();
        assert_ne!(h.tab().focused_session(), Some(first));
        let info = h.view.tab_info(&h.tab());
        assert_eq!(info.program, tabs::Program::Shell);
        assert_ne!(info.title, "Theme colours");
        assert_eq!(info.status, PaneStatus::Running);
    }

    /// A destructive band starts with focus on Cancel, shown by `+` marks, not a ring.
    #[test]
    fn delete_band_focuses_cancel() {
        let ws = memory_ws();
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view.select(Path::new("/r/app-x"));
        h.settle();
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        for _ in 0..3 {
            h.frame(vec![]);
        }
        let focused = h.ctx.memory(|m| m.focused());
        assert!(focused.is_some(), "nothing focused");
        let out = h.frame(vec![]);
        crate::sidebar::assert_frame_shapes(
            &out.shapes,
            h.view.platform,
            h.view.sidebar_hidden(),
            None,
        );
        // Escape still cancels.
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        h.frame(vec![]);
        assert!(h.view.dialog.is_none());
    }

    #[test]
    fn delete_rechecks_preview_before_stopping_terminals() {
        let ws = memory_ws();
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view.select(Path::new("/r/app-x"));
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        // An agent switches the worktree to another branch while the dialog is open.
        ws.checkout(Path::new("/r/app-x"), Some("precious"), "1");
        h.view.confirm_delete();
        h.until(|v| delete_dialog(v).is_some_and(|(_, _, idle)| idle));
        let (preview, note, _) = delete_dialog(&h.view).expect("dialog stays open");
        assert_eq!(preview.unwrap().branch.as_deref(), Some("precious"));
        assert_eq!(note, Some(dialogs::CHANGED_NOTE));
        assert!(!h.backend.calls().iter().any(|c| matches!(c, Call::Kill(_))));
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
        // Confirming the new preview deletes.
        h.view.confirm_delete();
        h.until(|v| v.dialog.is_none());
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
    }

    fn dirty(n: u32) -> WorktreeStatus {
        WorktreeStatus {
            branch: Some("x".into()),
            dirty_files: n,
            ..WorktreeStatus::default()
        }
    }

    #[test]
    fn delete_refused_when_more_files_would_be_lost() {
        let ws = memory_ws();
        ws.set_status(Path::new("/r/app-x"), dirty(2));
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view.select(Path::new("/r/app-x"));
        h.settle();
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        // An agent writes a third file while the dialog is open.
        ws.set_status(Path::new("/r/app-x"), dirty(3));
        h.view.confirm_delete();
        h.until(|v| delete_dialog(v).is_some_and(|(_, _, idle)| idle));
        let (preview, note, _) = delete_dialog(&h.view).expect("dialog stays open");
        assert_eq!(preview.unwrap().dirty_files, 3);
        assert_eq!(note, Some(dialogs::CHANGED_NOTE));
        assert!(!h.backend.calls().iter().any(|c| matches!(c, Call::Kill(_))));
        // Confirming the new count deletes (no livelock on an unchanged count).
        h.view.confirm_delete();
        h.until(|v| v.dialog.is_none());
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
    }

    #[test]
    fn delete_rechecks_losses_after_stopping_terminals() {
        let ws = memory_ws();
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view.select(Path::new("/r/app-x"));
        h.settle();
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        // The first re-check passed; the terminal writes a file and commits as it is stopped.
        ws.set_status(Path::new("/r/app-x"), dirty(1));
        ws.set_unpushed(Path::new("/r/app-x"), 1);
        h.view.delete_verified();
        h.until(|v| {
            delete_dialog(v).is_some_and(|(p, n, idle)| p.is_some() && n.is_some() && idle)
        });
        let (preview, note, _) = delete_dialog(&h.view).expect("dialog stays open");
        let preview = preview.unwrap();
        assert_eq!((preview.dirty_files, preview.unpushed_commits), (1, 1));
        assert_eq!(note, Some(dialogs::CHANGED_NOTE));
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
    }

    #[test]
    fn delete_aborts_when_the_daemon_changes_while_stopping_terminals() {
        let ws = memory_ws();
        let mut h = Harness::with_shared(Arc::clone(&ws));
        // A terminal of another client runs in the worktree; no pane of ours shows it.
        h.backend.add_session(SessionInfo {
            id: 99,
            tag: "/r/app-x".into(),
            title: None,
            size: SPAWN_SIZE,
            exit: None,
            status: Default::default(),
        });
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        *lock(&h.backend.delay) = Duration::from_millis(300);
        h.view.delete_verified();
        // Another daemon lineage answers while the terminals are being looked up.
        std::thread::sleep(Duration::from_millis(50));
        h.backend.set_epoch(Some(2));
        h.until(|v| delete_dialog(v).is_some_and(|(_, _, idle)| idle));
        assert!(matches!(
            &h.view.dialog,
            Some(Dialog::Delete { error: Some(e), .. }) if e.contains("nothing was deleted")
        ));
        assert!(!h.backend.calls().iter().any(|c| matches!(c, Call::Kill(_))));
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
    }

    #[test]
    fn failed_delete_keeps_the_worktree_in_the_layout() {
        let ws = memory_ws();
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view.select(Path::new("/r/app-x"));
        h.settle();
        h.view.layout.collapsed.push("/r/other".into());
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        ws.checkout(Path::new("/r/app-x"), Some("moved"), "3");
        h.view.delete_verified();
        h.until(|v| {
            delete_dialog(v).is_some_and(|(p, n, idle)| p.is_some() && n.is_some() && idle)
        });
        assert_eq!(
            h.view.layout.selected.as_deref(),
            Some(Path::new("/r/app-x"))
        );
        // Deleting for real drops it.
        h.view.confirm_delete();
        h.until(|v| v.dialog.is_none());
        assert_ne!(
            h.view.layout.selected.as_deref(),
            Some(Path::new("/r/app-x"))
        );
        assert!(!h.view.layout.worktrees.contains_key(Path::new("/r/app-x")));
    }

    #[test]
    fn branch_checked_out_elsewhere_refuses_before_any_terminal_stops() {
        let ws = Arc::new(MemoryWorkspace::new(vec![(
            Repo {
                name: "app".into(),
                root: "/r/app".into(),
                kind: RepoKind::Git,
            },
            vec![
                wt("/r/app", "main", true),
                wt("/r/app-x", "x", false),
                wt("/r/app-y", "y", false),
            ],
        )]));
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view.select(Path::new("/r/app-x"));
        h.settle();
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        // Another worktree checks out the same branch while the dialog is open.
        ws.checkout(Path::new("/r/app-y"), Some("x"), "0");
        h.view.confirm_delete();
        h.until(|v| {
            matches!(
                &v.dialog,
                Some(Dialog::Delete {
                    preview: Some(Err(_)),
                    verifying: None,
                    ..
                })
            )
        });
        assert!(matches!(
            &h.view.dialog,
            Some(Dialog::Delete {
                preview: Some(Err(WorkspaceError::BranchCheckedOutElsewhere { .. })),
                ..
            })
        ));
        for _ in 0..3 {
            h.frame(vec![]);
        }
        assert!(!h.backend.calls().iter().any(|c| matches!(c, Call::Kill(_))));
        assert!(h.view.layout.worktrees.contains_key(Path::new("/r/app-x")));
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 3);
        // Opening it again refuses up front too.
        h.view.dialog = None;
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| {
            matches!(
                &v.dialog,
                Some(Dialog::Delete {
                    preview: Some(Err(_)),
                    loading: None,
                    ..
                })
            )
        });
    }

    #[test]
    fn delete_refused_by_workspace_reloads_preview() {
        let ws = memory_ws();
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        // Changed after the re-check passed: the workspace itself must refuse.
        ws.checkout(Path::new("/r/app-x"), None, "2");
        h.view.delete_verified();
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        let (preview, note, _) = delete_dialog(&h.view).expect("dialog stays open");
        assert_eq!(preview.unwrap().branch, None);
        assert_eq!(note, Some(dialogs::CHANGED_NOTE));
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
    }

    /// A saved layout (epoch `saved`) whose tab in `/r/app-x` shows session 1, and a daemon
    /// (epoch 1) whose session 1 is a shell in `/r/app`.
    fn restart_with_saved_epoch(saved: Option<u64>) -> Harness {
        Harness::seeded(
            memory_ws(),
            None,
            crate::accounts_panel::Startup::default(),
            move |path, backend| {
                let mut layout = LayoutFile {
                    epoch: saved,
                    selected: Some("/r/app-x".into()),
                    ..LayoutFile::default()
                };
                let pane = layout.alloc_pane();
                layout.worktrees.insert(
                    "/r/app-x".into(),
                    crate::layout::WorktreeTabs::single(vec![Tab::new(pane, 1)], 0),
                );
                layout::save(path, &layout).unwrap();
                *lock(&backend.next) = 1;
                backend.add_session(SessionInfo {
                    id: 1,
                    tag: "/r/app".into(),
                    title: None,
                    size: SPAWN_SIZE,
                    exit: None,
                    status: Default::default(),
                });
            },
        )
    }

    fn panes_of(h: &Harness, wt: &str) -> Vec<SessionId> {
        h.view
            .layout
            .worktrees
            .get(Path::new(wt))
            .map(|w| {
                w.tabs()
                    .flat_map(|t| t.leaves().into_iter().map(|(_, s)| s))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn saved_ids_of_another_epoch_are_not_bound() {
        for saved in [Some(7), None] {
            let h = restart_with_saved_epoch(saved);
            assert!(
                !panes_of(&h, "/r/app-x").contains(&1),
                "saved epoch {saved:?}: another daemon's session 1 shown as ours"
            );
            // Rebuilt from the live session's tag instead.
            assert_eq!(panes_of(&h, "/r/app"), vec![1]);
            assert_eq!(h.view.layout.epoch, Some(1));
        }
    }

    #[test]
    fn saved_ids_of_the_same_epoch_are_bound() {
        let h = restart_with_saved_epoch(Some(1));
        assert_eq!(panes_of(&h, "/r/app-x"), vec![1]);
        assert!(panes_of(&h, "/r/app").is_empty());
    }

    #[test]
    fn new_daemon_epoch_drops_old_sessions_and_respawns() {
        let mut h = Harness::new();
        h.command(Command::SplitRight);
        h.settle();
        assert_eq!(h.tab().leaves().len(), 2);
        let old: Vec<SessionId> = h.tab().leaves().iter().map(|(_, s)| *s).collect();
        // The daemon died and a new one started: its ids start over, and it already runs an
        // unrelated session whose id equals one of ours.
        h.backend.restart_daemon();
        h.backend.add_session(SessionInfo {
            id: old[0],
            tag: "/elsewhere".into(),
            title: None,
            size: SPAWN_SIZE,
            exit: None,
            status: Default::default(),
        });
        *lock(&h.backend.next) = old[0];
        let mark = h.backend.calls().len();
        // Epoch not known yet: nothing may reach the daemon under the old ids.
        h.frame(vec![Event::Text("x".into())]);
        h.command(Command::ClosePane);
        h.command(Command::OpenLauncher);
        for _ in 0..5 {
            h.frame(vec![]);
        }
        assert_eq!(
            h.backend.calls()[mark..],
            [],
            "calls while the epoch was unknown"
        );
        // The new epoch arrives: old handles are dropped and a fresh shell opens.
        h.backend.set_epoch(Some(2));
        h.frame(vec![]);
        h.until(|v| v.layout.worktrees.contains_key(Path::new("/elsewhere")));
        let calls = h.backend.calls()[mark..].to_vec();
        assert!(
            !calls
                .iter()
                .any(|c| matches!(c, Call::Kill(_) | Call::Write(..))),
            "{calls:?}"
        );
        let spawns = calls
            .iter()
            .filter(|c| matches!(c, Call::Spawn(t) if t == "/r/app"))
            .count();
        assert_eq!(spawns, 1);
        let tab = h.tab();
        assert_eq!(tab.leaves().len(), 1);
        let fresh = tab.leaves()[0].1;
        assert_ne!(
            fresh, old[0],
            "the other app's session must not be shown as ours"
        );
        h.frame(vec![Event::Text("y".into())]);
        assert_eq!(
            h.backend.calls().last(),
            Some(&Call::Write(fresh, b"y".to_vec()))
        );
    }

    #[test]
    fn session_commands_go_through_the_views_epoch() {
        let mut h = Harness::new();
        let id = h.tab().leaves()[0].1;
        assert!(h.backend.calls().contains(&Call::Attach(id)));
        // The client already reached another daemon lineage (whose id `id` names another
        // session); the view has not noticed yet.
        h.backend.set_epoch(Some(2));
        let mark = h.backend.calls().len();
        h.view.attached.clear();
        h.view.attach(id);
        h.view.typing.push(PendingTyping {
            id,
            bytes: b"x".to_vec(),
            deadline: Instant::now(),
        });
        h.view.poll_typing(&h.ctx.clone());
        h.view.kill(id);
        assert_eq!(h.backend.calls()[mark..], [], "a command reached epoch 2");
        assert!(h
            .view
            .message
            .as_deref()
            .is_some_and(|m| m.contains("epoch")));
    }

    /// Runs `f` and checks it came back well before the backend's 1 s delay.
    fn prompt<T>(f: impl FnOnce() -> T) -> T {
        prompt_within(Duration::from_millis(300), f)
    }

    /// Runs `f` and checks it took less than `bound`.
    fn prompt_within<T>(bound: Duration, f: impl FnOnce() -> T) -> T {
        let t = Instant::now();
        let out = f();
        assert!(
            t.elapsed() < bound,
            "UI frame blocked for {:?}",
            t.elapsed()
        );
        out
    }

    /// The backend's delay in the spawn test: long enough that half of it still leaves a
    /// loaded machine room, while a frame that waited for the daemon would take all of it.
    const SLOW_SPAWN: Duration = Duration::from_secs(4);

    #[test]
    fn slow_daemon_never_blocks_a_frame_on_spawn() {
        let mut h = Harness::new();
        *lock(&h.backend.delay) = SLOW_SPAWN;
        let prompt = |f: &mut dyn FnMut()| prompt_within(SLOW_SPAWN / 2, f);
        prompt(&mut || h.new_tab());
        let tab = h.tab();
        let (_, placeholder) = tab.leaves()[0];
        assert!(
            is_provisional(placeholder),
            "pane shows a placeholder while starting"
        );
        prompt(&mut || {
            h.frame(vec![Event::Text("x".into())]);
        });
        assert!(!h
            .backend
            .calls()
            .iter()
            .any(|c| matches!(c, Call::Write(..))));
        h.until(|v| v.pending_spawns.is_empty());
        let real = h.tab().leaves()[0].1;
        assert!(!is_provisional(real));
        assert!(h.backend.calls().contains(&Call::Attach(real)));
    }

    /// A spawn that has just completed leaves `pending_spawns` before the async sessions
    /// refresh lists it; the terminal count (what the quit confirmation reads) must not dip
    /// to 0 in between. A refresh, or a confirmed kill, then takes over.
    #[test]
    fn a_just_spawned_terminal_counts_before_the_refresh_lists_it() {
        let mut h = Harness::with_shared(memory_ws());
        h.settle();
        h.view.run(Command::NewTab);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !h.view.pending_spawns.is_empty() {
            assert!(Instant::now() < deadline, "spawn never finished");
            h.view.poll_spawns();
            std::thread::sleep(Duration::from_millis(2));
        }
        let id = h.tab().focused_session().expect("the new shell");
        // No refresh has run since the spawn result: the list does not know the shell yet.
        h.view.infos.clear();
        assert!(h.view.fresh_spawns.contains(&id));
        assert!(
            h.view.terminal_count() >= 1,
            "quit would skip the confirmation"
        );
        // The next refresh is authoritative.
        h.view.apply_sessions(vec![], &h.ctx);
        assert_eq!(h.view.terminal_count(), 0);
    }

    #[test]
    fn slow_daemon_never_blocks_a_frame_on_delete() {
        let ws = memory_ws();
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view.select(Path::new("/r/app-x"));
        h.settle();
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        *lock(&h.backend.delay) = Duration::from_secs(1);
        prompt(|| h.view.delete_verified());
        prompt(|| h.frame(vec![]));
        assert!(matches!(
            &h.view.dialog,
            Some(Dialog::Delete {
                stopping: Some(_),
                ..
            })
        ));
        let deadline = Instant::now() + Duration::from_secs(5);
        while h.view.dialog.is_some() && Instant::now() < deadline {
            prompt(|| h.frame(vec![]));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(h.view.dialog.is_none(), "delete did not finish");
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
    }

    /// Final review I4: closing a pane and then deleting its worktree must not delete while
    /// the closed pane's agent is still being killed: the delete waits for this view's own
    /// pending closes.
    #[test]
    fn delete_waits_for_pending_closes_in_the_worktree() {
        let ws = memory_ws();
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view.select(Path::new("/r/app-x"));
        h.settle();
        h.command(Command::SplitRight);
        h.settle();
        let closing = h.tab().focused_session().unwrap();
        lock(&h.backend.kill_delay).insert(closing, Duration::from_millis(600));
        h.command(Command::ClosePane);
        h.frame(vec![]);
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        h.view.delete_verified();
        let deadline = Instant::now() + Duration::from_secs(5);
        while ws.worktrees(Path::new("/r/app")).unwrap().len() == 2 && Instant::now() < deadline {
            h.frame(vec![]);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
        assert!(
            h.backend.calls().contains(&Call::Kill(closing)),
            "worktree deleted before the closing pane's kill finished"
        );
    }

    /// Daemon audit item 9: a shell whose spawn is already on its way to the daemon when
    /// Delete is confirmed would start in a worktree being deleted (and outlive it if the app
    /// quit before it landed). The delete waits: it asks to press Delete again, and once the
    /// shell exists it is stopped with the others before git deletes.
    #[test]
    fn delete_waits_for_a_spawn_in_flight_in_the_worktree() {
        let ws = memory_ws();
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view.select(Path::new("/r/app-x"));
        h.settle();
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        *lock(&h.backend.delay) = Duration::from_millis(500);
        h.view.new_tab();
        assert!(
            matches!(
                h.view.pending_spawns.as_slice(),
                [PendingSpawn {
                    job: SpawnJob::Running(_),
                    ..
                }]
            ),
            "the spawn is in flight"
        );
        h.view.delete_verified();
        let (_, note, idle) = delete_dialog(&h.view).expect("dialog stays open");
        assert!(
            idle,
            "terminals were stopped while a shell was still starting"
        );
        assert_eq!(note, Some(STARTING_NOTE));
        h.until(|v| v.pending_spawns.is_empty());
        *lock(&h.backend.delay) = Duration::ZERO;
        let spawned = h.tab().focused_session().expect("the new shell");
        assert!(!is_provisional(spawned));
        h.view.delete_verified();
        h.until(|v| v.dialog.is_none());
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
        assert!(h.backend.calls().contains(&Call::Kill(spawned)));
    }

    #[test]
    fn slow_kill_never_blocks_a_frame_and_the_pane_goes_once_killed() {
        let mut h = Harness::new();
        h.command(Command::SplitRight);
        h.settle();
        assert_eq!(h.tab().leaves().len(), 2);
        let focused = h.tab().focused_session().unwrap();
        *lock(&h.backend.delay) = Duration::from_secs(1);
        prompt(|| h.command(Command::ClosePane));
        prompt(|| h.frame(vec![]));
        let deadline = Instant::now() + Duration::from_secs(3);
        while h.tab().leaves().len() == 2 && Instant::now() < deadline {
            prompt(|| h.frame(vec![]));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(h.tab().leaves().len(), 1);
        assert!(h.backend.calls().contains(&Call::Kill(focused)));
    }

    #[test]
    fn refused_kill_keeps_the_pane_and_says_so() {
        let mut h = Harness::new();
        h.command(Command::SplitRight);
        h.settle();
        let focused = h.tab().focused_session().unwrap();
        *lock(&h.backend.fail_kill) = true;
        h.command(Command::ClosePane);
        h.until(|v| v.message.is_some());
        for _ in 0..3 {
            h.frame(vec![]);
        }
        assert!(h.backend.calls().contains(&Call::Kill(focused)));
        assert_eq!(
            h.tab().leaves().len(),
            2,
            "pane of a live session was dropped"
        );
        assert!(h
            .view
            .message
            .as_deref()
            .is_some_and(|m| m.contains("may still be running")));
    }

    #[test]
    fn closing_a_pane_waits_while_epoch_is_unknown() {
        let mut h = Harness::new();
        let before = h.view.layout.clone();
        h.backend.set_epoch(None);
        h.frame(vec![]);
        h.view.close_pane();
        h.view.close_tab(None);
        assert_eq!(h.view.layout, before, "pane must not be forgotten");
        assert_eq!(h.view.message.as_deref(), Some("waiting for the daemon"));
        assert!(!h.backend.calls().iter().any(|c| matches!(c, Call::Kill(_))));
    }

    #[test]
    fn pending_delete_notes_and_reenables_when_epoch_returns() {
        let ws = memory_ws();
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        h.backend.set_epoch(None);
        h.frame(vec![]);
        h.view.delete_verified();
        assert!(matches!(
            &h.view.dialog,
            Some(Dialog::Delete {
                error: None,
                note: Some(_),
                ..
            })
        ));
        h.backend.set_epoch(Some(1));
        h.view.confirm_delete();
        h.until(|v| v.dialog.is_none());
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
    }

    #[test]
    fn refused_delete_recounts_terminals() {
        let ws = memory_ws();
        let mut h = Harness::with_shared(Arc::clone(&ws));
        h.view
            .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
        h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
        // A terminal opens in the worktree while the dialog is up (another client).
        h.backend.add_session(SessionInfo {
            id: 99,
            tag: "/r/app-x".into(),
            title: None,
            size: SPAWN_SIZE,
            exit: None,
            status: Default::default(),
        });
        h.view.infos_at = None;
        h.until(|v| v.infos.contains_key(&99));
        ws.checkout(Path::new("/r/app-x"), None, "2");
        h.view.confirm_delete();
        h.until(|v| delete_dialog(v).is_some_and(|(_, n, idle)| n.is_some() && idle));
        assert!(matches!(
            &h.view.dialog,
            Some(Dialog::Delete { terminals: 1, .. })
        ));
    }

    #[test]
    fn sidebar_scrolls_to_reach_last_worktree() {
        let mut wts = vec![wt("/r/app", "main", true)];
        for i in 1..40 {
            wts.push(wt(&format!("/r/app-{i:02}"), &format!("b{i:02}"), false));
        }
        let ws = MemoryWorkspace::new(vec![(
            Repo {
                name: "app".into(),
                root: "/r/app".into(),
                kind: RepoKind::Git,
            },
            wts,
        )]);
        let mut h = Harness::with(ws);
        let over_list = egui::pos2(100.0, 300.0);
        h.frame(vec![Event::PointerMoved(over_list)]);
        for _ in 0..30 {
            h.frame(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -400.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        for _ in 0..20 {
            h.frame(vec![]);
        }
        // Scrolled to the end: the last worktree (30 pt) sits right above the add-repo row
        // (30 pt), which ends where the counts and footer start, above the status line.
        let list_bottom = 800.0 - STATUS_H - sidebar::FOOT_H - sidebar::COUNTS_H;
        h.click(egui::pos2(100.0, list_bottom - 30.0 - 15.0));
        assert_eq!(
            h.view.layout.selected.as_deref(),
            Some(Path::new("/r/app-39"))
        );
    }

    /// Cmd+Q is the macOS quit; Windows closes with Alt+F4 (the window's close request).
    #[cfg(target_os = "macos")]
    #[test]
    fn cmd_q_closes_even_with_dialog_open() {
        let mut h = Harness::new();
        h.view.open_add_repo();
        h.frame(vec![]);
        assert!(h.view.dialog.is_some());
        let modifiers = egui::Modifiers {
            mac_cmd: true,
            command: true,
            ..Default::default()
        };
        let out = h.frame(vec![Event::Key {
            key: egui::Key::Q,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        let closes = out
            .viewport_output
            .values()
            .any(|v| v.commands.contains(&egui::ViewportCommand::Close));
        assert!(closes);
    }

    #[test]
    fn start_opens_one_shell_in_first_worktree() {
        let h = Harness::new();
        assert_eq!(h.view.layout.selected.as_deref(), Some(Path::new("/r/app")));
        assert_eq!(h.backend.calls()[0], Call::Spawn("/r/app".into()));
        assert_eq!(h.tab().leaves().len(), 1);
    }

    #[test]
    fn split_then_typing_reaches_only_focused_pane() {
        let mut h = Harness::new();
        h.command(Command::SplitRight);
        h.settle();
        let tab = h.tab();
        assert_eq!(tab.leaves().len(), 2);
        let focused = tab.focused_session().unwrap();
        assert_eq!(focused, tab.leaves()[1].1);
        h.frame(vec![Event::Text("x".into())]);
        let writes: Vec<Call> = h
            .backend
            .calls()
            .into_iter()
            .filter(|c| matches!(c, Call::Write(..)))
            .collect();
        assert_eq!(writes, vec![Call::Write(focused, b"x".to_vec())]);
        // Cmd+W kills the focused pane's session (off the UI thread), then closes the pane.
        h.command(Command::ClosePane);
        h.until(|v| {
            let sel = v.layout.selected.clone().unwrap();
            let wt = &v.layout.worktrees[&sel];
            wt.active_tab().unwrap().leaves().len() == 1
        });
        assert!(h.backend.calls().contains(&Call::Kill(focused)));
    }

    /// The rounded pane rects (fills and the focus outline) `out` painted, in paint order.
    fn pane_shapes(out: &egui::FullOutput) -> Vec<egui::epaint::RectShape> {
        fn walk(s: &egui::Shape, v: &mut Vec<egui::epaint::RectShape>) {
            match s {
                egui::Shape::Vec(list) => list.iter().for_each(|s| walk(s, v)),
                egui::Shape::Rect(r) if r.corner_radius == pane_radius() => v.push(r.clone()),
                _ => {}
            }
        }
        let mut v = Vec::new();
        for c in &out.shapes {
            walk(&c.shape, &mut v);
        }
        v
    }

    /// `/r/app` split once to the right (focus on the new, right pane).
    fn split_right() -> Harness {
        let mut h = Harness::new();
        h.command(Command::SplitRight);
        h.settle();
        h.frame(vec![]);
        h
    }

    fn pane_area_of(h: &Harness) -> Rect {
        h.view.pane_areas[0].1
    }

    /// The focused tab's pane rects in `area`, in egui types.
    fn tab_rects(h: &Harness, area: Rect) -> Vec<(PaneId, Rect)> {
        h.tab()
            .rects(area.to_core())
            .into_iter()
            .map(|(p, r)| (p, r.to_egui()))
            .collect()
    }

    #[test]
    fn rounded_panes_sit_in_the_gap_on_the_window_background() {
        use twenty2nd_ui::tokens::LAYOUT_PANE_GAP as GAP;
        let mut h = split_right();
        let out = h.frame(vec![]);
        let fills: Vec<_> = pane_shapes(&out)
            .into_iter()
            .filter(|r| r.fill.a() > 0)
            .collect();
        assert_eq!(fills.len(), 2, "{fills:?}");
        let (a, b) = (fills[0].rect, fills[1].rect);
        assert_eq!(b.min.x - a.max.x, GAP, "gap between");
        let body = h.view.group_bodies[0].1;
        assert_eq!(a.min.x - body.min.x, GAP, "gap left");
        assert_eq!(body.max.x - b.max.x, GAP, "gap right");
        assert_eq!(a.min.y - body.min.y, GAP, "gap top");
        assert_eq!(body.max.y - a.max.y, GAP, "gap bottom");
        // The focused pane is the active fill, the other the inactive one.
        assert_eq!(fills[0].fill, t().pane_inactive);
        assert_eq!(fills[1].fill, t().pane);
        // The window background is under the panes (and the gaps).
        let mut window = false;
        fn has_window(s: &egui::Shape, body: Rect, found: &mut bool) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| has_window(s, body, found)),
                egui::Shape::Rect(r) if r.fill == t().window && r.rect.contains_rect(body) => {
                    *found = true;
                }
                _ => {}
            }
        }
        for c in &out.shapes {
            has_window(&c.shape, body, &mut window);
        }
        assert!(window, "window background behind the panes");
    }

    #[test]
    fn empty_state_is_a_rounded_card_in_the_pane_area() {
        let mut h = Harness::new();
        h.view.layout.selected = None;
        h.frame(vec![]);
        let out = h.frame(vec![]);
        let fills: Vec<_> = pane_shapes(&out)
            .into_iter()
            .filter(|r| r.fill.a() > 0)
            .collect();
        assert_eq!(fills.len(), 1, "{fills:?}");
        assert_eq!(fills[0].fill, t().pane);
        assert_eq!(fills[0].rect, pane_area_of(&h));
        // No square `bg` sheet over the body any more.
        let body = h.view.group_bodies[0].1;
        let mut square_bg = false;
        fn walk(s: &egui::Shape, body: Rect, found: &mut bool) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, body, found)),
                egui::Shape::Rect(r) if r.fill == t().bg && r.rect.contains_rect(body) => {
                    *found = true;
                }
                _ => {}
            }
        }
        for c in &out.shapes {
            walk(&c.shape, body, &mut square_bg);
        }
        assert!(!square_bg);
    }

    /// Review B4: with the tabs in a Left / Right column a minimum group (split or dragged)
    /// still holds a minimum pane beside a column of at least 120 px.
    #[test]
    fn a_minimum_group_with_a_side_column_still_holds_a_minimum_pane() {
        use twenty2nd_ui::tokens::LAYOUT_PANE_GAP as GAP;
        for position in [
            TabBarPosition::Above,
            TabBarPosition::Below,
            TabBarPosition::Left,
            TabBarPosition::Right,
        ] {
            let min = min_group(position);
            for w in [min.x, min_group_w(position)] {
                let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, min.y));
                let (bar, body) = group_view::bar_and_body(rect, position);
                assert!(
                    body.width() >= MIN_PANE.x + 2.0 * GAP - 0.01 || w == MIN_GROUP_W,
                    "{position:?} {w}: body {body:?}"
                );
                if matches!(position, TabBarPosition::Left | TabBarPosition::Right) {
                    assert!(
                        body.width() >= MIN_PANE.x + 2.0 * GAP - 0.01,
                        "{position:?} {w}"
                    );
                    assert!(bar.width() >= 120.0, "{position:?} {w}: column {bar:?}");
                }
                assert!(
                    body.height() >= MIN_PANE.y + 2.0 * GAP - 0.01,
                    "{position:?}"
                );
            }
        }
    }

    #[test]
    fn a_minimum_group_still_holds_a_minimum_pane() {
        use twenty2nd_ui::tokens::LAYOUT_PANE_GAP as GAP;
        const { assert!(MIN_GROUP.x >= MIN_PANE.x + 2.0 * GAP) };
        const { assert!(MIN_GROUP.y >= group_view::BAR_H + MIN_PANE.y + 2.0 * GAP) };
    }

    #[test]
    fn divider_drag_in_gap_resizes() {
        let mut h = split_right();
        let area = pane_area_of(&h);
        let before = tab_rects(&h, area);
        let x = (before[0].1.max.x + before[1].1.min.x) / 2.0;
        let y = before[0].1.center().y;
        let (from, to) = (egui::pos2(x, y), egui::pos2(x + 100.0, y));
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        h.frame(vec![Event::PointerMoved(from)]);
        h.frame(vec![button(from, true)]);
        for k in 1..=5 {
            h.frame(vec![Event::PointerMoved(from.lerp(to, k as f32 / 5.0))]);
        }
        h.frame(vec![button(to, false)]);
        h.frame(vec![]);
        let after = tab_rects(&h, area);
        let grew = after[0].1.width() - before[0].1.width();
        assert!((grew - 100.0).abs() < 1.0, "left pane grew {grew}");
    }

    #[test]
    fn click_in_gap_selects_nothing() {
        let mut h = split_right();
        let area = pane_area_of(&h);
        let rects = tab_rects(&h, area);
        let focused = h.tab().focused;
        assert_eq!(focused, rects[1].0);
        let y = rects[0].1.center().y;
        let mark = h.backend.calls().len();
        // Between the panes, and in the outer gap left of the left pane.
        h.click(egui::pos2((rects[0].1.max.x + rects[1].1.min.x) / 2.0, y));
        assert_eq!(h.tab().focused, focused);
        h.click(egui::pos2(area.min.x - 4.0, y));
        assert_eq!(h.tab().focused, focused);
        assert!(!h.backend.calls()[mark..]
            .iter()
            .any(|c| matches!(c, Call::Write(..))));
        // A click inside the left pane still focuses it.
        h.click(rects[0].1.center());
        assert_eq!(h.tab().focused, rects[0].0);
    }

    #[test]
    fn active_outline_uses_accent() {
        let outlines = |out: &egui::FullOutput| -> Vec<egui::epaint::RectShape> {
            pane_shapes(out)
                .into_iter()
                .filter(|r| r.stroke.width > 0.0)
                .collect()
        };
        // One pane: the outline still marks the keyboard focus.
        let mut h = Harness::new();
        let out = h.frame(vec![]);
        let o = outlines(&out);
        assert_eq!(o.len(), 1, "{o:?}");
        assert_eq!(o[0].stroke, egui::Stroke::new(1.5, t().accent));
        assert_eq!(o[0].stroke_kind, egui::StrokeKind::Inside);
        assert_eq!(o[0].fill, Color32::TRANSPARENT);
        assert_eq!(o[0].rect, pane_area_of(&h));
        // Split: only the focused (right) pane has it.
        let mut h = split_right();
        let out = h.frame(vec![]);
        let o = outlines(&out);
        assert_eq!(o.len(), 1, "{o:?}");
        let right = tab_rects(&h, pane_area_of(&h))[1].1;
        assert_eq!(o[0].rect, right);
    }

    #[test]
    fn changes_view_opens_over_the_panes_and_esc_closes_it() {
        let mut h = Harness::new();
        h.settle();
        let calls_before = h.backend.calls();
        let tab = h.tab();
        assert!(h.view.changes.is_none());
        h.command(Command::ToggleChanges);
        assert!(h.view.changes.is_some(), "Cmd+Shift+C opens CHANGES");
        h.frame(vec![]);
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(h.view.changes.is_none(), "Esc closes it");
        // Sessions were neither killed nor re-spawned, and the tab is as it was.
        assert_eq!(h.backend.calls(), calls_before);
        assert_eq!(h.tab().leaves(), tab.leaves());
        // Cmd+Shift+C toggles.
        h.command(Command::ToggleChanges);
        assert!(h.view.changes.is_some());
        h.command(Command::ToggleChanges);
        assert!(h.view.changes.is_none());
    }

    #[test]
    fn close_shortcuts_only_dismiss_changes_never_the_hidden_pane() {
        let mut h = Harness::new();
        h.settle();
        let calls_before = h.backend.calls();
        let tab = h.tab();
        h.command(Command::ToggleChanges);
        assert!(h.view.changes.is_some());
        h.command(Command::ClosePane);
        assert!(h.view.changes.is_none(), "Cmd+W dismisses CHANGES");
        assert_eq!(h.backend.calls(), calls_before, "no pane was closed");
        assert_eq!(h.tab().leaves(), tab.leaves());
        // Holding Cmd+W: the auto-repeat after the dismiss closes nothing either.
        h.frame(vec![Event::Key {
            key: egui::Key::W,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: egui::Modifiers::COMMAND,
        }]);
        assert_eq!(
            h.backend.calls(),
            calls_before,
            "a key repeat closed a pane"
        );
    }

    #[test]
    fn changes_view_follows_the_selected_worktree() {
        let mut h = Harness::new();
        h.settle();
        h.command(Command::ToggleChanges);
        h.view.select(Path::new("/r/app-x"));
        h.frame(vec![]);
        // It follows once the selection has rested (see the debounce).
        std::thread::sleep(CHANGES_DEBOUNCE + Duration::from_millis(60));
        h.frame(vec![]);
        let open = h.view.changes.as_ref().expect("still open");
        assert_eq!(open.worktree(), Path::new("/r/app-x"));
    }

    #[test]
    fn new_tab_and_worktree_switch() {
        let mut h = Harness::new();
        h.new_tab();
        h.settle();
        let sel = h.view.layout.selected.clone().unwrap();
        assert_eq!(h.view.layout.worktrees[&sel].tabs().count(), 2);
        assert_eq!(h.view.layout.worktrees[&sel].focused_group().active, 1);
        let modifiers = egui::Modifiers {
            mac_cmd: true,
            command: true,
            alt: true,
            ..Default::default()
        };
        h.frame(vec![Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        assert_eq!(
            h.view.layout.selected.as_deref(),
            Some(Path::new("/r/app-x"))
        );
        h.settle();
        let calls = h.backend.calls();
        assert!(calls.contains(&Call::Detach(1)) && calls.contains(&Call::Detach(2)));
        assert!(calls.contains(&Call::Spawn("/r/app-x".into())));
        assert!(calls.contains(&Call::Attach(3)));
    }

    #[test]
    fn created_worktree_is_selected_with_a_shell() {
        let mut h = Harness::new();
        let wt = h
            .view
            .ws
            .create_worktree(
                Path::new("/r/app"),
                &BranchSource::New {
                    name: "feat/y".into(),
                    base: None,
                },
            )
            .unwrap();
        h.view.pending_select = Some(wt.path.clone());
        h.view.start_refresh();
        let deadline = Instant::now() + Duration::from_secs(2);
        while h.view.layout.selected.as_ref() != Some(&wt.path) && Instant::now() < deadline {
            h.frame(vec![]);
        }
        assert_eq!(h.view.layout.selected.as_ref(), Some(&wt.path));
        h.settle();
        assert!(h.backend.calls().contains(&Call::Spawn(tag_of(&wt.path))));
        assert_eq!(h.tab().leaves().len(), 1);
    }

    #[test]
    fn dialog_blocks_shortcuts_and_typing() {
        let mut h = Harness::new();
        h.view.open_add_repo();
        h.frame(vec![]);
        h.command(Command::OpenLauncher);
        h.frame(vec![Event::Text("z".into())]);
        let sel = h.view.layout.selected.clone().unwrap();
        assert_eq!(h.view.layout.worktrees[&sel].tabs().count(), 1);
        assert!(!h
            .backend
            .calls()
            .iter()
            .any(|c| matches!(c, Call::Write(..))));
    }

    #[test]
    fn tilde_shortens_home() {
        let home = Path::new("/Users/me");
        assert_eq!(tilde(Path::new("/Users/me/code/x"), Some(home)), "~/code/x");
        assert_eq!(tilde(Path::new("/Users/me"), Some(home)), "~");
        assert_eq!(tilde(Path::new("/opt/x"), Some(home)), "/opt/x");
    }

    #[test]
    fn common_parent_of_repos() {
        let a = PathBuf::from("/c/code/api");
        let b = PathBuf::from("/c/code/web");
        let c = PathBuf::from("/c/other/x");
        assert_eq!(
            common_parent([a.as_path(), b.as_path()].into_iter()),
            Some(PathBuf::from("/c/code"))
        );
        assert_eq!(
            common_parent([a.as_path(), c.as_path()].into_iter()),
            Some(PathBuf::from("/c"))
        );
        assert_eq!(common_parent(std::iter::empty()), None);
    }

    #[test]
    fn snapshot_reads_demo_workspace() {
        let ws = MemoryWorkspace::demo();
        let s = load_snapshot(&ws);
        assert!(s.loaded);
        assert_eq!(s.repos.len(), 2);
        let dirty: u32 = s
            .repos
            .iter()
            .flat_map(|r| &r.worktrees)
            .filter_map(|w| w.status.as_ref())
            .map(|st| st.dirty_files)
            .sum();
        assert_eq!(dirty, 3);
        let child = &s.repos[0].worktrees[1].worktree.path;
        assert!(s.find(child).is_some());
    }

    fn temp_accounts() -> (tempfile::TempDir, Arc<AccountsHome>) {
        let dir = crate::test_env::tempdir();
        let home = Arc::new(AccountsHome::new(
            dir.path().join("root"),
            SharedDirs::from_home(&dir.path().join("home")),
        ));
        (dir, home)
    }

    fn two_worktrees() -> Arc<MemoryWorkspace> {
        Arc::new(MemoryWorkspace::new(vec![(
            Repo {
                name: "app".into(),
                root: "/r/app".into(),
                kind: RepoKind::Git,
            },
            vec![wt("/r/app", "main", true), wt("/r/app-x", "x", false)],
        )]))
    }

    fn env_of<'a>(spec: &'a SpawnSpec, key: &str) -> Option<&'a str> {
        spec.command
            .env
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    #[cfg(unix)]
    #[test]
    fn shells_opened_during_a_slow_install_still_get_the_shims() {
        let (dir, home) = temp_accounts();
        let startup = crate::accounts_panel::Startup {
            install: |h| {
                std::thread::sleep(Duration::from_millis(400));
                AccountsHome::install(h)
            },
            sync: AccountsHome::sync_all,
        };
        let mut h = Harness::unstarted(two_worktrees(), Some(home), startup, |_, _| {});
        h.until(|v| v.snapshot.loaded);
        assert!(
            !h.view.accounts.settled(),
            "install finished too early for the test"
        );
        // A click on a worktree with no tabs opens a shell while install is still running.
        h.view.select(Path::new("/r/app-x"));
        let deadline = Instant::now() + Duration::from_secs(3);
        while lock(&h.backend.specs).is_empty() && Instant::now() < deadline {
            h.frame(vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
        let specs = lock(&h.backend.specs).clone();
        assert!(!specs.is_empty(), "no shell started");
        let root = dir.path().join("root");
        for spec in &specs {
            let path = env_of(spec, "PATH").unwrap_or_default();
            assert!(
                path.starts_with(&format!("{}:", root.join("bin").display())),
                "shell without shims: {path}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn spawned_shells_carry_the_shim_env() {
        let (dir, home) = temp_accounts();
        let mut h = Harness::with_accounts(two_worktrees(), Some(home));
        // The first shell (opened at start) and a later one.
        h.view.run(Command::NewTab);
        h.settle();
        let specs = lock(&h.backend.specs).clone();
        assert_eq!(specs.len(), 2);
        let root = dir.path().join("root");
        for spec in &specs {
            assert_eq!(
                env_of(spec, "ZDOTDIR"),
                Some(root.join("shell/zsh").to_str().unwrap())
            );
            let path = env_of(spec, "PATH").unwrap();
            assert!(
                path.starts_with(&format!("{}:", root.join("bin").display())),
                "{path}"
            );
            assert!(spec
                .command
                .env_remove
                .iter()
                .any(|v| v == "CLAUDE_CONFIG_DIR"));
        }
    }

    fn account(id: &str) -> AccountId {
        AccountId::parse(id).unwrap()
    }

    /// Frames until the backend saw `n` writes (≤ 2 s).
    fn wait_writes(h: &mut Harness, n: usize) -> Vec<(SessionId, Vec<u8>)> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            h.frame(vec![]);
            let writes: Vec<_> = h
                .backend
                .calls()
                .into_iter()
                .filter_map(|c| match c {
                    Call::Write(id, b) => Some((id, b)),
                    _ => None,
                })
                .collect();
            if writes.len() >= n || Instant::now() > deadline {
                return writes;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[cfg(unix)]
    #[test]
    fn login_flow_spawns_shell_and_types_command() {
        let (dir, home) = temp_accounts();
        let backend = FakeBackend::default();
        let cwd = Path::new("/r/app-x");
        let spawned = login_in_new_tab(
            &backend,
            &home,
            Some(OsStr::new("/usr/bin:/bin")),
            Tool::Claude,
            &account("work"),
            cwd,
            &tag_of(cwd),
        )
        .unwrap();
        let spec = lock(&backend.specs)[0].clone();
        assert_eq!(spec.tag, tag_of(cwd));
        assert_eq!(spec.command.cwd.as_deref(), Some(cwd));
        assert_eq!(
            env_of(&spec, "ZDOTDIR"),
            Some(dir.path().join("root/shell/zsh").to_str().unwrap())
        );
        assert_eq!(spawned.id, 1);
        assert_eq!(
            spawned.type_when_ready.as_deref(),
            Some(&b"TWENTY2ND_CLAUDE_ACCOUNT=work claude auth login\r"[..])
        );
        // Typed by the view once the prompt shows, never straight after the spawn.
        assert!(!backend.calls().iter().any(|c| matches!(c, Call::Write(..))));
        let codex = login_in_new_tab(
            &backend,
            &home,
            None,
            Tool::Codex,
            &account("side"),
            cwd,
            &tag_of(cwd),
        )
        .unwrap();
        assert_eq!(
            codex.type_when_ready.as_deref(),
            Some(&b"TWENTY2ND_CODEX_ACCOUNT=side codex login\r"[..])
        );
    }

    #[cfg(unix)]
    #[test]
    fn log_in_opens_a_focused_tab_in_the_selected_worktree() {
        let (_dir, home) = temp_accounts();
        let mut h = Harness::with_accounts(two_worktrees(), Some(home));
        let sel = h.view.layout.selected.clone().unwrap();
        let before = h.view.layout.worktrees[&sel].tabs().count();
        h.view
            .accounts
            .act(AccountAction::LogIn(Tool::Claude, account("work")));
        let writes = wait_writes(&mut h, 1);
        h.settle();
        let wt = &h.view.layout.worktrees[&sel];
        assert_eq!(wt.tabs().count(), before + 1);
        assert_eq!(wt.focused_group().active, before);
        let (id, bytes) = writes.last().unwrap().clone();
        assert_eq!(bytes, b"TWENTY2ND_CLAUDE_ACCOUNT=work claude auth login\r");
        assert_eq!(wt.tabs().nth(before).unwrap().focused_session(), Some(id));
        assert_eq!(lock(&h.backend.specs).last().unwrap().tag, tag_of(&sel));
    }

    #[cfg(unix)]
    #[test]
    fn login_without_worktree_uses_home() {
        let (dir, home) = temp_accounts();
        let fake_home = dir.path().join("home");
        std::fs::create_dir_all(&fake_home).unwrap();
        let mut h = Harness::with_accounts(Arc::new(MemoryWorkspace::new(vec![])), Some(home));
        h.view.home = Some(fake_home.clone());
        assert_eq!(h.view.layout.selected, None);
        h.view
            .accounts
            .act(AccountAction::LogIn(Tool::Codex, account("side")));
        let writes = wait_writes(&mut h, 1);
        h.settle();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].1, b"TWENTY2ND_CODEX_ACCOUNT=side codex login\r");
        let spec = lock(&h.backend.specs).last().unwrap().clone();
        assert_eq!(spec.tag, tag_of(&fake_home));
        assert_eq!(spec.command.cwd.as_deref(), Some(fake_home.as_path()));
        assert_eq!(h.view.layout.selected.as_deref(), Some(fake_home.as_path()));
        assert_eq!(h.view.layout.worktrees[&fake_home].tabs().count(), 1);
    }

    #[test]
    fn a_panicked_accounts_install_still_opens_a_plain_shell() {
        let (_dir, home) = temp_accounts();
        let startup = crate::accounts_panel::Startup {
            install: |_| panic!("install blew up"),
            sync: AccountsHome::sync_all,
        };
        let h = Harness::with_startup(two_worktrees(), Some(home), startup);
        let specs = lock(&h.backend.specs).clone();
        assert_eq!(specs.len(), 1, "no shell opened");
        assert_eq!(env_of(&specs[0], "ZDOTDIR"), None);
        assert!(h
            .view
            .accounts
            .banner()
            .is_some_and(|b| b.starts_with("accounts unavailable")));
    }

    fn login_writes(h: &Harness) -> Vec<(SessionId, Vec<u8>)> {
        h.backend
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Write(id, b) => Some((id, b)),
                _ => None,
            })
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn login_command_waits_for_the_prompt() {
        let (_dir, home) = temp_accounts();
        let mut h = Harness::with_accounts(two_worktrees(), Some(home));
        *lock(&h.backend.prompt_on_spawn) = false;
        h.view
            .accounts
            .act(AccountAction::LogIn(Tool::Claude, account("work")));
        h.frame(vec![]);
        h.settle();
        for _ in 0..10 {
            h.frame(vec![]);
        }
        assert!(login_writes(&h).is_empty(), "typed before the prompt");
        let id = *h.view.typing.first().map(|t| &t.id).unwrap();
        h.backend.show_text(id, "~ % ");
        h.frame(vec![]);
        assert_eq!(
            login_writes(&h),
            vec![(
                id,
                b"TWENTY2ND_CLAUDE_ACCOUNT=work claude auth login\r".to_vec()
            )]
        );
        assert!(h.view.typing.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn login_command_is_typed_anyway_after_the_wait() {
        let (_dir, home) = temp_accounts();
        let mut h = Harness::with_accounts(two_worktrees(), Some(home));
        *lock(&h.backend.prompt_on_spawn) = false;
        h.view.type_wait = Duration::from_millis(100);
        h.view
            .accounts
            .act(AccountAction::LogIn(Tool::Codex, account("side")));
        let writes = wait_writes(&mut h, 1);
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].1, b"TWENTY2ND_CODEX_ACCOUNT=side codex login\r");
    }

    fn detail(pid: i32, name: &str) -> twenty2nd_proto::SessionDetail {
        twenty2nd_proto::SessionDetail {
            fg_pid: pid,
            fg_name: name.into(),
            fg_started_unix: 1_000,
        }
    }

    /// P1: the selected worktree's sessions get their foreground detail through the scoped
    /// backend on a job thread (never the UI thread), and it follows a change of program.
    #[test]
    fn session_detail_is_fetched_off_the_ui_thread_and_follows_changes() {
        let mut h = Harness::with_shared(memory_ws());
        h.view.detail_every = Duration::from_millis(20);
        // The first shell's info arrives with the next sessions poll (slow under a loaded run).
        h.until(|v| !v.infos.is_empty());
        let id = *h.view.infos.keys().next().expect("a shell session");
        lock(&h.backend.details).insert(id, detail(10, "zsh"));
        h.until(|v| v.session_detail(id).is_some());
        assert_eq!(h.view.session_detail(id).unwrap().fg_name, "zsh");
        lock(&h.backend.details).insert(id, detail(20, "claude"));
        h.until(|v| v.session_detail(id).is_some_and(|d| d.fg_pid == 20));
        let here = std::thread::current().id();
        let threads = lock(&h.backend.detail_threads).clone();
        assert!(!threads.is_empty() && threads.iter().all(|t| *t != here));
        // The program exits: no stale pid or uptime stays.
        lock(&h.backend.details).remove(&id);
        h.until(|v| v.session_detail(id).is_none());
    }

    /// P1: a refused (other-epoch) scoped backend yields no detail, and ids of a restarted
    /// daemon never show the old details.
    #[test]
    fn session_detail_is_dropped_when_the_epoch_changes() {
        let mut h = Harness::with_shared(memory_ws());
        // The first shell's info arrives with the next sessions poll (slow under a loaded run).
        h.until(|v| !v.infos.is_empty());
        let id = *h.view.infos.keys().next().expect("a shell session");
        lock(&h.backend.details).insert(id, detail(10, "zsh"));
        h.until(|v| v.session_detail(id).is_some());
        h.backend.restart_daemon();
        h.frame(vec![]);
        assert!(h.view.session_detail(id).is_none());
    }

    /// Review Focus 2: a setting changed and the view dropped inside the save debounce is on
    /// disk for the next launch.
    #[test]
    fn pending_change_is_saved_on_drop() {
        let mut h = Harness::new();
        h.frame(vec![]);
        lock_settings(&h.view.settings).font_size = 18.5;
        h.view.settings_changed();
        let root = h.view.settings_root.clone().expect("harness root");
        assert!(!Settings::path(&root).exists(), "saved before the debounce");
        let Harness { view, _dir, .. } = h;
        drop(view);
        assert_eq!(Settings::load(&root).font_size, 18.5);
    }

    /// A change is written once the debounce has passed, without dropping the view.
    #[test]
    fn settings_change_is_saved_after_the_debounce() {
        let mut h = Harness::new();
        h.frame(vec![]);
        lock_settings(&h.view.settings).cursor_blink = true;
        h.view.settings_changed();
        let root = h.view.settings_root.clone().expect("harness root");
        std::thread::sleep(SETTINGS_SAVE_DEBOUNCE + Duration::from_millis(50));
        h.frame(vec![]);
        assert!(Settings::load(&root).cursor_blink);
        assert!(h.view.settings_changed_at.is_none());
    }

    /// Review A1: settings that came from an unreadable file are never saved over it this
    /// run, neither after the debounce nor on drop.
    #[test]
    fn unreadable_settings_file_is_never_overwritten() {
        let mut h = Harness::new();
        h.frame(vec![]);
        let root = h.view.settings_root.clone().expect("harness root");
        std::fs::write(Settings::path(&root), "the owner's file").unwrap();
        lock_settings(&h.view.settings).unreadable = true;
        lock_settings(&h.view.settings).cursor_blink = true;
        h.view.settings_changed();
        std::thread::sleep(SETTINGS_SAVE_DEBOUNCE + Duration::from_millis(50));
        h.frame(vec![]);
        assert!(h.view.settings_changed_at.is_none(), "no retry either");
        h.view.settings_changed();
        let Harness { view, _dir, .. } = h;
        drop(view);
        assert_eq!(
            std::fs::read_to_string(Settings::path(&root)).unwrap(),
            "the owner's file"
        );
    }

    /// Review A8: a failed save is retried later, not dropped.
    #[test]
    fn failed_settings_save_is_retried() {
        let mut h = Harness::new();
        h.frame(vec![]);
        let root = h.view.settings_root.clone().expect("harness root");
        let missing = root.join("not-yet");
        h.view.settings_root = Some(missing.clone());
        lock_settings(&h.view.settings).cursor_blink = true;
        h.view.settings_changed();
        std::thread::sleep(SETTINGS_SAVE_DEBOUNCE + Duration::from_millis(50));
        h.frame(vec![]);
        assert!(
            h.view.settings_changed_at.is_some(),
            "the save is still pending"
        );
        std::fs::create_dir(&missing).unwrap();
        h.view.settings_changed_at = Some(Instant::now() - SETTINGS_SAVE_DEBOUNCE);
        h.frame(vec![]);
        assert!(Settings::load(&missing).cursor_blink);
        assert!(h.view.settings_changed_at.is_none());
    }

    /// Review B3 (T10): with Large UI text the sidebar head's meta line shows as much of the
    /// root as with Medium (the head is a fixed block: its title and meta line keep their
    /// token sizes), and the frame passes the shape audit.
    #[test]
    fn large_text_keeps_the_sidebar_head_and_passes_the_audit() {
        let ws = MemoryWorkspace::new(vec![(
            Repo {
                name: "app".into(),
                root: "/w/WebstormProjects/app".into(),
                kind: RepoKind::Git,
            },
            vec![wt("/w/WebstormProjects/app", "main", true)],
        )]);
        let mut h = Harness::with(ws);
        let meta = |out: &egui::FullOutput| {
            fn walk(s: &egui::Shape, v: &mut Vec<(String, Rect)>) {
                match s {
                    egui::Shape::Vec(x) => x.iter().for_each(|s| walk(s, v)),
                    egui::Shape::Text(t) => v.push((
                        t.galley.job.text.clone(),
                        t.galley.rect.translate(t.pos.to_vec2()),
                    )),
                    _ => {}
                }
            }
            let mut v = Vec::new();
            for c in &out.shapes {
                walk(&c.shape, &mut v);
            }
            v.into_iter()
                .find(|(t, _)| t.starts_with("01 REPOS"))
                .expect("the head's meta line")
        };
        let (medium, _) = meta(&h.frame(vec![]));
        assert!(medium.ends_with("PROJECTS"), "{medium}");
        h.ui_text_size(fonts::UiTextSize::Large);
        h.frame(vec![]);
        let out = h.frame(vec![]);
        assert_eq!(fonts::ui_text_size(), fonts::UiTextSize::Medium, "restored");
        let (large, at) = meta(&out);
        assert_eq!(large, medium, "Large text cuts the root further");
        let sidebar = h.view.frame.sidebar;
        assert!(
            at.max.x <= sidebar.max.x - twenty2nd_ui::tokens::LAYOUT_SIDE_PAD + 0.5,
            "{at:?}"
        );
        crate::sidebar::assert_frame_shapes(&out.shapes, h.view.platform, false, None);
        // The rest of the chrome does follow Large: the sidebar's rows grow.
        assert!(lock_settings(&h.view.settings).ui_text_size == fonts::UiTextSize::Large);
    }

    /// The Harness pins Dark through the settings, whatever `TWENTY2ND_SCHEME` says.
    #[test]
    fn harness_runs_dark_through_settings() {
        let mut h = Harness::new();
        h.frame(vec![]);
        assert_eq!(h.view.prefs.scheme, Scheme::Dark);
        assert_eq!(lock_settings(&h.view.settings).scheme, Scheme::Dark);
        assert_eq!(t().name, "22nd Dark");
    }

    /// The Settings window through the whole view: commands, popover, daemon row.
    mod settings_view_tests {
        include!("settings_view_tests.rs");
    }

    /// The Settings Accounts page, the quota switches and the per-session account.
    mod accounts_screen_tests {
        include!("accounts_screen_tests.rs");
    }
}

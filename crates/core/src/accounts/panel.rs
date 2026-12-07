//! Runs every `AccountsHome` call on its own job thread (never the UI thread: a remove can
//! hold the accounts lock for up to 15 s while the account signs out) and keeps what the
//! picker shows. Statuses and e-mails live only in memory and are never logged; error
//! messages never include command output.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use twenty2nd_accounts::home::SyncOutcome;
#[cfg(unix)]
use twenty2nd_accounts::runner::login_shell_path;
use twenty2nd_accounts::{
    Account, AccountError, AccountId, AccountStatus, AccountsHome, Selection, Tool,
};
use twenty2nd_usage::{AccountRef, UsageService, UsageTarget};

use crate::accounts::screen::{ScreenEvent, UsageModel};
use crate::accounts::view::{AccountAction, AccountsView, ToolState};
use crate::daemon::wiring::ShellEnvSource;
use crate::jobs::{JobHandle, JobPoll, Jobs};
use crate::models::clock::now_unix;
use crate::waker::Waker;

/// How long reading the owner's login-shell `PATH` may take.
#[cfg(unix)]
const LOGIN_PATH_TIMEOUT: Duration = Duration::from_secs(5);

/// Finds the owner's real `PATH` (blocking; runs on the accounts job thread).
pub type PathProbe = Arc<dyn Fn() -> Option<OsString> + Send + Sync>;

/// `$SHELL -l -i -c` with a 5 s timeout.
#[cfg(unix)]
pub fn login_path_probe() -> PathProbe {
    Arc::new(|| {
        let shell = std::env::var_os("SHELL")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/zsh".into());
        login_shell_path(Path::new(&shell), LOGIN_PATH_TIMEOUT)
    })
}

/// Windows has no login shell: the owner's `PATH` is the one the app inherited.
#[cfg(windows)]
pub fn login_path_probe() -> PathProbe {
    Arc::new(|| std::env::var_os("PATH"))
}

/// Prefix of the status-line banner when the shims cannot be installed.
pub const UNAVAILABLE: &str = "accounts unavailable";
/// Shown (in the waiting colour) when a removed account's CLI logout failed or timed out.
/// A focus gain re-checks statuses at most this often.
const FOCUS_REFRESH: Duration = Duration::from_secs(30);
/// Shown when a background accounts task ended without a result (it panicked).
const TASK_FAILED: &str = "accounts: a background task failed";
pub const SIGN_OUT_UNFINISHED: &str = "Sign-out did not finish; the Keychain entry may remain.";

/// What startup runs (swappable in tests): `install`, then, once shells may use the shims,
/// `sync_all`.
#[derive(Clone, Copy)]
pub struct Startup {
    pub install: fn(&AccountsHome) -> Result<(), AccountError>,
    pub sync: fn(&AccountsHome) -> Result<Vec<SyncOutcome>, AccountError>,
}

impl Default for Startup {
    fn default() -> Self {
        Startup {
            install: AccountsHome::install,
            sync: AccountsHome::sync_all,
        }
    }
}

/// How install went, when it did not fail.
enum Installed {
    /// Shims and wrapper are in place: accounts are managed.
    Yes,
    /// Accounts do not exist on this platform yet (Windows before W3). Expected, so quiet: no
    /// status-line banner; the Accounts page shows this text instead of the tools.
    Deferred(&'static str),
}

/// Diverged entries per account, and per-account sync problems.
type Synced = Result<(Diverged, Vec<String>), String>;
type Diverged = HashMap<(Tool, AccountId), Vec<String>>;
/// Per tool: accounts and selection; plus the tools set up on this machine.
type Loaded = Result<(Vec<(Tool, Vec<Account>, Selection)>, Vec<Tool>), String>;

/// A finished accounts job.
enum Done {
    Loaded(Loaded),
    Selected(Tool, Result<(Selection, Vec<String>), String>),
    Added(Tool, Result<Account, String>),
    Removed(Tool, AccountId, Result<bool, String>),
    Relinked(Tool, AccountId, String, Result<(), String>),
    LoggedOut(Tool, Result<bool, String>),
}

struct Op {
    /// What the picker shows while it runs.
    busy: String,
    job: JobHandle<Done>,
}

pub struct AccountsPanel {
    source: ShellEnvSource,
    /// Install, sync and every change (select, add, remove, relink), in order.
    jobs: Option<Jobs>,
    /// Status checks (up to 10 s each) on their own thread, so a change never waits for them.
    status_jobs: Option<Jobs>,
    probe: PathProbe,
    startup: Startup,
    install: Option<JobHandle<Result<Installed, String>>>,
    /// Accounts arrive later on this platform (see [`Installed::Deferred`]).
    deferred: Option<&'static str>,
    sync: Option<JobHandle<Synced>>,
    /// When statuses were last asked for.
    last_status: Option<Instant>,
    banner: Option<String>,
    /// One-line problems for the status line, taken by the view.
    messages: Vec<String>,
    view: AccountsView,
    loaded: Vec<(Tool, Vec<Account>, Selection)>,
    statuses: HashMap<(Tool, AccountId), AccountStatus>,
    diverged: Diverged,
    ops: Vec<Op>,
    status_job: Option<JobHandle<Vec<(Tool, AccountId, AccountStatus)>>>,
    /// A status check was asked for while one ran: run another when it ends.
    status_again: bool,
    /// Accounts to log in (in a new terminal tab), taken by the view.
    logins: Vec<(Tool, AccountId)>,
    /// Tools set up on this machine (the Accounts page lists only these).
    installed: Vec<Tool>,
    /// Tools whose binary is on the owner's login `PATH`, with the file found.
    on_path: Vec<(Tool, PathBuf)>,
    path_job: Option<JobHandle<Vec<(Tool, PathBuf)>>>,
    /// The quota service, when the app started one.
    usage: Option<Arc<UsageService>>,
    /// What the service was last told to poll.
    targets: Vec<UsageTarget>,
    /// Why the last login could not start, shown on the Accounts page.
    problem: Option<String>,
    /// Writing the agent hook files (S9), once per run.
    hooks: Option<JobHandle<Result<(), String>>>,
    #[cfg_attr(windows, allow(dead_code, reason = "no agent hooks before W3"))]
    hooks_started: bool,
    /// The hook program, waiting for the shim install to succeed (dropped if it fails).
    #[cfg_attr(windows, allow(dead_code, reason = "no agent hooks before W3"))]
    hooks_pending: Option<PathBuf>,
}

/// The executable file `name` in one of the directories of `path`: the first one found.
#[cfg(unix)]
fn on_path(path: &OsStr, name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|f| {
            std::fs::metadata(f).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

/// What `name` resolves to on `path` with `PATHEXT` (`claude.cmd`, `codex.exe`, ...): the
/// exact file discovery found.
#[cfg(windows)]
fn on_path(path: &OsStr, name: &str) -> Option<PathBuf> {
    struct FsProbe;
    impl twenty2nd_os::which::FileProbe for FsProbe {
        fn file_len(&self, path: &str) -> Option<u64> {
            std::fs::metadata(path)
                .ok()
                .filter(|m| m.is_file())
                .map(|m| m.len())
        }
    }
    let pathext = std::env::var("PATHEXT").ok();
    twenty2nd_os::which::which_windows(
        name,
        &path.to_string_lossy(),
        pathext.as_deref(),
        None,
        &FsProbe,
    )
    .map(PathBuf::from)
}

fn load(home: &AccountsHome) -> Loaded {
    let tools: Vec<_> = Tool::ALL
        .iter()
        .map(|&tool| {
            let accounts = home.accounts(tool).map_err(|e| format!("accounts: {e}"))?;
            Ok((tool, accounts, home.selection(tool)))
        })
        .collect::<Result<_, String>>()?;
    let installed = tools
        .iter()
        .filter(|(tool, accounts, _): &&(Tool, Vec<Account>, Selection)| {
            !accounts.is_empty() || home.tool_present(*tool)
        })
        .map(|(tool, ..)| *tool)
        .collect();
    Ok((tools, installed))
}

impl AccountsPanel {
    /// No accounts: shells are plain login shells, nothing runs, no picker.
    pub fn disabled() -> AccountsPanel {
        AccountsPanel {
            source: ShellEnvSource::default(),
            jobs: None,
            status_jobs: None,
            probe: Arc::new(|| None),
            startup: Startup::default(),
            install: None,
            deferred: None,
            sync: None,
            last_status: None,
            banner: None,
            messages: Vec::new(),
            view: AccountsView::new(),
            loaded: Vec::new(),
            statuses: HashMap::new(),
            diverged: HashMap::new(),
            ops: Vec::new(),
            status_job: None,
            status_again: false,
            logins: Vec::new(),
            installed: Vec::new(),
            on_path: Vec::new(),
            path_job: None,
            usage: None,
            targets: Vec::new(),
            problem: None,
            hooks: None,
            hooks_started: false,
            hooks_pending: None,
        }
    }

    /// Starts `install` on a job thread of its own; `sync_all`, the login `PATH`, the
    /// registry and the statuses follow once install succeeded. `waker` wakes the UI when a
    /// job finishes.
    pub fn start(waker: Waker, home: Arc<AccountsHome>, probe: PathProbe) -> Self {
        Self::start_with(waker, home, probe, Startup::default())
    }

    pub fn start_with(
        waker: Waker,
        home: Arc<AccountsHome>,
        probe: PathProbe,
        startup: Startup,
    ) -> Self {
        let jobs = Jobs::new(waker.clone());
        let source = ShellEnvSource::new(Arc::clone(&home));
        let s = source.clone();
        let install = jobs.spawn(move || match (startup.install)(&home) {
            Ok(()) => {
                s.mark_installed();
                Ok(Installed::Yes)
            }
            Err(AccountError::Unsupported(why)) => Ok(Installed::Deferred(why)),
            Err(e) => Err(format!("{UNAVAILABLE}: {e}")),
        });
        AccountsPanel {
            source,
            jobs: Some(jobs),
            status_jobs: Some(Jobs::new(waker)),
            probe,
            startup,
            install: Some(install),
            ..AccountsPanel::disabled()
        }
    }

    /// After install: re-link every account (diverged entries surface in the picker), read
    /// the login `PATH` (once per run), then load the registry.
    fn after_install(&mut self) {
        let (Some(jobs), Some(home)) = (&self.jobs, self.source.home()) else {
            return;
        };
        let sync = self.startup.sync;
        let h = Arc::clone(home);
        self.sync = Some(jobs.spawn(move || -> Synced {
            let outcomes = sync(&h).map_err(|e| format!("accounts sync: {e}"))?;
            let mut diverged = Diverged::new();
            let mut problems = Vec::new();
            for (tool, id, r) in outcomes {
                match r {
                    Ok(report) if !report.diverged.is_empty() => {
                        diverged.insert((tool, id), report.diverged);
                    }
                    Ok(_) => {}
                    Err(e) => problems.push(format!("{} account {id}: {e}", tool.name())),
                }
            }
            Ok((diverged, problems))
        }));
        self.find_tools();
    }

    /// Accounts are deferred on this platform: no sync and no management, but the tools on
    /// `PATH` and the (empty) registry are still read, so the launcher can start them with the
    /// system login.
    fn after_deferred(&mut self, why: &'static str) {
        self.deferred = Some(why);
        self.find_tools();
    }

    /// Read the login `PATH` (once per run) for the tools on it, then load the registry.
    fn find_tools(&mut self) {
        let Some(status_jobs) = &self.status_jobs else {
            return;
        };
        let s = self.source.clone();
        let probe = Arc::clone(&self.probe);
        // The tools whose binary is on the login `PATH` count as installed even when their
        // config directory does not exist yet (an account can still be added).
        self.path_job = Some(status_jobs.spawn(move || {
            let path = s.probe_user_path(|| probe());
            Tool::ALL
                .into_iter()
                .filter_map(|t| Some((t, on_path(path?, t.name())?)))
                .collect()
        }));
        self.reload();
    }

    /// Running agents per account they were launched with, for the Remove and Log out bands.
    pub fn set_agent_counts(
        &mut self,
        counts: HashMap<(Tool, AccountId), usize>,
        unknown: HashMap<Tool, usize>,
    ) {
        self.view.set_agents(counts, unknown);
    }

    pub fn source(&self) -> &ShellEnvSource {
        &self.source
    }

    /// Install has finished (either way); shells spawned from now on get the right env.
    pub fn settled(&self) -> bool {
        self.install.is_none()
    }

    /// Installed and usable: the picker is shown and actions run.
    fn available(&self) -> bool {
        self.jobs.is_some() && self.source.installed_home().is_some() && self.banner.is_none()
    }

    /// `accounts unavailable: <error>` when the shims could not be installed. Never set when
    /// accounts are merely deferred on this platform.
    pub fn banner(&self) -> Option<&str> {
        self.banner.as_deref()
    }

    /// Accounts arrive later on this platform (Windows before W3): agents run with the
    /// system login.
    pub fn deferred(&self) -> bool {
        self.deferred.is_some()
    }

    /// What the Accounts page shows instead of the tools: the setup problem, or why accounts
    /// are not here yet.
    pub fn screen_notice(&self) -> Option<&str> {
        self.banner.as_deref().or(self.deferred)
    }

    pub fn take_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.messages)
    }

    pub fn take_logins(&mut self) -> Vec<(Tool, AccountId)> {
        std::mem::take(&mut self.logins)
    }

    /// What is running, for the picker (`None` when nothing is).
    pub fn busy(&self) -> Option<&str> {
        self.ops.first().map(|o| o.busy.as_str())
    }

    /// No job of this panel is running.
    #[cfg(any(test, feature = "test-util"))]
    pub fn idle(&self) -> bool {
        self.install.is_none()
            && self.sync.is_none()
            && self.ops.is_empty()
            && self.status_job.is_none()
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn toggle(&mut self, tool: Tool) {
        self.view.toggle(tool);
    }

    /// The add or remove band is open: it takes the keyboard.
    pub fn has_dialog(&self) -> bool {
        self.view.has_dialog()
    }

    /// The tool's picker is open in the ⚙ popover.
    pub fn picker_open(&self, tool: Tool) -> bool {
        self.view.is_open(tool)
    }

    /// Open or close the tool's picker (one open at a time).
    pub fn toggle_picker(&mut self, tool: Tool) {
        self.view.toggle(tool);
    }

    /// Close the open picker; `false` when none was open.
    pub fn close_picker(&mut self) -> bool {
        self.view.close_picker()
    }

    /// The picker works: accounts are installed here (not deferred, no setup problem).
    pub fn can_pick(&self) -> bool {
        self.available()
    }

    /// The picker and band state, for drawing.
    pub fn view_mut(&mut self) -> &mut AccountsView {
        &mut self.view
    }

    /// Per-tool state for the picker.
    pub fn states(&self) -> Vec<ToolState> {
        self.loaded
            .iter()
            .map(|(tool, accounts, selection)| {
                let of_tool = |(t, id): &(Tool, AccountId)| (*t == *tool).then(|| id.clone());
                ToolState {
                    tool: *tool,
                    accounts: accounts.clone(),
                    selection: selection.clone(),
                    statuses: self
                        .statuses
                        .iter()
                        .filter_map(|(k, v)| of_tool(k).map(|id| (id, v.clone())))
                        .collect(),
                    diverged: self
                        .diverged
                        .iter()
                        .filter_map(|(k, v)| of_tool(k).map(|id| (id, v.clone())))
                        .collect(),
                    installed: self.is_installed(*tool),
                }
            })
            .collect()
    }

    fn label_of(&self, tool: Tool, id: &AccountId) -> String {
        self.loaded
            .iter()
            .filter(|(t, ..)| *t == tool)
            .flat_map(|(_, a, _)| a)
            .find(|a| &a.id == id)
            .map_or_else(|| id.to_string(), |a| a.label.clone())
    }

    fn run(&mut self, busy: String, f: impl FnOnce(&AccountsHome) -> Done + Send + 'static) {
        let (Some(jobs), Some(home)) = (&self.jobs, self.source.home()) else {
            return;
        };
        let home = Arc::clone(home);
        let job = jobs.spawn(move || f(&home));
        self.ops.push(Op { busy, job });
    }

    fn reload(&mut self) {
        self.run("loading accounts…".to_owned(), |home| {
            Done::Loaded(load(home))
        });
    }

    /// Check every account's login state (statuses show `checking…` meanwhile). Needs the
    /// owner's login `PATH`; without it statuses are unknown.
    pub fn refresh_statuses(&mut self) {
        if !self.available() {
            return;
        }
        if self.status_job.is_some() {
            self.status_again = true;
            return;
        }
        let (Some(jobs), Some(home)) = (&self.status_jobs, self.source.home()) else {
            return;
        };
        let accounts: Vec<(Tool, AccountId)> = self
            .loaded
            .iter()
            .flat_map(|(tool, a, _)| a.iter().map(move |a| (*tool, a.id.clone())))
            .collect();
        if accounts.is_empty() {
            return;
        }
        for key in &accounts {
            self.statuses.insert(key.clone(), AccountStatus::Checking);
        }
        self.last_status = Some(Instant::now());
        let home = Arc::clone(home);
        let source = self.source.clone();
        let probe = Arc::clone(&self.probe);
        self.status_job = Some(jobs.spawn(move || {
            let path = source.probe_user_path(|| probe()).map(OsStr::to_os_string);
            accounts
                .into_iter()
                .map(|(tool, id)| {
                    let st = match &path {
                        Some(p) => home.status(tool, &id, p),
                        None => AccountStatus::Unknown,
                    };
                    (tool, id, st)
                })
                .collect()
        }));
    }

    /// Run what the owner asked for in the picker.
    pub fn act(&mut self, action: AccountAction) {
        match action {
            AccountAction::LogIn(tool, id) => self.logins.push((tool, id)),
            AccountAction::Refresh => self.refresh_quota(),
            _ if !self.available() => {}
            AccountAction::LogOut(tool, id) => {
                let busy = format!("signing out {}…", self.label_of(tool, &id));
                let source = self.source.clone();
                let probe = Arc::clone(&self.probe);
                self.run(busy, move |home| {
                    let path = source
                        .probe_user_path(|| probe())
                        .map(OsStr::to_os_string)
                        .unwrap_or_default();
                    let r = home.log_out(tool, &id, &path);
                    Done::LoggedOut(tool, r.map_err(|e| e.to_string()))
                });
            }
            AccountAction::Select(tool, sel) => {
                let name = match &sel {
                    Selection::System => "system".to_owned(),
                    Selection::Account(id) => self.label_of(tool, id),
                };
                self.run(
                    format!("switching {} to {name}…", tool.name()),
                    move |home| {
                        Done::Selected(
                            tool,
                            home.select(tool, &sel)
                                .map(|r| (sel, r.diverged))
                                .map_err(|e| e.to_string()),
                        )
                    },
                );
            }
            AccountAction::Add(tool, label) => {
                self.run(format!("adding {label}…"), move |home| {
                    Done::Added(
                        tool,
                        home.add(tool, &label, now_unix())
                            .map_err(|e| e.to_string()),
                    )
                });
            }
            AccountAction::Remove(tool, id) => {
                let busy = format!(
                    "removing {}… signing out (up to 15 s)",
                    self.label_of(tool, &id)
                );
                let source = self.source.clone();
                let probe = Arc::clone(&self.probe);
                self.run(busy, move |home| {
                    // Without the owner's PATH the logout cannot find the CLI; the account is
                    // still removed and the warning says so.
                    let path = source
                        .probe_user_path(|| probe())
                        .map(OsStr::to_os_string)
                        .unwrap_or_default();
                    let r = home.remove(tool, &id, &path);
                    Done::Removed(tool, id, r.map(|o| o.signed_out).map_err(|e| e.to_string()))
                });
            }
            AccountAction::Relink(tool, id, name) => {
                // Only names the last sync reported as diverged (never anything else).
                let reported = self
                    .diverged
                    .get(&(tool, id.clone()))
                    .is_some_and(|names| names.contains(&name));
                if !reported {
                    return;
                }
                self.run(format!("re-sharing {name}…"), move |home| {
                    let r = home.relink(tool, &id, &name, now_unix());
                    Done::Relinked(tool, id, name, r.map(drop).map_err(|e| e.to_string()))
                });
            }
        }
    }

    /// The window came back into focus: logins may have changed meanwhile. At most every
    /// 30 s, so switching windows does not keep the status thread busy.
    pub fn on_focus_gained(&mut self) {
        if self
            .last_status
            .is_none_or(|t| t.elapsed() >= FOCUS_REFRESH)
        {
            self.refresh_statuses();
        }
    }

    /// Write `<root>/agent-hooks/` for `hook_exe` (`22nd-daemon`) on the accounts job thread,
    /// once the shims are installed (never when that install failed or is deferred: without
    /// shims nothing reads the files); once per run, nothing without accounts. Never touches
    /// the owner's config (`twenty2nd_accounts::hooks::install_hooks`). A failure is one
    /// status-line message.
    #[cfg(unix)]
    pub fn install_agent_hooks(&mut self, hook_exe: PathBuf) {
        if self.hooks_started || self.jobs.is_none() || self.source.home().is_none() {
            return;
        }
        self.hooks_started = true;
        if self.install.is_some() {
            self.hooks_pending = Some(hook_exe);
        } else if self.source.installed_home().is_some() {
            self.spawn_hooks(hook_exe);
        }
    }

    #[cfg(unix)]
    fn spawn_hooks(&mut self, hook_exe: PathBuf) {
        let (Some(jobs), Some(home)) = (&self.jobs, self.source.installed_home()) else {
            return;
        };
        let layout = home.layout().clone();
        self.hooks = Some(jobs.spawn(move || {
            twenty2nd_accounts::hooks::install_hooks(&layout, &hook_exe)
                .map_err(|e| format!("agent hooks: {e}"))
        }));
    }

    /// Collect finished jobs; call once per frame.
    pub fn poll(&mut self) {
        if let Some(h) = &mut self.hooks {
            match h.poll() {
                JobPoll::Pending => {}
                JobPoll::Ready(r) => {
                    self.hooks = None;
                    if let Err(e) = r {
                        self.messages.push(e);
                    }
                }
                JobPoll::Gone => {
                    self.hooks = None;
                    self.messages.push(TASK_FAILED.to_owned());
                }
            }
        }
        if let Some(h) = &mut self.path_job {
            let found = match h.poll() {
                JobPoll::Pending => None,
                JobPoll::Ready(tools) => Some(tools),
                JobPoll::Gone => Some(Vec::new()),
            };
            if let Some(tools) = found {
                self.path_job = None;
                self.on_path = tools;
                self.sync_usage_targets();
            }
        }
        if let Some(h) = &mut self.install {
            match h.poll() {
                JobPoll::Pending => {}
                JobPoll::Ready(Ok(Installed::Yes)) => {
                    self.install = None;
                    self.after_install();
                    #[cfg(unix)]
                    if let Some(exe) = self.hooks_pending.take() {
                        self.spawn_hooks(exe);
                    }
                }
                JobPoll::Ready(Ok(Installed::Deferred(why))) => {
                    self.install = None;
                    self.after_deferred(why);
                }
                JobPoll::Ready(Err(banner)) => {
                    self.install = None;
                    self.banner = Some(banner);
                }
                // Install panicked: no shims, plain shells, and say so.
                JobPoll::Gone => {
                    self.install = None;
                    self.banner = Some(format!("{UNAVAILABLE}: install did not finish"));
                }
            }
        }
        // An install that failed, was deferred or panicked drops a waiting hook install.
        if self.install.is_none() {
            self.hooks_pending = None;
        }
        if let Some(h) = &mut self.sync {
            match h.poll() {
                JobPoll::Pending => {}
                JobPoll::Ready(r) => {
                    self.sync = None;
                    match r {
                        Ok((diverged, problems)) => {
                            self.diverged.extend(diverged);
                            self.messages.extend(problems);
                        }
                        // The picker stays: the owner can still switch, e.g. back to system.
                        Err(e) => self.messages.push(e),
                    }
                }
                JobPoll::Gone => {
                    self.sync = None;
                    self.messages.push(TASK_FAILED.to_owned());
                }
            }
        }
        let mut done = Vec::new();
        let mut gone = false;
        self.ops.retain_mut(|op| match op.job.poll() {
            JobPoll::Pending => true,
            JobPoll::Ready(d) => {
                done.push(d);
                false
            }
            JobPoll::Gone => {
                gone = true;
                false
            }
        });
        for d in done {
            self.finish(d);
        }
        if gone {
            self.messages.push(TASK_FAILED.to_owned());
            self.reload();
        }
        if let Some(h) = &mut self.status_job {
            let list = match h.poll() {
                JobPoll::Pending => None,
                JobPoll::Ready(list) => Some(list),
                JobPoll::Gone => Some(Vec::new()),
            };
            if let Some(list) = list {
                self.status_job = None;
                for (tool, id, st) in list {
                    let key = (tool, id);
                    // Only accounts still listed (one may have been removed meanwhile).
                    if self.statuses.contains_key(&key) {
                        self.statuses.insert(key, st);
                    }
                }
                // Anything still `checking…` (the check panicked) is unknown.
                for st in self.statuses.values_mut() {
                    if *st == AccountStatus::Checking {
                        *st = AccountStatus::Unknown;
                    }
                }
                self.sync_usage_targets();
                if std::mem::take(&mut self.status_again) {
                    self.refresh_statuses();
                }
            }
        }
    }

    fn finish(&mut self, done: Done) {
        match done {
            Done::Loaded(Ok((loaded, installed))) => {
                self.installed = installed;
                let first = self.loaded.is_empty();
                let keys: Vec<(Tool, AccountId)> = loaded
                    .iter()
                    .flat_map(|(t, a, _)| a.iter().map(move |a| (*t, a.id.clone())))
                    .collect();
                self.statuses.retain(|k, _| keys.contains(k));
                self.diverged.retain(|k, _| keys.contains(k));
                let unknown = keys.iter().any(|k| !self.statuses.contains_key(k));
                self.loaded = loaded;
                self.sync_usage_targets();
                if first || unknown {
                    self.refresh_statuses();
                }
            }
            Done::Loaded(Err(e)) => self.messages.push(e),
            Done::Selected(tool, Ok((sel, diverged))) => {
                if let Selection::Account(id) = sel {
                    if diverged.is_empty() {
                        self.diverged.remove(&(tool, id));
                    } else {
                        self.diverged.insert((tool, id), diverged);
                    }
                }
                self.reload();
            }
            Done::Added(tool, Ok(account)) => {
                self.logins.push((tool, account.id));
                self.reload();
            }
            Done::Removed(tool, id, result) => {
                match result {
                    Ok(true) => {}
                    Ok(false) => self.messages.push(SIGN_OUT_UNFINISHED.to_owned()),
                    Err(e) => self.messages.push(format!("remove {}: {e}", tool.name())),
                }
                self.statuses.remove(&(tool, id.clone()));
                self.diverged.remove(&(tool, id));
                self.reload();
            }
            Done::LoggedOut(tool, result) => {
                match result {
                    Ok(true) => {}
                    Ok(false) => self
                        .messages
                        .push(format!("{}: sign-out did not finish", tool.name())),
                    Err(e) => self.messages.push(format!("log out {}: {e}", tool.name())),
                }
                self.refresh_statuses();
            }
            Done::Relinked(tool, id, name, Ok(())) => {
                let key = (tool, id);
                if let Some(names) = self.diverged.get_mut(&key) {
                    names.retain(|n| n != &name);
                    if names.is_empty() {
                        self.diverged.remove(&key);
                    }
                }
            }
            Done::Selected(tool, Err(e))
            | Done::Added(tool, Err(e))
            | Done::Relinked(tool, _, _, Err(e)) => {
                self.messages.push(format!("{} account: {e}", tool.name()));
                self.reload();
            }
        }
    }

    /// The quota service (the app starts one; tests pass a fake fetcher).
    pub fn set_usage(&mut self, usage: Arc<UsageService>) {
        self.usage = Some(usage);
        self.targets.clear();
        self.sync_usage_targets();
    }

    /// What the service should poll: the system login and every account not known to be
    /// signed out, per tool set up on this machine.
    fn wanted_targets(&self) -> Vec<UsageTarget> {
        let mut out = Vec::new();
        for (tool, accounts, _) in &self.loaded {
            if !self.is_installed(*tool) {
                continue;
            }
            out.push(UsageTarget {
                tool: *tool,
                account: AccountRef::System,
            });
            for a in accounts {
                if self.statuses.get(&(*tool, a.id.clone())) == Some(&AccountStatus::SignedOut) {
                    continue;
                }
                out.push(UsageTarget {
                    tool: *tool,
                    account: AccountRef::Account(a.id.clone()),
                });
            }
        }
        out
    }

    /// Tell the service about the accounts, only when the list changed.
    fn sync_usage_targets(&mut self) {
        let Some(usage) = &self.usage else {
            return;
        };
        let wanted = self.wanted_targets();
        if wanted != self.targets {
            usage.set_targets(wanted.clone());
            self.targets = wanted;
        }
    }

    /// One usage entry per installed provider, for its selected account. A provider whose
    /// quota is off or not fetched yet has none.
    pub fn active_usage(&self) -> Vec<crate::accounts::quota::ProviderUsage> {
        let Some(usage) = self.usage.as_ref() else {
            return Vec::new();
        };
        Tool::ALL
            .into_iter()
            .filter(|t| self.is_installed(*t))
            .filter_map(|tool| {
                let account = match self.selection_of(tool)? {
                    Selection::System => AccountRef::System,
                    Selection::Account(id) => AccountRef::Account(id),
                };
                crate::accounts::quota::provider_usage(
                    &usage.entry(&UsageTarget { tool, account })?,
                )
            })
            .collect()
    }

    /// An account needs the owner (the ⚙ badge, spec §6): the selected account of a tool set
    /// up here is signed out, accounts could not be set up (banner), or a login failed.
    pub fn needs_attention(&self) -> bool {
        if self.banner.is_some() || self.problem.is_some() {
            return true;
        }
        self.loaded.iter().any(|(tool, _, selection)| {
            let Selection::Account(id) = selection else {
                return false;
            };
            self.is_installed(*tool)
                && self.statuses.get(&(*tool, id.clone())) == Some(&AccountStatus::SignedOut)
        })
    }

    /// The active account label per installed provider, for the sidebar footer: `system` for
    /// the system login, otherwise the account's label.
    pub fn footer_accounts(&self) -> Vec<(Tool, String)> {
        Tool::ALL
            .into_iter()
            .filter(|t| self.is_installed(*t))
            .filter_map(|tool| {
                let name = match self.selection_of(tool)? {
                    Selection::System => "system".to_owned(),
                    Selection::Account(id) => self.label_of(tool, &id),
                };
                Some((tool, name))
            })
            .collect()
    }

    /// The tool is set up here: config dir or accounts, or its binary is on the login `PATH`.
    fn is_installed(&self, tool: Tool) -> bool {
        self.installed.contains(&tool) || self.tool_exe(tool).is_some()
    }

    /// The file the login `PATH` resolved `tool` to (once the `PATH` has been read).
    pub fn tool_exe(&self, tool: Tool) -> Option<&Path> {
        self.on_path
            .iter()
            .find(|(t, _)| *t == tool)
            .map(|(_, p)| p.as_path())
    }

    /// The picker's current choice for `tool` (`None` until the accounts are loaded).
    pub fn selection_of(&self, tool: Tool) -> Option<Selection> {
        self.loaded
            .iter()
            .find(|(t, ..)| *t == tool)
            .map(|(_, _, s)| s.clone())
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn usage_for_test(&self) -> &Arc<UsageService> {
        self.usage.as_ref().unwrap()
    }

    /// A login tab could not be started: the Accounts page says why (and ⚙ shows its dot).
    pub fn login_failed(&mut self, why: String) {
        self.problem = Some(why);
    }

    /// A login tab was started: an earlier failure is over. (The view brings the main
    /// window, where the tab is, to the front; Settings stays open.)
    pub fn login_started(&mut self) {
        self.problem = None;
    }

    /// Close the open add / remove / log-out band (the Accounts page it belongs to is gone).
    pub fn cancel_dialog(&mut self) {
        self.view.cancel();
    }

    /// What the usage service knows, copied out for one pass of the Accounts page (`None`:
    /// no usage service).
    pub fn usage_model(&self) -> Option<UsageModel> {
        self.usage.as_ref().map(|u| {
            let settings = u.settings();
            UsageModel {
                entries: u.snapshot(),
                enabled: settings.enabled,
                claude_keychain: settings.claude_keychain,
            }
        })
    }

    /// Why the last login could not start (the Accounts page shows it).
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Run what the owner asked for on the Accounts page (the page's own settings, "Show
    /// quota" and the warning level, are applied by the caller).
    pub fn screen_event(&mut self, event: ScreenEvent) {
        match event {
            // Signing out under running agents asks first.
            ScreenEvent::Action(AccountAction::LogOut(tool, id)) => {
                let account = self
                    .loaded
                    .iter()
                    .filter(|(t, ..)| *t == tool)
                    .flat_map(|(_, a, _)| a)
                    .find(|a| a.id == id)
                    .cloned();
                match account {
                    Some(a) if self.view.agents_at_risk(&a) > 0 => self.view.start_log_out(a),
                    _ => self.act(AccountAction::LogOut(tool, id)),
                }
            }
            ScreenEvent::Action(a) => self.act(a),
            ScreenEvent::Add(tool) => self.view.start_add(tool),
            ScreenEvent::AskRemove(account) => self.view.start_remove(account),
            ScreenEvent::RefreshQuota => self.refresh_quota(),
            ScreenEvent::SetEnabled(on) => {
                if let Some(u) = &self.usage {
                    if let Err(e) = u.set_enabled(on) {
                        self.messages.push(format!("usage quota setting: {e}"));
                    }
                }
            }
            ScreenEvent::SetClaudeKeychain(on) => {
                if let Some(u) = &self.usage {
                    if let Err(e) = u.set_claude_keychain(on) {
                        self.messages.push(format!("usage quota setting: {e}"));
                    }
                }
            }
            ScreenEvent::DismissProblem => self.problem = None,
            // The page's own settings: the caller applies them.
            ScreenEvent::ShowQuota(_) | ScreenEvent::WarningLevel(_) => {}
        }
    }

    /// Ask for fresh quota numbers and login states (the service ignores a refresh that
    /// comes too soon after the last fetch).
    pub fn refresh_quota(&mut self) {
        if let Some(u) = &self.usage {
            u.refresh_all();
        }
        self.refresh_statuses();
    }

    /// When the last successful quota report arrived (any account), for "refreshed 2m ago".
    pub fn quota_updated(&self) -> Option<SystemTime> {
        self.usage
            .as_ref()
            .and_then(|u| crate::accounts::quota::last_success(&u.snapshot()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::accounts::view::{AccountAction, ToolState};
    use std::path::Path;
    use std::time::Instant;
    #[cfg(unix)]
    use twenty2nd_accounts::{AccountError, AccountId, AccountStatus, Selection};
    use twenty2nd_accounts::{SharedDirs, Tool};

    pub(crate) fn settle(panel: &mut AccountsPanel) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !panel.settled() && Instant::now() < deadline {
            panel.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(panel.settled(), "accounts startup never finished");
    }

    fn has_shims(panel: &AccountsPanel, cwd: &Path) -> bool {
        panel
            .source()
            .spec(cwd)
            .env
            .iter()
            .any(|(k, _)| k == "ZDOTDIR" || k == "TWENTY2ND_SHIM_DIR")
    }

    #[cfg(unix)]
    #[test]
    fn startup_installs_then_shells_get_shims() {
        let dir = crate::test_env::tempdir();
        let root = dir.path().join("root");
        let home = Arc::new(AccountsHome::new(
            root.clone(),
            SharedDirs::from_home(&dir.path().join("home")),
        ));
        let mut panel =
            AccountsPanel::start(Waker::noop(), home, Arc::new(|| Some("/fake/bin".into())));
        settle(&mut panel);
        assert_eq!(panel.banner(), None);
        assert!(root.join("bin").join("claude").is_file());
        assert!(root.join("shell").join("zsh").join(".zshenv").is_file());
        assert!(has_shims(&panel, dir.path()));
    }

    /// S9: the hook files land under `<root>/agent-hooks` only, once per run; the owner's
    /// `~/.claude`, `~/.codex` and `~/.claude.json` (temp `home`) are never created or touched.
    #[cfg(unix)]
    #[test]
    fn install_agent_hooks_writes_under_the_root_once() {
        use twenty2nd_accounts::hooks::{claude_settings_path, hook_status, HookStatus};
        let dir = crate::test_env::tempdir();
        let root = dir.path().join("root");
        let fake_home = dir.path().join("home");
        std::fs::create_dir_all(&fake_home).unwrap();
        let home = Arc::new(AccountsHome::new(
            root.clone(),
            SharedDirs::from_home(&fake_home),
        ));
        let mut panel = AccountsPanel::start(
            Waker::noop(),
            Arc::clone(&home),
            Arc::new(|| Some("/fake/bin".into())),
        );
        let exe = dir.path().join("app/22nd-daemon");
        panel.install_agent_hooks(exe.clone());
        // A second call (set_features after set_accounts) starts nothing more.
        panel.install_agent_hooks(dir.path().join("other/22nd-daemon"));
        settle(&mut panel);
        let deadline = Instant::now() + Duration::from_secs(5);
        while panel.hooks.is_some() && Instant::now() < deadline {
            panel.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(panel.hooks.is_none(), "hook install never finished");
        assert!(panel.messages.is_empty(), "{:?}", panel.messages);
        assert!(claude_settings_path(home.layout()).is_file());
        assert_eq!(hook_status(home.layout(), &exe), HookStatus::Current);
        assert_eq!(
            std::fs::read_dir(&fake_home).unwrap().count(),
            0,
            "nothing written to the owner's home"
        );

        // No accounts: nothing to install into.
        let mut off = AccountsPanel::disabled();
        off.install_agent_hooks(exe);
        assert!(off.hooks.is_none());
    }

    /// S9: no hook files when the shim install failed (nothing would read them), whether the
    /// request came before the install finished or after.
    #[cfg(unix)]
    #[test]
    fn install_agent_hooks_skipped_when_the_shim_install_failed() {
        let failing = Startup {
            install: |_| Err(AccountError::Io("disk full".into())),
            sync: |_| panic!("no sync after a failed install"),
        };
        // Asked before the install finished.
        let dir = crate::test_env::tempdir();
        let root = dir.path().join("root");
        let home = Arc::new(AccountsHome::new(
            root.clone(),
            SharedDirs::from_home(&dir.path().join("home")),
        ));
        let mut p = AccountsPanel::start_with(Waker::noop(), home, Arc::new(|| None), failing);
        p.install_agent_hooks(dir.path().join("app/22nd-daemon"));
        settle(&mut p);
        for _ in 0..50 {
            p.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(p.hooks.is_none() && p.hooks_pending.is_none());
        assert!(!root.join("agent-hooks").exists());
        // Asked after it failed.
        let dir = crate::test_env::tempdir();
        let mut p = plain_start(dir.path(), failing);
        p.install_agent_hooks(dir.path().join("app/22nd-daemon"));
        assert!(p.hooks.is_none());
        assert!(!dir.path().join("root/agent-hooks").exists());
    }

    /// A real install error (not Windows' quiet `Unsupported`) shows the banner on every
    /// platform.
    #[test]
    fn failed_install_shows_banner_and_plain_shells() {
        let dir = crate::test_env::tempdir();
        let panel = plain_start(
            dir.path(),
            Startup {
                install: |_| Err(AccountError::Io("disk full".into())),
                sync: |_| panic!("no sync after a failed install"),
            },
        );
        let banner = panel.banner().unwrap();
        assert!(banner.starts_with("accounts unavailable: "), "{banner}");
        assert!(banner.contains("disk full"), "{banner}");
        assert!(!has_shims(&panel, dir.path()));
        assert!(!panel.available());
        assert!(!panel.deferred());
    }

    #[test]
    fn disabled_panel_is_settled_and_plain() {
        let panel = AccountsPanel::disabled();
        assert!(panel.settled());
        assert!(!has_shims(&panel, Path::new("/tmp")));
    }

    #[cfg(unix)]
    const SIGNED_IN: &str = r#"{"loggedIn":true,"email":"a@example.test"}"#;

    /// Temp data root and fake `$HOME` (with a shared `~/.claude/settings.json`), plus a bin
    /// dir holding a fake `claude`: status prints `SIGNED_IN`, logout succeeds only while
    /// `<bin>/logout-ok` exists. The panel's login `PATH` is that bin dir alone.
    #[cfg(unix)]
    struct Fixture {
        dir: tempfile::TempDir,
        home: Arc<AccountsHome>,
    }

    #[cfg(unix)]
    impl Fixture {
        fn new() -> Fixture {
            let dir = crate::test_env::tempdir();
            let shared = dir.path().join("home/.claude");
            std::fs::create_dir_all(&shared).unwrap();
            std::fs::write(shared.join("settings.json"), b"{}").unwrap();
            let bin = dir.path().join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            let script = format!(
                "#!/bin/sh\ncase \"$1 $2\" in\n\
                 'auth status') [ -e '{bin}/slow' ] && sleep 3; printf '%s' '{SIGNED_IN}' ;;\n\
                 'auth logout') [ -e '{bin}/logout-ok' ] || exit 1 ;;\n\
                 esac\n",
                bin = bin.display()
            );
            let fake = bin.join("claude");
            std::fs::write(&fake, script).unwrap();
            twenty2nd_os::perms::set_mode(&fake, 0o755).unwrap();
            let home = Arc::new(AccountsHome::new(
                dir.path().join("root"),
                SharedDirs::from_home(&dir.path().join("home")),
            ));
            Fixture { dir, home }
        }

        fn panel(&self) -> AccountsPanel {
            let bin = self.dir.path().join("bin").into_os_string();
            let mut p = AccountsPanel::start(
                Waker::noop(),
                Arc::clone(&self.home),
                Arc::new(move || Some(bin.clone())),
            );
            settle(&mut p);
            wait_idle(&mut p);
            p
        }

        fn account_dir(&self, id: &str) -> std::path::PathBuf {
            self.dir.path().join("root/accounts/claude").join(id)
        }
    }

    fn wait_idle(panel: &mut AccountsPanel) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            panel.poll();
            if panel.idle() || Instant::now() > deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(panel.idle(), "accounts jobs never finished");
    }

    #[cfg(unix)]
    fn claude(panel: &AccountsPanel) -> ToolState {
        panel
            .states()
            .into_iter()
            .find(|s| s.tool == Tool::Claude)
            .unwrap()
    }

    #[cfg(unix)]
    fn work() -> AccountId {
        AccountId::parse("work").unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn add_selects_checks_status_and_asks_for_login() {
        let f = Fixture::new();
        let mut p = f.panel();
        p.act(AccountAction::Add(Tool::Claude, "Work".into()));
        assert!(p.busy().is_some());
        wait_idle(&mut p);
        let st = claude(&p);
        assert_eq!(st.accounts.len(), 1);
        assert_eq!(st.accounts[0].id, work());
        assert_eq!(st.selection, Selection::Account(work()));
        assert_eq!(p.take_logins(), vec![(Tool::Claude, work())]);
        assert!(matches!(
            st.statuses.get(&work()),
            Some(AccountStatus::SignedIn { email: Some(e), .. }) if e == "a@example.test"
        ));
        p.act(AccountAction::Select(Tool::Claude, Selection::System));
        wait_idle(&mut p);
        assert_eq!(claude(&p).selection, Selection::System);
        assert!(p.take_messages().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn remove_warns_when_sign_out_did_not_finish() {
        let f = Fixture::new();
        let mut p = f.panel();
        p.act(AccountAction::Add(Tool::Claude, "Work".into()));
        wait_idle(&mut p);
        p.act(AccountAction::Remove(Tool::Claude, work()));
        wait_idle(&mut p);
        assert_eq!(p.take_messages(), vec![SIGN_OUT_UNFINISHED.to_owned()]);
        assert!(claude(&p).accounts.is_empty());
        assert_eq!(claude(&p).selection, Selection::System);
        assert!(!f.account_dir("work").exists());
    }

    #[cfg(unix)]
    #[test]
    fn log_out_asks_first_only_when_agents_use_the_account() {
        let f = Fixture::new();
        let mut p = f.panel();
        p.act(AccountAction::Add(Tool::Claude, "Work".into()));
        wait_idle(&mut p);
        // No agent uses it: signs out at once, no band.
        p.screen_event(ScreenEvent::Action(AccountAction::LogOut(
            Tool::Claude,
            work(),
        )));
        assert!(!p.has_dialog());
        wait_idle(&mut p);
        // Two do: the band opens and nothing runs until it is confirmed.
        p.set_agent_counts(
            std::collections::HashMap::from([((Tool::Claude, work()), 2)]),
            Default::default(),
        );
        p.screen_event(ScreenEvent::Action(AccountAction::LogOut(
            Tool::Claude,
            work(),
        )));
        assert!(p.has_dialog());
        assert!(p.busy().is_none());
        assert_eq!(
            p.view.confirm_log_out(),
            Some(AccountAction::LogOut(Tool::Claude, work()))
        );
    }

    #[cfg(unix)]
    #[test]
    fn log_out_also_asks_when_agents_of_unknown_account_run() {
        let f = Fixture::new();
        let mut p = f.panel();
        p.act(AccountAction::Add(Tool::Claude, "Work".into()));
        wait_idle(&mut p);
        // Two Claude agents adopted after a restart: no known account.
        p.set_agent_counts(
            Default::default(),
            std::collections::HashMap::from([(Tool::Claude, 2)]),
        );
        p.screen_event(ScreenEvent::Action(AccountAction::LogOut(
            Tool::Claude,
            work(),
        )));
        assert!(p.has_dialog(), "the band opens: they may use this account");
        p.view.cancel();
        // Codex agents say nothing about a Claude account.
        p.set_agent_counts(
            Default::default(),
            std::collections::HashMap::from([(Tool::Codex, 2)]),
        );
        p.screen_event(ScreenEvent::Action(AccountAction::LogOut(
            Tool::Claude,
            work(),
        )));
        assert!(!p.has_dialog());
    }

    #[cfg(unix)]
    #[test]
    fn remove_after_sign_out_is_quiet() {
        let f = Fixture::new();
        std::fs::write(f.dir.path().join("bin/logout-ok"), b"").unwrap();
        let mut p = f.panel();
        p.act(AccountAction::Add(Tool::Claude, "Work".into()));
        wait_idle(&mut p);
        p.act(AccountAction::Remove(Tool::Claude, work()));
        wait_idle(&mut p);
        assert!(p.take_messages().is_empty());
        assert!(claude(&p).accounts.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn diverged_entry_offers_reshare_and_relinks() {
        let f = Fixture::new();
        let mut p = f.panel();
        p.act(AccountAction::Add(Tool::Claude, "Work".into()));
        wait_idle(&mut p);
        let link = f.account_dir("work").join("settings.json");
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        // The agent saved its own copy over the link.
        std::fs::remove_file(&link).unwrap();
        std::fs::write(&link, b"{\"own\":1}").unwrap();
        drop(p);
        let mut p = f.panel();
        assert_eq!(
            claude(&p).diverged.get(&work()),
            Some(&vec!["settings.json".to_owned()])
        );
        // Only names the sync reported are relinked.
        p.act(AccountAction::Relink(
            Tool::Claude,
            work(),
            ".claude.json".into(),
        ));
        wait_idle(&mut p);
        assert!(!link.symlink_metadata().unwrap().file_type().is_symlink());
        p.act(AccountAction::Relink(
            Tool::Claude,
            work(),
            "settings.json".into(),
        ));
        wait_idle(&mut p);
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(claude(&p).diverged.get(&work()), None);
    }

    fn plain_start(dir: &Path, startup: Startup) -> AccountsPanel {
        let home = Arc::new(AccountsHome::new(
            dir.join("root"),
            SharedDirs::from_home(&dir.join("home")),
        ));
        let mut p = AccountsPanel::start_with(Waker::noop(), home, Arc::new(|| None), startup);
        settle(&mut p);
        p
    }

    #[test]
    fn panicked_install_shows_banner_and_plain_shells() {
        let dir = crate::test_env::tempdir();
        let p = plain_start(
            dir.path(),
            Startup {
                install: |_| panic!("install blew up"),
                sync: AccountsHome::sync_all,
            },
        );
        let banner = p.banner().unwrap();
        assert!(banner.starts_with("accounts unavailable: "), "{banner}");
        assert!(!has_shims(&p, dir.path()));
        assert!(!p.available());
    }

    #[cfg(unix)]
    #[test]
    fn failed_sync_keeps_the_picker_and_says_why() {
        let dir = crate::test_env::tempdir();
        let mut p = plain_start(
            dir.path(),
            Startup {
                install: AccountsHome::install,
                sync: |_| Err(AccountError::Io("disk on fire".into())),
            },
        );
        wait_idle(&mut p);
        assert_eq!(p.banner(), None);
        assert!(p.available());
        assert!(has_shims(&p, dir.path()));
        let msgs = p.take_messages();
        assert!(msgs.iter().any(|m| m.contains("disk on fire")), "{msgs:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_panicked_task_does_not_stay_busy() {
        let f = Fixture::new();
        let mut p = f.panel();
        p.run("doomed…".into(), |_| panic!("task blew up"));
        assert_eq!(p.busy(), Some("doomed…"));
        wait_idle(&mut p);
        assert_eq!(p.busy(), None);
        assert!(!p.take_messages().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn select_does_not_wait_behind_status_checks() {
        let f = Fixture::new();
        let mut p = f.panel();
        p.act(AccountAction::Add(Tool::Claude, "Work".into()));
        wait_idle(&mut p);
        std::fs::write(f.dir.path().join("bin/slow"), b"").unwrap();
        p.act(AccountAction::Refresh);
        assert!(!p.idle(), "status check did not start");
        let t0 = Instant::now();
        p.act(AccountAction::Select(Tool::Claude, Selection::System));
        while f.home.selection(Tool::Claude) != Selection::System
            && t0.elapsed() < Duration::from_secs(5)
        {
            p.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            t0.elapsed() < Duration::from_millis(1500),
            "select waited {:?} behind a status check",
            t0.elapsed()
        );
        wait_idle(&mut p);
    }

    #[cfg(unix)]
    #[test]
    fn focus_gain_refresh_is_throttled() {
        let f = Fixture::new();
        let mut p = f.panel();
        p.act(AccountAction::Add(Tool::Claude, "Work".into()));
        wait_idle(&mut p);
        // Statuses were just checked: a focus gain right now does not check again.
        p.on_focus_gained();
        assert!(p.idle());
        // An explicit refresh always does.
        p.act(AccountAction::Refresh);
        assert!(!p.idle());
        wait_idle(&mut p);
    }

    #[test]
    fn a_tool_on_the_login_path_counts_as_installed_without_its_config_dir() {
        let dir = crate::test_env::tempdir();
        // Neither `~/.claude` nor `~/.codex` exists; only `codex` is on the login PATH.
        std::fs::create_dir_all(dir.path().join("home")).unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // Windows finds a tool by its `PATHEXT` suffix; Unix by its executable bit.
        let fake = bin.join(if cfg!(windows) { "codex.cmd" } else { "codex" });
        std::fs::write(&fake, "#!/bin/sh\n").unwrap();
        twenty2nd_os::perms::set_mode(&fake, 0o755).unwrap();
        // A file that is not executable does not count.
        std::fs::write(bin.join("claude"), "").unwrap();
        let home = Arc::new(AccountsHome::new(
            dir.path().join("root"),
            SharedDirs::from_home(&dir.path().join("home")),
        ));
        let path = bin.into_os_string();
        let mut p = AccountsPanel::start(Waker::noop(), home, Arc::new(move || Some(path.clone())));
        settle(&mut p);
        let deadline = Instant::now() + Duration::from_secs(5);
        while p.path_job.is_some() && Instant::now() < deadline {
            p.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        wait_idle(&mut p);
        let installed: Vec<Tool> = p
            .states()
            .into_iter()
            .filter(|s| s.installed)
            .map(|s| s.tool)
            .collect();
        assert_eq!(installed, vec![Tool::Codex]);
    }

    /// A panel with `tool` installed, one account `work` selected, and its status `st`.
    fn selected_with(tool: Tool, st: Option<AccountStatus>) -> AccountsPanel {
        let id = AccountId::parse("work").unwrap();
        let mut p = AccountsPanel::disabled();
        p.installed = vec![tool];
        p.loaded = vec![(
            tool,
            vec![Account {
                id: id.clone(),
                tool,
                label: "work".into(),
                created_unix: 0,
            }],
            Selection::Account(id.clone()),
        )];
        if let Some(st) = st {
            p.statuses.insert((tool, id), st);
        }
        p
    }

    #[test]
    fn needs_attention_when_a_selected_account_is_signed_out_or_setup_failed() {
        assert!(!AccountsPanel::disabled().needs_attention());
        assert!(!selected_with(Tool::Claude, None).needs_attention());
        assert!(!selected_with(Tool::Claude, Some(AccountStatus::Checking)).needs_attention());
        assert!(selected_with(Tool::Claude, Some(AccountStatus::SignedOut)).needs_attention());
        // A tool not set up here does not count.
        let mut p = selected_with(Tool::Codex, Some(AccountStatus::SignedOut));
        p.installed.clear();
        assert!(!p.needs_attention());
        // The system login is not an account 22nd checks.
        let mut p = selected_with(Tool::Claude, Some(AccountStatus::SignedOut));
        p.loaded[0].2 = Selection::System;
        assert!(!p.needs_attention());
        // A setup problem (banner) or a failed login (problem).
        let mut p = AccountsPanel::disabled();
        p.banner = Some("accounts unavailable: disk full".into());
        assert!(p.needs_attention());
        let mut p = AccountsPanel::disabled();
        p.login_failed("no terminal".into());
        assert!(p.needs_attention());
    }
}

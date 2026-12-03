//! Chooses the session backend and workspace the app runs on.

use std::ffi::{OsStr, OsString};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use twenty2nd_accounts::{AccountsHome, SharedDirs};
use twenty2nd_term::CommandSpec;

use twenty2nd_agent::detector::tracker_factory;
use twenty2nd_client::{Backend, InProcessBackend, Workspace};
use twenty2nd_git::git_workspace::GitWorkspace;
use twenty2nd_proto::paths::Paths;

use crate::daemon_link::DaemonLink;
use crate::workspace_view::{identity_scope, EpochFn, ScopeFn};

/// Shown (in `YELLOW`) while terminals run in the app process (the owner chose to run
/// without the daemon, or `--in-process`).
pub const IN_PROCESS_BANNER: &str =
    "running without the daemon: terminals close when the app quits";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Args {
    /// Keep terminals in the app process instead of the daemon (debugging escape hatch).
    pub in_process: bool,
}

/// Parse the command line (without the program name).
pub fn parse_args(args: impl Iterator<Item = String>) -> Args {
    let mut out = Args::default();
    for arg in args {
        if arg == "--in-process" {
            out.in_process = true;
        }
    }
    out
}

/// `22nd-daemon` next to the running app binary: `Contents/MacOS/22nd-daemon` inside
/// `22nd.app`, `target/{debug,release}/22nd-daemon` in a dev build
/// ([`bundle_paths::daemon_exe`]).
pub fn daemon_exe() -> std::io::Result<PathBuf> {
    crate::bundle_paths::daemon_exe(&std::env::current_exe()?)
}

/// What the app runs on.
pub struct Wiring {
    pub backend: Arc<dyn Backend>,
    pub ws: Arc<dyn Workspace>,
    pub epoch: EpochFn,
    /// The backend scoped to one epoch, for every command that names a session id.
    pub scope: ScopeFn,
    /// One-line warning for the status line.
    pub banner: Option<String>,
    /// Terminals live in the app process: quitting closes them, so quitting asks first.
    pub in_process: bool,
}

/// Terminals in the app process. Only ever on the owner's explicit choice (`--in-process`,
/// or "Run without daemon" after the daemon could not be reached), never as a silent
/// fallback.
pub fn in_process(ws: Arc<dyn Workspace>) -> Wiring {
    let backend: Arc<dyn Backend> = Arc::new(InProcessBackend::with_probe(tracker_factory()));
    Wiring {
        scope: identity_scope(Arc::clone(&backend)),
        backend,
        ws,
        // One process, one lineage: ids never change meaning.
        epoch: Arc::new(|| Some(0)),
        banner: Some(IN_PROCESS_BANNER.to_owned()),
        in_process: true,
    }
}

/// Why the app has no daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    /// No daemon answers and none could be started. Running without one is offered.
    Unreachable,
    /// A daemon is running but refused this app (another build or protocol that could not be
    /// upgraded in place). Never fall back next to it: retry (or upgrade) only.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonFailure {
    pub kind: FailureKind,
    /// Full error chain, for the error band and stderr.
    pub message: String,
}

/// How startup went: wired up, or the daemon could not be used.
pub enum Startup {
    Ready(Wiring),
    Failed {
        ws: Arc<dyn Workspace>,
        failure: DaemonFailure,
    },
}

impl Startup {
    /// Whether winit's default macOS menu may stay. Its "Quit" item (and its Cmd+Q key
    /// equivalent, which the menu takes before the window sees the key) calls
    /// `-[NSApp terminate:]`, which exits without `close_requested`, so it would bypass the
    /// quit confirmation of in-process terminals. Kept only when the daemon is wired: then
    /// quitting loses nothing. Without it, Cmd+Q reaches the app as a key and goes through
    /// `ViewportCommand::Close`, which the confirmation can cancel.
    pub fn keeps_default_menu(&self) -> bool {
        matches!(self, Startup::Ready(w) if !w.in_process)
    }
}

/// Default: the daemon (launched on demand) and the git workspace. `--in-process` keeps
/// terminals in the app. If the daemon cannot be used, `Failed`: the app shows the error and
/// lets the owner retry or (only when no daemon runs) choose to run without one. Blocks for
/// at most the daemon client's bounded connect/launch timeouts.
pub fn make(args: &Args, paths: &Paths) -> Startup {
    make_with(args, paths, daemon_exe())
}

fn make_with(args: &Args, paths: &Paths, exe: std::io::Result<PathBuf>) -> Startup {
    let ws: Arc<dyn Workspace> = Arc::new(GitWorkspace::open(paths.repos()));
    if args.in_process {
        return Startup::Ready(in_process(ws));
    }
    match connect_with(paths, exe, Arc::clone(&ws)) {
        Ok(w) => Startup::Ready(w),
        Err(failure) => Startup::Failed { ws, failure },
    }
}

/// Reach the daemon (launching or upgrading it as needed). Blocking; the retry button runs
/// it off the UI thread.
pub fn connect(paths: &Paths, ws: Arc<dyn Workspace>) -> Result<Wiring, DaemonFailure> {
    connect_with(paths, daemon_exe(), ws)
}

fn connect_with(
    paths: &Paths,
    exe: std::io::Result<PathBuf>,
    ws: Arc<dyn Workspace>,
) -> Result<Wiring, DaemonFailure> {
    let link = exe
        .map_err(anyhow::Error::from)
        .and_then(|exe| DaemonLink::connect(paths, &exe));
    match link {
        Ok(link) => {
            let epoch_link = link.clone();
            let scope_link = link.clone();
            let banner = crate::daemon_link::upgrade_banner(link.upgrade_warning().as_deref());
            Ok(Wiring {
                backend: Arc::new(link),
                ws,
                epoch: Arc::new(move || epoch_link.epoch()),
                scope: Arc::new(move |e| scope_link.scoped(e)),
                banner,
                in_process: false,
            })
        }
        Err(e) => {
            let failure = classify(paths, &e);
            eprintln!(
                "22nd: daemon unavailable ({:?}): {}",
                failure.kind, failure.message
            );
            Err(failure)
        }
    }
}

/// A daemon is alive when its socket still accepts (it answered and refused us, or it hangs):
/// then running terminals next to it is never offered. A failed launch with no socket
/// listening is unreachable, whatever the launch error was.
fn classify(paths: &Paths, e: &anyhow::Error) -> DaemonFailure {
    let alive = UnixStream::connect(paths.socket()).is_ok();
    DaemonFailure {
        kind: if alive {
            FailureKind::Refused
        } else {
            FailureKind::Unreachable
        },
        message: format!("{e:#}"),
    }
}

/// The accounts facade for this data root, sharing `~/.claude` / `~/.codex` of `$HOME`.
/// Only builds it: `install` and `sync_all` run on the accounts job thread
/// (`accounts_panel`). `None` when `$HOME` is not set.
pub fn accounts(paths: &Paths) -> Option<Arc<AccountsHome>> {
    accounts_with_home(paths, std::env::var_os("HOME").map(PathBuf::from))
}

fn accounts_with_home(paths: &Paths, home: Option<PathBuf>) -> Option<Arc<AccountsHome>> {
    let home = home.filter(|h| !h.as_os_str().is_empty())?;
    Some(Arc::new(AccountsHome::new(
        paths.root.clone(),
        SharedDirs::from_home(&home),
    )))
}

/// The one way the app builds a shell: the login shell in `cwd`, with the account shims first
/// on `PATH` (and the zsh `ZDOTDIR` wrapper) when `accounts` is installed. `user_path` is the
/// owner's login-shell `PATH` once known; until then the app's own `PATH` is used. Pure: no
/// I/O beyond reading the app's environment.
pub fn shell_spec(
    cwd: &Path,
    accounts: Option<&AccountsHome>,
    user_path: Option<&OsStr>,
) -> CommandSpec {
    let inherited = user_path
        .map(OsStr::to_os_string)
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let zdotdir = std::env::var_os("ZDOTDIR").filter(|z| !z.is_empty());
    with_shell_env(
        CommandSpec::login_shell(),
        cwd,
        accounts,
        &inherited,
        zdotdir.as_deref(),
    )
}

/// What spawned shells need from accounts, cheap to clone into a spawn job. Shells get the
/// shim env only once `install` has succeeded (before that, `ZDOTDIR` could name a missing
/// wrapper and zsh would skip the owner's rc files).
#[derive(Clone, Default)]
pub struct ShellEnvSource(Option<Arc<SourceInner>>);

struct SourceInner {
    home: Arc<AccountsHome>,
    installed: AtomicBool,
    /// The owner's login-shell `PATH`, once read (a failed read is not kept: tried again).
    user_path: OnceLock<Option<OsString>>,
}

impl ShellEnvSource {
    pub fn new(home: Arc<AccountsHome>) -> ShellEnvSource {
        ShellEnvSource(Some(Arc::new(SourceInner {
            home,
            installed: AtomicBool::new(false),
            user_path: OnceLock::new(),
        })))
    }

    pub fn home(&self) -> Option<&Arc<AccountsHome>> {
        self.0.as_ref().map(|i| &i.home)
    }

    /// The facade, once its shims and wrapper are installed.
    pub fn installed_home(&self) -> Option<&AccountsHome> {
        self.0
            .as_ref()
            .filter(|i| i.installed.load(Ordering::Acquire))
            .map(|i| &*i.home)
    }

    pub fn mark_installed(&self) {
        if let Some(i) = &self.0 {
            i.installed.store(true, Ordering::Release);
        }
    }

    /// The owner's login `PATH` if it has been read and was found.
    pub fn user_path(&self) -> Option<&OsStr> {
        self.0.as_ref()?.user_path.get()?.as_deref()
    }

    /// Reads the login `PATH` with `probe` until a read succeeds (blocking: call off the UI
    /// thread). A failed read is not cached, so a later call probes again.
    pub fn probe_user_path(&self, probe: impl FnOnce() -> Option<OsString>) -> Option<&OsStr> {
        let cell = &self.0.as_ref()?.user_path;
        if let Some(found) = cell.get() {
            return found.as_deref();
        }
        let found = probe()?;
        cell.get_or_init(|| Some(found)).as_deref()
    }

    /// A login shell in `cwd` for any spawn site (see [`shell_spec`]).
    pub fn spec(&self, cwd: &Path) -> CommandSpec {
        shell_spec(cwd, self.installed_home(), self.user_path())
    }
}

fn with_shell_env(
    mut spec: CommandSpec,
    cwd: &Path,
    accounts: Option<&AccountsHome>,
    inherited_path: &OsStr,
    user_zdotdir: Option<&OsStr>,
) -> CommandSpec {
    spec.cwd = Some(cwd.to_owned());
    if let Some(home) = accounts {
        let env = home.shell_env(&spec.program, inherited_path, user_zdotdir);
        spec.env.extend(env.set);
        spec.env_remove.extend(env.remove);
    }
    spec
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Args {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parse_args_defaults_to_daemon() {
        assert_eq!(parse(&[]), Args { in_process: false });
        assert_eq!(parse(&["--in-process"]), Args { in_process: true });
        assert_eq!(
            parse(&["--other", "--in-process"]),
            Args { in_process: true }
        );
        assert_eq!(parse(&["in-process"]), Args { in_process: false });
    }

    #[test]
    fn daemon_sits_next_to_the_app() {
        let exe = std::fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
        assert_eq!(
            daemon_exe().unwrap(),
            exe.parent().unwrap().join("22nd-daemon")
        );
    }

    fn home_in(dir: &Path) -> AccountsHome {
        AccountsHome::new(dir.join("root"), SharedDirs::from_home(&dir.join("home")))
    }

    fn zsh() -> CommandSpec {
        CommandSpec {
            program: "/bin/zsh".into(),
            ..CommandSpec::login_shell()
        }
    }

    fn env_of<'a>(spec: &'a CommandSpec, key: &str) -> Option<&'a str> {
        spec.env
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn shell_spec_adds_shim_env() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let home = home_in(dir.path());
        let root = dir.path().join("root");
        let cwd = dir.path().join("wt");
        let spec = with_shell_env(zsh(), &cwd, Some(&home), OsStr::new("/usr/bin:/bin"), None);
        assert_eq!(spec.cwd.as_deref(), Some(cwd.as_path()));
        assert_eq!(spec.args, vec!["-l".to_owned()]);
        let zdotdir = root.join("shell").join("zsh");
        assert_eq!(env_of(&spec, "ZDOTDIR"), Some(zdotdir.to_str().unwrap()));
        let path = env_of(&spec, "PATH").unwrap();
        assert_eq!(
            path,
            format!("{}:/usr/bin:/bin", root.join("bin").display())
        );
        for var in ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "CLAUDECODE"] {
            assert!(spec.env_remove.iter().any(|v| v == var), "{var} kept");
        }
    }

    #[test]
    fn shell_spec_without_accounts_is_plain_login_shell() {
        let cwd = Path::new("/tmp/somewhere");
        let mut plain = CommandSpec::login_shell();
        plain.cwd = Some(cwd.to_owned());
        assert_eq!(shell_spec(cwd, None, None), plain);
    }

    #[test]
    fn shell_spec_prefers_the_login_path() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let home = home_in(dir.path());
        let spec = shell_spec(
            dir.path(),
            Some(&home),
            Some(OsStr::new("/opt/x/bin:/usr/bin")),
        );
        let bin = dir.path().join("root").join("bin");
        assert_eq!(
            env_of(&spec, "PATH").unwrap(),
            format!("{}:/opt/x/bin:/usr/bin", bin.display())
        );
    }

    #[test]
    fn accounts_live_under_the_data_root() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let paths = Paths {
            root: dir.path().to_owned(),
        };
        let home = accounts_with_home(&paths, Some(dir.path().join("home"))).unwrap();
        assert_eq!(home.layout().root, dir.path());
        assert!(accounts_with_home(&paths, None).is_none());
    }

    #[test]
    fn shells_get_shim_env_only_after_install() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let source = ShellEnvSource::new(Arc::new(home_in(dir.path())));
        let has_shims = |s: &CommandSpec| s.env.iter().any(|(k, _)| k == "TWENTY2ND_SHIM_DIR");
        assert!(!has_shims(&source.spec(dir.path())));
        source.mark_installed();
        assert!(has_shims(&source.spec(dir.path())));
        assert!(!has_shims(&ShellEnvSource::default().spec(dir.path())));
        assert_eq!(source.user_path(), None);
        // A failed probe is not kept (final review S13): the next call probes again.
        assert_eq!(source.probe_user_path(|| None), None);
        let probed = source.probe_user_path(|| Some("/p/bin".into()));
        assert_eq!(probed, Some(OsStr::new("/p/bin")));
        // Read once per run: a later probe is not called.
        assert_eq!(
            source.probe_user_path(|| panic!("probed twice")),
            Some(OsStr::new("/p/bin"))
        );
    }

    fn temp_paths() -> (tempfile::TempDir, Paths) {
        crate::test_env::isolate_git();
        let dir = tempfile::Builder::new()
            .prefix("22w-")
            .tempdir_in("/tmp")
            .unwrap();
        let paths = Paths {
            root: dir.path().to_owned(),
        };
        (dir, paths)
    }

    /// Final review I2 + owner decision: no silent fallback. An unreachable daemon is an
    /// error the app shows; running without the daemon is offered, not chosen.
    #[test]
    fn unreachable_daemon_is_reported_not_fallen_back() {
        let (dir, paths) = temp_paths();
        // No daemon runs and the binary to launch does not exist.
        let exe = Ok(dir.path().join("no-such-daemon"));
        let startup = make_with(&Args::default(), &paths, exe);
        // The gate may still lead to in-process terminals.
        assert!(!startup.keeps_default_menu());
        match startup {
            Startup::Failed { failure, .. } => {
                assert_eq!(failure.kind, FailureKind::Unreachable);
                assert!(!failure.message.is_empty());
            }
            Startup::Ready(_) => panic!("fell back without asking"),
        }
    }

    /// A daemon that is alive but refuses this app is never run next to.
    #[test]
    fn refusing_daemon_is_never_fallen_back() {
        use twenty2nd_proto::frame::write_frame;
        use twenty2nd_proto::DaemonMsg;
        let (dir, paths) = temp_paths();
        let listener = std::os::unix::net::UnixListener::bind(paths.socket()).unwrap();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let _ = write_frame(
                    &mut s,
                    &DaemonMsg::Error {
                        req: None,
                        message: "protocol mismatch: daemon 99, client 4".into(),
                    },
                );
            }
        });
        let exe = Ok(dir.path().join("no-such-daemon"));
        match make_with(&Args::default(), &paths, exe) {
            Startup::Failed { failure, .. } => assert_eq!(failure.kind, FailureKind::Refused),
            Startup::Ready(_) => panic!("fell back next to a live daemon"),
        }
    }

    #[test]
    fn in_process_is_explicit_and_marked() {
        let (_dir, paths) = temp_paths();
        let args = Args { in_process: true };
        let startup = make_with(&args, &paths, Err(std::io::ErrorKind::NotFound.into()));
        assert!(
            !startup.keeps_default_menu(),
            "menu Quit would skip the confirmation"
        );
        match startup {
            Startup::Ready(w) => {
                assert!(w.in_process);
                assert_eq!(w.banner.as_deref(), Some(IN_PROCESS_BANNER));
                assert_eq!((w.epoch)(), Some(0));
            }
            Startup::Failed { .. } => panic!("--in-process needs no daemon"),
        }
    }
}

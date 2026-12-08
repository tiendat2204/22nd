//! Daemon lifecycle: lock, socket, accept loop, ticker and idle exit.

use std::fmt;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context};
use twenty2nd_agent::ProbeFactory;
use twenty2nd_proto::paths::{Paths, MAX_SOCKET_PATH};

use crate::conn;
use crate::handoff::{self, Adopted, TakeoverCtx, TakeoverOutcome};
use crate::lockfile;
use crate::registry::Registry;

/// How often exits, titles and agent status are polled, and idleness is checked.
pub const TICK: Duration = Duration::from_millis(250);
/// How often the sessions' listening ports are looked up (the ports chip), only while a
/// client is connected.
pub const PORTS_POLL: Duration = Duration::from_secs(2);
/// After removing the socket for an idle exit, wait this long for connections that were
/// already being accepted before deciding to exit.
const IDLE_RECHECK: Duration = Duration::from_millis(300);

pub struct ServerConfig {
    pub paths: Paths,
    /// Exit after this long with no sessions and no clients.
    pub idle_exit: Duration,
    /// Build id reported in `Welcome`.
    pub build: String,
    pub probe_factory: ProbeFactory,
}

/// One line to stderr (`daemon.log`). Callers pass only ids, basenames and exit codes: never
/// input bytes, env values or argv.
///
/// Never panics: a log that cannot be written (full disk, closed pipe) is dropped. `eprintln!`
/// panics on a failed write, and a panic on a connection thread mid-takeover could leave the
/// daemon alive with every session frozen.
pub fn log(args: fmt::Arguments<'_>) {
    use std::io::Write;
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = writeln!(
        io::stderr().lock(),
        "{secs} 22nd-daemon[{}]: {args}",
        std::process::id()
    );
}

/// Run `f`; a panic in it is logged (with `what`) instead of unwinding further. For the
/// daemon's long-lived loops: a panic that ended the daemon would close every PTY master and
/// hang up every agent, so a bug in probe or registry code costs one tick, not the sessions.
pub fn survive<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => Some(v),
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "non-string panic".to_owned());
            log(format_args!("{what} panicked, continuing: {msg}"));
            None
        }
    }
}

fn lock_mutex<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Counts live client connections; decrements on drop (also on panic).
struct ClientGuard(Arc<AtomicUsize>);

impl ClientGuard {
    fn new(count: &Arc<AtomicUsize>) -> ClientGuard {
        count.fetch_add(1, Ordering::SeqCst);
        ClientGuard(Arc::clone(count))
    }
}

impl Drop for ClientGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn same_user(stream: &UnixStream) -> bool {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    // SAFETY: plain syscall writing into two locals.
    let rc = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    // SAFETY: plain syscall.
    rc == 0 && uid == unsafe { libc::geteuid() }
}

/// The daemon lock: taken here, or inherited from the daemon we took over.
enum Lock {
    Own(lockfile::DaemonLock),
    Inherited(OwnedFd),
}

impl AsFd for Lock {
    fn as_fd(&self) -> BorrowedFd<'_> {
        match self {
            Lock::Own(l) => l.as_fd(),
            Lock::Inherited(fd) => fd.as_fd(),
        }
    }
}

/// State every connection thread shares.
struct Daemon {
    registry: Arc<Registry>,
    build: String,
    epoch: u64,
    lock: Lock,
    /// A copy of the listener currently accepting, for a takeover to hand on.
    listener: Mutex<Option<OwnedFd>>,
}

/// Serve until idle. Returns `Ok(())` at once when another daemon holds the lock.
pub fn run(config: ServerConfig) -> anyhow::Result<()> {
    config
        .paths
        .ensure()
        .with_context(|| format!("create {}", config.paths.root.display()))?;
    let Some(lock) = lockfile::try_lock(&config.paths.lock())
        .with_context(|| format!("lock {}", config.paths.lock().display()))?
    else {
        return Ok(());
    };
    check_socket_path(&config.paths)?;
    let registry = Registry::new(1, Arc::clone(&config.probe_factory));
    serve(config, registry, new_epoch(), Lock::Own(lock), None)
}

/// Serve the sessions taken over from the previous daemon, under its epoch, lock and
/// listening socket. Each session's foreground job gets a SIGWINCH so full-screen programs
/// repaint.
pub fn run_adopted(config: ServerConfig, adopted: Adopted) -> anyhow::Result<()> {
    let Adopted {
        sessions,
        next_id,
        epoch,
        lock,
        listener,
    } = adopted;
    let registry = Registry::new(next_id, Arc::clone(&config.probe_factory));
    let mut ids = Vec::new();
    for (info, session) in sessions {
        ids.push(info.id);
        // The handoff has committed: start reading the PTY.
        session.resume();
        registry.insert_adopted(info, session);
    }
    registry.set_next_id(next_id);
    log(format_args!("took over {} sessions", ids.len()));
    for id in ids {
        // A SIGWINCH, not a shrink-and-grow: resizing the restored grid would lose rows a
        // program that does not redraw (or an alternate screen without scrollback) cannot
        // get back.
        let _ = registry.nudge_repaint(id);
    }
    serve(
        config,
        registry,
        epoch,
        Lock::Inherited(lock),
        Some(listener),
    )
}

fn check_socket_path(paths: &Paths) -> anyhow::Result<()> {
    let socket = paths.socket();
    let len = socket.as_os_str().len();
    if len > MAX_SOCKET_PATH {
        bail!(
            "socket path too long ({len} bytes, max {MAX_SOCKET_PATH}): {}",
            socket.display()
        );
    }
    Ok(())
}

fn serve(
    config: ServerConfig,
    registry: Arc<Registry>,
    epoch: u64,
    lock: Lock,
    listener: Option<UnixListener>,
) -> anyhow::Result<()> {
    let ServerConfig {
        paths,
        idle_exit,
        build,
        probe_factory: _,
    } = config;
    let socket = paths.socket();
    registry.set_hook_socket(socket.clone());
    let daemon = Arc::new(Daemon {
        registry: Arc::clone(&registry),
        build,
        epoch,
        lock,
        listener: Mutex::new(None),
    });
    let clients = Arc::new(AtomicUsize::new(0));
    let start = |listener: Option<UnixListener>| -> anyhow::Result<()> {
        let listener = match listener {
            Some(l) => l,
            None => bind(&socket)?,
        };
        *lock_mutex(&daemon.listener) = listener.try_clone().ok().map(OwnedFd::from);
        std::thread::Builder::new()
            .name("22nd-accept".into())
            .spawn({
                let clients = Arc::clone(&clients);
                let daemon = Arc::clone(&daemon);
                move || accept_loop(listener, daemon, clients)
            })
            .context("spawn accept thread")?;
        log(format_args!("listening"));
        Ok(())
    };
    start(listener)?;

    // This thread is the ticker: exit, title and agent-status polling, listening ports, and
    // idle exit.
    let mut idle_since: Option<Instant> = None;
    let mut ports_due = Instant::now();
    loop {
        std::thread::sleep(TICK);
        survive("tick", || registry.tick());
        // Nobody to show them to without a client: no lookups (the idle CPU budget).
        if clients.load(Ordering::SeqCst) > 0 && Instant::now() >= ports_due {
            ports_due = Instant::now() + PORTS_POLL;
            survive("ports", || registry.poll_ports());
        }
        let idle = clients.load(Ordering::SeqCst) == 0 && registry.is_empty();
        if !idle {
            idle_since = None;
            continue;
        }
        let since = *idle_since.get_or_insert_with(Instant::now);
        if since.elapsed() < idle_exit {
            continue;
        }
        // Stop taking new connections first, then look again: a client may have connected
        // (or be waiting in the backlog) since the check above.
        let _ = std::fs::remove_file(&socket);
        std::thread::sleep(IDLE_RECHECK);
        if clients.load(Ordering::SeqCst) == 0 && registry.is_empty() {
            break;
        }
        log(format_args!("idle exit cancelled: a client connected"));
        idle_since = None;
        start(None)?;
    }

    log(format_args!("idle, exiting"));
    Ok(())
}

/// Answer a takeover request on a connection thread. Exits the process once the new daemon
/// owns every session.
fn takeover(daemon: &Daemon, stream: UnixStream, version: u32) {
    let listener = lock_mutex(&daemon.listener)
        .as_ref()
        .and_then(|fd| fd.try_clone().ok());
    let Some(listener) = listener else {
        log(format_args!("takeover refused: no listener to hand over"));
        return;
    };
    let ctx = TakeoverCtx {
        registry: &daemon.registry,
        epoch: daemon.epoch,
        lock: daemon.lock.as_fd(),
        listener: listener.as_fd(),
    };
    match handoff::serve_takeover(stream, version, &ctx) {
        Ok(TakeoverOutcome::Aborted(reason)) => {
            log(format_args!("takeover aborted, still serving: {reason}"));
        }
        Err(e) => log(format_args!("takeover failed, still serving: {e:#}")),
    }
}

/// A random, non-zero id for this daemon's sessions (see `DaemonMsg::Epoch`).
fn new_epoch() -> u64 {
    // SAFETY: arc4random takes no arguments and cannot fail.
    let (hi, lo) = unsafe { (libc::arc4random(), libc::arc4random()) };
    ((u64::from(hi) << 32) | u64::from(lo)).max(1)
}

/// Bind the socket (replacing any stale file: the caller holds the lock) with mode 0600.
fn bind(socket: &Path) -> anyhow::Result<UnixListener> {
    match std::fs::remove_file(socket) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("remove {}", socket.display())),
    }
    let listener =
        UnixListener::bind(socket).with_context(|| format!("bind {}", socket.display()))?;
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))
        .with_context(|| format!("chmod {}", socket.display()))?;
    Ok(listener)
}

fn accept_loop(listener: UnixListener, daemon: Arc<Daemon>, clients: Arc<AtomicUsize>) {
    for stream in listener.incoming() {
        survive("accept", || accept_one(stream, &daemon, &clients));
    }
}

fn accept_one(stream: io::Result<UnixStream>, daemon: &Arc<Daemon>, clients: &Arc<AtomicUsize>) {
    let stream = match stream {
        Ok(s) => s,
        Err(e) => {
            log(format_args!("accept: {e}"));
            std::thread::sleep(Duration::from_millis(100));
            return;
        }
    };
    if !same_user(&stream) {
        log(format_args!("rejected a peer with another uid"));
        return;
    }
    // Taken here, in accept order (connection threads may run in any order).
    let stamp = crate::hook::accept_stamp();
    let guard = ClientGuard::new(clients);
    let daemon = Arc::clone(daemon);
    let spawned = std::thread::Builder::new()
        .name("22nd-conn".into())
        .spawn(move || {
            let _guard = guard;
            conn::serve_stamped(
                stream,
                Arc::clone(&daemon.registry),
                &daemon.build,
                daemon.epoch,
                stamp,
                &|s, version| takeover(&daemon, s, version),
            );
        });
    if let Err(e) = spawned {
        log(format_args!("spawn connection thread: {e}"));
    }
}

//! Daemon lifecycle: lock, socket, accept loop, ticker and idle exit.

use std::fmt;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context};
use twenty2nd_agent::ProbeFactory;
use twenty2nd_proto::paths::{Paths, MAX_SOCKET_PATH};

use crate::conn;
use crate::lockfile;
use crate::registry::Registry;

/// How often exits, titles and agent status are polled, and idleness is checked.
pub const TICK: Duration = Duration::from_millis(250);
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
pub fn log(args: fmt::Arguments<'_>) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    eprintln!("{secs} 22nd-daemon[{}]: {args}", std::process::id());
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

/// Serve until idle. Returns `Ok(())` at once when another daemon holds the lock.
pub fn run(config: ServerConfig) -> anyhow::Result<()> {
    let ServerConfig {
        paths,
        idle_exit,
        build,
        probe_factory,
    } = config;

    paths
        .ensure()
        .with_context(|| format!("create {}", paths.root.display()))?;
    let Some(lock) = lockfile::try_lock(&paths.lock())
        .with_context(|| format!("lock {}", paths.lock().display()))?
    else {
        return Ok(());
    };

    let socket = paths.socket();
    let len = socket.as_os_str().len();
    if len > MAX_SOCKET_PATH {
        bail!(
            "socket path too long ({len} bytes, max {MAX_SOCKET_PATH}): {}",
            socket.display()
        );
    }
    let registry = Registry::new(1, probe_factory);
    let epoch = new_epoch();
    let clients = Arc::new(AtomicUsize::new(0));
    let serve = || -> anyhow::Result<()> {
        let listener = bind(&socket)?;
        std::thread::Builder::new()
            .name("22nd-accept".into())
            .spawn({
                let clients = Arc::clone(&clients);
                let registry = Arc::clone(&registry);
                let build = build.clone();
                move || accept_loop(listener, registry, clients, build, epoch)
            })
            .context("spawn accept thread")?;
        log(format_args!("listening"));
        Ok(())
    };
    serve()?;

    // This thread is the ticker: exit, title and agent-status polling, and idle exit.
    let mut idle_since: Option<Instant> = None;
    loop {
        std::thread::sleep(TICK);
        registry.tick();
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
        serve()?;
    }

    log(format_args!("idle, exiting"));
    drop(lock);
    Ok(())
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

fn accept_loop(
    listener: UnixListener,
    registry: Arc<Registry>,
    clients: Arc<AtomicUsize>,
    build: String,
    epoch: u64,
) {
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(s) => s,
            Err(e) => {
                log(format_args!("accept: {e}"));
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        if !same_user(&stream) {
            log(format_args!("rejected a peer with another uid"));
            continue;
        }
        let guard = ClientGuard::new(&clients);
        let build = build.clone();
        let registry = Arc::clone(&registry);
        let spawned = std::thread::Builder::new()
            .name("22nd-conn".into())
            .spawn(move || {
                let _guard = guard;
                conn::serve(stream, registry, &build, epoch);
            });
        if let Err(e) = spawned {
            log(format_args!("spawn connection thread: {e}"));
        }
    }
}

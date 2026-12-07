//! Daemon-to-daemon upgrade takeover: a new `22nd-daemon --takeover` adopts every live PTY of
//! the running daemon. Children are never signalled.
//!
//! ```text
//! new → old  ClientMsg::Takeover { HANDOFF_VERSION, build }
//! old        unsupported version / busy → Refused, keep serving
//!            else drain (spawns refused), freeze every session
//! old → new  Begin { version, old_pid, next_id, count, epoch } + fds [lock, listener]
//!            Session { info, pid, state } × count                + fd  [pty master]
//!            End
//! new        adopt each session (its threads start reading the PTY)
//! new → old  Adopted { ids }
//! old        exits at once: the kernel closes its copies of every fd
//! new        sees EOF (the go-ahead), serves on the inherited listener
//! ```
//!
//! The old daemon keeps every `Frozen` (and so its copy of each PTY master) until `Adopted`.
//! Any failure before that (EOF, timeout, wrong ids) makes it answer `Refused`, wait until
//! the new daemon has hung up (a new daemon that already adopted gives its copies back first:
//! it freezes and closes them, which signals nobody), then re-adopt its own sessions and keep
//! serving. It never closes the connection first while it is alive: on success it keeps the
//! connection open until it exits.
//!
//! Deadlines: every frame must be read or written within one step (10 s), and the new daemon
//! gets one step plus 1 s per session and per MiB of screen state to answer `Adopted`. The
//! wait for the new daemon to hang up after `Refused` has no deadline (its own step timeouts
//! bound it); one that has not hung up after 30 s is stopped or deadlocked and is killed.
//!
//! So on the new side, once `Begin` has arrived, the connection closing without a `Refused`
//! means the old process is gone, and its copies of the fds with it: whatever was adopted by
//! then is kept (releasing it would close the last copy and hang the children up).
//!
//! The lock file and the listening socket travel too: the `flock` belongs to the open file
//! description, and the socket path keeps accepting (into the backlog) while the daemons
//! switch over. Clients therefore never see the socket missing, never launch a daemon of
//! their own in the gap, and reconnect into the same epoch, keeping their mirrors.
//!
//! Versions ([`ACCEPTED_HANDOFF`]): both sides speak 3 and 4, whose frames are the same; only
//! the state bytes differ. Under 4 a session's state is the engine-tagged envelope (state
//! version 2); under 3 it is a version 1 (alacritty) payload, so a Ghostty session crosses as
//! a blank screen (its PTY and child kept). The old side answers in the version it was asked
//! in (`Begin` echoes it). The new side asks for 4; a daemon of the previous release refuses
//! that with `handoff version 4 is not supported (this daemon speaks 3)`, and on a refusal
//! starting with [`REFUSED_VERSION`] the new side connects once more and asks for 3.

use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context};
use twenty2nd_proto::frame::{decode_payload, encode_frame, MAX_FRAME};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{ClientMsg, DaemonMsg, HandoffMsg, SessionId, SessionInfo, HANDOFF_VERSION};
use twenty2nd_term::state::{blank_state, engine_of, legacy_v1};
use twenty2nd_term::{EngineKind, Frozen, Session};

use crate::fdpass::{recv_with_fds, send_with_fds};
use crate::registry::Registry;
use crate::server::log;

/// How long either side waits for the other's next frame, or to write one.
const STEP_TIMEOUT: Duration = Duration::from_secs(10);
/// Shortens [`STEP_TIMEOUT`] (milliseconds; never lengthens it); for tests.
pub const STEP_ENV: &str = "TWENTY2ND_HANDOFF_STEP_MS";
/// On top of one step, the old daemon gives the new one this long per session, and per MiB of
/// screen state, to adopt everything and answer `Adopted`.
const ADOPT_PER_SESSION: Duration = Duration::from_secs(1);
const ADOPT_PER_MIB: Duration = Duration::from_secs(1);
/// After refusing, the old daemon waits this long for the new one to hang up before it kills
/// it (it may be stopped or deadlocked while holding copies of every PTY master).
const PEER_GRACE: Duration = Duration::from_secs(30);
/// Shortens [`PEER_GRACE`] (milliseconds; never lengthens it); for tests.
pub const PEER_GRACE_ENV: &str = "TWENTY2ND_HANDOFF_PEER_GRACE_MS";

/// A duration from an override in milliseconds (`value`, e.g. an environment variable) or
/// `default` when it is unset or unparsable. Overrides exist for tests and may only shorten:
/// a larger value is clamped to `default`, so the environment cannot make a takeover hang
/// longer than designed.
fn overridden(value: Option<&str>, default: Duration) -> Duration {
    value
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_millis)
        .map_or(default, |d| d.min(default))
}

fn env_override(name: &str, default: Duration) -> Duration {
    overridden(std::env::var(name).ok().as_deref(), default)
}

fn step_timeout() -> Duration {
    env_override(STEP_ENV, STEP_TIMEOUT)
}

fn peer_grace() -> Duration {
    env_override(PEER_GRACE_ENV, PEER_GRACE)
}

fn step_deadline() -> Option<Instant> {
    Some(Instant::now() + step_timeout())
}

/// The handoff versions this daemon serves and takes, oldest first; the last is
/// `HANDOFF_VERSION`.
pub const ACCEPTED_HANDOFF: [u32; 2] = [3, 4];
const _: () = assert!(ACCEPTED_HANDOFF[ACCEPTED_HANDOFF.len() - 1] == HANDOFF_VERSION);

/// The first handoff version whose states are engine-tagged envelopes; older ones carry
/// version 1 (alacritty) payloads.
const ENVELOPE_HANDOFF: u32 = 4;

/// Debug builds only: `3` makes this daemon speak handoff 3 alone, on both sides (it refuses
/// 4 with the version 3 text, sends version 1 states and restores nothing else), so tests can
/// stand in for the previous release. Any version of [`ACCEPTED_HANDOFF`] works the same way;
/// other values are ignored. Release builds always speak every accepted version.
pub const ADVERTISE_ENV: &str = "TWENTY2ND_ADVERTISE_HANDOFF";

/// How every daemon since version 3 starts its refusal of a handoff version it does not
/// speak; the new side asks again in an older version only after this.
const REFUSED_VERSION: &str = "handoff version ";

/// The versions spoken when [`ADVERTISE_ENV`] is `advertise`: the accepted ones up to it.
fn spoken_from(advertise: Option<&str>) -> &'static [u32] {
    advertise
        .and_then(|v| v.trim().parse::<u32>().ok())
        .and_then(|v| ACCEPTED_HANDOFF.iter().position(|&a| a == v))
        .map_or(&ACCEPTED_HANDOFF[..], |i| &ACCEPTED_HANDOFF[..=i])
}

/// The handoff versions this daemon speaks, oldest first (never empty).
fn spoken() -> &'static [u32] {
    if cfg!(debug_assertions) {
        spoken_from(std::env::var(ADVERTISE_ENV).ok().as_deref())
    } else {
        &ACCEPTED_HANDOFF
    }
}

/// The refusal of `version` by a daemon that speaks `spoken`. For `[3]` this is exactly the
/// text of the previous release, which the new side's fallback relies on.
fn unsupported(version: u32, spoken: &[u32]) -> String {
    let list = spoken
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(" and ");
    format!("{REFUSED_VERSION}{version} is not supported (this daemon speaks {list})")
}

/// The state a peer of handoff `version` gets for a session frozen with `state` (an envelope
/// from this build): itself under 4, its version 1 payload under 3 (empty for any engine but
/// alacritty: a blank screen there).
fn state_for_peer(version: u32, state: &[u8]) -> Vec<u8> {
    if version >= ENVELOPE_HANDOFF {
        state.to_vec()
    } else {
        legacy_v1(state)
    }
}

/// What a peer of handoff `version` gets in place of `state` when it does not fit a frame: a
/// blank screen on the session's engine under 4 (an envelope with no bytes, so the engine is
/// kept), empty bytes under 3.
fn blank_for_peer(version: u32, state: &[u8]) -> Vec<u8> {
    if version >= ENVELOPE_HANDOFF {
        blank_state(engine_of(state).unwrap_or(EngineKind::Alacritty))
    } else {
        Vec::new()
    }
}

/// One takeover at a time per process.
static BUSY: AtomicBool = AtomicBool::new(false);

struct BusyGuard;

impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

/// What the old daemon hands over besides its sessions.
pub struct TakeoverCtx<'a> {
    pub registry: &'a Registry,
    pub epoch: u64,
    /// The daemon lock file.
    pub lock: BorrowedFd<'a>,
    /// The listening socket.
    pub listener: BorrowedFd<'a>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TakeoverOutcome {
    /// Nothing changed hands; the daemon keeps serving its sessions.
    Aborted(String),
}

/// Wait until `conn` is readable (data or EOF); `false` on timeout.
fn wait_readable(conn: &UnixStream, timeout: Duration) -> io::Result<bool> {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let ms = i32::try_from(left.as_millis()).unwrap_or(i32::MAX);
        let mut p = libc::pollfd {
            fd: conn.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd.
        let n = unsafe { libc::poll(&mut p, 1, ms) };
        if n > 0 {
            return Ok(true);
        }
        if n == 0 {
            return Ok(false);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// Next handoff frame and its fds. A `DaemonMsg::Error` (a daemon that does not speak
/// takeover) becomes an error with its message.
fn recv(
    conn: &UnixStream,
    timeout: Option<Duration>,
) -> anyhow::Result<(HandoffMsg, Vec<OwnedFd>)> {
    if let Some(timeout) = timeout {
        if !wait_readable(conn, timeout)? {
            bail!("no answer within {} s", timeout.as_secs());
        }
    }
    // The rest of the frame must follow within the same time.
    let deadline = timeout.map(|t| Instant::now() + t);
    let (payload, fds) = recv_with_fds(conn, MAX_FRAME, deadline)?;
    match decode_payload::<HandoffMsg>(&payload) {
        Ok(msg) => Ok((msg, fds)),
        Err(e) => match decode_payload::<DaemonMsg>(&payload) {
            Ok(DaemonMsg::Error { message, .. }) => bail!("daemon refused: {message}"),
            _ => Err(anyhow!("bad handoff frame: {e}")),
        },
    }
}

/// Send one frame; it must be written within one step.
fn send(conn: &UnixStream, msg: &HandoffMsg, fds: &[BorrowedFd<'_>]) -> anyhow::Result<()> {
    let frame = encode_frame(msg)?;
    send_with_fds(conn, &frame, fds, step_deadline())?;
    Ok(())
}

fn refuse(conn: &UnixStream, reason: &str) {
    let _ = send(
        conn,
        &HandoffMsg::Refused {
            reason: reason.to_owned(),
        },
        &[],
    );
}

/// Old side: answer a `ClientMsg::Takeover` on `conn`. Once the new daemon owns every session
/// this never returns: the process exits right here (`_exit(0)`). On `Aborted` every session
/// is back in `registry` under its id and the daemon keeps serving.
pub fn serve_takeover(
    conn: UnixStream,
    handoff_version: u32,
    ctx: &TakeoverCtx<'_>,
) -> anyhow::Result<TakeoverOutcome> {
    let spoken = spoken();
    if !spoken.contains(&handoff_version) {
        let reason = unsupported(handoff_version, spoken);
        refuse(&conn, &reason);
        return Ok(TakeoverOutcome::Aborted(reason));
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        let reason = "another takeover is in progress".to_owned();
        refuse(&conn, &reason);
        return Ok(TakeoverOutcome::Aborted(reason));
    }
    let _busy = BusyGuard;

    let frozen = ctx.registry.freeze_all();
    log(format_args!(
        "takeover: handing over {} sessions",
        frozen.len()
    ));
    match hand_over(&conn, ctx, &frozen, handoff_version) {
        Ok(()) => {
            // The new daemon owns the sessions and waits for our exit (EOF on `conn`) to start
            // serving. Nothing fallible may run between here and the exit: a panic or a stuck
            // write (a log line to a full disk) would leave us alive with every session
            // frozen. `_exit` runs no destructors and no atexit handlers; the kernel closes
            // our copies of the masters and `conn` (the go-ahead).
            std::mem::forget(frozen);
            std::mem::forget(conn);
            // SAFETY: _exit(2) never returns and touches no Rust state.
            unsafe { libc::_exit(0) }
        }
        Err(e) => {
            let reason = format!("{e:#}");
            refuse(&conn, &reason);
            // A new daemon that already adopted gives its copies back when it reads
            // `Refused`, then hangs up; only then do we read the PTYs again, or two readers
            // would split the output between them.
            wait_until_peer_gone(&conn);
            drop(conn);
            restore(ctx.registry, frozen);
            ctx.registry.end_draining();
            Ok(TakeoverOutcome::Aborted(reason))
        }
    }
}

/// Send everything in handoff `version` and wait for `Adopted` naming exactly the sessions
/// sent.
fn hand_over(
    conn: &UnixStream,
    ctx: &TakeoverCtx<'_>,
    frozen: &[(SessionInfo, Frozen)],
    version: u32,
) -> anyhow::Result<()> {
    let begin = HandoffMsg::Begin {
        handoff_version: version,
        old_pid: std::process::id(),
        next_id: ctx.registry.next_id(),
        count: u32::try_from(frozen.len()).context("too many sessions")?,
        epoch: ctx.epoch,
    };
    // Every frame must be written within one step: a new daemon that stops reading would
    // otherwise keep us blocked, with every session frozen, forever.
    send(conn, &begin, &[ctx.lock, ctx.listener]).context("send Begin")?;
    for (info, f) in frozen {
        let state = state_for_peer(version, &f.state);
        let lost = engine_of(&f.state)
            .filter(|&k| version < ENVELOPE_HANDOFF && k != EngineKind::Alacritty);
        if let Some(kind) = lost {
            log(format_args!(
                "takeover: id={} runs on {}, which handoff {version} cannot carry; handing over a blank screen",
                info.id,
                kind.tag()
            ));
        }
        let mut msg = HandoffMsg::Session {
            info: info.clone(),
            pid: f.pid,
            state,
            leader_group_owned: f.leader_group_owned,
        };
        let mut frame = encode_frame(&msg)?;
        if frame.len() - 4 > MAX_FRAME as usize {
            // Better a blank screen than a failed upgrade. Kept as a last resort only (ruling
            // B2): `state::export_within` trims history to `MAX_STATE_BYTES`. On alacritty it
            // then drops cell extras (an OSC 8 link copied into every linked cell could exceed
            // any frame with no history at all), so what remains is bounded by the grid caps:
            // plain cells of two screens at the largest size `clamp_size` allows (1000 columns,
            // 500,000 cells each). On Ghostty nothing is dropped past the history: a snapshot
            // with no history left goes out as it is (both screens, their cells' extras and up
            // to 1 MiB of unfinished input), so this check is its only backstop. Under handoff
            // 4 the blank screen still names the session's engine, which the adopter keeps.
            if let HandoffMsg::Session { state, .. } = &mut msg {
                log(format_args!(
                    "takeover: screen of id={} too large ({} bytes), handing over a blank one",
                    info.id,
                    state.len()
                ));
                *state = blank_for_peer(version, &f.state);
            }
            frame = encode_frame(&msg)?;
        }
        send_with_fds(conn, &frame, &[f.master.as_fd()], step_deadline())
            .with_context(|| format!("send session {}", info.id))?;
    }
    send(conn, &HandoffMsg::End, &[]).context("send End")?;

    let (msg, _fds) = recv(conn, Some(adopt_timeout(frozen))).context("wait for Adopted")?;
    let HandoffMsg::Adopted { ids } = msg else {
        bail!("expected Adopted");
    };
    let sent: BTreeSet<SessionId> = frozen.iter().map(|(i, _)| i.id).collect();
    let got: BTreeSet<SessionId> = ids.into_iter().collect();
    if sent != got {
        bail!("the new daemon adopted other sessions than were sent");
    }
    Ok(())
}

/// How long the new daemon gets to adopt everything: adopting scales with the number of
/// sessions and the size of their screens.
fn adopt_timeout(frozen: &[(SessionInfo, Frozen)]) -> Duration {
    let bytes: usize = frozen.iter().map(|(_, f)| f.state.len()).sum();
    let mib = u32::try_from(bytes >> 20).unwrap_or(u32::MAX);
    let sessions = u32::try_from(frozen.len()).unwrap_or(u32::MAX);
    step_timeout()
        .saturating_add(ADOPT_PER_SESSION.saturating_mul(sessions))
        .saturating_add(ADOPT_PER_MIB.saturating_mul(mib))
}

/// Discard whatever the peer still sends until it hangs up. There is no deadline: until then
/// it may hold copies of every master and read them. A peer that has not hung up after
/// [`PEER_GRACE`] (stopped, or deadlocked) is killed, which closes its copies; we still wait
/// for the hangup that follows.
fn wait_until_peer_gone(conn: &UnixStream) {
    let start = Instant::now();
    let grace = peer_grace();
    let mut killed = false;
    let mut buf = [0u8; 4096];
    loop {
        let left = if killed {
            Duration::from_secs(1)
        } else {
            grace.saturating_sub(start.elapsed())
        };
        match wait_readable(conn, left) {
            // Raw reads: the stream may be out of sync after a timed-out write. The peer never
            // sends descriptors.
            Ok(true) => match (&*conn).read(&mut buf) {
                Ok(0) => return,
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}
                Err(_) => return,
            },
            Ok(false) if !killed => {
                killed = true;
                match peer_pid(conn) {
                    Some(pid) => {
                        log(format_args!(
                            "takeover: the new daemon (pid {pid}) did not hang up within {} ms, killing it",
                            grace.as_millis()
                        ));
                        // SAFETY: plain kill(2) of the process at the other end of `conn`.
                        unsafe { libc::kill(pid, libc::SIGKILL) };
                    }
                    None => log(format_args!(
                        "takeover: the new daemon did not hang up and its pid is unknown; still waiting"
                    )),
                }
            }
            Ok(false) => {}
            // Not expected from poll(2) on a valid fd; keep waiting rather than share the PTYs.
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Pid of the process that connected to `conn`; never ourselves.
fn peer_pid(conn: &UnixStream) -> Option<i32> {
    let pid = raw_peer_pid(conn)?;
    (pid > 1 && pid != std::process::id() as i32).then_some(pid)
}

#[cfg(target_os = "macos")]
fn raw_peer_pid(conn: &UnixStream) -> Option<i32> {
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: getsockopt writes at most `len` bytes into `pid`.
    let rc = unsafe {
        libc::getsockopt(
            conn.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&mut pid as *mut libc::pid_t).cast(),
            &mut len,
        )
    };
    (rc == 0).then_some(pid)
}

#[cfg(target_os = "linux")]
fn raw_peer_pid(conn: &UnixStream) -> Option<i32> {
    // SAFETY: ucred is plain data.
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: getsockopt writes at most `len` bytes into `cred`.
    let rc = unsafe {
        libc::getsockopt(
            conn.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        )
    };
    (rc == 0).then_some(cred.pid)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn raw_peer_pid(_conn: &UnixStream) -> Option<i32> {
    None
}

/// Take frozen sessions back after a failed takeover.
fn restore(registry: &Registry, frozen: Vec<(SessionInfo, Frozen)>) {
    for (info, f) in frozen {
        let id = info.id;
        // `adopt` closes the master if it fails; keep a copy so the child is not hung up.
        let keep = f.master.try_clone().ok();
        match Session::adopt(f) {
            Ok(session) => registry.insert_adopted(info, session),
            Err(e) => {
                log(format_args!("takeover: could not re-adopt id={id}: {e:#}"));
                std::mem::forget(keep);
            }
        }
    }
}

/// What the new daemon took over.
pub struct Adopted {
    /// Adopted paused: call `Session::resume` on each to start reading its PTY.
    pub sessions: Vec<(SessionInfo, Session)>,
    /// The id the next spawn gets.
    pub next_id: SessionId,
    /// The old daemon's epoch, to keep serving clients under.
    pub epoch: u64,
    /// The daemon lock (its `flock` is held through this fd).
    pub lock: OwnedFd,
    pub listener: UnixListener,
}

/// Give adopted sessions back without signalling anyone: each is frozen and our copy of its
/// master closed (the old daemon still holds its own).
fn release(sessions: Vec<(SessionInfo, Session)>) {
    for (info, session) in sessions {
        if let Err(e) = session.freeze() {
            log(format_args!("takeover: release id={}: {e:#}", info.id));
        }
    }
}

/// How the old daemon answered a `Takeover`.
enum Opening {
    /// No daemon is listening.
    Nobody,
    /// It refused, keeping its sessions.
    Refused(String),
    /// It started handing over in the version asked for.
    Begun {
        conn: UnixStream,
        fds: Vec<OwnedFd>,
        next_id: SessionId,
        count: u32,
        epoch: u64,
    },
}

/// Connect to `paths.socket()` and ask for a takeover in handoff `version`.
fn open(paths: &Paths, build: &str, version: u32) -> anyhow::Result<Opening> {
    let socket = paths.socket();
    let mut conn = match UnixStream::connect(&socket) {
        Ok(c) => c,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Ok(Opening::Nobody)
        }
        Err(e) => return Err(e).with_context(|| format!("connect to {}", socket.display())),
    };
    let hello = encode_frame(&ClientMsg::Takeover {
        handoff_version: version,
        build: build.to_owned(),
    })?;
    conn.write_all(&hello).context("send Takeover")?;

    let (begin, fds) = recv(&conn, Some(step_timeout())).context("wait for Begin")?;
    match begin {
        HandoffMsg::Begin {
            handoff_version,
            next_id,
            count,
            epoch,
            ..
        } if handoff_version == version => Ok(Opening::Begun {
            conn,
            fds,
            next_id,
            count,
            epoch,
        }),
        HandoffMsg::Begin {
            handoff_version, ..
        } => bail!("old daemon answered handoff version {version} with {handoff_version}"),
        HandoffMsg::Refused { reason } => Ok(Opening::Refused(reason)),
        _ => bail!("expected Begin"),
    }
}

/// New side: take over the daemon listening on `paths.socket()`. `Ok(None)` when no daemon
/// is listening (the caller then starts normally). On success the old daemon has exited.
pub fn take_over(paths: &Paths, build: &str) -> anyhow::Result<Option<Adopted>> {
    let spoken = spoken();
    let newest = spoken[spoken.len() - 1];
    let mut opening = open(paths, build, newest)?;
    if let Opening::Refused(reason) = &opening {
        // A daemon of the previous release refuses a newer version with its fixed text: ask
        // once more in the version before. It refused before freezing anything, so nothing
        // needs undoing.
        let older = spoken.iter().rev().nth(1).copied();
        if let Some(older) = older.filter(|_| reason.starts_with(REFUSED_VERSION)) {
            log(format_args!(
                "takeover: the old daemon refused handoff {newest} ({reason}); asking for {older}"
            ));
            opening = open(paths, build, older)?;
        }
    }
    let (conn, fds, next_id, count, epoch) = match opening {
        Opening::Nobody => return Ok(None),
        Opening::Refused(reason) => bail!("takeover refused: {reason}"),
        Opening::Begun {
            conn,
            fds,
            next_id,
            count,
            epoch,
        } => (conn, fds, next_id, count, epoch),
    };
    let [lock, listener]: [OwnedFd; 2] = fds
        .try_into()
        .map_err(|_| anyhow!("Begin must carry the lock and the listener"))?;
    // A daemon that speaks only 3 (a test standing in for the previous release) restores
    // version 1 states alone, as that release does.
    let v1_only = newest < ENVELOPE_HANDOFF;

    // From here on the old daemon holds its own copies of every fd until it either exits
    // (handing over) or sends `Refused` (keeping its sessions). The connection closing
    // without a `Refused` therefore means the old process is gone, and with it its copies:
    // what we adopted must be kept, or releasing it would hang up those children.
    let mut sessions = Vec::new();
    let commit = |sessions, why: &str| {
        log(format_args!("takeover: {why}; keeping what was adopted"));
        Ok(Some(Adopted {
            sessions,
            next_id,
            epoch,
            lock,
            listener: UnixListener::from(listener),
        }))
    };
    if let Err(e) = receive_sessions(&conn, count, v1_only, &mut sessions) {
        if peer_gone(&e) {
            return commit(
                sessions,
                &format!("the old daemon went away mid-handoff ({e:#})"),
            );
        }
        release(sessions);
        return Err(e);
    }
    let ids = sessions.iter().map(|(i, _)| i.id).collect();
    if let Err(e) = send(&conn, &HandoffMsg::Adopted { ids }, &[]) {
        if peer_gone(&e) {
            return commit(sessions, "the old daemon went away before Adopted");
        }
        release(sessions);
        return Err(e.context("send Adopted"));
    }
    // The old daemon now either exits (its exit closes the connection: the go-ahead) or
    // answers `Refused`. It decides at once, so there is no deadline here: giving up early
    // and releasing would hang up every child if it then exits.
    match recv(&conn, None) {
        Ok((HandoffMsg::Refused { reason }, _)) => {
            release(sessions);
            bail!("old daemon kept its sessions: {reason}");
        }
        Ok(_) => {
            release(sessions);
            bail!("unexpected frame after Adopted");
        }
        Err(e) if peer_gone(&e) => commit(sessions, "the old daemon exited"),
        Err(e) => {
            release(sessions);
            Err(e.context("wait for the old daemon to exit"))
        }
    }
}

/// The peer closed the connection (EOF, EPIPE or a reset).
fn peer_gone(e: &anyhow::Error) -> bool {
    e.chain()
        .filter_map(|c| c.downcast_ref::<io::Error>())
        .any(|e| {
            matches!(
                e.kind(),
                io::ErrorKind::UnexpectedEof
                    | io::ErrorKind::BrokenPipe
                    | io::ErrorKind::ConnectionReset
            )
        })
}

/// Adopt `count` sessions, paused. With `v1_only` (see [`ADVERTISE_ENV`]) any state but a
/// version 1 payload is not restored, as in a daemon of handoff 3.
fn receive_sessions(
    conn: &UnixStream,
    count: u32,
    v1_only: bool,
    out: &mut Vec<(SessionInfo, Session)>,
) -> anyhow::Result<()> {
    for _ in 0..count {
        let (msg, fds) = recv(conn, Some(step_timeout())).context("wait for Session")?;
        let HandoffMsg::Session {
            info,
            pid,
            state,
            leader_group_owned,
        } = msg
        else {
            bail!("expected Session");
        };
        let [master]: [OwnedFd; 1] = fds
            .try_into()
            .map_err(|_| anyhow!("Session must carry one pty master"))?;
        // `legacy_v1` gives back exactly a version 1 payload (or nothing), and differs from
        // anything else.
        let state = if v1_only && legacy_v1(&state) != state {
            log(format_args!(
                "takeover: screen of id={} not restored: a handoff 3 daemon reads only version 1 states",
                info.id
            ));
            Vec::new()
        } else {
            state
        };
        // Paused: nothing is read from the PTY until the handoff commits, so a rollback hands
        // back every byte of output the old daemon has not seen.
        let session = Session::adopt_paused(Frozen {
            master,
            pid,
            state,
            local_state: None,
            state_error: None,
            exit: info.exit,
            leader_group_owned,
        })
        .with_context(|| format!("adopt session {}", info.id))?;
        if let Some(e) = session.state_restore_error() {
            log(format_args!(
                "takeover: screen of id={} not restored: {e}",
                info.id
            ));
        }
        log(format_args!(
            "takeover: received id={} engine={}",
            info.id,
            session.engine().tag()
        ));
        out.push((info, session));
    }
    match recv(conn, Some(step_timeout())).context("wait for End")?.0 {
        HandoffMsg::End => Ok(()),
        _ => bail!("expected End"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A version 2 state as `state::wrap` writes it (postcard: version, tag, bytes; each
    /// length below 128 here, so one byte).
    fn envelope(tag: &str, inner: &[u8]) -> Vec<u8> {
        let mut v = vec![2, tag.len() as u8];
        v.extend_from_slice(tag.as_bytes());
        v.push(inner.len() as u8);
        v.extend_from_slice(inner);
        v
    }

    #[test]
    fn envelope_helper_matches_the_term_crate() {
        let tag = EngineKind::Ghostty.tag();
        assert_eq!(envelope(tag, &[]), blank_state(EngineKind::Ghostty));
        assert_eq!(engine_of(&envelope(tag, &[7])), Some(EngineKind::Ghostty));
    }

    #[test]
    fn speaks_3_and_4_unless_told_to_stand_in_for_3() {
        assert_eq!(ACCEPTED_HANDOFF, [3, 4]);
        assert_eq!(spoken_from(None), &[3, 4]);
        assert_eq!(spoken_from(Some("3")), &[3]);
        assert_eq!(spoken_from(Some(" 3 ")), &[3]);
        assert_eq!(spoken_from(Some("4")), &[3, 4]);
        // Not a version this build has: ignored.
        assert_eq!(spoken_from(Some("2")), &[3, 4]);
        assert_eq!(spoken_from(Some("5")), &[3, 4]);
        assert_eq!(spoken_from(Some("junk")), &[3, 4]);
    }

    /// D5: the new side falls back only on the previous release's exact refusal text.
    #[test]
    fn refusal_text_is_the_previous_releases() {
        assert_eq!(
            unsupported(4, &[3]),
            "handoff version 4 is not supported (this daemon speaks 3)"
        );
        let r = unsupported(5, &ACCEPTED_HANDOFF);
        assert_eq!(
            r,
            "handoff version 5 is not supported (this daemon speaks 3 and 4)"
        );
        assert!(r.starts_with(REFUSED_VERSION));
    }

    #[test]
    fn v3_peer_gets_version_1_states() {
        let alacritty = EngineKind::Alacritty.tag();
        let ghostty = EngineKind::Ghostty.tag();
        let v1 = [1u8, 9, 9];
        assert_eq!(state_for_peer(3, &envelope(alacritty, &v1)), v1);
        // A version 1 payload passes as it is; nothing stays nothing.
        assert_eq!(state_for_peer(3, &v1), v1);
        assert!(state_for_peer(3, &[]).is_empty());
        // Ghostty, or an engine no build knows: a blank screen.
        assert!(state_for_peer(3, &envelope(ghostty, &[5, 5])).is_empty());
        assert!(state_for_peer(3, &envelope("other 1.0", &v1)).is_empty());
    }

    #[test]
    fn v4_peer_gets_the_envelope() {
        for tag in [EngineKind::Alacritty.tag(), EngineKind::Ghostty.tag()] {
            let state = envelope(tag, &[1, 2, 3]);
            assert_eq!(state_for_peer(4, &state), state);
        }
    }

    /// A state too large for a frame: under 4 the blank keeps the engine, under 3 it is empty.
    #[test]
    fn too_large_fallback_keeps_the_engine_under_4() {
        for kind in [EngineKind::Alacritty, EngineKind::Ghostty] {
            let state = envelope(kind.tag(), &[1, 2, 3]);
            let blank = blank_for_peer(4, &state);
            assert_eq!(blank, blank_state(kind));
            assert!(!blank.is_empty());
            assert_eq!(engine_of(&blank), Some(kind));
            assert!(blank_for_peer(3, &state).is_empty());
        }
    }

    /// Fix M2: the overrides exist for tests and may only shorten a timeout.
    #[test]
    fn overrides_only_shorten() {
        assert_eq!(overridden(None, STEP_TIMEOUT), STEP_TIMEOUT);
        assert_eq!(overridden(Some("junk"), STEP_TIMEOUT), STEP_TIMEOUT);
        assert_eq!(
            overridden(Some("1000"), STEP_TIMEOUT),
            Duration::from_secs(1)
        );
        assert_eq!(overridden(Some("600000"), STEP_TIMEOUT), STEP_TIMEOUT);
        assert_eq!(overridden(Some("999999999"), PEER_GRACE), PEER_GRACE);
    }
}

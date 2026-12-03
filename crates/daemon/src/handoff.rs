//! Daemon-to-daemon upgrade takeover: a new `22nd-daemon --takeover` adopts every live PTY of
//! the running daemon. Children are never signalled.
//!
//! ```text
//! new → old  ClientMsg::Takeover { HANDOFF_VERSION, build }
//! old        unsupported version / busy → Refused, keep serving
//!            else drain (spawns refused), freeze every session
//! old → new  Begin { old_pid, next_id, count, epoch }  + fds [lock, listener]
//!            Session { info, pid, state } × count       + fd  [pty master]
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
//! So on the new side, once `Begin` has arrived, the connection closing without a `Refused`
//! means the old process is gone, and its copies of the fds with it: whatever was adopted by
//! then is kept (releasing it would close the last copy and hang the children up).
//!
//! The lock file and the listening socket travel too: the `flock` belongs to the open file
//! description, and the socket path keeps accepting (into the backlog) while the daemons
//! switch over. Clients therefore never see the socket missing, never launch a daemon of
//! their own in the gap, and reconnect into the same epoch, keeping their mirrors.

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context};
use twenty2nd_proto::frame::{decode_payload, encode_frame, MAX_FRAME};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{ClientMsg, DaemonMsg, HandoffMsg, SessionId, SessionInfo, HANDOFF_VERSION};
use twenty2nd_term::{Frozen, Session};

use crate::fdpass::{recv_with_fds, send_with_fds};
use crate::registry::Registry;
use crate::server::log;

/// How long either side waits for the other's next frame.
const STEP_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the new daemon waits for the old one to exit after `Adopted`.
const EXIT_TIMEOUT: Duration = Duration::from_secs(5);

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
    /// The new daemon owns every session: the caller must exit now (`std::process::exit`).
    HandedOff,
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
    let (payload, fds) = recv_with_fds(conn, MAX_FRAME)?;
    match decode_payload::<HandoffMsg>(&payload) {
        Ok(msg) => Ok((msg, fds)),
        Err(e) => match decode_payload::<DaemonMsg>(&payload) {
            Ok(DaemonMsg::Error { message, .. }) => bail!("daemon refused: {message}"),
            _ => Err(anyhow!("bad handoff frame: {e}")),
        },
    }
}

fn send(conn: &UnixStream, msg: &HandoffMsg, fds: &[BorrowedFd<'_>]) -> anyhow::Result<()> {
    let frame = encode_frame(msg)?;
    send_with_fds(conn, &frame, fds)?;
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

/// Old side: answer a `ClientMsg::Takeover` on `conn`. On `HandedOff` the caller exits at
/// once; on `Aborted` every session is back in `registry` under its id and the daemon keeps
/// serving.
pub fn serve_takeover(
    conn: UnixStream,
    handoff_version: u32,
    ctx: &TakeoverCtx<'_>,
) -> anyhow::Result<TakeoverOutcome> {
    if handoff_version != HANDOFF_VERSION {
        let reason = format!(
            "handoff version {handoff_version} is not supported (this daemon speaks {HANDOFF_VERSION})"
        );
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
    match hand_over(&conn, ctx, &frozen) {
        Ok(()) => {
            // The new daemon owns the sessions. Our copies of the masters close when this
            // process exits; closing them earlier would not hurt either, but nothing here
            // needs to run destructors. The connection stays open until then too: the new
            // daemon starts accepting only once it sees EOF, i.e. once we are gone.
            std::mem::forget(frozen);
            std::mem::forget(conn);
            Ok(TakeoverOutcome::HandedOff)
        }
        Err(e) => {
            let reason = format!("{e:#}");
            refuse(&conn, &reason);
            // A new daemon that already adopted gives its copies back when it reads
            // `Refused`, then hangs up; only then do we read the PTYs again.
            wait_for_eof(&conn, EXIT_TIMEOUT);
            drop(conn);
            restore(ctx.registry, frozen);
            ctx.registry.end_draining();
            Ok(TakeoverOutcome::Aborted(reason))
        }
    }
}

/// Send everything and wait for `Adopted` naming exactly the sessions sent.
fn hand_over(
    conn: &UnixStream,
    ctx: &TakeoverCtx<'_>,
    frozen: &[(SessionInfo, Frozen)],
) -> anyhow::Result<()> {
    let begin = HandoffMsg::Begin {
        handoff_version: HANDOFF_VERSION,
        old_pid: std::process::id(),
        next_id: ctx.registry.next_id(),
        count: u32::try_from(frozen.len()).context("too many sessions")?,
        epoch: ctx.epoch,
    };
    send(conn, &begin, &[ctx.lock, ctx.listener]).context("send Begin")?;
    for (info, f) in frozen {
        let mut msg = HandoffMsg::Session {
            info: info.clone(),
            pid: f.pid,
            state: f.state.clone(),
        };
        let mut frame = encode_frame(&msg)?;
        if frame.len() - 4 > MAX_FRAME as usize {
            // Better a blank screen than a failed upgrade.
            log(format_args!(
                "takeover: screen of id={} too large ({} bytes), handing over a blank one",
                info.id,
                f.state.len()
            ));
            if let HandoffMsg::Session { state, .. } = &mut msg {
                state.clear();
            }
            frame = encode_frame(&msg)?;
        }
        send_with_fds(conn, &frame, &[f.master.as_fd()])
            .with_context(|| format!("send session {}", info.id))?;
    }
    send(conn, &HandoffMsg::End, &[]).context("send End")?;

    let (msg, _fds) = recv(conn, Some(STEP_TIMEOUT)).context("wait for Adopted")?;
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

/// Discard whatever the peer still sends until it hangs up (or `timeout`).
fn wait_for_eof(conn: &UnixStream, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if !matches!(wait_readable(conn, left), Ok(true)) {
            return;
        }
        if recv_with_fds(conn, MAX_FRAME).is_err() {
            return;
        }
    }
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

/// New side: take over the daemon listening on `paths.socket()`. `Ok(None)` when no daemon
/// is listening (the caller then starts normally). On success the old daemon has exited.
pub fn take_over(paths: &Paths, build: &str) -> anyhow::Result<Option<Adopted>> {
    let socket = paths.socket();
    let mut conn = match UnixStream::connect(&socket) {
        Ok(c) => c,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Ok(None)
        }
        Err(e) => return Err(e).with_context(|| format!("connect to {}", socket.display())),
    };
    let hello = encode_frame(&ClientMsg::Takeover {
        handoff_version: HANDOFF_VERSION,
        build: build.to_owned(),
    })?;
    conn.write_all(&hello).context("send Takeover")?;

    let (begin, fds) = recv(&conn, Some(STEP_TIMEOUT)).context("wait for Begin")?;
    let (next_id, count, epoch) = match begin {
        HandoffMsg::Begin {
            handoff_version,
            next_id,
            count,
            epoch,
            ..
        } if handoff_version == HANDOFF_VERSION => (next_id, count, epoch),
        HandoffMsg::Begin {
            handoff_version, ..
        } => bail!("old daemon speaks handoff version {handoff_version}"),
        HandoffMsg::Refused { reason } => bail!("takeover refused: {reason}"),
        _ => bail!("expected Begin"),
    };
    let [lock, listener]: [OwnedFd; 2] = fds
        .try_into()
        .map_err(|_| anyhow!("Begin must carry the lock and the listener"))?;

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
    if let Err(e) = receive_sessions(&conn, count, &mut sessions) {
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

fn receive_sessions(
    conn: &UnixStream,
    count: u32,
    out: &mut Vec<(SessionInfo, Session)>,
) -> anyhow::Result<()> {
    for _ in 0..count {
        let (msg, fds) = recv(conn, Some(STEP_TIMEOUT)).context("wait for Session")?;
        let HandoffMsg::Session { info, pid, state } = msg else {
            bail!("expected Session");
        };
        let [master]: [OwnedFd; 1] = fds
            .try_into()
            .map_err(|_| anyhow!("Session must carry one pty master"))?;
        let session = Session::adopt(Frozen {
            master,
            pid,
            state,
            exit: info.exit,
        })
        .with_context(|| format!("adopt session {}", info.id))?;
        if let Some(e) = session.state_restore_error() {
            log(format_args!(
                "takeover: screen of id={} not restored: {e}",
                info.id
            ));
        }
        out.push((info, session));
    }
    match recv(conn, Some(STEP_TIMEOUT)).context("wait for End")?.0 {
        HandoffMsg::End => Ok(()),
        _ => bail!("expected End"),
    }
}

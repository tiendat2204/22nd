//! The Unix session: a child on a PTY from `portable-pty`, polled with `poll(2)`.

use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::Context;
use portable_pty::{native_pty_system, Child, PtySize};

use super::{
    lock, normalize, parse_loop_with, spawn_thread, CommandSpec, EventHook, Exit, OscTracking,
    Parts, TermEvent, Tracked, Wakeup, WriterMsg,
};
use crate::engine::{new_engine, EngineKind, TermEngine};
use crate::program::{ProgramView, TermNotice};
use crate::screen::{Screen, Size};
use crate::search::{self, Match, SearchOpts};
use crate::state;
use crate::{OscScanner, ShellState};

/// A session taken out of its threads for handing to another process: the PTY master, the
/// child's pid and the serialized terminal state. Produced and consumed by
/// `Session::freeze` / `Session::adopt` (Track B1).
///
/// Dropping a `Frozen` closes the master; if that was the last copy the kernel hangs up the
/// PTY and the child gets SIGHUP. When handing over to another process, the old side must keep
/// its `Frozen` until the new side acknowledges that it adopted the session.
#[derive(Debug)]
pub struct Frozen {
    pub master: OwnedFd,
    pub pid: i32,
    pub state: Vec<u8>,
    /// The state with all history, kept only when `state` had to drop some to fit the
    /// handover budget: [`Session::adopt`] prefers it, so a failed handover re-adopting in
    /// this process gives back everything the live session had. Never sent to another
    /// process (the adopter there gets `state`, and this is `None`). Also `None` when the
    /// untrimmed state would exceed [`MAX_ROLLBACK_STATE_BYTES`](crate::state::MAX_ROLLBACK_STATE_BYTES):
    /// a rollback then restores the trimmed `state`.
    pub local_state: Option<Vec<u8>>,
    /// Why `state` is a blank screen (an envelope with no bytes, same engine) although the
    /// session had one: its export failed. For the freezing side's log; it names what
    /// failed, never any state contents. `adopt` ignores it.
    pub state_error: Option<String>,
    pub exit: Option<Exit>,
    /// [`Session::leader_group_owned`] at freeze time. Once false it stays false in the
    /// adopter: the pgid may by then name an unrelated group.
    pub leader_group_owned: bool,
}

/// Raw PTY chunks buffered between the reader and the parser.
const READ_QUEUE_CHUNKS: usize = 4;

/// How long `freeze` lets the writer finish queued input before cutting it off.
const WRITER_DRAIN: Duration = Duration::from_millis(500);

/// Grace period between SIGHUP and SIGKILL when an adopted session is dropped.
const ADOPTED_KILL_GRACE: Duration = Duration::from_millis(200);

/// A pipe used to wake a thread blocked in `poll(2)`. Once signalled it stays readable.
struct StopPipe {
    rx: OwnedFd,
    tx: OwnedFd,
}

impl StopPipe {
    fn new() -> io::Result<StopPipe> {
        let mut fds = [0; 2];
        // SAFETY: `fds` has room for the two descriptors `pipe` writes.
        if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `pipe` succeeded, so both descriptors are open and owned by nobody else.
        let (rx, tx) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
        for fd in [&rx, &tx] {
            set_cloexec(fd.as_fd())?;
            set_nonblocking(fd.as_fd())?;
        }
        Ok(StopPipe { rx, tx })
    }

    fn signal(&self) {
        // SAFETY: writes one byte from a valid buffer to an fd we own. A full pipe (EAGAIN)
        // already means "signalled".
        unsafe {
            libc::write(self.tx.as_raw_fd(), [1u8].as_ptr().cast(), 1);
        }
    }
}

fn set_cloexec(fd: BorrowedFd<'_>) -> io::Result<()> {
    // SAFETY: fcntl on a valid descriptor.
    unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFD);
        if flags < 0 || libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, flags | libc::FD_CLOEXEC) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Sets `O_NONBLOCK` on the open file description. For the PTY master this is shared with
/// every dup (and with the adopting process); all our PTY I/O is poll-driven, so that is fine.
fn set_nonblocking(fd: BorrowedFd<'_>) -> io::Result<()> {
    // SAFETY: fcntl on a valid descriptor.
    unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn set_winsize(fd: BorrowedFd<'_>, size: Size) -> io::Result<()> {
    let ws = libc::winsize {
        ws_row: size.rows,
        ws_col: size.cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: TIOCSWINSZ reads a `winsize` from a valid pointer.
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCSWINSZ, &ws) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn get_winsize(fd: BorrowedFd<'_>) -> io::Result<Size> {
    // SAFETY: `winsize` is plain data; TIOCGWINSZ fills it through a valid pointer.
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCGWINSZ, &mut ws) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Size {
        cols: ws.ws_col,
        rows: ws.ws_row,
    })
}

/// Outcome of waiting for a PTY fd.
enum Ready {
    /// The fd is ready (or hung up / errored: the next read or write says which).
    Fd(libc::c_short),
    /// The stop pipe was signalled.
    Stop,
}

/// `poll(2)` on `fd` for `events` and on the stop pipe; the stop pipe wins ties.
fn wait_ready(fd: BorrowedFd<'_>, events: libc::c_short, stop: &StopPipe) -> io::Result<Ready> {
    let mut fds = [
        libc::pollfd {
            fd: stop.rx.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: fd.as_raw_fd(),
            events,
            revents: 0,
        },
    ];
    loop {
        // SAFETY: `fds` is a valid array of two pollfd structs.
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if fds[0].revents != 0 {
            return Ok(Ready::Stop);
        }
        if fds[1].revents != 0 {
            return Ok(Ready::Fd(fds[1].revents));
        }
    }
}

fn read_fd(fd: BorrowedFd<'_>, buf: &mut [u8]) -> io::Result<usize> {
    // SAFETY: reads into a valid, writable buffer of `buf.len()` bytes.
    let n = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

fn write_fd(fd: BorrowedFd<'_>, buf: &[u8]) -> io::Result<usize> {
    // SAFETY: writes from a valid buffer of `buf.len()` bytes.
    let n = unsafe { libc::write(fd.as_raw_fd(), buf.as_ptr().cast(), buf.len()) };
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

/// True while `pid` exists (a zombie counts as existing).
/// What `waitpid(pid, WNOHANG)` tells about `pid`.
enum Reap {
    Running,
    /// It had exited and is now reaped.
    Exited(Exit),
    /// Not a child of this process (or already reaped).
    NotOurs,
}

fn try_reap(pid: i32) -> Reap {
    let mut status: libc::c_int = 0;
    loop {
        // SAFETY: waitpid writes the status into a local.
        let r = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
        if r == pid {
            // Like portable-pty: a signal counts as code 1.
            let code = if libc::WIFEXITED(status) {
                libc::WEXITSTATUS(status)
            } else {
                1
            };
            return Reap::Exited(Exit { code: Some(code) });
        }
        if r == 0 {
            return Reap::Running;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return Reap::NotOurs;
        }
    }
}

/// The process group still has members (zombies count). While it has any, its pgid cannot
/// be handed to another process.
fn group_exists(pgid: i32) -> bool {
    pgid > 1 && process_exists(-pgid)
}

fn process_exists(pid: i32) -> bool {
    // SAFETY: signal 0 performs only the existence and permission check.
    if unsafe { libc::kill(pid, 0) } == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

/// The I/O threads of a running session and the pipes that stop them.
struct Threads {
    reader: JoinHandle<()>,
    parser: JoinHandle<()>,
    writer: JoinHandle<()>,
    read_stop: Arc<StopPipe>,
    write_stop: Arc<StopPipe>,
}

impl Threads {
    /// Ask every thread to end without waiting for it.
    fn signal(&self, input: &Sender<WriterMsg>) {
        self.read_stop.signal();
        let _ = input.send(WriterMsg::Stop);
        self.write_stop.signal();
    }
}

/// A running child process attached to a terminal emulator.
///
/// Threads: `22nd-pty-reader` polls the PTY master (and a stop pipe) and reads it,
/// `22nd-pty-parser` feeds the output into the engine (and times out synchronized updates),
/// `22nd-pty-writer` owns all PTY writes. All three use their own `dup` of the master.
///
/// A session is either spawned (its child is ours: exit codes are known) or adopted from a
/// [`Frozen`] one handed over by another process (the child is not ours: exit code unknown).
pub struct Session {
    /// The emulator; it also keeps the rows-scrolled count (an adopted session's starts at its
    /// restored history size).
    term: Arc<Mutex<Box<dyn TermEngine>>>,
    /// `term`'s kind, read once when the session is built.
    engine: EngineKind,
    /// Always `Some` until `freeze` moves it out.
    master: Option<OwnedFd>,
    input: Sender<WriterMsg>,
    /// Spawned sessions only.
    child: Mutex<Option<Box<dyn Child + Send + Sync>>>,
    pid: Option<i32>,
    adopted: bool,
    /// Adopted, and the child is ours (this process spawned it, and took it back after a
    /// failed handover): it is reaped with `waitpid` and its exit code is known.
    own_child: bool,
    exit: Mutex<Option<Exit>>,
    /// Cleared once the leader's process group was seen empty after the leader exited: from
    /// then on its pgid may name an unrelated group. See [`Session::leader_group_owned`].
    leader_group_kept: AtomicBool,
    /// When the leader started, on the [`clock_mark`](crate::kill::clock_mark) clock (read
    /// while it cannot have been reaped yet, or never trusted). See [`Session::leader_lifetime`].
    leader_start: Option<u64>,
    /// A [`clock_mark`](crate::kill::clock_mark) taken just before this process reaped the
    /// leader.
    leader_reaped: Mutex<Option<u64>>,
    /// Set by the reader when the master reports EOF or an error (all slave ends closed).
    hung_up: Arc<AtomicBool>,
    /// Opens the reader of a session adopted paused (see [`Session::adopt_paused`]).
    go: Option<Arc<StopPipe>>,
    threads: Option<Threads>,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
    title: Arc<Mutex<Option<String>>>,
    hook: Arc<Mutex<Option<EventHook>>>,
    /// Set by `freeze`: `Drop` must neither stop the child nor touch the threads.
    disarmed: bool,
    /// Why the handed-over terminal state could not be restored (adopted sessions only).
    restore_error: Option<String>,
    /// Shell marks, program records and notices from the output, kept by the parser thread.
    /// Not handed over: a frozen session's adopter starts with none (the next prompt or report
    /// rebuilds them).
    tracked: Arc<Mutex<Tracked>>,
}

impl Session {
    /// Spawn `cmd` on a new PTY of `size` (clamped to at least 2x1) and start reading its output.
    /// The terminal runs the engine [`engine_for_new_sessions`](crate::engine_for_new_sessions)
    /// picks.
    pub fn spawn(cmd: CommandSpec, size: Size) -> anyhow::Result<Session> {
        Session::spawn_on(cmd, size, crate::engine_for_new_sessions())
    }

    /// [`spawn`](Self::spawn) on the engine `kind`.
    pub(crate) fn spawn_on(
        cmd: CommandSpec,
        size: Size,
        kind: EngineKind,
    ) -> anyhow::Result<Session> {
        let size = normalize(size);
        let pair = {
            // macOS `openpty(3)` is not thread-safe: concurrent calls fail now and then
            // ("Unknown error: -6"), e.g. several sessions spawned at once. One at a time.
            static OPENPTY: Mutex<()> = Mutex::new(());
            let _one = lock(&OPENPTY);
            native_pty_system()
                .openpty(PtySize {
                    rows: size.rows,
                    cols: size.cols,
                    pixel_width: 0,
                    pixel_height: 0,
                })
                .context("open pty")?
        };

        let lang = std::env::var("LANG")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "en_US.UTF-8".to_owned());
        let builder = super::command_builder(&cmd, Some(&lang));

        // Our own copy of the master, taken before spawning so a failure leaves no child.
        let raw = pair.master.as_raw_fd().context("pty master has no fd")?;
        // SAFETY: `raw` belongs to `pair.master`, which outlives this borrow.
        let master = unsafe { BorrowedFd::borrow_raw(raw) }
            .try_clone_to_owned()
            .context("dup pty master")?;

        let child = pair
            .slave
            .spawn_command(builder)
            .with_context(|| format!("spawn {}", cmd.program))?;
        let pid = child.process_id().map(|p| p as i32);
        // Close our copy of the slave so reads see EOF once the child side is gone, and
        // portable-pty's master: all I/O goes through `master`.
        drop(pair.slave);
        drop(pair.master);

        let parts = Parts::new(|proxy| Ok((new_engine(kind, size, proxy)?, None)))?;
        Session::start(master, parts, Some(child), pid, None, false)
    }

    /// Stop the I/O threads and hand the PTY over: returns the master, the child's pid and the
    /// terminal state. The child is never signalled, on success or failure; bytes it writes
    /// from now on wait in the kernel for the adopter. Input still queued after a short drain
    /// is dropped.
    ///
    /// The parser thread may run the wakeup and event hooks while `freeze` joins it: the
    /// caller must not hold any lock those hooks take, or `freeze` deadlocks.
    ///
    /// On error (no child pid) the session is abandoned: its threads stop, but the child keeps
    /// running and its PTY stays open (the master is leaked rather than closed).
    pub fn freeze(mut self) -> anyhow::Result<Frozen> {
        let Some(pid) = self.pid else {
            self.abandon();
            anyhow::bail!("session has no child pid");
        };
        let Some(master) = self.master.take() else {
            self.abandon();
            anyhow::bail!("session has no pty master");
        };
        if let Some(t) = self.threads.take() {
            // Reader first, then the parser drains what was read; replies it generates still
            // reach the writer, which then finishes the queue.
            t.read_stop.signal();
            let _ = t.reader.join();
            let _ = t.parser.join();
            let _ = self.input.send(WriterMsg::Stop);
            let deadline = Instant::now() + WRITER_DRAIN;
            while !t.writer.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            t.write_stop.signal();
            let _ = t.writer.join();
        }
        let exit = self.exited();
        let leader_group_owned = self.leader_group_owned();
        let title = self.title();
        // Encoding in-memory grids cannot realistically fail; a Ghostty snapshot can (an
        // unfinished sequence past the tracked continuation: see `engine/ghostty/state.rs`).
        // Then a blank screen of the same engine is handed over rather than lose (and kill)
        // the child, and the reason travels in `Frozen::state_error`. Both states are
        // engine-tagged envelopes (state v2).
        //
        // When the wire state had to be trimmed, the untrimmed state is kept for a rollback in
        // this process, but only if it fits `MAX_ROLLBACK_STATE_BYTES` whole: its encoding is
        // not bounded by the grids (each linked cell carries its own copy of the URI), and an
        // upgrade freezes every session before the new daemon takes any. Past the cap no copy
        // is kept and a rollback restores the trimmed state.
        //
        // Memory: alacritty measures before it encodes, so no buffer here is larger than its
        // cap. Ghostty measures too, but trimming has to encode the whole snapshot once and
        // restore it into a scratch terminal (libghostty-vt cannot encode less history), so
        // for an over-budget Ghostty session this holds about twice its full state for a
        // moment, one session at a time.
        let state::Handover {
            state,
            local_state,
            error: state_error,
        } = state::handover(&mut **lock(&self.term), title.as_deref());
        self.disarmed = true;
        if let Some(child) = lock(&self.child).take() {
            // Dropping portable-pty's child would not signal it either, but it must not be
            // waited on or killed by anything here: the adopter owns it now.
            std::mem::forget(child);
        }
        Ok(Frozen {
            master,
            pid,
            state,
            local_state,
            state_error,
            exit,
            leader_group_owned,
        })
    }

    /// Give up on the session without stopping the child or hanging up its PTY.
    fn abandon(&mut self) {
        self.disarmed = true;
        if let Some(t) = self.threads.take() {
            t.signal(&self.input);
        }
        if let Some(master) = self.master.take() {
            std::mem::forget(master);
        }
        if let Some(child) = lock(&self.child).take() {
            std::mem::forget(child);
        }
    }

    /// Take over a session frozen by [`Session::freeze`] (possibly in another process). An
    /// adopted session that is not the child's parent reports its exit code as unknown; one
    /// that is (the process that spawned it takes it back) reaps it and reports the code.
    ///
    /// An empty `state` (or an envelope with no bytes) starts a blank terminal of the PTY's
    /// current size. A state that cannot be restored (other version, engine or alacritty
    /// build, corrupt bytes) does the same: the child is kept and the reason is available from
    /// [`Session::state_restore_error`]. The blank terminal runs the engine the state names
    /// when this build has it, else alacritty.
    ///
    /// If this fails, `frozen.master` is closed: the old side must still hold its own copy
    /// (see [`Frozen`]) so the child is not hung up.
    pub fn adopt(frozen: Frozen) -> anyhow::Result<Session> {
        Session::adopt_with(frozen, false)
    }

    /// [`adopt`](Self::adopt), but the PTY is not read until [`resume`](Self::resume): until
    /// then its output stays in the kernel. A session adopted while a handover may still be
    /// rolled back must not consume output the previous owner would then never see; freezing
    /// it before `resume` hands back a PTY nothing was read from.
    pub fn adopt_paused(frozen: Frozen) -> anyhow::Result<Session> {
        Session::adopt_with(frozen, true)
    }

    /// Start reading the PTY of a session adopted with [`adopt_paused`](Self::adopt_paused).
    /// Does nothing for other sessions, or when called again.
    pub fn resume(&self) {
        if let Some(go) = &self.go {
            go.signal();
        }
    }

    fn adopt_with(frozen: Frozen, paused: bool) -> anyhow::Result<Session> {
        let Frozen {
            master,
            pid,
            state,
            local_state,
            state_error: _,
            exit,
            leader_group_owned,
        } = frozen;
        let state = local_state.unwrap_or(state);
        let kind = state::engine_of(&state)
            .filter(|k| k.available())
            .unwrap_or(EngineKind::Alacritty);
        let blank = |fd: BorrowedFd<'_>| {
            let size = normalize(get_winsize(fd).unwrap_or(Size { cols: 80, rows: 24 }));
            Parts::new(|proxy| {
                // A blank engine of the tagged kind cannot realistically fail; alacritty
                // keeps the child if it ever does.
                let engine = new_engine(kind, size, proxy.clone())
                    .or_else(|_| new_engine(EngineKind::Alacritty, size, proxy))?;
                Ok((engine, None))
            })
        };
        let mut restore_error = None;
        let parts = if state::is_blank(&state) {
            blank(master.as_fd())?
        } else {
            match Parts::new(|proxy| state::import(&state, proxy)) {
                Ok(parts) => parts,
                Err(e) => {
                    restore_error = Some(format!("{e:#}"));
                    blank(master.as_fd())?
                }
            }
        };
        let mut session = Session::start(master, parts, None, Some(pid), exit, paused)?;
        session.adopted = true;
        if lock(&session.exit).is_none() {
            let mark = crate::kill::clock_mark();
            match try_reap(pid) {
                Reap::Running => session.own_child = true,
                Reap::Exited(exit) => {
                    *lock(&session.exit) = Some(exit);
                    *lock(&session.leader_reaped) = mark;
                }
                Reap::NotOurs => {}
            }
        }
        // Ownership of the leader's group carries over, and is checked again now: an exited
        // leader (also one reaped just above) keeps it only while its group has members.
        let still = lock(&session.exit).is_none() || group_exists(pid);
        session
            .leader_group_kept
            .store(leader_group_owned && still, Ordering::Release);
        session.restore_error = restore_error;
        Ok(session)
    }

    /// For an adopted session: why the handed-over screen could not be restored (it then
    /// starts blank). `None` when it was restored, or for a spawned session.
    pub fn state_restore_error(&self) -> Option<String> {
        self.restore_error.clone()
    }

    fn start(
        master: OwnedFd,
        parts: Parts,
        child: Option<Box<dyn Child + Send + Sync>>,
        pid: Option<i32>,
        exit: Option<Exit>,
        paused: bool,
    ) -> anyhow::Result<Session> {
        set_cloexec(master.as_fd()).context("pty master cloexec")?;
        let go = if paused {
            Some(Arc::new(StopPipe::new().context("go pipe")?))
        } else {
            None
        };
        set_nonblocking(master.as_fd()).context("pty master non-blocking")?;
        let read_fd = master.try_clone().context("dup pty master")?;
        let write_fd = master.try_clone().context("dup pty master")?;
        let read_stop = Arc::new(StopPipe::new().context("stop pipe")?);
        let write_stop = Arc::new(StopPipe::new().context("stop pipe")?);
        let hung_up = Arc::new(AtomicBool::new(false));
        let wakeup: Arc<Mutex<Option<Wakeup>>> = Arc::new(Mutex::new(None));
        let (chunk_tx, chunk_rx) = mpsc::sync_channel::<Vec<u8>>(READ_QUEUE_CHUNKS);

        // If a later thread fails to start, stop the ones already running before returning.
        let writer = spawn_thread("22nd-pty-writer", {
            let stop = Arc::clone(&write_stop);
            let input_rx = parts.input_rx;
            move || write_loop(write_fd, &stop, input_rx)
        })?;
        let stop_writer = || {
            let _ = parts.input.send(WriterMsg::Stop);
            write_stop.signal();
        };
        let reader = spawn_thread("22nd-pty-reader", {
            let stop = Arc::clone(&read_stop);
            let hung_up = Arc::clone(&hung_up);
            let go = go.clone();
            move || {
                // Paused: read nothing until `resume` (or stop without ever reading).
                if let Some(go) = go {
                    if let Ok(Ready::Stop) = wait_ready(go.rx.as_fd(), libc::POLLIN, &stop) {
                        return;
                    }
                }
                read_loop(read_fd, &stop, chunk_tx, &hung_up)
            }
        })
        .inspect_err(|_| stop_writer())?;
        let tracked = Arc::new(Mutex::new(Tracked::default()));
        let parser = spawn_thread("22nd-pty-parser", {
            let term = Arc::clone(&parts.term);
            let wakeup = Arc::clone(&wakeup);
            let scan = OscTracking {
                scanner: OscScanner::new(),
                tracked: Arc::clone(&tracked),
                replies: parts.replies.clone(),
            };
            move || parse_loop_with(chunk_rx, term, wakeup, scan)
        })
        .inspect_err(|_| {
            read_stop.signal();
            stop_writer();
        })?;

        let engine = lock(&parts.term).kind();
        Ok(Session {
            engine,
            term: parts.term,
            master: Some(master),
            input: parts.input,
            child: Mutex::new(child),
            pid,
            adopted: false,
            own_child: false,
            leader_group_kept: AtomicBool::new(exit.is_none() || pid.is_some_and(group_exists)),
            // A spawned child, or an adopted one before anything here reaps it: if it is ours
            // (the only case `leader_reaped` is ever set) its pid is still its own.
            leader_start: pid.and_then(crate::kill::start_mark),
            leader_reaped: Mutex::new(None),
            exit: Mutex::new(exit),
            hung_up,
            go,
            threads: Some(Threads {
                reader,
                parser,
                writer,
                read_stop,
                write_stop,
            }),
            wakeup,
            title: parts.title,
            hook: parts.hook,
            disarmed: false,
            restore_error: None,
            tracked,
        })
    }

    fn master_fd(&self) -> BorrowedFd<'_> {
        self.master
            .as_ref()
            .expect("pty master is only taken by freeze, which consumes the session")
            .as_fd()
    }

    /// Queue raw bytes (already encoded input) for the child. Never blocks on the PTY; fails
    /// only once the PTY can no longer be written.
    pub fn write(&self, bytes: &[u8]) -> anyhow::Result<()> {
        self.input
            .send(WriterMsg::Bytes(bytes.to_vec()))
            .map_err(|_| anyhow::anyhow!("pty writer closed"))
    }

    /// Resize both the emulator grid and the PTY (which sends SIGWINCH to the child).
    /// `size` is clamped to at least 2x1.
    pub fn resize(&self, size: Size) -> anyhow::Result<()> {
        let size = normalize(size);
        lock(&self.term).resize(size);
        set_winsize(self.master_fd(), size).context("resize pty")?;
        Ok(())
    }

    /// Snapshot of the visible viewport.
    pub fn screen(&self) -> Screen {
        lock(&self.term).snapshot()
    }

    /// Scroll the viewport through history; positive moves up (older output).
    pub fn scroll(&self, lines: i32) {
        lock(&self.term).scroll_display(lines);
    }

    /// Search the visible screen and scrollback; see [`crate::search`].
    pub fn search(&self, query: &str, opts: SearchOpts) -> Vec<Match> {
        search::search_term(&self.term, query, opts)
    }

    /// [`search`](Self::search) that asks `cancelled` before every chunk (`None` once it says
    /// yes). Also returns the base the match lines are relative to: the rows ever scrolled
    /// into history, sampled with the first chunk, so `line + base` is a position that output
    /// does not move, also once the scrollback is full (see [`scrolled_rows`](Self::scrolled_rows)).
    pub fn search_until(
        &self,
        query: &str,
        opts: SearchOpts,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<(Vec<Match>, u64)> {
        search::search_term_until(&self.term, query, opts, cancelled)
    }

    /// Rows ever scrolled into history (wraps like the `history` of a search result): it grows
    /// with output also once the scrollback is full, unlike [`history_size`](Self::history_size).
    /// The count the [`screen`](Self::screen) shows (during a hold on Ghostty, the one kept
    /// with the screen from before it), so a frontend can place hits on that screen.
    pub fn scrolled_rows(&self) -> u64 {
        lock(&self.term).shown_rows_scrolled()
    }

    /// Rows of scrollback above the live screen (capped at the scrollback size; anchor a
    /// match with the base [`search_until`](Self::search_until) returns instead).
    pub fn history_size(&self) -> usize {
        lock(&self.term).history_size()
    }

    /// Scroll so the absolute `line` (negative = history) is visible, centred when it was not.
    pub fn scroll_to(&self, line: i32) {
        lock(&self.term).scroll_to(line);
    }

    /// [`screen`](Self::screen) with the [`scrolled_rows`](Self::scrolled_rows) it was taken
    /// at (both under the one lock the parser holds while it adds rows).
    pub fn screen_counted(&self) -> (Screen, u64) {
        let term = lock(&self.term);
        (term.snapshot(), term.shown_rows_scrolled())
    }

    /// [`scroll_to`](Self::scroll_to) a `line` that was live-relative when
    /// [`scrolled_rows`](Self::scrolled_rows) was `base` (mod 2^32, like a search's base):
    /// it is moved up by the rows scrolled since, so output in flight does not shift the target.
    pub fn scroll_to_since(&self, line: i32, base: u32) {
        let mut term = lock(&self.term);
        let line = search::line_now(line, base, term.rows_scrolled());
        term.scroll_to(line);
    }

    /// How the child ended, once it has exited. For an adopted session the code is `None`:
    /// it is reported once the PTY hangs up or the pid is gone.
    pub fn exited(&self) -> Option<Exit> {
        let mut exit = lock(&self.exit);
        let was_running = exit.is_none();
        if exit.is_none() {
            // Taken before the reap: the leader's pid cannot be handed out again until then.
            let mark = crate::kill::clock_mark();
            if let Some(child) = lock(&self.child).as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    *exit = Some(Exit {
                        code: Some(status.exit_code() as i32),
                    });
                    *lock(&self.leader_reaped) = mark;
                }
            } else if let Some(pid) = self.pid.filter(|_| self.own_child) {
                match try_reap(pid) {
                    Reap::Running => {}
                    Reap::Exited(e) => {
                        *exit = Some(e);
                        *lock(&self.leader_reaped) = mark;
                    }
                    // Someone else reaped it: gone, code unknown.
                    Reap::NotOurs => *exit = Some(Exit { code: None }),
                }
            } else if self.adopted {
                let gone = self.pid.is_none_or(|pid| !process_exists(pid));
                if gone || self.hung_up.load(Ordering::Acquire) {
                    *exit = Some(Exit { code: None });
                }
            }
        }
        if was_running && exit.is_some() {
            lock(&self.tracked).on_exit();
            // Right after the leader was reaped (or seen gone) its pid is not reused yet: if
            // its group is already empty, it is never ours again.
            if !self.pid.is_some_and(group_exists) {
                self.leader_group_kept.store(false, Ordering::Release);
            }
        }
        *exit
    }

    /// Whether the leader's own process group (pgid = its pid) is still known to be this
    /// session's, so it may be signalled: the leader has not been reaped yet, or its group has
    /// had members at every check since. A pgid cannot be reused while its group has members,
    /// so this holds as long as checks come often (the daemon checks every tick), far more
    /// often than pids wrap around. Once the group is seen empty it is never owned again.
    pub fn leader_group_owned(&self) -> bool {
        let Some(pid) = self.pid else {
            return false;
        };
        if self.exited().is_none() {
            return true;
        }
        if self.leader_group_kept.load(Ordering::Acquire) && group_exists(pid) {
            return true;
        }
        self.leader_group_kept.store(false, Ordering::Release);
        false
    }

    /// When the leader started and a monotonic clock reading taken just before this process
    /// reaped it (same clock): `None` while it runs, or when its exit was seen some other way
    /// (another process reaped it, an adopted child that is not ours). Until it is reaped the
    /// leader's pid, and so its session id, cannot be handed out again, so a process with that
    /// session id that started inside this window is in this terminal's session. `kill` uses
    /// it to find the jobs an exited shell left behind (see `kill::unix::SessionScan`).
    pub fn leader_lifetime(&self) -> Option<(u64, u64)> {
        let _ = self.exited();
        Some((self.leader_start?, (*lock(&self.leader_reaped))?))
    }

    /// The child's process id.
    pub fn pid(&self) -> Option<i32> {
        self.pid
    }

    /// Process group currently in the PTY's foreground (`tcgetpgrp` on the master).
    pub fn foreground_pgid(&self) -> Option<i32> {
        // SAFETY: tcgetpgrp on a valid descriptor.
        let pgid = unsafe { libc::tcgetpgrp(self.master_fd().as_raw_fd()) };
        (pgid > 0).then_some(pgid)
    }

    /// Latest title set by the program (OSC 0/2); `None` until set or after a reset.
    pub fn title(&self) -> Option<String> {
        lock(&self.title).clone()
    }

    /// Shell integration state from the OSC 7 / 133 marks in the output (default until the
    /// shell sends any; an adopted session starts from the default again).
    pub fn shell_state(&self) -> ShellState {
        lock(&self.tracked).shell.clone()
    }

    /// The program status folded from the OSC 7501 / 9;4 records, as of the last chunk of
    /// output; `None` when there is nothing to show.
    pub fn program(&self) -> Option<ProgramView> {
        lock(&self.tracked).view()
    }

    /// Last OSC 7 directory reported by the shell.
    pub fn cwd(&self) -> Option<String> {
        lock(&self.tracked).shell.cwd.clone()
    }

    /// Notices (OSC 9 / 777) queued since the last call, oldest first; at most
    /// [`MAX_SESSION_NOTICES`](super::MAX_SESSION_NOTICES), the oldest dropped first.
    pub fn take_notices(&self) -> Vec<TermNotice> {
        lock(&self.tracked).take_notices()
    }

    /// Bumped whenever [`program`](Self::program) or [`cwd`](Self::cwd) changes (checked once
    /// per chunk of output, and on exit or [`drop_live_records`](Self::drop_live_records)).
    pub fn report_gen(&self) -> u64 {
        lock(&self.tracked).gen()
    }

    /// Drop live records (idle, working, blocked), as when the program exits: for a foreground
    /// program that ended without a prompt mark.
    pub fn drop_live_records(&self) {
        lock(&self.tracked).drop_live();
    }

    /// Scroll so the previous (`dir < 0`) or next (`dir > 0`) prompt mark (OSC 133;A) above
    /// or below the viewport's top sits at the top; going forward onto a prompt on the live
    /// screen returns to it. `true` when the viewport moved; `false` when there is no such
    /// prompt, `dir` is 0, or the alternate screen is up. Marks are kept for the last
    /// [`MAX_PROMPTS`](super::MAX_PROMPTS) prompts still in the scrollback.
    pub fn jump_prompt(&self, dir: i8) -> bool {
        let mut term = lock(&self.term);
        let Some(view) = search::viewport(&**term) else {
            return false;
        };
        let offset = {
            let mut tracked = lock(&self.tracked);
            tracked.marks.trim(&view);
            tracked.marks.jump(&view, dir)
        };
        match offset {
            Some(offset) => {
                search::scroll_to_offset(&mut **term, offset);
                true
            }
            None => false,
        }
    }

    /// The prompt marks kept, as lines relative to the live screen (negative = history).
    #[cfg(test)]
    fn prompt_lines(&self) -> Vec<i32> {
        let term = lock(&self.term);
        let Some(view) = search::viewport(&**term) else {
            return Vec::new();
        };
        let mut tracked = lock(&self.tracked);
        tracked.marks.trim(&view);
        tracked.marks.rows().map(|r| view.line_of(r)).collect()
    }

    /// Which emulator runs this session (fixed when it is built; takes no lock).
    pub fn engine(&self) -> EngineKind {
        self.engine
    }

    /// Called for bell and title changes. Runs on the parser thread under the engine lock: it
    /// must not block and must not call back into this session (in particular nothing that
    /// reads the engine, such as [`screen`](Self::screen) or
    /// [`scrolled_rows`](Self::scrolled_rows): that would deadlock).
    pub fn set_event_hook(&self, f: Box<dyn Fn(TermEvent) + Send + Sync>) {
        *lock(&self.hook) = Some(f);
    }

    /// Called from the parser thread after each chunk of output, on a synchronized-update
    /// timeout, and when output ends.
    pub fn set_wakeup(&self, f: Box<dyn Fn() + Send + Sync>) {
        *lock(&self.wakeup) = Some(f);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.disarmed {
            return;
        }
        if let Some(t) = self.threads.take() {
            t.signal(&self.input);
        }
        if self.exited().is_some() {
            return;
        }
        // `kill` sends SIGHUP, waits up to ~200 ms, then SIGKILLs and reaps; keep that off the
        // caller's thread.
        if let Some(mut child) = lock(&self.child).take() {
            let _ = spawn_thread("22nd-pty-reaper", move || {
                let _ = child.kill();
                let _ = child.wait();
            });
        } else if let Some(pid) = self.pid.filter(|_| self.adopted) {
            // No portable-pty child: the same escalation by pid only, reaping our own child.
            let own = self.own_child;
            let gone = move || {
                if own {
                    !matches!(try_reap(pid), Reap::Running)
                } else {
                    !process_exists(pid)
                }
            };
            let _ = spawn_thread("22nd-pty-reaper", move || {
                // SAFETY: plain kill(2) on the adopted session's child.
                unsafe { libc::kill(pid, libc::SIGHUP) };
                let deadline = Instant::now() + ADOPTED_KILL_GRACE;
                while Instant::now() < deadline {
                    if gone() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                // SAFETY: as above.
                unsafe { libc::kill(pid, libc::SIGKILL) };
                if own {
                    let mut status = 0;
                    // SAFETY: waits for our own child, which SIGKILL ends.
                    unsafe { libc::waitpid(pid, &mut status, 0) };
                }
            });
        }
    }
}

/// Sole owner of PTY writes; preserves the order bytes were queued in. Ends on `Stop`, when
/// every sender is gone, on the stop pipe, or once the PTY stops accepting writes.
fn write_loop(fd: OwnedFd, stop: &StopPipe, input: Receiver<WriterMsg>) {
    for msg in input {
        // A reply stays counted as pending until written (`msg` drops at the end).
        let Some(bytes) = msg.bytes() else {
            return;
        };
        let mut off = 0;
        while off < bytes.len() {
            match write_fd(fd.as_fd(), &bytes[off..]) {
                Ok(n) => off += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    match wait_ready(fd.as_fd(), libc::POLLOUT, stop) {
                        Ok(Ready::Fd(_)) => {}
                        Ok(Ready::Stop) | Err(_) => return,
                    }
                }
                Err(_) => return,
            }
        }
    }
}

/// Polled PTY reads, handed to the parser; ends on EOF, error, or the stop pipe (checked
/// before every read, so a stopped reader leaves unread output in the kernel).
fn read_loop(
    fd: OwnedFd,
    stop: &StopPipe,
    chunks: mpsc::SyncSender<Vec<u8>>,
    hung_up: &AtomicBool,
) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let revents = match wait_ready(fd.as_fd(), libc::POLLIN, stop) {
            Ok(Ready::Fd(r)) => r,
            Ok(Ready::Stop) => return,
            Err(_) => break,
        };
        if revents & libc::POLLNVAL != 0 {
            break;
        }
        let n = match read_fd(fd.as_fd(), &mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if revents & (libc::POLLHUP | libc::POLLERR) != 0 {
                    break;
                }
                continue;
            }
            Err(_) => break,
        };
        if chunks.send(buf[..n].to_vec()).is_err() {
            return;
        }
    }
    hung_up.store(true, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::{BlockKind, ProgramState, QUERY_REPLY};
    use crate::ShellPhase;

    /// Generous: it only matters when the condition never comes.
    const TIMEOUT: Duration = Duration::from_secs(30);

    fn sh(script: &str) -> Session {
        sh_in(script, None)
    }

    fn sh_in(script: &str, cwd: Option<&std::path::Path>) -> Session {
        Session::spawn(
            CommandSpec {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), script.into()],
                cwd: cwd.map(|p| p.to_path_buf()),
                env: Vec::new(),
                env_remove: Vec::new(),
            },
            Size { cols: 80, rows: 24 },
        )
        .expect("spawn")
    }

    fn wait_until(what: &str, f: impl Fn() -> bool) {
        let start = Instant::now();
        while !f() {
            assert!(start.elapsed() < TIMEOUT, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn state(s: &Session) -> Option<ProgramState> {
        s.program().map(|v| v.state)
    }

    #[test]
    fn unix_shell_state_tracks_osc7_and_133() {
        let s = sh(
            r"printf '\033]7;file://localhost/tmp/a%%20b\007\033]133;A;aid=22nd\007\033]133;B\007'; read -r x; printf '\033]133;C\007\033]133;D;3\007'; read -r x",
        );
        wait_until("input phase", || s.shell_state().phase == ShellPhase::Input);
        assert_eq!(s.cwd().as_deref(), Some("/tmp/a b"));
        assert!(s.shell_state().integrated);
        s.write(b"\n").unwrap();
        wait_until("exit status", || s.shell_state().last_exit == Some(3));
        assert_eq!(s.shell_state().phase, ShellPhase::Unknown);
        assert_eq!(s.cwd().as_deref(), Some("/tmp/a b"));
    }

    #[test]
    fn program_report_reaches_view() {
        let s =
            sh(r"printf '\033]7501;state=working:progress=40:app=claude:msg=aGk=\007'; read -r x");
        wait_until("a report", || s.program().is_some());
        let v = s.program().unwrap();
        assert_eq!(v.state, ProgramState::Working);
        assert_eq!(v.progress, Some(40));
        assert_eq!(v.app.as_deref(), Some("claude"));
        assert_eq!(v.msg.as_deref(), Some("hi"));
        assert!(s.report_gen() > 0);
    }

    /// The child asks the feature query and sends a report whose `msg` decodes to a cursor
    /// position request: it reads back exactly the feature reply, nothing from the report.
    #[test]
    fn only_the_feature_reply_is_written_back() {
        let dir = tempfile::Builder::new()
            .prefix("22nd-reply-")
            .tempdir_in("/tmp")
            .expect("tempdir");
        // `min 0 time 50`: a read returns what is there, or nothing after 5 s of quiet, which
        // ends `dd`.
        let s = sh_in(
            r"stty raw -echo min 0 time 50; printf '\033]7501;?\033\\\033]7501;state=working:msg=G1s2bg==\007'; dd bs=1 count=4096 of=R 2>/dev/null; : > done; read -r x",
            Some(dir.path()),
        );
        wait_until("the child to finish reading", || {
            dir.path().join("done").exists()
        });
        let got = std::fs::read(dir.path().join("R")).expect("read R");
        assert_eq!(got, QUERY_REPLY, "{:?}", String::from_utf8_lossy(&got));
        assert_eq!(s.program(), None, "a report with a control char is dropped");
    }

    #[test]
    fn prompt_start_drops_working_keeps_done() {
        let s = sh(
            r"printf '\033]7501;state=working:id=a\007\033]7501;state=done:id=b\007'; read -r x; printf '\033]133;A\007'; read -r x",
        );
        wait_until("working", || state(&s) == Some(ProgramState::Working));
        s.write(b"\n").unwrap();
        wait_until("done", || state(&s) == Some(ProgramState::Done));
    }

    #[test]
    fn exit_drops_blocked() {
        let s = sh(r"printf '\033]7501;state=blocked:kind=permission\007'; read -r x");
        wait_until("blocked", || state(&s) == Some(ProgramState::Blocked));
        assert_eq!(s.program().unwrap().kind, Some(BlockKind::Permission));
        let gen = s.report_gen();
        s.write(b"\n").unwrap();
        wait_until("exit", || s.exited().is_some());
        wait_until("no records", || s.program().is_none());
        assert!(s.report_gen() > gen);
    }

    #[test]
    fn exit_keeps_done() {
        let s = sh(
            r"printf '\033]7501;state=done:id=d\007\033]7501;state=working:id=w\007'; read -r x",
        );
        wait_until("working", || state(&s) == Some(ProgramState::Working));
        s.write(b"\n").unwrap();
        wait_until("exit", || s.exited().is_some());
        wait_until("done", || state(&s) == Some(ProgramState::Done));
    }

    #[test]
    fn drop_live_records_is_exit_semantics() {
        let s = sh(
            r"printf '\033]7501;state=done:id=d\007\033]7501;state=blocked:id=w\007'; read -r x",
        );
        wait_until("blocked", || state(&s) == Some(ProgramState::Blocked));
        s.drop_live_records();
        assert_eq!(state(&s), Some(ProgramState::Done));
        assert!(s.exited().is_none());
    }

    #[test]
    fn notice_queue_caps_at_8() {
        let s = sh(
            r"i=0; while [ $i -lt 10 ]; do printf '\033]9;n%d\007' $i; i=$((i+1)); done; printf '\033]777;notify;T;B\007\033]7;file:///tmp/end\007'; read -r x",
        );
        wait_until("the marker", || s.cwd().as_deref() == Some("/tmp/end"));
        let got = s.take_notices();
        let bodies: Vec<&str> = got.iter().map(|n| n.body.as_str()).collect();
        assert_eq!(
            bodies,
            ["n3", "n4", "n5", "n6", "n7", "n8", "n9", "B"],
            "the oldest are dropped"
        );
        assert_eq!(got[7].title.as_deref(), Some("T"));
        assert!(s.take_notices().is_empty());
    }

    /// Sequences cut across PTY reads still apply in output order: working, then the prompt
    /// (which ends it), then done.
    #[test]
    fn marks_split_across_chunks_apply_in_order() {
        let s = sh(
            r"printf '\033]7501;state=work'; sleep 0.3; printf 'ing\007\033]13'; sleep 0.3; printf '3;A\007\033]7501;sta'; sleep 0.3; printf 'te=done:id=b\007\033]7;file:///tmp/split\007'; read -r x",
        );
        wait_until("the marker", || s.cwd().as_deref() == Some("/tmp/split"));
        wait_until("done", || state(&s) == Some(ProgramState::Done));
        assert_eq!(s.shell_state().phase, ShellPhase::Prompt);
    }

    /// Records, notices and shell marks are not handed over: an adopted session starts
    /// without them.
    #[test]
    fn adopted_session_starts_with_empty_records() {
        let s = sh(
            r"printf '\033]7501;state=blocked\007\033]9;hi\007\033]7;file:///tmp/f\007'; read -r x",
        );
        wait_until("the marker", || s.cwd().as_deref() == Some("/tmp/f"));
        assert_eq!(state(&s), Some(ProgramState::Blocked));
        let frozen = s.freeze().expect("freeze");
        let pid = frozen.pid;
        let a = Session::adopt(frozen).expect("adopt");
        assert_eq!(a.program(), None);
        assert_eq!(a.cwd(), None);
        assert!(a.take_notices().is_empty());
        assert_eq!(a.report_gen(), 0);
        drop(a);
        // SAFETY: reap our own child, which the adopted session's drop signals.
        unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) };
    }

    /// A Ghostty session handed over comes back on Ghostty, with its screen and title; the
    /// state names the engine.
    #[cfg(all(feature = "ghostty", target_os = "macos"))]
    #[test]
    fn adopted_session_keeps_engine() {
        let s = Session::spawn_on(
            CommandSpec {
                program: "/bin/sh".into(),
                args: vec![
                    "-c".into(),
                    r"printf '\033]2;gt\007one\r\ntwo \033[31mred\033[0m'; read -r x; printf 'got:%s' $x; read -r x".into(),
                ],
                cwd: None,
                env: Vec::new(),
                env_remove: Vec::new(),
            },
            Size { cols: 80, rows: 24 },
            EngineKind::Ghostty,
        )
        .expect("spawn on ghostty");
        assert_eq!(s.engine(), EngineKind::Ghostty);
        let red = |s: &Session| {
            let scr = s.screen();
            scr.cells.iter().any(|c| c.ch == 'r') && s.title().as_deref() == Some("gt")
        };
        wait_until("the screen", || red(&s));
        let before = s.screen();
        let frozen = s.freeze().expect("freeze");
        let pid = frozen.pid;
        assert_eq!(state::engine_of(&frozen.state), Some(EngineKind::Ghostty));
        let a = Session::adopt(frozen).expect("adopt");
        assert_eq!(a.state_restore_error(), None);
        assert_eq!(a.engine(), EngineKind::Ghostty);
        assert_eq!(a.title().as_deref(), Some("gt"));
        assert_eq!(a.screen(), before);
        a.write(b"yo\n").unwrap();
        wait_until("the child's reply", || {
            a.screen().cells.chunks(80).any(|row| {
                row.iter()
                    .map(|c| c.ch)
                    .collect::<String>()
                    .contains("got:yo")
            })
        });
        drop(a);
        // SAFETY: reap our own child, which the adopted session's drop signals.
        unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) };
    }

    /// GE9 (before `TWENTY2ND_ENGINE=ghostty` is offered): a Ghostty session works end to end
    /// through the public session API: screen, history (scroll, search, rows-scrolled count)
    /// and export (freeze, then adopt on Ghostty with all of it intact).
    #[cfg(all(feature = "ghostty", target_os = "macos"))]
    #[test]
    fn ghostty_session_screen_history_and_export_work() {
        fn row(s: &Session, r: usize) -> String {
            let scr = s.screen();
            let cols = scr.size.cols as usize;
            scr.cells[r * cols..(r + 1) * cols]
                .iter()
                .filter(|c| !c.wide_spacer)
                .map(|c| c.ch)
                .collect::<String>()
                .trim_end()
                .to_owned()
        }
        fn hits(s: &Session, q: &str) -> Vec<Match> {
            let mut m = s.search(q, SearchOpts::default());
            m.sort_by_key(|m| m.line);
            m
        }
        let s = Session::spawn_on(
            CommandSpec {
                program: "/bin/sh".into(),
                args: vec![
                    "-c".into(),
                    r"seq 1 200; printf '\033[31mEND\033[0m'; read -r x; printf 'got:%s' $x; read -r x"
                        .into(),
                ],
                cwd: None,
                env: Vec::new(),
                env_remove: Vec::new(),
            },
            Size { cols: 80, rows: 24 },
            EngineKind::Ghostty,
        )
        .expect("spawn on ghostty");
        assert_eq!(s.engine(), EngineKind::Ghostty);
        let pid = s.pid().expect("pid");
        wait_until("END", || row(&s, 23) == "END");

        // Screen: the last 23 numbers, then END in red.
        let scr = s.screen();
        assert_eq!(row(&s, 0), "178");
        assert_eq!(row(&s, 22), "200");
        assert_eq!(scr.cells[23 * 80].fg, crate::palette::ANSI[1]);
        assert_eq!(scr.display_offset, 0);
        assert!(!scr.alt_screen);

        // History: 201 rows used, 24 on screen.
        assert_eq!(s.history_size(), 177);
        assert_eq!(s.scrolled_rows(), 177);
        assert_eq!(s.screen_counted().1, 177);
        s.scroll(1000);
        assert_eq!(s.screen().display_offset, 177);
        assert_eq!(row(&s, 0), "1");
        s.scroll(-1000);
        assert_eq!(s.screen().display_offset, 0);
        assert_eq!(row(&s, 0), "178");
        // Search reads history rows: "42" (row 41) and "142" (row 141), 177 rows up.
        let m = |line, col_start, col_end| Match {
            line,
            col_start,
            col_end,
            end_line: line,
        };
        assert_eq!(hits(&s, "42"), vec![m(-136, 0, 2), m(-36, 1, 3)]);
        assert_eq!(hits(&s, "END"), vec![m(23, 0, 3)]);
        s.scroll_to(-136);
        assert!(
            s.screen().display_offset > 0,
            "scroll_to moved into history"
        );
        let before_scroll = s.screen().display_offset;
        s.scroll(-1000);

        // Export: freeze and adopt keep the engine, the screen, the history and the count.
        let before = s.screen();
        let frozen = s.freeze().expect("freeze");
        assert_eq!(frozen.state_error, None);
        assert_eq!(state::engine_of(&frozen.state), Some(EngineKind::Ghostty));
        let a = Session::adopt(frozen).expect("adopt");
        assert_eq!(a.state_restore_error(), None);
        assert_eq!(a.engine(), EngineKind::Ghostty);
        assert_eq!(a.screen(), before);
        assert_eq!(a.history_size(), 177);
        assert_eq!(a.scrolled_rows(), 177);
        assert_eq!(hits(&a, "42"), vec![m(-136, 0, 2), m(-36, 1, 3)]);
        a.scroll_to(-136);
        assert_eq!(a.screen().display_offset, before_scroll);
        a.scroll(-1000);
        a.write(b"yo\n").unwrap();
        wait_until("the child's reply", || {
            (0..24).any(|r| row(&a, r).contains("got:yo"))
        });
        drop(a);
        // SAFETY: reap our own child, which the adopted session's drop signals.
        unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) };
    }

    #[test]
    fn report_gen_bumps_only_on_change() {
        let s = sh(
            r"read -r x; printf '\033]7501;state=working\007'; read -r x; printf '\033]7501;state=working\007\033]9;hi\007\033]133;B\007X'; read -r x; printf '\033]7;file:///tmp/g\007'; read -r x",
        );
        assert_eq!(s.report_gen(), 0, "nothing printed before the first line");
        s.write(b"\n").unwrap();
        wait_until("working", || state(&s) == Some(ProgramState::Working));
        let g = s.report_gen();
        assert_eq!(g, 1);
        s.write(b"\n").unwrap();
        wait_until("X", || s.screen().cells.iter().any(|c| c.ch == 'X'));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            s.report_gen(),
            g,
            "same view, a notice and a 133 mark: no bump"
        );
        s.write(b"\n").unwrap();
        wait_until("cwd", || s.report_gen() == g + 1);
        assert_eq!(s.cwd().as_deref(), Some("/tmp/g"));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(s.report_gen(), g + 1);
    }

    /// A failed `freeze` must neither signal the child nor hang up its PTY.
    #[test]
    fn failed_freeze_never_signals_child() {
        let dir = tempfile::Builder::new()
            .prefix("22nd-freeze-")
            .tempdir_in("/tmp")
            .expect("tempdir");
        let script = "trap 'echo HUP > G' HUP TERM; echo $$ > F; while :; do sleep 0.05; done";
        let mut session = Session::spawn(
            CommandSpec {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), script.into()],
                cwd: Some(dir.path().to_path_buf()),
                env: Vec::new(),
                env_remove: Vec::new(),
            },
            Size { cols: 80, rows: 24 },
        )
        .expect("spawn");
        let pid = session.pid().expect("pid");
        let start = Instant::now();
        while !std::fs::read_to_string(dir.path().join("F")).is_ok_and(|s| s.ends_with('\n')) {
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "child never started"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // Force the one remaining error path.
        session.pid = None;
        assert!(session.freeze().is_err());
        std::thread::sleep(Duration::from_secs(1));
        let signalled = dir.path().join("G").exists();
        let alive = process_exists(pid);
        // SAFETY: the child leads its own process group, which we spawned.
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
            libc::waitpid(pid, std::ptr::null_mut(), 0);
        }
        assert!(!signalled, "child was signalled by a failed freeze");
        assert!(alive, "child died after a failed freeze");
    }

    /// Prompt marks (OSC 133;A) and jumps.
    mod prompt {
        use super::*;

        /// The text of the viewport's top row.
        fn top_text(s: &Session) -> String {
            let screen = s.screen();
            let cols = screen.size.cols as usize;
            screen.cells[..cols]
                .iter()
                .map(|c| c.ch)
                .collect::<String>()
                .trim_end()
                .to_string()
        }

        fn offset(s: &Session) -> usize {
            s.screen().display_offset
        }

        /// Three prompts with output between them: P1, 100 lines, P2, 50 lines, P3 (waiting).
        const THREE_PROMPTS: &str = r"printf '\033]133;A\007P1\n'; seq 1 100; printf '\033]133;A\007P2\n'; seq 1 50; printf '\033]133;A;aid=22nd\007P3 '; read -r x; seq 1 10; read -r x";

        #[test]
        fn prompt_marks_survive_scrolling() {
            let s = sh(THREE_PROMPTS);
            wait_until("three marks", || s.prompt_lines().len() == 3);
            // P1 on row 0, P2 on 101, P3 on 152 (the cursor's row): 129 rows scrolled.
            assert_eq!(s.prompt_lines(), vec![-129, -28, 23]);
            let before = s.scrolled_rows();
            s.write(b"\n").unwrap();
            wait_until("more output", || s.scrolled_rows() >= before + 11);
            assert_eq!(s.prompt_lines(), vec![-140, -39, 12]);
        }

        #[test]
        fn jump_prev_then_next() {
            let s = sh(THREE_PROMPTS);
            wait_until("three marks", || s.prompt_lines().len() == 3);
            // P3 is on the live screen, by the cursor: the previous prompt is P2.
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P2");
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P1");
            assert!(!s.jump_prompt(-1), "nothing above P1");
            assert_eq!(top_text(&s), "P1");
            assert!(s.jump_prompt(1));
            assert_eq!(top_text(&s), "P2");
            // P3 is on the live screen: the jump ends there.
            assert!(s.jump_prompt(1));
            assert_eq!(offset(&s), 0);
            assert!(!s.jump_prompt(1), "nothing below the live screen");
            assert!(!s.jump_prompt(0));
        }

        #[test]
        fn no_marks_returns_false() {
            let s = sh("seq 1 100; read -r x");
            wait_until("output", || s.scrolled_rows() >= 77);
            assert!(!s.jump_prompt(-1));
            assert!(!s.jump_prompt(1));
            assert_eq!(offset(&s), 0);
            assert!(s.prompt_lines().is_empty());
        }

        fn size(rows: u16) -> Size {
            Size { cols: 80, rows }
        }

        /// A shorter screen pushes rows into history (the cursor is at the bottom): marks keep
        /// their rows, and jumps still land on them.
        #[test]
        fn resize_shrink_then_jump() {
            let s = sh(THREE_PROMPTS);
            wait_until("three marks", || s.prompt_lines().len() == 3);
            s.resize(size(10)).unwrap();
            assert_eq!(s.prompt_lines(), vec![-143, -42, 9]);
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P2");
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P1");
            assert!(s.jump_prompt(1));
            assert_eq!(top_text(&s), "P2");
        }

        /// A taller screen pulls rows back from history.
        #[test]
        fn resize_grow_then_jump() {
            let s = sh(THREE_PROMPTS);
            wait_until("three marks", || s.prompt_lines().len() == 3);
            s.resize(size(40)).unwrap();
            assert_eq!(s.prompt_lines(), vec![-113, -12, 39]);
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P2");
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P1");
        }

        #[test]
        fn repeated_resizes_do_not_drift() {
            let s = sh(THREE_PROMPTS);
            wait_until("three marks", || s.prompt_lines().len() == 3);
            for _ in 0..5 {
                s.resize(size(10)).unwrap();
                s.resize(size(37)).unwrap();
                s.resize(size(3)).unwrap();
                s.resize(size(24)).unwrap();
            }
            assert_eq!(s.prompt_lines(), vec![-129, -28, 23]);
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P2");
        }

        /// A shell redraws its prompt (and sends 133;A again) after a resize: the earlier marks
        /// stay.
        #[test]
        fn resize_and_resent_mark_keep_earlier_marks() {
            let s = sh(
                r"stty -echo; printf '\033]133;A\007P1\n'; seq 1 100; printf '\033]133;A\007P2\n'; seq 1 50; printf '\033]133;A\007P3 '; while read -r x; do printf '\r\033]133;A\007P3b '; done",
            );
            wait_until("three marks", || s.prompt_lines().len() == 3);
            s.resize(size(5)).unwrap();
            s.write(b"\n").unwrap();
            wait_until("the redrawn prompt", || {
                s.screen()
                    .cells
                    .iter()
                    .map(|c| c.ch)
                    .collect::<String>()
                    .contains("P3b")
            });
            assert_eq!(s.prompt_lines(), vec![-148, -47, 4]);
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P2");
        }

        /// Three prompts (as [`THREE_PROMPTS`], no echo), then each line of input: enter the
        /// alternate screen, leave it.
        const ALT_AFTER_PROMPTS: &str = r"stty -echo; printf '\033]133;A\007P1\n'; seq 1 100; printf '\033]133;A\007P2\n'; seq 1 50; printf '\033]133;A\007P3 '; read -r x; printf '\033[?1049hALT'; read -r x; printf '\033[?1049l'; read -r x";

        /// Start [`ALT_AFTER_PROMPTS`], go to the alternate screen, resize to `rows` there and
        /// come back.
        fn resize_in_alt(rows: u16, marks: usize) -> Session {
            let s = sh(ALT_AFTER_PROMPTS);
            wait_until("the marks", || s.prompt_lines().len() == marks);
            s.write(b"\n").unwrap();
            wait_until("the alternate screen", || s.screen().alt_screen);
            s.resize(size(rows)).unwrap();
            s.write(b"\n").unwrap();
            wait_until("the primary screen", || !s.screen().alt_screen);
            s
        }

        /// A shorter screen while the alternate screen is up pushes the hidden primary
        /// screen's rows into history: counted on leaving it.
        #[test]
        fn alt_screen_shrink_then_exit_then_jump() {
            let s = resize_in_alt(10, 3);
            assert_eq!(s.prompt_lines(), vec![-143, -42, 9]);
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P2");
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P1");
        }

        #[test]
        fn alt_screen_grow_then_exit_then_jump() {
            let s = resize_in_alt(40, 3);
            assert_eq!(s.prompt_lines(), vec![-113, -12, 39]);
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P2");
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P1");
        }

        /// With the scrollback full, how many rows a resize on the alternate screen pushed is
        /// unknown: the marks are dropped rather than left on the wrong rows.
        #[test]
        fn alt_screen_resize_with_full_scrollback_clears_marks() {
            with_scrollback_64(
                "alt_screen_resize_with_full_scrollback_clears_marks",
                || {
                    // P1 is already out of the 64-row scrollback.
                    let s = resize_in_alt(10, 2);
                    assert!(s.prompt_lines().is_empty(), "{:?}", s.prompt_lines());
                    assert!(!s.jump_prompt(-1));
                    assert_eq!(offset(&s), 0);
                },
            );
        }

        /// The alternate screen alone (no resize) keeps the marks, also with the scrollback full.
        #[test]
        fn alt_screen_without_resize_keeps_marks() {
            with_scrollback_64("alt_screen_without_resize_keeps_marks", || {
                let s = sh(ALT_AFTER_PROMPTS);
                wait_until("the marks", || s.prompt_lines().len() == 2);
                s.write(b"\n").unwrap();
                wait_until("the alternate screen", || s.screen().alt_screen);
                s.write(b"\n").unwrap();
                wait_until("the primary screen", || !s.screen().alt_screen);
                assert_eq!(s.prompt_lines(), vec![-28, 23]);
                assert!(s.jump_prompt(-1));
                assert_eq!(top_text(&s), "P2");
            });
        }

        /// The scrollback size is read once per process: `body` runs in a child test process
        /// (the test `name` run again) with `TWENTY2ND_SCROLLBACK_LINES=64`. On alacritty:
        /// these tests need a history trimmed to exactly 64 rows, and alacritty's uncounted
        /// resize on the alternate screen; Ghostty trims whole pages.
        fn with_scrollback_64(name: &str, body: fn()) {
            const CHILD: &str = "TWENTY2ND_TEST_SCROLLBACK_64_CHILD";
            if std::env::var_os(CHILD).is_some() {
                return body();
            }
            let path = module_path!().split_once("::").map_or("", |(_, p)| p);
            let name = format!("{path}::{name}");
            let out = std::process::Command::new(std::env::current_exe().expect("test exe"))
                .args([name.as_str(), "--exact", "--nocapture", "--test-threads=1"])
                .env(CHILD, "1")
                .env("TWENTY2ND_SCROLLBACK_LINES", "64")
                .env("TWENTY2ND_ENGINE", "alacritty")
                .output()
                .expect("run the child test");
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && stdout.contains("1 passed"),
                "{stdout}\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }

        #[test]
        fn marks_trimmed_with_scrollback() {
            with_scrollback_64(
                "marks_trimmed_with_scrollback",
                marks_trimmed_with_scrollback_child,
            );
        }

        fn marks_trimmed_with_scrollback_child() {
            assert_eq!(crate::scrollback_lines(), 64);
            // P1 on row 0, P2 on 101, P3 on 142: 119 rows scrolled, 64 kept, so rows from 55 on.
            let s = sh(
                r"printf '\033]133;A\007P1\n'; seq 1 100; printf '\033]133;A\007P2\n'; seq 1 40; printf '\033]133;A\007P3 '; read -r x",
            );
            wait_until("P3", || s.prompt_lines().last() == Some(&23));
            assert_eq!(s.history_size(), 64);
            assert_eq!(s.prompt_lines(), vec![-18, 23]);
            assert!(s.jump_prompt(-1));
            assert_eq!(top_text(&s), "P2");
            assert!(!s.jump_prompt(-1), "P1 left the scrollback");
        }
    }
}

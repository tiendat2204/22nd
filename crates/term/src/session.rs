//! A child process on a PTY, parsed into an alacritty `Term`.

use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::term::Term;
use alacritty_terminal::vte::ansi::{Processor, Rgb as VteRgb};
use anyhow::Context;
use portable_pty::{native_pty_system, Child, CommandBuilder, PtySize};
use serde::{Deserialize, Serialize};

use crate::screen::{self, Screen, Size};
use crate::search::{self, Match, SearchOpts};
use crate::state;

/// What to run inside the PTY.
///
/// `Debug` is redacted so it is safe to log: program basename, argument count and env keys
/// only (argv and env values may hold credentials).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Extra variables set on top of the inherited environment.
    pub env: Vec<(String, String)>,
    /// Inherited variables to drop before `env` is applied.
    pub env_remove: Vec<String>,
}

/// Variables that identify the terminal 22nd was launched from (or a Claude Code session
/// around it); left in place they would make programs think they run there.
const FOREIGN_TERMINAL_VARS: &[&str] = &[
    "TERM_PROGRAM_VERSION",
    "LC_TERMINAL",
    "LC_TERMINAL_VERSION",
    "ITERM_SESSION_ID",
    "ITERM_PROFILE",
    "TERM_SESSION_ID",
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
];

impl std::fmt::Debug for CommandSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let program = std::path::Path::new(&self.program)
            .file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default();
        let env_keys: Vec<&str> = self.env.iter().map(|(k, _)| k.as_str()).collect();
        f.debug_struct("CommandSpec")
            .field("program", &program)
            .field("args", &self.args.len())
            .field("env_keys", &env_keys)
            .field("env_remove", &self.env_remove)
            .finish_non_exhaustive()
    }
}

impl CommandSpec {
    /// The user's login shell (`$SHELL -l`, falling back to `/bin/zsh`).
    pub fn login_shell() -> Self {
        let program = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/zsh".to_owned());
        Self {
            program,
            args: vec!["-l".to_owned()],
            cwd: None,
            env: Vec::new(),
            env_remove: FOREIGN_TERMINAL_VARS
                .iter()
                .map(|v| (*v).to_owned())
                .collect(),
        }
    }
}

/// How a session's child ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exit {
    /// Exit code; `None` when unknown (e.g. a session adopted from another daemon, which is not
    /// the child's parent).
    pub code: Option<i32>,
}

/// Terminal events forwarded to the hook set with [`Session::set_event_hook`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermEvent {
    Bell,
    Title(String),
    ResetTitle,
}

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
    pub exit: Option<Exit>,
    /// [`Session::leader_group_owned`] at freeze time. Once false it stays false in the
    /// adopter: the pgid may by then name an unrelated group.
    pub leader_group_owned: bool,
}

type Wakeup = Box<dyn Fn() + Send + Sync>;
type EventHook = Box<dyn Fn(TermEvent) + Send + Sync>;

/// Raw PTY chunks buffered between the reader and the parser.
const READ_QUEUE_CHUNKS: usize = 4;

/// How long `freeze` lets the writer finish queued input before cutting it off.
const WRITER_DRAIN: Duration = Duration::from_millis(500);

/// Grace period between SIGHUP and SIGKILL when an adopted session is dropped.
const ADOPTED_KILL_GRACE: Duration = Duration::from_millis(200);

/// Commands for the writer thread.
enum WriterMsg {
    Bytes(Vec<u8>),
    /// Finish: everything queued before this has been written.
    Stop,
}

/// Forwards bytes the terminal wants written back to the PTY (e.g. device-attribute replies)
/// to the writer thread. Sending never blocks, so it is safe under the `Term` lock.
///
/// Bell and title changes are recorded and passed to the event hook; the hook runs under the
/// `Term` lock and must not block.
#[derive(Clone)]
pub(crate) struct EventProxy {
    input: Sender<WriterMsg>,
    title: Arc<Mutex<Option<String>>>,
    hook: Arc<Mutex<Option<EventHook>>>,
}

impl EventProxy {
    fn emit(&self, event: TermEvent) {
        if let Some(f) = lock(&self.hook).as_ref() {
            f(event);
        }
    }
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let reply = match event {
            Event::Bell => return self.emit(TermEvent::Bell),
            Event::Title(title) => {
                *lock(&self.title) = Some(title.clone());
                return self.emit(TermEvent::Title(title));
            }
            Event::ResetTitle => {
                *lock(&self.title) = None;
                return self.emit(TermEvent::ResetTitle);
            }
            Event::PtyWrite(text) => text,
            Event::ColorRequest(index, format) => {
                let c = screen::default_color(index);
                format(VteRgb {
                    r: c.0,
                    g: c.1,
                    b: c.2,
                })
            }
            _ => return,
        };
        let _ = self.input.send(WriterMsg::Bytes(reply.into_bytes()));
    }
}

/// Smallest grid we run: 2 columns so a wide character always has room for its spacer.
/// Also caps the grid at `state::MAX_COLS` columns and `state::MAX_CELLS` cells (dropping rows,
/// never below 1), so the PTY and the `Term` always get the same, bounded size.
fn normalize(s: Size) -> Size {
    let cols = s.cols.clamp(2, state::MAX_COLS as u16);
    let max_rows = (state::MAX_CELLS / cols as usize).max(1);
    Size {
        cols,
        rows: (s.rows as usize).clamp(1, max_rows) as u16,
    }
}

/// Grid dimensions for `Term`; built only from a normalized `Size`.
pub(crate) struct Dims {
    pub(crate) cols: usize,
    pub(crate) rows: usize,
}

impl Dimensions for Dims {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

impl From<Size> for Dims {
    fn from(s: Size) -> Self {
        Dims {
            cols: s.cols as usize,
            rows: s.rows as usize,
        }
    }
}

/// Lock ignoring poisoning: a panicked reader must not take the UI down with it.
fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn spawn_thread(name: &str, f: impl FnOnce() + Send + 'static) -> anyhow::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(f)
        .with_context(|| format!("spawn {name} thread"))
}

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
/// `22nd-pty-parser` feeds the output into the `Term` (and times out synchronized updates),
/// `22nd-pty-writer` owns all PTY writes. All three use their own `dup` of the master.
///
/// A session is either spawned (its child is ours: exit codes are known) or adopted from a
/// [`Frozen`] one handed over by another process (the child is not ours: exit code unknown).
pub struct Session {
    term: Arc<Mutex<Term<EventProxy>>>,
    /// Rows ever scrolled into history (updated under the `term` lock by the parser; starts at
    /// the history size, so adopted sessions start where their scrollback is).
    scrolled: Arc<AtomicU64>,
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
}

/// Everything a session needs besides its PTY master and child.
struct Parts {
    term: Arc<Mutex<Term<EventProxy>>>,
    input: Sender<WriterMsg>,
    input_rx: Receiver<WriterMsg>,
    title: Arc<Mutex<Option<String>>>,
    hook: Arc<Mutex<Option<EventHook>>>,
}

impl Parts {
    /// Builds the terminal through `make_term`, which receives the event proxy.
    fn new(
        make_term: impl FnOnce(EventProxy) -> anyhow::Result<(Term<EventProxy>, Option<String>)>,
    ) -> anyhow::Result<Parts> {
        let (input, input_rx) = mpsc::channel::<WriterMsg>();
        let title: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let hook: Arc<Mutex<Option<EventHook>>> = Arc::new(Mutex::new(None));
        let (term, restored_title) = make_term(EventProxy {
            input: input.clone(),
            title: Arc::clone(&title),
            hook: Arc::clone(&hook),
        })?;
        *lock(&title) = restored_title;
        Ok(Parts {
            term: Arc::new(Mutex::new(term)),
            input,
            input_rx,
            title,
            hook,
        })
    }
}

impl Session {
    /// Spawn `cmd` on a new PTY of `size` (clamped to at least 2x1) and start reading its output.
    pub fn spawn(cmd: CommandSpec, size: Size) -> anyhow::Result<Session> {
        let size = normalize(size);
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: size.rows,
                cols: size.cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("open pty")?;

        let mut builder = CommandBuilder::new(&cmd.program);
        builder.args(&cmd.args);
        if let Some(cwd) = &cmd.cwd {
            builder.cwd(cwd);
        }
        for k in &cmd.env_remove {
            builder.env_remove(k);
        }
        builder.env("TERM", "xterm-256color");
        builder.env("TERM_PROGRAM", "22nd");
        builder.env("COLORTERM", "truecolor");
        let lang = std::env::var("LANG")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "en_US.UTF-8".to_owned());
        builder.env("LANG", lang);
        for (k, v) in &cmd.env {
            builder.env(k, v);
        }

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

        let parts = Parts::new(|proxy| {
            Ok((
                Term::new(crate::term_config(), &Dims::from(size), proxy),
                None,
            ))
        })?;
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
        // Encoding in-memory grids cannot realistically fail; if it ever does, hand over a
        // blank screen rather than lose (and kill) the child.
        let state = state::export(&mut lock(&self.term), title.as_deref()).unwrap_or_default();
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
    /// An empty `state` starts a blank terminal of the PTY's current size. A state that cannot
    /// be restored (other version or alacritty build, corrupt bytes) does the same: the child
    /// is kept and the reason is available from [`Session::state_restore_error`].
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
            exit,
            leader_group_owned,
        } = frozen;
        let blank = |fd: BorrowedFd<'_>| {
            let size = normalize(get_winsize(fd).unwrap_or(Size { cols: 80, rows: 24 }));
            Parts::new(|proxy| {
                Ok((
                    Term::new(crate::term_config(), &Dims::from(size), proxy),
                    None,
                ))
            })
        };
        let mut restore_error = None;
        let parts = if state.is_empty() {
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
            match try_reap(pid) {
                Reap::Running => session.own_child = true,
                Reap::Exited(exit) => *lock(&session.exit) = Some(exit),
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
        let scrolled = Arc::new(AtomicU64::new(
            lock(&parts.term).grid().history_size() as u64
        ));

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
        let parser = spawn_thread("22nd-pty-parser", {
            let term = Arc::clone(&parts.term);
            let wakeup = Arc::clone(&wakeup);
            let scrolled = Arc::clone(&scrolled);
            move || parse_loop(chunk_rx, term, wakeup, scrolled)
        })
        .inspect_err(|_| {
            read_stop.signal();
            stop_writer();
        })?;

        Ok(Session {
            term: parts.term,
            scrolled,
            master: Some(master),
            input: parts.input,
            child: Mutex::new(child),
            pid,
            adopted: false,
            own_child: false,
            leader_group_kept: AtomicBool::new(exit.is_none() || pid.is_some_and(group_exists)),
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
        lock(&self.term).resize(Dims::from(size));
        set_winsize(self.master_fd(), size).context("resize pty")?;
        Ok(())
    }

    /// Snapshot of the visible viewport.
    pub fn screen(&self) -> Screen {
        screen::snapshot(&lock(&self.term))
    }

    /// Scroll the viewport through history; positive moves up (older output).
    pub fn scroll(&self, lines: i32) {
        lock(&self.term).scroll_display(Scroll::Delta(lines));
    }

    /// Search the visible screen and scrollback; see [`crate::search`].
    pub fn search(&self, query: &str, opts: SearchOpts) -> Vec<Match> {
        search::search_term(&self.term, query, opts)
    }

    /// [`search`](Self::search) that asks `cancelled` before every chunk (`None` once it says
    /// yes). Also returns the base the match lines are relative to: the rows ever scrolled
    /// into history, sampled with the first chunk, so `line + base` is a position that output
    /// does not move, also once the scrollback is full (see [`search::advance_counted`]).
    pub fn search_until(
        &self,
        query: &str,
        opts: SearchOpts,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<(Vec<Match>, u64)> {
        search::search_term_until(&self.term, Some(&self.scrolled), query, opts, cancelled)
    }

    /// Rows ever scrolled into history (wraps like the `history` of a search result): it grows
    /// with output also once the scrollback is full, unlike [`history_size`](Self::history_size).
    pub fn scrolled_rows(&self) -> u64 {
        self.scrolled.load(Ordering::SeqCst)
    }

    /// Rows of scrollback above the live screen (capped at the scrollback size; anchor a
    /// match with the base [`search_until`](Self::search_until) returns instead).
    pub fn history_size(&self) -> usize {
        lock(&self.term).grid().history_size()
    }

    /// Scroll so the absolute `line` (negative = history) is visible, centred when it was not.
    pub fn scroll_to(&self, line: i32) {
        search::scroll_term_to(&mut lock(&self.term), line);
    }

    /// How the child ended, once it has exited. For an adopted session the code is `None`:
    /// it is reported once the PTY hangs up or the pid is gone.
    pub fn exited(&self) -> Option<Exit> {
        let mut exit = lock(&self.exit);
        let was_running = exit.is_none();
        if exit.is_none() {
            if let Some(child) = lock(&self.child).as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    *exit = Some(Exit {
                        code: Some(status.exit_code() as i32),
                    });
                }
            } else if let Some(pid) = self.pid.filter(|_| self.own_child) {
                match try_reap(pid) {
                    Reap::Running => {}
                    Reap::Exited(e) => *exit = Some(e),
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

    /// Called for bell and title changes. Runs on the parser thread under the `Term` lock: it
    /// must not block and must not call back into this session.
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
        let bytes = match msg {
            WriterMsg::Bytes(b) => b,
            WriterMsg::Stop => return,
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

fn parse_loop(
    chunks: Receiver<Vec<u8>>,
    term: Arc<Mutex<Term<EventProxy>>>,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
    scrolled: Arc<AtomicU64>,
) {
    // Pieces no larger than the scrollback, so each one's scrolled rows can be counted.
    let piece = crate::scrollback_lines().clamp(64, 4096);
    let mut parser: Processor = Processor::new();
    let notify = || {
        if let Some(f) = lock(&wakeup).as_ref() {
            f();
        }
    };
    loop {
        // A synchronized update (CSI ?2026h) is buffered by the parser until it ends or its
        // deadline passes; we must enforce the deadline ourselves.
        let next = match parser.sync_timeout().sync_timeout() {
            Some(deadline) => {
                let now = Instant::now();
                if now >= deadline {
                    Err(RecvTimeoutError::Timeout)
                } else {
                    chunks.recv_timeout(deadline - now)
                }
            }
            None => chunks.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(chunk) => {
                search::advance_counted(&mut parser, &mut lock(&term), &chunk, &scrolled, piece)
            }
            Err(RecvTimeoutError::Timeout) => {
                search::count_scrolled(&mut lock(&term), &scrolled, |t| parser.stop_sync(t))
            }
            Err(RecvTimeoutError::Disconnected) => {
                if parser.sync_timeout().sync_timeout().is_some() {
                    search::count_scrolled(&mut lock(&term), &scrolled, |t| parser.stop_sync(t));
                }
                notify();
                return;
            }
        }
        notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

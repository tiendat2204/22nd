//! A child process on a PTY, parsed by a [`TermEngine`].
//!
//! The platform-neutral pieces live here; the PTY and process handling is in `unix`, and on
//! Windows in the port session (`crate::port`) over ConPTY.

#[cfg(any(unix, test))]
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::Context;
use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};

use crate::engine::TermEngine;
#[cfg(any(unix, test))]
use crate::osc::{OscScanner, ScanEvent, ShellMark, ShellState};
#[cfg(any(unix, test))]
use crate::program::{ProgramView, Records, Report, TermNotice, QUERY_REPLY};
use crate::screen::Size;
#[cfg(any(unix, test))]
use crate::search;
use crate::state;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::{Frozen, Session};

/// A child on a ConPTY pseudoconsole, inside its own Job Object (see `crate::port`).
#[cfg(windows)]
pub type Session = crate::port::PortSession<crate::port::conpty::ConPtyPort>;

#[cfg(windows)]
impl crate::port::PortSession<crate::port::conpty::ConPtyPort> {
    /// Spawn `cmd` on a new pseudoconsole of `size` (clamped to at least 2x1), inside a new Job
    /// Object, and start reading its output.
    pub fn spawn(cmd: CommandSpec, size: Size) -> anyhow::Result<Session> {
        let size = normalize(size);
        let port = crate::port::conpty::ConPtyPort::spawn(&cmd, size)?;
        crate::port::PortSession::start(port, size)
    }
}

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
pub(crate) const FOREIGN_TERMINAL_VARS: &[&str] = &[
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

    /// The platform's default interactive shell: [`CommandSpec::login_shell`] on Unix.
    #[cfg(unix)]
    pub fn default_shell() -> Self {
        Self::login_shell()
    }

    /// The platform's default interactive shell: on Windows pwsh, else Windows PowerShell (both
    /// with the 22nd integration script), else cmd; see [`crate::shell::windows_shell_spec`].
    #[cfg(windows)]
    pub fn default_shell() -> Self {
        crate::shell::current_windows_shell_spec()
    }
}

/// The child's command line, cwd and environment: the inherited environment minus
/// `env_remove`, then `TERM`, `TERM_PROGRAM`, `COLORTERM` and `LANG` (when given; Windows sets
/// none, ConPTY is UTF-16 inside), then the spec's own `env`, which wins.
pub(crate) fn command_builder(cmd: &CommandSpec, lang: Option<&str>) -> CommandBuilder {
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
    if let Some(lang) = lang {
        builder.env("LANG", lang);
    }
    for (k, v) in &cmd.env {
        builder.env(k, v);
    }
    builder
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

pub(crate) type Wakeup = Box<dyn Fn() + Send + Sync>;
pub(crate) type EventHook = Box<dyn Fn(TermEvent) + Send + Sync>;

/// Commands for the writer thread.
pub(crate) enum WriterMsg {
    /// Input (from the user or the app): never dropped.
    Bytes(Vec<u8>),
    /// A reply the terminal generated itself (device reports, colour queries, the 7501
    /// feature reply); see [`ReplyQueue`].
    Reply(Reply),
    /// Finish: everything queued before this has been written.
    Stop,
}

impl WriterMsg {
    /// The bytes to write; `None` for [`Stop`](WriterMsg::Stop).
    pub(crate) fn bytes(&self) -> Option<&[u8]> {
        match self {
            WriterMsg::Bytes(b) => Some(b),
            WriterMsg::Reply(r) => Some(&r.bytes),
            WriterMsg::Stop => None,
        }
    }
}

/// Self-generated reply bytes allowed to wait for the writer at once. A program that keeps
/// asking (device reports, the 7501 feature query) and never reads its input gets no more
/// replies past this, so the writer queue cannot grow without bound.
pub(crate) const MAX_PENDING_REPLY_BYTES: usize = 64 * 1024;

/// One queued reply; counted in its queue's pending bytes until dropped (written, or dropped
/// with the writer's queue).
pub(crate) struct Reply {
    bytes: Vec<u8>,
    pending: Arc<AtomicUsize>,
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.pending.fetch_sub(self.bytes.len(), Ordering::AcqRel);
    }
}

/// Sends replies the terminal generates to the writer, at most [`MAX_PENDING_REPLY_BYTES`]
/// waiting at once (the rest are dropped). User input never counts against it.
#[derive(Clone)]
pub(crate) struct ReplyQueue {
    input: Sender<WriterMsg>,
    pending: Arc<AtomicUsize>,
}

impl ReplyQueue {
    pub(crate) fn new(input: Sender<WriterMsg>) -> ReplyQueue {
        ReplyQueue {
            input,
            pending: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Queue `bytes`; `false` when dropped (over the cap, or the writer is gone). Never
    /// blocks, so it is safe under the `Term` lock.
    pub(crate) fn send(&self, bytes: Vec<u8>) -> bool {
        let len = bytes.len();
        if self.pending.load(Ordering::Acquire).saturating_add(len) > MAX_PENDING_REPLY_BYTES {
            return false;
        }
        self.pending.fetch_add(len, Ordering::AcqRel);
        let reply = Reply {
            bytes,
            pending: Arc::clone(&self.pending),
        };
        // On failure the reply comes back inside the error and is dropped, uncounting it.
        self.input.send(WriterMsg::Reply(reply)).is_ok()
    }
}

/// Forwards bytes the terminal wants written back to the PTY (e.g. device-attribute replies)
/// to the writer thread. Sending never blocks, so it is safe under the `Term` lock.
///
/// Bell and title changes are recorded and passed to the event hook; the hook runs under the
/// `Term` lock and must not block.
#[derive(Clone)]
pub(crate) struct EventProxy {
    replies: ReplyQueue,
    title: Arc<Mutex<Option<String>>>,
    hook: Arc<Mutex<Option<EventHook>>>,
}

impl EventProxy {
    fn emit(&self, event: TermEvent) {
        if let Some(f) = lock(&self.hook).as_ref() {
            f(event);
        }
    }

    /// The terminal rang its bell.
    pub(crate) fn bell(&self) {
        self.emit(TermEvent::Bell);
    }

    /// The program set the title (`None`: reset it).
    pub(crate) fn set_title(&self, title: Option<String>) {
        *lock(&self.title) = title.clone();
        self.emit(match title {
            Some(title) => TermEvent::Title(title),
            None => TermEvent::ResetTitle,
        });
    }

    /// Queue a reply the terminal generated for the PTY (bounded, see [`ReplyQueue`]).
    pub(crate) fn pty_write(&self, bytes: Vec<u8>) {
        self.replies.send(bytes);
    }
}

/// Smallest grid we run: 2 columns so a wide character always has room for its spacer.
/// Also caps the grid at `state::MAX_COLS` columns and `state::MAX_CELLS` cells (dropping rows,
/// never below 1), so the PTY and the engine always get the same, bounded size.
pub(crate) fn normalize(s: Size) -> Size {
    let cols = s.cols.clamp(2, state::MAX_COLS as u16);
    let max_rows = (state::MAX_CELLS / cols as usize).max(1);
    Size {
        cols,
        rows: (s.rows as usize).clamp(1, max_rows) as u16,
    }
}

/// Lock ignoring poisoning: a panicked reader must not take the UI down with it.
pub(crate) fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn spawn_thread(
    name: &str,
    f: impl FnOnce() + Send + 'static,
) -> anyhow::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(f)
        .with_context(|| format!("spawn {name} thread"))
}

/// Everything a session needs besides its PTY master and child.
pub(crate) struct Parts {
    pub(crate) term: Arc<Mutex<Box<dyn TermEngine>>>,
    pub(crate) input: Sender<WriterMsg>,
    pub(crate) input_rx: Receiver<WriterMsg>,
    /// The terminal's own replies (shared with its event proxy).
    #[cfg(unix)]
    pub(crate) replies: ReplyQueue,
    pub(crate) title: Arc<Mutex<Option<String>>>,
    pub(crate) hook: Arc<Mutex<Option<EventHook>>>,
}

impl Parts {
    /// Builds the engine through `make_term`, which receives the event proxy (and also returns
    /// the restored title, if any).
    pub(crate) fn new(
        make_term: impl FnOnce(EventProxy) -> anyhow::Result<(Box<dyn TermEngine>, Option<String>)>,
    ) -> anyhow::Result<Parts> {
        let (input, input_rx) = mpsc::channel::<WriterMsg>();
        let title: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let hook: Arc<Mutex<Option<EventHook>>> = Arc::new(Mutex::new(None));
        let replies = ReplyQueue::new(input.clone());
        let (term, restored_title) = make_term(EventProxy {
            replies: replies.clone(),
            title: Arc::clone(&title),
            hook: Arc::clone(&hook),
        })?;
        *lock(&title) = restored_title;
        Ok(Parts {
            term: Arc::new(Mutex::new(term)),
            input,
            input_rx,
            #[cfg(unix)]
            replies,
            title,
            hook,
        })
    }
}

/// What the parse loop shows a chunk of output to, besides the engine.
pub(crate) trait Scan {
    type Event;
    /// Find the events in `chunk`, each with the offset just past its last byte in `chunk`
    /// (ascending). Runs before the engine sees the chunk, outside the engine lock.
    fn scan(&mut self, chunk: &[u8], out: &mut Vec<(usize, Self::Event)>);
    /// Apply one event. The engine has parsed every byte of the chunk before the event's
    /// offset and none after it; runs under the engine lock, so it must not block.
    fn apply(&mut self, event: Self::Event, engine: &dyn TermEngine);
    /// Every byte so far was written to the engine (the end of a chunk, or a hold released
    /// at its deadline or when output ended); some may still be held unparsed (see
    /// [`TermEngine::holds_unparsed`]). Runs under the engine lock, so it must not block.
    fn written(&mut self, _engine: &dyn TermEngine) {}
    /// The chunk was parsed whole (before the wakeup runs).
    fn chunk_done(&mut self) {}
    /// Output ended (all of it parsed; before the last wakeup).
    fn ended(&mut self) {}
}

/// A [`Scan`] that only looks at each chunk before it is parsed, with no events.
#[cfg(any(windows, test))]
pub(crate) struct PreScan<F>(pub(crate) F);

#[cfg(any(windows, test))]
impl<F: FnMut(&[u8])> Scan for PreScan<F> {
    type Event = ();
    fn scan(&mut self, chunk: &[u8], _: &mut Vec<(usize, ())>) {
        (self.0)(chunk)
    }
    fn apply(&mut self, _: (), _: &dyn TermEngine) {}
}

/// The longest the wakeup waits while output arrives held: a flood of synchronized updates
/// whose holds never line up with a chunk still shows at this pace.
pub(crate) const MAX_HELD_WAKEUP: Duration = Duration::from_millis(150);

/// Feeds `chunks` into the engine `term`, showing each one to `scan` first: the engine parses a
/// chunk up to each event's offset, then the event is applied, so it sees the screen as the
/// program left it at that point. The wakeup runs after every chunk, so derived state is
/// current then, except for a chunk that only added to one synchronized update (DEC 2026),
/// held from its start to its end: nothing new can be shown, so clients are not woken for it.
/// A chunk that released a frame (the hold ended, or one hold ended and the next began, which
/// moves the deadline) wakes them, and so does the hold's deadline. As a safety net the wakeup
/// never waits longer than [`MAX_HELD_WAKEUP`] while output keeps arriving.
pub(crate) fn parse_loop_with<S: Scan>(
    chunks: Receiver<Vec<u8>>,
    term: Arc<Mutex<Box<dyn TermEngine>>>,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
    mut scan: S,
) {
    let mut events = Vec::new();
    let last_wake = std::cell::Cell::new(Instant::now());
    let notify = || {
        last_wake.set(Instant::now());
        if let Some(f) = lock(&wakeup).as_ref() {
            f();
        }
    };
    // The active hold's deadline, as of the end of the last chunk (or release).
    let mut deadline = lock(&term).sync_deadline();
    loop {
        // The engine holds a synchronized update back until it ends or its deadline passes;
        // we must enforce the deadline ourselves.
        let next = match deadline {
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
        let wake = match next {
            Ok(chunk) => {
                let before = deadline;
                scan.scan(&chunk, &mut events);
                let mut engine = lock(&term);
                let mut done = 0;
                for (end, event) in events.drain(..) {
                    let end = end.clamp(done, chunk.len());
                    write_split(&mut **engine, &mut scan, &chunk[done..end]);
                    done = end;
                    scan.apply(event, &**engine);
                }
                write_split(&mut **engine, &mut scan, &chunk[done..]);
                scan.written(&**engine);
                deadline = engine.sync_deadline();
                drop(engine);
                scan.chunk_done();
                // A flood of tiny sequences must not pin a large buffer.
                if events.capacity() > 1024 {
                    events.shrink_to(1024);
                }
                let one_hold = before.is_some() && deadline == before;
                !one_hold || last_wake.get().elapsed() >= MAX_HELD_WAKEUP
            }
            Err(RecvTimeoutError::Timeout) => {
                let mut engine = lock(&term);
                engine.end_sync();
                scan.written(&**engine);
                deadline = engine.sync_deadline();
                true
            }
            Err(RecvTimeoutError::Disconnected) => {
                // Shows whatever a hold still held (nothing without one).
                let mut engine = lock(&term);
                engine.end_sync();
                scan.written(&**engine);
                drop(engine);
                scan.ended();
                notify();
                return;
            }
        };
        if wake {
            notify();
        }
    }
}

/// Write `bytes` to `engine`. While it holds output unparsed, they are cut just after the
/// `CSI ? 2026 l` that ends the hold (the exact bytes alacritty ends it at) and `scan` is told
/// there, so what it kept back for the hold sees the screen as the hold left it, before any
/// output that follows in the same read. An end cut across reads is not seen here (the next
/// event or the end of the read then comes first).
fn write_split<S: Scan>(engine: &mut dyn TermEngine, scan: &mut S, mut bytes: &[u8]) {
    const ESU: &[u8] = b"\x1b[?2026l";
    while engine.holds_unparsed() {
        let Some(at) = bytes.windows(ESU.len()).position(|w| w == ESU) else {
            break;
        };
        let (held, rest) = bytes.split_at(at + ESU.len());
        engine.write(held);
        scan.written(engine);
        bytes = rest;
    }
    engine.write(bytes);
}

/// Notices a session keeps until they are taken; when full, the oldest is dropped.
#[cfg(any(unix, test))]
pub(crate) const MAX_SESSION_NOTICES: usize = 8;

/// Prompt marks a session keeps; when full, the oldest is dropped.
#[cfg(any(unix, test))]
pub(crate) const MAX_PROMPTS: usize = 1000;

/// Where the shell's prompts started (OSC 133;A), as absolute rows (see
/// [`search::Viewport`]), ascending. Plain row numbers: nothing here refers to the engine's
/// grid, so marks survive output scrolling the screen and need no engine support.
#[cfg(any(unix, test))]
#[derive(Debug, Default)]
pub(crate) struct PromptMarks {
    rows: VecDeque<u64>,
    /// The [`Viewport::lost`](search::Viewport::lost) epoch the rows were taken in.
    lost: u64,
    /// A prompt started while the engine held output unparsed: recorded once the hold ends.
    held: bool,
}

#[cfg(any(unix, test))]
impl PromptMarks {
    /// A prompt started (OSC 133;A) with every byte before it written to `engine`: recorded
    /// at the cursor. While the engine holds output unparsed (alacritty in a synchronized
    /// update) the cursor is from before the hold, so the mark waits for
    /// [`settle_held`](Self::settle_held) after the hold ends (G31). An engine that parses
    /// held output at once (Ghostty) is exact here.
    pub(crate) fn prompt_start(&mut self, engine: &dyn TermEngine) {
        self.held = engine.holds_unparsed();
        if !self.held {
            if let Some(view) = search::viewport(engine) {
                self.record(&view);
            }
        }
    }

    /// Record a prompt [`prompt_start`](Self::prompt_start) kept back, once `engine` no
    /// longer holds output: at the cursor then (the end of the read the hold ended in, or the
    /// next event in it), as the shell left it after redrawing its prompt. Not on the
    /// alternate screen.
    pub(crate) fn settle_held(&mut self, engine: &dyn TermEngine) {
        if self.held && !engine.holds_unparsed() {
            self.held = false;
            if let Some(view) = search::viewport(engine) {
                self.record(&view);
            }
        }
    }

    /// A prompt started at the cursor of `view`. Marks at or below its row are dropped: the
    /// prompt was drawn again over them (a redrawn prompt, or a screen cleared without
    /// scrolling).
    pub(crate) fn record(&mut self, view: &search::Viewport) {
        self.trim(view);
        let row = view.cursor;
        while self.rows.back().is_some_and(|&r| r >= row) {
            self.rows.pop_back();
        }
        self.rows.push_back(row);
        if self.rows.len() > MAX_PROMPTS {
            self.rows.pop_front();
        }
    }

    /// Drop the marks no longer in `view`'s scrollback, and all of them when rows moved by an
    /// unknown amount since they were taken (they would name other rows).
    pub(crate) fn trim(&mut self, view: &search::Viewport) {
        if view.lost != self.lost {
            self.lost = view.lost;
            self.rows.clear();
        }
        let oldest = view.oldest();
        while self.rows.front().is_some_and(|&r| r < oldest) {
            self.rows.pop_front();
        }
    }

    pub(crate) fn clear(&mut self) {
        self.rows.clear();
        self.held = false;
    }

    #[cfg(test)]
    pub(crate) fn rows(&self) -> impl Iterator<Item = u64> + '_ {
        self.rows.iter().copied()
    }

    /// The scroll offset that puts the previous (`dir < 0`) or next (`dir > 0`) mark above or
    /// below the view's top at the top; `None` when there is no such mark or the view would
    /// not move. Marks on the live screen cannot be scrolled to the top: going back from the
    /// live screen skips them (the latest prompt above it is the first that moves the view),
    /// going forward onto one returns to the live screen.
    pub(crate) fn jump(&self, view: &search::Viewport, dir: i8) -> Option<u64> {
        let top = view.top();
        let row = match dir.signum() {
            -1 => self
                .rows
                .iter()
                .rev()
                .find(|&&r| r < top && r >= view.oldest()),
            1 => self.rows.iter().find(|&&r| r > top),
            _ => None,
        }?;
        let offset = view.offset_for(*row);
        (offset != view.offset).then_some(offset)
    }
}

/// What a session derives from the OSC sequences in its output: shell integration (OSC 7 /
/// 133), program records (OSC 7501 / 9;4) and notices (OSC 9 / 777). Everything here comes
/// from untrusted output: it is bounded (records by [`MAX_RECORDS`](crate::program::MAX_RECORDS),
/// notices by [`MAX_SESSION_NOTICES`]) and never logged.
#[cfg(any(unix, test))]
#[derive(Debug, Default)]
pub(crate) struct Tracked {
    pub(crate) shell: ShellState,
    records: Records,
    notices: VecDeque<TermNotice>,
    /// Orders record updates (see [`Records::apply`]).
    seq: u64,
    /// Bumped whenever `view` or the reported cwd changes.
    gen: u64,
    /// `records.view()` as of the last [`settle`](Self::settle).
    view: Option<ProgramView>,
    /// The cwd as of the last [`settle`](Self::settle).
    cwd: Option<String>,
    /// Records may have changed since the last settle.
    dirty: bool,
    /// The child exited: live records reported after that (output still in flight) end too.
    exited: bool,
    /// Where prompts started, recorded by the parse loop (it knows the cursor's row).
    pub(crate) marks: PromptMarks,
}

#[cfg(any(unix, test))]
impl Tracked {
    /// Apply one event; returns the bytes to write back to the program (only ever the fixed
    /// feature reply, and only for the feature query).
    pub(crate) fn apply(&mut self, event: ScanEvent) -> Option<&'static [u8]> {
        self.seq += 1;
        match event {
            ScanEvent::Shell(mark) => {
                if mark == ShellMark::PromptStart {
                    self.records.on_prompt();
                    self.dirty = true;
                }
                self.shell.apply(&mark);
            }
            ScanEvent::Program(Report::Query) => return Some(QUERY_REPLY),
            ScanEvent::Program(r) => {
                self.records.apply(r, self.seq);
                self.dirty = true;
            }
            ScanEvent::Progress(p) => {
                self.records.apply_progress94(p, self.seq);
                self.dirty = true;
            }
            ScanEvent::Notice(n) => {
                if self.notices.len() >= MAX_SESSION_NOTICES {
                    self.notices.pop_front();
                }
                self.notices.push_back(n);
            }
            ScanEvent::Reset => {
                self.records.reset();
                self.marks.clear();
                self.dirty = true;
            }
        }
        None
    }

    /// Fold the records into the view and bump the generation if it or the cwd changed.
    pub(crate) fn settle(&mut self) {
        if self.dirty {
            self.dirty = false;
            if self.exited {
                self.records.on_exit();
            }
            let view = self.records.view();
            if view != self.view {
                self.view = view;
                self.gen += 1;
            }
        }
        if self.shell.cwd != self.cwd {
            self.cwd.clone_from(&self.shell.cwd);
            self.gen += 1;
        }
    }

    /// The child exited: live records end, now and for any report still in flight.
    pub(crate) fn on_exit(&mut self) {
        self.exited = true;
        self.drop_live();
    }

    /// Live records end, as on exit (a foreground program ended without a prompt mark).
    /// Not sticky, unlike [`on_exit`](Self::on_exit): a live report the program wrote just
    /// before it ended, still in flight, brings its record back. Callers that act on a
    /// foreground change should do so after a quiet moment, or accept that.
    pub(crate) fn drop_live(&mut self) {
        self.records.on_exit();
        self.dirty = true;
        self.settle();
    }

    pub(crate) fn view(&self) -> Option<ProgramView> {
        self.view.clone()
    }

    pub(crate) fn gen(&self) -> u64 {
        self.gen
    }

    pub(crate) fn take_notices(&mut self) -> Vec<TermNotice> {
        self.notices.drain(..).collect()
    }
}

/// The [`Scan`] of a Unix session: OSC events folded into its [`Tracked`] state, the feature
/// reply queued for the writer.
#[cfg(any(unix, test))]
pub(crate) struct OscTracking {
    pub(crate) scanner: OscScanner,
    pub(crate) tracked: Arc<Mutex<Tracked>>,
    pub(crate) replies: ReplyQueue,
}

#[cfg(any(unix, test))]
impl Scan for OscTracking {
    type Event = ScanEvent;

    fn scan(&mut self, chunk: &[u8], out: &mut Vec<(usize, ScanEvent)>) {
        self.scanner.feed_events(chunk, out);
    }

    fn apply(&mut self, event: ScanEvent, engine: &dyn TermEngine) {
        let mut tracked = lock(&self.tracked);
        // A prompt kept back by a hold that ended before this event.
        tracked.marks.settle_held(engine);
        if event == ScanEvent::Shell(ShellMark::PromptStart) {
            // The engine has been written up to the mark: the cursor is where the prompt
            // starts, unless a hold keeps it back. Not on the alternate screen, whose rows are
            // not counted.
            tracked.marks.prompt_start(engine);
        }
        let reply = tracked.apply(event);
        drop(tracked);
        if let Some(reply) = reply {
            // After the replies the engine queued for the bytes before the query, and bounded
            // with them.
            self.replies.send(reply.to_vec());
        }
    }

    fn written(&mut self, engine: &dyn TermEngine) {
        lock(&self.tracked).marks.settle_held(engine);
    }

    fn chunk_done(&mut self) {
        lock(&self.tracked).settle();
    }

    fn ended(&mut self) {
        lock(&self.tracked).on_exit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{new_engine, EngineKind};
    use std::ffi::OsStr;

    fn spec() -> CommandSpec {
        CommandSpec {
            program: "prog".into(),
            args: vec!["-a".into(), "b c".into()],
            cwd: Some(PathBuf::from("/some/dir")),
            env: vec![
                ("TERM_PROGRAM".into(), "mine".into()),
                ("DROPPED_THEN_SET".into(), "kept".into()),
            ],
            env_remove: vec!["DROPPED_THEN_SET".into(), "HOME".into()],
        }
    }

    #[test]
    fn builder_sets_terminal_vars_then_the_spec_env() {
        let b = command_builder(&spec(), None);
        assert_eq!(b.get_argv(), &["prog", "-a", "b c"]);
        assert_eq!(
            b.get_cwd().map(|c| c.as_os_str()),
            Some(OsStr::new("/some/dir"))
        );
        assert_eq!(b.get_env("TERM"), Some(OsStr::new("xterm-256color")));
        assert_eq!(b.get_env("COLORTERM"), Some(OsStr::new("truecolor")));
        // The spec's env wins over ours, and is applied after `env_remove`.
        assert_eq!(b.get_env("TERM_PROGRAM"), Some(OsStr::new("mine")));
        assert_eq!(b.get_env("DROPPED_THEN_SET"), Some(OsStr::new("kept")));
        assert_eq!(b.get_env("HOME"), None);
        // No LANG of our own (Windows): whatever the base environment had is kept.
        assert_eq!(b.get_env("LANG"), std::env::var_os("LANG").as_deref());
    }

    /// Records where the cursor was when each event was applied.
    struct CursorAt {
        scanner: OscScanner,
        seen: Vec<(ScanEvent, usize)>,
    }

    impl Scan for CursorAt {
        type Event = ScanEvent;
        fn scan(&mut self, chunk: &[u8], out: &mut Vec<(usize, ScanEvent)>) {
            self.scanner.feed_events(chunk, out);
        }
        fn apply(&mut self, e: ScanEvent, engine: &dyn TermEngine) {
            self.seen.push((e, engine.snapshot().cursor.0 as usize));
        }
    }

    fn run_loop<S: Scan>(chunks: &[&[u8]], scan: S) -> Parts {
        let parts = Parts::new(|proxy| {
            let size = Size { cols: 80, rows: 24 };
            Ok((new_engine(EngineKind::Alacritty, size, proxy)?, None))
        })
        .unwrap();
        let (tx, rx) = mpsc::sync_channel(chunks.len().max(1));
        for c in chunks {
            tx.send(c.to_vec()).unwrap();
        }
        drop(tx);
        parse_loop_with(
            rx,
            Arc::clone(&parts.term),
            Arc::new(Mutex::new(None)),
            scan,
        );
        parts
    }

    /// Each event is applied once the `Term` has parsed exactly the bytes before it, also
    /// when its sequence was cut across chunks.
    #[test]
    fn events_apply_after_the_bytes_before_them() {
        let mut seen = Vec::new();
        let chunks: [&[u8]; 3] = [b"ab\x1b]133;A\x07cd\x1b]13", b"3;B\x07e", b"f\x1bcg"];
        let scan = CursorAt {
            scanner: OscScanner::new(),
            seen: Vec::new(),
        };
        // `run_loop` takes the scanner by value: read what it saw through a wrapper.
        struct Out<'a>(CursorAt, &'a mut Vec<(ScanEvent, usize)>);
        impl Scan for Out<'_> {
            type Event = ScanEvent;
            fn scan(&mut self, c: &[u8], out: &mut Vec<(usize, ScanEvent)>) {
                self.0.scan(c, out)
            }
            fn apply(&mut self, e: ScanEvent, engine: &dyn TermEngine) {
                self.0.apply(e, engine);
                self.1.append(&mut self.0.seen);
            }
        }
        run_loop(&chunks, Out(scan, &mut seen));
        assert_eq!(
            seen,
            [
                (ScanEvent::Shell(ShellMark::PromptStart), 2),
                (ScanEvent::Shell(ShellMark::CommandStart), 4),
                // RIS homes the cursor; "ef" was printed before it.
                (ScanEvent::Reset, 0),
            ]
        );
    }

    /// The parse loop writes through the engine, which keeps the rows-scrolled count.
    #[test]
    fn parse_loop_counts_scrolled_through_engine() {
        let out: String = (0..200).map(|i| format!("l{i}\r\n")).collect();
        let parts = run_loop(&[out.as_bytes()], PreScan(|_: &[u8]| {}));
        assert_eq!(lock(&parts.term).rows_scrolled(), 177);
    }

    /// A parse loop on its own thread whose wakeup reports, each time it runs, whether the
    /// engine still held output back and what the top row showed.
    /// Output in, (held, top row) per wakeup out, the loop's thread.
    type HeldLoop = (
        mpsc::SyncSender<Vec<u8>>,
        Receiver<(bool, String)>,
        JoinHandle<()>,
    );

    fn held_loop() -> HeldLoop {
        let parts = Parts::new(|proxy| {
            let size = Size { cols: 20, rows: 4 };
            Ok((new_engine(EngineKind::Alacritty, size, proxy)?, None))
        })
        .unwrap();
        let (tx, rx) = mpsc::sync_channel(8);
        let (seen_tx, seen) = mpsc::channel();
        let term = Arc::clone(&parts.term);
        let wakeup: Wakeup = Box::new(move || {
            let engine = lock(&term);
            let row: String = engine.snapshot().cells[..20].iter().map(|c| c.ch).collect();
            let _ = seen_tx.send((engine.sync_deadline().is_some(), row.trim_end().to_owned()));
        });
        let term = Arc::clone(&parts.term);
        let thread = std::thread::spawn(move || {
            parse_loop_with(
                rx,
                term,
                Arc::new(Mutex::new(Some(wakeup))),
                PreScan(|_: &[u8]| {}),
            );
            drop(parts);
        });
        (tx, seen, thread)
    }

    /// No wakeup for a chunk that only added to one held update; it runs once the update ends
    /// in the output.
    #[test]
    fn wakeup_waits_for_a_held_update_to_end() {
        let (tx, seen, thread) = held_loop();
        for chunk in [&b"a"[..], b"\x1b[?2026hb", b"c", b"\x1b[?2026ld"] {
            tx.send(chunk.to_vec()).unwrap();
        }
        drop(tx);
        thread.join().unwrap();
        let seen: Vec<(bool, String)> = seen.try_iter().collect();
        // The chunk that opened the hold also showed "a" (output before the hold); the chunk
        // that only added to it woke no one.
        assert_eq!(
            seen,
            [
                (false, "a".to_owned()),
                (true, "a".to_owned()),
                (false, "abcd".to_owned()),
                (false, "abcd".to_owned())
            ]
        );
    }

    /// Back-to-back synchronized frames (each chunk ends one hold and opens the next, so the
    /// engine is held at the end of every chunk) still wake clients for every released frame,
    /// not only at a deadline that each new hold pushes back.
    #[test]
    fn back_to_back_sync_frames_keep_waking() {
        let (tx, seen, thread) = held_loop();
        tx.send(b"\x1b[?2026h\rf0".to_vec()).unwrap();
        for i in 1..30 {
            tx.send(format!("\x1b[?2026l\x1b[?2026h\rf{i}").into_bytes())
                .unwrap();
        }
        let mut rows = Vec::new();
        while let Ok((_, row)) = seen.recv_timeout(std::time::Duration::from_secs(5)) {
            let last = row == "f28";
            rows.push(row);
            if last {
                break;
            }
        }
        drop(tx);
        thread.join().unwrap();
        let frames: Vec<String> = (0..29).map(|i| format!("f{i}")).collect();
        let shown: Vec<&String> = rows.iter().filter(|r| !r.is_empty()).collect();
        assert_eq!(shown, frames.iter().collect::<Vec<_>>(), "{rows:?}");
    }

    /// A hold that is never ended in the output is released at its deadline, and the wakeup
    /// runs then.
    #[test]
    fn wakeup_runs_when_a_hold_times_out() {
        let (tx, seen, thread) = held_loop();
        let start = Instant::now();
        tx.send(b"\x1b[?2026hheld".to_vec()).unwrap();
        let wait = std::time::Duration::from_secs(5);
        // The chunk that opened the hold: the screen from before it.
        let opened = seen.recv_timeout(wait).expect("a wakeup for the chunk");
        assert_eq!(opened, (true, String::new()));
        let released = seen.recv_timeout(wait).expect("a wakeup at the deadline");
        assert!(
            start.elapsed() >= std::time::Duration::from_millis(100),
            "released before the deadline"
        );
        assert_eq!(released, (false, "held".to_owned()));
        drop(tx);
        thread.join().unwrap();
    }

    #[test]
    fn feature_query_queues_only_the_fixed_reply() {
        let tracked = Arc::new(Mutex::new(Tracked::default()));
        let (input, replies) = mpsc::channel();
        let scan = OscTracking {
            scanner: OscScanner::new(),
            tracked: Arc::clone(&tracked),
            replies: ReplyQueue::new(input),
        };
        run_loop(
            &[b"\x1b]7501;?\x07\x1b]7501;state=working:msg=G1s2bg==\x07\x1b]7501;?\x1b\\"],
            scan,
        );
        let replies: Vec<Vec<u8>> = replies
            .try_iter()
            .filter_map(|m| m.bytes().map(<[u8]>::to_vec))
            .collect();
        assert_eq!(replies, [QUERY_REPLY.to_vec(), QUERY_REPLY.to_vec()]);
        let mut t = lock(&tracked);
        assert_eq!(t.view(), None, "a report with a control char is dropped");
        assert!(t.take_notices().is_empty());
    }

    fn marks_after(chunks: &[&[u8]]) -> Vec<u64> {
        let tracked = Arc::new(Mutex::new(Tracked::default()));
        let (input, _rx) = mpsc::channel();
        let scan = OscTracking {
            scanner: OscScanner::new(),
            tracked: Arc::clone(&tracked),
            replies: ReplyQueue::new(input),
        };
        run_loop(chunks, scan);
        let rows = lock(&tracked).marks.rows().collect();
        rows
    }

    /// A prompt redrawn on its own row (or above it) replaces the marks there; RIS drops all;
    /// the alternate screen records none.
    #[test]
    fn prompt_marks_redraw_reset_and_alt_screen() {
        const A: &[u8] = b"\x1b]133;A\x07";
        let redraw = [A, b"$ \r\n\r\n", A, b"\r", A, b"$ "].concat();
        assert_eq!(marks_after(&[&redraw]), [0, 2]);
        let ris = [A, b"\r\n", A, b"\x1bc\r\n\r\n", A].concat();
        assert_eq!(marks_after(&[&ris]), [2]);
        let alt = [A, b"\r\n\x1b[?1049h", A, b"\x1b[?1049l\r\n", A].concat();
        assert_eq!(marks_after(&[&alt]), [0, 2]);
    }

    #[test]
    fn prompt_ring_caps_and_jump_math() {
        // The cursor at `row`, nothing scrolled off: every row is kept.
        let at = |row: u64| search::Viewport {
            scrolled: row,
            history: row,
            offset: 0,
            cursor: row,
            lost: 0,
        };
        let mut m = PromptMarks::default();
        for r in 0..(MAX_PROMPTS as u64 + 5) {
            m.record(&at(r * 2));
        }
        assert_eq!(m.rows().count(), MAX_PROMPTS);
        assert_eq!(m.rows().next(), Some(10));
        m.trim(&search::Viewport {
            history: 3000 - 15,
            ..at(3000)
        });
        assert_eq!(m.rows().next(), Some(16));
        // Rows moved by an unknown amount: every mark goes.
        m.trim(&search::Viewport {
            lost: 1,
            ..at(3000)
        });
        assert_eq!(m.rows().count(), 0);
        m.record(&search::Viewport {
            lost: 1,
            ..at(3001)
        });
        assert_eq!(m.rows().collect::<Vec<_>>(), [3001]);

        let mut m = PromptMarks::default();
        for r in [10, 50, 100] {
            m.record(&at(r));
        }
        let view = |offset| search::Viewport {
            scrolled: 80,
            history: 80,
            offset,
            cursor: 100,
            lost: 0,
        };
        // Live: 100 is on screen, 50 is the first that moves the view.
        assert_eq!(m.jump(&view(0), -1), Some(30));
        assert_eq!(m.jump(&view(30), -1), Some(70));
        assert_eq!(m.jump(&view(70), -1), None);
        assert_eq!(m.jump(&view(70), 1), Some(30));
        assert_eq!(m.jump(&view(30), 1), Some(0));
        assert_eq!(m.jump(&view(0), 1), None);
        // Between marks: back to the one above the top, forward to the one below it.
        assert_eq!(m.jump(&view(50), -1), Some(70));
        assert_eq!(m.jump(&view(50), 1), Some(30));
        // Marks before the scrollback's oldest row are not jumped to.
        let short = search::Viewport {
            history: 40,
            ..view(0)
        };
        assert_eq!(m.jump(&short, -1), Some(30));
        assert_eq!(
            m.jump(
                &search::Viewport {
                    offset: 30,
                    ..short
                },
                -1
            ),
            None
        );
        assert_eq!(m.jump(&view(0), 0), None);
    }

    /// Nothing drains the writer: 100k feature queries queue at most the cap's worth of
    /// replies, and so do 100k cursor position requests answered by the `Term` itself.
    #[cfg(unix)]
    #[test]
    fn replies_are_bounded_while_the_writer_is_stuck() {
        let tracked = Arc::new(Mutex::new(Tracked::default()));
        let (input, rx) = mpsc::channel();
        let scan = OscTracking {
            scanner: OscScanner::new(),
            tracked,
            replies: ReplyQueue::new(input),
        };
        let queries = b"\x1b]7501;?\x07".repeat(100_000);
        run_loop(&[&queries], scan);
        let n = rx
            .try_iter()
            .filter(|m| matches!(m, WriterMsg::Reply(_)))
            .count();
        assert!(n > 0);
        assert!(
            n <= MAX_PENDING_REPLY_BYTES / QUERY_REPLY.len(),
            "{n} replies"
        );

        let dsr = b"\x1b[6n".repeat(100_000);
        let parts = run_loop(&[&dsr], PreScan(|_: &[u8]| {}));
        let replies: Vec<WriterMsg> = parts.input_rx.try_iter().collect();
        let bytes: usize = replies
            .iter()
            .filter_map(|m| m.bytes())
            .map(<[u8]>::len)
            .sum();
        assert!(!replies.is_empty());
        assert!(bytes <= MAX_PENDING_REPLY_BYTES, "{bytes} bytes");
        // Written (here: dropped) replies free their room again.
        drop(replies);
        assert!(parts.replies.send(b"x".to_vec()));
    }

    #[test]
    fn tracked_gen_counts_changes_only() {
        let mut t = Tracked::default();
        let working = || ScanEvent::Program(crate::program::parse_report("state=working").unwrap());
        assert_eq!(t.apply(working()), None);
        t.settle();
        assert_eq!(t.gen(), 1);
        t.apply(working());
        t.apply(ScanEvent::Program(Report::Query));
        t.apply(ScanEvent::Shell(ShellMark::CommandStart));
        t.settle();
        assert_eq!(t.gen(), 1, "same view");
        t.apply(ScanEvent::Shell(ShellMark::Cwd("/a".into())));
        t.settle();
        t.settle();
        assert_eq!(t.gen(), 2, "cwd changed once");
        t.apply(ScanEvent::Shell(ShellMark::Cwd("/a".into())));
        t.settle();
        assert_eq!(t.gen(), 2);
        t.apply(ScanEvent::Reset);
        t.settle();
        assert_eq!((t.gen(), t.view()), (3, None));
        // After exit, live records still in flight end at once.
        t.on_exit();
        t.apply(working());
        t.settle();
        assert_eq!((t.gen(), t.view()), (3, None));
        assert_eq!(
            t.apply(ScanEvent::Program(Report::Query)),
            Some(QUERY_REPLY)
        );
    }

    #[test]
    fn builder_sets_lang_when_given() {
        let b = command_builder(&spec(), Some("vi_VN.UTF-8"));
        assert_eq!(b.get_env("LANG"), Some(OsStr::new("vi_VN.UTF-8")));
        let mut s = spec();
        s.env.push(("LANG".into(), "C".into()));
        assert_eq!(
            command_builder(&s, Some("vi_VN.UTF-8")).get_env("LANG"),
            Some(OsStr::new("C"))
        );
    }

    /// Prompt marks over a synchronized update (DEC 2026) through a session's parse loop, on
    /// every engine (`prompt_hold_conformance!(name, kind)`; G31).
    macro_rules! prompt_hold_conformance {
        ($name:ident, $kind:expr) => {
            mod $name {
                use super::*;
                use crate::engine::conformance::{lines, row_text, test_sink};

                const A: &[u8] = b"\x1b]133;A\x07";

                /// Output in; the engine and the tracked state; the loop's thread.
                type Running = (
                    mpsc::SyncSender<Vec<u8>>,
                    Arc<Mutex<Box<dyn TermEngine>>>,
                    Arc<Mutex<Tracked>>,
                    JoinHandle<()>,
                );

                /// A session's parse loop with its OSC tracking, on a 20x5 engine, on its
                /// own thread.
                fn start() -> Running {
                    let size = Size { cols: 20, rows: 5 };
                    let engine = new_engine($kind, size, test_sink()).expect("engine");
                    let term = Arc::new(Mutex::new(engine));
                    let tracked = Arc::new(Mutex::new(Tracked::default()));
                    let (input, _) = mpsc::channel();
                    let scan = OscTracking {
                        scanner: OscScanner::new(),
                        tracked: Arc::clone(&tracked),
                        replies: ReplyQueue::new(input),
                    };
                    let (tx, rx) = mpsc::sync_channel(8);
                    let t = Arc::clone(&term);
                    let thread = std::thread::spawn(move || {
                        parse_loop_with(rx, t, Arc::new(Mutex::new(None)), scan)
                    });
                    (tx, term, tracked, thread)
                }

                /// The marks as lines relative to the live screen, each with its row's text.
                fn marks(
                    term: &Mutex<Box<dyn TermEngine>>,
                    tracked: &Mutex<Tracked>,
                ) -> Vec<(i32, String)> {
                    let engine = lock(term);
                    let view = search::viewport(&**engine).expect("the primary screen");
                    let rows: Vec<u64> = lock(tracked).marks.rows().collect();
                    rows.into_iter()
                        .map(|r| (view.line_of(r), row_text(&**engine, view.line_of(r))))
                        .collect()
                }

                /// Output up to the bottom row, the cursor after "line 9" on it.
                fn filled() -> Vec<u8> {
                    [lines(0..9), b"line 9".to_vec()].concat()
                }

                /// The hold's start, with a newline that scrolls the screen by one; its end.
                const H: &[u8] = b"\x1b[?2026h\r\n";
                const L: &[u8] = b"\x1b[?2026l";
                const B: &[u8] = b"\x1b]133;B\x07";
                const C: &[u8] = b"\x1b]133;C\x07";

                /// The marks (as [`marks`]) once `reads` after [`filled`] went through the
                /// loop and the output ended.
                fn marks_after(reads: &[&[u8]]) -> Vec<(i32, String)> {
                    let (tx, term, tracked, thread) = start();
                    tx.send(filled()).unwrap();
                    for read in reads {
                        tx.send(read.to_vec()).unwrap();
                    }
                    drop(tx);
                    thread.join().unwrap();
                    marks(&term, &tracked)
                }

                fn at(line: i32, text: &str) -> (i32, String) {
                    (line, text.to_owned())
                }

                /// Output after the hold's end in the same read (type-ahead echoed and run,
                /// the command's output) leaves the mark on the prompt, not below it.
                #[test]
                fn output_after_the_hold_in_the_same_read_leaves_the_mark_on_the_prompt() {
                    let after = b"ls\r\nout1\r\nout2\r\n";
                    let plain = [H, A, b"$ ", L, after].concat();
                    assert_eq!(marks_after(&[&plain]), [at(1, "$ ls")], "no event after");
                    let marked = [H, A, b"$ ", B, L, b"ls\r\n", C, b"out1\r\nout2\r\n"].concat();
                    assert_eq!(marks_after(&[&marked]), [at(1, "$ ls")], "133;C after");
                    // The next frame held again in the same read, with its own prompt.
                    let two = [H, A, b"$ ", L, after, H, A, b"$ ", L].concat();
                    assert_eq!(
                        marks_after(&[&two]),
                        [at(0, "$ ls"), at(4, "$")],
                        "two frames"
                    );
                }

                /// Two prompts inside one hold: Ghostty marks both. alacritty has parsed
                /// neither when the second arrives, so only the last is marked (G31 limit).
                #[test]
                fn two_prompts_in_one_hold() {
                    let both = [H, A, b"$ \r\n", A, b"$ ", L].concat();
                    let want = if $kind == EngineKind::Alacritty {
                        vec![at(4, "$")]
                    } else {
                        vec![at(3, "$"), at(4, "$")]
                    };
                    assert_eq!(marks_after(&[&both]), want);
                }

                /// The output ends (the session exits) with the hold still open: the hold is
                /// released and the mark kept.
                #[test]
                fn a_hold_open_when_the_output_ends_keeps_the_mark() {
                    assert_eq!(marks_after(&[&[H, A, b"$ "].concat()]), [at(4, "$")]);
                }

                /// RIS inside the hold drops the mark kept back for it, as it drops the
                /// others.
                #[test]
                fn a_reset_inside_the_hold_drops_the_kept_mark() {
                    let ris = [H, A, b"$ \x1bc", L].concat();
                    assert_eq!(marks_after(&[&ris]), []);
                }

                /// A hold whose end is cut across reads settles at the next event in the
                /// read it ended in (here 133;B, at the end of the prompt), not at the end
                /// of that read.
                #[test]
                fn a_hold_ended_across_reads_settles_at_the_next_event() {
                    let first = [H, A, b"$ \x1b[?20"].concat();
                    let second = [&b"26l"[..], B, b"ls\r\nout1\r\nout2\r\n"].concat();
                    assert_eq!(marks_after(&[&first, &second]), [at(1, "$ ls")]);
                }

                /// The shell redraws its prompt inside a hold, with a newline before the
                /// mark and the cursor on the bottom row: the mark is the prompt's row, also
                /// with the hold cut across reads.
                #[test]
                fn a_prompt_redrawn_inside_a_hold_is_marked_on_its_row() {
                    let open = &b"\x1b[?2026h\r\n"[..];
                    let cuts: [&[&[u8]]; 3] = [
                        &[&[open, A, b"$ \x1b[?2026l"].concat()],
                        &[open, &[A, b"$ \x1b[?2026l"].concat()],
                        &[&[open, A].concat(), b"$ ", b"\x1b[?2026l"],
                    ];
                    for (i, cut) in cuts.into_iter().enumerate() {
                        let (tx, term, tracked, thread) = start();
                        tx.send(filled()).unwrap();
                        for chunk in cut {
                            tx.send(chunk.to_vec()).unwrap();
                        }
                        drop(tx);
                        thread.join().unwrap();
                        assert_eq!(marks(&term, &tracked), [(4, "$".to_owned())], "cut {i}");
                        assert_eq!(row_text(&**lock(&term), 3), "line 9", "cut {i}");
                        // Prompts after the hold are marked as before.
                        let (tx, term, tracked, thread) = start();
                        tx.send(filled()).unwrap();
                        for chunk in cut {
                            tx.send(chunk.to_vec()).unwrap();
                        }
                        tx.send([&b"\r\nout\r\n"[..], A, b"$ "].concat()).unwrap();
                        drop(tx);
                        thread.join().unwrap();
                        assert_eq!(
                            marks(&term, &tracked),
                            [(2, "$".to_owned()), (4, "$".to_owned())],
                            "cut {i}, then a prompt"
                        );
                    }
                }

                /// A hold the output never ends is released at its deadline: the mark is the
                /// prompt's row then.
                #[test]
                fn a_prompt_inside_a_hold_that_times_out_is_marked_on_its_row() {
                    let (tx, term, tracked, thread) = start();
                    tx.send(filled()).unwrap();
                    tx.send([&b"\x1b[?2026h\r\n"[..], A, b"$ "].concat())
                        .unwrap();
                    let start = Instant::now();
                    // alacritty marks the prompt when the hold ends, Ghostty at once.
                    while lock(&term).sync_deadline().is_some()
                        || lock(&tracked).marks.rows().count() == 0
                    {
                        assert!(start.elapsed() < Duration::from_secs(5), "no mark");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    // Still connected: only the deadline can have ended the hold.
                    assert_eq!(marks(&term, &tracked), [(4, "$".to_owned())]);
                    drop(tx);
                    thread.join().unwrap();
                    assert_eq!(marks(&term, &tracked), [(4, "$".to_owned())]);
                }
            }
        };
    }

    prompt_hold_conformance!(alacritty, EngineKind::Alacritty);
    #[cfg(all(feature = "ghostty", target_os = "macos"))]
    prompt_hold_conformance!(ghostty, EngineKind::Ghostty);
}

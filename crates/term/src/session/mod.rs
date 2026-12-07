//! A child process on a PTY, parsed into an alacritty `Term`.
//!
//! The platform-neutral pieces live here; the PTY and process handling is in `unix`, and on
//! Windows in the port session (`crate::port`) over ConPTY.

#[cfg(unix)]
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::Term;
use alacritty_terminal::vte::ansi::{Processor, Rgb as VteRgb};
use anyhow::Context;
use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};

#[cfg(unix)]
use crate::osc::{OscScanner, ScanEvent, ShellMark, ShellState};
#[cfg(unix)]
use crate::program::{ProgramView, Records, Report, TermNotice, QUERY_REPLY};
use crate::screen::{self, Size};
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

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let reply = match event {
            Event::Bell => return self.bell(),
            Event::Title(title) => return self.set_title(Some(title)),
            Event::ResetTitle => return self.set_title(None),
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
        self.pty_write(reply.into_bytes());
    }
}

/// Smallest grid we run: 2 columns so a wide character always has room for its spacer.
/// Also caps the grid at `state::MAX_COLS` columns and `state::MAX_CELLS` cells (dropping rows,
/// never below 1), so the PTY and the `Term` always get the same, bounded size.
pub(crate) fn normalize(s: Size) -> Size {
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
    pub(crate) term: Arc<Mutex<Term<EventProxy>>>,
    pub(crate) input: Sender<WriterMsg>,
    pub(crate) input_rx: Receiver<WriterMsg>,
    /// The terminal's own replies (shared with its event proxy).
    #[cfg(unix)]
    pub(crate) replies: ReplyQueue,
    pub(crate) title: Arc<Mutex<Option<String>>>,
    pub(crate) hook: Arc<Mutex<Option<EventHook>>>,
}

impl Parts {
    /// Builds the terminal through `make_term`, which receives the event proxy.
    pub(crate) fn new(
        make_term: impl FnOnce(EventProxy) -> anyhow::Result<(Term<EventProxy>, Option<String>)>,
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

/// What the parse loop shows a chunk of output to, besides the `Term`.
pub(crate) trait Scan {
    type Event;
    /// Find the events in `chunk`, each with the offset just past its last byte in `chunk`
    /// (ascending). Runs before the `Term` sees the chunk, outside the `Term` lock.
    fn scan(&mut self, chunk: &[u8], out: &mut Vec<(usize, Self::Event)>);
    /// Apply one event. The `Term` has parsed every byte of the chunk before the event's
    /// offset and none after it; runs under the `Term` lock, so it must not block.
    fn apply(
        &mut self,
        event: Self::Event,
        term: &Term<EventProxy>,
        scrolled: &search::ScrollCount,
    );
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
    fn apply(&mut self, _: (), _: &Term<EventProxy>, _: &search::ScrollCount) {}
}

/// Feeds `chunks` into `term`, showing each one to `scan` first: the `Term` parses a chunk up
/// to each event's offset, then the event is applied, so it sees the screen as the program
/// left it at that point. The wakeup runs after every chunk, so derived state is current then.
pub(crate) fn parse_loop_with<S: Scan>(
    chunks: Receiver<Vec<u8>>,
    term: Arc<Mutex<Term<EventProxy>>>,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
    scrolled: Arc<search::ScrollCount>,
    mut scan: S,
) {
    // Pieces no larger than the scrollback, so each one's scrolled rows can be counted.
    let piece = crate::scrollback_lines().clamp(64, 4096);
    let mut parser: Processor = Processor::new();
    let mut events = Vec::new();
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
                scan.scan(&chunk, &mut events);
                let mut term = lock(&term);
                let mut done = 0;
                for (end, event) in events.drain(..) {
                    let end = end.clamp(done, chunk.len());
                    search::advance_counted(
                        &mut parser,
                        &mut term,
                        &chunk[done..end],
                        &scrolled,
                        piece,
                    );
                    done = end;
                    scan.apply(event, &term, &scrolled);
                }
                search::advance_counted(&mut parser, &mut term, &chunk[done..], &scrolled, piece);
                drop(term);
                scan.chunk_done();
                // A flood of tiny sequences must not pin a large buffer.
                if events.capacity() > 1024 {
                    events.shrink_to(1024);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                search::count_scrolled(&mut lock(&term), &scrolled, |t| parser.stop_sync(t))
            }
            Err(RecvTimeoutError::Disconnected) => {
                if parser.sync_timeout().sync_timeout().is_some() {
                    search::count_scrolled(&mut lock(&term), &scrolled, |t| parser.stop_sync(t));
                }
                scan.ended();
                notify();
                return;
            }
        }
        notify();
    }
}

/// Notices a session keeps until they are taken; when full, the oldest is dropped.
#[cfg(unix)]
pub(crate) const MAX_SESSION_NOTICES: usize = 8;

/// Prompt marks a session keeps; when full, the oldest is dropped.
#[cfg(unix)]
pub(crate) const MAX_PROMPTS: usize = 1000;

/// Where the shell's prompts started (OSC 133;A), as absolute rows (see
/// [`search::Viewport`]), ascending. Plain row numbers: nothing here refers to the engine's
/// grid, so marks survive output scrolling the screen and need no engine support.
#[cfg(unix)]
#[derive(Debug, Default)]
pub(crate) struct PromptMarks {
    rows: VecDeque<u64>,
    /// The [`Viewport::lost`](search::Viewport::lost) epoch the rows were taken in.
    lost: u64,
}

#[cfg(unix)]
impl PromptMarks {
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
#[cfg(unix)]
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

#[cfg(unix)]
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
#[cfg(unix)]
pub(crate) struct OscTracking {
    pub(crate) scanner: OscScanner,
    pub(crate) tracked: Arc<Mutex<Tracked>>,
    pub(crate) replies: ReplyQueue,
}

#[cfg(unix)]
impl Scan for OscTracking {
    type Event = ScanEvent;

    fn scan(&mut self, chunk: &[u8], out: &mut Vec<(usize, ScanEvent)>) {
        self.scanner.feed_events(chunk, out);
    }

    fn apply(&mut self, event: ScanEvent, term: &Term<EventProxy>, scrolled: &search::ScrollCount) {
        let mut tracked = lock(&self.tracked);
        if event == ScanEvent::Shell(ShellMark::PromptStart) {
            // The `Term` has parsed up to the mark: the cursor is where the prompt starts. Not
            // on the alternate screen, whose rows are not counted.
            if let Some(view) = search::viewport(term, scrolled) {
                tracked.marks.record(&view);
            }
        }
        let reply = tracked.apply(event);
        drop(tracked);
        if let Some(reply) = reply {
            // After the replies the `Term` queued for the bytes before the query, and bounded
            // with them.
            self.replies.send(reply.to_vec());
        }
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
    #[cfg(unix)]
    struct CursorAt {
        scanner: OscScanner,
        seen: Vec<(ScanEvent, usize)>,
    }

    #[cfg(unix)]
    impl Scan for CursorAt {
        type Event = ScanEvent;
        fn scan(&mut self, chunk: &[u8], out: &mut Vec<(usize, ScanEvent)>) {
            self.scanner.feed_events(chunk, out);
        }
        fn apply(&mut self, e: ScanEvent, term: &Term<EventProxy>, _: &search::ScrollCount) {
            self.seen.push((e, term.grid().cursor.point.column.0));
        }
    }

    #[cfg(unix)]
    fn run_loop<S: Scan>(chunks: &[&[u8]], scan: S) -> Parts {
        let parts = Parts::new(|proxy| {
            let size = Size { cols: 80, rows: 24 };
            Ok((
                Term::new(crate::term_config(), &Dims::from(size), proxy),
                None,
            ))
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
            Arc::new(search::ScrollCount::new(0)),
            scan,
        );
        parts
    }

    /// Each event is applied once the `Term` has parsed exactly the bytes before it, also
    /// when its sequence was cut across chunks.
    #[cfg(unix)]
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
            fn apply(&mut self, e: ScanEvent, t: &Term<EventProxy>, s: &search::ScrollCount) {
                self.0.apply(e, t, s);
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

    #[cfg(unix)]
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

    #[cfg(unix)]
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
    #[cfg(unix)]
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

    #[cfg(unix)]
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

    #[cfg(unix)]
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
}

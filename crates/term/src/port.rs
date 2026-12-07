//! A session over any [`PtyPort`]: the platform supplies the pseudoconsole and the child, this
//! module runs the threads and the emulator. Production on Windows (ConPTY); tested everywhere
//! with a fake port over pipes.

use std::io::{Read, Write};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::Context;

use crate::engine::{new_engine, EngineKind, TermEngine};
use crate::osc::{OscScanner, ShellState};
use crate::program::{ProgramView, TermNotice};
use crate::screen::{Screen, Size};
use crate::search::{self, Match, SearchOpts};
use crate::session::{
    lock, normalize, parse_loop_with, spawn_thread, EventHook, Exit, Parts, PreScan, TermEvent,
    Wakeup, WriterMsg,
};

#[cfg(windows)]
pub(crate) mod conpty;
#[cfg(test)]
pub(crate) mod fake;

pub(crate) use crate::kill::KILL_CONFIRM;

/// Only this crate implements the port traits. They are `pub` (hidden) so a public
/// `type Session = PortSession<..>` passes the `private_bounds` / `private_interfaces` lints.
pub(crate) mod sealed {
    pub trait Sealed {}
}

/// A pseudoconsole with a child running on it. Shared between the session's caller, its waiter
/// and its reaper, so every method after `split` takes `&self`: the port syncs internally, and a
/// `terminate` waiting for its confirmation never blocks a `resize`.
///
/// Concurrency contract (every implementation must hold to it):
/// - `resize`, `close` and `terminate` may run at the same time, from different threads.
/// - `close` may run twice at once (the waiter when the child exits, the reaper on drop): the
///   second call must neither block on nor repeat the first one's work.
/// - `resize` and `terminate` may come after `close`: they must never touch a closed handle
///   (`resize` is then a no-op; `terminate` still works, the job outlives the pseudoconsole).
/// - None of them may panic.
#[doc(hidden)]
pub trait PtyPort: sealed::Sealed + Send + Sync + 'static {
    type Reader: std::io::Read + Send + 'static;
    type Writer: std::io::Write + Send + 'static;
    type Waiter: ChildWaiter;
    /// Once, right after spawn.
    fn split(&mut self) -> anyhow::Result<(Self::Reader, Self::Writer, Self::Waiter)>;
    fn resize(&self, size: Size) -> anyhow::Result<()>;
    fn pid(&self) -> Option<u32>;
    /// Close the pseudoconsole: ConPTY only ends the reader's pipe after this. Idempotent;
    /// the session's reader keeps draining the output while it runs.
    fn close(&self);
    /// Kill everything the session started; true once confirmed gone within `confirm`.
    fn terminate(&self, confirm: Duration) -> bool;
}

#[doc(hidden)]
pub trait ChildWaiter: Send + 'static {
    /// Blocks until the child exits.
    fn wait(self) -> Exit;
}

/// When the port's output last arrived, so closing can wait for a pseudoconsole to flush.
pub(crate) struct OutputActivity {
    last: Mutex<Instant>,
}

impl OutputActivity {
    pub(crate) fn new() -> Self {
        OutputActivity {
            last: Mutex::new(Instant::now()),
        }
    }

    /// Output arrived just now.
    pub(crate) fn touch(&self) {
        *lock(&self.last) = Instant::now();
    }

    pub(crate) fn last(&self) -> Instant {
        *lock(&self.last)
    }

    /// Blocks until no output has arrived for `quiet`, counted from the later of the last
    /// output and this call (so always at least `quiet`), or until `max` has passed.
    pub(crate) fn wait_quiet(&self, quiet: Duration, max: Duration) {
        let start = Instant::now();
        let deadline = start + max;
        loop {
            let quiet_at = self.last().max(start) + quiet;
            let now = Instant::now();
            if now >= quiet_at || now >= deadline {
                return;
            }
            std::thread::sleep(quiet_at.min(deadline) - now);
        }
    }
}

/// A port's output pipe that records every non-empty read in its [`OutputActivity`]. `pub`
/// (hidden) because it is a port's `Reader`.
#[doc(hidden)]
pub struct ActivityReader<R> {
    inner: R,
    activity: Arc<OutputActivity>,
}

impl<R: Read> ActivityReader<R> {
    pub(crate) fn new(inner: R, activity: Arc<OutputActivity>) -> Self {
        ActivityReader { inner, activity }
    }
}

impl<R: Read> Read for ActivityReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.activity.touch();
        }
        Ok(n)
    }
}

/// Drop `value` (a pseudoconsole) while a `22nd-pty-drain` thread reads `output` to EOF and
/// discards it: a close that flushes a final frame into the output pipe then never blocks on a
/// full pipe. For paths where no session reader runs yet. If the thread cannot start, `value`
/// is leaked instead: never a blocking close without a drain.
pub(crate) fn drop_while_draining<T>(value: T, output: impl Read + Send + 'static) {
    let drained = spawn_thread("22nd-pty-drain", move || {
        let _ = std::io::copy(&mut { output }, &mut std::io::sink());
    });
    if drained.is_ok() {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || drop(value)));
    } else {
        std::mem::forget(value);
    }
}

/// Raw chunks buffered between the reader and the parser (as on Unix).
const READ_QUEUE_CHUNKS: usize = 4;

/// A pid as the session API reports it; `None` when it does not fit.
fn pid_i32(pid: Option<u32>) -> Option<i32> {
    pid.and_then(|p| i32::try_from(p).ok())
}

/// A child on a [`PtyPort`], parsed by a [`TermEngine`].
///
/// Threads: `22nd-pty-reader` (blocking read -> bounded channel, [`READ_QUEUE_CHUNKS`]),
/// `22nd-pty-parser` ([`OscScanner`] then the shared parse loop), `22nd-pty-writer` (owns the
/// port's writer; started first, so the ConPTY `CSI 6n` at startup is answered),
/// `22nd-pty-waiter` (wait -> record the exit -> close the port, which ends the reader). On
/// drop, `22nd-pty-reaper` terminates and closes the port off the dropping thread.
///
/// The session holds the only strong reference to the port (the waiter has a `Weak`, the
/// reaper a strong one only while it runs), so dropping the session drops the port even while
/// the child or a pipe read never ends: on Windows that closes the job, which kills the tree.
#[doc(hidden)]
pub struct PortSession<P: PtyPort> {
    /// The emulator; it also keeps the rows-scrolled count.
    term: Arc<Mutex<Box<dyn TermEngine>>>,
    /// `term`'s kind, read once when the session is built.
    engine: EngineKind,
    port: Arc<P>,
    pid: Option<i32>,
    input: Sender<WriterMsg>,
    exit: Arc<Mutex<Option<Exit>>>,
    shell: Arc<Mutex<ShellState>>,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
    title: Arc<Mutex<Option<String>>>,
    hook: Arc<Mutex<Option<EventHook>>>,
    /// The reader's handle (tests ask whether it ended). The other threads are detached:
    /// nothing joins them, they end when their pipe or channel does.
    reader: Option<JoinHandle<()>>,
}

impl<P: PtyPort> PortSession<P> {
    /// Run the session on `port`, whose child was just spawned at `size` (clamped as on Unix).
    /// On error the port is terminated and closed, as on drop.
    ///
    /// Always alacritty: Ghostty is macOS only (owner decision 2), so a port session never
    /// asks [`engine_for_new_sessions`](crate::engine_for_new_sessions).
    pub(crate) fn start(mut port: P, size: Size) -> anyhow::Result<Self> {
        let size = normalize(size);
        let split = port.split().context("split pty port");
        let pid = pid_i32(port.pid());
        let port = Arc::new(port);
        let parts =
            match Parts::new(|proxy| Ok((new_engine(EngineKind::Alacritty, size, proxy)?, None))) {
                Ok(parts) => parts,
                Err(e) => {
                    // The pipes first: nothing drains the output now, and with the read end closed
                    // a pseudoconsole's final frame cannot block its close.
                    drop(split);
                    reap(port.as_ref(), None);
                    return Err(e);
                }
            };
        // Built before any thread starts: an early return drops it, and `Drop` cleans up
        // whatever was started.
        let engine = lock(&parts.term).kind();
        let mut session = PortSession {
            engine,
            term: parts.term,
            port,
            pid,
            input: parts.input,
            exit: Arc::new(Mutex::new(None)),
            shell: Arc::new(Mutex::new(ShellState::default())),
            wakeup: Arc::new(Mutex::new(None)),
            title: parts.title,
            hook: parts.hook,
            reader: None,
        };
        let (reader, writer, waiter) = split?;

        let input_rx = parts.input_rx;
        spawn_thread("22nd-pty-writer", move || write_loop(writer, input_rx))?;

        let (chunk_tx, chunk_rx) = mpsc::sync_channel::<Vec<u8>>(READ_QUEUE_CHUNKS);
        session.reader = Some(spawn_thread("22nd-pty-reader", move || {
            read_loop(reader, chunk_tx)
        })?);

        let term = Arc::clone(&session.term);
        let wakeup = Arc::clone(&session.wakeup);
        let shell = Arc::clone(&session.shell);
        spawn_thread("22nd-pty-parser", move || {
            let mut scanner = OscScanner::new();
            let mut marks = Vec::new();
            let scan = PreScan(|chunk: &[u8]| {
                scanner.feed(chunk, &mut marks);
                if !marks.is_empty() {
                    let mut shell = lock(&shell);
                    for m in marks.drain(..) {
                        shell.apply(&m);
                    }
                }
            });
            parse_loop_with(chunk_rx, term, wakeup, scan);
        })?;

        let on_exit = OnExit {
            code: None,
            exit: Arc::clone(&session.exit),
            port: Arc::downgrade(&session.port),
            wakeup: Arc::clone(&session.wakeup),
        };
        spawn_thread("22nd-pty-waiter", move || {
            // Moved whole (a closure would capture only the field).
            let mut on_exit = on_exit;
            on_exit.code = Some(waiter.wait());
            // `on_exit` drops here, or while unwinding from a panic in `wait`.
        })?;

        Ok(session)
    }

    /// Queue raw bytes (already encoded input) for the child. Never blocks on the port; fails
    /// only once the writer has ended.
    pub fn write(&self, bytes: &[u8]) -> anyhow::Result<()> {
        self.input
            .send(WriterMsg::Bytes(bytes.to_vec()))
            .map_err(|_| anyhow::anyhow!("pty writer closed"))
    }

    /// Resize both the emulator grid and the pseudoconsole. `size` is clamped to at least 2x1.
    pub fn resize(&self, size: Size) -> anyhow::Result<()> {
        let size = normalize(size);
        lock(&self.term).resize(size);
        self.port.resize(size).context("resize pty")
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

    /// As `Session::search_until`.
    pub fn search_until(
        &self,
        query: &str,
        opts: SearchOpts,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<(Vec<Match>, u64)> {
        search::search_term_until(&self.term, query, opts, cancelled)
    }

    /// Rows ever scrolled into history, as the screen shows them; see `Session::scrolled_rows`.
    pub fn scrolled_rows(&self) -> u64 {
        lock(&self.term).shown_rows_scrolled()
    }

    /// Rows of scrollback above the live screen (capped at the scrollback size).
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

    /// How the child ended, once the waiter has seen it exit.
    pub fn exited(&self) -> Option<Exit> {
        *lock(&self.exit)
    }

    /// The child's process id, from the port.
    pub fn pid(&self) -> Option<i32> {
        self.pid
    }

    /// There are no foreground process groups on a pseudoconsole.
    pub fn foreground_pgid(&self) -> Option<i32> {
        None
    }

    /// Latest title set by the program (OSC 0/2); `None` until set or after a reset.
    pub fn title(&self) -> Option<String> {
        lock(&self.title).clone()
    }

    /// Shell integration state from the OSC 7 / 133 / 9;9 marks seen so far.
    pub fn shell_state(&self) -> ShellState {
        lock(&self.shell).clone()
    }

    /// The program status folded from the OSC 7501 / 9;4 records (scaffold: `None` until the
    /// records are kept).
    pub fn program(&self) -> Option<ProgramView> {
        None
    }

    /// Last OSC 7 directory reported by the shell.
    pub fn cwd(&self) -> Option<String> {
        self.shell_state().cwd
    }

    /// Notices (OSC 9 / 777) queued since the last call, oldest first.
    pub fn take_notices(&self) -> Vec<TermNotice> {
        Vec::new()
    }

    /// Bumped whenever [`program`](Self::program) or [`cwd`](Self::cwd) changes.
    pub fn report_gen(&self) -> u64 {
        0
    }

    /// Drop live records (idle, working, blocked), as when the program exits: for a foreground
    /// program that ended without a prompt mark.
    pub fn drop_live_records(&self) {}

    /// Scroll to the previous (`dir < 0`) or next prompt mark; `true` when the viewport moved.
    pub fn jump_prompt(&self, _dir: i8) -> bool {
        false
    }

    /// Which emulator runs this session (fixed when it is built; takes no lock).
    pub fn engine(&self) -> EngineKind {
        self.engine
    }

    /// Called for bell and title changes. Runs on the parser thread under the engine lock: it
    /// must not block, must not call back into this session (in particular nothing that reads
    /// the engine, such as [`screen`](Self::screen) or [`scrolled_rows`](Self::scrolled_rows):
    /// that would deadlock), and must never cause the session to be dropped.
    pub fn set_event_hook(&self, f: Box<dyn Fn(TermEvent) + Send + Sync>) {
        *lock(&self.hook) = Some(f);
    }

    /// Called from the parser thread after each chunk of output, on a synchronized-update
    /// timeout and when output ends, and from the waiter thread once the child has exited. It
    /// must not block and must never cause the session to be dropped: a session dropped from
    /// its own parser thread stops draining the output that a closing ConPTY may wait for.
    pub fn set_wakeup(&self, f: Box<dyn Fn() + Send + Sync>) {
        *lock(&self.wakeup) = Some(f);
    }

    /// Kill everything the session started; true once confirmed gone within `confirm`. Blocks
    /// the caller for up to `confirm`, but no other method of the session.
    pub(crate) fn terminate(&self, confirm: Duration) -> bool {
        self.port.terminate(confirm)
    }

    #[cfg(test)]
    fn reader_finished(&self) -> bool {
        self.reader.as_ref().is_some_and(|r| r.is_finished())
    }
}

impl<P: PtyPort> Drop for PortSession<P> {
    /// Never blocks: a `22nd-pty-reaper` thread terminates (up to [`KILL_CONFIRM`]) and closes
    /// the port, then stops the writer; inline only if that thread cannot be started. The
    /// threads are not joined: each ends once its pipe or channel does.
    fn drop(&mut self) {
        let job = Arc::new(Mutex::new(Some((
            Arc::clone(&self.port),
            self.input.clone(),
        ))));
        let spawned = spawn_thread("22nd-pty-reaper", {
            let job = Arc::clone(&job);
            move || {
                if let Some((port, input)) = lock(&job).take() {
                    reap(port.as_ref(), Some(&input));
                }
            }
        });
        if spawned.is_err() {
            if let Some((port, input)) = lock(&job).take() {
                reap(port.as_ref(), Some(&input));
            }
        }
    }
}

/// Kill and close: also after the shell exited, as on Windows its job may still hold
/// processes. Then stop the writer, whose channel the `Term`'s event proxy keeps open.
fn reap<P: PtyPort>(port: &P, input: Option<&Sender<WriterMsg>>) {
    let _ = port.terminate(KILL_CONFIRM);
    port.close();
    if let Some(input) = input {
        let _ = input.send(WriterMsg::Stop);
    }
}

/// The waiter's record of the child's end, run when the waiter finishes or panics: records the
/// exit (unknown after a panic), closes the port if the session still has it, then wakes the
/// session up.
struct OnExit<P: PtyPort> {
    code: Option<Exit>,
    exit: Arc<Mutex<Option<Exit>>>,
    port: Weak<P>,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
}

impl<P: PtyPort> Drop for OnExit<P> {
    fn drop(&mut self) {
        *lock(&self.exit) = Some(self.code.unwrap_or(Exit { code: None }));
        // ConPTY keeps the output pipe open until the pseudoconsole is closed.
        if let Some(port) = self.port.upgrade() {
            port.close();
        }
        if std::thread::panicking() {
            // A panicking wakeup would abort the process here.
            return;
        }
        if let Some(f) = lock(&self.wakeup).as_ref() {
            f();
        }
    }
}

/// Sole owner of the port's writer; preserves the order bytes were queued in. Ends on `Stop`,
/// when every sender is gone, or once the pipe stops accepting writes.
fn write_loop(mut w: impl Write, input: Receiver<WriterMsg>) {
    for msg in input {
        // A reply stays counted as pending until written (`msg` drops at the end).
        let Some(bytes) = msg.bytes() else {
            return;
        };
        if w.write_all(bytes).and_then(|()| w.flush()).is_err() {
            return;
        }
    }
}

/// Blocking reads handed to the parser; ends on EOF, an error, or once the parser is gone.
fn read_loop(mut r: impl Read, chunks: SyncSender<Vec<u8>>) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match r.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        };
        if chunks.send(buf[..n].to_vec()).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use super::fake::{fake, fake_with, wait_for, FakeChild, FAKE_PID};
    use super::*;
    use crate::session::lock;
    use crate::{SearchOpts, ShellPhase, TermEvent};

    fn start(cols: u16, rows: u16) -> (PortSession<fake::FakePort>, FakeChild) {
        let (port, child) = fake(true);
        let s = PortSession::start(port, Size { cols, rows }).expect("start");
        (s, child)
    }

    fn text(s: &PortSession<fake::FakePort>) -> String {
        s.screen().cells.iter().map(|c| c.ch).collect()
    }

    fn wait_text(s: &PortSession<fake::FakePort>, needle: &str) {
        assert!(
            wait_for(|| text(s).contains(needle)),
            "{needle:?} never appeared"
        );
    }

    #[test]
    fn output_reaches_screen() {
        let (s, child) = start(40, 10);
        child.emit(b"hello port");
        wait_text(&s, "hello port");
        assert_eq!(s.pid(), Some(FAKE_PID as i32));
        assert_eq!(s.foreground_pgid(), None);
        assert_eq!(s.exited(), None);
    }

    #[test]
    fn write_reaches_child_input() {
        let (s, child) = start(40, 10);
        s.write(b"ls\r").expect("write");
        assert!(child.wait_input(b"ls\r"));
    }

    #[test]
    fn startup_dsr_is_answered() {
        let (_s, child) = start(40, 10);
        child.emit(b"\x1b[6n");
        assert!(child.wait_input(b"\x1b[1;1R"), "no cursor position report");
    }

    #[test]
    fn resize_updates_grid_and_port() {
        let (s, child) = start(40, 10);
        s.resize(Size {
            cols: 100,
            rows: 30,
        })
        .expect("resize");
        assert_eq!(
            s.screen().size,
            Size {
                cols: 100,
                rows: 30
            }
        );
        // Clamped like the Unix session.
        s.resize(Size { cols: 0, rows: 0 }).expect("resize");
        assert_eq!(
            *lock(&child.resizes),
            vec![
                Size {
                    cols: 100,
                    rows: 30
                },
                Size { cols: 2, rows: 1 }
            ]
        );
    }

    #[test]
    fn exit_closes_port_and_reader_ends() {
        let (s, child) = start(40, 10);
        let wakeups = Arc::new(AtomicUsize::new(0));
        s.set_wakeup(Box::new({
            let wakeups = Arc::clone(&wakeups);
            move || {
                wakeups.fetch_add(1, Ordering::SeqCst);
            }
        }));
        child.exit(Some(3));
        assert!(wait_for(|| s.exited().is_some()));
        assert_eq!(s.exited(), Some(Exit { code: Some(3) }));
        assert!(wait_for(|| s.reader_finished()), "reader never ended");
        assert_eq!(child.closes.load(Ordering::SeqCst), 1);
        assert!(wait_for(|| wakeups.load(Ordering::SeqCst) > 0));
    }

    #[test]
    fn osc_marks_update_shell_state() {
        let (s, child) = start(40, 10);
        let bytes: &[u8] = b"\x1b]7;file://localhost/C:/a%20b\x07\x1b]133;A\x1b\\$ \x1b]133;B\x07";
        // Split inside sequences; the pause makes separate reads likely.
        for piece in [&bytes[..10], &bytes[10..40], &bytes[40..]] {
            child.emit(piece);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(wait_for(|| s.shell_state().phase == ShellPhase::Input));
        let st = s.shell_state();
        assert_eq!(st.cwd.as_deref(), Some(r"C:\a b"));
        assert!(st.integrated);
        child.emit(b"\x1b]133;C\x07\x1b]133;D;3\x07");
        assert!(wait_for(|| s.shell_state().last_exit == Some(3)));
        assert_eq!(s.shell_state().phase, ShellPhase::Unknown);
        // The marks are not drawn.
        wait_text(&s, "$");
    }

    #[test]
    fn bell_and_title_events_reach_hook() {
        let (s, child) = start(40, 10);
        let events = Arc::new(Mutex::new(Vec::new()));
        s.set_event_hook(Box::new({
            let events = Arc::clone(&events);
            move |e| lock(&events).push(e)
        }));
        child.emit(b"\x1b]0;hello\x07\x07");
        assert!(wait_for(|| lock(&events).len() >= 2));
        assert_eq!(
            *lock(&events),
            vec![TermEvent::Title("hello".into()), TermEvent::Bell]
        );
        assert_eq!(s.title().as_deref(), Some("hello"));
    }

    #[test]
    fn search_and_scroll_work() {
        // `search::tests::finds_visible_and_case`, over the fake port (no ONLCR: CRLF).
        let (s, child) = start(40, 10);
        child.emit(b"hello World\r\nxx world\r\nDONE");
        wait_text(&s, "DONE");
        let o = |case_sensitive| SearchOpts { case_sensitive };
        let m = s.search("world", o(false));
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].line, m[0].col_start, m[0].col_end), (0, 6, 11));
        assert_eq!((m[1].line, m[1].col_start, m[1].col_end), (1, 3, 8));
        let m = s.search("world", o(true));
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].line, 1);
        let (m, _) = s.search_until("world", o(true), &|| false).expect("search");
        assert_eq!(m.len(), 1);

        // History: 30 more lines push the first ones off a 10-row screen.
        for i in 0..30 {
            child.emit(format!("\r\nline{i}").as_bytes());
        }
        wait_text(&s, "line29");
        assert!(wait_for(|| s.history_size() > 0));
        assert!(s.scrolled_rows() > 0);
        s.scroll(3);
        assert_eq!(s.screen().display_offset, 3);
        let m = s.search("hello", o(true));
        assert_eq!(m.len(), 1);
        assert!(m[0].line < 0);
        s.scroll_to(9);
        assert_eq!(s.screen().display_offset, 0);
    }

    #[test]
    fn terminate_result_is_ports() {
        for scripted in [true, false] {
            let (port, child) = fake(scripted);
            let s = PortSession::start(port, Size { cols: 40, rows: 10 }).expect("start");
            assert_eq!(s.terminate(Duration::from_millis(123)), scripted);
            assert_eq!(
                lock(&child.terminates).first(),
                Some(&Duration::from_millis(123))
            );
        }
    }

    #[test]
    fn drop_terminates_then_closes_in_bounded_time() {
        let (s, child) = start(40, 10);
        // The reader never sees EOF, and the child never exits.
        let _keep = child.keep_output_open();
        let started = Instant::now();
        drop(s);
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "drop took {:?}",
            started.elapsed()
        );
        assert!(wait_for(|| lock(&child.calls).len() == 2));
        assert_eq!(*lock(&child.calls), vec!["terminate", "close"]);
        assert_eq!(lock(&child.terminates).first(), Some(&KILL_CONFIRM));
    }

    #[test]
    fn drop_returns_at_once_with_a_slow_terminate() {
        let (port, child) = fake_with(true, Duration::from_millis(1500));
        let s = PortSession::start(port, Size { cols: 40, rows: 10 }).expect("start");
        let _keep = child.keep_output_open();
        let started = Instant::now();
        drop(s);
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "drop took {:?}",
            started.elapsed()
        );
        // The kill still happens, in the background.
        assert!(wait_for(|| *lock(&child.calls) == ["terminate", "close"]));
    }

    #[test]
    fn a_slow_terminate_does_not_block_resize() {
        let (port, child) = fake_with(true, Duration::from_millis(1500));
        let s = PortSession::start(port, Size { cols: 40, rows: 10 }).expect("start");
        std::thread::scope(|scope| {
            scope.spawn(|| s.terminate(KILL_CONFIRM));
            assert!(wait_for(|| lock(&child.calls).contains(&"terminate")));
            let started = Instant::now();
            s.resize(Size { cols: 50, rows: 12 }).expect("resize");
            assert!(
                started.elapsed() < Duration::from_millis(200),
                "resize waited {:?} for terminate",
                started.elapsed()
            );
        });
        assert_eq!(*lock(&child.resizes), vec![Size { cols: 50, rows: 12 }]);
    }

    #[test]
    fn a_dropped_session_releases_the_port_while_the_child_runs() {
        let (s, child) = start(40, 10);
        // The child never exits: the waiter stays blocked in `wait`.
        drop(s);
        assert!(
            wait_for(|| child.port_dropped.load(Ordering::SeqCst)),
            "port kept alive after drop"
        );
    }

    #[test]
    fn a_waiter_panic_still_records_exit_and_closes() {
        let (s, child) = start(40, 10);
        child.panic_waiter();
        assert!(wait_for(|| s.exited().is_some()));
        assert_eq!(s.exited(), Some(Exit { code: None }));
        assert!(wait_for(|| s.reader_finished()), "reader never ended");
        assert_eq!(child.closes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn settle_waits_at_least_quiet_even_with_old_output() {
        let a = OutputActivity::new();
        a.touch();
        std::thread::sleep(Duration::from_millis(30));
        let started = Instant::now();
        a.wait_quiet(Duration::from_millis(80), Duration::from_secs(2));
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(80), "returned after {took:?}");
        assert!(took < Duration::from_millis(500), "took {took:?}");
    }

    #[test]
    fn settle_waits_until_output_stops() {
        let a = Arc::new(OutputActivity::new());
        let quiet = Duration::from_millis(80);
        let started = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                // Output keeps coming for about 300 ms.
                for _ in 0..10 {
                    a.touch();
                    std::thread::sleep(Duration::from_millis(30));
                }
            });
            std::thread::sleep(Duration::from_millis(10));
            a.wait_quiet(quiet, Duration::from_secs(3));
        });
        let took = started.elapsed();
        assert!(
            took >= Duration::from_millis(300),
            "closed mid-output after {took:?}"
        );
        assert!(took < Duration::from_secs(2), "took {took:?}");
    }

    #[test]
    fn settle_is_bounded_by_max() {
        let a = Arc::new(OutputActivity::new());
        let stop = std::sync::atomic::AtomicBool::new(false);
        let started = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !stop.load(Ordering::SeqCst) {
                    a.touch();
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            a.wait_quiet(Duration::from_millis(50), Duration::from_millis(250));
            stop.store(true, Ordering::SeqCst);
        });
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(250), "gave up after {took:?}");
        assert!(took < Duration::from_secs(1), "overran: {took:?}");
    }

    #[test]
    fn activity_reader_touches_on_every_read() {
        let a = Arc::new(OutputActivity::new());
        let before = a.last();
        std::thread::sleep(Duration::from_millis(5));
        let mut r = ActivityReader::new(&b"hello"[..], Arc::clone(&a));
        let mut buf = [0u8; 8];
        assert_eq!(r.read(&mut buf).expect("read"), 5);
        assert_eq!(&buf[..5], b"hello");
        assert!(a.last() > before);
        // EOF is not output.
        let at_eof = a.last();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(r.read(&mut buf).expect("read"), 0);
        assert_eq!(a.last(), at_eof);
    }

    #[test]
    fn drop_while_draining_never_blocks_on_a_full_pipe() {
        /// Like a pseudoconsole whose close flushes a final frame: its drop writes far more
        /// than a pipe holds, so it blocks unless someone reads.
        struct FlushOnDrop(Option<std::io::PipeWriter>);
        impl Drop for FlushOnDrop {
            fn drop(&mut self) {
                if let Some(mut w) = self.0.take() {
                    let _ = w.write_all(&vec![b'x'; 4 << 20]);
                }
            }
        }
        let (r, w) = std::io::pipe().expect("pipe");
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::spawn(move || {
            drop_while_draining(FlushOnDrop(Some(w)), r);
            let _ = done_tx.send(());
        });
        assert!(
            done_rx.recv_timeout(Duration::from_secs(5)).is_ok(),
            "drop blocked on the undrained pipe"
        );
    }

    #[test]
    fn pid_out_of_range_is_none() {
        assert_eq!(pid_i32(Some(u32::MAX)), None);
        assert_eq!(pid_i32(Some(7)), Some(7));
    }
}

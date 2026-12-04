//! A session over any [`PtyPort`]: the platform supplies the pseudoconsole and the child, this
//! module runs the threads and the emulator. Production on Windows (ConPTY); tested everywhere
//! with a fake port over pipes.

// TEMP(W1 T4): nothing outside the tests uses this until T5 adds the Windows session.
#![cfg_attr(not(test), allow(dead_code))]

use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::term::Term;
use anyhow::Context;

use crate::osc::{OscScanner, ShellState};
use crate::screen::{self, Screen, Size};
use crate::search::{self, Match, SearchOpts};
use crate::session::{
    lock, normalize, parse_loop_with, spawn_thread, Dims, EventHook, EventProxy, Exit, Parts,
    TermEvent, Wakeup, WriterMsg,
};

#[cfg(test)]
mod fake;

/// A pseudoconsole with a child running on it.
pub(crate) trait PtyPort: Send + 'static {
    type Reader: std::io::Read + Send + 'static;
    type Writer: std::io::Write + Send + 'static;
    type Waiter: ChildWaiter;
    /// Once, right after spawn.
    fn split(&mut self) -> anyhow::Result<(Self::Reader, Self::Writer, Self::Waiter)>;
    fn resize(&self, size: Size) -> anyhow::Result<()>;
    fn pid(&self) -> Option<u32>;
    /// Close the pseudoconsole: ConPTY only ends the reader's pipe after this. Idempotent.
    fn close(&mut self);
    /// Kill everything the session started; true once confirmed gone within `confirm`.
    fn terminate(&mut self, confirm: Duration) -> bool;
}

pub(crate) trait ChildWaiter: Send + 'static {
    /// Blocks until the child exits.
    fn wait(self) -> Exit;
}

/// Raw chunks buffered between the reader and the parser (as on Unix).
const READ_QUEUE_CHUNKS: usize = 4;

/// How long `Drop` lets the session's processes die before giving up on confirming it (the
/// Unix `kill::KILL_CONFIRM`).
pub(crate) const KILL_CONFIRM: Duration = Duration::from_secs(2);

/// How long `Drop` waits, after terminate and close, for the reader, parser and writer to end.
/// A thread still blocked in its pipe after that is detached: it ends once the pipe breaks.
const JOIN_BOUND: Duration = Duration::from_millis(500);

/// A child on a [`PtyPort`], parsed into an alacritty `Term`.
///
/// Threads: `22nd-pty-reader` (blocking read -> bounded channel, [`READ_QUEUE_CHUNKS`]),
/// `22nd-pty-parser` ([`OscScanner`] then the shared parse loop), `22nd-pty-writer` (owns the
/// port's writer; started first, so the ConPTY `CSI 6n` at startup is answered),
/// `22nd-pty-waiter` (wait -> record the exit -> close the port, which ends the reader).
pub struct PortSession<P: PtyPort> {
    term: Arc<Mutex<Term<EventProxy>>>,
    scrolled: Arc<AtomicU64>,
    port: Arc<Mutex<P>>,
    pid: Option<i32>,
    input: Sender<WriterMsg>,
    exit: Arc<Mutex<Option<Exit>>>,
    shell: Arc<Mutex<ShellState>>,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
    title: Arc<Mutex<Option<String>>>,
    hook: Arc<Mutex<Option<EventHook>>>,
    threads: Threads,
}

/// Handles of the threads started so far. Reader, parser and writer each hold a clone of
/// `done_tx` until they end, so `Drop` can wait for all three with one bounded `recv_timeout`.
#[derive(Default)]
struct Threads {
    reader: Option<JoinHandle<()>>,
    parser: Option<JoinHandle<()>>,
    writer: Option<JoinHandle<()>>,
    waiter: Option<JoinHandle<()>>,
    done_tx: Option<Sender<()>>,
    done_rx: Option<Receiver<()>>,
}

impl<P: PtyPort> PortSession<P> {
    /// Run the session on `port`, whose child was just spawned at `size` (clamped as on Unix).
    /// On error the port is terminated and closed, as on drop.
    pub(crate) fn start(mut port: P, size: Size) -> anyhow::Result<Self> {
        let size = normalize(size);
        let split = port.split().context("split pty port");
        let pid = port.pid().map(|p| p as i32);
        let parts = Parts::new(|proxy| {
            Ok((
                Term::new(crate::term_config(), &Dims::from(size), proxy),
                None,
            ))
        })?;
        let history = lock(&parts.term).grid().history_size() as u64;
        let (done_tx, done_rx) = mpsc::channel::<()>();
        // Built before any thread starts: an early return drops it, and `Drop` cleans up
        // whatever was started.
        let mut session = PortSession {
            scrolled: Arc::new(AtomicU64::new(history)),
            term: parts.term,
            port: Arc::new(Mutex::new(port)),
            pid,
            input: parts.input,
            exit: Arc::new(Mutex::new(None)),
            shell: Arc::new(Mutex::new(ShellState::default())),
            wakeup: Arc::new(Mutex::new(None)),
            title: parts.title,
            hook: parts.hook,
            threads: Threads {
                done_tx: Some(done_tx),
                done_rx: Some(done_rx),
                ..Threads::default()
            },
        };
        let (reader, writer, waiter) = split?;
        let done_tx = session.threads.done_tx.clone();
        let done = || done_tx.clone();

        let (writer_done, input_rx) = (done(), parts.input_rx);
        session.threads.writer = Some(spawn_thread("22nd-pty-writer", move || {
            let _done = writer_done;
            write_loop(writer, input_rx);
        })?);

        let (chunk_tx, chunk_rx) = mpsc::sync_channel::<Vec<u8>>(READ_QUEUE_CHUNKS);
        let reader_done = done();
        session.threads.reader = Some(spawn_thread("22nd-pty-reader", move || {
            let _done = reader_done;
            read_loop(reader, chunk_tx);
        })?);

        let parser_done = done();
        let term = Arc::clone(&session.term);
        let wakeup = Arc::clone(&session.wakeup);
        let scrolled = Arc::clone(&session.scrolled);
        let shell = Arc::clone(&session.shell);
        session.threads.parser = Some(spawn_thread("22nd-pty-parser", move || {
            let _done = parser_done;
            let mut scanner = OscScanner::new();
            let mut marks = Vec::new();
            parse_loop_with(chunk_rx, term, wakeup, scrolled, |chunk| {
                scanner.feed(chunk, &mut marks);
                if !marks.is_empty() {
                    let mut shell = lock(&shell);
                    for m in marks.drain(..) {
                        shell.apply(&m);
                    }
                }
            });
        })?);

        let exit = Arc::clone(&session.exit);
        let port = Arc::clone(&session.port);
        let wakeup = Arc::clone(&session.wakeup);
        session.threads.waiter = Some(spawn_thread("22nd-pty-waiter", move || {
            let code = waiter.wait();
            *lock(&exit) = Some(code);
            // ConPTY keeps the output pipe open until the pseudoconsole is closed.
            lock(&port).close();
            if let Some(f) = lock(&wakeup).as_ref() {
                f();
            }
        })?);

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
        lock(&self.term).resize(Dims::from(size));
        lock(&self.port).resize(size).context("resize pty")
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

    /// As `Session::search_until`.
    pub fn search_until(
        &self,
        query: &str,
        opts: SearchOpts,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<(Vec<Match>, u64)> {
        search::search_term_until(&self.term, Some(&self.scrolled), query, opts, cancelled)
    }

    /// Rows ever scrolled into history; see `Session::scrolled_rows`.
    pub fn scrolled_rows(&self) -> u64 {
        self.scrolled.load(Ordering::SeqCst)
    }

    /// Rows of scrollback above the live screen (capped at the scrollback size).
    pub fn history_size(&self) -> usize {
        lock(&self.term).grid().history_size()
    }

    /// Scroll so the absolute `line` (negative = history) is visible, centred when it was not.
    pub fn scroll_to(&self, line: i32) {
        search::scroll_term_to(&mut lock(&self.term), line);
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

    /// Called for bell and title changes. Runs on the parser thread under the `Term` lock: it
    /// must not block and must not call back into this session.
    pub fn set_event_hook(&self, f: Box<dyn Fn(TermEvent) + Send + Sync>) {
        *lock(&self.hook) = Some(f);
    }

    /// Called from the parser thread after each chunk of output, on a synchronized-update
    /// timeout and when output ends, and from the waiter thread once the child has exited.
    pub fn set_wakeup(&self, f: Box<dyn Fn() + Send + Sync>) {
        *lock(&self.wakeup) = Some(f);
    }

    /// Kill everything the session started; true once confirmed gone within `confirm`. Blocks
    /// the caller for up to `confirm`.
    pub(crate) fn terminate(&self, confirm: Duration) -> bool {
        lock(&self.port).terminate(confirm)
    }

    #[cfg(test)]
    fn reader_finished(&self) -> bool {
        self.threads
            .reader
            .as_ref()
            .is_some_and(|r| r.is_finished())
    }
}

impl<P: PtyPort> Drop for PortSession<P> {
    /// Terminate (up to [`KILL_CONFIRM`]), close, then wait up to [`JOIN_BOUND`] for the
    /// reader, parser and writer. Never blocks longer; threads still blocked are detached.
    fn drop(&mut self) {
        {
            let mut port = lock(&self.port);
            // Also after the shell exited: on Windows its job may still hold processes.
            let _ = port.terminate(KILL_CONFIRM);
            port.close();
        }
        let _ = self.input.send(WriterMsg::Stop);
        let t = &mut self.threads;
        t.done_tx = None;
        if let Some(done) = t.done_rx.take() {
            // Nothing is ever sent: this returns once every thread holding a sender has ended
            // (disconnected), or at the bound.
            let _ = done.recv_timeout(JOIN_BOUND);
        }
        for handle in [
            t.writer.take(),
            t.parser.take(),
            t.reader.take(),
            t.waiter.take(),
        ]
        .into_iter()
        .flatten()
        {
            // Finished threads are joined at once; the rest are detached.
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }
}

/// Sole owner of the port's writer; preserves the order bytes were queued in. Ends on `Stop`,
/// when every sender is gone, or once the pipe stops accepting writes.
fn write_loop(mut w: impl Write, input: Receiver<WriterMsg>) {
    for msg in input {
        let WriterMsg::Bytes(bytes) = msg else {
            return;
        };
        if w.write_all(&bytes).and_then(|()| w.flush()).is_err() {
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
    use std::time::Instant;

    use super::fake::{fake, wait_for, FakeChild, FAKE_PID};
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
        assert_eq!(*lock(&child.calls), vec!["terminate", "close"]);
        assert_eq!(lock(&child.terminates).first(), Some(&KILL_CONFIRM));
    }
}

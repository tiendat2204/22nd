//! A child process on a PTY, parsed into an alacritty `Term`.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::{Processor, Rgb as VteRgb};
use anyhow::Context;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

use crate::screen::{self, Screen, Size};

/// What to run inside the PTY.
#[derive(Debug, Clone, PartialEq, Eq)]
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

type Wakeup = Box<dyn Fn() + Send + Sync>;

/// Raw PTY chunks buffered between the blocking reader and the parser.
const READ_QUEUE_CHUNKS: usize = 4;

/// Forwards bytes the terminal wants written back to the PTY (e.g. device-attribute replies)
/// to the writer thread. Sending never blocks, so it is safe under the `Term` lock.
#[derive(Clone)]
struct EventProxy {
    input: Sender<Vec<u8>>,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let reply = match event {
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
        let _ = self.input.send(reply.into_bytes());
    }
}

/// Smallest grid we run: 2 columns so a wide character always has room for its spacer.
fn normalize(s: Size) -> Size {
    Size {
        cols: s.cols.max(2),
        rows: s.rows.max(1),
    }
}

/// Grid dimensions for `Term`; built only from a normalized `Size`.
struct Dims {
    cols: usize,
    rows: usize,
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

fn pty_size(s: Size) -> PtySize {
    PtySize {
        rows: s.rows,
        cols: s.cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Lock ignoring poisoning: a panicked reader must not take the UI down with it.
fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn spawn_thread(name: &str, f: impl FnOnce() + Send + 'static) -> anyhow::Result<()> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(f)
        .with_context(|| format!("spawn {name} thread"))?;
    Ok(())
}

/// A running child process attached to a terminal emulator.
///
/// Threads: `22nd-pty-reader` does blocking PTY reads, `22nd-pty-parser` feeds them into the
/// `Term` (and times out synchronized updates), `22nd-pty-writer` owns all PTY writes.
pub struct Session {
    term: Arc<Mutex<Term<EventProxy>>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    input: Sender<Vec<u8>>,
    child: Mutex<Option<Box<dyn Child + Send + Sync>>>,
    exit_code: Mutex<Option<i32>>,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
}

impl Session {
    /// Spawn `cmd` on a new PTY of `size` (clamped to at least 2x1) and start reading its output.
    pub fn spawn(cmd: CommandSpec, size: Size) -> anyhow::Result<Session> {
        let size = normalize(size);
        let pair = native_pty_system()
            .openpty(pty_size(size))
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

        let child = pair
            .slave
            .spawn_command(builder)
            .with_context(|| format!("spawn {}", cmd.program))?;
        // Close our copy of the slave so reads see EOF once the child side is gone.
        drop(pair.slave);

        let reader = pair.master.try_clone_reader().context("clone pty reader")?;
        let writer = pair.master.take_writer().context("take pty writer")?;

        let (input, input_rx) = mpsc::channel::<Vec<u8>>();
        let (chunk_tx, chunk_rx) = mpsc::sync_channel::<Vec<u8>>(READ_QUEUE_CHUNKS);
        let term = Arc::new(Mutex::new(Term::new(
            Config::default(),
            &Dims::from(size),
            EventProxy {
                input: input.clone(),
            },
        )));
        let wakeup: Arc<Mutex<Option<Wakeup>>> = Arc::new(Mutex::new(None));

        spawn_thread("22nd-pty-writer", move || write_loop(writer, input_rx))?;
        spawn_thread("22nd-pty-reader", move || read_loop(reader, chunk_tx))?;
        spawn_thread("22nd-pty-parser", {
            let term = Arc::clone(&term);
            let wakeup = Arc::clone(&wakeup);
            move || parse_loop(chunk_rx, term, wakeup)
        })?;

        Ok(Session {
            term,
            master: Mutex::new(pair.master),
            input,
            child: Mutex::new(Some(child)),
            exit_code: Mutex::new(None),
            wakeup,
        })
    }

    /// Queue raw bytes (already encoded input) for the child. Never blocks on the PTY; fails
    /// only once the PTY can no longer be written.
    pub fn write(&self, bytes: &[u8]) -> anyhow::Result<()> {
        self.input
            .send(bytes.to_vec())
            .map_err(|_| anyhow::anyhow!("pty writer closed"))
    }

    /// Resize both the emulator grid and the PTY (which sends SIGWINCH to the child).
    /// `size` is clamped to at least 2x1.
    pub fn resize(&self, size: Size) -> anyhow::Result<()> {
        let size = normalize(size);
        lock(&self.term).resize(Dims::from(size));
        lock(&self.master)
            .resize(pty_size(size))
            .context("resize pty")?;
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

    /// The child's exit code once it has exited.
    pub fn exited(&self) -> Option<i32> {
        let mut code = lock(&self.exit_code);
        if code.is_none() {
            if let Some(child) = lock(&self.child).as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    *code = Some(status.exit_code() as i32);
                }
            }
        }
        *code
    }

    /// Called from the parser thread after each chunk of output, on a synchronized-update
    /// timeout, and when output ends.
    pub fn set_wakeup(&self, f: Box<dyn Fn() + Send + Sync>) {
        *lock(&self.wakeup) = Some(f);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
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
        }
    }
}

/// Sole owner of PTY writes; preserves the order bytes were queued in. Exits when every sender
/// is gone or the PTY stops accepting writes.
fn write_loop(mut writer: Box<dyn Write + Send>, input: Receiver<Vec<u8>>) {
    for bytes in input {
        if writer
            .write_all(&bytes)
            .and_then(|()| writer.flush())
            .is_err()
        {
            break;
        }
    }
}

/// Blocking PTY reads, handed to the parser; ends on EOF or error.
fn read_loop(mut reader: Box<dyn Read + Send>, chunks: mpsc::SyncSender<Vec<u8>>) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        if chunks.send(buf[..n].to_vec()).is_err() {
            break;
        }
    }
}

fn parse_loop(
    chunks: Receiver<Vec<u8>>,
    term: Arc<Mutex<Term<EventProxy>>>,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
) {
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
            Ok(chunk) => parser.advance(&mut *lock(&term), &chunk),
            Err(RecvTimeoutError::Timeout) => parser.stop_sync(&mut *lock(&term)),
            Err(RecvTimeoutError::Disconnected) => {
                if parser.sync_timeout().sync_timeout().is_some() {
                    parser.stop_sync(&mut *lock(&term));
                }
                notify();
                return;
            }
        }
        notify();
    }
}

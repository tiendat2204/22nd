//! A child process on a PTY, parsed into an alacritty `Term`.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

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
        }
    }
}

type Wakeup = Box<dyn Fn() + Send + Sync>;
type Writer = Arc<Mutex<Box<dyn Write + Send>>>;

/// Collects bytes the terminal wants written back to the PTY (e.g. device-attribute replies).
///
/// The reader thread flushes them after releasing the `Term` lock, so the lock is never held
/// across a PTY write.
#[derive(Clone, Default)]
struct EventProxy {
    replies: Arc<Mutex<Vec<u8>>>,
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
        lock(&self.replies).extend_from_slice(reply.as_bytes());
    }
}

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
            cols: s.cols.max(1) as usize,
            rows: s.rows.max(1) as usize,
        }
    }
}

fn pty_size(s: Size) -> PtySize {
    PtySize {
        rows: s.rows.max(1),
        cols: s.cols.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Lock ignoring poisoning: a panicked reader must not take the UI down with it.
fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A running child process attached to a terminal emulator.
pub struct Session {
    term: Arc<Mutex<Term<EventProxy>>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Writer,
    child: Mutex<Option<Box<dyn Child + Send + Sync>>>,
    exit_code: Mutex<Option<i32>>,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
}

impl Session {
    /// Spawn `cmd` on a new PTY of `size` and start reading its output.
    pub fn spawn(cmd: CommandSpec, size: Size) -> anyhow::Result<Session> {
        let pair = native_pty_system()
            .openpty(pty_size(size))
            .context("open pty")?;

        let mut builder = CommandBuilder::new(&cmd.program);
        builder.args(&cmd.args);
        if let Some(cwd) = &cmd.cwd {
            builder.cwd(cwd);
        }
        builder.env("TERM", "xterm-256color");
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
        let writer: Writer = Arc::new(Mutex::new(
            pair.master.take_writer().context("take pty writer")?,
        ));

        let proxy = EventProxy::default();
        let term = Arc::new(Mutex::new(Term::new(
            Config::default(),
            &Dims::from(size),
            proxy.clone(),
        )));
        let wakeup: Arc<Mutex<Option<Wakeup>>> = Arc::new(Mutex::new(None));

        std::thread::Builder::new()
            .name("22nd-pty-reader".into())
            .spawn({
                let term = Arc::clone(&term);
                let writer = Arc::clone(&writer);
                let wakeup = Arc::clone(&wakeup);
                move || read_loop(reader, term, proxy, writer, wakeup)
            })
            .context("spawn pty reader thread")?;

        Ok(Session {
            term,
            master: Mutex::new(pair.master),
            writer,
            child: Mutex::new(Some(child)),
            exit_code: Mutex::new(None),
            wakeup,
        })
    }

    /// Send raw bytes to the child (already encoded input).
    pub fn write(&self, bytes: &[u8]) -> anyhow::Result<()> {
        let mut w = lock(&self.writer);
        w.write_all(bytes).context("write to pty")?;
        w.flush().context("flush pty")?;
        Ok(())
    }

    /// Resize both the emulator grid and the PTY (which sends SIGWINCH to the child).
    pub fn resize(&self, size: Size) -> anyhow::Result<()> {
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

    /// Called from the reader thread after each chunk of output and when output ends.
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
            let _ = std::thread::Builder::new()
                .name("22nd-pty-reaper".into())
                .spawn(move || {
                    let _ = child.kill();
                    let _ = child.wait();
                });
        }
    }
}

fn read_loop(
    mut reader: Box<dyn Read + Send>,
    term: Arc<Mutex<Term<EventProxy>>>,
    proxy: EventProxy,
    writer: Writer,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
) {
    let mut parser: Processor = Processor::new();
    let mut buf = vec![0u8; 64 * 1024];
    let notify = || {
        if let Some(f) = lock(&wakeup).as_ref() {
            f();
        }
    };
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        {
            let mut term = lock(&term);
            parser.advance(&mut *term, &buf[..n]);
        }
        let replies = std::mem::take(&mut *lock(&proxy.replies));
        if !replies.is_empty() {
            let mut w = lock(&writer);
            let _ = w.write_all(&replies).and_then(|()| w.flush());
        }
        notify();
    }
    notify();
}

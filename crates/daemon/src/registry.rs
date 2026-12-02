//! Every session the daemon owns, and the events clients mirror them by.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use anyhow::anyhow;
use twenty2nd_agent::{ProbeFactory, StatusProbe};
use twenty2nd_proto::{SessionId, SessionInfo, SpawnSpec};
use twenty2nd_term::{Screen, Session, Size};

use crate::kill;
use crate::server::log;

/// How long a killed session gets between SIGHUP and SIGKILL.
pub const KILL_GRACE: Duration = Duration::from_secs(1);

/// Something changed that clients may need to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryEvent {
    /// New output (or scroll/resize): attached clients should send a screen diff.
    Dirty(SessionId),
    /// Spawned, or title, agent status or exit changed.
    Info(SessionInfo),
    Removed(SessionId),
}

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

type Probe = Arc<Mutex<Box<dyn StatusProbe>>>;

struct Entry {
    session: Session,
    tag: String,
    /// Basename of the program, the only part of the command we ever log.
    program: String,
    size: Mutex<Size>,
    probe: Probe,
    /// Last info broadcast; the ticker compares against it.
    last_info: Mutex<Option<SessionInfo>>,
    exit_logged: Mutex<bool>,
}

impl Entry {
    fn info(&self, id: SessionId) -> SessionInfo {
        // Read the pgid before taking the probe lock; session threads take the probe lock too.
        let fg = self.session.foreground_pgid();
        let status = lock(&self.probe).poll(fg, Instant::now());
        SessionInfo {
            id,
            tag: self.tag.clone(),
            title: self.session.title(),
            size: *lock(&self.size),
            exit: self.session.exited(),
            status,
        }
    }

    fn log_exit_once(&self, id: SessionId) {
        let mut logged = lock(&self.exit_logged);
        if *logged {
            return;
        }
        if let Some(exit) = self.session.exited() {
            *logged = true;
            match exit.code {
                Some(code) => log(format_args!("exit id={id} code={code}")),
                None => log(format_args!("exit id={id} code=unknown")),
            }
        }
    }
}

struct Inner {
    next_id: SessionId,
    sessions: BTreeMap<SessionId, Arc<Entry>>,
}

/// Sessions by id. Never waits on a client: events go out through unbounded channels.
pub struct Registry {
    me: Weak<Registry>,
    inner: Mutex<Inner>,
    subscribers: Mutex<Vec<Sender<RegistryEvent>>>,
    probe_factory: ProbeFactory,
}

/// Largest grid the daemon runs; `MAX_COLS * MAX_ROWS` equals `MAX_CELLS`, so clients never
/// refuse a screen we send.
pub const MAX_COLS: u16 = 1000;
pub const MAX_ROWS: u16 = 500;
const _: () = assert!(MAX_COLS as usize * MAX_ROWS as usize <= twenty2nd_proto::MAX_CELLS);

/// Clamp a requested size to what the term crate runs (at least 2x1) and clients accept.
pub fn clamp_size(size: Size) -> Size {
    Size {
        cols: size.cols.clamp(2, MAX_COLS),
        rows: size.rows.clamp(1, MAX_ROWS),
    }
}

fn basename(program: &str) -> String {
    Path::new(program)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Registry {
    /// Empty registry handing out ids from `next_id`.
    pub fn new(next_id: SessionId, probe_factory: ProbeFactory) -> Arc<Registry> {
        Arc::new_cyclic(|me| Registry {
            me: me.clone(),
            inner: Mutex::new(Inner {
                next_id,
                sessions: BTreeMap::new(),
            }),
            subscribers: Mutex::new(Vec::new()),
            probe_factory,
        })
    }

    /// Receive every event from now on; dropped once the receiver is gone.
    pub fn subscribe(&self, tx: Sender<RegistryEvent>) {
        lock(&self.subscribers).push(tx);
    }

    fn broadcast(&self, event: RegistryEvent) {
        lock(&self.subscribers).retain(|tx| tx.send(event.clone()).is_ok());
    }

    fn get(&self, id: SessionId) -> Option<Arc<Entry>> {
        lock(&self.inner).sessions.get(&id).cloned()
    }

    fn entry(&self, id: SessionId) -> anyhow::Result<Arc<Entry>> {
        self.get(id).ok_or_else(|| anyhow!("no such session: {id}"))
    }

    /// The id the next spawn will get.
    pub fn next_id(&self) -> SessionId {
        lock(&self.inner).next_id
    }

    pub fn is_empty(&self) -> bool {
        lock(&self.inner).sessions.is_empty()
    }

    pub fn contains(&self, id: SessionId) -> bool {
        lock(&self.inner).sessions.contains_key(&id)
    }

    pub fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        let id = {
            let mut inner = lock(&self.inner);
            let id = inner.next_id;
            inner.next_id += 1;
            id
        };
        let size = clamp_size(size);
        let program = basename(&spec.command.program);
        let session = Session::spawn(spec.command, size)?;
        let probe: Probe = Arc::new(Mutex::new((self.probe_factory)()));
        session.set_wakeup(Box::new({
            let probe = Arc::clone(&probe);
            let me = self.me.clone();
            move || {
                lock(&probe).on_output(Instant::now());
                if let Some(registry) = me.upgrade() {
                    registry.broadcast(RegistryEvent::Dirty(id));
                }
            }
        }));
        session.set_event_hook(Box::new({
            let probe = Arc::clone(&probe);
            move |event| lock(&probe).on_event(&event, Instant::now())
        }));
        let entry = Arc::new(Entry {
            session,
            tag: spec.tag,
            program,
            size: Mutex::new(size),
            probe,
            last_info: Mutex::new(None),
            exit_logged: Mutex::new(false),
        });
        log(format_args!("spawn id={id} program={}", entry.program));
        let info = entry.info(id);
        *lock(&entry.last_info) = Some(info.clone());
        lock(&self.inner).sessions.insert(id, entry);
        self.broadcast(RegistryEvent::Info(info));
        Ok(id)
    }

    /// Current info of every session, by id.
    pub fn list(&self) -> Vec<SessionInfo> {
        let entries: Vec<(SessionId, Arc<Entry>)> = lock(&self.inner)
            .sessions
            .iter()
            .map(|(id, e)| (*id, Arc::clone(e)))
            .collect();
        entries.iter().map(|(id, e)| e.info(*id)).collect()
    }

    pub fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()> {
        let e = self.entry(id)?;
        lock(&e.probe).on_input(Instant::now());
        e.session.write(bytes)
    }

    pub fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()> {
        let e = self.entry(id)?;
        let size = clamp_size(size);
        e.session.resize(size)?;
        *lock(&e.size) = size;
        self.broadcast(RegistryEvent::Dirty(id));
        Ok(())
    }

    pub fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
        self.entry(id)?.session.scroll(lines);
        self.broadcast(RegistryEvent::Dirty(id));
        Ok(())
    }

    /// Forget the session now and kill its process tree on a background thread.
    pub fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        let entry = lock(&self.inner)
            .sessions
            .remove(&id)
            .ok_or_else(|| anyhow!("no such session: {id}"))?;
        self.broadcast(RegistryEvent::Removed(id));
        std::thread::Builder::new()
            .name("22nd-kill".into())
            .spawn(move || {
                // Also when the leader has already exited: jobs it left in its group or in the
                // PTY's foreground group may still run in the worktree.
                if let Some(pid) = entry.session.pid() {
                    let fg = entry.session.foreground_pgid();
                    kill::terminate_while(pid, fg, KILL_GRACE, || entry.session.exited().is_none());
                }
                entry.log_exit_once(id);
                // Dropping the session reaps the child (or SIGKILLs and reaps it off-thread).
                drop(entry);
            })?;
        Ok(())
    }

    pub fn screen(&self, id: SessionId) -> Option<Screen> {
        self.get(id).map(|e| e.session.screen())
    }

    /// Poll exit, title and agent status of every session; broadcast `Info` for changes.
    pub fn tick(&self) {
        let entries: Vec<(SessionId, Arc<Entry>)> = lock(&self.inner)
            .sessions
            .iter()
            .map(|(id, e)| (*id, Arc::clone(e)))
            .collect();
        for (id, e) in entries {
            let info = e.info(id);
            if info.exit.is_some() {
                e.log_exit_once(id);
            }
            let changed = {
                let mut last = lock(&e.last_info);
                if last.as_ref() == Some(&info) {
                    false
                } else {
                    *last = Some(info.clone());
                    true
                }
            };
            if changed && self.contains(id) {
                self.broadcast(RegistryEvent::Info(info));
            }
        }
    }
}

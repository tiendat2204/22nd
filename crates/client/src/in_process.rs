//! `Backend` that owns sessions in the app process (no daemon): terminals close with the app.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use anyhow::anyhow;
use twenty2nd_agent::{null_probe_factory, ProbeFactory, StatusProbe};
use twenty2nd_proto::{SessionId, SessionInfo, SpawnSpec};
use twenty2nd_term::{Screen, Session, Size};

use crate::backend::{Backend, ConnectionState, Wakeup};

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

type Probe = Arc<Mutex<Box<dyn StatusProbe>>>;

struct Entry {
    session: Session,
    tag: String,
    size: Mutex<Size>,
    probe: Probe,
}

impl Entry {
    fn info(&self, id: SessionId) -> SessionInfo {
        // Read the pgid before taking the probe lock; the probe lock is also taken from session
        // threads.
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
}

struct Inner {
    next_id: SessionId,
    sessions: BTreeMap<SessionId, Arc<Entry>>,
}

/// Sessions live in this process; every call is answered locally.
pub struct InProcessBackend {
    inner: Mutex<Inner>,
    probe_factory: ProbeFactory,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
}

impl Default for InProcessBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl InProcessBackend {
    /// Backend with no agent detection.
    pub fn new() -> Self {
        Self::with_probe(null_probe_factory())
    }

    /// Backend that tracks each session with a probe from `f`.
    pub fn with_probe(f: ProbeFactory) -> Self {
        InProcessBackend {
            inner: Mutex::new(Inner {
                next_id: 1,
                sessions: BTreeMap::new(),
            }),
            probe_factory: f,
            wakeup: Arc::new(Mutex::new(None)),
        }
    }

    fn entry(&self, id: SessionId) -> anyhow::Result<Arc<Entry>> {
        self.get(id).ok_or_else(|| anyhow!("no such session: {id}"))
    }

    fn get(&self, id: SessionId) -> Option<Arc<Entry>> {
        lock(&self.inner).sessions.get(&id).cloned()
    }
}

impl Backend for InProcessBackend {
    fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        let session = Session::spawn(spec.command, size)?;
        let probe: Probe = Arc::new(Mutex::new((self.probe_factory)()));
        session.set_wakeup(Box::new({
            let probe = Arc::clone(&probe);
            let wakeup = Arc::clone(&self.wakeup);
            move || {
                lock(&probe).on_output(Instant::now());
                let f = lock(&wakeup).clone();
                if let Some(f) = f {
                    f();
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
            size: Mutex::new(size),
            probe,
        });
        let mut inner = lock(&self.inner);
        let id = inner.next_id;
        inner.next_id += 1;
        inner.sessions.insert(id, entry);
        Ok(id)
    }

    fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>> {
        let entries: Vec<(SessionId, Arc<Entry>)> = lock(&self.inner)
            .sessions
            .iter()
            .map(|(id, e)| (*id, Arc::clone(e)))
            .collect();
        Ok(entries.iter().map(|(id, e)| e.info(*id)).collect())
    }

    fn attach(&self, id: SessionId) -> anyhow::Result<()> {
        self.entry(id).map(drop)
    }

    fn detach(&self, _id: SessionId) {}

    fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()> {
        let e = self.entry(id)?;
        lock(&e.probe).on_input(Instant::now());
        e.session.write(bytes)
    }

    fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()> {
        let e = self.entry(id)?;
        e.session.resize(size)?;
        *lock(&e.size) = size;
        Ok(())
    }

    fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
        self.entry(id)?.session.scroll(lines);
        Ok(())
    }

    fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        let e = lock(&self.inner)
            .sessions
            .remove(&id)
            .ok_or_else(|| anyhow!("no such session: {id}"))?;
        if e.session.exited().is_none() {
            // The child leads its own process group (setsid on the PTY); hang up the group and
            // the foreground job so the whole tree goes, not just the shell.
            let pid = e.session.pid();
            let fg = e.session.foreground_pgid();
            for pgid in [pid, fg].into_iter().flatten() {
                if pgid > 1 {
                    // SAFETY: plain syscall; a negative pid addresses a process group.
                    unsafe { libc::kill(-pgid, libc::SIGHUP) };
                }
            }
        }
        // Dropping the last reference reaps the child (Session::drop kills and waits off-thread).
        drop(e);
        Ok(())
    }

    fn screen(&self, id: SessionId) -> Option<Screen> {
        self.get(id).map(|e| e.session.screen())
    }

    fn info(&self, id: SessionId) -> Option<SessionInfo> {
        self.get(id).map(|e| e.info(id))
    }

    fn connection(&self) -> ConnectionState {
        ConnectionState::Connected
    }

    fn set_wakeup(&self, f: Wakeup) {
        *lock(&self.wakeup) = Some(f);
    }
}

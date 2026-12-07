//! `Backend` that owns sessions in the app process (no daemon): terminals close with the app.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use anyhow::anyhow;
use twenty2nd_agent::{null_probe_factory, ProbeFactory, StatusProbe};
use twenty2nd_proto::{
    AgentStatus, SessionDetail, SessionId, SessionInfo, SessionReport, SpawnSpec, TermNotice,
};
use twenty2nd_term::{Screen, SearchOpts, Session, ShellState, Size};

use crate::backend::{Backend, ConnectionState, SearchPoll, SearchResult, Wakeup};

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

type Probe = Arc<Mutex<Box<dyn StatusProbe>>>;

struct Entry {
    session: Session,
    tag: String,
    size: Mutex<Size>,
    probe: Probe,
    /// Status as of the ticker's last poll; a difference wakes the UI.
    last_status: Mutex<AgentStatus>,
    /// The newest search's ticket and result, until polled.
    search: Mutex<Option<(u64, SearchResult)>>,
}

impl Entry {
    fn poll(&self) -> AgentStatus {
        // Read the pgid before taking the probe lock; the probe lock is also taken from session
        // threads.
        let fg = self.session.foreground_pgid();
        lock(&self.probe).poll(fg, Instant::now())
    }

    fn info(&self, id: SessionId) -> SessionInfo {
        let status = self.poll();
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

/// How long a killed session gets between SIGHUP and SIGKILL (as in the daemon). Ignored on
/// Windows, where the session's Job Object ends every process at once.
const KILL_GRACE: Duration = Duration::from_secs(1);

/// How often the ticker polls agent status (a status can change without output, e.g.
/// running → waiting once the agent goes quiet).
const TICK: Duration = Duration::from_millis(250);

struct Inner {
    next_id: SessionId,
    sessions: BTreeMap<SessionId, Arc<Entry>>,
    /// A ticker thread is running.
    ticker: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    probe_factory: ProbeFactory,
    wakeup: Arc<Mutex<Option<Wakeup>>>,
    next_ticket: AtomicU64,
}

fn fire(wakeup: &Mutex<Option<Wakeup>>) {
    let f = lock(wakeup).clone();
    if let Some(f) = f {
        f();
    }
}

/// The `kill` error when the session's processes could not be confirmed gone.
fn kill_unconfirmed(id: SessionId) -> anyhow::Error {
    anyhow!("session {id}: its processes were still running after the kill")
}

/// Whether an exited session must still be followed each tick. Unix: its leader's process
/// group still had members (as the daemon's tick does), so `kill` never signals that pgid once
/// it could be reused (see `Session::leader_group_owned`). Windows: never; the session's Job
/// Object holds its processes, there is no pgid to follow.
#[cfg(unix)]
fn still_followed(e: &Entry) -> bool {
    e.session.leader_group_owned()
}

#[cfg(windows)]
fn still_followed(_e: &Entry) -> bool {
    false
}

/// Polls every live session's status each `TICK` and wakes the UI when one changed. On Unix it
/// also keeps following an exited session's process group while it has members (see
/// [`still_followed`]). Runs only while the backend exists and has live sessions or such groups
/// (`spawn` restarts it).
fn tick_loop(shared: Weak<Shared>) {
    loop {
        std::thread::sleep(TICK);
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let live: Vec<Arc<Entry>> = {
            let mut inner = lock(&shared.inner);
            let mut following = false;
            let live: Vec<Arc<Entry>> = inner
                .sessions
                .values()
                .filter(|e| {
                    if e.session.exited().is_none() {
                        return true;
                    }
                    // Once seen empty, the group is never owned again: no need to keep ticking.
                    following |= still_followed(e);
                    false
                })
                .cloned()
                .collect();
            if live.is_empty() && !following {
                inner.ticker = false;
                return;
            }
            live
        };
        let mut changed = false;
        for e in &live {
            let status = e.poll();
            let mut last = lock(&e.last_status);
            if *last != status {
                *last = status;
                changed = true;
            }
        }
        if changed {
            fire(&shared.wakeup);
        }
    }
}

/// Sessions live in this process; every call is answered locally. A ticker thread (only while
/// there are live sessions) wakes the UI on agent status changes that come without output.
pub struct InProcessBackend {
    shared: Arc<Shared>,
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
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner {
                    next_id: 1,
                    sessions: BTreeMap::new(),
                    ticker: false,
                }),
                probe_factory: f,
                wakeup: Arc::new(Mutex::new(None)),
                next_ticket: AtomicU64::new(1),
            }),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        lock(&self.shared.inner)
    }

    fn entry(&self, id: SessionId) -> anyhow::Result<Arc<Entry>> {
        self.get(id).ok_or_else(|| anyhow!("no such session: {id}"))
    }

    fn get(&self, id: SessionId) -> Option<Arc<Entry>> {
        self.inner().sessions.get(&id).cloned()
    }
}

impl Backend for InProcessBackend {
    fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        let session = Session::spawn(spec.command, size)?;
        let probe: Probe = Arc::new(Mutex::new((self.shared.probe_factory)()));
        session.set_wakeup(Box::new({
            let probe = Arc::clone(&probe);
            let wakeup = Arc::clone(&self.shared.wakeup);
            move || {
                lock(&probe).on_output(Instant::now());
                fire(&wakeup);
            }
        }));
        session.set_event_hook(Box::new({
            let probe = Arc::clone(&probe);
            move |event| lock(&probe).on_event(&event, Instant::now())
        }));
        let initial = lock(&probe).poll(session.foreground_pgid(), Instant::now());
        let entry = Arc::new(Entry {
            session,
            tag: spec.tag,
            size: Mutex::new(size),
            probe,
            last_status: Mutex::new(initial),
            search: Mutex::new(None),
        });
        let mut inner = self.inner();
        let id = inner.next_id;
        inner.next_id += 1;
        inner.sessions.insert(id, entry);
        if !inner.ticker {
            let weak = Arc::downgrade(&self.shared);
            // Without a ticker, status changes still show on the next output or repaint.
            inner.ticker = std::thread::Builder::new()
                .name("22nd-status-ticker".into())
                .spawn(move || tick_loop(weak))
                .is_ok();
        }
        Ok(id)
    }

    fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>> {
        let entries: Vec<(SessionId, Arc<Entry>)> = self
            .inner()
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

    /// Same semantics as the daemon's kill, through `twenty2nd_term::kill::terminate_session`:
    /// on Unix SIGHUP the session's process groups, wait [`KILL_GRACE`], SIGKILL what is left;
    /// on Windows terminate the session's Job Object. `Ok` only once every process of the
    /// session is confirmed gone. Blocks for up to about 3 s. The session stays listed (and a
    /// concurrent kill waits the same way) until then; one that cannot be confirmed gone stays
    /// listed and the kill is `Err`.
    fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        let e = self.entry(id)?;
        if !twenty2nd_term::kill::terminate_session(&e.session, KILL_GRACE) {
            return Err(kill_unconfirmed(id));
        }
        let removed = self.inner().sessions.remove(&id);
        // Dropping the last reference reaps the child.
        drop((e, removed));
        Ok(())
    }

    fn scrolled_rows(&self, id: SessionId) -> Option<u32> {
        Some(self.get(id)?.session.scrolled_rows() as u32)
    }

    fn search_start(&self, id: SessionId, query: &str, opts: SearchOpts) -> Option<u64> {
        let e = self.get(id)?;
        // Answered at once, on the caller's thread (no daemon to ask).
        let (matches, base) = e.session.search_until(query, opts, &|| false)?;
        let result = SearchResult {
            matches,
            // Wraps at 2^32 rows; only `line + history` differences matter.
            history: base as u32,
        };
        let ticket = self.shared.next_ticket.fetch_add(1, Ordering::Relaxed);
        *lock(&e.search) = Some((ticket, result));
        Some(ticket)
    }

    fn search_poll(&self, id: SessionId, ticket: u64) -> SearchPoll {
        let Some(e) = self.get(id) else {
            return SearchPoll::Lost;
        };
        let mut slot = lock(&e.search);
        match slot.take() {
            Some((t, result)) if t == ticket => SearchPoll::Ready(result),
            other => {
                *slot = other;
                SearchPoll::Lost
            }
        }
    }

    fn scroll_to(&self, id: SessionId, line: i32, history: u32) -> bool {
        let Some(e) = self.get(id) else {
            return false;
        };
        let before = e.session.screen().display_offset;
        e.session.scroll_to_since(line, history);
        e.session.screen().display_offset != before
    }

    fn screen(&self, id: SessionId) -> Option<Screen> {
        self.get(id).map(|e| e.session.screen())
    }

    fn info(&self, id: SessionId) -> Option<SessionInfo> {
        self.get(id).map(|e| e.info(id))
    }

    fn detail(&self, id: SessionId) -> Option<SessionDetail> {
        let e = self.get(id)?;
        if e.session.exited().is_some() {
            return None;
        }
        twenty2nd_agent::proc_start::foreground_detail(e.session.foreground_pgid()?)
    }

    fn shell_state(&self, id: SessionId) -> Option<ShellState> {
        Some(self.get(id)?.session.shell_state())
    }

    /// Straight from the session's records (no hooks: they need the daemon's socket). Output
    /// already wakes the UI, and records change only with output.
    fn report(&self, id: SessionId) -> Option<SessionReport> {
        let e = self.get(id)?;
        let report = SessionReport {
            program: e.session.program(),
            cwd: e.session.cwd(),
        };
        (report != SessionReport::default()).then_some(report)
    }

    fn take_notices(&self) -> Vec<(SessionId, TermNotice)> {
        let entries: Vec<(SessionId, Arc<Entry>)> = self
            .inner()
            .sessions
            .iter()
            .map(|(id, e)| (*id, Arc::clone(e)))
            .collect();
        entries
            .into_iter()
            .flat_map(|(id, e)| e.session.take_notices().into_iter().map(move |n| (id, n)))
            .collect()
    }

    fn connection(&self) -> ConnectionState {
        ConnectionState::Connected
    }

    fn set_wakeup(&self, f: Wakeup) {
        *lock(&self.shared.wakeup) = Some(f);
    }
}

#[cfg(test)]
mod neutral_tests {
    use super::*;

    /// The kill error names no Unix signal: on Windows the kill is the session's Job Object.
    #[test]
    fn kill_message_is_platform_neutral() {
        let msg = kill_unconfirmed(7).to_string();
        assert_eq!(
            msg,
            "session 7: its processes were still running after the kill"
        );
        assert!(!msg.contains("SIG"));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use twenty2nd_term::CommandSpec;

    fn sleeper() -> SpawnSpec {
        SpawnSpec {
            command: CommandSpec {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), "sleep 30".into()],
                cwd: None,
                env: Vec::new(),
                env_remove: Vec::new(),
            },
            tag: "/w".into(),
        }
    }

    fn sh(script: &str) -> SpawnSpec {
        let mut s = sleeper();
        s.command.args = vec!["-c".into(), script.into()];
        s
    }

    /// A quiet session reports nothing and has no notices.
    #[test]
    fn in_process_quiet_session_reports_nothing() {
        let b = InProcessBackend::new();
        let id = b.spawn(sleeper(), Size { cols: 80, rows: 24 }).unwrap();
        assert_eq!(b.report(id), None);
        assert!(b.take_notices().is_empty());
        assert_eq!(b.report(999), None);
        b.kill(id).unwrap();
    }

    /// Reports and notices come from the session's own records. Needs the Unix session wiring
    /// (S6): until then sessions keep no records.
    #[test]
    #[ignore = "needs S6 (Unix sessions scan OSC 7501 / 9)"]
    fn in_process_serves_reports() {
        use twenty2nd_proto::ProgramState;
        let b = InProcessBackend::new();
        let id = b
            .spawn(
                sh("printf '\\033]7501;state=working:app=x\\033\\\\'; \
                    printf '\\033]9;hello\\007'; sleep 30"),
                Size { cols: 80, rows: 24 },
            )
            .unwrap();
        let start = Instant::now();
        let mut notices = Vec::new();
        while b.report(id).and_then(|r| r.program).is_none() || notices.is_empty() {
            assert!(start.elapsed() < Duration::from_secs(10), "no report");
            notices.extend(b.take_notices());
            std::thread::sleep(Duration::from_millis(20));
        }
        let p = b.report(id).unwrap().program.unwrap();
        assert_eq!(p.state, ProgramState::Working);
        assert_eq!(p.app.as_deref(), Some("x"));
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].0, id);
        assert_eq!(notices[0].1.body, "hello");
        assert!(b.take_notices().is_empty(), "taken once");
        b.kill(id).unwrap();
    }

    fn group_exists(pgid: i32) -> bool {
        // SAFETY: signal 0 only checks existence.
        unsafe { libc::kill(-pgid, 0) == 0 }
    }

    /// Final review I3: `kill` returns `Ok` only once the session's whole process tree is
    /// gone, also when it ignores SIGHUP and left a background job behind; the delete flow
    /// relies on that before removing the worktree.
    #[test]
    fn kill_returns_once_the_process_tree_is_gone() {
        let b = InProcessBackend::new();
        let mut spec = sleeper();
        // Ignoring SIGHUP is inherited by the background job, which stays in the group.
        spec.command.args[1] = "trap '' HUP; sleep 30 & echo up; wait".into();
        let id = b.spawn(spec, Size { cols: 80, rows: 24 }).unwrap();
        let start = Instant::now();
        while !b
            .screen(id)
            .is_some_and(|s| s.cells.iter().any(|c| c.ch == 'u'))
        {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "shell never started"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let pgid = b.get(id).unwrap().session.pid().unwrap();
        b.kill(id).unwrap();
        assert!(
            !group_exists(pgid),
            "kill returned Ok while the process group lived"
        );
        assert!(b.kill(id).is_err(), "a killed session is forgotten");
    }

    #[test]
    fn ticker_runs_only_with_live_sessions() {
        let b = InProcessBackend::new();
        assert!(!b.inner().ticker, "no ticker before any session");
        let id = b.spawn(sleeper(), Size { cols: 80, rows: 24 }).unwrap();
        assert!(b.inner().ticker);
        b.kill(id).unwrap();
        std::thread::sleep(TICK * 3);
        assert!(!b.inner().ticker, "ticker must stop with no live sessions");

        // Restarts on the next spawn, and the thread lets go of the backend when it is dropped.
        let id = b.spawn(sleeper(), Size { cols: 80, rows: 24 }).unwrap();
        assert!(b.inner().ticker);
        let weak = Arc::downgrade(&b.shared);
        drop(b);
        let _ = id;
        std::thread::sleep(TICK * 3);
        assert!(weak.upgrade().is_none(), "ticker keeps the backend alive");
    }

    /// Final review M2: an exited session whose process group lives on (a background job) is
    /// still followed every tick, as the daemon does, so `leader_group_owned` sees the group
    /// empty before its pgid can be reused; the ticker stops only once it is.
    #[test]
    fn ticker_follows_an_exited_leaders_group_until_it_empties() {
        let b = InProcessBackend::new();
        let mut spec = sleeper();
        // Ignoring SIGHUP keeps the job alive when the session leader exits.
        spec.command.args[1] = "trap '' HUP; sleep 1 & exit 0".into();
        let id = b.spawn(spec, Size { cols: 80, rows: 24 }).unwrap();
        let pgid = b.get(id).unwrap().session.pid().unwrap();
        let start = Instant::now();
        while b.get(id).unwrap().session.exited().is_none() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "shell never exited"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(group_exists(pgid), "the background job keeps the group");
        std::thread::sleep(TICK * 2);
        assert!(
            b.inner().ticker,
            "the ticker must keep following an exited leader's live group"
        );
        while group_exists(pgid) {
            assert!(start.elapsed() < Duration::from_secs(5), "job never ended");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(TICK * 3);
        assert!(!b.inner().ticker, "ticker must stop once the group is gone");
        assert!(!b.get(id).unwrap().session.leader_group_owned());
    }
}

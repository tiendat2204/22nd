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

use crate::backend::{Backend, ConnectionState, NoSuchSession, SearchPoll, SearchResult, Wakeup};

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
    /// Closed for Undo Close: running, hidden from `sessions()`, with a deadline and park
    /// order. Killed at the deadline (by the ticker) and dropped with the backend (the app).
    parked: BTreeMap<SessionId, (Arc<Entry>, Instant, u64)>,
    park_seq: u64,
}

/// Kill a parked session's process tree off the caller's thread; dropping it reaps the child.
fn release(e: Arc<Entry>) {
    let spawned = std::thread::Builder::new()
        .name("22nd-park-kill".into())
        .spawn({
            let e = Arc::clone(&e);
            move || {
                twenty2nd_term::kill::terminate_session(&e.session, KILL_GRACE);
            }
        });
    // Without a thread, dropping the session still kills its child.
    drop((spawned, e));
}

/// Start the ticker unless it runs.
fn ensure_ticker(inner: &mut Inner, shared: &Arc<Shared>) {
    if !inner.ticker {
        let weak = Arc::downgrade(shared);
        // Without a ticker, status changes still show on the next output or repaint.
        inner.ticker = std::thread::Builder::new()
            .name("22nd-status-ticker".into())
            .spawn(move || tick_loop(weak))
            .is_ok();
    }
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
        let (live, expired) = {
            let mut inner = lock(&shared.inner);
            let now = Instant::now();
            let due: Vec<SessionId> = inner
                .parked
                .iter()
                .filter(|(_, (_, deadline, _))| *deadline <= now)
                .map(|(id, _)| *id)
                .collect();
            let expired: Vec<Arc<Entry>> = due
                .iter()
                .filter_map(|id| inner.parked.remove(id).map(|(e, ..)| e))
                .collect();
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
            if live.is_empty() && !following && inner.parked.is_empty() {
                inner.ticker = false;
                drop(inner);
                expired.into_iter().for_each(release);
                return;
            }
            (live, expired)
        };
        expired.into_iter().for_each(release);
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

/// In-process sessions get no hook token (hooks report to the daemon's socket), and must not
/// inherit one: an app started from inside a 22nd session has its token and socket in its
/// environment, and an agent here would report as that other session.
fn strip_hook_env(cmd: &mut twenty2nd_term::CommandSpec) {
    use twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV};
    cmd.env
        .retain(|(k, _)| k != HOOK_SOCKET_ENV && k != HOOK_TOKEN_ENV);
    for name in [HOOK_SOCKET_ENV, HOOK_TOKEN_ENV] {
        if !cmd.env_remove.iter().any(|k| k == name) {
            cmd.env_remove.push(name.to_owned());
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
                    parked: BTreeMap::new(),
                    park_seq: 0,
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
    fn spawn(&self, mut spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        strip_hook_env(&mut spec.command);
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
        ensure_ticker(&mut inner, &self.shared);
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
        // A parked session is forgotten at once; one that survives is SIGKILLed on drop.
        let parked = self.inner().parked.remove(&id).map(|(e, ..)| e);
        if let Some(e) = parked {
            return if twenty2nd_term::kill::terminate_session(&e.session, KILL_GRACE) {
                Ok(())
            } else {
                Err(kill_unconfirmed(id))
            };
        }
        let e = self.entry(id)?;
        if !twenty2nd_term::kill::terminate_session(&e.session, KILL_GRACE) {
            return Err(kill_unconfirmed(id));
        }
        let removed = self.inner().sessions.remove(&id);
        // Dropping the last reference reaps the child.
        drop((e, removed));
        Ok(())
    }

    /// As the daemon's park, in memory: the session leaves `sessions()` (and every call by id)
    /// until unparked, is killed at its deadline by the ticker or when the cap pushes it out,
    /// and dies with the app.
    fn park(&self, id: SessionId, ttl: Duration) -> anyhow::Result<()> {
        let mut inner = self.inner();
        if inner.parked.contains_key(&id) {
            return Ok(());
        }
        let e = inner
            .sessions
            .get(&id)
            .cloned()
            .ok_or_else(|| anyhow!(twenty2nd_proto::no_such_session(id)))?;
        if e.session.exited().is_some() {
            anyhow::bail!("session {id} has exited; only a running session can be parked");
        }
        inner.sessions.remove(&id);
        // As the daemon: notices not taken yet are dropped, never brought back by an unpark.
        drop(e.session.take_notices());
        let seq = inner.park_seq;
        inner.park_seq += 1;
        let ttl = ttl.min(Duration::from_secs(
            twenty2nd_proto::MAX_PARK_TTL_SECS.into(),
        ));
        inner.parked.insert(id, (e, Instant::now() + ttl, seq));
        let mut evicted = Vec::new();
        while inner.parked.len() > twenty2nd_proto::MAX_PARKED {
            let oldest = inner
                .parked
                .iter()
                .min_by_key(|(_, (_, _, seq))| *seq)
                .map(|(id, _)| *id);
            if let Some((e, ..)) = oldest.and_then(|o| inner.parked.remove(&o)) {
                evicted.push(e);
            }
        }
        ensure_ticker(&mut inner, &self.shared);
        drop(inner);
        evicted.into_iter().for_each(release);
        Ok(())
    }

    fn unpark(&self, id: SessionId) -> anyhow::Result<()> {
        let mut inner = self.inner();
        match inner.parked.remove(&id) {
            Some((e, deadline, _)) if deadline > Instant::now() => {
                // Notices raised while parked are dropped (the daemon contract).
                drop(e.session.take_notices());
                inner.sessions.insert(id, e);
                drop(inner);
                fire(&self.shared.wakeup);
                Ok(())
            }
            Some((e, ..)) => {
                drop(inner);
                release(e);
                Err(NoSuchSession(id).into())
            }
            None => Err(NoSuchSession(id).into()),
        }
    }

    /// As the daemon's `ListTagged`: every session with exactly this tag, live or parked,
    /// ascending, under one lock (one being killed stays in `sessions` until confirmed gone).
    /// Parked sessions die with the app, so these are always this run's.
    fn tagged_sessions(&self, tag: &str) -> Result<Vec<SessionId>, crate::TaggedError> {
        let inner = self.inner();
        let mut ids: Vec<SessionId> = inner
            .sessions
            .iter()
            .filter(|(_, e)| e.tag == tag)
            .map(|(id, _)| *id)
            .chain(
                inner
                    .parked
                    .iter()
                    .filter(|(_, (e, ..))| e.tag == tag)
                    .map(|(id, _)| *id),
            )
            .collect();
        ids.sort_unstable();
        Ok(ids)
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

    /// Scroll to the previous (`dir < 0`) or next prompt mark; `true` when the viewport moved.
    /// Runs on the caller's thread (the session's own lock only, no I/O); a move wakes the app
    /// like new output, the in-process twin of the daemon's `Dirty`.
    fn jump_prompt(&self, id: SessionId, dir: i8) -> bool {
        let Some(e) = self.get(id) else {
            return false;
        };
        let moved = e.session.jump_prompt(dir);
        if moved {
            fire(&self.shared.wakeup);
        }
        moved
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

    /// A jump with nowhere to go (no marks, unknown session) reports no move.
    #[test]
    fn in_process_jump_prompt_without_marks_is_false() {
        let b = InProcessBackend::new();
        let id = b.spawn(sleeper(), Size { cols: 80, rows: 24 }).unwrap();
        assert!(!b.jump_prompt(id, -1));
        assert!(!b.jump_prompt(id, 1));
        assert!(!b.jump_prompt(999, -1));
        assert_eq!(b.screen(id).unwrap().display_offset, 0);
        b.kill(id).unwrap();
    }

    /// The moving case through the in-process backend: the viewport goes to the prompt above
    /// and the backend says so. Needs the term-side marks (P3).
    #[test]
    fn in_process_jump_prompt_moves_to_the_prompt_above() {
        let b = InProcessBackend::new();
        let id = b
            .spawn(
                sh("printf '\\033]133;A\\007MARK-ONE\\n'; seq 1 100; exec sleep 30"),
                Size { cols: 80, rows: 24 },
            )
            .unwrap();
        let text = |s: &Screen| s.cells.iter().map(|c| c.ch).collect::<String>();
        let start = Instant::now();
        while !b.screen(id).is_some_and(|s| text(&s).contains("100")) {
            assert!(start.elapsed() < Duration::from_secs(5), "output");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(b.jump_prompt(id, -1), "moved to MARK-ONE");
        let scr = b.screen(id).unwrap();
        assert!(scr.display_offset > 0);
        let top: String = scr.cells[..scr.size.cols as usize]
            .iter()
            .map(|c| c.ch)
            .collect();
        assert!(top.starts_with("MARK-ONE"), "{top:?}");
        assert!(!b.jump_prompt(id, -1), "no earlier mark");
        b.kill(id).unwrap();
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

    /// A parent session's hook token and socket (inherited or passed in the spec) never reach
    /// an in-process session.
    #[test]
    fn in_process_sessions_get_no_hook_token() {
        let mut spec =
            sh("echo \"S=[$TWENTY2ND_HOOK_SOCKET] T=[$TWENTY2ND_HOOK_TOKEN]\"; sleep 30");
        spec.command
            .env
            .push(("TWENTY2ND_HOOK_TOKEN".into(), "ab".repeat(16)));
        spec.command.env.push((
            "TWENTY2ND_AGENT_HOOKS".into(),
            "/x/claude-settings.json".into(),
        ));
        // The inherited case: strip_hook_env must also list both for removal.
        let mut probe = spec.command.clone();
        strip_hook_env(&mut probe);
        assert!(probe.env_remove.iter().any(|k| k == "TWENTY2ND_HOOK_TOKEN"));
        assert!(probe
            .env_remove
            .iter()
            .any(|k| k == "TWENTY2ND_HOOK_SOCKET"));
        let b = InProcessBackend::new();
        let id = b.spawn(spec, Size { cols: 80, rows: 24 }).unwrap();
        let start = Instant::now();
        loop {
            let text: String = b
                .screen(id)
                .map(|s| s.cells.iter().map(|c| c.ch).collect())
                .unwrap_or_default();
            if text.contains("S=[") {
                assert!(text.contains("S=[] T=[]"), "{}", text.trim());
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "no output");
            std::thread::sleep(Duration::from_millis(20));
        }
        b.kill(id).unwrap();
    }

    /// As the daemon: notices not taken before a park, or raised while parked, are dropped,
    /// not delivered after the unpark.
    #[test]
    fn park_and_unpark_drop_pending_notices() {
        let b = InProcessBackend::new();
        let id = b
            .spawn(
                sh("printf '\\033]9;before\\007'; echo ready; sleep 1; \\
                    printf '\\033]9;while parked\\007'; echo later; sleep 30"),
                Size { cols: 80, rows: 24 },
            )
            .unwrap();
        let text = |b: &InProcessBackend| -> String {
            b.screen(id)
                .map(|s| s.cells.iter().map(|c| c.ch).collect())
                .unwrap_or_default()
        };
        let start = Instant::now();
        while !text(&b).contains("ready") {
            assert!(start.elapsed() < Duration::from_secs(10), "no output");
            std::thread::sleep(Duration::from_millis(20));
        }
        b.park(id, Duration::from_secs(30)).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        b.unpark(id).unwrap();
        assert!(text(&b).contains("later"), "output while parked happened");
        assert!(b.take_notices().is_empty(), "pending notices dropped");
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

    fn alive(pid: i32) -> bool {
        // SAFETY: signal 0 only checks existence.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    #[test]
    fn in_process_park_hides_and_unpark_restores() {
        let b = InProcessBackend::new();
        let id = b.spawn(sleeper(), Size { cols: 80, rows: 24 }).unwrap();
        b.park(id, Duration::from_secs(30)).unwrap();
        assert!(b.sessions().unwrap().is_empty(), "parked is hidden");
        assert!(b.screen(id).is_none());
        b.unpark(id).unwrap();
        assert_eq!(b.sessions().unwrap().len(), 1);
        assert!(b.unpark(id).unwrap_err().is::<NoSuchSession>());
        b.park(id, Duration::from_secs(30)).unwrap();
        b.kill(id).unwrap();
        assert!(b.unpark(id).unwrap_err().is::<NoSuchSession>());
    }

    /// As the daemon's `ListTagged`: live and parked sessions, only with that exact tag; a
    /// kill takes one out.
    #[test]
    fn in_process_lists_live_and_parked_by_tag() {
        let b = InProcessBackend::new();
        let size = Size { cols: 80, rows: 24 };
        let tagged = |tag: &str| SpawnSpec {
            tag: tag.into(),
            ..sleeper()
        };
        let x1 = b.spawn(tagged("/r/x"), size).unwrap();
        let x2 = b.spawn(tagged("/r/x"), size).unwrap();
        let live = b.spawn(tagged("/r/x"), size).unwrap();
        let y = b.spawn(tagged("/r/y"), size).unwrap();
        for id in [x2, x1, y] {
            b.park(id, Duration::from_secs(30)).unwrap();
        }
        assert_eq!(b.tagged_sessions("/r/x").unwrap(), vec![x1, x2, live]);
        assert_eq!(b.tagged_sessions("/r/y").unwrap(), vec![y]);
        assert!(b.tagged_sessions("/r/x-2").unwrap().is_empty());
        b.kill(x1).unwrap();
        assert_eq!(b.tagged_sessions("/r/x").unwrap(), vec![x2, live]);
        for id in [x2, live, y] {
            b.kill(id).unwrap();
        }
    }

    #[test]
    fn in_process_park_expires_and_is_capped() {
        let b = InProcessBackend::new();
        let id = b.spawn(sleeper(), Size { cols: 80, rows: 24 }).unwrap();
        let pid = b.get(id).unwrap().session.pid().unwrap();
        b.park(id, Duration::from_millis(300)).unwrap();
        let start = Instant::now();
        while alive(pid) {
            assert!(
                start.elapsed() < Duration::from_secs(4),
                "parked child outlived its ttl"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(b.unpark(id).unwrap_err().is::<NoSuchSession>());

        let ids: Vec<SessionId> = (0..=twenty2nd_proto::MAX_PARKED)
            .map(|_| b.spawn(sleeper(), Size { cols: 80, rows: 24 }).unwrap())
            .collect();
        for id in &ids {
            b.park(*id, Duration::from_secs(60)).unwrap();
        }
        assert!(
            b.unpark(ids[0]).unwrap_err().is::<NoSuchSession>(),
            "oldest evicted"
        );
        b.unpark(ids[1]).unwrap();
        for id in &ids[1..] {
            let _ = b.kill(*id);
        }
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

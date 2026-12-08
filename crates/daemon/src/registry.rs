//! Every session the daemon owns, and the events clients mirror them by.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail};
use twenty2nd_agent::{ProbeFactory, StatusProbe};
use twenty2nd_proto::diff::clamp_size;
use twenty2nd_proto::{SessionId, SessionInfo, SessionReport, SpawnSpec, TermNotice};
use twenty2nd_term::{Frozen, Screen, Session, Size};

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
    /// The session's [`SessionReport`] changed: clients send the latest
    /// ([`Registry::report`]). Coalesced like `Dirty`.
    Report(SessionId),
    /// A one-shot terminal notice (OSC 9 / 777). A coalesced subscriber gets at most
    /// [`MAX_QUEUED_NOTICES`] queued at once; more are dropped.
    Notice(SessionId, TermNotice),
    /// The session's listening ports changed (or a client attached): clients send the latest
    /// ([`Registry::ports`]). Coalesced like `Report`.
    Ports(SessionId),
    /// Frames for one connection only, written in order after everything queued on it before
    /// (an `Unpark` answer must follow the `Removed` its park queued). Never broadcast.
    Frames(Vec<twenty2nd_proto::DaemonMsg>),
}

/// Notices a coalesced subscriber may have queued but not taken; later ones are dropped.
pub const MAX_QUEUED_NOTICES: usize = 8;

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

type Probe = Arc<Mutex<Box<dyn StatusProbe>>>;

pub(crate) struct Entry {
    pub(crate) session: Session,
    tag: String,
    size: Mutex<Size>,
    probe: Probe,
    /// Last info broadcast; the ticker compares against it.
    last_info: Mutex<Option<SessionInfo>>,
    exit_logged: Mutex<bool>,
    /// Program report, hook records and hook token (see `report` and `hook`).
    pub(crate) report: Mutex<crate::report::ReportState>,
    /// Listening TCP ports last found by [`Registry::poll_ports`], sorted.
    ports: Mutex<Vec<u16>>,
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

/// What a coalesced subscriber has queued but not yet taken.
#[derive(Default)]
struct Queued {
    dirty: HashSet<SessionId>,
    info: HashMap<SessionId, SessionInfo>,
    report: HashSet<SessionId>,
    ports: HashSet<SessionId>,
    /// `Notice` events sent and not yet taken.
    notices: usize,
}

/// The consumer side of [`Registry::subscribe_coalesced`]: at most one `Dirty` and one `Info`
/// per session sit in the channel at a time, so a client that stops reading costs memory
/// bounded by the number of sessions, not by output.
#[derive(Clone, Default)]
pub struct Coalescer(Arc<Mutex<Queued>>);

impl Coalescer {
    /// Call on receiving `Dirty(id)`, before reading the screen: later output queues a new one.
    pub fn take_dirty(&self, id: SessionId) {
        lock(&self.0).dirty.remove(&id);
    }

    /// Call on receiving `Info(_)` for `id`: the latest info (the event's payload may be older);
    /// `None` when the session was removed meanwhile.
    pub fn take_info(&self, id: SessionId) -> Option<SessionInfo> {
        lock(&self.0).info.remove(&id)
    }

    /// Call on receiving `Report(id)`, before reading the report: a later change queues a new
    /// one.
    pub fn take_report(&self, id: SessionId) {
        lock(&self.0).report.remove(&id);
    }

    /// Call on receiving `Ports(id)`, before reading the ports: a later change queues a new
    /// one.
    pub fn take_ports(&self, id: SessionId) {
        lock(&self.0).ports.remove(&id);
    }

    /// Call on receiving a `Notice`: frees its place in the queue.
    pub fn take_notice(&self) {
        let mut q = lock(&self.0);
        q.notices = q.notices.saturating_sub(1);
    }
}

enum Subscriber {
    /// Every event.
    Plain(Sender<RegistryEvent>),
    Coalesced(Sender<RegistryEvent>, Coalescer),
}

impl Subscriber {
    /// `false` once the receiver is gone.
    fn deliver(&self, event: &RegistryEvent) -> bool {
        match self {
            Subscriber::Plain(tx) => tx.send(event.clone()).is_ok(),
            Subscriber::Coalesced(tx, c) => {
                let send = {
                    let mut q = lock(&c.0);
                    match event {
                        RegistryEvent::Dirty(id) => q.dirty.insert(*id),
                        RegistryEvent::Info(info) => q.info.insert(info.id, info.clone()).is_none(),
                        RegistryEvent::Removed(id) => {
                            q.dirty.remove(id);
                            q.info.remove(id);
                            q.report.remove(id);
                            q.ports.remove(id);
                            true
                        }
                        RegistryEvent::Report(id) => q.report.insert(*id),
                        RegistryEvent::Ports(id) => q.ports.insert(*id),
                        RegistryEvent::Notice(..) => {
                            let room = q.notices < MAX_QUEUED_NOTICES;
                            if room {
                                q.notices += 1;
                            }
                            room
                        }
                        RegistryEvent::Frames(_) => false,
                    }
                };
                // A failed send means the receiver is gone; a skipped one is still alive.
                !send || tx.send(event.clone()).is_ok()
            }
        }
    }
}

/// Told whether a kill was confirmed (`true`: the process tree is gone).
type KillDone = Box<dyn FnOnce(bool) + Send>;

/// A session taken out of `sessions` by a kill whose process tree is not confirmed gone yet.
struct Terminating {
    /// Last info, still answered by `list` (unless parked).
    info: SessionInfo,
    /// Every kill of it so far; all get the one result.
    waiters: Vec<KillDone>,
    /// It was parked: hidden from `list`, and parked again if the kill is not confirmed.
    parked: Option<crate::park::Slot>,
}

/// How a scrollback search ended.
#[derive(Debug, PartialEq, Eq)]
pub enum SearchOutcome {
    /// Matches (top to bottom, capped) and the base their lines are relative to: rows ever
    /// scrolled into history, mod 2^32 (see `Session::search_until`).
    Found(Vec<twenty2nd_term::Match>, u32),
    /// Abandoned because a takeover is draining the daemon; the client should hear that.
    Interrupted,
}

type SearchDone = Box<dyn FnOnce(SearchOutcome) + Send>;

struct SearchJob {
    query: String,
    opts: twenty2nd_term::SearchOpts,
    done: SearchDone,
}

/// One session's search state: a single worker thread at most; a newer request replaces the
/// one waiting (and makes the running scan stop at its next chunk).
#[derive(Default)]
struct SearchSlot {
    /// Bumped by every request; a scan is current only while it holds the latest.
    gen: u64,
    running: bool,
    pending: Option<(u64, SearchJob)>,
}

#[derive(Default)]
struct Searches {
    slots: HashMap<SessionId, SearchSlot>,
    /// Worker threads alive.
    threads: usize,
}

/// Test hook type: `Some(confirmed)` replaces the real termination.
#[cfg(test)]
type TerminateHook = Arc<dyn Fn() -> Option<bool> + Send + Sync>;

/// Searches running at once over all sessions; more are refused with an error.
const MAX_SEARCH_THREADS: usize = 4;

struct Inner {
    next_id: SessionId,
    sessions: BTreeMap<SessionId, Arc<Entry>>,
    /// Being killed: listed, and a kill waits for the running one, until confirmed gone.
    terminating: BTreeMap<SessionId, Terminating>,
    /// Set by `freeze_all` (an upgrade takeover is handing the sessions over): spawns are
    /// refused and `list` also reports `frozen_list`.
    draining: bool,
    /// Spawns that took an id but are not inserted yet; `freeze_all` waits for them.
    spawning: usize,
    frozen_list: Vec<SessionInfo>,
    /// Closed for Undo Close: running, but out of `sessions` (see `park.rs`).
    parked: crate::park::Parking<Arc<Entry>>,
}

/// Sessions by id. Never waits on a client: events go out through unbounded channels.
pub struct Registry {
    me: Weak<Registry>,
    inner: Mutex<Inner>,
    subscribers: Mutex<Vec<Subscriber>>,
    probe_factory: ProbeFactory,
    searches: Mutex<Searches>,
    /// The socket agent hooks report to (exported to sessions that ask for hooks); `None`
    /// until the server set it, and then no session gets a hook token.
    hook_socket: Mutex<Option<PathBuf>>,
    /// Test hook: runs before every search chunk.
    #[cfg(test)]
    search_hook: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Test hook: runs as a scan begins, before it looks the session up.
    #[cfg(test)]
    search_begin_hook: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Test hook: `Some(confirmed)` replaces the real termination of a killed session.
    #[cfg(test)]
    terminate_hook: Mutex<Option<TerminateHook>>,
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
                terminating: BTreeMap::new(),
                draining: false,
                spawning: 0,
                frozen_list: Vec::new(),
                parked: crate::park::Parking::default(),
            }),
            subscribers: Mutex::new(Vec::new()),
            probe_factory,
            searches: Mutex::default(),
            hook_socket: Mutex::new(None),
            #[cfg(test)]
            search_hook: Mutex::new(None),
            #[cfg(test)]
            search_begin_hook: Mutex::new(None),
            #[cfg(test)]
            terminate_hook: Mutex::new(None),
        })
    }

    /// Receive every event from now on; dropped once the receiver is gone.
    pub fn subscribe(&self, tx: Sender<RegistryEvent>) {
        lock(&self.subscribers).push(Subscriber::Plain(tx));
    }

    /// Like [`subscribe`](Self::subscribe), but a `Dirty` or `Info` for a session is not sent
    /// again until the consumer took the previous one through the returned [`Coalescer`].
    /// `Removed` is always sent. Client connections use this.
    pub fn subscribe_coalesced(&self, tx: Sender<RegistryEvent>) -> Coalescer {
        let c = Coalescer::default();
        lock(&self.subscribers).push(Subscriber::Coalesced(tx, c.clone()));
        c
    }

    /// Live subscriptions (client connections and tests).
    #[cfg(test)]
    pub(crate) fn subscriber_count(&self) -> usize {
        lock(&self.subscribers).len()
    }

    pub(crate) fn broadcast(&self, event: RegistryEvent) {
        lock(&self.subscribers).retain(|s| s.deliver(&event));
    }

    pub(crate) fn get(&self, id: SessionId) -> Option<Arc<Entry>> {
        lock(&self.inner).sessions.get(&id).cloned()
    }

    /// Every session a hook report may be for: the live ones and the parked ones (a report
    /// while parked is applied and shows once it is unparked).
    pub(crate) fn hook_entries(&self) -> Vec<(SessionId, Arc<Entry>)> {
        let inner = lock(&self.inner);
        let mut all: Vec<(SessionId, Arc<Entry>)> = inner
            .sessions
            .iter()
            .map(|(id, e)| (*id, Arc::clone(e)))
            .collect();
        for id in inner.parked.ids() {
            if let Some(e) = inner.parked.get(id) {
                all.push((id, Arc::clone(e)));
            }
        }
        all
    }

    /// Broadcast `events` only while `entry` is still the live session `id` (checked under
    /// the registry lock, under which park and kill broadcast `Removed`): nothing of a session
    /// follows its `Removed`.
    pub(crate) fn broadcast_if_live(
        &self,
        id: SessionId,
        entry: &Entry,
        events: Vec<RegistryEvent>,
    ) {
        if events.is_empty() {
            return;
        }
        let inner = lock(&self.inner);
        let live = inner
            .sessions
            .get(&id)
            .is_some_and(|e| std::ptr::eq(Arc::as_ptr(e), entry));
        if live {
            for e in events {
                self.broadcast(e);
            }
        }
        drop(inner);
    }

    /// A parked session's entry (tests).
    #[cfg(test)]
    pub(crate) fn parked_entry_for_test(&self, id: SessionId) -> Option<Arc<Entry>> {
        lock(&self.inner).parked.get(id).cloned()
    }

    /// Where agent hooks report (`daemon.sock`); set once by the server.
    pub fn set_hook_socket(&self, socket: PathBuf) {
        *lock(&self.hook_socket) = Some(socket);
    }

    fn hook_socket(&self) -> Option<PathBuf> {
        lock(&self.hook_socket).clone()
    }

    /// The session's latest program report, as last sent to clients; `None` for an unknown
    /// session.
    pub fn report(&self, id: SessionId) -> Option<SessionReport> {
        self.get(id).map(|e| crate::report::current(&e))
    }

    /// The session's listening ports as last polled; `None` for an unknown session.
    pub fn ports(&self, id: SessionId) -> Option<Vec<u16>> {
        self.get(id).map(|e| lock(&e.ports).clone())
    }

    /// Look up the listening TCP ports of every live session's processes (its session id's
    /// members, `twenty2nd_agent::ports`) and broadcast `Ports` for each session whose set
    /// changed. An exited session has none (its id no longer names its processes). Called by
    /// the ticker every [`crate::server::PORTS_POLL`] while a client is connected; one pass
    /// over the process table, no child process, never on a session thread.
    pub fn poll_ports(&self) {
        let live: Vec<(SessionId, Arc<Entry>)> = lock(&self.inner)
            .sessions
            .iter()
            .map(|(id, e)| (*id, Arc::clone(e)))
            .collect();
        let leader = |e: &Entry| {
            e.session
                .exited()
                .is_none()
                .then(|| e.session.pid())
                .flatten()
                .filter(|&p| p > 1)
        };
        let leaders: Vec<i32> = live.iter().filter_map(|(_, e)| leader(e)).collect();
        let mut found = twenty2nd_agent::ports::listening_ports(&leaders);
        for (id, e) in live {
            let ports = leader(&e)
                .and_then(|p| found.remove(&p))
                .unwrap_or_default();
            let changed = {
                let mut last = lock(&e.ports);
                if *last == ports {
                    false
                } else {
                    *last = ports;
                    true
                }
            };
            if changed {
                self.broadcast_if_live(id, &e, vec![RegistryEvent::Ports(id)]);
            }
        }
    }

    /// The agent conversation the session runs, from its hooks (F1); `None` for none or an
    /// unknown session.
    pub fn resume(&self, id: SessionId) -> Option<twenty2nd_proto::ResumeRef> {
        self.get(id).and_then(|e| crate::report::resume(&e))
    }

    /// The `DaemonMsg::Resume` to send after the session's `Report`, if any: none until a hook
    /// has spoken for the session since this daemon started (`ResumeSlot::said`).
    pub fn resume_msg(&self, id: SessionId) -> Option<twenty2nd_proto::DaemonMsg> {
        let resume = crate::report::resume_said(&*self.get(id)?)?;
        Some(twenty2nd_proto::DaemonMsg::Resume {
            session: id,
            resume,
        })
    }

    fn entry(&self, id: SessionId) -> anyhow::Result<Arc<Entry>> {
        self.get(id)
            .ok_or_else(|| anyhow!(twenty2nd_proto::no_such_session(id)))
    }

    /// The id the next spawn will get.
    pub fn next_id(&self) -> SessionId {
        lock(&self.inner).next_id
    }

    /// Ids are never reused: later spawns get at least `id`.
    pub fn set_next_id(&self, id: SessionId) {
        let mut inner = lock(&self.inner);
        inner.next_id = inner.next_id.max(id);
    }

    /// No sessions (none being killed or parked either) and no takeover in progress.
    pub fn is_empty(&self) -> bool {
        let inner = lock(&self.inner);
        inner.sessions.is_empty()
            && inner.terminating.is_empty()
            && inner.parked.is_empty()
            && !inner.draining
    }

    pub fn contains(&self, id: SessionId) -> bool {
        lock(&self.inner).sessions.contains_key(&id)
    }

    pub fn spawn(&self, mut spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        let id = {
            let mut inner = lock(&self.inner);
            if inner.draining {
                bail!(twenty2nd_proto::DAEMON_DRAINING);
            }
            let id = inner.next_id;
            inner.next_id += 1;
            inner.spawning += 1;
            id
        };
        let size = clamp_size(size);
        // The basename is the only part of the command we ever log.
        let program = basename(&spec.command.program);
        let token = crate::hook::prepare_spawn(&mut spec.command, self.hook_socket().as_deref());
        let session = match Session::spawn(spec.command, size) {
            Ok(s) => s,
            Err(e) => {
                lock(&self.inner).spawning -= 1;
                return Err(e);
            }
        };
        log(format_args!(
            "spawn id={id} program={program} engine={}",
            session.engine().tag()
        ));
        let entry = self.entry_for(id, session, spec.tag, size);
        crate::hook::set_token(&entry, token);
        let info = entry.info(id);
        *lock(&entry.last_info) = Some(info.clone());
        {
            let mut inner = lock(&self.inner);
            inner.sessions.insert(id, Arc::clone(&entry));
            inner.spawning -= 1;
        }
        self.broadcast(RegistryEvent::Info(info));
        // Clients drop a report for a session they have no info of: reports go out from here.
        crate::report::announce(self, id, &entry);
        Ok(id)
    }

    /// Wrap a session: a fresh probe, and hooks that feed it and broadcast `Dirty(id)`.
    fn entry_for(&self, id: SessionId, session: Session, tag: String, size: Size) -> Arc<Entry> {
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
        Arc::new(Entry {
            session,
            tag,
            size: Mutex::new(size),
            probe,
            last_info: Mutex::new(None),
            exit_logged: Mutex::new(false),
            report: Mutex::default(),
            ports: Mutex::default(),
        })
    }

    /// Add a session adopted from another daemon (or re-adopted after a failed takeover)
    /// under its existing id. Clients get its `Info` and a fresh screen.
    pub fn insert_adopted(&self, info: SessionInfo, session: Session) {
        let id = info.id;
        let entry = self.entry_for(id, session, info.tag, info.size);
        {
            // The restored title (a spinner, say) was set before this probe existed. Read it
            // under the probe lock: a newer title takes the same lock after updating it, so
            // it cannot be overwritten by this replay.
            let mut probe = lock(&entry.probe);
            if let Some(title) = entry.session.title() {
                probe.on_event(&twenty2nd_term::TermEvent::Title(title), Instant::now());
            }
        }
        log(format_args!("adopt id={id}"));
        {
            let mut inner = lock(&self.inner);
            inner.next_id = inner.next_id.max(id + 1);
            inner.sessions.insert(id, entry);
        }
        self.tick_one(id);
        if let Some(entry) = self.get(id) {
            crate::report::announce(self, id, &entry);
        }
        self.broadcast(RegistryEvent::Dirty(id));
    }

    /// Start draining (spawns are refused, `list` keeps answering with the sessions being
    /// handed over), take every session out and freeze it. Children are not signalled.
    ///
    /// No registry lock is held while a session freezes: its parser thread may run the
    /// wakeup hook, which broadcasts. A session that cannot be frozen (it has no pid) is
    /// abandoned, not killed, and left out.
    pub fn freeze_all(&self) -> Vec<(SessionInfo, Frozen)> {
        lock(&self.inner).draining = true;
        // Parked sessions never cross a takeover: killed now, then waited for below.
        self.kill_all_parked();
        // From here on `kill_then` refuses new kills. Kills in progress finish first (at most `KILL_GRACE` + `KILL_CONFIRM`): the old
        // daemon `_exit`s once the handoff is done, and a kill thread dying with it would
        // never SIGKILL a child that ignores SIGHUP. An unconfirmed kill puts its session back,
        // to be handed over.
        while {
            let inner = lock(&self.inner);
            inner.spawning > 0 || !inner.terminating.is_empty()
        } {
            std::thread::sleep(Duration::from_millis(2));
        }
        let snapshot: Vec<(SessionId, Arc<Entry>)> = lock(&self.inner)
            .sessions
            .iter()
            .map(|(id, e)| (*id, Arc::clone(e)))
            .collect();
        let infos: BTreeMap<SessionId, SessionInfo> =
            snapshot.iter().map(|(id, e)| (*id, e.info(*id))).collect();
        drop(snapshot);
        let taken = {
            let mut inner = lock(&self.inner);
            let taken = std::mem::take(&mut inner.sessions);
            inner.frozen_list = taken
                .keys()
                .filter_map(|id| infos.get(id).cloned())
                .collect();
            taken
        };
        let mut out = Vec::with_capacity(taken.len());
        for (id, entry) in taken {
            let Entry { session, size, .. } = unwrap_entry(entry);
            let mut info = match infos.get(&id) {
                Some(info) => info.clone(),
                None => SessionInfo {
                    id,
                    tag: String::new(),
                    title: session.title(),
                    size: *lock(&size),
                    exit: None,
                    status: Default::default(),
                },
            };
            match session.freeze() {
                Ok(frozen) => {
                    if let Some(e) = &frozen.state_error {
                        log(format_args!(
                            "freeze id={id}: screen not saved, handing over a blank one: {e}"
                        ));
                    }
                    info.exit = frozen.exit.or(info.exit);
                    out.push((info, frozen));
                }
                Err(e) => log(format_args!("freeze id={id} failed, left running: {e:#}")),
            }
        }
        out
    }

    /// Leave draining: spawns work again and `list` reports the live sessions.
    pub fn end_draining(&self) {
        let mut inner = lock(&self.inner);
        inner.draining = false;
        inner.frozen_list.clear();
    }

    /// Current info of every session, by id. Complete at every point of a takeover: the live
    /// sessions (before `freeze_all` takes them out, or once a rollback put them back) plus
    /// the frozen ones being handed over. A client drops what is not listed, so a session
    /// left out here would look gone and its worktree safe to delete.
    pub fn list(&self) -> Vec<SessionInfo> {
        let inner = lock(&self.inner);
        let entries: Vec<(SessionId, Arc<Entry>)> = inner
            .sessions
            .iter()
            .map(|(id, e)| (*id, Arc::clone(e)))
            .collect();
        let frozen: Vec<SessionInfo> = inner
            .frozen_list
            .iter()
            .filter(|s| !inner.sessions.contains_key(&s.id))
            .cloned()
            .collect();
        let terminating: Vec<SessionInfo> = inner
            .terminating
            .values()
            .filter(|t| t.parked.is_none())
            .map(|t| t.info.clone())
            .collect();
        drop(inner);
        let mut list: Vec<SessionInfo> = entries.iter().map(|(id, e)| e.info(*id)).collect();
        list.extend(frozen);
        list.extend(terminating);
        list.sort_by_key(|s| s.id);
        list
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

    /// Ask the program in the PTY's foreground to repaint: SIGWINCH to its foreground process
    /// group (`tcgetpgrp` on the master), without resizing anything. Neither the PTY size nor
    /// the emulator grid changes, so nothing on screen is lost if the program does not redraw.
    pub fn nudge_repaint(&self, id: SessionId) -> anyhow::Result<()> {
        let e = self.entry(id)?;
        let Some(pgid) = e.session.foreground_pgid().filter(|&g| g > 1) else {
            bail!("session {id} has no foreground process group");
        };
        // SAFETY: plain syscall; a negative pid addresses the PTY's foreground process group,
        // which belongs to this session's terminal.
        if unsafe { libc::kill(-pgid, libc::SIGWINCH) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
    }

    /// The session's foreground process (basename, pid, start time) from the process table.
    /// `None` for an unknown or exited session. Reads no argv.
    pub fn detail(&self, id: SessionId) -> Option<twenty2nd_proto::SessionDetail> {
        let e = self.get(id)?;
        if e.session.exited().is_some() {
            return None;
        }
        twenty2nd_agent::proc_start::foreground_detail(e.session.foreground_pgid()?)
    }

    /// Search the session's scrollback and screen on a worker thread (chunked, so the PTY
    /// reader and other sessions keep going), then `done` there. `Err` for an unknown session
    /// or when [`MAX_SEARCH_THREADS`] searches are already running.
    ///
    /// At most one search runs per session: a newer request for it replaces any waiting one
    /// and stops the running scan at its next chunk; the replaced requests are dropped without
    /// an answer (the client only wants the newest). `done` is also not called when the session
    /// was removed meanwhile. A takeover (`freeze_all`) stops every scan at its next chunk and
    /// they answer [`SearchOutcome::Interrupted`], so a search never delays the handoff by more
    /// than one chunk.
    pub fn search_then(
        &self,
        id: SessionId,
        query: String,
        opts: twenty2nd_term::SearchOpts,
        done: impl FnOnce(SearchOutcome) + Send + 'static,
    ) -> anyhow::Result<()> {
        let entry = self.entry(id)?;
        let job = SearchJob {
            query,
            opts,
            done: Box::new(done),
        };
        let mut st = lock(&self.searches);
        let threads = st.threads;
        let slot = st.slots.entry(id).or_default();
        if !slot.running && threads >= MAX_SEARCH_THREADS {
            if slot.pending.is_none() {
                st.slots.remove(&id);
            }
            bail!("too many searches running; try again");
        }
        slot.gen += 1;
        let gen = slot.gen;
        if slot.running {
            slot.pending = Some((gen, job));
            return Ok(());
        }
        slot.running = true;
        st.threads += 1;
        drop(st);
        let me = self.me.clone();
        let spawned = std::thread::Builder::new()
            .name("22nd-search".into())
            .spawn(move || {
                drop(entry);
                if let Some(registry) = me.upgrade() {
                    registry.search_worker(id, gen, job);
                }
            });
        if let Err(e) = spawned {
            let mut st = lock(&self.searches);
            st.threads -= 1;
            st.slots.remove(&id);
            bail!("spawn search thread: {e}");
        }
        Ok(())
    }

    /// Run `first`, then whatever was requested meanwhile, until nothing waits.
    fn search_worker(&self, id: SessionId, gen: u64, first: SearchJob) {
        let mut next = Some((gen, first));
        while let Some((gen, job)) = next.take() {
            let outcome =
                crate::server::survive("search", || self.run_search(id, gen, &job)).unwrap_or(None);
            if let Some(outcome) = outcome {
                (job.done)(outcome);
            }
            let mut st = lock(&self.searches);
            let slot = st.slots.entry(id).or_default();
            next = slot.pending.take();
            if next.is_none() {
                slot.running = false;
                st.slots.remove(&id);
                st.threads -= 1;
            }
        }
    }

    /// One scan. `None`: nothing to answer (replaced by a newer request, or the session is
    /// gone).
    fn run_search(&self, id: SessionId, gen: u64, job: &SearchJob) -> Option<SearchOutcome> {
        let current = || {
            lock(&self.searches)
                .slots
                .get(&id)
                .is_some_and(|s| s.gen == gen)
        };
        #[cfg(test)]
        if let Some(hook) = lock(&self.search_begin_hook).clone() {
            hook();
        }
        let Some(entry) = self.get(id) else {
            // A takeover may have taken (frozen) the session before this scan began: say so,
            // or a rollback would leave the client waiting for an answer.
            let interrupted = lock(&self.inner).draining && current();
            return interrupted.then_some(SearchOutcome::Interrupted);
        };
        let stop = || {
            #[cfg(test)]
            if let Some(hook) = lock(&self.search_hook).clone() {
                hook();
            }
            !current() || lock(&self.inner).draining || !self.contains(id)
        };
        let found = entry.session.search_until(&job.query, job.opts, &stop);
        // Release the session before answering: a takeover waits for the last holder.
        drop(entry);
        match found {
            // The base wraps at 2^32 rows; only `line + base` differences matter.
            Some((matches, base)) if current() && self.contains(id) => {
                Some(SearchOutcome::Found(matches, base as u32))
            }
            // A takeover takes the session out of the registry (also right after the last
            // chunk), so check it first.
            _ if lock(&self.inner).draining && current() => Some(SearchOutcome::Interrupted),
            _ => None,
        }
    }

    /// Scroll the viewport so `line` is visible: live-relative when `history` rows had been
    /// scrolled into history (mod 2^32), so it is moved by the rows that landed since.
    pub fn scroll_to(&self, id: SessionId, line: i32, history: u32) -> anyhow::Result<()> {
        self.entry(id)?.session.scroll_to_since(line, history);
        self.broadcast(RegistryEvent::Dirty(id));
        Ok(())
    }

    pub fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
        self.entry(id)?.session.scroll(lines);
        self.broadcast(RegistryEvent::Dirty(id));
        Ok(())
    }

    /// Kill the session's process tree on a background thread. The session no longer takes
    /// input, but stays listed until its processes are confirmed gone (see
    /// [`kill_then`](Self::kill_then)).
    ///
    /// Refused while a takeover drains the daemon: the session is frozen and on its way to the
    /// new daemon, which serves (and can kill) it once the handoff is done.
    pub fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        self.kill_then(id, |_| {})
    }

    /// [`kill`](Self::kill), then `done(confirmed)` on the kill thread once termination is
    /// over: `true` when the leader and every signalled process group are gone (after a
    /// SIGKILL if they ignored SIGHUP), `false` when that could not be confirmed in time (the
    /// session is then live and listed again, and a later kill retries). Not called when the
    /// kill is refused (`Err`).
    ///
    /// Until termination is over the session is "terminating": `list` still reports it,
    /// `Removed` is not broadcast yet, and another kill of it (from any client) is not told
    /// "no such session" but waits for the same result. A client deleting a worktree therefore
    /// never sees a session as gone while its agent is still exiting.
    pub fn kill_then(
        &self,
        id: SessionId,
        done: impl FnOnce(bool) + Send + 'static,
    ) -> anyhow::Result<()> {
        let entry = Self::begin_kill(&mut lock(&self.inner), id, false, Box::new(done))?;
        match entry {
            Some(entry) => self.run_kill(id, entry),
            None => Ok(()),
        }
    }

    /// Under the registry lock: move `id` (a live or, with `parked_only`, only a parked
    /// session) into `terminating` with `done` as its first waiter, and return its entry for
    /// [`run_kill`](Self::run_kill). `None` when a kill of it is already running (`done` then
    /// waits for that one).
    fn begin_kill(
        inner: &mut Inner,
        id: SessionId,
        parked_only: bool,
        done: KillDone,
    ) -> anyhow::Result<Option<Arc<Entry>>> {
        if let Some(t) = inner.terminating.get_mut(&id) {
            t.waiters.push(done);
            return Ok(None);
        }
        // While draining, the session is (or is about to be) frozen for the new daemon,
        // and `freeze_all` only waits for kills that started before it.
        if inner.draining
            && (inner.sessions.contains_key(&id) || inner.frozen_list.iter().any(|s| s.id == id))
        {
            bail!("session {id} is being handed over to a new daemon; try again");
        }
        let live = if parked_only {
            None
        } else {
            inner.sessions.remove(&id)
        };
        let (entry, parked) = match live {
            Some(entry) => (entry, None),
            None => match inner.parked.take(id) {
                Some((entry, slot)) => (entry, Some(slot)),
                None => bail!(twenty2nd_proto::no_such_session(id)),
            },
        };
        let info = lock(&entry.last_info)
            .clone()
            .unwrap_or_else(|| SessionInfo {
                id,
                tag: entry.tag.clone(),
                title: None,
                size: *lock(&entry.size),
                exit: None,
                status: Default::default(),
            });
        inner.terminating.insert(
            id,
            Terminating {
                info,
                waiters: vec![done],
                parked,
            },
        );
        Ok(Some(entry))
    }

    /// Terminate an entry [`begin_kill`](Self::begin_kill) moved into `terminating`, on a kill
    /// thread that ends in `finish_kill`.
    fn run_kill(&self, id: SessionId, entry: Arc<Entry>) -> anyhow::Result<()> {
        let me = self.me.clone();
        #[cfg(test)]
        let hook = lock(&self.terminate_hook).clone();
        let spawned = std::thread::Builder::new()
            .name("22nd-kill".into())
            .spawn(move || {
                // Also when the leader has already exited: jobs it left in its group or in the
                // PTY's foreground group may still run in the worktree.
                // A panic must still answer every waiter (as not confirmed).
                let terminate = || kill::terminate(&entry.session, KILL_GRACE);
                #[cfg(test)]
                let terminate = || hook.as_ref().and_then(|h| h()).unwrap_or_else(terminate);
                let confirmed = crate::server::survive("kill", terminate).unwrap_or(false);
                entry.log_exit_once(id);
                match me.upgrade() {
                    Some(registry) => registry.finish_kill(id, confirmed, entry),
                    // Dropping the session reaps the child (or SIGKILLs and reaps it
                    // off-thread).
                    None => drop(entry),
                }
            });
        if let Err(e) = spawned {
            // The session (moved into the closure) was dropped, which SIGKILLs its child; it
            // could not be confirmed gone. This caller hears it once, through `Err`: its own
            // waiter (the first) is dropped uncalled. Kills that joined meanwhile hear `false`.
            let mut waiters = lock(&self.inner)
                .terminating
                .remove(&id)
                .map(|t| t.waiters)
                .unwrap_or_default();
            if !waiters.is_empty() {
                drop(waiters.remove(0));
            }
            self.broadcast(RegistryEvent::Removed(id));
            for done in waiters {
                done(false);
            }
            return Err(e.into());
        }
        Ok(())
    }

    /// Termination of `id` is over; answer every kill of it. Confirmed: stop listing it and
    /// tell clients. Not confirmed (a process may still run, say in uninterruptible sleep):
    /// the session goes back to the live ones, still listed and killable again, as the
    /// in-process backend does; dropping it here would hide a running process from the client
    /// and let a retried delete go ahead. During a takeover it is then handed over.
    ///
    /// A parked session whose kill is not confirmed is parked again (its deadline retries
    /// the kill), or, during a takeover, put back with the live ones to be handed over rather
    /// than abandoned.
    fn finish_kill(&self, id: SessionId, confirmed: bool, entry: Arc<Entry>) {
        let (waiters, reparked) = {
            let mut inner = lock(&self.inner);
            let (waiters, parked) = inner
                .terminating
                .remove(&id)
                .map(|t| (t.waiters, t.parked))
                .unwrap_or_default();
            // `Some(true)`: parked again to retry later; `Some(false)`: given up.
            let mut reparked = None;
            if !confirmed {
                match parked {
                    Some(slot) if !inner.draining => match slot.after_failed_kill(Instant::now()) {
                        Some(slot) => {
                            inner.parked.restore(id, Arc::clone(&entry), slot);
                            reparked = Some(true);
                        }
                        None => reparked = Some(false),
                    },
                    _ => {
                        inner.sessions.insert(id, Arc::clone(&entry));
                    }
                }
            }
            (waiters, reparked)
        };
        if let Some(retry) = reparked {
            if retry {
                log(format_args!(
                    "kill id={id} not confirmed, kept parked to retry"
                ));
            } else {
                log(format_args!(
                    "kill id={id} not confirmed after {} tries, parked session dropped",
                    crate::park::PARK_KILL_TRIES
                ));
            }
            // Given up: dropping the last reference SIGKILLs and reaps the leader off-thread.
            drop(entry);
        } else if confirmed {
            // Dropping the session reaps the child (or SIGKILLs and reaps it off-thread).
            drop(entry);
            self.broadcast(RegistryEvent::Removed(id));
        } else {
            log(format_args!("kill id={id} not confirmed, session kept"));
            let info = entry.info(id);
            *lock(&entry.last_info) = Some(info.clone());
            drop(entry);
            self.broadcast(RegistryEvent::Info(info));
        }
        for done in waiters {
            done(confirmed);
        }
    }

    pub fn screen(&self, id: SessionId) -> Option<Screen> {
        self.get(id).map(|e| e.session.screen())
    }

    /// The screen and the rows ever scrolled into history it was taken at (mod 2^32, the base
    /// of a search's `history`), sampled together.
    pub fn screen_counted(&self, id: SessionId) -> Option<(Screen, u32)> {
        let (screen, scrolled) = self.get(id)?.session.screen_counted();
        Some((screen, scrolled as u32))
    }

    /// Kill parked sessions whose deadline passed; poll exit, title and agent status of every
    /// session; broadcast `Info` for changes.
    pub fn tick(&self) {
        self.expire_parked(Instant::now());
        let ids: Vec<SessionId> = lock(&self.inner).sessions.keys().copied().collect();
        for id in ids {
            self.tick_one(id);
        }
    }

    fn tick_one(&self, id: SessionId) {
        let Some(e) = self.get(id) else {
            return;
        };
        crate::report::on_tick(self, id, &e);
        let info = e.info(id);
        if info.exit.is_some() {
            e.log_exit_once(id);
            // Keep following the exited leader's group, so a later kill knows whether that
            // pgid is still this session's (see `Session::leader_group_owned`).
            e.session.leader_group_owned();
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
        drop(e);
        if changed {
            // Checked and sent under the registry lock: a park in between would otherwise
            // send `Removed` before this `Info`, bringing the session back on every client.
            let inner = lock(&self.inner);
            if inner.sessions.contains_key(&id) {
                self.broadcast(RegistryEvent::Info(info));
            }
        }
    }
}

/// Parking for Undo Close (see `park.rs`).
impl Registry {
    /// Park a live session for `ttl` (clamped to `park::MAX_PARK_TTL`): it keeps running, but
    /// leaves `sessions` (so `list`, attach, input, ticks and its `Info` skip it) and every
    /// client is told `Removed`. Past `park::MAX_PARKED` the oldest parked session is killed
    /// (its whole process tree, through the shared kill path).
    /// `Err` for an unknown or exited session or while a takeover drains the daemon; `Ok`
    /// again for one already parked (a retried request; its deadline is kept).
    pub fn park(&self, id: SessionId, ttl: Duration) -> anyhow::Result<()> {
        let entry = {
            let inner = lock(&self.inner);
            if inner.draining {
                bail!(twenty2nd_proto::DAEMON_DRAINING);
            }
            if inner.parked.contains(id) {
                return Ok(());
            }
            inner.sessions.get(&id).cloned()
        };
        let entry = entry.ok_or_else(|| anyhow!(twenty2nd_proto::no_such_session(id)))?;
        // Outside the registry lock, as every other session call.
        if entry.session.exited().is_some() {
            bail!("session {id} has exited; only a running session can be parked");
        }
        let evicted = {
            let mut inner = lock(&self.inner);
            if inner.draining {
                bail!(twenty2nd_proto::DAEMON_DRAINING);
            }
            // Still the same live session (not killed or re-parked meanwhile).
            if !inner
                .sessions
                .get(&id)
                .is_some_and(|e| Arc::ptr_eq(e, &entry))
            {
                bail!(twenty2nd_proto::no_such_session(id));
            }
            // Only once the park is certain: a refused park keeps its notices.
            crate::report::on_park(&entry);
            inner.sessions.remove(&id);
            let over = inner.parked.insert(id, entry, ttl, Instant::now());
            // Under the lock, so no `Info` of it (sent under the lock too) can follow.
            self.broadcast(RegistryEvent::Removed(id));
            Self::begin_parked_kills(&mut inner, over)
        };
        log(format_args!(
            "park id={id} ttl={}s",
            crate::park::clamp_ttl(ttl).as_secs()
        ));
        self.run_parked_kills(evicted, "evicted");
        Ok(())
    }

    /// Bring a parked session back to the live ones, and broadcast its fresh `Info`. Returns
    /// that info, which the asking connection sends before `Unparked`. `no_such_session` for
    /// an id that is not parked, being killed, or past its deadline (then killed now) and
    /// while a takeover drains the daemon (parked sessions are killed then).
    pub fn unpark(&self, id: SessionId) -> anyhow::Result<SessionInfo> {
        let entry = {
            let mut inner = lock(&self.inner);
            let deadline = match inner.parked.deadline(id) {
                Some(d) if !inner.draining => d,
                _ => bail!(twenty2nd_proto::no_such_session(id)),
            };
            if deadline <= Instant::now() {
                let kill = Self::begin_parked_kills(&mut inner, vec![id]);
                drop(inner);
                self.run_parked_kills(kill, "expired");
                bail!(twenty2nd_proto::no_such_session(id));
            }
            let (entry, _) = inner
                .parked
                .take(id)
                .ok_or_else(|| anyhow!(twenty2nd_proto::no_such_session(id)))?;
            // Before it is live again: the ticker must not send notices raised while parked.
            crate::report::on_unpark(&entry);
            inner.sessions.insert(id, Arc::clone(&entry));
            entry
        };
        // Outside the registry lock, as every other `info`.
        let info = entry.info(id);
        *lock(&entry.last_info) = Some(info.clone());
        {
            let inner = lock(&self.inner);
            // Parked or killed again meanwhile (another client): it is not back.
            if !inner
                .sessions
                .get(&id)
                .is_some_and(|e| Arc::ptr_eq(e, &entry))
            {
                bail!(twenty2nd_proto::no_such_session(id));
            }
            // Under the lock: a park right after sends its `Removed` after this `Info`.
            self.broadcast(RegistryEvent::Info(info.clone()));
            // Its report after the `Info`, so other clients take it.
            self.broadcast(RegistryEvent::Report(id));
        }
        log(format_args!("unpark id={id}"));
        Ok(info)
    }

    /// Legacy `ClientMsg::ListParked`: parked sessions tagged `tag`, ascending, those waiting
    /// for their deadline and those parked ones whose kill is under way, as the dev builds that
    /// sent it answered. Not every session of the tag: see [`Registry::tagged`].
    pub fn parked_with_tag(&self, tag: &str) -> Vec<SessionId> {
        let inner = lock(&self.inner);
        let mut ids: Vec<SessionId> = inner
            .parked
            .ids()
            .into_iter()
            .filter(|&id| inner.parked.get(id).is_some_and(|e| e.tag == tag))
            .chain(
                inner
                    .terminating
                    .iter()
                    .filter(|(_, t)| t.parked.is_some() && t.info.tag == tag)
                    .map(|(id, _)| *id),
            )
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Every session tagged `tag` (`ClientMsg::ListTagged`), ascending, read under one lock so
    /// none can move between kinds unseen: live ones, those parked for Undo Close (`list`
    /// leaves them out), those whose kill is under way (from live or parked: a kill of one
    /// waits for that kill), and those frozen for a takeover. Exact tag match: `/r/x-2` is not
    /// `/r/x`. A worktree delete stops these, then asks again to confirm none is left.
    pub fn tagged(&self, tag: &str) -> Vec<SessionId> {
        let inner = lock(&self.inner);
        let mut ids: Vec<SessionId> = inner
            .sessions
            .iter()
            .filter(|(_, e)| e.tag == tag)
            .map(|(id, _)| *id)
            .chain(
                inner
                    .parked
                    .ids()
                    .into_iter()
                    .filter(|&id| inner.parked.get(id).is_some_and(|e| e.tag == tag)),
            )
            .chain(
                inner
                    .terminating
                    .iter()
                    .filter(|(_, t)| t.info.tag == tag)
                    .map(|(id, _)| *id),
            )
            .chain(
                inner
                    .frozen_list
                    .iter()
                    .filter(|s| s.tag == tag)
                    .map(|s| s.id),
            )
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Kill every parked session whose deadline is at or before `now` (from `tick`).
    pub fn expire_parked(&self, now: Instant) {
        let kills = {
            let mut inner = lock(&self.inner);
            let due = inner.parked.due(now);
            if due.is_empty() {
                return;
            }
            Self::begin_parked_kills(&mut inner, due)
        };
        self.run_parked_kills(kills, "expired");
    }

    /// Kill every parked session (a takeover is starting).
    fn kill_all_parked(&self) {
        let kills = {
            let mut inner = lock(&self.inner);
            let ids = inner.parked.ids();
            Self::begin_parked_kills(&mut inner, ids)
        };
        if !kills.is_empty() {
            log(format_args!("takeover: killing {} parked", kills.len()));
        }
        self.run_parked_kills(kills, "takeover");
    }

    /// Under the registry lock: move these parked sessions into `terminating` (one taken by
    /// an unpark meanwhile is left alone). Start them with
    /// [`run_parked_kills`](Self::run_parked_kills) once the lock is released.
    fn begin_parked_kills(inner: &mut Inner, ids: Vec<SessionId>) -> Vec<(SessionId, Arc<Entry>)> {
        ids.into_iter()
            .filter_map(
                |id| match Self::begin_kill(inner, id, true, Box::new(|_| {})) {
                    Ok(Some(entry)) => Some((id, entry)),
                    _ => None,
                },
            )
            .collect()
    }

    fn run_parked_kills(&self, kills: Vec<(SessionId, Arc<Entry>)>, why: &str) {
        for (id, entry) in kills {
            log(format_args!("park id={id} {why}, killing"));
            if let Err(e) = self.run_kill(id, entry) {
                log(format_args!("park id={id} kill failed: {e:#}"));
            }
        }
    }

    /// The pid of a live or parked session's leader.
    #[cfg(test)]
    pub(crate) fn pid_of(&self, id: SessionId) -> Option<i32> {
        let inner = lock(&self.inner);
        match inner.sessions.get(&id) {
            Some(e) => e.session.pid(),
            None => inner.parked.get(id)?.session.pid(),
        }
    }
}

/// Wait until nobody else holds the entry (other holders are short calls such as `screen`).
fn unwrap_entry(mut entry: Arc<Entry>) -> Entry {
    let start = Instant::now();
    let mut warned = false;
    loop {
        match Arc::try_unwrap(entry) {
            Ok(e) => return e,
            Err(e) => entry = e,
        }
        if !warned && start.elapsed() > Duration::from_secs(1) {
            warned = true;
            log(format_args!(
                "freeze: still waiting for a session to be released"
            ));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc;
    use twenty2nd_agent::null_probe_factory;
    use twenty2nd_term::CommandSpec;

    /// One answer holds every session of the tag: live, parked, and being killed (from live
    /// or from parked), so a deleting client's own kill joins a running one and waits. Another
    /// tag's sessions, in each of those states, are never in it.
    #[test]
    fn tagged_lists_live_parked_and_exiting_in_one_answer() {
        let reg = Registry::new(1, null_probe_factory());
        let spawn = |tag: &str| {
            let mut spec = sh("sleep 1000");
            spec.tag = tag.into();
            reg.spawn(spec, Size { cols: 80, rows: 24 }).unwrap()
        };
        let [live, parked, exiting, exiting_parked] = ["/r/x"; 4].map(spawn);
        let [o_live, o_parked, o_exiting] = ["/r/y"; 3].map(spawn);
        for id in [parked, exiting_parked, o_parked] {
            reg.park(id, Duration::from_secs(30)).unwrap();
        }
        // Every kill is held until the gate opens.
        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        let gate = Mutex::new(gate_rx);
        *lock(&reg.terminate_hook) = Some(Arc::new(move || {
            let _ = lock(&gate).recv_timeout(Duration::from_secs(10));
            None
        }));
        let (tx, rx) = mpsc::channel();
        for id in [exiting, exiting_parked, o_exiting] {
            let tx = tx.clone();
            reg.kill_then(id, move |ok| tx.send(ok).unwrap()).unwrap();
        }
        assert_eq!(
            reg.tagged("/r/x"),
            vec![live, parked, exiting, exiting_parked],
            "live, parked and exiting, in one answer"
        );
        assert_eq!(reg.tagged("/r/y"), vec![o_live, o_parked, o_exiting]);
        // The deleting client's kill joins the running one.
        let joined = tx.clone();
        reg.kill_then(exiting_parked, move |ok| joined.send(ok).unwrap())
            .unwrap();
        for _ in 0..3 {
            gate_tx.send(()).unwrap();
        }
        for _ in 0..4 {
            assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap());
        }
        assert_eq!(reg.tagged("/r/x"), vec![live, parked]);
        *lock(&reg.terminate_hook) = None;
        for id in [live, parked, o_live, o_parked] {
            reg.kill(id).unwrap();
        }
    }

    fn sh(script: &str) -> SpawnSpec {
        SpawnSpec {
            command: CommandSpec {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), script.into()],
                cwd: None,
                env: Vec::new(),
                env_remove: Vec::new(),
            },
            tag: "/w".into(),
        }
    }

    /// A session with `lines` rows of scrollback.
    fn session_with_history(reg: &Registry, lines: usize) -> SessionId {
        let id = reg
            .spawn(
                sh(&format!(
                    "for i in $(seq 1 {lines}); do echo \"row $i foo\"; done; sleep 30"
                )),
                Size { cols: 80, rows: 24 },
            )
            .unwrap();
        let start = Instant::now();
        loop {
            let (tx, rx) = mpsc::channel();
            reg.search_then(id, format!("row {lines} "), Default::default(), move |o| {
                let _ = tx.send(o);
            })
            .unwrap();
            if let Ok(SearchOutcome::Found(m, _)) = rx.recv_timeout(Duration::from_secs(5)) {
                if !m.is_empty() {
                    return id;
                }
            }
            assert!(start.elapsed() < Duration::from_secs(10), "no output");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Review 1: fifty rapid searches of one session run on one thread, and only the last is
    /// answered.
    #[test]
    fn rapid_searches_run_one_at_a_time_and_only_the_last_answers() {
        let reg = Registry::new(1, null_probe_factory());
        let id = session_with_history(&reg, 3000);
        // Slow every chunk so the scan outlives the burst; record how many threads ran.
        let peak = Arc::new(AtomicUsize::new(0));
        *lock(&reg.search_hook) = Some(Arc::new({
            let reg = Arc::downgrade(&reg);
            let peak = Arc::clone(&peak);
            move || {
                if let Some(reg) = reg.upgrade() {
                    peak.fetch_max(lock(&reg.searches).threads, Ordering::SeqCst);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }));
        let (tx, rx) = mpsc::channel();
        for n in 0..50u32 {
            let tx = tx.clone();
            reg.search_then(id, "foo".into(), Default::default(), move |o| {
                let _ = tx.send((n, o));
            })
            .unwrap();
        }
        let (n, outcome) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(n, 49, "the newest answered");
        assert!(matches!(outcome, SearchOutcome::Found(..)));
        std::thread::sleep(Duration::from_millis(200));
        assert!(rx.try_recv().is_err(), "an older search answered too");
        assert_eq!(peak.load(Ordering::SeqCst), 1, "one search thread");
        assert_eq!(lock(&reg.searches).threads, 0, "worker exited");
        reg.kill(id).unwrap();
    }

    #[test]
    fn searches_over_the_cap_are_refused() {
        let reg = Registry::new(1, null_probe_factory());
        let ids: Vec<_> = (0..=MAX_SEARCH_THREADS)
            .map(|_| session_with_history(&reg, 300))
            .collect();
        let gate = Arc::new(AtomicBool::new(true));
        *lock(&reg.search_hook) = Some(Arc::new({
            let gate = Arc::clone(&gate);
            move || {
                while gate.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        }));
        let mut results = Vec::new();
        for id in &ids {
            results.push(reg.search_then(*id, "foo".into(), Default::default(), |_| {}));
        }
        gate.store(false, Ordering::SeqCst);
        assert!(results[..MAX_SEARCH_THREADS].iter().all(Result::is_ok));
        assert!(results[MAX_SEARCH_THREADS].is_err(), "fifth refused");
        for id in ids {
            reg.kill(id).unwrap();
        }
    }

    /// Review 2: a takeover is not held up by a long scan; the search answers `Interrupted`.
    #[test]
    fn a_takeover_interrupts_a_running_search() {
        let reg = Registry::new(1, null_probe_factory());
        let id = session_with_history(&reg, 3000);
        // Chunks are bounded by cells (about 800 rows here): make each one slow.
        // Each chunk takes 1 s, so the whole scan takes about 4 s: a freeze that waits for at
        // most the chunk in flight (1 s) plus load slack, and well under the scan, proves it
        // did not wait for the scan.
        *lock(&reg.search_hook) =
            Some(Arc::new(|| std::thread::sleep(Duration::from_millis(1000))));
        let (tx, rx) = mpsc::channel();
        reg.search_then(id, "foo".into(), Default::default(), move |o| {
            let _ = tx.send(o);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let t = Instant::now();
        let frozen = reg.freeze_all();
        assert!(
            t.elapsed() < Duration::from_millis(2600),
            "freeze waited {:?} for the scan",
            t.elapsed()
        );
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(15)).unwrap(),
            SearchOutcome::Interrupted
        );
        for (_, f) in frozen {
            drop(Session::adopt(f));
        }
    }

    /// Final review S7: a search whose session a takeover froze before its worker started is
    /// answered `Interrupted` (a rollback would otherwise leave the client waiting forever).
    #[test]
    fn a_search_frozen_before_it_started_is_interrupted() {
        let reg = Registry::new(1, null_probe_factory());
        let id = session_with_history(&reg, 10);
        *lock(&reg.search_begin_hook) =
            Some(Arc::new(|| std::thread::sleep(Duration::from_millis(200))));
        let (tx, rx) = mpsc::channel();
        reg.search_then(id, "foo".into(), Default::default(), move |o| {
            let _ = tx.send(o);
        })
        .unwrap();
        let frozen = reg.freeze_all();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            SearchOutcome::Interrupted
        );
        for (_, f) in frozen {
            drop(Session::adopt(f));
        }
    }

    /// Review 4: a session removed during the scan gets no answer.
    #[test]
    fn no_answer_for_a_session_removed_during_the_scan() {
        let reg = Registry::new(1, null_probe_factory());
        let id = session_with_history(&reg, 3000);
        // Chunks are bounded by cells (a few hundred rows each here): make each one slow
        // enough that the kill surely lands mid-scan.
        *lock(&reg.search_hook) = Some(Arc::new(|| std::thread::sleep(Duration::from_millis(200))));
        let (tx, rx) = mpsc::channel();
        reg.search_then(id, "foo".into(), Default::default(), move |o| {
            let _ = tx.send(o);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(30));
        reg.kill(id).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(800)).is_err());
    }

    /// Follow-up A: killing a session whose leader was reaped long ago must not signal the
    /// saved pid's group: that pid may since name an unrelated process group. Simulated by
    /// standing in an unrelated group's pgid for the reaped leader's pid.
    #[test]
    fn kill_after_reap_never_signals_reused_pid() {
        use std::os::unix::process::CommandExt;
        struct Reap(std::process::Child);
        impl Drop for Reap {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut unrelated = Reap(
            std::process::Command::new("/bin/sleep")
                .arg("30")
                .process_group(0)
                .spawn()
                .unwrap(),
        );
        let reused = unrelated.0.id() as i32;

        let session = Session::spawn(sh("exit 0").command, Size { cols: 80, rows: 24 }).unwrap();
        let start = Instant::now();
        while session.exited().is_none() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "leader never exited"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!session.leader_group_owned());
        // The session as `kill` sees it, but with the reaped leader's pid now reused.
        struct Reused<'a>(&'a Session, i32);
        impl kill::KillTarget for Reused<'_> {
            fn leader_pid(&self) -> Option<i32> {
                Some(self.1)
            }
            fn leader_group_owned(&self) -> bool {
                self.0.leader_group_owned()
            }
            fn foreground_pgid(&self) -> Option<i32> {
                self.0.foreground_pgid()
            }
            fn leader_alive(&self) -> bool {
                self.0.exited().is_none()
            }
        }
        kill::terminate(&Reused(&session, reused), Duration::from_millis(300));
        std::thread::sleep(Duration::from_millis(100));
        assert!(
            matches!(unrelated.0.try_wait(), Ok(None)),
            "an unrelated process group was signalled"
        );
    }

    /// Final review I4: a session being killed stays listed (and `Removed` is not sent)
    /// until its process tree is confirmed gone, and a second kill meanwhile waits for the
    /// same result instead of hearing "no such session" while the agent still exits.
    #[test]
    fn terminating_session_stays_visible_until_gone() {
        let reg = Registry::new(1, null_probe_factory());
        let (events, rx_events) = mpsc::channel();
        reg.subscribe(events);
        let size = Size { cols: 80, rows: 24 };
        // Ignores SIGHUP: terminating takes the whole grace period, then SIGKILL.
        let id = reg
            .spawn(sh("trap '' HUP; echo up; while :; do sleep 1; done"), size)
            .unwrap();
        let start = Instant::now();
        while !reg
            .screen(id)
            .is_some_and(|s| s.cells.iter().any(|c| c.ch == 'u'))
        {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "shell never started"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let (tx1, rx1) = mpsc::channel();
        reg.kill_then(id, move |ok| tx1.send(ok).unwrap()).unwrap();
        assert!(
            reg.list().iter().any(|s| s.id == id),
            "a terminating session must stay listed"
        );
        let (tx2, rx2) = mpsc::channel();
        reg.kill_then(id, move |ok| tx2.send(ok).unwrap())
            .expect("a second kill while terminating waits for the same result");
        assert!(
            !rx_events
                .try_iter()
                .any(|e| e == RegistryEvent::Removed(id)),
            "Removed sent before the process tree was gone"
        );
        assert!(rx1.recv_timeout(Duration::from_secs(10)).unwrap());
        assert!(rx2.recv_timeout(Duration::from_secs(10)).unwrap());
        assert!(!reg.list().iter().any(|s| s.id == id));
        assert!(rx_events
            .try_iter()
            .any(|e| e == RegistryEvent::Removed(id)));
        assert!(reg.kill(id).is_err(), "gone: no such session");
    }

    /// Daemon audit item 11: a kill that cannot confirm the process tree gone (a child stuck
    /// in uninterruptible sleep) keeps the session listed and live, so the client sees it and a
    /// later kill retries, instead of the session vanishing with its process still running.
    #[test]
    fn unconfirmed_kill_keeps_the_session() {
        let reg = Registry::new(1, null_probe_factory());
        let (events, rx_events) = mpsc::channel();
        reg.subscribe(events);
        let size = Size { cols: 80, rows: 24 };
        let id = reg.spawn(sh("exec cat"), size).unwrap();
        // Stands in for a child SIGKILL cannot end: termination is reported unconfirmed.
        *lock(&reg.terminate_hook) = Some(Arc::new(|| Some(false)));
        let (tx, rx) = mpsc::channel();
        reg.kill_then(id, move |ok| tx.send(ok).unwrap()).unwrap();
        assert!(!rx.recv_timeout(Duration::from_secs(10)).unwrap());
        assert!(
            reg.list().iter().any(|s| s.id == id),
            "an unconfirmed kill dropped the session"
        );
        assert!(
            !rx_events
                .try_iter()
                .any(|e| e == RegistryEvent::Removed(id)),
            "Removed sent for a session whose process may still run"
        );
        assert!(reg.contains(id), "the session must be killable again");
        *lock(&reg.terminate_hook) = None;
        let (tx, rx) = mpsc::channel();
        reg.kill_then(id, move |ok| tx.send(ok).unwrap()).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), "retry");
        assert!(!reg.list().iter().any(|s| s.id == id));
        assert!(rx_events
            .try_iter()
            .any(|e| e == RegistryEvent::Removed(id)));
    }

    /// Review finding I2: a client that never reads must not make its event queue grow with
    /// output; at most one `Dirty`, one `Info` and one `Report` per session wait for it. (The
    /// bound was one `Dirty` and one `Info` before reports existed; a session's exit now also
    /// queues one `Report`: its resume slot goes from unknown to "no conversation", F1.)
    #[test]
    fn stalled_client_memory_is_bounded() {
        let registry = Registry::new(1, null_probe_factory());
        let (tx, rx) = mpsc::channel();
        let _queue = registry.subscribe_coalesced(tx);
        let size = Size { cols: 80, rows: 24 };
        let a = registry.spawn(sh("yes | head -50000"), size).unwrap();
        let b = registry.spawn(sh("yes no | head -50000"), size).unwrap();
        let start = Instant::now();
        while registry.list().iter().any(|i| i.exit.is_none()) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "children never exited"
            );
            registry.tick();
            std::thread::sleep(Duration::from_millis(50));
        }
        registry.tick();
        let queued: Vec<RegistryEvent> = rx.try_iter().collect();
        let mut seen = std::collections::HashSet::new();
        for e in &queued {
            let key = match e {
                RegistryEvent::Dirty(id) => ("dirty", *id),
                RegistryEvent::Info(info) => ("info", info.id),
                RegistryEvent::Report(id) => ("report", *id),
                other => panic!("unexpected event for a stalled client: {other:?}"),
            };
            // One per kind and session however much was written: no growth with output.
            assert!(seen.insert(key), "{key:?} queued twice: {queued:?}");
        }
        assert!(
            queued.len() <= 2 * 3,
            "{} events queued for a stalled client",
            queued.len()
        );
        registry.kill(a).unwrap();
        registry.kill(b).unwrap();
    }

    /// Probe that records every title it was told about.
    struct TitleProbe(Arc<Mutex<Vec<String>>>);
    impl StatusProbe for TitleProbe {
        fn on_output(&mut self, _now: Instant) {}
        fn on_input(&mut self, _now: Instant) {}
        fn on_event(&mut self, event: &twenty2nd_term::TermEvent, _now: Instant) {
            if let twenty2nd_term::TermEvent::Title(t) = event {
                lock(&self.0).push(t.clone());
            }
        }
        fn poll(&mut self, _fg: Option<i32>, _now: Instant) -> twenty2nd_proto::AgentStatus {
            Default::default()
        }
    }

    /// Daemon audit item 14: an adopted session's probe starts from the restored title (a
    /// spinner title present at takeover means Running), not from nothing.
    #[test]
    fn adopted_probe_sees_restored_title() {
        let old = Registry::new(1, null_probe_factory());
        let size = Size { cols: 80, rows: 24 };
        let id = old
            .spawn(
                sh("printf '\\033]0;\\342\\240\\213 work\\007'; exec cat"),
                size,
            )
            .unwrap();
        let start = Instant::now();
        while !old.list().iter().any(|s| s.id == id && s.title.is_some()) {
            assert!(start.elapsed() < Duration::from_secs(10), "title never set");
            std::thread::sleep(Duration::from_millis(10));
        }
        let frozen = old.freeze_all();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let factory: ProbeFactory = Arc::new({
            let seen = Arc::clone(&seen);
            move || Box::new(TitleProbe(Arc::clone(&seen)))
        });
        let new = Registry::new(1, factory);
        for (info, f) in frozen {
            new.insert_adopted(info, Session::adopt(f).unwrap());
        }
        assert_eq!(*lock(&seen), vec!["\u{280B} work".to_owned()]);
        let (tx, rx) = mpsc::channel();
        new.kill_then(id, move |ok| tx.send(ok).unwrap()).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap());
    }

    /// Hardening R2: `list` stays complete through a takeover: before the sessions are taken
    /// out (draining already set), while they are frozen, and while a rollback puts them back.
    #[test]
    fn list_is_complete_throughout_draining() {
        let reg = Registry::new(1, null_probe_factory());
        let size = Size { cols: 80, rows: 24 };
        let id = reg.spawn(sh("exec cat"), size).unwrap();
        // Hold `freeze_all` between setting `draining` and taking the sessions out.
        lock(&reg.inner).spawning = 1;
        let freezer = std::thread::spawn({
            let reg = Arc::clone(&reg);
            move || reg.freeze_all()
        });
        let start = Instant::now();
        while !lock(&reg.inner).draining {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1));
        }
        let ids = |reg: &Registry| reg.list().iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids(&reg), vec![id], "empty list while draining starts");
        lock(&reg.inner).spawning = 0;
        let frozen = freezer.join().unwrap();
        assert_eq!(ids(&reg), vec![id], "frozen session not listed");
        // Roll back, as `handoff::restore` does: re-insert, then end draining.
        for (info, f) in frozen {
            let session = Session::adopt(f).unwrap();
            reg.insert_adopted(info, session);
            assert_eq!(
                ids(&reg),
                vec![id],
                "listed twice or not at all during rollback"
            );
        }
        reg.end_draining();
        assert_eq!(ids(&reg), vec![id]);
        let (tx, rx) = mpsc::channel();
        reg.kill_then(id, move |ok| tx.send(ok).unwrap()).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap());
    }

    /// F6: a listener started by the session's shell (a child, not the leader) shows in
    /// `ports` after a poll, with one `Ports` broadcast; polling again with no change sends
    /// nothing; once it stops listening the set empties.
    #[cfg(target_os = "macos")]
    #[test]
    fn poll_finds_a_child_listener_and_broadcasts_changes_once() {
        let reg = Registry::new(1, null_probe_factory());
        let (tx, rx) = mpsc::channel();
        reg.subscribe(tx);
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let id = reg
            .spawn(
                sh(&format!("nc -l 127.0.0.1 {port}; sleep 30")),
                Size { cols: 80, rows: 24 },
            )
            .unwrap();
        let ports_events = |rx: &mpsc::Receiver<RegistryEvent>| {
            rx.try_iter()
                .filter(|e| *e == RegistryEvent::Ports(id))
                .count()
        };
        let start = Instant::now();
        while reg.ports(id) != Some(vec![port]) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "{:?}",
                reg.ports(id)
            );
            std::thread::sleep(Duration::from_millis(50));
            reg.poll_ports();
        }
        assert_eq!(ports_events(&rx), 1);
        reg.poll_ports();
        assert_eq!(ports_events(&rx), 0, "no change, no event");
        // A connection ends nc; the shell sleeps on without a listener.
        drop(std::net::TcpStream::connect(("127.0.0.1", port)).unwrap());
        let start = Instant::now();
        while reg.ports(id) != Some(Vec::new()) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "{:?}",
                reg.ports(id)
            );
            std::thread::sleep(Duration::from_millis(50));
            reg.poll_ports();
        }
        assert_eq!(ports_events(&rx), 1);
        reg.kill(id).unwrap();
    }
}

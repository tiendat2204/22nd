//! One client connection: handshake, then a reader (the connection thread) and a writer thread.
//!
//! The reader applies requests to the registry and answers them. The writer owns the screens
//! last sent to this client and turns coalesced registry events into `Info`/`Removed` frames and
//! row diffs. A client that stops reading blocks only its own writer (and, for replies, its own
//! reader); the registry never waits on a client.

use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use twenty2nd_proto::frame::{
    decode_payload, encode_frame, read_frame, read_payload, write_frame, FrameError, MAX_FRAME,
};
use twenty2nd_proto::{
    diff, ClientMsg, DaemonMsg, HookReportBody, HookToken, SessionId, PROTOCOL_VERSION,
};
use twenty2nd_term::Screen;

use crate::hook;
use crate::registry::{Coalescer, Registry, RegistryEvent, SearchOutcome};
use crate::server::log;

/// A peer must send `Hello` this soon after connecting.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// A client that accepts no bytes for this long is disconnected (it reconnects when it wakes).
/// (Memory for a stalled client is bounded separately: its event queue is coalesced per
/// session, see `Registry::subscribe_coalesced`.)
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// At most one screen frame per session per this interval.
const MIN_SCREEN_INTERVAL: Duration = Duration::from_millis(16);
/// How often an idle writer checks whether its connection has closed.
const CLOSE_POLL: Duration = Duration::from_millis(500);

/// The protocol version this daemon speaks. Debug builds honour `TWENTY2ND_ADVERTISE_PROTOCOL`
/// so tests can stand in for an older daemon; release builds always use `PROTOCOL_VERSION`.
fn protocol_version() -> u32 {
    #[cfg(debug_assertions)]
    if let Some(v) = std::env::var("TWENTY2ND_ADVERTISE_PROTOCOL")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return v;
    }
    PROTOCOL_VERSION
}

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn reject(stream: &mut UnixStream, message: String) {
    let _ = write_frame(stream, &DaemonMsg::Error { req: None, message });
}

/// What the first frame asked for.
enum First {
    /// A compatible client; `Welcome` and `Epoch` were sent.
    Client,
    /// `ClientMsg::Takeover` from a newer daemon, with its handoff version.
    Takeover(u32),
    /// `ClientMsg::HookReport` from an agent hook: handled, then the connection closes with
    /// nothing sent back (the hook does not wait for a reply).
    Hook(HookToken, HookReportBody),
    /// Refused (an `Error` was sent).
    Rejected,
}

/// Read the first frame. For `Hello`, answer `Welcome` and `Epoch`. A `HookReport` too large
/// to decode is a `Decode` error, so the connection closes without reaching `hook`.
fn handshake(stream: &mut UnixStream, build: &str, epoch: u64) -> Result<First, FrameError> {
    // macOS refuses (EINVAL) once the peer has closed its socket, which a hook does right
    // after writing its one frame. The peer is gone, so nothing more can arrive: read what is
    // buffered without blocking. Any other error ends the connection.
    if let Err(e) = stream.set_read_timeout(Some(HELLO_TIMEOUT)) {
        if e.raw_os_error() != Some(libc::EINVAL) {
            return Err(e.into());
        }
        stream.set_nonblocking(true)?;
    }
    let first: ClientMsg = read_frame(stream, MAX_FRAME)?;
    match first {
        ClientMsg::Hello { protocol, .. } if protocol == protocol_version() => {}
        ClientMsg::Hello { protocol, .. } => {
            reject(
                stream,
                format!(
                    "protocol mismatch: daemon {}, client {protocol}",
                    protocol_version()
                ),
            );
            return Ok(First::Rejected);
        }
        ClientMsg::Takeover {
            handoff_version, ..
        } => {
            stream.set_read_timeout(None)?;
            return Ok(First::Takeover(handoff_version));
        }
        ClientMsg::HookReport { token, report } => return Ok(First::Hook(token, report)),
        _ => {
            reject(stream, "expected Hello".into());
            return Ok(First::Rejected);
        }
    }
    stream.set_read_timeout(None)?;
    write_frame(
        stream,
        &DaemonMsg::Welcome {
            protocol: protocol_version(),
            build: build.to_owned(),
            pid: std::process::id(),
        },
    )?;
    write_frame(stream, &DaemonMsg::Epoch { epoch })?;
    Ok(First::Client)
}

/// The write side of the socket and which sessions this client mirrors. One lock, so a
/// `Detach` processed by the reader is never followed by a screen frame for that session.
struct Out {
    stream: UnixStream,
    /// Attached session → attach generation (bumped on every `Attach`, which forces a full
    /// screen).
    attached: HashMap<SessionId, u64>,
    next_gen: u64,
}

struct Shared {
    out: Mutex<Out>,
    closed: AtomicBool,
}

impl Shared {
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let _ = lock(&self.out).stream.shutdown(Shutdown::Both);
    }

    /// Write one frame; on failure the connection is closed.
    fn send(&self, msg: &DaemonMsg) -> bool {
        let Ok(frame) = encode_frame(msg) else {
            return true;
        };
        let ok = lock(&self.out).stream.write_all(&frame).is_ok();
        if !ok {
            self.close();
        }
        ok
    }
}

/// Serve one connection until the peer goes away. A takeover connection is passed to
/// `takeover` with the peer's handoff version. Stamps the connection now; the accept loop
/// uses [`serve_stamped`] with the stamp taken at accept.
pub fn serve(
    stream: UnixStream,
    registry: Arc<Registry>,
    build: &str,
    epoch: u64,
    takeover: &dyn Fn(UnixStream, u32),
) {
    serve_stamped(
        stream,
        registry,
        build,
        epoch,
        hook::accept_stamp(),
        takeover,
    )
}

/// [`serve`] for a connection accepted with `stamp` ([`hook::accept_stamp`]): hook reports
/// are applied in accept order.
pub fn serve_stamped(
    mut stream: UnixStream,
    registry: Arc<Registry>,
    build: &str,
    epoch: u64,
    stamp: u64,
    takeover: &dyn Fn(UnixStream, u32),
) {
    match handshake(&mut stream, build, epoch) {
        Ok(First::Client) => {}
        Ok(First::Takeover(version)) => return takeover(stream, version),
        // No reply, no subscription: dropping `stream` closes the connection.
        Ok(First::Hook(token, report)) => {
            return hook::on_hook_report(&registry, token, report, stamp)
        }
        Ok(First::Rejected) | Err(_) => return,
    }
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let Ok(mut reader) = stream.try_clone() else {
        return;
    };
    let shared = Arc::new(Shared {
        out: Mutex::new(Out {
            stream,
            attached: HashMap::new(),
            next_gen: 0,
        }),
        closed: AtomicBool::new(false),
    });
    let (tx, rx) = mpsc::channel();
    let queue = registry.subscribe_coalesced(tx.clone());
    let writer = std::thread::Builder::new()
        .name("22nd-conn-writer".into())
        .spawn({
            let shared = Arc::clone(&shared);
            let registry = Arc::clone(&registry);
            move || write_loop(&shared, &registry, &queue, rx)
        });
    if writer.is_err() {
        return;
    }

    let mut skipped: u64 = 0;
    while !shared.closed.load(Ordering::SeqCst) {
        // A broken stream (I/O, bad length, closed) ends the connection; a frame read whole
        // that does not decode does not.
        let Ok(payload) = read_payload(&mut reader, MAX_FRAME) else {
            break;
        };
        let msg = match decode_payload::<ClientMsg>(&payload) {
            Ok(msg) => msg,
            Err(_) => {
                if !skip_unknown(&payload, &mut skipped, &shared) {
                    break;
                }
                continue;
            }
        };
        if !handle(msg, &shared, &registry, &tx) {
            break;
        }
    }
    shared.close();
}

/// A client frame this build could not decode (a request appended after it was built, or a
/// known one with broken fields): skipped, as clients skip daemon messages they cannot read,
/// so the stream stays framed and the connection goes on. Logged by variant index and length
/// only (never its bytes), the first time and then every power of two. An appended variant
/// carries its `req` first (`twenty2nd_proto::unknown_request_id`): it is answered
/// `Error { req: Some(req), UNKNOWN_REQUEST }` so the client need not wait for a timeout.
/// `false` once the connection is unusable.
fn skip_unknown(payload: &[u8], skipped: &mut u64, shared: &Shared) -> bool {
    *skipped += 1;
    if skipped.is_power_of_two() {
        log(format_args!(
            "skipped a client message this build cannot read (variant {}, {} bytes; {} so far)",
            payload.first().copied().unwrap_or_default(),
            payload.len(),
            skipped
        ));
    }
    match twenty2nd_proto::unknown_request_id(payload) {
        Some(req) => shared.send(&DaemonMsg::Error {
            req: Some(req),
            message: twenty2nd_proto::UNKNOWN_REQUEST.into(),
        }),
        None => true,
    }
}

/// Apply one request. `false` once the connection is unusable.
fn handle(
    msg: ClientMsg,
    shared: &Arc<Shared>,
    registry: &Registry,
    tx: &Sender<RegistryEvent>,
) -> bool {
    let error = |req: Option<u32>, e: anyhow::Error| DaemonMsg::Error {
        req,
        message: format!("{e:#}"),
    };
    let reply = match msg {
        ClientMsg::Hello { .. } | ClientMsg::Takeover { .. } => Some(DaemonMsg::Error {
            req: None,
            message: "already connected".into(),
        }),
        // Only a connection's first frame; never applied on a client connection.
        ClientMsg::HookReport { .. } => Some(DaemonMsg::Error {
            req: None,
            message: "a hook report must be a connection's first frame".into(),
        }),
        ClientMsg::Spawn { req, spec, size } => Some(match registry.spawn(spec, size) {
            Ok(session) => DaemonMsg::Spawned { req, session },
            Err(e) => error(Some(req), e),
        }),
        ClientMsg::List { req } => {
            let sessions = registry.list();
            let ids: Vec<SessionId> = sessions.iter().map(|s| s.id).collect();
            if !shared.send(&DaemonMsg::Sessions { req, sessions }) {
                return false;
            }
            // Each listed session's report, through the writer (so a newer one it sends is
            // never overtaken by this one), after `Sessions` (so the client knows the ids).
            for id in ids {
                let _ = tx.send(RegistryEvent::Report(id));
            }
            None
        }
        ClientMsg::Attach { session } => {
            if registry.contains(session) {
                let mut out = lock(&shared.out);
                out.next_gen += 1;
                let gen = out.next_gen;
                out.attached.insert(session, gen);
                drop(out);
                let _ = tx.send(RegistryEvent::Dirty(session));
                // The latest report too, after the screen request (see `report`), and the
                // listening ports.
                let _ = tx.send(RegistryEvent::Report(session));
                let _ = tx.send(RegistryEvent::Ports(session));
                None
            } else {
                Some(DaemonMsg::Error {
                    req: None,
                    message: twenty2nd_proto::no_such_session(session),
                })
            }
        }
        ClientMsg::Detach { session } => {
            lock(&shared.out).attached.remove(&session);
            // Lets the writer drop its copy of the screen.
            let _ = tx.send(RegistryEvent::Dirty(session));
            None
        }
        ClientMsg::Input { session, bytes } => registry
            .write(session, &bytes)
            .err()
            .map(|e| error(None, e)),
        ClientMsg::Resize { session, size } => {
            registry.resize(session, size).err().map(|e| error(None, e))
        }
        ClientMsg::Scroll { session, lines } => registry
            .scroll(session, lines)
            .err()
            .map(|e| error(None, e)),
        ClientMsg::Search {
            req,
            session,
            query,
            case_sensitive,
        } => {
            let out = Arc::clone(shared);
            registry
                .search_then(
                    session,
                    query,
                    twenty2nd_term::SearchOpts { case_sensitive },
                    move |outcome| {
                        out.send(&match outcome {
                            SearchOutcome::Found(matches, history) => DaemonMsg::Matches {
                                req,
                                session,
                                matches,
                                history,
                            },
                            // The client treats a refused search as "no matches".
                            SearchOutcome::Interrupted => DaemonMsg::Error {
                                req: Some(req),
                                message: "search interrupted by a daemon upgrade".into(),
                            },
                        });
                    },
                )
                .err()
                .map(|e| error(Some(req), e))
        }
        ClientMsg::ScrollTo {
            session,
            line,
            history,
        } => registry
            .scroll_to(session, line, history)
            .err()
            .map(|e| error(None, e)),
        ClientMsg::Park {
            req,
            session,
            ttl_secs,
        } => Some(
            match crate::park::park(registry, session, Duration::from_secs(ttl_secs.into())) {
                Ok(()) => DaemonMsg::Parked { req, session },
                Err(e) => error(Some(req), e),
            },
        ),
        // Through the writer, so the answer follows the `Removed` the park queued there.
        ClientMsg::Unpark { req, session } => {
            let _ = tx.send(RegistryEvent::Frames(crate::park::unpark_reply(
                registry, req, session,
            )));
            None
        }
        // Index 18 meant `ListParked` (parked only) in some dev builds and `ListTagged` (the
        // full list) in 406c8a0: which one a client means cannot be told, and a parked-only
        // answer read as the full list would let a delete go ahead. Refuse it with an error
        // that is not `UNKNOWN_REQUEST`, so every such client stops the delete.
        ClientMsg::ListParked { req, tag: _ } => Some(error(
            Some(req),
            anyhow::anyhow!("superseded request (index 18): update 22nd and try again"),
        )),
        ClientMsg::ListTagged { req, tag } => Some(DaemonMsg::TaggedList {
            req,
            ids: registry.tagged(&tag),
        }),
        // No answer, not even for an unknown session: the new screen follows if it moved.
        ClientMsg::JumpPrompt { session, dir } => {
            crate::report::jump_prompt(registry, session, dir);
            None
        }
        ClientMsg::Kill { session } => registry.kill(session).err().map(|e| error(None, e)),
        // Answered from the kill thread once the process tree is gone (or could not be
        // confirmed gone): the app deletes the worktree only after `Killed`.
        ClientMsg::Detail { req, session } => Some(DaemonMsg::Detail {
            req,
            detail: registry.detail(session),
        }),
        ClientMsg::KillReq { req, session } => {
            let out = Arc::clone(shared);
            registry
                .kill_then(session, move |confirmed| {
                    out.send(&if confirmed {
                        DaemonMsg::Killed { req, session }
                    } else {
                        DaemonMsg::Error {
                            req: Some(req),
                            message: format!(
                                "session {session}: its processes were still running after SIGKILL"
                            ),
                        }
                    });
                })
                .err()
                .map(|e| error(Some(req), e))
        }
    };
    match reply {
        Some(msg) => shared.send(&msg),
        None => true,
    }
}

/// Per-client writer state.
struct Writer<'a> {
    shared: &'a Shared,
    registry: &'a Registry,
    /// Screen and rows-scrolled count last sent per session, with the attach generation they
    /// were sent under.
    last_sent: HashMap<SessionId, (u64, Screen, u32)>,
    last_time: HashMap<SessionId, Instant>,
    pending: BTreeSet<SessionId>,
}

impl Writer<'_> {
    /// When the next pending session may be sent.
    fn next_due(&self) -> Option<Instant> {
        self.pending
            .iter()
            .map(|id| {
                self.last_time
                    .get(id)
                    .map_or_else(Instant::now, |t| *t + MIN_SCREEN_INTERVAL)
            })
            .min()
    }

    fn forget(&mut self, id: SessionId) {
        self.last_sent.remove(&id);
        self.last_time.remove(&id);
        self.pending.remove(&id);
    }

    /// Send `notices` (Info/Removed), then due screen diffs. `false` once the socket failed.
    fn flush(&mut self, notices: Vec<DaemonMsg>) -> bool {
        if !notices.is_empty() {
            let mut frames = Vec::new();
            for n in &notices {
                if let Ok(f) = encode_frame(n) {
                    frames.extend_from_slice(&f);
                }
            }
            let mut out = lock(&self.shared.out);
            for n in &notices {
                if let DaemonMsg::Removed { session } = n {
                    out.attached.remove(session);
                }
            }
            if out.stream.write_all(&frames).is_err() {
                drop(out);
                self.shared.close();
                return false;
            }
        }
        let now = Instant::now();
        let due: Vec<SessionId> = self
            .pending
            .iter()
            .copied()
            .filter(|id| {
                self.last_time
                    .get(id)
                    .is_none_or(|t| now.duration_since(*t) >= MIN_SCREEN_INTERVAL)
            })
            .collect();
        for id in due {
            self.pending.remove(&id);
            if !self.send_screen(id) {
                return false;
            }
        }
        true
    }

    fn send_screen(&mut self, id: SessionId) -> bool {
        let Some(gen) = lock(&self.shared.out).attached.get(&id).copied() else {
            self.forget(id);
            return true;
        };
        let Some((screen, scrolled)) = self.registry.screen_counted(id) else {
            self.forget(id);
            return true;
        };
        let last = self.last_sent.get(&id).filter(|(g, ..)| *g == gen);
        // The count alone may move (output below a scrolled-back view of identical rows):
        // that is an update too, with no rows in it.
        if last.is_some_and(|(_, s, n)| *s == screen && *n == scrolled) {
            return true;
        }
        let update = diff(last.map(|(_, s, _)| s), &screen, scrolled);
        let Ok(frame) = encode_frame(&DaemonMsg::Screen {
            session: id,
            update,
        }) else {
            return true;
        };
        let mut out = lock(&self.shared.out);
        if out.attached.get(&id) != Some(&gen) {
            // Detached or re-attached meanwhile: recompute against the new state.
            drop(out);
            self.pending.insert(id);
            return true;
        }
        if out.stream.write_all(&frame).is_err() {
            drop(out);
            self.shared.close();
            return false;
        }
        drop(out);
        self.last_sent.insert(id, (gen, screen, scrolled));
        self.last_time.insert(id, Instant::now());
        true
    }
}

fn write_loop(
    shared: &Shared,
    registry: &Registry,
    queue: &Coalescer,
    rx: Receiver<RegistryEvent>,
) {
    let mut w = Writer {
        shared,
        registry,
        last_sent: HashMap::new(),
        last_time: HashMap::new(),
        pending: BTreeSet::new(),
    };
    loop {
        if shared.closed.load(Ordering::SeqCst) {
            return;
        }
        let timeout = w
            .next_due()
            .map(|t| t.saturating_duration_since(Instant::now()))
            .unwrap_or(CLOSE_POLL)
            .min(CLOSE_POLL);
        let mut events = Vec::new();
        match rx.recv_timeout(timeout) {
            Ok(e) => events.push(e),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Coalesce everything already queued.
        events.extend(rx.try_iter());
        let mut notices = Vec::new();
        for e in events {
            match e {
                RegistryEvent::Dirty(id) => {
                    queue.take_dirty(id);
                    w.pending.insert(id);
                }
                RegistryEvent::Info(info) => {
                    if let Some(info) = queue.take_info(info.id) {
                        notices.push(DaemonMsg::Info { info });
                    }
                }
                RegistryEvent::Removed(id) => {
                    w.forget(id);
                    notices.push(DaemonMsg::Removed { session: id });
                }
                RegistryEvent::Report(id) => {
                    queue.take_report(id);
                    if let Some(report) = registry.report(id) {
                        notices.push(DaemonMsg::Report {
                            session: id,
                            report,
                        });
                        // The conversation rides with every report (F1), once known.
                        notices.extend(registry.resume_msg(id));
                    }
                }
                RegistryEvent::Ports(id) => {
                    queue.take_ports(id);
                    if let Some(ports) = registry.ports(id) {
                        notices.push(DaemonMsg::Ports { session: id, ports });
                    }
                }
                RegistryEvent::Notice(id, notice) => {
                    queue.take_notice();
                    notices.push(DaemonMsg::Notice {
                        session: id,
                        notice,
                    });
                }
                RegistryEvent::Frames(frames) => notices.extend(frames),
            }
        }
        if !w.flush(notices) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::io::Read;

    use twenty2nd_agent::null_probe_factory;
    use twenty2nd_proto::frame::encode_frame;
    use twenty2nd_proto::hook::MAX_HOOK_REPORT;

    use super::*;
    use crate::hook::tests::RECEIVED;

    /// Run `serve` on this thread for a connection whose peer already sent `frames`; return
    /// what the daemon wrote back, whether it asked for a takeover, and how many hook reports
    /// reached `hook::on_hook_report`.
    fn serve_frames(frames: &[Vec<u8>], registry: &Arc<Registry>) -> (Vec<u8>, bool, u32) {
        let (daemon_end, mut peer) = UnixStream::pair().unwrap();
        for f in frames {
            peer.write_all(f).unwrap();
        }
        peer.shutdown(Shutdown::Write).unwrap();
        let before = RECEIVED.with(Cell::get);
        let took_over = Cell::new(false);
        serve(daemon_end, Arc::clone(registry), "b", 1, &|_, _| {
            took_over.set(true)
        });
        let mut back = Vec::new();
        peer.read_to_end(&mut back).unwrap();
        (back, took_over.get(), RECEIVED.with(Cell::get) - before)
    }

    fn hook_frame(report: &str) -> Vec<u8> {
        encode_frame(&ClientMsg::HookReport {
            token: HookToken::from_bytes([3; 16]),
            report: HookReportBody::new(report).unwrap(),
        })
        .unwrap()
    }

    #[test]
    fn hook_report_first_frame_reaches_stub_and_closes_without_becoming_a_client() {
        let registry = Registry::new(1, null_probe_factory());
        // A second frame after the report is never read: the connection is done.
        let list = encode_frame(&ClientMsg::List { req: 1 }).unwrap();
        let (back, took_over, received) =
            serve_frames(&[hook_frame("state=working"), list], &registry);
        assert_eq!(received, 1);
        assert!(
            back.is_empty(),
            "no Welcome, no Sessions, no reply: {back:?}"
        );
        assert!(!took_over);
        assert_eq!(registry.subscriber_count(), 0, "a hook never subscribes");
    }

    /// A hook writes its frame and closes at once; on macOS setting the read timeout then
    /// fails (EINVAL), which must not lose the report.
    #[test]
    fn hook_report_from_a_peer_already_gone_is_still_read() {
        let registry = Registry::new(1, null_probe_factory());
        let (daemon_end, mut peer) = UnixStream::pair().unwrap();
        peer.write_all(&hook_frame("state=working")).unwrap();
        drop(peer);
        let before = RECEIVED.with(Cell::get);
        serve(daemon_end, Arc::clone(&registry), "b", 1, &|_, _| {});
        assert_eq!(RECEIVED.with(Cell::get) - before, 1);
    }

    #[test]
    fn oversized_hook_report_never_reaches_stub() {
        let registry = Registry::new(1, null_probe_factory());
        let mut payload = vec![17u8];
        payload.extend([3u8; 16]);
        let len = MAX_HOOK_REPORT + 1;
        payload.extend([(len as u8) | 0x80, (len >> 7) as u8]);
        payload.extend(std::iter::repeat_n(b'a', len));
        let mut frame = (payload.len() as u32).to_le_bytes().to_vec();
        frame.extend(payload);
        let (back, took_over, received) = serve_frames(&[frame], &registry);
        assert_eq!(received, 0);
        assert!(back.is_empty(), "{back:?}");
        assert!(!took_over);
        assert_eq!(registry.subscriber_count(), 0);
    }

    #[test]
    fn hook_report_after_hello_is_refused_not_applied() {
        let registry = Registry::new(1, null_probe_factory());
        let hello = encode_frame(&ClientMsg::Hello {
            protocol: protocol_version(),
            build: "t".into(),
        })
        .unwrap();
        let (back, _, received) = serve_frames(&[hello, hook_frame("state=done")], &registry);
        assert_eq!(received, 0);
        let mut r = back.as_slice();
        assert!(matches!(
            read_frame::<DaemonMsg>(&mut r, MAX_FRAME).unwrap(),
            DaemonMsg::Welcome { .. }
        ));
        assert!(matches!(
            read_frame::<DaemonMsg>(&mut r, MAX_FRAME).unwrap(),
            DaemonMsg::Epoch { .. }
        ));
        match read_frame::<DaemonMsg>(&mut r, MAX_FRAME).unwrap() {
            DaemonMsg::Error { req: None, message } => {
                assert!(message.contains("first frame"), "{message}")
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn other_first_frames_are_still_rejected() {
        let registry = Registry::new(1, null_probe_factory());
        for first in [
            ClientMsg::List { req: 1 },
            ClientMsg::Attach { session: 1 },
            ClientMsg::Input {
                session: 1,
                bytes: b"x".to_vec(),
            },
        ] {
            let (back, took_over, received) =
                serve_frames(&[encode_frame(&first).unwrap()], &registry);
            assert_eq!(received, 0);
            assert!(!took_over);
            match read_frame::<DaemonMsg>(&mut back.as_slice(), MAX_FRAME).unwrap() {
                DaemonMsg::Error { req: None, message } => assert_eq!(message, "expected Hello"),
                other => panic!("{other:?}"),
            }
            assert_eq!(registry.subscriber_count(), 0);
        }
    }
}

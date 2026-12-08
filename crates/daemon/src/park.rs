//! Parking closed sessions for Undo Close: a parked session keeps running, hidden from `List`
//! and detached from every client, until it is unparked or its deadline passes.
//!
//! The registry keeps parked sessions in a [`Parking`] beside its live ones (so every lookup
//! by id, `list`, `tick` and attach skip them without asking) and calls
//! [`Registry::expire_parked`] from its ticker.
//!
//! Contract, relied on by the client:
//! - `Unpark` succeeds by sending the session's `Info` (and `Report`) on the asking
//!   connection first, then `Unparked` (see `ClientMsg::Unpark`). Both go through that
//!   connection's writer, after the `Removed` its park queued there.
//! - `Kill` / `KillReq` of a parked session work (the client forgets a parked session but may
//!   still kill it, e.g. when Undo Close is given up or its worktree is deleted).
//! - Parking tells every connection the session is gone (`Removed`), so no client keeps a
//!   mirror or a tab of it. The parking client forgets it on `Parked` too.
//! - A `Park` whose answer comes after the client's 5 s timeout leaves the session parked in
//!   the daemon and forgotten in that client; it is killed at its deadline, or unparked by id.
//!
//! For S7 (reports): the session's `Report` goes in [`unpark_reply`] between the `Info` and
//! `Unparked`; the other connections need the `Report` too, after the `Info` that
//! `Registry::unpark` broadcasts; notices a parked session raises are dropped, never queued
//! for its unpark.
//!
//! Bounds: at most [`MAX_PARKED`] parked sessions (parking one more kills the oldest), each
//! for at most [`MAX_PARK_TTL`]. A takeover kills every parked session before it freezes the
//! rest (`Registry::freeze_all`). A parked session keeps the daemon from its idle exit until
//! it expires, so quitting the app leaves parked sessions to their deadline.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use twenty2nd_proto::{DaemonMsg, SessionId};

use crate::registry::Registry;

/// Most parked sessions per daemon (the core's undo cap is the same constant).
pub const MAX_PARKED: usize = twenty2nd_proto::MAX_PARKED;

/// Longest a session stays parked; longer requests are clamped.
pub const MAX_PARK_TTL: Duration = Duration::from_secs(twenty2nd_proto::MAX_PARK_TTL_SECS as u64);

/// `ttl` clamped to [`MAX_PARK_TTL`].
pub fn clamp_ttl(ttl: Duration) -> Duration {
    ttl.min(MAX_PARK_TTL)
}

/// Kills of a parked session tried before it is given up (dropped, which SIGKILLs its
/// leader) so it cannot hold the daemon from its idle exit for ever.
pub const PARK_KILL_TRIES: u32 = 3;

/// Wait after an unconfirmed kill of a parked session before the next try, per try so far.
const PARK_KILL_BACKOFF: Duration = Duration::from_secs(10);

/// When a parked item expires, its place in park order (oldest first), and how many kills
/// of it could not be confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Slot {
    pub(crate) deadline: Instant,
    seq: u64,
    failed_kills: u32,
}

impl Slot {
    /// The slot to park it again under after a kill that was not confirmed: the next try
    /// backs off. `None` once [`PARK_KILL_TRIES`] kills failed: give it up.
    pub(crate) fn after_failed_kill(self, now: Instant) -> Option<Slot> {
        let failed_kills = self.failed_kills + 1;
        (failed_kills < PARK_KILL_TRIES).then(|| Slot {
            deadline: now + PARK_KILL_BACKOFF * failed_kills,
            seq: self.seq,
            failed_kills,
        })
    }
}

/// Parked items by session id, with their deadlines and park order.
pub(crate) struct Parking<T> {
    items: BTreeMap<SessionId, (T, Slot)>,
    next_seq: u64,
}

impl<T> Default for Parking<T> {
    fn default() -> Self {
        Parking {
            items: BTreeMap::new(),
            next_seq: 0,
        }
    }
}

impl<T> Parking<T> {
    /// Park `item` as `id` until `now + clamp_ttl(ttl)`. Returns the ids past [`MAX_PARKED`]
    /// (the oldest first), still parked: the caller kills them under the same lock, which
    /// takes them out.
    pub(crate) fn insert(
        &mut self,
        id: SessionId,
        item: T,
        ttl: Duration,
        now: Instant,
    ) -> Vec<SessionId> {
        let seq = self.next_seq;
        self.next_seq += 1;
        let slot = Slot {
            deadline: now + clamp_ttl(ttl),
            seq,
            failed_kills: 0,
        };
        self.items.insert(id, (item, slot));
        let over = self.items.len().saturating_sub(MAX_PARKED);
        let mut by_age: Vec<(u64, SessionId)> =
            self.items.iter().map(|(id, (_, s))| (s.seq, *id)).collect();
        by_age.sort_unstable();
        by_age.into_iter().take(over).map(|(_, id)| id).collect()
    }

    /// Put back an item taken by [`take`](Self::take) (its kill could not be confirmed), with
    /// its old deadline and place.
    pub(crate) fn restore(&mut self, id: SessionId, item: T, slot: Slot) {
        self.items.insert(id, (item, slot));
    }

    pub(crate) fn take(&mut self, id: SessionId) -> Option<(T, Slot)> {
        self.items.remove(&id)
    }

    pub(crate) fn get(&self, id: SessionId) -> Option<&T> {
        self.items.get(&id).map(|(item, _)| item)
    }

    pub(crate) fn contains(&self, id: SessionId) -> bool {
        self.items.contains_key(&id)
    }

    pub(crate) fn deadline(&self, id: SessionId) -> Option<Instant> {
        self.items.get(&id).map(|(_, s)| s.deadline)
    }

    /// Ids whose deadline is at or before `now`.
    pub(crate) fn due(&self, now: Instant) -> Vec<SessionId> {
        self.items
            .iter()
            .filter(|(_, (_, s))| s.deadline <= now)
            .map(|(id, _)| *id)
            .collect()
    }

    pub(crate) fn ids(&self) -> Vec<SessionId> {
        self.items.keys().copied().collect()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }
}

/// Park `session` for `ttl` (clamped to [`MAX_PARK_TTL`]).
pub fn park(registry: &Registry, session: SessionId, ttl: Duration) -> anyhow::Result<()> {
    registry.park(session, ttl)
}

/// The frames answering `Unpark { req, session }`, in order: the session's fresh `Info`, then
/// `Unparked`; or one `Error { req: Some(req) }` (`no_such_session` once it expired).
pub fn unpark_reply(registry: &Registry, req: u32, session: SessionId) -> Vec<DaemonMsg> {
    match registry.unpark(session) {
        Ok(info) => {
            let mut out = vec![DaemonMsg::Info { info }];
            if let Some(report) = registry.report(session) {
                out.push(DaemonMsg::Report { session, report });
                out.extend(registry.resume_msg(session));
            }
            out.push(DaemonMsg::Unparked { req, session });
            out
        }
        Err(e) => vec![DaemonMsg::Error {
            req: Some(req),
            message: format!("{e:#}"),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use twenty2nd_agent::null_probe_factory;
    use twenty2nd_proto::{SpawnSpec, PROTOCOL_VERSION};
    use twenty2nd_term::{CommandSpec, Size};

    #[test]
    fn ttl_is_clamped_to_600() {
        let now = Instant::now();
        let mut p = Parking::default();
        assert!(p.insert(1, (), Duration::from_secs(3600), now).is_empty());
        assert!(p.insert(2, (), Duration::from_secs(30), now).is_empty());
        assert_eq!(p.deadline(1), Some(now + Duration::from_secs(600)));
        assert_eq!(p.deadline(2), Some(now + Duration::from_secs(30)));
        assert_eq!(MAX_PARK_TTL, Duration::from_secs(600));
        // The wire carries seconds as u32; the largest still clamps.
        assert_eq!(
            clamp_ttl(Duration::from_secs(u32::MAX.into())),
            MAX_PARK_TTL
        );
    }

    #[test]
    fn parking_evicts_oldest_and_reports_due() {
        let now = Instant::now();
        let mut p = Parking::default();
        // Ids out of park order: eviction follows park order, not id.
        for i in 0..MAX_PARKED as u64 {
            let id = 100 - i;
            assert!(p
                .insert(id, id, Duration::from_secs(10 + i), now)
                .is_empty());
        }
        assert_eq!(p.len(), MAX_PARKED);
        let evicted = p.insert(7, 7, Duration::from_secs(1), now);
        assert_eq!(evicted, vec![100], "the first parked goes");
        assert_eq!(
            p.len(),
            MAX_PARKED + 1,
            "left for the caller's kill to take"
        );
        assert_eq!(p.take(100).map(|(item, _)| item), Some(100));
        assert_eq!(p.due(now), Vec::<SessionId>::new());
        assert_eq!(p.due(now + Duration::from_secs(1)), vec![7]);
        let (item, slot) = p.take(7).unwrap();
        assert!(!p.contains(7));
        p.restore(7, item, slot);
        assert_eq!(p.deadline(7), Some(now + Duration::from_secs(1)));
    }

    #[test]
    fn unconfirmed_parked_kills_back_off_then_give_up() {
        let now = Instant::now();
        let mut p = Parking::default();
        p.insert(1, (), Duration::from_secs(1), now);
        let (_, slot) = p.take(1).unwrap();
        let s1 = slot.after_failed_kill(now).expect("retried");
        assert_eq!(s1.deadline, now + PARK_KILL_BACKOFF);
        let s2 = s1.after_failed_kill(now).expect("retried again");
        assert_eq!(s2.deadline, now + PARK_KILL_BACKOFF * 2);
        assert_eq!(s2.after_failed_kill(now), None, "given up after 3 tries");
    }

    #[test]
    fn caps_match_the_core_and_the_wire() {
        assert_eq!(MAX_PARKED, 16);
        assert_eq!(PROTOCOL_VERSION, 7);
    }

    // --- the registry's parking, with real sessions ---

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

    const SIZE: Size = Size { cols: 80, rows: 24 };

    fn alive(pid: i32) -> bool {
        // SAFETY: signal 0 only checks existence.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    fn wait_until(what: &str, within: Duration, mut f: impl FnMut() -> bool) {
        let start = Instant::now();
        while !f() {
            assert!(start.elapsed() < within, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn exited_session_cannot_be_parked() {
        let reg = Registry::new(1, null_probe_factory());
        let id = reg.spawn(sh("exit 3"), SIZE).unwrap();
        wait_until("exit", Duration::from_secs(5), || {
            reg.list()[0].exit.is_some()
        });
        let err = reg.park(id, Duration::from_secs(30)).unwrap_err();
        assert!(format!("{err:#}").contains("exited"), "{err:#}");
        assert_eq!(reg.list().len(), 1, "still listed");
        let err = reg.park(99, Duration::from_secs(30)).unwrap_err();
        assert_eq!(err.to_string(), twenty2nd_proto::no_such_session(99));
        reg.kill(id).unwrap();
    }

    fn sh_in(script: &str, tag: &str) -> SpawnSpec {
        SpawnSpec {
            tag: tag.into(),
            ..sh(script)
        }
    }

    /// A deleted worktree's sessions, in one answer: its live and parked ones, never another
    /// tag's (nor one whose tag only starts like it); one killed is gone from the answer once
    /// its kill is confirmed.
    #[test]
    fn tagged_lists_live_and_parked_of_that_tag_only() {
        let reg = Registry::new(1, null_probe_factory());
        let a = reg.spawn(sh_in("sleep 1000", "/r/x"), SIZE).unwrap();
        let b = reg.spawn(sh_in("sleep 1000", "/r/x"), SIZE).unwrap();
        let live = reg.spawn(sh_in("sleep 1000", "/r/x"), SIZE).unwrap();
        let other = reg.spawn(sh_in("sleep 1000", "/r/y"), SIZE).unwrap();
        // A tag that only starts like this one is another worktree.
        let prefix = reg.spawn(sh_in("sleep 1000", "/r/x-2"), SIZE).unwrap();
        assert_eq!(reg.tagged("/r/x"), vec![a, b, live], "nothing parked yet");
        for id in [b, a, other, prefix] {
            reg.park(id, Duration::from_secs(30)).unwrap();
        }
        assert_eq!(reg.tagged("/r/x"), vec![a, b, live]);
        assert_eq!(reg.tagged("/r/y"), vec![other]);
        assert_eq!(reg.tagged("/r/z"), Vec::<SessionId>::new());
        // The legacy `ListParked` answer is parked-only, as the dev builds that sent it: the
        // live session is not in it.
        assert_eq!(reg.parked_with_tag("/r/x"), vec![a, b]);
        assert_eq!(reg.parked_with_tag("/r/x-2"), vec![prefix]);
        // Parked sessions stay out of `list`.
        let ids: Vec<SessionId> = reg.list().iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![live]);
        // Killing them: gone from the answer once the kill is confirmed.
        let (tx, rx) = std::sync::mpsc::channel();
        for id in [a, b, live] {
            let tx = tx.clone();
            reg.kill_then(id, move |ok| tx.send((id, ok)).unwrap())
                .unwrap();
        }
        let mut done: Vec<(SessionId, bool)> = (0..3)
            .map(|_| rx.recv_timeout(Duration::from_secs(10)).unwrap())
            .collect();
        done.sort_unstable();
        assert_eq!(done, vec![(a, true), (b, true), (live, true)]);
        assert!(reg.tagged("/r/x").is_empty());
        for id in [other, prefix] {
            reg.kill(id).unwrap();
        }
    }

    #[test]
    fn list_hides_parked() {
        let reg = Registry::new(1, null_probe_factory());
        let a = reg.spawn(sh("sleep 1000"), SIZE).unwrap();
        let b = reg.spawn(sh("sleep 1000"), SIZE).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        reg.subscribe(tx);
        reg.park(a, Duration::from_secs(30)).unwrap();
        let ids: Vec<SessionId> = reg.list().iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![b]);
        assert!(!reg.contains(a), "attach and input see no parked session");
        assert!(reg.screen(a).is_none());
        assert!(reg.write(a, b"x").is_err());
        assert!(
            !reg.is_empty(),
            "a parked session keeps the daemon from idling out"
        );
        assert!(rx
            .try_iter()
            .any(|e| e == crate::registry::RegistryEvent::Removed(a)));
        // Parking again is answered the same (a retried request).
        reg.park(a, Duration::from_secs(30)).unwrap();
        reg.tick();
        assert!(
            !rx.try_iter()
                .any(|e| matches!(e, crate::registry::RegistryEvent::Info(ref i) if i.id == a)),
            "no Info for a parked session"
        );
        // A parked session can still be killed; it is never listed meanwhile.
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        reg.kill_then(a, move |ok| {
            let _ = done_tx.send(ok);
        })
        .unwrap();
        assert_eq!(
            reg.list().len(),
            1,
            "a parked session being killed stays hidden"
        );
        assert!(done_rx.recv_timeout(Duration::from_secs(5)).unwrap());
        assert!(reg.unpark(a).is_err());
        reg.kill(b).unwrap();
    }

    #[test]
    fn unpark_after_expiry_is_no_such_session() {
        let reg = Registry::new(1, null_probe_factory());
        let a = reg.spawn(sh("sleep 1000"), SIZE).unwrap();
        let pid = reg.pid_of(a).unwrap();
        reg.park(a, Duration::from_secs(1)).unwrap();
        // Past the deadline before any tick ran: refused, and killed now.
        std::thread::sleep(Duration::from_millis(1100));
        let err = reg.unpark(a).unwrap_err();
        assert_eq!(err.to_string(), twenty2nd_proto::no_such_session(a));
        wait_until("expired child gone", Duration::from_secs(3), || !alive(pid));
        assert!(reg.list().is_empty());
        assert!(reg.unpark(42).is_err(), "unknown id");
        let b = reg.spawn(sh("sleep 1000"), SIZE).unwrap();
        let err = reg.unpark(b).unwrap_err();
        assert_eq!(
            err.to_string(),
            twenty2nd_proto::no_such_session(b),
            "a live session is not parked"
        );
        reg.kill(b).unwrap();
    }

    #[test]
    fn expire_parked_kills_at_the_deadline() {
        let reg = Registry::new(1, null_probe_factory());
        let a = reg.spawn(sh("sleep 1000"), SIZE).unwrap();
        let pid = reg.pid_of(a).unwrap();
        let parked_at = Instant::now();
        reg.park(a, Duration::from_secs(1)).unwrap();
        let returned = Instant::now();
        reg.expire_parked(parked_at + Duration::from_millis(900));
        assert!(alive(pid), "not before the deadline");
        reg.expire_parked(returned + Duration::from_secs(1));
        wait_until("child gone", Duration::from_secs(3), || !alive(pid));
        wait_until("forgotten", Duration::from_secs(3), || reg.is_empty());
    }

    #[test]
    fn seventeenth_park_kills_oldest() {
        let reg = Registry::new(1, null_probe_factory());
        let dir = tempfile::tempdir().unwrap();
        let job_file = dir.path().join("job.pid");
        let mut ids = vec![reg
            .spawn(
                sh(&format!(
                    "sleep 1000 & echo $! > '{}'; exec sleep 1000",
                    job_file.display()
                )),
                SIZE,
            )
            .unwrap()];
        for _ in 0..MAX_PARKED {
            ids.push(reg.spawn(sh("sleep 1000"), SIZE).unwrap());
        }
        let first_pid = reg.pid_of(ids[0]).unwrap();
        let mut job_pid = None;
        wait_until("job pid written", Duration::from_secs(5), || {
            job_pid = std::fs::read_to_string(&job_file)
                .ok()
                .and_then(|s| s.trim().parse::<i32>().ok());
            job_pid.is_some()
        });
        let job_pid = job_pid.unwrap();
        for id in &ids[..MAX_PARKED] {
            reg.park(*id, Duration::from_secs(60)).unwrap();
        }
        assert!(alive(first_pid));
        reg.park(ids[MAX_PARKED], Duration::from_secs(60)).unwrap();
        assert!(alive(job_pid));
        wait_until("oldest killed", Duration::from_secs(3), || {
            !alive(first_pid)
        });
        wait_until(
            "oldest's background job killed",
            Duration::from_secs(3),
            || !alive(job_pid),
        );
        assert!(
            reg.list().is_empty(),
            "the evicted one is never listed while it is killed"
        );
        assert_eq!(
            reg.unpark(ids[0]).unwrap_err().to_string(),
            twenty2nd_proto::no_such_session(ids[0])
        );
        let info = reg.unpark(ids[1]).unwrap();
        assert_eq!(info.id, ids[1]);
        assert_eq!(reg.list().len(), 1);
        for id in &ids[1..] {
            let _ = reg.kill(*id);
        }
        wait_until("all gone", Duration::from_secs(5), || reg.is_empty());
    }

    #[test]
    fn unpark_restores_the_live_session() {
        let reg = Registry::new(1, null_probe_factory());
        let a = reg.spawn(sh("echo parked-here; sleep 1000"), SIZE).unwrap();
        reg.park(a, Duration::from_secs(30)).unwrap();
        let info = reg.unpark(a).unwrap();
        assert_eq!((info.id, info.tag.as_str()), (a, "/w"));
        assert_eq!(reg.list().len(), 1);
        assert!(reg.contains(a));
        wait_until("output kept", Duration::from_secs(5), || {
            reg.screen(a).is_some_and(|s| {
                s.cells
                    .iter()
                    .map(|c| c.ch)
                    .collect::<String>()
                    .contains("parked-here")
            })
        });
        let reply = unpark_reply(&reg, 4, a);
        assert!(matches!(
            reply.as_slice(),
            [DaemonMsg::Error { req: Some(4), .. }]
        ));
        reg.kill(a).unwrap();
    }

    #[test]
    fn freeze_all_kills_parked_first() {
        let reg = Registry::new(1, null_probe_factory());
        let a = reg.spawn(sh("sleep 1000"), SIZE).unwrap();
        let b = reg.spawn(sh("sleep 1000"), SIZE).unwrap();
        let pid = reg.pid_of(a).unwrap();
        reg.park(a, Duration::from_secs(60)).unwrap();
        let frozen = reg.freeze_all();
        assert!(!alive(pid), "a parked session never crosses a takeover");
        let ids: Vec<SessionId> = frozen.iter().map(|(i, _)| i.id).collect();
        assert_eq!(ids, vec![b]);
        assert!(reg.park(b, Duration::from_secs(1)).is_err(), "draining");
        // Hand the frozen one back, as a failed takeover does.
        for (info, f) in frozen {
            reg.insert_adopted(info, twenty2nd_term::Session::adopt(f).unwrap());
        }
        reg.end_draining();
        reg.kill(b).unwrap();
    }
}

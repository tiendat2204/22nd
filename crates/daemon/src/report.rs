//! Program reports, terminal notices and prompt jumps: the daemon side of OSC 7501 / 9 / 777
//! / 133.
//!
//! A session's [`SessionReport`] folds two record stores: the session's own (OSC 7501 / 9;4
//! scanned from its output, kept by `Session`) and the hook store kept here (OSC 7501 bodies
//! sent by agent hooks over the socket, see `hook`). Both go through the same
//! `program::parse_report` → `Records::apply` path; the more urgent view wins (blocked, error,
//! working, done, idle), the hook's on a tie.
//!
//! Clients get `DaemonMsg::Report` with the latest report when it changes (from the ticker or
//! a hook report) and when they attach; never before the session's `Info` (see [`announce`]).
//! Notices (OSC 9 / 777) are taken from the session on the ticker and broadcast one by one.
//!
//! Nothing here is logged: report text and hook tokens are untrusted or secret.

use std::sync::{Mutex, MutexGuard};

use twenty2nd_agent::resume::{ResumeSlot, ResumeUpdate};
use twenty2nd_proto::{HookToken, ProgramState, ProgramView, ResumeRef, SessionId, SessionReport};
use twenty2nd_term::program::{Records, Report};

use crate::registry::{Entry, Registry, RegistryEvent};

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Per-session report state (in `Entry::report`).
#[derive(Debug, Default)]
pub(crate) struct ReportState {
    /// The session's hook token (see `hook`); `None` once the session exited, or when it did
    /// not ask for hooks.
    pub(crate) token: Option<HookToken>,
    /// Records reported by agent hooks.
    hook: Records,
    /// Accept stamp of the last hook report applied; older ones are dropped.
    hook_stamp: u64,
    /// `Session::report_gen` last folded in.
    term_gen: Option<u64>,
    /// Foreground process group seen with the first live record (the foreground-exit rule).
    fg: Option<i32>,
    /// The report clients were last told about (or will be, once announced).
    current: SessionReport,
    /// The session's `Info` went out: reports may follow.
    announced: bool,
    /// The child's exit was handled (token forgotten, live hook records dropped).
    exit_seen: bool,
    /// The agent conversation the hooks reported (F1), sent as `DaemonMsg::Resume` with each
    /// `Report`.
    resume: ResumeSlot,
}

/// Higher is more urgent (the order `Records::view` folds by).
fn urgency(s: ProgramState) -> u8 {
    match s {
        ProgramState::Idle => 0,
        ProgramState::Done => 1,
        ProgramState::Working => 2,
        ProgramState::Error => 3,
        ProgramState::Blocked => 4,
    }
}

/// Idle, working and blocked records end with their program; done and error stay.
fn is_live(s: ProgramState) -> bool {
    matches!(
        s,
        ProgramState::Idle | ProgramState::Working | ProgramState::Blocked
    )
}

/// The view shown for a session: the more urgent of the terminal's and the hooks', the hooks'
/// on a tie (an agent's own hook is the fresher word on what it is doing).
fn merge(term: Option<ProgramView>, hook: Option<ProgramView>) -> Option<ProgramView> {
    match (term, hook) {
        (Some(t), Some(h)) if urgency(t.state) > urgency(h.state) => Some(t),
        (t, None) => t,
        (_, h) => h,
    }
}

/// Fold both stores into `st.current`. `true` when it changed and clients should hear it.
fn refresh(entry: &Entry, st: &mut ReportState) -> bool {
    st.term_gen = Some(entry.session.report_gen());
    let next = SessionReport {
        program: merge(entry.session.program(), st.hook.view()),
        cwd: entry.session.cwd(),
    };
    if next == st.current {
        return false;
    }
    st.current = next;
    st.announced
}

/// The report last folded for the session (what `DaemonMsg::Report` carries).
pub(crate) fn current(entry: &Entry) -> SessionReport {
    lock(&entry.report).current.clone()
}

/// The session's agent conversation (what `DaemonMsg::Resume` carries).
pub(crate) fn resume(entry: &Entry) -> Option<ResumeRef> {
    lock(&entry.report).resume.current().cloned()
}

/// What `DaemonMsg::Resume` says for the session: `None` until a hook has spoken for it since
/// this daemon started (then no `Resume` is sent at all, so a takeover never tells clients
/// "no conversation" for sessions whose records it did not inherit).
pub(crate) fn resume_said(entry: &Entry) -> Option<Option<ResumeRef>> {
    lock(&entry.report).resume.said().map(|r| r.cloned())
}

/// The session's `Info` has been broadcast: from now on its report changes go out too, and
/// one goes out now if there is anything to report.
pub(crate) fn announce(registry: &Registry, id: SessionId, entry: &Entry) {
    let send = {
        let mut st = lock(&entry.report);
        st.announced = true;
        refresh(entry, &mut st)
            || st.current != SessionReport::default()
            || st.resume.current().is_some()
    };
    if send {
        registry.broadcast_if_live(id, entry, vec![RegistryEvent::Report(id)]);
    }
}

/// The session is being parked: notices it raised and the ticker has not sent yet are
/// dropped (Undo Close must not bring a burst of old notifications).
pub(crate) fn on_park(entry: &Entry) {
    drop(entry.session.take_notices());
}

/// The session is back from parking: drop the notices it raised while parked (the ticker
/// skips parked sessions) and fold its report, which may have changed meanwhile, so the
/// unpark answer and the `Report` broadcast carry the current one.
pub(crate) fn on_unpark(entry: &Entry) {
    drop(entry.session.take_notices());
    let mut st = lock(&entry.report);
    refresh(entry, &mut st);
}

/// Apply one hook report (already matched to the session by its token) that was accepted
/// with `stamp`, and its conversation update (`resume`, F1). A report accepted before the
/// last one applied is dropped: hook connections are served on their own threads, so a
/// `PreToolUse` may otherwise land after the `PermissionRequest` that followed it.
pub(crate) fn apply_hook(
    registry: &Registry,
    id: SessionId,
    entry: &Entry,
    report: Report,
    resume: ResumeUpdate,
    stamp: u64,
) {
    let changed = {
        let mut st = lock(&entry.report);
        if stamp <= st.hook_stamp || st.exit_seen {
            return;
        }
        st.hook_stamp = stamp;
        st.hook.apply(report, stamp);
        let resumed = st.resume.apply(resume) && st.announced;
        refresh(entry, &mut st) || resumed
    };
    if changed {
        // A parked session is not live: its unpark sends the report.
        registry.broadcast_if_live(id, entry, vec![RegistryEvent::Report(id)]);
    }
}

/// Per-session work on the registry's ticker:
/// - on the child's exit, forget the hook token and drop the live hook records and the agent
///   conversation (F1);
/// - the conversation goes too once the foreground process group it was seen with changes
///   (the agent quit; `ResumeSlot::on_tick`), and a slot a takeover left unknown says "none"
///   once the group it first saw changes;
/// - the foreground-exit rule: remember the PTY's foreground process group seen with the first
///   live record; when it changes (the program ended without a prompt mark, e.g. under a plain
///   zsh, or was suspended), drop the live records of both stores;
/// - fold the report again when the session's records changed and tell clients;
/// - broadcast the notices the session queued.
pub(crate) fn on_tick(registry: &Registry, id: SessionId, entry: &Entry) {
    let session = &entry.session;
    let (changed, announced) = {
        let mut st = lock(&entry.report);
        let mut changed = false;
        if !st.exit_seen && session.exited().is_some() {
            st.exit_seen = true;
            st.token = None;
            st.fg = None;
            st.hook.on_exit();
            let resumed = st.resume.clear() && st.announced;
            changed |= refresh(entry, &mut st) || resumed;
        }
        if !st.exit_seen && st.resume.watching() {
            let fg = session.foreground_pgid();
            changed |= st.resume.on_tick(fg) && st.announced;
        }
        if st.term_gen != Some(session.report_gen()) {
            changed |= refresh(entry, &mut st);
        }
        let live = st
            .current
            .program
            .as_ref()
            .is_some_and(|p| is_live(p.state));
        if !live || st.exit_seen {
            st.fg = None;
        } else {
            let fg = session.foreground_pgid();
            match st.fg {
                None => st.fg = fg,
                Some(seen) if fg != Some(seen) => {
                    st.fg = None;
                    session.drop_live_records();
                    st.hook.on_exit();
                    changed |= refresh(entry, &mut st);
                }
                Some(_) => {}
            }
        }
        (changed, st.announced)
    };
    let mut events = Vec::new();
    if changed {
        events.push(RegistryEvent::Report(id));
    }
    // Before the announce a notice would reach clients that do not know the session yet: it
    // stays queued in the session until the next tick.
    if announced {
        events.extend(
            session
                .take_notices()
                .into_iter()
                .map(|n| RegistryEvent::Notice(id, n)),
        );
    }
    // Parked or killed since this tick began: nothing may follow its `Removed`.
    registry.broadcast_if_live(id, entry, events);
}

/// Scroll `session` to the previous (`dir < 0`) or next prompt mark (OSC 133, kept by
/// `Session`) and broadcast `Dirty` when the viewport moved, so every attached client gets
/// the new screen as after a `Scroll`. `true` when it moved.
///
/// `JumpPrompt` has no answer: an unknown or parked session, or one with no mark in that
/// direction, is ignored (nothing is broadcast, no `Error`).
pub fn jump_prompt(registry: &Registry, session: SessionId, dir: i8) -> bool {
    let Some(entry) = registry.get(session) else {
        return false;
    };
    let moved = entry.session.jump_prompt(dir);
    if moved {
        // Parked or killed meanwhile: nothing may follow its `Removed`.
        registry.broadcast_if_live(session, &entry, vec![RegistryEvent::Dirty(session)]);
    }
    moved
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use twenty2nd_proto::frame::encode_frame;
    use twenty2nd_proto::{HandoffMsg, TermNotice};
    use twenty2nd_term::{Session, Size};

    use super::*;
    use crate::hook::tests::{body, hooked_registry, spec};
    use crate::hook::{accept_stamp, on_hook_report, token_of};
    use crate::registry::MAX_QUEUED_NOTICES;

    const SIZE: Size = Size { cols: 80, rows: 24 };

    /// The token of a live or parked session.
    fn token_of_any(reg: &Registry, id: SessionId) -> HookToken {
        let (_, e) = reg
            .hook_entries()
            .into_iter()
            .find(|(i, _)| *i == id)
            .unwrap();
        let t = lock(&e.report).token.unwrap();
        t
    }

    fn state(reg: &Registry, id: SessionId) -> Option<ProgramState> {
        reg.report(id)?.program.map(|p| p.state)
    }

    fn wait(what: &str, mut f: impl FnMut() -> bool) {
        let start = Instant::now();
        while !f() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "timed out: {what}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn screen_has(reg: &Registry, id: SessionId, text: &str) -> bool {
        reg.screen(id).is_some_and(|s| {
            s.cells
                .iter()
                .map(|c| c.ch)
                .collect::<String>()
                .contains(text)
        })
    }

    #[test]
    fn report_events_coalesce_and_notices_are_bounded_per_connection() {
        let reg = hooked_registry();
        let (tx, rx) = mpsc::channel();
        let queue = reg.subscribe_coalesced(tx);
        for _ in 0..5 {
            reg.broadcast(RegistryEvent::Report(7));
        }
        let notice = |n: usize| TermNotice {
            title: None,
            body: format!("n{n}"),
        };
        for n in 0..20 {
            reg.broadcast(RegistryEvent::Notice(7, notice(n)));
        }
        let got: Vec<RegistryEvent> = rx.try_iter().collect();
        assert_eq!(got[0], RegistryEvent::Report(7));
        assert_eq!(
            got.iter()
                .filter(|e| matches!(e, RegistryEvent::Report(_)))
                .count(),
            1,
            "one Report queued per session"
        );
        let bodies: Vec<String> = got
            .iter()
            .filter_map(|e| match e {
                RegistryEvent::Notice(7, n) => Some(n.body.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(bodies.len(), MAX_QUEUED_NOTICES, "the rest dropped");
        assert_eq!(bodies[0], "n0");
        // Taking frees room: the next ones get through again.
        queue.take_report(7);
        for _ in 0..MAX_QUEUED_NOTICES {
            queue.take_notice();
        }
        reg.broadcast(RegistryEvent::Report(7));
        reg.broadcast(RegistryEvent::Notice(7, notice(99)));
        let got: Vec<RegistryEvent> = rx.try_iter().collect();
        assert_eq!(
            got,
            vec![
                RegistryEvent::Report(7),
                RegistryEvent::Notice(7, notice(99))
            ]
        );
    }

    /// A working record ends when the foreground job changes (a program that exits without a
    /// prompt mark); a done record stays.
    #[test]
    fn foreground_change_drops_working_record() {
        let reg = hooked_registry();
        let mut s = spec("", true);
        s.command.args = vec!["-i".into()];
        s.command.env.push(("PS1".into(), "$ ".into()));
        s.command.env.push(("ENV".into(), "/dev/null".into()));
        let id = reg.spawn(s, SIZE).unwrap();
        let t = token_of(&reg, id).unwrap();
        let fg = || reg.get(id).and_then(|e| e.session.foreground_pgid());
        wait("shell in the foreground", || fg().is_some());
        let shell = fg();

        on_hook_report(&reg, t, body("state=working:app=claude"), accept_stamp());
        reg.tick();
        reg.tick();
        assert_eq!(
            state(&reg, id),
            Some(ProgramState::Working),
            "same job: kept"
        );
        reg.write(id, b"sleep 30\n").unwrap();
        wait("sleep in the foreground", || {
            fg().is_some() && fg() != shell
        });
        reg.tick();
        assert_eq!(state(&reg, id), None, "foreground changed: working dropped");

        // A done record is not live: it survives the job ending.
        on_hook_report(&reg, t, body("state=done:app=claude"), accept_stamp());
        reg.tick();
        reg.write(id, b"\x03").unwrap();
        wait("shell back in the foreground", || fg() == shell);
        reg.tick();
        assert_eq!(state(&reg, id), Some(ProgramState::Done));
        reg.kill(id).unwrap();
    }

    /// Unpark answers `Info`, the current `Report`, then `Unparked`; other clients get `Info`
    /// then `Report`; notices raised while parked are dropped, not sent on unpark.
    #[test]
    fn unpark_sends_report_after_info_and_drops_parked_notices() {
        let reg = hooked_registry();
        let id = reg
            .spawn(
                spec(
                    "read x; printf '\\033]9;while parked\\007'; echo done; exec cat",
                    true,
                ),
                SIZE,
            )
            .unwrap();
        let t = token_of(&reg, id).unwrap();
        on_hook_report(&reg, t, body("state=working:app=claude"), accept_stamp());
        reg.park(id, Duration::from_secs(30)).unwrap();
        let (tx, rx) = mpsc::channel();
        reg.subscribe(tx);
        // Output while parked raises a notice; the ticker skips parked sessions.
        let entry = reg.parked_entry_for_test(id).unwrap();
        entry.session.write(b"\n").unwrap();
        wait("notice raised while parked", || {
            entry
                .session
                .screen()
                .cells
                .iter()
                .map(|c| c.ch)
                .collect::<String>()
                .contains("done")
        });
        drop(entry);
        reg.tick();
        let reply = crate::park::unpark_reply(&reg, 5, id);
        assert!(matches!(&reply[0], twenty2nd_proto::DaemonMsg::Info { info } if info.id == id));
        match &reply[1] {
            twenty2nd_proto::DaemonMsg::Report { session, report } => {
                assert_eq!(*session, id);
                assert_eq!(
                    report.program.as_ref().map(|p| p.state),
                    Some(ProgramState::Working)
                );
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            reply[2],
            twenty2nd_proto::DaemonMsg::Unparked { req: 5, .. }
        ));
        reg.tick();
        reg.tick();
        let events: Vec<RegistryEvent> = rx.try_iter().collect();
        let info_at = events
            .iter()
            .position(|e| matches!(e, RegistryEvent::Info(i) if i.id == id))
            .expect("Info broadcast");
        let report_at = events
            .iter()
            .position(|e| *e == RegistryEvent::Report(id))
            .expect("Report broadcast");
        assert!(info_at < report_at, "{events:?}");
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, RegistryEvent::Notice(..))),
            "a notice raised while parked was sent: {events:?}"
        );
        reg.kill(id).unwrap();
    }

    /// A hook report sent while the session is parked is applied (not lost) but not sent
    /// while parked; the unpark answer carries it.
    #[test]
    fn hook_report_while_parked_shows_after_unpark() {
        let reg = hooked_registry();
        let id = reg.spawn(spec("exec cat", true), SIZE).unwrap();
        let t = token_of_any(&reg, id);
        on_hook_report(&reg, t, body("state=working"), accept_stamp());
        reg.park(id, Duration::from_secs(30)).unwrap();
        let (tx, rx) = mpsc::channel();
        reg.subscribe(tx);
        on_hook_report(
            &reg,
            t,
            body("state=blocked:kind=permission"),
            accept_stamp(),
        );
        reg.tick();
        assert!(rx.try_iter().next().is_none(), "nothing sent while parked");
        let reply = crate::park::unpark_reply(&reg, 1, id);
        match &reply[1] {
            twenty2nd_proto::DaemonMsg::Report { report, .. } => assert_eq!(
                report.program.as_ref().map(|p| p.state),
                Some(ProgramState::Blocked)
            ),
            other => panic!("{other:?}"),
        }
        assert_eq!(state(&reg, id), Some(ProgramState::Blocked));
        reg.kill(id).unwrap();
    }

    /// A tick that began before a park (it holds the entry) sends nothing after the park's
    /// `Removed`: not the notices it took, not a report change.
    #[test]
    fn nothing_follows_removed_of_a_parked_session() {
        let reg = hooked_registry();
        let id = reg
            .spawn(
                spec(
                    "read x; printf '\\033]9;late\\007'; \\
                     printf '\\033]7501;state=working\\033\\\\'; echo done; exec cat",
                    true,
                ),
                SIZE,
            )
            .unwrap();
        let entry = reg.get(id).unwrap();
        let (tx, rx) = mpsc::channel();
        reg.subscribe(tx);
        reg.park(id, Duration::from_secs(30)).unwrap();
        entry.session.write(b"\n").unwrap();
        wait("output while parked", || {
            entry
                .session
                .screen()
                .cells
                .iter()
                .map(|c| c.ch)
                .collect::<String>()
                .contains("done")
        });
        // The racing tick, on the entry it took before the park.
        on_tick(&reg, id, &entry);
        // (Screen `Dirty` wakeups are R4's to filter: the writer skips parked sessions.)
        let events: Vec<RegistryEvent> = rx
            .try_iter()
            .filter(|e| !matches!(e, RegistryEvent::Dirty(_)))
            .collect();
        assert_eq!(events, vec![RegistryEvent::Removed(id)]);
        drop(entry);
        reg.kill(id).unwrap();
    }

    /// Records (hook and terminal) never cross a takeover: the handed-over bytes of a session
    /// with records equal those of one without.
    #[test]
    fn report_and_notice_never_reach_handoff() {
        let osc = "printf '\\033]7501;state=working:msg=c2VjcmV0\\033\\\\'; \
                   printf '\\033]9;secret notice\\007'; ";
        let mut frames = Vec::new();
        for with_records in [true, false] {
            let reg = hooked_registry();
            let pre = if with_records { osc } else { "" };
            let id = reg
                .spawn(spec(&format!("{pre}echo ready; exec cat"), true), SIZE)
                .unwrap();
            wait("ready", || screen_has(&reg, id, "ready"));
            if with_records {
                let t = token_of(&reg, id).unwrap();
                on_hook_report(
                    &reg,
                    t,
                    body("state=blocked:kind=permission:msg=c2VjcmV0"),
                    accept_stamp(),
                );
                assert_eq!(state(&reg, id), Some(ProgramState::Blocked));
            }
            reg.tick();
            let frozen = reg.freeze_all();
            assert_eq!(frozen.len(), 1);
            for (info, f) in frozen {
                let msg = HandoffMsg::Session {
                    info,
                    // Process ids differ between the two runs; nothing else may.
                    pid: 0,
                    state: f.state.clone(),
                    leader_group_owned: f.leader_group_owned,
                };
                frames.push(encode_frame(&msg).unwrap());
                drop(Session::adopt(f));
            }
        }
        assert!(
            !frames[0].windows(6).any(|w| w == b"secret"),
            "report or notice text in the handoff"
        );
        assert_eq!(frames[0], frames[1]);
    }

    fn view(state: ProgramState, app: &str) -> ProgramView {
        ProgramView {
            state,
            kind: None,
            progress: None,
            app: Some(app.into()),
            title: None,
            msg: None,
        }
    }

    /// A jump that does not move (no marks, unknown or parked session) is not an error and
    /// broadcasts nothing; the moving case is `jump_prompt_moves_viewport_end_to_end`.
    #[test]
    fn jump_prompt_that_goes_nowhere_broadcasts_nothing() {
        let reg = hooked_registry();
        let id = reg.spawn(spec("sleep 1000", false), SIZE).unwrap();
        let parked = reg.spawn(spec("sleep 1000", false), SIZE).unwrap();
        reg.park(parked, Duration::from_secs(30)).unwrap();
        let (tx, rx) = mpsc::channel();
        reg.subscribe(tx);
        for dir in [-1, 1, 0, i8::MIN, i8::MAX] {
            assert!(!jump_prompt(&reg, id, dir), "no marks: nothing to jump to");
            assert!(!jump_prompt(&reg, 999, dir), "unknown session");
            assert!(!jump_prompt(&reg, parked, dir), "parked session");
        }
        let events: Vec<RegistryEvent> = rx.try_iter().collect();
        assert!(events.is_empty(), "{events:?}");
        reg.kill(id).unwrap();
        reg.kill(parked).unwrap();
    }

    #[test]
    fn merge_prefers_the_more_urgent_then_the_hook() {
        use ProgramState::*;
        let pick = |t: Option<ProgramState>, h: Option<ProgramState>| {
            merge(t.map(|s| view(s, "term")), h.map(|s| view(s, "hook")))
                .and_then(|v| v.app)
                .unwrap_or_default()
        };
        assert_eq!(pick(None, None), "");
        assert_eq!(pick(Some(Working), None), "term");
        assert_eq!(pick(None, Some(Done)), "hook");
        assert_eq!(pick(Some(Blocked), Some(Working)), "term");
        assert_eq!(pick(Some(Working), Some(Blocked)), "hook");
        assert_eq!(pick(Some(Working), Some(Working)), "hook");
        assert_eq!(pick(Some(Error), Some(Done)), "term");
        assert!(is_live(Idle) && is_live(Working) && is_live(Blocked));
        assert!(!is_live(Done) && !is_live(Error));
    }
}

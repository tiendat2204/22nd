//! Agent hook reports: the daemon side of `ClientMsg::HookReport`.
//!
//! A hook connection's first (and only) frame is `HookReport`, accepted in place of `Hello` on
//! `daemon.sock` (so the socket's 0600 mode and the same-uid check in `server::accept_one`
//! apply to it as to any client). `conn::serve` hands the frame here and closes the
//! connection; nothing is sent back and the connection never becomes a client.
//!
//! **Token interface (consumed by the shim / S9).** A session asks for hooks by having
//! `TWENTY2ND_AGENT_HOOKS` or `TWENTY2ND_CODEX_HOOK` (non-empty) in its `SpawnSpec` env (the
//! core's `feature_env` / `codex_hook_env`). The daemon then issues a random 16-byte
//! [`HookToken`] for it at spawn and sets, in the session's environment:
//! - `TWENTY2ND_HOOK_SOCKET` (`HOOK_SOCKET_ENV`) = the daemon socket path;
//! - `TWENTY2ND_HOOK_TOKEN` (`HOOK_TOKEN_ENV`) = `HookToken::to_hex()` (32 lowercase hex).
//!
//! Every process in the session (the shim, the agent, its hooks) inherits both; nobody has to
//! export them. Any value of these two names the spawn spec carries, or the daemon inherited,
//! is removed, so a session that did not ask for hooks has neither and a client cannot choose
//! a token. The token is forgotten when the session's child exits (or the session is killed);
//! it does not survive a daemon takeover (no `HANDOFF_VERSION` carries it, 4 included), so
//! hooks of sessions adopted from an older daemon report nothing until they are respawned.
//!
//! A report is matched to its session by comparing the token with every live session's token
//! (`HookToken::ct_eq`, constant time; an unknown token is dropped silently), then applied
//! through `program::parse_report` → `Records::apply`, as PTY-scanned OSC 7501 is (see
//! `report`). Only here, never from PTY-scanned OSC 7501, is the report's `sid` read: the
//! session's agent conversation for program resume (`twenty2nd_agent::resume`). Reports are ordered by their connection's accept stamp ([`accept_stamp`]), not
//! by when their connection thread got to them. Never log the token or the report text.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV};
use twenty2nd_proto::{HookReportBody, HookToken};
use twenty2nd_term::program::{parse_report, Report};
use twenty2nd_term::CommandSpec;

use crate::registry::{Entry, Registry};

/// Spawn-env names by which a session asks for hooks (set by the core only when the feature
/// is on): `TWENTY2ND_AGENT_HOOKS` (Claude settings file), `TWENTY2ND_CODEX_HOOK` (Codex
/// opt-in).
pub const HOOK_REQUEST_ENV: &[&str] = &["TWENTY2ND_AGENT_HOOKS", "TWENTY2ND_CODEX_HOOK"];

static ACCEPTED: AtomicU64 = AtomicU64::new(0);

/// A stamp for a connection just accepted: strictly increasing in accept order. Taken on the
/// accept thread, so two hook reports apply in the order their connections were accepted.
pub fn accept_stamp() -> u64 {
    ACCEPTED.fetch_add(1, Ordering::Relaxed) + 1
}

/// A fresh random token (`arc4random_buf`: never fails, needs no seeding).
fn new_token() -> HookToken {
    let mut bytes = [0u8; 16];
    // SAFETY: writes exactly `bytes.len()` bytes into the local buffer.
    unsafe { libc::arc4random_buf(bytes.as_mut_ptr().cast(), bytes.len()) };
    HookToken::from_bytes(bytes)
}

/// Before a spawn: strip any hook socket / token from the command's environment, and when the
/// command asks for hooks and the daemon has a socket, issue a token and export both (see the
/// module doc). Returns the token to keep for the session.
pub(crate) fn prepare_spawn(cmd: &mut CommandSpec, socket: Option<&Path>) -> Option<HookToken> {
    let ours = |k: &str| k == HOOK_SOCKET_ENV || k == HOOK_TOKEN_ENV;
    cmd.env.retain(|(k, _)| !ours(k));
    for name in [HOOK_SOCKET_ENV, HOOK_TOKEN_ENV] {
        if !cmd.env_remove.iter().any(|k| k == name) {
            cmd.env_remove.push(name.to_owned());
        }
    }
    let wanted = cmd
        .env
        .iter()
        .any(|(k, v)| HOOK_REQUEST_ENV.contains(&k.as_str()) && !v.is_empty());
    if !wanted {
        return None;
    }
    let socket = socket?.to_str()?;
    let token = new_token();
    cmd.env
        .push((HOOK_SOCKET_ENV.to_owned(), socket.to_owned()));
    cmd.env.push((HOOK_TOKEN_ENV.to_owned(), token.to_hex()));
    Some(token)
}

/// Keep `token` as the session's (right after the session was created, before it is listed).
pub(crate) fn set_token(entry: &Entry, token: Option<HookToken>) {
    entry.report.lock().unwrap_or_else(|e| e.into_inner()).token = token;
}

/// Apply one hook report accepted with `stamp`. Dropped silently when it does not parse, is a
/// feature query (there is no way to answer it), or its token matches no live session.
pub(crate) fn on_hook_report(
    registry: &Registry,
    token: HookToken,
    report: HookReportBody,
    stamp: u64,
) {
    #[cfg(test)]
    tests::RECEIVED.with(|r| r.set(r.get() + 1));
    let Ok(parsed) = parse_report(report.as_str()) else {
        return;
    };
    if matches!(parsed, Report::Query) {
        return;
    }
    // Compare with every live token, without stopping at a match.
    let mut found = None;
    for (id, entry) in registry.hook_entries() {
        let hit = entry
            .report
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .token
            .as_ref()
            .is_some_and(|t| t.ct_eq(&token));
        if hit && found.is_none() {
            found = Some((id, entry));
        }
    }
    if let Some((id, entry)) = found {
        let resume = twenty2nd_agent::resume::update_of(&parsed, report.as_str());
        crate::report::apply_hook(registry, id, &entry, parsed, resume, stamp);
    }
}

/// The session's current token (tests).
#[cfg(test)]
pub(crate) fn token_of(registry: &Registry, id: twenty2nd_proto::SessionId) -> Option<HookToken> {
    registry
        .get(id)?
        .report
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .token
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use twenty2nd_agent::null_probe_factory;
    use twenty2nd_proto::{BlockKind, ProgramState, SessionId, SpawnSpec};
    use twenty2nd_term::Size;

    use super::*;

    thread_local! {
        /// Reports that reached `on_hook_report` on this thread (conn unit tests run `serve`
        /// on the test thread).
        pub(crate) static RECEIVED: Cell<u32> = const { Cell::new(0) };
    }

    pub(crate) fn spec(script: &str, hooks: bool) -> SpawnSpec {
        let mut env = vec![("A".to_owned(), "1".to_owned())];
        if hooks {
            env.push((
                "TWENTY2ND_AGENT_HOOKS".into(),
                "/x/claude-settings.json".into(),
            ));
        }
        SpawnSpec {
            command: CommandSpec {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), script.into()],
                cwd: None,
                env,
                env_remove: Vec::new(),
            },
            tag: "/w".into(),
        }
    }

    pub(crate) fn hooked_registry() -> Arc<Registry> {
        let reg = Registry::new(1, null_probe_factory());
        reg.set_hook_socket(PathBuf::from("/tmp/22nd-test/daemon.sock"));
        reg
    }

    pub(crate) fn body(s: &str) -> HookReportBody {
        HookReportBody::new(s).unwrap()
    }

    const SIZE: Size = Size { cols: 80, rows: 24 };

    fn state(reg: &Registry, id: SessionId) -> Option<ProgramState> {
        reg.report(id)?.program.map(|p| p.state)
    }

    fn env_of(cmd: &CommandSpec, k: &str) -> Option<String> {
        cmd.env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
    }

    #[test]
    fn token_and_socket_are_exported_only_when_hooks_are_asked_for() {
        let socket = Path::new("/r/daemon.sock");
        // Asked for: both exported, the token is 32 hex digits and round-trips.
        let mut cmd = spec("true", true).command;
        let token = prepare_spawn(&mut cmd, Some(socket)).expect("token issued");
        assert_eq!(
            env_of(&cmd, HOOK_SOCKET_ENV).as_deref(),
            Some("/r/daemon.sock")
        );
        let hex = env_of(&cmd, HOOK_TOKEN_ENV).unwrap();
        assert_eq!(hex.len(), 32);
        assert!(HookToken::from_hex(&hex).unwrap().ct_eq(&token));
        assert_eq!(env_of(&cmd, "A").as_deref(), Some("1"), "other env kept");
        // Codex opt-in alone also asks.
        let mut cmd = spec("true", false).command;
        cmd.env.push(("TWENTY2ND_CODEX_HOOK".into(), "1".into()));
        assert!(prepare_spawn(&mut cmd, Some(socket)).is_some());
        // Two spawns, two tokens.
        let mut a = spec("true", true).command;
        let mut b = spec("true", true).command;
        let (ta, tb) = (
            prepare_spawn(&mut a, Some(socket)).unwrap(),
            prepare_spawn(&mut b, Some(socket)).unwrap(),
        );
        assert!(!ta.ct_eq(&tb));
        // Not asked for (or no socket): neither exported, and inherited / client-supplied
        // values are stripped.
        for (hooks, socket) in [(false, Some(socket)), (true, None)] {
            let mut cmd = spec("true", hooks).command;
            cmd.env.push((HOOK_TOKEN_ENV.into(), "00".repeat(16)));
            cmd.env.push((HOOK_SOCKET_ENV.into(), "/evil".into()));
            assert!(prepare_spawn(&mut cmd, socket).is_none());
            assert_eq!(env_of(&cmd, HOOK_TOKEN_ENV), None);
            assert_eq!(env_of(&cmd, HOOK_SOCKET_ENV), None);
            assert!(cmd.env_remove.iter().any(|k| k == HOOK_TOKEN_ENV));
            assert!(cmd.env_remove.iter().any(|k| k == HOOK_SOCKET_ENV));
        }
        // An empty request value does not count.
        let mut cmd = spec("true", false).command;
        cmd.env
            .push(("TWENTY2ND_AGENT_HOOKS".into(), String::new()));
        assert!(prepare_spawn(&mut cmd, Some(socket)).is_none());
    }

    #[test]
    fn hook_report_reaches_only_the_session_with_its_token() {
        let reg = hooked_registry();
        let a = reg.spawn(spec("exec cat", true), SIZE).unwrap();
        let b = reg.spawn(spec("exec cat", true), SIZE).unwrap();
        let plain = reg.spawn(spec("exec cat", false), SIZE).unwrap();
        let ta = token_of(&reg, a).unwrap();
        assert!(token_of(&reg, plain).is_none());
        on_hook_report(&reg, ta, body("state=working:app=claude"), accept_stamp());
        assert_eq!(state(&reg, a), Some(ProgramState::Working));
        assert_eq!(state(&reg, b), None);
        assert_eq!(state(&reg, plain), None);
        // Unknown token, garbage, a query: nothing changes.
        let before = reg.report(a);
        on_hook_report(
            &reg,
            HookToken::from_bytes([9; 16]),
            body("state=blocked"),
            accept_stamp(),
        );
        on_hook_report(&reg, ta, body("garbage"), accept_stamp());
        on_hook_report(&reg, ta, body("?"), accept_stamp());
        assert_eq!(reg.report(a), before);
        assert_eq!(state(&reg, b), None);
        // Blocked with a message; then clear.
        on_hook_report(
            &reg,
            ta,
            body("state=blocked:kind=permission:msg=QWxsb3cgQmFzaD8=:app=claude"),
            accept_stamp(),
        );
        let p = reg.report(a).unwrap().program.unwrap();
        assert_eq!(p.state, ProgramState::Blocked);
        assert_eq!(p.kind, Some(BlockKind::Permission));
        assert_eq!(p.msg.as_deref(), Some("Allow Bash?"));
        on_hook_report(&reg, ta, body("state=clear"), accept_stamp());
        assert_eq!(state(&reg, a), None);
        for id in [a, b, plain] {
            reg.kill(id).unwrap();
        }
    }

    /// S5 review: hook connections run on their own threads, so the report accepted first may
    /// be handled last. It must not overwrite the newer one.
    #[test]
    fn hook_reports_apply_in_accept_order() {
        let reg = hooked_registry();
        let id = reg.spawn(spec("exec cat", true), SIZE).unwrap();
        let t = token_of(&reg, id).unwrap();
        let pre_tool_use = accept_stamp();
        let permission_request = accept_stamp();
        on_hook_report(
            &reg,
            t,
            body("state=blocked:kind=permission"),
            permission_request,
        );
        on_hook_report(&reg, t, body("state=working"), pre_tool_use);
        assert_eq!(state(&reg, id), Some(ProgramState::Blocked));
        on_hook_report(&reg, t, body("state=working"), accept_stamp());
        assert_eq!(state(&reg, id), Some(ProgramState::Working));
        reg.kill(id).unwrap();
    }

    /// F1 (review minor 4): a program printing an OSC 7501 report with a `sid` into its own
    /// terminal never sets the session's conversation: only token-checked hook reports do.
    /// The report itself is applied (so the scan did run), and nothing is said about resume.
    #[test]
    fn pty_scanned_sid_never_sets_the_conversation() {
        let reg = hooked_registry();
        let script = "printf '\\033]7501;state=working:app=claude:\
                      sid=3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f\\007'; exec cat";
        let id = reg.spawn(spec(script, true), SIZE).unwrap();
        let start = Instant::now();
        while state(&reg, id) != Some(ProgramState::Working) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "report never scanned"
            );
            reg.tick();
            std::thread::sleep(Duration::from_millis(20));
        }
        reg.tick();
        assert_eq!(reg.resume(id), None);
        assert!(
            reg.resume_msg(id).is_none(),
            "nothing said before a hook speaks"
        );
        reg.kill(id).unwrap();
    }

    /// F1: a hook report's `sid` becomes the session's conversation; `state=clear` and the
    /// session's exit drop it; a bad sid or an unknown token sets nothing.
    #[test]
    fn hook_sid_sets_and_clears_the_conversation() {
        const ID: &str = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";
        let reg = hooked_registry();
        let a = reg.spawn(spec("read x", true), SIZE).unwrap();
        let b = reg.spawn(spec("exec cat", true), SIZE).unwrap();
        let ta = token_of(&reg, a).unwrap();
        let sid = |s: &str| body(&format!("state=working:app=claude:sid={s}"));
        on_hook_report(&reg, ta, sid("x;rm"), accept_stamp());
        assert_eq!(reg.resume(a), None, "not a uuid");
        on_hook_report(
            &reg,
            HookToken::from_bytes([9; 16]),
            sid(ID),
            accept_stamp(),
        );
        assert_eq!(reg.resume(a), None, "unknown token");
        assert!(reg.resume_msg(a).is_none(), "no hook has spoken yet");
        on_hook_report(&reg, ta, sid(ID), accept_stamp());
        let r = reg.resume(a).expect("set");
        assert!(matches!(
            reg.resume_msg(a),
            Some(twenty2nd_proto::DaemonMsg::Resume {
                resume: Some(_),
                ..
            })
        ));
        assert!(reg.resume_msg(b).is_none());
        assert_eq!(r.agent, twenty2nd_proto::AgentKind::Claude);
        assert_eq!(r.id.as_str(), ID);
        assert_eq!(reg.resume(b), None);
        on_hook_report(&reg, ta, body("state=clear"), accept_stamp());
        assert_eq!(reg.resume(a), None, "SessionEnd clears it");
        assert!(matches!(
            reg.resume_msg(a),
            Some(twenty2nd_proto::DaemonMsg::Resume { resume: None, .. })
        ));
        on_hook_report(&reg, ta, sid(ID), accept_stamp());
        assert!(reg.resume(a).is_some());
        reg.write(a, b"\n").unwrap();
        let start = Instant::now();
        while reg
            .list()
            .iter()
            .find(|s| s.id == a)
            .unwrap()
            .exit
            .is_none()
        {
            assert!(start.elapsed() < Duration::from_secs(10), "never exited");
            std::thread::sleep(Duration::from_millis(20));
        }
        reg.tick();
        assert_eq!(reg.resume(a), None, "dropped on exit");
        for id in [a, b] {
            reg.kill(id).unwrap();
        }
    }

    #[test]
    fn token_is_forgotten_when_the_session_exits() {
        let reg = hooked_registry();
        let id = reg.spawn(spec("read x", true), SIZE).unwrap();
        let t = token_of(&reg, id).unwrap();
        on_hook_report(&reg, t, body("state=working"), accept_stamp());
        assert_eq!(state(&reg, id), Some(ProgramState::Working));
        reg.write(id, b"\n").unwrap();
        let start = Instant::now();
        while reg.list()[0].exit.is_none() {
            assert!(start.elapsed() < Duration::from_secs(10), "never exited");
            std::thread::sleep(Duration::from_millis(20));
        }
        reg.tick();
        assert!(token_of(&reg, id).is_none(), "token forgotten on exit");
        assert_eq!(state(&reg, id), None, "live hook record dropped on exit");
        on_hook_report(&reg, t, body("state=working"), accept_stamp());
        assert_eq!(state(&reg, id), None, "a report after exit is not applied");
        reg.kill(id).unwrap();
    }
}

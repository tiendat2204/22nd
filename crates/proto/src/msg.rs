//! Messages exchanged over the daemon socket.
//!
//! # Wire compatibility
//!
//! Postcard encodes enum variants by index and struct fields by position, with no names. So:
//! - `ClientMsg::Hello` and `ClientMsg::Takeover` must stay variants 0 and 1 with their current
//!   fields: they are the first frame any daemon reads, from clients of any version.
//!   `ClientMsg::HookReport` (17) is the only other first frame a daemon accepts.
//! - `DaemonMsg::Welcome` (index 0) and `DaemonMsg::Error` (index 6) keep their index and
//!   layout: an old daemon answers a newer client with one of them.
//! - Any other change to `ClientMsg`/`DaemonMsg` (new variant in the middle, reordered or
//!   retyped field) bumps `PROTOCOL_VERSION`; append new variants at the end.
//! - A `ClientMsg` appended after `ListTagged` (index [`CLIENT_MSG_VARIANTS`] and up) starts
//!   with `req: u32`, also when it is otherwise never answered: a daemon built before it
//!   skips the frame and answers `Error { req: Some(req), message: UNKNOWN_REQUEST }`
//!   ([`unknown_request_id`]), so the client hears at once instead of waiting. Bump
//!   `CLIENT_MSG_VARIANTS` with each appended variant.
//! - Any change to a type reachable from `HandoffMsg` (`SessionInfo`, `Size`, `Exit`,
//!   `AgentStatus`, `AgentKind`, `AgentState`, …) or to the frozen state bytes bumps
//!   `HANDOFF_VERSION`.
//!
//! - Upgrade compatibility: a new app meets the previous release's daemon, which rejects its
//!   `Hello` on a protocol mismatch. The app then starts `22nd-daemon --takeover`, which speaks
//!   only `Hello`/`Takeover` (variants 0/1) and the handoff (`HANDOFF_VERSION`); the old
//!   daemon answers a `Takeover` whatever `PROTOCOL_VERSION` it runs. So `HANDOFF_VERSION`
//!   (and everything under `HandoffMsg`) must stay compatible with the previous release's;
//!   bump it only together with a release that still reads the old format.
//!   `upgrade_across_protocol_versions_keeps_sessions` in `crates/daemon/tests/handoff.rs`
//!   covers it.
//!
//! `wire_layout_is_pinned` in `tests/proto.rs` holds the golden bytes.
//!
//! # Debug output
//!
//! `Debug` never shows input bytes, argv, env values, handoff state or program text: `{msg:?}`
//! is safe to log. `ClientMsg::Input` and `HandoffMsg::Session` print only byte counts;
//! `SpawnSpec` delegates to `CommandSpec`'s redacting `Debug`; the `title` / `msg` / `body` of
//! `DaemonMsg::Report` / `Notice` print as lengths (`twenty2nd_term::program`);
//! `ClientMsg::HookReport` hides its token and prints the report's length.

use std::fmt;

use serde::{Deserialize, Serialize};
/// The program-status types carried by `DaemonMsg::Report` / `Notice`, re-exported so wire
/// users need only this crate.
pub use twenty2nd_term::program::{
    BlockKind, ProgramState, ProgramView, Progress94, SessionReport, TermNotice,
};
use twenty2nd_term::{CommandSpec, Exit, Match, Size};

use crate::diff::ScreenUpdate;
pub use crate::hook::{HookReportBody, HookToken};

/// Version of `ClientMsg`/`DaemonMsg`; checked in `Hello`.
///
/// 2: `DaemonMsg::Epoch` follows `Welcome`.
/// 3: `ClientMsg::KillReq`, answered by `DaemonMsg::Killed` or `DaemonMsg::Error`.
/// 4: `ClientMsg::Detail`, answered by `DaemonMsg::Detail`.
/// 5: `ClientMsg::Search` (answered by `DaemonMsg::Matches`) and `ClientMsg::ScrollTo`.
/// 6: `ScreenUpdate::scrolled` (rows ever scrolled into history, sent also when only it
///    changed) and `ClientMsg::ScrollTo::history` (the line's base, so output in flight does
///    not move the target).
/// 7: `ClientMsg::Park` / `Unpark` (answered by `DaemonMsg::Parked` / `Unparked` or
///    `Error`), `ClientMsg::JumpPrompt`, and `DaemonMsg::Report` / `Notice` (program status,
///    cwd and terminal notifications), and `ClientMsg::HookReport` (a first frame in place of
///    `Hello`, from an agent hook), `DaemonMsg::Ports` (listening ports, the ports chip),
///    `DaemonMsg::Resume` (the session's agent conversation, F1), `ClientMsg::ListParked`
///    (legacy, answered by `DaemonMsg::ParkedList`: parked sessions only, from dev builds of
///    one day) and `ClientMsg::ListTagged` (answered by `DaemonMsg::TaggedList`: every session
///    of a worktree being deleted). Nothing reachable from `HandoffMsg` changed.
pub const PROTOCOL_VERSION: u32 = 7;
/// Version of the daemon-to-daemon takeover (`HandoffMsg` and the frozen state format).
///
/// 2: `HandoffMsg::Begin` carries the daemon epoch, plus the lock and listening socket fds.
/// 3: `HandoffMsg::Session` carries `leader_group_owned`.
/// 4: frozen state is the engine-tagged envelope (state v2); a v4 daemon also serves and
///    takes v3.
pub const HANDOFF_VERSION: u32 = 4;

/// Daemon-assigned session id: starts at 1, never reused, survives takeover.
pub type SessionId = u64;

/// The `DaemonMsg::Error` message for a session the daemon does not have. Clients compare
/// against it to tell "confirmed absent" from other failures, so it is built only here.
pub fn no_such_session(id: SessionId) -> String {
    format!("no such session: {id}")
}

/// The `DaemonMsg::Error` message for a spawn refused while a takeover drains the daemon.
/// Clients compare against it to retry the spawn once the takeover is over.
pub const DAEMON_DRAINING: &str = "the daemon is being upgraded; try again in a moment";

/// `ClientMsg` variants this build knows (the last index + 1). See the module docs.
pub const CLIENT_MSG_VARIANTS: u32 = 20;

/// The `DaemonMsg::Error` message for a client frame the daemon could not decode (a request
/// appended after it was built). The connection stays open.
pub const UNKNOWN_REQUEST: &str = "this daemon does not know that request (it is older)";

/// The request id of a client frame this build could not decode, when it can be told: a
/// variant appended after this build (index `CLIENT_MSG_VARIANTS` or more) starts with
/// `req: u32` (see the module docs). `None` for a known variant whose fields did not decode,
/// or for bytes that do not even start with two varints.
pub fn unknown_request_id(payload: &[u8]) -> Option<u32> {
    let ((index, req), _) = postcard::take_from_bytes::<(u32, u32)>(payload).ok()?;
    (index >= CLIENT_MSG_VARIANTS).then_some(req)
}

/// Most sessions one daemon keeps parked for Undo Close (`ClientMsg::Park`); parking one more
/// kills the oldest parked one. The core's undo stack uses the same cap.
pub const MAX_PARKED: usize = 16;

/// Longest a session stays parked: a longer `ClientMsg::Park::ttl_secs` is clamped to it.
pub const MAX_PARK_TTL_SECS: u32 = 600;

/// What to spawn and where it belongs. `Debug` is redacted (see the module docs).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnSpec {
    pub command: CommandSpec,
    /// Canonical worktree path the session belongs to.
    pub tag: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentKind {
    Claude,
    Codex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AgentState {
    #[default]
    NoAgent,
    Running,
    Waiting,
}

/// Agent detected in a session's foreground and what it is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AgentStatus {
    pub agent: Option<AgentKind>,
    pub state: AgentState,
    /// The agent rang the bell and nobody has typed since.
    pub attention: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: SessionId,
    pub tag: String,
    pub title: Option<String>,
    pub size: Size,
    pub exit: Option<Exit>,
    pub status: AgentStatus,
}

/// The foreground process of a session, for the pane header and the agent info panel. Taken
/// from the kernel's process table; `fg_name` is the executable's basename, never argv.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionDetail {
    pub fg_pid: i32,
    pub fg_name: String,
    /// Start time of `fg_pid`, Unix seconds.
    pub fg_started_unix: u64,
}

/// App (or a takeover daemon) → daemon. Variant order is wire format (see module docs).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMsg {
    /// First frame of a client connection. Must stay variant 0, fields unchanged.
    Hello {
        protocol: u32,
        build: String,
    },
    /// First frame of a takeover connection from a newer daemon (Track B2). Must stay
    /// variant 1, fields unchanged.
    Takeover {
        handoff_version: u32,
        build: String,
    },
    Spawn {
        req: u32,
        spec: SpawnSpec,
        size: Size,
    },
    List {
        req: u32,
    },
    /// Start mirroring: one full screen update, then diffs.
    Attach {
        session: SessionId,
    },
    Detach {
        session: SessionId,
    },
    Input {
        session: SessionId,
        bytes: Vec<u8>,
    },
    Resize {
        session: SessionId,
        size: Size,
    },
    Scroll {
        session: SessionId,
        lines: i32,
    },
    /// Kill the process tree and forget the session; also removes an exited session. No
    /// answer on success; prefer `KillReq`.
    Kill {
        session: SessionId,
    },
    /// Like `Kill`, acknowledged: `Killed` once the session is forgotten and its whole process
    /// tree is confirmed gone (after the SIGHUP grace and a SIGKILL if needed), or
    /// `Error { req: Some(req) }` when it was refused (no such session, or it is being handed
    /// over to a new daemon) or the processes could not be confirmed gone.
    KillReq {
        req: u32,
        session: SessionId,
    },
    /// Ask for the session's foreground process; answered by `DaemonMsg::Detail`.
    Detail {
        req: u32,
        session: SessionId,
    },
    /// Search the session's scrollback and screen; answered by `DaemonMsg::Matches` (or
    /// `Error { req: Some(req) }` for an unknown session). The daemon searches off its tick
    /// loop, so the answer may come after later replies.
    Search {
        req: u32,
        session: SessionId,
        query: String,
        case_sensitive: bool,
    },
    /// Scroll the session's viewport so that `line` (a `Match::line`) is visible. `line` is
    /// live-relative as of `history` rows ever scrolled into history (mod 2^32, the base of
    /// `Matches::history` / `ScreenUpdate::scrolled`): the daemon moves it by the rows that
    /// landed since, so `line + history` is the stable target. No answer; the new screen
    /// follows as usual.
    ScrollTo {
        session: SessionId,
        line: i32,
        history: u32,
    },
    /// Keep the session running but hidden (Undo Close) for `ttl_secs` (clamped to
    /// `MAX_PARK_TTL_SECS`), detached from every client (they get `Removed`) and left out of
    /// `List`; killed at the deadline, or to make room past `MAX_PARKED`.
    /// Answered by `DaemonMsg::Parked` or `Error { req: Some(req) }`.
    Park {
        req: u32,
        session: SessionId,
        ttl_secs: u32,
    },
    /// Bring a parked session back. Answered by `DaemonMsg::Unparked` or
    /// `Error { req: Some(req) }` (`no_such_session` once it expired). Ordering contract: on
    /// success the daemon first sends the session's `Info` (and its `Report`) on this same
    /// connection, then `Unparked`, so a client that waits for `Unparked` already knows the
    /// session and can attach to it at once.
    Unpark {
        req: u32,
        session: SessionId,
    },
    /// Scroll the viewport to the previous (`dir < 0`) or next shell prompt mark. No answer;
    /// the new screen follows as usual.
    JumpPrompt {
        session: SessionId,
        dir: i8,
    },
    /// An agent hook's program-status report (`22nd-daemon hook`). Accepted only as the
    /// **first frame of a connection, in place of `Hello`**: the daemon routes `report` (an
    /// OSC 7501 body) to the session that owns `token`, sends nothing back and closes. Such a
    /// connection never becomes a client. An unknown token, an oversized report, or a
    /// `HookReport` on a connection that already said `Hello` is dropped. An older daemon
    /// cannot decode it and simply closes. `Debug` redacts both fields.
    HookReport {
        token: HookToken,
        report: HookReportBody,
    },
    /// Legacy: parked sessions tagged `tag` only, answered by `DaemonMsg::ParkedList`. Dev
    /// builds of one day (230733b..efe65cd) sent and answered it; it stays decodable and
    /// answered as they did. A client never takes its answer as every session of the tag:
    /// it leaves out live and exiting ones. Use `ListTagged`.
    ListParked {
        req: u32,
        tag: String,
    },
    /// Every session tagged `tag`, read under one registry lock: live, parked for Undo Close
    /// (by any client, also an app run that has quit since: `List` leaves those out) and being
    /// killed (a kill of one waits for that kill). Deleting a worktree stops these, then asks
    /// again to confirm none is left. Answered by `DaemonMsg::TaggedList`. Appended in 7: an
    /// older daemon answers `Error { UNKNOWN_REQUEST }` or closes the connection on it, and a
    /// client then does not delete (it never falls back to `List`).
    ListTagged {
        req: u32,
        tag: String,
    },
}

/// Daemon → app. Variant order is wire format (see module docs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DaemonMsg {
    /// Must stay variant 0, fields unchanged.
    Welcome {
        protocol: u32,
        build: String,
        pid: u32,
    },
    Spawned {
        req: u32,
        session: SessionId,
    },
    Sessions {
        req: u32,
        sessions: Vec<SessionInfo>,
    },
    Screen {
        session: SessionId,
        update: ScreenUpdate,
    },
    /// Title, agent status or exit changed.
    Info {
        info: SessionInfo,
    },
    Removed {
        session: SessionId,
    },
    /// Must stay variant 6, fields unchanged.
    Error {
        req: Option<u32>,
        message: String,
    },
    /// Sent right after `Welcome`. Random per daemon start and kept across a takeover: session
    /// ids are only meaningful within one epoch, so a client that reconnects into a different
    /// epoch drops everything it mirrored.
    Epoch {
        epoch: u64,
    },
    /// Answer to `KillReq`.
    Killed {
        req: u32,
        session: SessionId,
    },
    /// Answer to `Detail`; `None` for an unknown or exited session.
    Detail {
        req: u32,
        detail: Option<SessionDetail>,
    },
    /// Answer to `Search`: at most 1000 matches, top to bottom, in live-screen lines (stale
    /// after output). `history` is the count of rows ever scrolled into the session's history
    /// when the search started, mod 2^32 (daemons before this change sent the
    /// scrollback size, the same value until the scrollback is full; the field kept its name
    /// and type): `line + history` is a position that output does not move, also once the
    /// scrollback is full.
    Matches {
        req: u32,
        session: SessionId,
        matches: Vec<Match>,
        history: u32,
    },
    /// The session's program status and working directory: on attach and on change.
    Report {
        session: SessionId,
        report: SessionReport,
    },
    /// A one-shot terminal notification (OSC 9 / 777) from the session.
    Notice {
        session: SessionId,
        notice: TermNotice,
    },
    /// Answer to `Park`.
    Parked {
        req: u32,
        session: SessionId,
    },
    /// Answer to `Unpark`. Always preceded, on the same connection, by the session's `Info`
    /// (and `Report`): see `ClientMsg::Unpark`.
    Unparked {
        req: u32,
        session: SessionId,
    },
    /// The TCP ports the session's processes listen on (its session id's members), sorted,
    /// without duplicates: on attach and when the set changes. Polled by the daemon only while
    /// a client is connected, so it may be up to one poll (2 s) stale.
    Ports {
        session: SessionId,
        ports: Vec<u16>,
    },
    /// The agent conversation the session runs (F1 program resume), from its agent hooks;
    /// `None` once the agent is gone. Sent right after each `Report` for the session (so on
    /// attach and whenever the report or the conversation changes), but only once a hook has
    /// spoken for the session since this daemon started: a daemon that took over says
    /// nothing until then, so clients keep what they saved. Appended in 7.
    Resume {
        session: SessionId,
        resume: Option<crate::ResumeRef>,
    },
    /// Legacy answer to `ListParked`: the parked sessions with that tag only, ascending. Never
    /// the full list of a worktree's sessions.
    ParkedList {
        req: u32,
        ids: Vec<SessionId>,
    },
    /// Answer to `ListTagged`: every session with that tag (live, parked, being killed),
    /// ascending. Appended in 7.
    TaggedList {
        req: u32,
        ids: Vec<SessionId>,
    },
}

/// Old daemon ↔ new daemon, after `ClientMsg::Takeover`. Any layout change here or in a type
/// it contains bumps `HANDOFF_VERSION`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HandoffMsg {
    /// Old → new. The frame carries exactly two fds (SCM_RIGHTS): the daemon lock file (the
    /// `flock` travels with it) and the listening socket, so the socket path never stops
    /// answering. `count` `Session` frames and `End` follow.
    Begin {
        handoff_version: u32,
        old_pid: u32,
        next_id: SessionId,
        count: u32,
        /// `DaemonMsg::Epoch` of the old daemon; the new one keeps it, so clients keep their
        /// mirrors.
        epoch: u64,
    },
    /// The frame carries exactly one fd (SCM_RIGHTS): the PTY master.
    Session {
        info: SessionInfo,
        pid: i32,
        state: Vec<u8>,
        /// The leader's own process group (pgid = `pid`) is still known to be the session's
        /// (`Session::leader_group_owned`); once false, it must never be signalled.
        leader_group_owned: bool,
    },
    End,
    /// New → old: these sessions are now owned by the new daemon. The old daemon exits at
    /// once (closing the connection is the new daemon's go-ahead).
    Adopted {
        ids: Vec<SessionId>,
    },
    /// Old → new: no takeover (unsupported version, one already running), or, after
    /// `Adopted`, the old daemon kept its sessions after all.
    Refused {
        reason: String,
    },
}

impl fmt::Debug for SpawnSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpawnSpec")
            .field("command", &self.command)
            .field("tag", &self.tag)
            .finish()
    }
}

/// Prints `N bytes` instead of the bytes.
struct ByteCount(usize);

impl fmt::Debug for ByteCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

impl fmt::Debug for ClientMsg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClientMsg::Hello { protocol, build } => f
                .debug_struct("Hello")
                .field("protocol", protocol)
                .field("build", build)
                .finish(),
            ClientMsg::Takeover {
                handoff_version,
                build,
            } => f
                .debug_struct("Takeover")
                .field("handoff_version", handoff_version)
                .field("build", build)
                .finish(),
            ClientMsg::Spawn { req, spec, size } => f
                .debug_struct("Spawn")
                .field("req", req)
                .field("spec", spec)
                .field("size", size)
                .finish(),
            ClientMsg::List { req } => f.debug_struct("List").field("req", req).finish(),
            ClientMsg::Attach { session } => {
                f.debug_struct("Attach").field("session", session).finish()
            }
            ClientMsg::Detach { session } => {
                f.debug_struct("Detach").field("session", session).finish()
            }
            ClientMsg::Input { session, bytes } => f
                .debug_struct("Input")
                .field("session", session)
                .field("bytes", &ByteCount(bytes.len()))
                .finish(),
            ClientMsg::Resize { session, size } => f
                .debug_struct("Resize")
                .field("session", session)
                .field("size", size)
                .finish(),
            ClientMsg::Scroll { session, lines } => f
                .debug_struct("Scroll")
                .field("session", session)
                .field("lines", lines)
                .finish(),
            ClientMsg::Kill { session } => {
                f.debug_struct("Kill").field("session", session).finish()
            }
            ClientMsg::KillReq { req, session } => f
                .debug_struct("KillReq")
                .field("req", req)
                .field("session", session)
                .finish(),
            ClientMsg::Detail { req, session } => f
                .debug_struct("Detail")
                .field("req", req)
                .field("session", session)
                .finish(),
            ClientMsg::Search {
                req,
                session,
                query,
                case_sensitive,
            } => f
                .debug_struct("Search")
                .field("req", req)
                .field("session", session)
                .field("query", &ByteCount(query.len()))
                .field("case_sensitive", case_sensitive)
                .finish(),
            ClientMsg::ScrollTo {
                session,
                line,
                history,
            } => f
                .debug_struct("ScrollTo")
                .field("session", session)
                .field("line", line)
                .field("history", history)
                .finish(),
            ClientMsg::Park {
                req,
                session,
                ttl_secs,
            } => f
                .debug_struct("Park")
                .field("req", req)
                .field("session", session)
                .field("ttl_secs", ttl_secs)
                .finish(),
            ClientMsg::Unpark { req, session } => f
                .debug_struct("Unpark")
                .field("req", req)
                .field("session", session)
                .finish(),
            ClientMsg::JumpPrompt { session, dir } => f
                .debug_struct("JumpPrompt")
                .field("session", session)
                .field("dir", dir)
                .finish(),
            ClientMsg::HookReport { token, report } => f
                .debug_struct("HookReport")
                .field("token", token)
                .field("report", report)
                .finish(),
            ClientMsg::ListParked { req, tag } => f
                .debug_struct("ListParked")
                .field("req", req)
                .field("tag", tag)
                .finish(),
            ClientMsg::ListTagged { req, tag } => f
                .debug_struct("ListTagged")
                .field("req", req)
                .field("tag", tag)
                .finish(),
        }
    }
}

impl fmt::Debug for HandoffMsg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HandoffMsg::Begin {
                handoff_version,
                old_pid,
                next_id,
                count,
                epoch,
            } => f
                .debug_struct("Begin")
                .field("handoff_version", handoff_version)
                .field("old_pid", old_pid)
                .field("next_id", next_id)
                .field("count", count)
                .field("epoch", epoch)
                .finish(),
            HandoffMsg::Session {
                info,
                pid,
                state,
                leader_group_owned,
            } => f
                .debug_struct("Session")
                .field("info", info)
                .field("pid", pid)
                .field("state", &ByteCount(state.len()))
                .field("leader_group_owned", leader_group_owned)
                .finish(),
            HandoffMsg::End => f.write_str("End"),
            HandoffMsg::Adopted { ids } => f.debug_struct("Adopted").field("ids", ids).finish(),
            HandoffMsg::Refused { reason } => {
                f.debug_struct("Refused").field("reason", reason).finish()
            }
        }
    }
}

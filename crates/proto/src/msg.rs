//! Messages exchanged over the daemon socket.

use serde::{Deserialize, Serialize};
use twenty2nd_term::{CommandSpec, Exit, Size};

use crate::diff::ScreenUpdate;

/// Version of `ClientMsg`/`DaemonMsg`; checked in `Hello`.
pub const PROTOCOL_VERSION: u32 = 1;
/// Version of the daemon-to-daemon takeover (`HandoffMsg` and the frozen state format).
pub const HANDOFF_VERSION: u32 = 1;

/// Daemon-assigned session id: starts at 1, never reused, survives takeover.
pub type SessionId = u64;

/// What to spawn and where it belongs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// App (or a takeover daemon) → daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMsg {
    /// First frame of a client connection.
    Hello {
        protocol: u32,
        build: String,
    },
    /// First frame of a takeover connection from a newer daemon (Track B2).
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
    /// Kill the process tree and forget the session; also removes an exited session.
    Kill {
        session: SessionId,
    },
}

/// Daemon → app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DaemonMsg {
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
    Error {
        req: Option<u32>,
        message: String,
    },
}

/// Old daemon ↔ new daemon, after `ClientMsg::Takeover`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HandoffMsg {
    Begin {
        handoff_version: u32,
        old_pid: u32,
        next_id: SessionId,
        count: u32,
    },
    /// The frame carries exactly one fd (SCM_RIGHTS): the PTY master.
    Session {
        info: SessionInfo,
        pid: i32,
        state: Vec<u8>,
    },
    End,
    /// New → old: these sessions are now owned by the new daemon.
    Adopted {
        ids: Vec<SessionId>,
    },
    Refused {
        reason: String,
    },
}

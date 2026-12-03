//! The session backend the app renders from.

use std::sync::Arc;

use twenty2nd_proto::{SessionDetail, SessionId, SessionInfo, SpawnSpec};
use twenty2nd_term::{Screen, Size};

/// Called on any screen or info change, from a background thread. Must not block.
pub type Wakeup = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Connected,
    Reconnecting,
    /// Gave up reconnecting; the string says why.
    Lost(String),
}

/// Owner of terminal sessions: in-process (`InProcessBackend`) or the daemon (`DaemonClient`).
pub trait Backend: Send + Sync {
    fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId>;
    fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>>;
    /// Start mirroring the session's screen; idempotent.
    fn attach(&self, id: SessionId) -> anyhow::Result<()>;
    fn detach(&self, id: SessionId);
    fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()>;
    fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()>;
    fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()>;
    /// Kill the session's process tree and forget the session. `Ok` ⇒ the process tree is
    /// gone: the leader and every process group of the session were confirmed exited (after
    /// SIGKILL if they ignored SIGHUP), so nothing of it still runs in its directory. `Err`
    /// when that could not be confirmed (or the kill was refused): it may still be running.
    /// Blocks until then (a few seconds at most); never call it on the UI thread.
    fn kill(&self, id: SessionId) -> anyhow::Result<()>;
    /// Latest mirrored screen.
    fn screen(&self, id: SessionId) -> Option<Screen>;
    fn info(&self, id: SessionId) -> Option<SessionInfo>;
    /// The session's foreground program (basename only), pid and start time, from the process
    /// table. May block on the daemon: call it off the UI thread. `None` when unknown.
    fn detail(&self, _id: SessionId) -> Option<SessionDetail> {
        None
    }
    fn connection(&self) -> ConnectionState;
    /// Called on any screen or info change.
    fn set_wakeup(&self, f: Wakeup);
}

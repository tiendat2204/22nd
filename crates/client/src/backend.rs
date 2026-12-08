//! The session backend the app renders from.

use std::sync::Arc;
use std::time::Duration;

use anyhow::anyhow;
use twenty2nd_proto::{
    SessionDetail, SessionId, SessionInfo, SessionReport, SpawnSpec, TermNotice,
};
use twenty2nd_term::{Match, Screen, SearchOpts, Size};

/// Called on any screen or info change, from a background thread. Must not block.
pub type Wakeup = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Connected,
    Reconnecting,
    /// Gave up reconnecting; the string says why.
    Lost(String),
}

/// Matches of one search, in live-screen lines as of when the search ran.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchResult {
    /// At most 1000, top to bottom.
    pub matches: Vec<Match>,
    /// Rows ever scrolled into history at search time (mod 2^32): `line + history` is a
    /// position output does not move, also once the scrollback is full.
    pub history: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchPoll {
    Pending,
    Ready(SearchResult),
    /// Replaced by a newer search, or the connection was lost.
    Lost,
}

/// `kill` (or `unpark`) failed because the backend itself reported the session absent (it
/// was already killed, exited and removed, or its park expired): nothing of it is left
/// running. Any other kill error means the session may still run. `Display` is the daemon's "no such session: N".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoSuchSession(pub SessionId);

impl std::fmt::Display for NoSuchSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&twenty2nd_proto::no_such_session(self.0))
    }
}

impl std::error::Error for NoSuchSession {}

/// Why [`Backend::tagged_sessions`] has no answer.
#[derive(Debug)]
pub enum TaggedError {
    /// The backend does not have the query (a daemon that answered `UNKNOWN_REQUEST`, or a
    /// backend without it). Never a reason to fall back to `sessions`, which leaves out
    /// parked sessions: the caller must treat the answer as unknown.
    Unsupported,
    /// Anything else (no answer in time, connection lost, refused, another epoch): the
    /// answer is unknown, so a session may still run.
    Other(anyhow::Error),
}

impl std::fmt::Display for TaggedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TaggedError::Unsupported => f.write_str("listing sessions by tag is not supported"),
            TaggedError::Other(e) => write!(f, "{e:#}"),
        }
    }
}

impl std::error::Error for TaggedError {}

impl From<anyhow::Error> for TaggedError {
    fn from(e: anyhow::Error) -> Self {
        TaggedError::Other(e)
    }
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
    /// SIGKILL if they ignored SIGHUP; on Windows, the session's Job Object reports no process
    /// left), so nothing of it still runs in its directory. `Err`
    /// when that could not be confirmed (or the kill was refused): it may still be running.
    /// Blocks until then (a few seconds at most); never call it on the UI thread.
    fn kill(&self, id: SessionId) -> anyhow::Result<()>;
    /// Start a search of the session's scrollback and screen; the answer comes from
    /// [`search_poll`](Self::search_poll) with the returned ticket. Only the newest search per
    /// session is answered: starting another drops the older one. `None` when this backend
    /// cannot search the scrollback (the caller searches the visible [`Screen`] itself).
    fn search_start(&self, _id: SessionId, _query: &str, _opts: SearchOpts) -> Option<u64> {
        None
    }
    /// The answer to search `ticket`, once. [`SearchPoll::Lost`] when it will never come (a
    /// newer search replaced it, or the connection was lost).
    fn search_poll(&self, _id: SessionId, _ticket: u64) -> SearchPoll {
        SearchPoll::Lost
    }
    /// Rows ever scrolled into history (mod 2^32), the base a [`SearchResult::history`] is
    /// sampled from, so a caller can tell output from scrolling also once the scrollback is
    /// full. For the daemon's mirror, the count the mirrored [`screen`](Self::screen) was taken
    /// at. `None` when unknown (no screen mirrored yet, or a backend without it).
    fn scrolled_rows(&self, _id: SessionId) -> Option<u32> {
        None
    }
    /// Scroll so that `line` (a [`Match::line`]) is visible. `line` is live-relative as of
    /// `history` rows scrolled (a [`SearchResult::history`] or [`scrolled_rows`]
    /// (Self::scrolled_rows) value): the backend moves it by the rows that landed since, so
    /// output in flight does not shift the target. `true` when the viewport was asked to move;
    /// `false` when it was already visible or the backend cannot scroll to it.
    fn scroll_to(&self, _id: SessionId, _line: i32, _history: u32) -> bool {
        false
    }
    /// Latest mirrored screen.
    fn screen(&self, id: SessionId) -> Option<Screen>;
    fn info(&self, id: SessionId) -> Option<SessionInfo>;
    /// The session's foreground program (basename only), pid and start time, from the process
    /// table. May block on the daemon: call it off the UI thread. `None` when unknown.
    fn detail(&self, _id: SessionId) -> Option<SessionDetail> {
        None
    }
    /// Shell integration state (cwd, prompt phase, last exit) when the shell reports it.
    fn shell_state(&self, _id: SessionId) -> Option<twenty2nd_term::ShellState> {
        None
    }
    /// The session's latest program status and working directory (OSC 7501 / 9;4 / 7), as
    /// last reported. `None` when nothing was reported or the backend does not track it.
    fn report(&self, _id: SessionId) -> Option<SessionReport> {
        None
    }
    /// The TCP ports the session's processes listen on, sorted, as last reported (the ports
    /// chip). Empty when none, or when the backend does not track them (in process).
    fn ports(&self, _id: SessionId) -> Vec<u16> {
        Vec::new()
    }
    /// The agent conversation the session runs (F1 program resume, from its agent hooks):
    /// `None` while the backend has not said (nothing received yet, or not tracked),
    /// `Some(None)` when it said there is none.
    fn resume(&self, _id: SessionId) -> Option<Option<twenty2nd_proto::ResumeRef>> {
        None
    }
    /// Terminal notifications (OSC 9 / 777) received since the last call, oldest first.
    fn take_notices(&self) -> Vec<(SessionId, TermNotice)> {
        Vec::new()
    }
    /// Keep the session running but hidden for `ttl` (Undo Close); it is killed at the
    /// deadline unless [`unpark`](Self::unpark)ed. Blocks for the answer: never call it on the
    /// UI thread. `Err` when refused or unsupported.
    fn park(&self, _id: SessionId, _ttl: Duration) -> anyhow::Result<()> {
        Err(anyhow!("parking sessions is not supported by this backend"))
    }
    /// Bring a parked session back. Blocks for the answer: never call it on the UI thread.
    /// `Err` once it expired, or when unsupported.
    fn unpark(&self, _id: SessionId) -> anyhow::Result<()> {
        Err(anyhow!("parking sessions is not supported by this backend"))
    }
    /// Every session tagged `tag`, in one answer: live, parked for Undo Close (also by an
    /// earlier app run: [`sessions`](Self::sessions) leaves those out) and being killed.
    /// Deleting a worktree stops these, then asks again to confirm none is left. Blocks for
    /// the answer: never call it on the UI thread. `Ok` only for a real answer.
    /// [`TaggedError::Unsupported`] when the backend says it does not have the query (an older
    /// daemon); any other failure is [`TaggedError::Other`]. Either way the answer is unknown,
    /// and a worktree delete must not go ahead.
    fn tagged_sessions(&self, _tag: &str) -> Result<Vec<SessionId>, TaggedError> {
        Err(TaggedError::Unsupported)
    }
    /// Scroll to the previous (`dir < 0`) or next shell prompt. `true` when asked (daemon) or
    /// moved (in process); `false` when unsupported.
    fn jump_prompt(&self, _id: SessionId, _dir: i8) -> bool {
        false
    }
    fn connection(&self) -> ConnectionState;
    /// Called on any screen or info change.
    fn set_wakeup(&self, f: Wakeup);
}

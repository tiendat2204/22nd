//! Parking closed sessions for Undo Close: a parked session keeps running, hidden from `List`
//! and detached from every client, until it is unparked or its deadline passes.
//!
//! Scaffold: parking is refused until the registry keeps parked sessions.
//!
//! Contract for the implementation (R4), relied on by the client:
//! - `Unpark` succeeds by sending the session's `Info` (and `Report`) on the asking
//!   connection first, then `Unparked` (see `ClientMsg::Unpark`).
//! - `Kill` / `KillReq` of a parked session must work (the client forgets a parked session
//!   but may still kill it, e.g. when Undo Close is given up or its worktree is deleted).
//! - Parking must tell every other connection the session is gone (`Removed` or an
//!   equivalent), so no other client keeps a mirror or a tab of it.
//! - The client forgets the session on `Parked`. A `Park` whose answer comes after the
//!   client's 5 s timeout therefore leaves the session parked in the daemon and forgotten in
//!   that client (the park reported an error); it is killed at its deadline, or unparked by
//!   id.

use std::time::Duration;

use anyhow::bail;
use twenty2nd_proto::SessionId;

use crate::registry::Registry;

/// Park `session` for `ttl` (clamped by the registry). Scaffold: always refused.
pub fn park(_registry: &Registry, session: SessionId, _ttl: Duration) -> anyhow::Result<()> {
    bail!("session {session}: parking is not supported by this daemon yet")
}

/// Bring a parked session back. Scaffold: always refused.
pub fn unpark(_registry: &Registry, session: SessionId) -> anyhow::Result<()> {
    bail!("session {session}: parking is not supported by this daemon yet")
}

//! Parking closed sessions for Undo Close: a parked session keeps running, hidden from `List`
//! and detached from every client, until it is unparked or its deadline passes.
//!
//! Scaffold: parking is refused until the registry keeps parked sessions.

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

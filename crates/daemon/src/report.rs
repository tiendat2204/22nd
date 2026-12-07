//! Program reports, terminal notices and prompt jumps: the daemon side of OSC 7501 / 9 / 777
//! / 133.
//!
//! Scaffold: nothing is reported yet and prompt jumps are refused.

use anyhow::bail;
use twenty2nd_proto::SessionId;

use crate::registry::{Entry, Registry};

/// Per-session work on the registry's ticker (the foreground-exit rule). Scaffold: nothing.
pub(crate) fn on_tick(_entry: &Entry) {}

/// Scroll `session` to the previous (`dir < 0`) or next prompt mark. Scaffold: always refused.
pub fn jump_prompt(_registry: &Registry, session: SessionId, _dir: i8) -> anyhow::Result<()> {
    bail!("session {session}: prompt jumps are not supported by this daemon yet")
}

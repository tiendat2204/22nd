//! Ghostty snapshot export with a budget (GE7).

use super::GhosttyEngine;

pub(super) fn export_within(
    _e: &mut GhosttyEngine,
    _title: Option<&str>,
    _budget: Option<usize>,
) -> anyhow::Result<(Vec<u8>, bool)> {
    todo!("GE7: ghostty_snapshot_encode within the budget")
}

pub(super) fn export_whole(
    _e: &mut GhosttyEngine,
    _title: Option<&str>,
    _cap: usize,
) -> anyhow::Result<Option<Vec<u8>>> {
    todo!("GE7: ghostty_snapshot_encode up to the cap")
}

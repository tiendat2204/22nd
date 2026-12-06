//! The daemon epoch and the per-epoch view of a backend.

use std::sync::Arc;

use twenty2nd_client::Backend;

/// The current daemon epoch: sessions of different epochs are different sessions even when
/// their ids are equal. `None` while it is not known (e.g. right after a reconnect).
pub type EpochFn = Arc<dyn Fn() -> Option<u64> + Send + Sync>;

/// The backend as seen from one epoch: its session commands (attach, write, resize, scroll,
/// kill) and listing are refused once the daemon is of another epoch, so an id the view holds
/// can never reach a session of another lineage that happens to share it.
pub type ScopeFn = Arc<dyn Fn(u64) -> Arc<dyn Backend> + Send + Sync>;

/// A scope that ignores the epoch: one lineage only (in-process sessions).
pub fn identity_scope(backend: Arc<dyn Backend>) -> ScopeFn {
    Arc::new(move |_| Arc::clone(&backend))
}

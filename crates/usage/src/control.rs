//! Cancellation for one fetch: an atomic flag (set by the service when a switch goes off,
//! under its lock) plus an optional gate re-checked at each step (the service's gate takes the
//! lock and asks the current settings).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Default)]
pub struct FetchControl {
    cancelled: Arc<AtomicBool>,
    gate: Option<Box<dyn Fn() -> bool + Send + Sync>>,
}

impl std::fmt::Debug for FetchControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FetchControl")
            .field("cancelled", &self.cancelled.load(Ordering::SeqCst))
            .finish_non_exhaustive()
    }
}

impl FetchControl {
    /// `gate` returns whether the fetch may continue; checked before each sensitive step.
    pub fn with_gate(gate: impl Fn() -> bool + Send + Sync + 'static) -> FetchControl {
        FetchControl {
            cancelled: Arc::default(),
            gate: Some(Box::new(gate)),
        }
    }

    pub(crate) fn with_flag(
        cancelled: Arc<AtomicBool>,
        gate: impl Fn() -> bool + Send + Sync + 'static,
    ) -> FetchControl {
        FetchControl {
            cancelled,
            gate: Some(Box::new(gate)),
        }
    }

    /// Stops the fetch: any running child (security, curl, codex) is killed promptly.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// True once cancelled or when the gate refuses (which also latches the flag).
    pub fn should_stop(&self) -> bool {
        if self.cancelled.load(Ordering::SeqCst) {
            return true;
        }
        if self.gate.as_ref().is_some_and(|g| !g()) {
            self.cancel();
            return true;
        }
        false
    }

    /// Cheap check for polling loops (no gate call).
    #[cfg(unix)]
    pub(crate) fn flag(&self) -> &AtomicBool {
        &self.cancelled
    }
}

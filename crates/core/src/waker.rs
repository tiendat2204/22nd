//! A handle that asks the frontend for a new frame: core code calls it where the egui app used
//! to call `ctx.request_repaint()`. The egui adapter wraps an `egui::Context`; the gpui frontend
//! will wrap its own notifier.

use std::fmt;
use std::sync::Arc;

/// Wakes the UI. Cheap to clone; clones share the closure.
#[derive(Clone)]
pub struct Waker(Arc<dyn Fn() + Send + Sync>);

impl Waker {
    pub fn new(f: impl Fn() + Send + Sync + 'static) -> Waker {
        Waker(Arc::new(f))
    }

    /// A waker that does nothing (tests, headless use).
    pub fn noop() -> Waker {
        Waker::new(|| {})
    }

    pub fn wake(&self) {
        (self.0)()
    }
}

impl fmt::Debug for Waker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Waker(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn wake_calls_the_closure() {
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        let waker = Waker::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        });
        waker.wake();
        waker.clone().wake();
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn noop_does_nothing() {
        let waker = Waker::noop();
        waker.wake();
        waker.wake();
        assert!(format!("{waker:?}").contains("Waker"));
    }
}

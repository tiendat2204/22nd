//! [`SharedCore`]: the one `WorkspaceCore`, shared by the shell and its terminal views (the
//! views' `TerminalState`s live in it, as `core.terminal(id)`).
//!
//! **The rule (G7 / G8 and everyone after):** the core is reached only through
//! [`SharedCore::with`] / [`SharedCore::with_mut`], for one step, and nothing inside those
//! closures may synchronously reach the core again: no `view.update` / `entity.update` and no
//! `entity.read` of the shell or a terminal view (a terminal view's methods borrow the core
//! themselves, so that would borrow it twice). Deferred `cx` calls are fine inside: `notify`,
//! `defer`, `emit`, `spawn`, `window.defer`, clipboard writes, channel sends. Take what you
//! need out, end the closure, then update the views. A broken rule panics at once with this
//! message and the caller's location, never later.

use std::cell::RefCell;
use std::rc::Rc;

use twenty2nd_core::workspace::WorkspaceCore;

/// What a double borrow says.
const RULE: &str = "WorkspaceCore is already borrowed: never update a terminal view or call \
    into gpui inside SharedCore::with / with_mut (take what you need out, end the closure, \
    then act)";

/// The shared core. Cloning shares it.
#[derive(Clone)]
pub struct SharedCore(Rc<RefCell<WorkspaceCore>>);

impl SharedCore {
    pub fn new(core: WorkspaceCore) -> SharedCore {
        SharedCore(Rc::new(RefCell::new(core)))
    }

    /// Read the core for one step.
    #[track_caller]
    pub fn with<R>(&self, f: impl FnOnce(&WorkspaceCore) -> R) -> R {
        let core = self.0.try_borrow().unwrap_or_else(|_| panic!("{RULE}"));
        f(&core)
    }

    /// Change the core for one step.
    #[track_caller]
    pub fn with_mut<R>(&self, f: impl FnOnce(&mut WorkspaceCore) -> R) -> R {
        let mut core = self.0.try_borrow_mut().unwrap_or_else(|_| panic!("{RULE}"));
        f(&mut core)
    }

    /// A read borrow held by the caller (tests and test accessors only).
    #[cfg(any(test, feature = "test-support"))]
    #[track_caller]
    pub fn peek(&self) -> std::cell::Ref<'_, WorkspaceCore> {
        self.0.try_borrow().unwrap_or_else(|_| panic!("{RULE}"))
    }

    /// A write borrow held by the caller (tests only).
    #[cfg(any(test, feature = "test-support"))]
    #[track_caller]
    pub fn peek_mut(&self) -> std::cell::RefMut<'_, WorkspaceCore> {
        self.0.try_borrow_mut().unwrap_or_else(|_| panic!("{RULE}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "never update a terminal view")]
    fn a_nested_borrow_names_the_rule() {
        twenty2nd_core::test_env::isolate_git();
        let dir = twenty2nd_core::test_env::tempdir();
        let backend: std::sync::Arc<dyn twenty2nd_client::Backend> =
            std::sync::Arc::new(twenty2nd_core::fake_backend::FakeBackend::default());
        let ws: std::sync::Arc<dyn twenty2nd_client::Workspace> =
            std::sync::Arc::new(twenty2nd_client::MemoryWorkspace::new(Vec::new()));
        let core = SharedCore::new(WorkspaceCore::new(
            backend,
            ws,
            dir.path().join("layout.json"),
            false,
            twenty2nd_core::waker::Waker::noop(),
        ));
        let inner = core.clone();
        core.with_mut(|_| inner.with(|_| ()));
    }
}

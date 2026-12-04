//! Keep the Mac from idle-sleeping while any agent session is running.

use std::collections::HashSet;
use twenty2nd_proto::SessionId;

/// Acquire/release of the OS power assertion; faked in tests.
pub trait PowerBackend {
    /// Take the assertion. Returns false on failure (nothing is held then).
    fn acquire(&mut self) -> bool;
    fn release(&mut self);
}

/// Holds the assertion while the toggle is on and at least one session is running.
pub struct KeepAwake<B: PowerBackend> {
    backend: B,
    enabled: bool,
    running: HashSet<SessionId>,
    held: bool,
    warned: bool,
}

impl<B: PowerBackend> KeepAwake<B> {
    pub fn new(backend: B, enabled: bool) -> Self {
        KeepAwake {
            backend,
            enabled,
            running: HashSet::new(),
            held: false,
            warned: false,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.sync();
    }

    /// Record whether `session` is currently RUN. Call with false when it closes.
    pub fn set_running(&mut self, session: SessionId, running: bool) {
        if running {
            self.running.insert(session);
        } else {
            self.running.remove(&session);
        }
        self.sync();
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    fn sync(&mut self) {
        let want = self.enabled && !self.running.is_empty();
        if want && !self.held {
            self.held = self.backend.acquire();
            // Acquire failures are logged once (no secrets involved); the next state change
            // retries because `held` stays false while `want` is true.
            if !self.held && !self.warned {
                self.warned = true;
                eprintln!("22nd: keep-awake: could not take power assertion; will retry");
            }
        } else if !want && self.held {
            self.backend.release();
            self.held = false;
        }
    }
}

impl<B: PowerBackend> Drop for KeepAwake<B> {
    fn drop(&mut self) {
        if self.held {
            self.backend.release();
        }
    }
}

/// Holds nothing. The Windows stand-in until `SetThreadExecutionState` (W4).
pub struct NullPower;

impl PowerBackend for NullPower {
    fn acquire(&mut self) -> bool {
        true
    }
    fn release(&mut self) {}
}

/// The platform's power assertion: IOKit on macOS, [`NullPower`] elsewhere.
pub fn default_power() -> Box<dyn PowerBackend + Send> {
    #[cfg(target_os = "macos")]
    return Box::new(IoKitBackend::default());
    #[cfg(not(target_os = "macos"))]
    return Box::new(NullPower);
}

#[cfg(target_os = "macos")]
pub use iokit::IoKitBackend;

#[cfg(target_os = "macos")]
mod iokit {
    use super::PowerBackend;
    use std::ffi::{c_char, c_void, CString};

    type CFStringRef = *const c_void;

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOPMAssertionCreateWithName(
            assertion_type: CFStringRef,
            level: u32,
            name: CFStringRef,
            id: *mut u32,
        ) -> i32;
        fn IOPMAssertionRelease(id: u32) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            c: *const c_char,
            encoding: u32,
        ) -> CFStringRef;
        fn CFRelease(cf: *const c_void);
    }

    const UTF8: u32 = 0x0800_0100;
    const LEVEL_ON: u32 = 255;
    const IO_RETURN_SUCCESS: i32 = 0;

    /// `kIOPMAssertionTypePreventUserIdleSystemSleep`.
    #[derive(Default)]
    pub struct IoKitBackend {
        id: Option<u32>,
    }

    fn cfstr(s: &str) -> CFStringRef {
        let c = CString::new(s).expect("no NUL in constant");
        // SAFETY: valid NUL-terminated string; result is released by the caller.
        unsafe { CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), UTF8) }
    }

    impl PowerBackend for IoKitBackend {
        fn acquire(&mut self) -> bool {
            if self.id.is_some() {
                return true;
            }
            let ty = cfstr("PreventUserIdleSystemSleep");
            let name = cfstr("22nd: agent running");
            if ty.is_null() || name.is_null() {
                // SAFETY: only non-null refs are released.
                unsafe {
                    if !ty.is_null() {
                        CFRelease(ty);
                    }
                    if !name.is_null() {
                        CFRelease(name);
                    }
                }
                return false;
            }
            let mut id = 0u32;
            // SAFETY: valid CFStrings and out pointer; strings released right after (IOKit copies).
            let rc = unsafe {
                let rc = IOPMAssertionCreateWithName(ty, LEVEL_ON, name, &mut id);
                CFRelease(ty);
                CFRelease(name);
                rc
            };
            if rc == IO_RETURN_SUCCESS {
                self.id = Some(id);
                true
            } else {
                false
            }
        }

        fn release(&mut self) {
            if let Some(id) = self.id.take() {
                // SAFETY: id came from a successful create.
                unsafe { IOPMAssertionRelease(id) };
            }
        }
    }

    impl Drop for IoKitBackend {
        fn drop(&mut self) {
            self.release();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct Log {
        acquires: u32,
        releases: u32,
        fail: bool,
    }
    struct Fake(Rc<RefCell<Log>>);
    impl PowerBackend for Fake {
        fn acquire(&mut self) -> bool {
            let mut l = self.0.borrow_mut();
            l.acquires += 1;
            !l.fail
        }
        fn release(&mut self) {
            self.0.borrow_mut().releases += 1;
        }
    }
    fn mk(enabled: bool) -> (KeepAwake<Fake>, Rc<RefCell<Log>>) {
        let l = Rc::new(RefCell::new(Log::default()));
        (KeepAwake::new(Fake(l.clone()), enabled), l)
    }

    #[test]
    fn holds_while_any_running() {
        let (mut k, l) = mk(true);
        assert!(!k.is_held());
        k.set_running(1, true);
        k.set_running(2, true);
        assert!(k.is_held());
        assert_eq!(l.borrow().acquires, 1);
        k.set_running(1, false);
        assert!(k.is_held());
        k.set_running(2, false);
        assert!(!k.is_held());
        assert_eq!(l.borrow().releases, 1);
    }

    #[test]
    fn toggle_off_releases_and_on_reacquires() {
        let (mut k, l) = mk(true);
        k.set_running(1, true);
        k.set_enabled(false);
        assert!(!k.is_held());
        k.set_enabled(true);
        assert!(k.is_held());
        assert_eq!((l.borrow().acquires, l.borrow().releases), (2, 1));
    }

    #[test]
    fn disabled_never_holds() {
        let (mut k, l) = mk(false);
        k.set_running(1, true);
        assert_eq!(l.borrow().acquires, 0);
    }

    #[test]
    fn drop_releases_and_failure_not_held() {
        let (mut k, l) = mk(true);
        k.set_running(1, true);
        drop(k);
        assert_eq!(l.borrow().releases, 1);
        let (mut k, l) = mk(true);
        l.borrow_mut().fail = true;
        k.set_running(1, true);
        assert!(!k.is_held());
        drop(k);
        assert_eq!(l.borrow().releases, 0);
    }

    #[test]
    fn failed_acquire_retried_on_next_change() {
        let (mut k, l) = mk(true);
        l.borrow_mut().fail = true;
        k.set_running(1, true);
        assert!(!k.is_held());
        l.borrow_mut().fail = false;
        k.set_running(2, true);
        assert!(k.is_held());
    }

    #[test]
    fn null_backends_do_nothing() {
        let mut p = NullPower;
        assert!(p.acquire());
        p.release();
        let mut k = KeepAwake::new(NullPower, true);
        k.set_running(1, true);
        assert!(k.is_held());
        k.set_running(1, false);
        assert!(!k.is_held());
        let mut d = default_power();
        assert!(d.acquire());
        d.release();
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "takes a real power assertion; run with --ignored"]
    fn real_assertion_smoke() {
        let mut k = KeepAwake::new(IoKitBackend::default(), true);
        k.set_running(1, true);
        assert!(k.is_held());
        k.set_running(1, false);
        assert!(!k.is_held());
    }
}

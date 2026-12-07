//! What gpui's API does not offer for the Quick Terminal (F5), on macOS:
//!
//! - **A global hotkey.** The pinned gpui (rev ce8287d) has none, so this is Carbon's
//!   `RegisterEventHotKey` with one handler on the application event target for
//!   `kEventClassKeyboard` / `kEventHotKeyPressed`. The declarations are written here from
//!   `HIToolbox/CarbonEvents.h` (LP64: `ItemCount` is `unsigned long`, `OptionBits` and
//!   `OSType` are `UInt32`). A press runs [`on_hotkey`] on the main thread, inside AppKit's
//!   event dispatch; it only sends on a channel, and the shell's task does the rest. A
//!   registered hotkey takes the key system-wide, so it never reaches a PTY. Registration needs
//!   no Accessibility permission.
//! - **Showing and hiding a window**, and **placing it** on the screen under the mouse:
//!   `orderOut:`, `setFrame:display:` and `makeKeyAndOrderFront:` on the gpui window's
//!   `NSWindow` (an `NSPanel` for `WindowKind::PopUp`, which gpui makes non-activating, at the
//!   pop-up level, on every Space). gpui has no hide for one window, nor a way to move one.
//!
//! Every call runs on the main thread (gpui's foreground).

use std::cell::{Cell, RefCell};
use std::ffi::c_void;

use futures::channel::mpsc::UnboundedSender;
use gpui::Window;
use objc2::msg_send;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::MainThreadMarker;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use twenty2nd_core::quick_terminal::frame_on;

type OsStatus = i32;
type EventHandlerProc = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> OsStatus;

/// `EventTypeSpec`.
#[repr(C)]
#[derive(Clone, Copy)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

/// `EventHotKeyID`.
#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

/// `kEventClassKeyboard` ('keyb').
const EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
/// `kEventHotKeyPressed`.
const EVENT_HOT_KEY_PRESSED: u32 = 5;
/// Our hotkey's signature ('22qt').
const SIGNATURE: u32 = u32::from_be_bytes(*b"22qt");
const NO_ERR: OsStatus = 0;

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: EventHandlerProc,
        num_types: usize,
        list: *const EventTypeSpec,
        user_data: *mut c_void,
        out_ref: *mut *mut c_void,
    ) -> OsStatus;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: *mut c_void,
        options: u32,
        out_ref: *mut *mut c_void,
    ) -> OsStatus;
    fn UnregisterEventHotKey(hot_key: *mut c_void) -> OsStatus;
}

thread_local! {
    /// Where presses go (the shell's task).
    static PRESSES: RefCell<Option<UnboundedSender<()>>> = const { RefCell::new(None) };
    /// The handler is installed once per run.
    static HANDLER: Cell<bool> = const { Cell::new(false) };
}

/// AppKit and Carbon are for the main thread only: false (and a debug failure) anywhere else.
fn on_main() -> bool {
    let on_main = MainThreadMarker::new().is_some();
    debug_assert!(on_main, "AppKit and Carbon calls run on the main thread");
    on_main
}

/// Carbon's callback: one press of our hotkey (the only one this app registers).
extern "C" fn on_hotkey(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> OsStatus {
    // Never unwind into Carbon: a busy slot just drops the press.
    PRESSES.with(|p| {
        if let Ok(p) = p.try_borrow() {
            if let Some(tx) = p.as_ref() {
                let _ = tx.unbounded_send(());
            }
        }
    });
    NO_ERR
}

/// Route hotkey presses to `tx` (the latest caller's), installing the handler on first use.
pub fn listen(tx: UnboundedSender<()>) -> Result<(), String> {
    if !on_main() {
        return Err("not on the main thread".to_owned());
    }
    PRESSES.with(|p| *p.borrow_mut() = Some(tx));
    if HANDLER.with(Cell::get) {
        return Ok(());
    }
    let spec = EventTypeSpec {
        event_class: EVENT_CLASS_KEYBOARD,
        event_kind: EVENT_HOT_KEY_PRESSED,
    };
    let mut handler_ref: *mut c_void = std::ptr::null_mut();
    // SAFETY: main thread; `spec` outlives the call (Carbon copies the list); the handler is
    // a plain `extern "C"` fn that lives for the program.
    let status = unsafe {
        InstallEventHandler(
            GetApplicationEventTarget(),
            on_hotkey,
            1,
            &spec,
            std::ptr::null_mut(),
            &mut handler_ref,
        )
    };
    if status != NO_ERR {
        return Err(format!("InstallEventHandler failed ({status})"));
    }
    HANDLER.with(|h| h.set(true));
    Ok(())
}

/// A registered hotkey; dropping it unregisters it.
pub struct HotKey(*mut c_void);

impl Drop for HotKey {
    fn drop(&mut self) {
        if on_main() && !self.0.is_null() {
            // SAFETY: our live registration, on the main thread.
            unsafe {
                UnregisterEventHotKey(self.0);
            }
        }
    }
}

/// Register `key_code` with `modifiers` (Carbon's values: `quick_terminal::carbon_hotkey`).
/// `eventHotKeyExistsErr` (-9878) means this combination is taken.
pub fn register(key_code: u32, modifiers: u32) -> Result<HotKey, String> {
    if !on_main() {
        return Err("not on the main thread".to_owned());
    }
    let mut out: *mut c_void = std::ptr::null_mut();
    let id = EventHotKeyId {
        signature: SIGNATURE,
        id: 1,
    };
    // SAFETY: main thread; `out` receives the registration (kept in `HotKey`).
    let status = unsafe {
        RegisterEventHotKey(
            key_code,
            modifiers,
            id,
            GetApplicationEventTarget(),
            0,
            &mut out,
        )
    };
    match status {
        NO_ERR => Ok(HotKey(out)),
        -9878 => Err("another app already uses this hotkey".to_owned()),
        other => Err(format!("macOS refused it ({other})")),
    }
}

/// The window's `NSWindow`, when it has an AppKit view (not on the test platform).
fn ns_window(window: &Window) -> Option<*mut AnyObject> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(h) = handle.as_raw() else {
        return None;
    };
    let view = h.ns_view.as_ptr().cast::<AnyObject>();
    // SAFETY: `view` is gpui's live NSView for this window, on the main thread.
    let ns_window: *mut AnyObject = unsafe { msg_send![view, window] };
    (!ns_window.is_null()).then_some(ns_window)
}

fn contains(r: NSRect, p: NSPoint) -> bool {
    p.x >= r.origin.x
        && p.x < r.origin.x + r.size.width
        && p.y >= r.origin.y
        && p.y < r.origin.y + r.size.height
}

/// Pin `window` to the top of the screen under the mouse (its usable area: below the menu
/// bar, beside the Dock; `quick_terminal::frame_on`), hide its title bar buttons, and make it
/// key and front. False when there is no AppKit window (the test platform).
pub fn present(window: &Window) -> bool {
    if !on_main() {
        return false;
    }
    let Some(ns_window) = ns_window(window) else {
        return false;
    };
    let (Some(screen_class), Some(event_class)) =
        (AnyClass::get(c"NSScreen"), AnyClass::get(c"NSEvent"))
    else {
        return false;
    };
    // SAFETY: AppKit on the main thread with live objects; `screens` is an autoreleased
    // NSArray of NSScreen; every returned pointer is checked for nil before use.
    unsafe {
        let mouse: NSPoint = msg_send![event_class, mouseLocation];
        let screens: *mut AnyObject = msg_send![screen_class, screens];
        let mut target: *mut AnyObject = std::ptr::null_mut();
        if !screens.is_null() {
            let count: usize = msg_send![screens, count];
            for i in 0..count {
                let screen: *mut AnyObject = msg_send![screens, objectAtIndex: i];
                let frame: NSRect = msg_send![screen, frame];
                if contains(frame, mouse) {
                    target = screen;
                    break;
                }
            }
        }
        if target.is_null() {
            target = msg_send![screen_class, mainScreen];
        }
        if target.is_null() {
            return false;
        }
        let usable: NSRect = msg_send![target, visibleFrame];
        let (x, y, w, h) = frame_on((
            usable.origin.x,
            usable.origin.y,
            usable.size.width,
            usable.size.height,
        ));
        let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
        let () = msg_send![ns_window, setFrame: frame, display: Bool::YES];
        // NSWindowCloseButton, NSWindowMiniaturizeButton, NSWindowZoomButton: a titled
        // window keeps them (greyed) even without the matching style bits.
        for button in 0usize..3 {
            let b: *mut AnyObject = msg_send![ns_window, standardWindowButton: button];
            if !b.is_null() {
                let () = msg_send![b, setHidden: Bool::YES];
            }
        }
        let () = msg_send![ns_window, makeKeyAndOrderFront: std::ptr::null_mut::<AnyObject>()];
    }
    true
}

/// Take `window` off screen (it lives on). False when there is no AppKit window.
pub fn hide(window: &Window) -> bool {
    if !on_main() {
        return false;
    }
    let Some(ns_window) = ns_window(window) else {
        return false;
    };
    // SAFETY: the live NSWindow, on the main thread.
    unsafe {
        let () = msg_send![ns_window, orderOut: std::ptr::null_mut::<AnyObject>()];
    }
    true
}

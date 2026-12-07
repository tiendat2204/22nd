//! What gpui's API does not offer for Glass (spike 3, `spikes/gpui-glass`, its `mac` module):
//! an `NSVisualEffectView` with the Sidebar material under gpui's own view, in the app's
//! appearance. gpui's `WindowBackgroundAppearance::Blurred` is fixed to an untinted
//! UnderWindowBackground material, which would need a tint alpha of about 222 for text to
//! read; the Sidebar material keeps 22nd's `glass_alpha` (168 Dark / 140 Light).
//!
//! - `NSVisualEffectView` alloc / `initWithFrame:` (the content view's bounds), material 7
//!   (Sidebar), blending 0 (BehindWindow), state 0 (follows the window's active state),
//!   autoresizing 18 (width and height sizable);
//! - placed below gpui's view (`addSubview:positioned:NSWindowBelow relativeTo:nil`), the slot
//!   gpui uses for its own blurred view;
//! - `NSAppearance appearanceNamed: DarkAqua | Aqua` on every scheme change.
//!
//! Our views are kept per window (NSView's `tag` is read-only), keyed by gpui's window id.
//! Every call runs on the main thread (gpui's foreground).

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::Window;
use objc2::msg_send;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::MainThreadMarker;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

thread_local! {
    /// Each window's effect view (retained: our +1 from alloc / init), by gpui window id.
    static EFFECTS: RefCell<HashMap<u64, usize>> = RefCell::new(HashMap::new());
}

/// AppKit is for the main thread only: false (and a debug failure) anywhere else.
fn on_main() -> bool {
    let on_main = MainThreadMarker::new().is_some();
    debug_assert!(on_main, "AppKit calls run on the main thread");
    on_main
}

fn key(window: &Window) -> u64 {
    window.window_handle().window_id().as_u64()
}

fn effect_view(window: &Window) -> *mut AnyObject {
    EFFECTS.with(|e| e.borrow().get(&key(window)).copied().unwrap_or(0)) as *mut AnyObject
}

/// The window's content view (gpui's view's superview).
fn content_view(window: &Window) -> Option<*mut AnyObject> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(h) = handle.as_raw() else {
        return None;
    };
    let view = h.ns_view.as_ptr().cast::<AnyObject>();
    // SAFETY: `view` is gpui's live NSView for this window, on the main thread.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        if ns_window.is_null() {
            return None;
        }
        let content: *mut AnyObject = msg_send![ns_window, contentView];
        (!content.is_null()).then_some(content)
    }
}

/// Put the effect under `window`'s content in the `dark` or light look, or update the look
/// when it is already there. False when the window has no AppKit view to put it under.
pub fn add_effect_view(window: &Window, dark: bool) -> bool {
    if !on_main() {
        return false;
    }
    let existing = effect_view(window);
    if !existing.is_null() {
        // SAFETY: our retained view, on the main thread.
        unsafe { set_appearance(existing, dark) };
        return true;
    }
    let Some(content) = content_view(window) else {
        return false;
    };
    let Some(class) = AnyClass::get(c"NSVisualEffectView") else {
        return false;
    };
    // SAFETY: AppKit calls on the main thread with live objects; the view's +1 is kept in
    // `EFFECTS` and released in `remove_effect_view`.
    unsafe {
        let frame: objc2_foundation::NSRect = msg_send![content, bounds];
        let view: *mut AnyObject = msg_send![class, alloc];
        let view: *mut AnyObject = msg_send![view, initWithFrame: frame];
        if view.is_null() {
            return false;
        }
        // NSVisualEffectMaterialSidebar = 7, BlendingModeBehindWindow = 0,
        // StateFollowsWindowActiveState = 0 (what the egui build uses).
        let () = msg_send![view, setMaterial: 7isize];
        let () = msg_send![view, setBlendingMode: 0isize];
        let () = msg_send![view, setState: 0isize];
        // NSViewWidthSizable | NSViewHeightSizable
        let () = msg_send![view, setAutoresizingMask: 2usize | 16usize];
        set_appearance(view, dark);
        // NSWindowBelow = -1, relative to nothing: below gpui's own view.
        let () = msg_send![
            content,
            addSubview: view,
            positioned: -1isize,
            relativeTo: std::ptr::null_mut::<AnyObject>()
        ];
        EFFECTS.with(|e| e.borrow_mut().insert(key(window), view as usize));
    }
    true
}

/// The effect's look follows the app's scheme.
pub fn set_effect_appearance(window: &Window, dark: bool) {
    if !on_main() {
        return;
    }
    let view = effect_view(window);
    if !view.is_null() {
        // SAFETY: our retained view, on the main thread.
        unsafe { set_appearance(view, dark) };
    }
}

/// Take the effect off `window` (nothing when there is none).
pub fn remove_effect_view(window: &Window) {
    release(key(window));
}

/// Take the effect off the window with gpui id `id`, which may already be closed: the entry
/// kept in `EFFECTS` is our +1, and nothing else lets it go once the window is gone.
pub fn release(id: u64) {
    // Nothing kept: nothing to do, and no AppKit (so no main thread needed).
    if EFFECTS.with(|e| !e.borrow().contains_key(&id)) || !on_main() {
        return;
    }
    let Some(view) = EFFECTS.with(|e| e.borrow_mut().remove(&id)) else {
        return;
    };
    let view = view as *mut AnyObject;
    // SAFETY: our retained view, removed from its superview (a no-op when the window's content
    // view is gone), then our +1 released.
    unsafe {
        let () = msg_send![view, removeFromSuperview];
        let () = msg_send![view, release];
    }
}

/// SAFETY: `view` is a live NSView; main thread.
unsafe fn set_appearance(view: *mut AnyObject, dark: bool) {
    let name = objc2_foundation::NSString::from_str(if dark {
        "NSAppearanceNameDarkAqua"
    } else {
        "NSAppearanceNameAqua"
    });
    let Some(class) = AnyClass::get(c"NSAppearance") else {
        return;
    };
    // SAFETY: as the caller promises; `appearanceNamed:` returns an autoreleased object or nil.
    unsafe {
        let appearance: *mut AnyObject = msg_send![class, appearanceNamed: &*name];
        if !appearance.is_null() {
            let () = msg_send![view, setAppearance: appearance];
        }
    }
}

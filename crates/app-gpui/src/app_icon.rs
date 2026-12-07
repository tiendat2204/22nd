//! The app icon: the owner's pick (`settings.app_icon`) resolved against the scheme
//! (`core::prefs::app_icon::effective`, Auto: Night dark, Paper light) and set as the Dock
//! icon once per change. The PNGs are core's (`prefs::app_icon::png`), shared with egui; the
//! bundle's Finder icon stays the default. The Dock badge (Rex adopt, G2) is [`set_badge`], set
//! once per change of [`badge_count`] by the pump ([`sync_badge`]).

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{Image, ImageFormat};
use twenty2nd_core::prefs::app_icon::{png, IconSink, Variant};

/// Set the Dock icon to `v`'s 512 px PNG: `NSImage initWithData:`, then `NSApplication
/// setApplicationIconImage:`, through raw `msg_send!`. Main thread only.
#[cfg(target_os = "macos")]
pub fn set_dock_icon(v: Variant) {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::MainThreadMarker;
    // AppKit only on the main thread (as egui's `PlatformSink`).
    let on_main = MainThreadMarker::new().is_some();
    debug_assert!(on_main, "the Dock icon is set on the main thread");
    if !on_main {
        return;
    }
    let bytes = png(v, 512);
    let (Some(data_class), Some(image_class), Some(app_class)) = (
        AnyClass::get(c"NSData"),
        AnyClass::get(c"NSImage"),
        AnyClass::get(c"NSApplication"),
    ) else {
        return;
    };
    // SAFETY: AppKit on the main thread (gpui's foreground). `dataWithBytes:length:` copies
    // the bytes into an autoreleased NSData; the image's +1 from alloc / init is released once
    // NSApplication has retained it.
    unsafe {
        let data: *mut AnyObject = msg_send![
            data_class,
            dataWithBytes: bytes.as_ptr().cast::<std::ffi::c_void>(),
            length: bytes.len()
        ];
        if data.is_null() {
            return;
        }
        let image: *mut AnyObject = msg_send![image_class, alloc];
        let image: *mut AnyObject = msg_send![image, initWithData: data];
        if image.is_null() {
            return;
        }
        let app: *mut AnyObject = msg_send![app_class, sharedApplication];
        if !app.is_null() {
            let () = msg_send![app, setApplicationIconImage: image];
        }
        let () = msg_send![image, release];
    }
}

/// No Dock elsewhere.
#[cfg(not(target_os = "macos"))]
pub fn set_dock_icon(_v: Variant) {}

/// The platform's icon sink: the Dock.
pub struct DockIcon;

impl IconSink for DockIcon {
    type Ctx = ();
    fn set(&mut self, _: &(), v: Variant) {
        set_dock_icon(v);
    }
}

/// Sets nothing (tests, unless they install their own sink).
pub struct NoIcon;

impl IconSink for NoIcon {
    type Ctx = ();
    fn set(&mut self, _: &(), _: Variant) {}
}

/// The Dock badge's label for `count`: empty (no badge) for 0, else the number.
pub fn badge_label(count: u32) -> String {
    if count == 0 {
        String::new()
    } else {
        count.to_string()
    }
}

/// Set the Dock badge to `count` (`""` for 0): `NSApp.dockTile setBadgeLabel:`, through raw
/// `msg_send!`. Main thread only (as [`set_dock_icon`]).
#[cfg(target_os = "macos")]
pub fn set_badge(count: u32) {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::MainThreadMarker;
    let on_main = MainThreadMarker::new().is_some();
    debug_assert!(on_main, "the Dock badge is set on the main thread");
    if !on_main {
        return;
    }
    let Some(app_class) = AnyClass::get(c"NSApplication") else {
        return;
    };
    let label = objc2_foundation::NSString::from_str(&badge_label(count));
    // SAFETY: AppKit on the main thread (gpui's foreground). `sharedApplication` and
    // `dockTile` return objects we do not own; `setBadgeLabel:` copies the string.
    unsafe {
        let app: *mut AnyObject = msg_send![app_class, sharedApplication];
        if app.is_null() {
            return;
        }
        let tile: *mut AnyObject = msg_send![app, dockTile];
        if !tile.is_null() {
            let () = msg_send![tile, setBadgeLabel: &*label];
        }
    }
}

/// No Dock elsewhere.
#[cfg(not(target_os = "macos"))]
pub fn set_badge(_count: u32) {}

/// Where the Dock badge's count goes: the Dock, or a fake in tests.
pub trait BadgeSink {
    fn set(&mut self, count: u32);
}

/// The platform's badge sink: [`set_badge`].
pub struct DockBadge;

impl BadgeSink for DockBadge {
    fn set(&mut self, count: u32) {
        set_badge(count);
    }
}

/// Sets nothing (tests: no test reaches AppKit).
pub struct NoBadge;

impl BadgeSink for NoBadge {
    fn set(&mut self, _: u32) {}
}

/// Rex adopt (G2): the Dock badge between pump turns: the count shown and where it goes. The
/// sink is told only when the count changes; the Dock starts with no badge (0).
pub struct Badge {
    shown: u32,
    sink: Box<dyn BadgeSink>,
}

impl Default for Badge {
    /// The Dock in the app; nothing under tests and `test-support`.
    fn default() -> Self {
        if cfg!(any(test, feature = "test-support")) {
            Badge::with_sink(Box::new(NoBadge))
        } else {
            Badge::with_sink(Box::new(DockBadge))
        }
    }
}

impl Badge {
    pub fn with_sink(sink: Box<dyn BadgeSink>) -> Badge {
        Badge { shown: 0, sink }
    }

    /// The count the sink was last told (0: no badge).
    pub fn shown(&self) -> u32 {
        self.shown
    }

    /// Show `count`, telling the sink only when it changed.
    pub fn show(&mut self, count: u32) {
        if count != self.shown {
            self.shown = count;
            self.sink.set(count);
        }
    }
}

/// The badge count: the panes per phase (`phase_counts`: blocked, error, done-unseen,
/// working) whose notify-matrix `badge` switch is on.
pub fn badge_count(core: &twenty2nd_core::workspace::WorkspaceCore) -> u32 {
    core.notify.badge(core.phase_counts())
}

/// The pump's hook: read the count out of the core in one step, then show it (the Dock is
/// set only when it changed).
pub fn sync_badge(badge: &mut Badge, core: &crate::shell::SharedCore) {
    let count = core.with(badge_count);
    badge.show(count);
}

thread_local! {
    /// The Settings tiles' 256 px previews, made once (gpui keys its image cache by the bytes'
    /// hash, so one `Image` per variant).
    static TILES: RefCell<Vec<(Variant, Arc<Image>)>> = const { RefCell::new(Vec::new()) };
}

/// `v`'s 256 px PNG as a gpui image (the General page's icon tiles).
pub fn tile_image(v: Variant) -> Arc<Image> {
    TILES.with(|t| {
        let mut t = t.borrow_mut();
        if let Some((_, img)) = t.iter().find(|(x, _)| *x == v) {
            return Arc::clone(img);
        }
        let img = Arc::new(Image::from_bytes(ImageFormat::Png, png(v, 256).to_vec()));
        t.push((v, Arc::clone(&img)));
        img
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_core::prefs::app_icon::{effective, AppIcon, IconSync};

    #[derive(Default)]
    struct Fake(Vec<Variant>);
    impl IconSink for Fake {
        type Ctx = ();
        fn set(&mut self, _: &(), v: Variant) {
            self.0.push(v);
        }
    }

    /// Auto follows the scheme; the Dock is set once per change of the effective variant.
    #[test]
    fn effective_icon_follows_scheme_for_auto() {
        let mut sink = Fake::default();
        let mut sync = IconSync::default();
        for dark in [true, true, false, false, true] {
            sync.sync(&(), effective(AppIcon::Auto, dark), &mut sink);
        }
        assert_eq!(sink.0, [Variant::Night, Variant::Paper, Variant::Night]);
        sync.sync(&(), effective(AppIcon::BlueViolet, false), &mut sink);
        sync.sync(&(), effective(AppIcon::BlueViolet, true), &mut sink);
        assert_eq!(sink.0.last(), Some(&Variant::BlueViolet));
        assert_eq!(sink.0.len(), 4);
    }

    /// The Dock badges a [`Badge`] set, shared with the test.
    #[derive(Clone, Default)]
    struct Badges(std::rc::Rc<RefCell<Vec<u32>>>);
    impl BadgeSink for Badges {
        fn set(&mut self, count: u32) {
            self.0.borrow_mut().push(count);
        }
    }

    fn badge() -> (Badge, Badges) {
        let seen = Badges::default();
        (Badge::with_sink(Box::new(seen.clone())), seen)
    }

    /// The Dock is told only when the count changes (it starts with no badge).
    #[test]
    fn badge_set_only_on_change() {
        let (mut b, seen) = badge();
        for n in [0, 2, 2, 2, 3, 3, 1] {
            b.show(n);
        }
        assert_eq!(*seen.0.borrow(), [2, 3, 1]);
        assert_eq!(b.shown(), 1);
    }

    /// Back to 0 clears the badge: an empty label, not "0".
    #[test]
    fn badge_zero_clears() {
        let (mut b, seen) = badge();
        b.show(4);
        b.show(0);
        b.show(0);
        assert_eq!(*seen.0.borrow(), [4, 0]);
        assert_eq!(badge_label(0), "");
        assert_eq!(badge_label(4), "4");
        assert_eq!(badge_label(120), "120");
    }

    /// The count is the core's panes per phase through the notify matrix's `badge` switches:
    /// with Blocked's off, a blocked pane is not counted; Working is off by default.
    #[test]
    fn badge_follows_matrix() {
        use twenty2nd_core::features::Features;
        use twenty2nd_core::workspace::pane_status::PaneStatus;
        use twenty2nd_core::workspace::WorkspaceCore;
        twenty2nd_core::test_env::isolate_git();
        let dir = twenty2nd_core::test_env::tempdir();
        let backend: Arc<dyn twenty2nd_client::Backend> =
            Arc::new(twenty2nd_core::fake_backend::FakeBackend::default());
        let ws: Arc<dyn twenty2nd_client::Workspace> =
            Arc::new(twenty2nd_client::MemoryWorkspace::new(Vec::new()));
        let mut core = WorkspaceCore::new(
            backend,
            ws,
            dir.path().join("layout.json"),
            false,
            twenty2nd_core::waker::Waker::noop(),
        );
        core.set_features(Features::GPUI);
        for (id, s) in [
            (1, PaneStatus::Waiting),
            (2, PaneStatus::Waiting),
            (3, PaneStatus::Done),
            (4, PaneStatus::Running),
            (5, PaneStatus::Idle),
        ] {
            core.pane_statuses.insert(id, s);
        }
        let core = crate::shell::SharedCore::new(core);
        let (mut b, seen) = badge();
        sync_badge(&mut b, &core);
        assert_eq!(b.shown(), 3, "2 blocked + 1 done; working off");
        core.with_mut(|c| c.notify.update_config(|m| m.matrix.blocked.badge = false));
        sync_badge(&mut b, &core);
        assert_eq!(b.shown(), 1, "blocked switched off");
        core.with_mut(|c| c.notify.update_config(|m| m.matrix.working.badge = true));
        sync_badge(&mut b, &core);
        sync_badge(&mut b, &core);
        assert_eq!(*seen.0.borrow(), [3, 1, 2]);
    }

    #[test]
    fn tile_images_are_the_256_pngs_made_once() {
        for v in Variant::ALL {
            let a = tile_image(v);
            assert_eq!(a.bytes(), png(v, 256));
            assert_eq!(a.format(), ImageFormat::Png);
            assert!(Arc::ptr_eq(&a, &tile_image(v)));
        }
    }
}

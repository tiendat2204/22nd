//! The app icon: the owner's pick (`settings.app_icon`) resolved against the scheme
//! (`core::prefs::app_icon::effective`, Auto: Night dark, Paper light) and set as the Dock
//! icon once per change. The PNGs are core's (`prefs::app_icon::png`), shared with egui; the
//! bundle's Finder icon stays the default. The Dock badge (Rex adopt, G2) is [`set_badge`].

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

/// Rex adopt (G2): the Dock badge's state between pump turns (G2: the last count set and its
/// `BadgeSink`).
#[derive(Default)]
pub struct Badge {}

/// Set the Dock badge to `count` (`""` for 0). Scaffold (A2): sets nothing until G2.
pub fn set_badge(_count: u32) {}

/// The pump's hook: read the count out of the core, then [`set_badge`] when it changed.
/// Scaffold (A2): does nothing until G2.
pub fn sync_badge(_badge: &mut Badge, _core: &crate::shell::SharedCore) {}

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

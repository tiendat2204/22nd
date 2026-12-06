//! The app icon: the owner's pick (Auto, Night, Paper, Blue-violet, Terminal) applied at run
//! time. The PNG sets come from `scripts/icon/make-icon.sh`; the bundle's Finder / Explorer icon
//! (`22nd.icns`, `22nd.ico`) stays the default. macOS sets the Dock icon through
//! `NSApplication`; Windows sets the window and taskbar icon through a viewport command.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use serde::{Deserialize, Serialize};

/// The choice stored in `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppIcon {
    /// Night on a dark scheme, Paper on a light one.
    #[default]
    Auto,
    Night,
    Paper,
    BlueViolet,
    Terminal,
}

/// A drawn icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Night,
    Paper,
    BlueViolet,
    Terminal,
}

impl Variant {
    pub const ALL: [Variant; 4] = [
        Variant::Night,
        Variant::Paper,
        Variant::BlueViolet,
        Variant::Terminal,
    ];
}

/// The icon to show for `icon` when the resolved theme is dark (`dark`) or light.
/// The icon the window opens with, before the first frame resolves the theme: an explicit
/// Light or Dark scheme decides Auto's variant; Auto (the system's look, unknown yet) assumes
/// dark and the first frame corrects it.
pub fn startup_variant(icon: AppIcon, scheme: twenty2nd_ui::theme::Scheme) -> Variant {
    effective(icon, scheme != twenty2nd_ui::theme::Scheme::Light)
}

pub fn effective(icon: AppIcon, dark: bool) -> Variant {
    match icon {
        AppIcon::Auto if dark => Variant::Night,
        AppIcon::Auto | AppIcon::Paper => Variant::Paper,
        AppIcon::Night => Variant::Night,
        AppIcon::BlueViolet => Variant::BlueViolet,
        AppIcon::Terminal => Variant::Terminal,
    }
}

/// The variant's PNG at 256 or 512 px (anything else is the 256 one).
pub fn png(v: Variant, px: u32) -> &'static [u8] {
    macro_rules! pick {
        ($name:literal) => {
            if px == 512 {
                include_bytes!(concat!("../assets/icon/variants/", $name, "-512.png")).as_slice()
            } else {
                include_bytes!(concat!("../assets/icon/variants/", $name, "-256.png")).as_slice()
            }
        };
    }
    match v {
        Variant::Night => pick!("night"),
        Variant::Paper => pick!("paper"),
        Variant::BlueViolet => pick!("blue-violet"),
        Variant::Terminal => pick!("terminal"),
    }
}

/// The window icon: 512 px on macOS, 256 px on Windows. Decoded on demand, not kept.
pub fn icon_data(v: Variant) -> egui::IconData {
    let px = if cfg!(windows) { 256 } else { 512 };
    eframe::icon_data::from_png_bytes(png(v, px)).unwrap_or_default()
}

/// Where an icon goes.
pub trait IconSink {
    fn set(&mut self, ctx: &egui::Context, v: Variant);
}

/// The running platform's way of changing the icon.
pub struct PlatformSink;

impl IconSink for PlatformSink {
    #[cfg(target_os = "macos")]
    fn set(&mut self, _ctx: &egui::Context, v: Variant) {
        use objc2::{AnyThread, MainThreadMarker};
        use objc2_app_kit::{NSApplication, NSImage};
        use objc2_foundation::NSData;
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let data = NSData::with_bytes(png(v, 512));
        let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
            return;
        };
        // SAFETY: on the main thread (`mtm`), with a valid image.
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
    }

    #[cfg(windows)]
    fn set(&mut self, ctx: &egui::Context, v: Variant) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon_data(v)))));
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    fn set(&mut self, _ctx: &egui::Context, _v: Variant) {}
}

/// Applies the wanted icon once per change, never once per frame. It also lets go of the
/// Settings tile textures once the General page has stopped drawing.
#[derive(Debug, Default)]
pub struct IconSync {
    applied: Option<Variant>,
}

impl IconSync {
    pub fn sync(&mut self, ctx: &egui::Context, want: Variant, sink: &mut dyn IconSink) {
        release_stale(ctx);
        if self.applied != Some(want) {
            self.applied = Some(want);
            sink.set(ctx, want);
        }
    }
}

/// How long the tile textures outlive the last General page frame.
pub const STALE_AFTER: Duration = Duration::from_millis(1500);

/// The 256 px previews the Settings tiles draw.
pub struct Tiles {
    textures: [egui::TextureHandle; 4],
}

impl Tiles {
    pub fn get(&self, v: Variant) -> &egui::TextureHandle {
        &self.textures[Variant::ALL.iter().position(|x| *x == v).unwrap_or(0)]
    }
}

#[derive(Clone)]
struct Cached {
    tiles: Arc<Tiles>,
    used: Instant,
}

fn cache_id() -> egui::Id {
    egui::Id::unique("22nd-app-icon-tiles")
}

/// The preview textures, loaded on the first call and kept while this keeps being called (the
/// General page drawing).
pub fn tiles(ctx: &egui::Context) -> Arc<Tiles> {
    let now = Instant::now();
    if let Some(mut c) = ctx.data_mut(|d| d.get_temp::<Cached>(cache_id())) {
        c.used = now;
        let tiles = Arc::clone(&c.tiles);
        ctx.data_mut(|d| d.insert_temp(cache_id(), c));
        return tiles;
    }
    let load = |v: Variant| {
        let d = eframe::icon_data::from_png_bytes(png(v, 256)).unwrap_or_default();
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [d.width as usize, d.height as usize],
            &d.rgba,
        );
        ctx.load_texture(
            format!("22nd-app-icon-{v:?}"),
            image,
            egui::TextureOptions::LINEAR,
        )
    };
    let tiles = Arc::new(Tiles {
        textures: Variant::ALL.map(load),
    });
    ctx.data_mut(|d| {
        d.insert_temp(
            cache_id(),
            Cached {
                tiles: Arc::clone(&tiles),
                used: now,
            },
        );
    });
    tiles
}

/// Drop the preview textures when nothing has asked for them for `STALE_AFTER`.
pub fn release_stale(ctx: &egui::Context) {
    let stale = ctx
        .data_mut(|d| d.get_temp::<Cached>(cache_id()))
        .is_some_and(|c| c.used.elapsed() > STALE_AFTER);
    if stale {
        ctx.data_mut(|d| d.remove::<Cached>(cache_id()));
    }
}

#[cfg(test)]
fn tiles_loaded(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.get_temp::<Cached>(cache_id())).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake(Vec<Variant>);
    impl IconSink for Fake {
        fn set(&mut self, _ctx: &egui::Context, v: Variant) {
            self.0.push(v);
        }
    }

    #[test]
    fn effective_follows_scheme_for_auto() {
        assert_eq!(effective(AppIcon::Auto, true), Variant::Night);
        assert_eq!(effective(AppIcon::Auto, false), Variant::Paper);
        assert_eq!(effective(AppIcon::Night, false), Variant::Night);
        assert_eq!(effective(AppIcon::Paper, true), Variant::Paper);
        assert_eq!(effective(AppIcon::BlueViolet, true), Variant::BlueViolet);
        assert_eq!(effective(AppIcon::Terminal, false), Variant::Terminal);
    }

    #[test]
    fn every_variant_png_decodes_at_both_sizes() {
        for v in Variant::ALL {
            for px in [256_u32, 512] {
                let d = eframe::icon_data::from_png_bytes(png(v, px)).expect("decodes");
                assert_eq!((d.width, d.height), (px, px), "{v:?} {px}");
            }
        }
        assert_eq!(
            icon_data(Variant::Night).width,
            if cfg!(windows) { 256 } else { 512 }
        );
    }

    #[test]
    fn night_variant_matches_the_bundle_icon() {
        assert_eq!(
            png(Variant::Night, 256),
            include_bytes!("../assets/icon/22nd-256.png")
        );
    }

    #[test]
    fn sync_applies_once_per_change() {
        let ctx = egui::Context::default();
        let mut sink = Fake::default();
        let mut sync = IconSync::default();
        for _ in 0..100 {
            sync.sync(&ctx, effective(AppIcon::Auto, true), &mut sink);
        }
        assert_eq!(sink.0, [Variant::Night]);
        for _ in 0..100 {
            sync.sync(&ctx, effective(AppIcon::Auto, false), &mut sink);
        }
        assert_eq!(sink.0, [Variant::Night, Variant::Paper]);
        // An explicit pick equal to what Auto resolved to changes nothing.
        sync.sync(&ctx, effective(AppIcon::Paper, true), &mut sink);
        assert_eq!(sink.0.len(), 2);
    }

    /// Review C3: the window's first icon follows an explicit scheme; only Auto (the system's
    /// look, unknown before the first frame) assumes dark.
    #[test]
    fn startup_variant_follows_an_explicit_scheme() {
        use twenty2nd_ui::theme::Scheme;
        assert_eq!(
            startup_variant(AppIcon::Auto, Scheme::Light),
            Variant::Paper
        );
        assert_eq!(startup_variant(AppIcon::Auto, Scheme::Dark), Variant::Night);
        assert_eq!(startup_variant(AppIcon::Auto, Scheme::Auto), Variant::Night);
        for scheme in [Scheme::Auto, Scheme::Light, Scheme::Dark] {
            assert_eq!(
                startup_variant(AppIcon::Terminal, scheme),
                Variant::Terminal
            );
        }
    }

    #[test]
    fn app_icon_serde_names_and_unknown_value() {
        for (icon, name) in [
            (AppIcon::Auto, "auto"),
            (AppIcon::Night, "night"),
            (AppIcon::Paper, "paper"),
            (AppIcon::BlueViolet, "blue-violet"),
            (AppIcon::Terminal, "terminal"),
        ] {
            assert_eq!(serde_json::to_string(&icon).unwrap(), format!("\"{name}\""));
            assert_eq!(
                serde_json::from_str::<AppIcon>(&format!("\"{name}\"")).unwrap(),
                icon
            );
        }
        let dir = crate::test_env::tempdir();
        std::fs::write(
            crate::settings::Settings::path(dir.path()),
            r#"{"app_icon":"sparkle","font_size":16}"#,
        )
        .unwrap();
        let s = crate::settings::Settings::load(dir.path());
        assert_eq!(s.app_icon, AppIcon::Auto);
        assert_eq!(s.font_size, 16.0);
        std::fs::write(
            crate::settings::Settings::path(dir.path()),
            r#"{"app_icon":"terminal"}"#,
        )
        .unwrap();
        assert_eq!(
            crate::settings::Settings::load(dir.path()).app_icon,
            AppIcon::Terminal
        );
        assert_eq!(
            crate::settings::Settings::default().prefs(None).app_icon,
            AppIcon::Auto
        );
    }

    #[test]
    fn tile_textures_are_released_after_the_page_stops_drawing() {
        let ctx = egui::Context::default();
        let t = tiles(&ctx);
        assert_eq!(t.get(Variant::Night).resolution(), [256, 256]);
        drop(t);
        release_stale(&ctx);
        assert!(tiles_loaded(&ctx), "just used");
        std::thread::sleep(STALE_AFTER + std::time::Duration::from_millis(50));
        release_stale(&ctx);
        assert!(!tiles_loaded(&ctx));
    }
}

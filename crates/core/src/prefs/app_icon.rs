//! The app icon choice: the owner's pick (Auto, Night, Paper, Blue-violet, Terminal), the
//! variant it resolves to and each variant's PNGs (`assets/icon/variants`, made by
//! `scripts/icon/make-icon.sh`). The platform sinks stay in the frontends.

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

/// The variant's PNG at 256 or 512 px (anything else is the 256 one).
pub fn png(v: Variant, px: u32) -> &'static [u8] {
    macro_rules! pick {
        ($name:literal) => {
            if px == 512 {
                include_bytes!(concat!("../../assets/icon/variants/", $name, "-512.png")).as_slice()
            } else {
                include_bytes!(concat!("../../assets/icon/variants/", $name, "-256.png")).as_slice()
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

/// The icon to show for `icon` when the resolved theme is dark (`dark`) or light.
/// The icon the window opens with, before the first frame resolves the theme: an explicit
/// Light or Dark scheme decides Auto's variant; Auto (the system's look, unknown yet) assumes
/// dark and the first frame corrects it.
pub fn startup_variant(icon: AppIcon, scheme: twenty2nd_design::theme::Scheme) -> Variant {
    effective(icon, scheme != twenty2nd_design::theme::Scheme::Light)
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

/// Where an icon goes.
pub trait IconSink {
    /// The frontend's handle for the platform call (egui: its `Context`).
    type Ctx: ?Sized;
    fn set(&mut self, ctx: &Self::Ctx, v: Variant);
}

/// Applies the wanted icon once per change, never once per frame.
#[derive(Debug, Default)]
pub struct IconSync {
    applied: Option<Variant>,
}

impl IconSync {
    pub fn sync<S: IconSink + ?Sized>(&mut self, ctx: &S::Ctx, want: Variant, sink: &mut S) {
        if self.applied != Some(want) {
            self.applied = Some(want);
            sink.set(ctx, want);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake(Vec<Variant>);
    impl IconSink for Fake {
        type Ctx = ();
        fn set(&mut self, _ctx: &(), v: Variant) {
            self.0.push(v);
        }
    }

    #[test]
    fn sync_applies_once_per_change() {
        let mut sink = Fake::default();
        let mut sync = IconSync::default();
        for _ in 0..100 {
            sync.sync(&(), effective(AppIcon::Auto, true), &mut sink);
        }
        assert_eq!(sink.0, [Variant::Night]);
        for _ in 0..100 {
            sync.sync(&(), effective(AppIcon::Auto, false), &mut sink);
        }
        assert_eq!(sink.0, [Variant::Night, Variant::Paper]);
        // An explicit pick equal to what Auto resolved to changes nothing.
        sync.sync(&(), effective(AppIcon::Paper, true), &mut sink);
        assert_eq!(sink.0.len(), 2);
    }

    /// A PNG's (width, height) from its IHDR chunk.
    fn png_size(b: &[u8]) -> (u32, u32) {
        assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n", "a PNG");
        assert_eq!(&b[12..16], b"IHDR");
        let be = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        (be(16), be(20))
    }

    #[test]
    fn every_variant_png_is_its_size() {
        for v in Variant::ALL {
            for px in [256_u32, 512] {
                assert_eq!(png_size(png(v, px)), (px, px), "{v:?} {px}");
            }
            assert_eq!(png(v, 100), png(v, 256), "other sizes get the 256 one");
        }
        assert_ne!(png(Variant::Night, 512), png(Variant::Paper, 512));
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

    /// Review C3: the window's first icon follows an explicit scheme; only Auto (the system's
    /// look, unknown before the first frame) assumes dark.
    #[test]
    fn startup_variant_follows_an_explicit_scheme() {
        use twenty2nd_design::theme::Scheme;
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
            crate::prefs::settings::Settings::path(dir.path()),
            r#"{"app_icon":"sparkle","font_size":16}"#,
        )
        .unwrap();
        let s = crate::prefs::settings::Settings::load(dir.path());
        assert_eq!(s.app_icon, AppIcon::Auto);
        assert_eq!(s.font_size, 16.0);
        std::fs::write(
            crate::prefs::settings::Settings::path(dir.path()),
            r#"{"app_icon":"terminal"}"#,
        )
        .unwrap();
        assert_eq!(
            crate::prefs::settings::Settings::load(dir.path()).app_icon,
            AppIcon::Terminal
        );
        assert_eq!(
            crate::prefs::settings::Settings::default()
                .prefs(None)
                .app_icon,
            AppIcon::Auto
        );
    }
}

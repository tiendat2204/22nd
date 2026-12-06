//! The app icon choice: the owner's pick (Auto, Night, Paper, Blue-violet, Terminal) and the
//! variant it resolves to. The PNG sets and the platform sinks stay in the app.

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

#[cfg(test)]
mod tests {
    use super::*;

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

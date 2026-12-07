//! Settings as launcher actions (P1 rows, P2 wiring): "Toggle …" and "<setting>: <value>"
//! rows in the full palette, applied through the core like the Settings window. Off
//! (`Features::full_palette`): the launcher lists no settings.
//!
//! Every boolean and every choice setting has rows; the ones left out are listed in the
//! `settings_fields_are_covered` test (versions, theme ids, the last update check, unknown
//! keys, and the sliders: font size, inactive dimming, quota warning level).

use twenty2nd_design::icons::Icon;

use crate::launcher::{Entry, Target};
use crate::prefs::app_icon::AppIcon;
use crate::prefs::settings::{
    CursorStyle, InterfaceStyle, Outline, PaneStyle, Scheme, Settings, TabBarPosition, TabIcons,
    UiTextSize, Visibility,
};
use crate::prefs::update_check::UpdateChannel;
use crate::workspace::commands::Effects;
use crate::workspace::core::WorkspaceCore;

/// A boolean setting the palette can flip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoolKey {
    StatusOnTabs,
    ReopenOnLaunch,
    ImproveContrast,
    CursorBlink,
    ShowQuotaInStatusBar,
    TintWithTheme,
    AutoUpdateCheck,
}

impl BoolKey {
    pub const ALL: [BoolKey; 7] = [
        BoolKey::StatusOnTabs,
        BoolKey::ReopenOnLaunch,
        BoolKey::ImproveContrast,
        BoolKey::CursorBlink,
        BoolKey::ShowQuotaInStatusBar,
        BoolKey::TintWithTheme,
        BoolKey::AutoUpdateCheck,
    ];

    /// The row's label: "Toggle " and the setting, as the Settings window names it.
    pub fn label(self) -> &'static str {
        match self {
            BoolKey::StatusOnTabs => "Toggle status on tabs",
            BoolKey::ReopenOnLaunch => "Toggle reopen tabs and panes on launch",
            BoolKey::ImproveContrast => "Toggle improve text contrast",
            BoolKey::CursorBlink => "Toggle cursor blink",
            BoolKey::ShowQuotaInStatusBar => "Toggle quota in status bar",
            BoolKey::TintWithTheme => "Toggle tint with theme",
            BoolKey::AutoUpdateCheck => "Toggle automatic update checks",
        }
    }

    fn slot(self, s: &mut Settings) -> &mut bool {
        match self {
            BoolKey::StatusOnTabs => &mut s.status_on_tabs,
            BoolKey::ReopenOnLaunch => &mut s.reopen_on_launch,
            BoolKey::ImproveContrast => &mut s.improve_contrast,
            BoolKey::CursorBlink => &mut s.cursor_blink,
            BoolKey::ShowQuotaInStatusBar => &mut s.show_quota_in_status_bar,
            BoolKey::TintWithTheme => &mut s.tint_with_theme,
            BoolKey::AutoUpdateCheck => &mut s.auto_update_check,
        }
    }

    pub fn get(self, s: &Settings) -> bool {
        match self {
            BoolKey::StatusOnTabs => s.status_on_tabs,
            BoolKey::ReopenOnLaunch => s.reopen_on_launch,
            BoolKey::ImproveContrast => s.improve_contrast,
            BoolKey::CursorBlink => s.cursor_blink,
            BoolKey::ShowQuotaInStatusBar => s.show_quota_in_status_bar,
            BoolKey::TintWithTheme => s.tint_with_theme,
            BoolKey::AutoUpdateCheck => s.auto_update_check,
        }
    }
}

/// The values Undo Close offers, in seconds (0 is off).
pub const UNDO_CLOSE_CHOICES: [u32; 5] = [0, 10, 30, 60, 300];

/// One value of a choice setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnumValue {
    Scheme(Scheme),
    UiTextSize(UiTextSize),
    TabBarPosition(TabBarPosition),
    TabBarBehaviour(Visibility),
    ColouredTabIcons(TabIcons),
    PaneStyle(PaneStyle),
    PaneHeader(Visibility),
    ActiveOutline(Outline),
    CursorStyle(CursorStyle),
    InterfaceStyle(InterfaceStyle),
    AppIcon(AppIcon),
    UpdateChannel(UpdateChannel),
    /// One of [`UNDO_CLOSE_CHOICES`].
    UndoCloseSecs(u32),
}

const VISIBILITY: [Visibility; 3] = [Visibility::Always, Visibility::OnHover, Visibility::Hidden];

fn visibility_name(v: Visibility) -> &'static str {
    match v {
        Visibility::Always => "Always",
        Visibility::OnHover => "On hover",
        Visibility::Hidden => "Hidden",
    }
}

impl EnumValue {
    /// Every value of every choice setting, grouped by setting in the Settings window's order.
    pub fn all() -> Vec<EnumValue> {
        use EnumValue as E;
        let mut out = Vec::new();
        out.extend([InterfaceStyle::Classic, InterfaceStyle::Glass].map(E::InterfaceStyle));
        out.extend([Scheme::Auto, Scheme::Light, Scheme::Dark].map(E::Scheme));
        out.extend([UiTextSize::Small, UiTextSize::Medium, UiTextSize::Large].map(E::UiTextSize));
        out.extend(
            [
                TabBarPosition::Above,
                TabBarPosition::Left,
                TabBarPosition::Right,
                TabBarPosition::Below,
            ]
            .map(E::TabBarPosition),
        );
        out.extend(VISIBILITY.map(E::TabBarBehaviour));
        out.extend(
            [TabIcons::Always, TabIcons::ActiveOnly, TabIcons::Never].map(E::ColouredTabIcons),
        );
        out.extend([PaneStyle::Comfortable, PaneStyle::Compact].map(E::PaneStyle));
        out.extend(VISIBILITY.map(E::PaneHeader));
        out.extend([Outline::Accent, Outline::White, Outline::Off].map(E::ActiveOutline));
        out.extend(
            [CursorStyle::Block, CursorStyle::Bar, CursorStyle::Underline].map(E::CursorStyle),
        );
        out.extend(
            [
                AppIcon::Auto,
                AppIcon::Night,
                AppIcon::Paper,
                AppIcon::BlueViolet,
                AppIcon::Terminal,
            ]
            .map(E::AppIcon),
        );
        out.extend([UpdateChannel::Stable, UpdateChannel::Preview].map(E::UpdateChannel));
        out.extend(UNDO_CLOSE_CHOICES.map(E::UndoCloseSecs));
        out
    }

    /// The setting's name, as the Settings window shows it.
    pub fn setting(self) -> &'static str {
        match self {
            EnumValue::Scheme(_) => "Colour scheme",
            EnumValue::UiTextSize(_) => "UI text size",
            EnumValue::TabBarPosition(_) => "Tab bar position",
            EnumValue::TabBarBehaviour(_) => "Tab bar behaviour",
            EnumValue::ColouredTabIcons(_) => "Coloured tab icons",
            EnumValue::PaneStyle(_) => "Pane style",
            EnumValue::PaneHeader(_) => "Pane header",
            EnumValue::ActiveOutline(_) => "Active pane outline",
            EnumValue::CursorStyle(_) => "Cursor style",
            EnumValue::InterfaceStyle(_) => "Interface style",
            EnumValue::AppIcon(_) => "App icon",
            EnumValue::UpdateChannel(_) => "Update channel",
            EnumValue::UndoCloseSecs(_) => "Undo close",
        }
    }

    /// The value's name.
    pub fn value(self) -> String {
        let s = match self {
            EnumValue::Scheme(v) => match v {
                Scheme::Auto => "Auto",
                Scheme::Light => "Light",
                Scheme::Dark => "Dark",
            },
            EnumValue::UiTextSize(v) => match v {
                UiTextSize::Small => "Small",
                UiTextSize::Medium => "Medium",
                UiTextSize::Large => "Large",
            },
            EnumValue::TabBarPosition(v) => match v {
                TabBarPosition::Above => "Above",
                TabBarPosition::Left => "Left",
                TabBarPosition::Right => "Right",
                TabBarPosition::Below => "Below",
            },
            EnumValue::TabBarBehaviour(v) | EnumValue::PaneHeader(v) => visibility_name(v),
            EnumValue::ColouredTabIcons(v) => match v {
                TabIcons::Always => "Always",
                TabIcons::ActiveOnly => "Active tab only",
                TabIcons::Never => "Never",
            },
            EnumValue::PaneStyle(v) => match v {
                PaneStyle::Comfortable => "Comfortable",
                PaneStyle::Compact => "Compact",
            },
            EnumValue::ActiveOutline(v) => match v {
                Outline::Accent => "Accent",
                Outline::White => "Text colour",
                Outline::Off => "Off",
            },
            EnumValue::CursorStyle(v) => match v {
                CursorStyle::Block => "Block",
                CursorStyle::Bar => "Bar",
                CursorStyle::Underline => "Underline",
            },
            EnumValue::InterfaceStyle(v) => match v {
                InterfaceStyle::Classic => "Classic",
                InterfaceStyle::Glass => "Glass",
            },
            EnumValue::AppIcon(v) => match v {
                AppIcon::Auto => "Auto",
                AppIcon::Night => "Night",
                AppIcon::Paper => "Paper",
                AppIcon::BlueViolet => "Blue-violet",
                AppIcon::Terminal => "Terminal",
            },
            EnumValue::UpdateChannel(v) => match v {
                UpdateChannel::Stable => "Stable",
                UpdateChannel::Preview => "Preview",
            },
            EnumValue::UndoCloseSecs(0) => "Off",
            EnumValue::UndoCloseSecs(n) if n % 60 == 0 => return format!("{} min", n / 60),
            EnumValue::UndoCloseSecs(n) => return format!("{n} s"),
        };
        s.to_owned()
    }

    /// Whether `s` holds this value now.
    pub fn is_current(self, s: &Settings) -> bool {
        match self {
            EnumValue::Scheme(v) => s.scheme == v,
            EnumValue::UiTextSize(v) => s.ui_text_size == v,
            EnumValue::TabBarPosition(v) => s.tab_bar_position == v,
            EnumValue::TabBarBehaviour(v) => s.tab_bar_behaviour == v,
            EnumValue::ColouredTabIcons(v) => s.coloured_tab_icons == v,
            EnumValue::PaneStyle(v) => s.pane_style == v,
            EnumValue::PaneHeader(v) => s.pane_header == v,
            EnumValue::ActiveOutline(v) => s.active_outline == v,
            EnumValue::CursorStyle(v) => s.cursor_style == v,
            EnumValue::InterfaceStyle(v) => s.interface_style == v,
            EnumValue::AppIcon(v) => s.app_icon == v,
            EnumValue::UpdateChannel(v) => s.update_channel == v,
            EnumValue::UndoCloseSecs(v) => s.undo_close_secs == v,
        }
    }
}

/// One setting change the palette offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingAction {
    /// Flip a boolean setting.
    Toggle(BoolKey),
    /// Choose one value of a choice setting.
    Set(EnumValue),
}

/// Every setting action as a launcher entry: the toggles ("Toggle status on tabs", detail
/// "currently on"), then each choice's values ("Pane header: On hover", detail "current" on
/// the value `s` holds, else empty).
pub fn setting_entries(s: &Settings) -> Vec<Entry> {
    let entry = |action, label: String, detail: &str| Entry {
        target: Target::Setting(action),
        icon: Icon::Settings,
        label,
        detail: detail.to_owned(),
        hint: String::new(),
        state: None,
    };
    let toggles = BoolKey::ALL.into_iter().map(|k| {
        let detail = if k.get(s) {
            "currently on"
        } else {
            "currently off"
        };
        entry(SettingAction::Toggle(k), k.label().to_owned(), detail)
    });
    let values = EnumValue::all().into_iter().map(|v| {
        let detail = if v.is_current(s) { "current" } else { "" };
        entry(
            SettingAction::Set(v),
            format!("{}: {}", v.setting(), v.value()),
            detail,
        )
    });
    toggles.chain(values).collect()
}

/// Apply `a` to `s` (the caller saves and tells the views, as for the Settings window).
pub fn apply(s: &mut Settings, a: SettingAction) {
    match a {
        SettingAction::Toggle(k) => {
            let slot = k.slot(s);
            *slot = !*slot;
        }
        SettingAction::Set(v) => match v {
            EnumValue::Scheme(v) => s.scheme = v,
            EnumValue::UiTextSize(v) => s.ui_text_size = v,
            EnumValue::TabBarPosition(v) => s.tab_bar_position = v,
            EnumValue::TabBarBehaviour(v) => s.tab_bar_behaviour = v,
            EnumValue::ColouredTabIcons(v) => s.coloured_tab_icons = v,
            EnumValue::PaneStyle(v) => s.pane_style = v,
            EnumValue::PaneHeader(v) => s.pane_header = v,
            EnumValue::ActiveOutline(v) => s.active_outline = v,
            EnumValue::CursorStyle(v) => s.cursor_style = v,
            EnumValue::InterfaceStyle(v) => s.interface_style = v,
            EnumValue::AppIcon(v) => s.app_icon = v,
            EnumValue::UpdateChannel(v) => s.update_channel = v,
            EnumValue::UndoCloseSecs(v) => {
                s.undo_close_secs = v.min(crate::prefs::settings::UNDO_CLOSE_MAX);
            }
        },
    }
}

impl WorkspaceCore {
    /// Apply a picked setting action (P2 fills it: [`apply`], then save and tell the views).
    pub fn apply_setting(&mut self, a: SettingAction) -> Effects {
        let _ = a;
        Effects::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `settings.json` key each action changes.
    fn key_of(a: SettingAction) -> &'static str {
        match a {
            SettingAction::Toggle(k) => match k {
                BoolKey::StatusOnTabs => "status_on_tabs",
                BoolKey::ReopenOnLaunch => "reopen_on_launch",
                BoolKey::ImproveContrast => "improve_contrast",
                BoolKey::CursorBlink => "cursor_blink",
                BoolKey::ShowQuotaInStatusBar => "show_quota_in_status_bar",
                BoolKey::TintWithTheme => "tint_with_theme",
                BoolKey::AutoUpdateCheck => "auto_update_check",
            },
            SettingAction::Set(v) => match v {
                EnumValue::Scheme(_) => "scheme",
                EnumValue::UiTextSize(_) => "ui_text_size",
                EnumValue::TabBarPosition(_) => "tab_bar_position",
                EnumValue::TabBarBehaviour(_) => "tab_bar_behaviour",
                EnumValue::ColouredTabIcons(_) => "coloured_tab_icons",
                EnumValue::PaneStyle(_) => "pane_style",
                EnumValue::PaneHeader(_) => "pane_header",
                EnumValue::ActiveOutline(_) => "active_outline",
                EnumValue::CursorStyle(_) => "cursor_style",
                EnumValue::InterfaceStyle(_) => "interface_style",
                EnumValue::AppIcon(_) => "app_icon",
                EnumValue::UpdateChannel(_) => "update_channel",
                EnumValue::UndoCloseSecs(_) => "undo_close_secs",
            },
        }
    }

    fn action(e: &Entry) -> SettingAction {
        match e.target {
            Target::Setting(a) => a,
            ref other => panic!("{other:?}"),
        }
    }

    #[test]
    fn every_bool_and_enum_setting_has_entries() {
        // settings.json key → how many rows it has.
        let table: &[(&str, usize)] = &[
            ("status_on_tabs", 1),
            ("reopen_on_launch", 1),
            ("improve_contrast", 1),
            ("cursor_blink", 1),
            ("show_quota_in_status_bar", 1),
            ("tint_with_theme", 1),
            ("auto_update_check", 1),
            ("scheme", 3),
            ("ui_text_size", 3),
            ("tab_bar_position", 4),
            ("tab_bar_behaviour", 3),
            ("coloured_tab_icons", 3),
            ("pane_style", 2),
            ("pane_header", 3),
            ("active_outline", 3),
            ("cursor_style", 3),
            ("interface_style", 2),
            ("app_icon", 5),
            ("update_channel", 2),
            ("undo_close_secs", 5),
        ];
        let entries = setting_entries(&Settings::default());
        assert_eq!(
            entries.len(),
            table.iter().map(|(_, n)| n).sum::<usize>(),
            "rows in all"
        );
        for &(key, n) in table {
            let got = entries.iter().filter(|e| key_of(action(e)) == key).count();
            assert_eq!(got, n, "{key}");
        }
        // Labels are unique, so a query never shows two identical rows.
        let mut labels: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), entries.len());
        // The brief's examples.
        let find = |label: &str| entries.iter().find(|e| e.label == label).cloned();
        let toggle = find("Toggle status on tabs").expect("toggle row");
        assert_eq!(
            action(&toggle),
            SettingAction::Toggle(BoolKey::StatusOnTabs)
        );
        assert_eq!(toggle.detail, "currently on");
        let hover = find("Pane header: On hover").expect("value row");
        assert_eq!(
            action(&hover),
            SettingAction::Set(EnumValue::PaneHeader(Visibility::OnHover))
        );
        assert_eq!(hover.detail, "");
        assert_eq!(find("Pane header: Always").unwrap().detail, "current");
        assert_eq!(find("Undo close: 30 s").unwrap().detail, "current");
        assert!(find("Undo close: Off").is_some());
        assert!(find("Undo close: 5 min").is_some());
        // Exactly one current value per choice setting.
        for &(key, _) in table.iter().skip(7) {
            let current = entries
                .iter()
                .filter(|e| key_of(action(e)) == key && e.detail == "current")
                .count();
            assert_eq!(current, 1, "{key}");
        }
    }

    #[test]
    fn settings_fields_are_covered() {
        // Deliberately not in the palette: versions, theme ids (the Themes page), the last
        // update check, unknown keys (`extra`, flattened, so never a key of its own), and the
        // sliders.
        const LEFT_OUT: &[&str] = &[
            "version",
            "dark_theme",
            "light_theme",
            "last_update_check",
            "font_size",
            "inactive_dimming",
            "quota_warning_level",
        ];
        // A non-default Undo Close so its (skipped-when-default) key is written.
        let s = Settings {
            undo_close_secs: 10,
            inactive_dimming: Some(50),
            ..Settings::default()
        };
        let json = serde_json::to_value(&s).unwrap();
        let fields: Vec<&String> = json.as_object().unwrap().keys().collect();
        let covered: Vec<&str> = setting_entries(&s)
            .iter()
            .map(|e| key_of(action(e)))
            .collect();
        for f in &fields {
            assert!(
                covered.contains(&f.as_str()) || LEFT_OUT.contains(&f.as_str()),
                "Settings::{f} has no palette entry: add one or list it in LEFT_OUT"
            );
        }
        for key in covered.iter().chain(LEFT_OUT) {
            assert!(fields.iter().any(|f| f == key), "{key} is not a field");
        }
    }

    #[test]
    fn apply_toggles_and_sets() {
        let mut s = Settings::default();
        for k in BoolKey::ALL {
            let before = k.get(&s);
            apply(&mut s, SettingAction::Toggle(k));
            assert_eq!(k.get(&s), !before, "{k:?}");
            apply(&mut s, SettingAction::Toggle(k));
            assert_eq!(k.get(&s), before, "{k:?}");
        }
        for v in EnumValue::all() {
            let mut s = Settings::default();
            apply(&mut s, SettingAction::Set(v));
            assert!(v.is_current(&s), "{v:?}");
            // Only its own field changed.
            let mut back = Settings::default();
            for w in EnumValue::all() {
                if w.setting() != v.setting() && w.is_current(&back) {
                    assert!(w.is_current(&s), "{v:?} changed {w:?}");
                }
            }
            apply(&mut back, SettingAction::Set(v));
            assert_eq!(back, s);
        }
        apply(
            &mut s,
            SettingAction::Set(EnumValue::PaneHeader(Visibility::OnHover)),
        );
        assert_eq!(s.pane_header, Visibility::OnHover);
        apply(&mut s, SettingAction::Set(EnumValue::UndoCloseSecs(0)));
        assert_eq!(s.undo_close_secs, 0);
        // The entries follow the new values.
        let e = setting_entries(&s);
        let detail = |label: &str| e.iter().find(|x| x.label == label).unwrap().detail.clone();
        assert_eq!(detail("Pane header: On hover"), "current");
        assert_eq!(detail("Pane header: Always"), "");
        assert_eq!(detail("Undo close: Off"), "current");
    }
}

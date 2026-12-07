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
use crate::settings_nav as nav;
use crate::workspace::commands::{lock_settings, Effects};
use crate::workspace::core::WorkspaceCore;

/// The Accounts page's quota toggle (`accounts::screen::LABELS`; a test keeps them equal).
const SHOW_QUOTA_IN_STATUS_BAR: &str = "Show quota in status bar";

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
    CopyOnSelect,
    ResumeAgents,
}

impl BoolKey {
    pub const ALL: [BoolKey; 9] = [
        BoolKey::StatusOnTabs,
        BoolKey::ReopenOnLaunch,
        BoolKey::ImproveContrast,
        BoolKey::CursorBlink,
        BoolKey::ShowQuotaInStatusBar,
        BoolKey::TintWithTheme,
        BoolKey::AutoUpdateCheck,
        BoolKey::CopyOnSelect,
        BoolKey::ResumeAgents,
    ];

    /// The setting's row label in the Settings window.
    pub fn setting(self) -> &'static str {
        match self {
            BoolKey::StatusOnTabs => nav::STATUS_ON_TABS,
            BoolKey::ReopenOnLaunch => nav::REOPEN_ON_LAUNCH,
            BoolKey::ImproveContrast => nav::IMPROVE_TEXT_CONTRAST,
            BoolKey::CursorBlink => nav::CURSOR_BLINK,
            BoolKey::ShowQuotaInStatusBar => SHOW_QUOTA_IN_STATUS_BAR,
            BoolKey::TintWithTheme => nav::TINT_WITH_THEME,
            BoolKey::AutoUpdateCheck => nav::CHECK_FOR_UPDATES,
            BoolKey::CopyOnSelect => nav::COPY_ON_SELECTION,
            BoolKey::ResumeAgents => nav::RESUME_AGENTS,
        }
    }

    /// The palette row's label: "Toggle " and the Settings label, lowercased ("Toggle status on
    /// tabs"). The Terminal page's "Blink" sits under its Cursor heading, so it reads "Toggle
    /// cursor blink" here.
    pub fn label(self) -> String {
        let context = match self {
            BoolKey::CursorBlink => "cursor ",
            _ => "",
        };
        format!("Toggle {context}{}", self.setting().to_lowercase())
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
            BoolKey::CopyOnSelect => &mut s.copy_on_select,
            BoolKey::ResumeAgents => &mut s.resume_agents,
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
            BoolKey::CopyOnSelect => s.copy_on_select,
            BoolKey::ResumeAgents => s.resume_agents,
        }
    }
}

/// Undo Close's setting name. Its Settings row is G4's (`settings_nav::extra_labels`), so
/// this is not yet in a page's labels.
const UNDO_CLOSE: &str = "Undo close";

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
            EnumValue::Scheme(_) => nav::COLOUR_SCHEME,
            EnumValue::UiTextSize(_) => nav::UI_TEXT_SIZE,
            EnumValue::TabBarPosition(_) => nav::TAB_BAR_POSITION,
            EnumValue::TabBarBehaviour(_) => nav::TAB_BAR_BEHAVIOUR,
            EnumValue::ColouredTabIcons(_) => nav::COLOURED_TAB_ICONS,
            EnumValue::PaneStyle(_) => nav::PANE_STYLE,
            EnumValue::PaneHeader(_) => nav::PANE_HEADER,
            EnumValue::ActiveOutline(_) => nav::ACTIVE_PANE_OUTLINE,
            EnumValue::CursorStyle(_) => nav::CURSOR_STYLE,
            EnumValue::InterfaceStyle(_) => nav::INTERFACE_STYLE,
            EnumValue::AppIcon(_) => nav::APP_ICON,
            EnumValue::UpdateChannel(_) => nav::UPDATE_CHANNEL,
            EnumValue::UndoCloseSecs(_) => UNDO_CLOSE,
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

/// Every setting action as a launcher entry: the toggles ("Toggle status on tabs", empty
/// detail: the view may show the state as an unsearched hint), then each choice's values
/// ("Pane header: On hover", detail "current" on the value `s` holds, else empty). The
/// Interface style values are listed only where Glass is supported, as in the Settings window.
pub fn setting_entries(s: &Settings) -> Vec<Entry> {
    setting_entries_for(s, crate::glass::supported())
}

/// [`setting_entries`] with Glass support given (`glass`: list the Interface style values).
pub fn setting_entries_for(s: &Settings, glass: bool) -> Vec<Entry> {
    let entry = |action, label: String, detail: &str| Entry {
        target: Target::Setting(action),
        icon: Icon::Settings,
        label,
        detail: detail.to_owned(),
        hint: String::new(),
        state: None,
    };
    let toggles = BoolKey::ALL
        .into_iter()
        .map(|k| entry(SettingAction::Toggle(k), k.label(), ""));
    let values = EnumValue::all()
        .into_iter()
        .filter(|v| glass || !matches!(v, EnumValue::InterfaceStyle(_)))
        .map(|v| {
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
    /// Apply a picked setting action with the side effects the Settings window has: the value
    /// changes, a save is scheduled, the frontend hears of it (`Effects::settings_touched`), and
    /// the update channel checks for updates at once. The
    /// Dock icon and Glass follow the refreshed prefs on the next frame, as they do for Settings.
    pub fn apply_setting(&mut self, a: SettingAction) -> Effects {
        let channel = match a {
            SettingAction::Set(EnumValue::UpdateChannel(c)) => Some(c),
            _ => None,
        };
        apply(&mut lock_settings(&self.settings), a);
        self.refresh_prefs();
        self.settings_changed();
        if let Some(channel) = channel {
            let waker = self.waker.clone();
            self.updates
                .check(channel, crate::models::clock::now_unix(), move || {
                    waker.wake()
                });
        }
        self.waker.wake();
        Effects {
            repaint: true,
            settings_touched: true,
            ..Effects::default()
        }
    }

    /// Show or hide the selected worktree's tabs in the sidebar (F2, palette only): flips
    /// `Settings::sidebar_tabs` with the Settings window's side effects (a save is scheduled,
    /// the frontend hears of it).
    pub fn toggle_sidebar_tabs(&mut self) -> Effects {
        {
            let mut s = lock_settings(&self.settings);
            s.sidebar_tabs = !s.sidebar_tabs;
        }
        self.refresh_prefs();
        self.settings_changed();
        self.waker.wake();
        Effects {
            repaint: true,
            settings_touched: true,
            ..Effects::default()
        }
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
                BoolKey::CopyOnSelect => "copy_on_select",
                BoolKey::ResumeAgents => "resume_agents",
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
            ("copy_on_select", 1),
            ("resume_agents", 1),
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
        let entries = setting_entries_for(&Settings::default(), true);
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
        // Toggles carry no searched detail, so "on" does not match every toggle.
        assert!(entries
            .iter()
            .filter(|e| matches!(action(e), SettingAction::Toggle(_)))
            .all(|e| e.detail.is_empty()));
        assert_eq!(toggle.detail, "");
        assert!(find("Toggle show quota in status bar").is_some());
        assert!(find("Toggle check for updates automatically").is_some());
        assert!(find("Toggle cursor blink").is_some());
        assert!(find("Toggle copy on selection").is_some());
        assert!(find("Toggle resume agents").is_some());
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
        for &(key, _) in table.iter().skip(BoolKey::ALL.len()) {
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
        // update check, unknown keys (`extra`, flattened into the top level), and the sliders.
        const LEFT_OUT: &[&str] = &[
            "version",
            "dark_theme",
            "light_theme",
            "last_update_check",
            "font_size",
            "inactive_dimming",
            "quota_warning_level",
            // Codex hooks need a confirmation in Settings → Accounts (G9), not a palette toggle.
            "codex_hook",
            // Tabs in the sidebar: the palette's "Show or hide tabs in sidebar" command (F2).
            "sidebar_tabs",
            // A chord, not a choice: `settings.json` only (F5).
            "quick_terminal_hotkey",
        ];
        // Every field named and off its default (a new field fails to compile here), so a
        // `skip_serializing_if` default cannot hide a key.
        let d = Settings::default();
        let s = Settings {
            version: d.version + 1,
            scheme: Scheme::Dark,
            ui_text_size: UiTextSize::Large,
            tab_bar_position: TabBarPosition::Left,
            tab_bar_behaviour: Visibility::Hidden,
            status_on_tabs: !d.status_on_tabs,
            coloured_tab_icons: TabIcons::Never,
            pane_style: PaneStyle::Compact,
            pane_header: Visibility::OnHover,
            active_outline: Outline::Off,
            inactive_dimming: Some(50),
            reopen_on_launch: !d.reopen_on_launch,
            font_size: d.font_size + 2.0,
            improve_contrast: !d.improve_contrast,
            cursor_style: CursorStyle::Bar,
            cursor_blink: !d.cursor_blink,
            show_quota_in_status_bar: !d.show_quota_in_status_bar,
            quota_warning_level: 60,
            dark_theme: "other-dark".to_owned(),
            light_theme: "other-light".to_owned(),
            tint_with_theme: !d.tint_with_theme,
            update_channel: UpdateChannel::Preview,
            auto_update_check: !d.auto_update_check,
            last_update_check: Some(crate::prefs::update_check::LastCheck {
                at_unix: 1,
                channel: UpdateChannel::Preview,
                latest_tag: "v0".to_owned(),
            }),
            app_icon: AppIcon::Paper,
            interface_style: InterfaceStyle::Glass,
            undo_close_secs: 10,
            codex_hook: !d.codex_hook,
            copy_on_select: !d.copy_on_select,
            sidebar_tabs: !d.sidebar_tabs,
            resume_agents: !d.resume_agents,
            quick_terminal_hotkey: "ctrl-`".to_owned(),
            unreadable: true,
            extra: serde_json::Map::new(),
        };
        let json = serde_json::to_value(&s).unwrap();
        let fields: Vec<&String> = json.as_object().unwrap().keys().collect();
        let covered: Vec<&str> = setting_entries_for(&s, true)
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
    fn interface_style_needs_glass() {
        let s = Settings::default();
        let style =
            |e: &Entry| matches!(action(e), SettingAction::Set(EnumValue::InterfaceStyle(_)));
        assert_eq!(
            setting_entries_for(&s, true)
                .iter()
                .filter(|e| style(e))
                .count(),
            2
        );
        assert!(!setting_entries_for(&s, false).iter().any(style));
        assert_eq!(
            setting_entries_for(&s, false).len() + 2,
            setting_entries_for(&s, true).len()
        );
        assert_eq!(
            setting_entries(&s),
            setting_entries_for(&s, crate::glass::supported())
        );
    }

    #[test]
    fn setting_names_are_the_settings_windows() {
        use crate::settings_nav::{extra_labels, Page};
        let drawn = |name: &str| {
            Page::ALL
                .iter()
                .any(|&p| p.labels().contains(&name) || extra_labels(p).contains(&name))
        };
        for k in BoolKey::ALL {
            assert!(drawn(k.setting()), "{k:?}: {}", k.setting());
            assert!(k.label().ends_with(&k.setting().to_lowercase()), "{k:?}");
        }
        for v in EnumValue::all() {
            // Undo Close's row arrives with G4 (`extra_labels`).
            if matches!(v, EnumValue::UndoCloseSecs(_)) && !drawn(v.setting()) {
                continue;
            }
            assert!(drawn(v.setting()), "{v:?}: {}", v.setting());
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

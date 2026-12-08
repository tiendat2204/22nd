//! Settings as launcher actions (P1 rows, P2 wiring): "Toggle …" and "<setting>: <value>"
//! rows in the full palette, applied through the core like the Settings window. Off
//! (`Features::full_palette`): the launcher lists no settings.
//!
//! Every boolean and every choice setting has rows; the ones left out are listed in the
//! `settings_fields_are_covered` test (versions, theme ids, the last update check, unknown
//! keys, and the sliders: font size, inactive dimming, quota warning level).
//!
//! G7 (Rex's "Change Theme…"): after them, "Theme: <name> (dark)" or "Theme: <name> (light)"
//! for every theme in the registry (built-in and imported), as the Themes page lists them.

use twenty2nd_design::icons::Icon;
use twenty2nd_design::themes::{builtins, find, imported, ThemeDef};

use crate::launcher::{Entry, Target};
use crate::prefs::app_icon::AppIcon;
use crate::prefs::settings::{
    CursorStyle, InterfaceStyle, LinksOpenApps, Outline, PaneStyle, Scheme, Settings,
    TabBarPosition, TabIcons, UiTextSize, Visibility,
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
    AutobalanceSplits,
}

impl BoolKey {
    pub const ALL: [BoolKey; 10] = [
        BoolKey::StatusOnTabs,
        BoolKey::ReopenOnLaunch,
        BoolKey::ImproveContrast,
        BoolKey::CursorBlink,
        BoolKey::ShowQuotaInStatusBar,
        BoolKey::TintWithTheme,
        BoolKey::AutoUpdateCheck,
        BoolKey::CopyOnSelect,
        BoolKey::ResumeAgents,
        BoolKey::AutobalanceSplits,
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
            BoolKey::AutobalanceSplits => nav::AUTOBALANCE_SPLITS,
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
            BoolKey::AutobalanceSplits => &mut s.autobalance_splits,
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
            BoolKey::AutobalanceSplits => s.autobalance_splits,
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
    /// G3: Rex's "Links that open apps" (Terminal page).
    LinksOpenApps(LinksOpenApps),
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
                LinksOpenApps::Ask,
                LinksOpenApps::Always,
                LinksOpenApps::Never,
            ]
            .map(E::LinksOpenApps),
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
            EnumValue::LinksOpenApps(_) => nav::LINKS_OPEN_APPS,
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
            EnumValue::LinksOpenApps(v) => match v {
                LinksOpenApps::Ask => "Ask",
                LinksOpenApps::Always => "Always",
                LinksOpenApps::Never => "Never",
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
            EnumValue::LinksOpenApps(v) => s.links_open_apps == v,
        }
    }
}

/// One setting change the palette offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingAction {
    /// Flip a boolean setting.
    Toggle(BoolKey),
    /// Choose one value of a choice setting.
    Set(EnumValue),
    /// G7: choose the theme `id` for the Dark (`dark`) or the Light list, as a card on the
    /// Themes page does (`theme_store::choose`).
    Theme { dark: bool, id: String },
}

/// A theme row's label: "Theme: Moss (dark)", "Theme: Paper (light)". It does not start with
/// the list, so a one-word `dark` / `light` still picks "Colour scheme: …" (review I1).
fn theme_label(dark: bool, name: &str) -> String {
    let list = if dark { "dark" } else { "light" };
    format!("Theme: {name} ({list})")
}

/// Every setting action as a launcher entry: the toggles ("Toggle status on tabs", empty
/// detail: the view may show the state as an unsearched hint), then each choice's values
/// ("Pane header: On hover", detail "current" on the value `s` holds, else empty), then the
/// theme rows of every registered theme ([`theme_entries`]). The Interface style values are
/// listed only where Glass is supported, as in the Settings window.
pub fn setting_entries(s: &Settings) -> Vec<Entry> {
    let mut out = setting_entries_for(s, crate::glass::supported());
    let themes: Vec<ThemeDef> = builtins().iter().copied().chain(imported()).collect();
    out.extend(theme_entries(s, &themes));
    out
}

/// G7: one row per theme of `themes` (the registry: built-ins, then imported themes by name),
/// the Dark list's first: "Theme: <name> (dark)" or "Theme: <name> (light)", by the theme's own
/// list. Detail "current" on the theme each list uses: the stored id when `themes` holds it in
/// that list, else the list's default (22nd Dark, 22nd Light), as the theme pair falls back.
pub fn theme_entries(s: &Settings, themes: &[ThemeDef]) -> Vec<Entry> {
    let mut out = Vec::new();
    for dark in [true, false] {
        let list: Vec<&ThemeDef> = themes.iter().filter(|d| d.theme.dark == dark).collect();
        let stored = if dark { &s.dark_theme } else { &s.light_theme };
        let default = if dark { "22nd-dark" } else { "22nd-light" };
        let on = if list.iter().any(|d| d.id == stored.as_str()) {
            stored.as_str()
        } else {
            default
        };
        out.extend(list.into_iter().map(|d| Entry {
            target: Target::Setting(SettingAction::Theme {
                dark,
                id: d.id.to_owned(),
            }),
            icon: Icon::Settings,
            label: theme_label(dark, d.theme.name),
            detail: if d.id == on { "current" } else { "" }.to_owned(),
            hint: String::new(),
            state: None,
            alias: String::new(),
        }));
    }
    out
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
        alias: String::new(),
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

/// Apply `a` to `s` (the caller saves and tells the views, as for the Settings window). A
/// theme that is not registered, or is in the other list, changes nothing.
pub fn apply(s: &mut Settings, a: SettingAction) {
    match a {
        SettingAction::Theme { dark, id } => {
            if find(&id).is_some_and(|t| t.dark == dark) {
                if dark {
                    s.dark_theme = id;
                } else {
                    s.light_theme = id;
                }
            }
        }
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
            EnumValue::LinksOpenApps(v) => s.links_open_apps = v,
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
        {
            let mut s = lock_settings(&self.settings);
            // A theme pick that changes nothing (the theme in use, or one refused) is neither
            // saved nor redrawn (review M3).
            let themes = |s: &Settings| (s.dark_theme.clone(), s.light_theme.clone());
            let before = matches!(a, SettingAction::Theme { .. }).then(|| themes(&s));
            apply(&mut s, a);
            if before.is_some_and(|b| b == themes(&s)) {
                return Effects::default();
            }
        }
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
                BoolKey::AutobalanceSplits => "autobalance_splits",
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
                EnumValue::LinksOpenApps(_) => "links_open_apps",
            },
            SettingAction::Theme { dark: true, .. } => "dark_theme",
            SettingAction::Theme { dark: false, .. } => "light_theme",
        }
    }

    fn action(e: &Entry) -> SettingAction {
        match &e.target {
            Target::Setting(a) => a.clone(),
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
            ("autobalance_splits", 1),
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
            ("links_open_apps", 3),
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
        assert!(find("Toggle autobalance splits").is_some());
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
        // G3: Rex's "Links that open apps", Ask by default.
        assert_eq!(find("Links that open apps: Ask").unwrap().detail, "current");
        assert_eq!(
            action(&find("Links that open apps: Never").expect("value row")),
            SettingAction::Set(EnumValue::LinksOpenApps(LinksOpenApps::Never))
        );
        assert!(find("Links that open apps: Always").is_some());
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
        // Deliberately not in the palette: versions, theme ids (the Themes page; G7's theme
        // rows list the registry, not `setting_entries_for`), the last update check, unknown
        // keys (`extra`, flattened into the top level), and the sliders.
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
            // A one-time migration marker (Rex UI G1), not a choice.
            "rex_layout",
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
            links_open_apps: LinksOpenApps::Never,
            autobalance_splits: !d.autobalance_splits,
            rex_layout: !d.rex_layout,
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
        // `setting_entries` is these, then the theme rows (G7).
        let fixed = setting_entries_for(&s, crate::glass::supported());
        assert_eq!(setting_entries(&s)[..fixed.len()], fixed[..]);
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

    /// A theme not in the registry, standing for an imported one.
    fn fake_imported(id: &'static str, name: &'static str, dark: bool) -> ThemeDef {
        let mut theme = if dark {
            twenty2nd_design::theme::dark().clone()
        } else {
            twenty2nd_design::theme::light().clone()
        };
        theme.name = name;
        ThemeDef {
            id,
            theme: Box::leak(Box::new(theme)),
        }
    }

    /// G7: "Theme: <name> (dark)" for each dark theme and "Theme: <name> (light)" for each light
    /// one, built-ins then imported; "current" on the one each list uses.
    #[test]
    fn theme_rows_list_every_theme_and_mark_current() {
        let mut themes: Vec<ThemeDef> = twenty2nd_design::themes::builtins().to_vec();
        themes.push(fake_imported("imported-g7-night", "G7 Night", true));
        themes.push(fake_imported("imported-g7-day", "G7 Day", false));
        let s = Settings {
            dark_theme: "moss".to_owned(),
            ..Settings::default()
        };
        let rows = theme_entries(&s, &themes);
        assert_eq!(rows.len(), themes.len(), "one row per theme");
        for d in &themes {
            let list = if d.theme.dark { "dark" } else { "light" };
            let label = format!("Theme: {} ({list})", d.theme.name);
            let row = rows
                .iter()
                .find(|e| e.label == label)
                .unwrap_or_else(|| panic!("{label}"));
            assert_eq!(
                action(row),
                SettingAction::Theme {
                    dark: d.theme.dark,
                    id: d.id.to_owned()
                }
            );
            assert_eq!(row.icon, Icon::Settings);
        }
        let current: Vec<&str> = rows
            .iter()
            .filter(|e| e.detail == "current")
            .map(|e| e.label.as_str())
            .collect();
        assert_eq!(current, ["Theme: Moss (dark)", "Theme: 22nd Light (light)"]);
        // Dark rows first, in the Themes page's order.
        let first_light = rows
            .iter()
            .position(|e| e.label.ends_with("(light)"))
            .unwrap();
        assert!(rows[..first_light]
            .iter()
            .all(|e| e.label.ends_with("(dark)")));
        assert!(rows[first_light..]
            .iter()
            .all(|e| e.label.ends_with("(light)")));
        assert_eq!(rows[0].label, "Theme: 22nd Dark (dark)");
        // An imported theme in use is marked; a stored id from the other list, or one no
        // longer there, marks the list's default (as the theme pair reads it).
        let s = Settings {
            dark_theme: "paper".to_owned(),
            light_theme: "imported-g7-day".to_owned(),
            ..Settings::default()
        };
        let current: Vec<String> = theme_entries(&s, &themes)
            .into_iter()
            .filter(|e| e.detail == "current")
            .map(|e| e.label)
            .collect();
        assert_eq!(
            current,
            ["Theme: 22nd Dark (dark)", "Theme: G7 Day (light)"]
        );
        let s = Settings {
            light_theme: "imported-gone".to_owned(),
            ..Settings::default()
        };
        assert_eq!(
            theme_entries(&s, &themes)
                .iter()
                .find(|e| e.detail == "current" && e.label.ends_with("(light)"))
                .unwrap()
                .label,
            "Theme: 22nd Light (light)"
        );
    }

    /// The palette's settings rows end with the theme rows of every registered theme.
    #[test]
    fn setting_entries_end_with_the_registry_themes() {
        let s = Settings::default();
        let all = setting_entries(&s);
        let fixed = setting_entries_for(&s, crate::glass::supported());
        assert_eq!(all[..fixed.len()], fixed[..]);
        let themes: Vec<&Entry> = all[fixed.len()..].iter().collect();
        assert!(themes
            .iter()
            .all(|e| matches!(action(e), SettingAction::Theme { .. })));
        for d in twenty2nd_design::themes::builtins() {
            assert!(
                themes.iter().any(|e| action(e)
                    == SettingAction::Theme {
                        dark: d.theme.dark,
                        id: d.id.to_owned()
                    }),
                "{}",
                d.id
            );
        }
    }

    #[test]
    fn apply_theme_sets_its_list_only() {
        let mut s = Settings::default();
        apply(
            &mut s,
            SettingAction::Theme {
                dark: true,
                id: "moss".to_owned(),
            },
        );
        assert_eq!(
            (s.dark_theme.as_str(), s.light_theme.as_str()),
            ("moss", "22nd-light")
        );
        apply(
            &mut s,
            SettingAction::Theme {
                dark: false,
                id: "paper".to_owned(),
            },
        );
        assert_eq!(
            (s.dark_theme.as_str(), s.light_theme.as_str()),
            ("moss", "paper")
        );
        // Only the theme fields changed.
        assert_eq!(
            Settings {
                dark_theme: "22nd-dark".to_owned(),
                light_theme: "22nd-light".to_owned(),
                ..s.clone()
            },
            Settings::default()
        );
        // A theme of the other list, or one not registered, changes nothing (as the Themes
        // page's `choose`).
        let before = s.clone();
        for (dark, id) in [(true, "paper"), (false, "moss"), (true, "no-such-theme")] {
            apply(
                &mut s,
                SettingAction::Theme {
                    dark,
                    id: id.to_owned(),
                },
            );
            assert_eq!(s, before, "{id}");
        }
        // The rows follow.
        let rows = theme_entries(&s, twenty2nd_design::themes::builtins());
        let detail = |label: &str| {
            rows.iter()
                .find(|e| e.label == label)
                .unwrap()
                .detail
                .clone()
        };
        assert_eq!(detail("Theme: Moss (dark)"), "current");
        assert_eq!(detail("Theme: Paper (light)"), "current");
        assert_eq!(detail("Theme: 22nd Dark (dark)"), "");
    }

    /// An imported theme (registered by the theme store) is listed and can be chosen.
    #[test]
    fn imported_theme_has_rows_and_applies() {
        use crate::prefs::theme_store::ThemeStore;
        use crate::test_env::tempdir;
        let (root, src) = (tempdir(), tempdir());
        let path = src.path().join("Actions G7 Imported");
        std::fs::write(&path, "background = #101418\n").unwrap();
        let got = ThemeStore::new(root.path()).import(&path).unwrap();
        assert_eq!(got.id, "imported-actions-g7-imported");
        let rows = setting_entries(&Settings::default());
        let row = rows
            .iter()
            .find(|e| e.label == "Theme: Actions G7 Imported (dark)")
            .expect("the imported theme's row");
        assert_eq!(row.detail, "");
        let mut s = Settings::default();
        apply(&mut s, action(row));
        assert_eq!(s.dark_theme, got.id);
        let rows = setting_entries(&s);
        assert_eq!(
            rows.iter()
                .find(|e| e.label == "Theme: Actions G7 Imported (dark)")
                .unwrap()
                .detail,
            "current"
        );
        // Imports register process-wide: don't leave this one behind for other tests.
        twenty2nd_design::themes::unregister_imported(&got.id);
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

//! `settings.json`: the owner's UI preferences (spec call 4), loaded once, shared with the
//! view and saved with a debounce. Holds no account data. `notify.json` and `layout.json`
//! keep their own jobs.
//!
//! Loading is per key: a wrong-typed or out-of-range value costs only that field (it falls
//! back to its default or clamps), unknown keys are kept in `extra` and written back, and a
//! file that is not a JSON object (or not UTF-8) is moved aside to `settings.json.bad`. A file
//! that exists but cannot be read (permissions, a Windows sharing lock) gives the defaults
//! with `unreadable` set, and the view then never saves over it this run.
//!
//! Adding a field: the struct, `Default`, one line in `Settings::from_map`, and `Prefs` plus
//! `Settings::prefs` when the view reads it per frame.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::prefs::app_icon::AppIcon;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use twenty2nd_design::theme::Theme;
use twenty2nd_design::themes::{pair, ThemePair};

use crate::prefs::update_check::{LastCheck, UpdateChannel};

pub use twenty2nd_design::fonts::UiTextSize;
pub use twenty2nd_design::theme::Scheme;

pub const SETTINGS_VERSION: u32 = 1;
/// The terminal font size range, in points.
pub const FONT_MIN: f32 = 10.0;
pub const FONT_MAX: f32 = 24.0;
/// Inactive-pane dimming percentages: 100 is off.
const DIM_MIN: u8 = 30;
const DIM_MAX: u8 = 100;
/// Rex's "Inactive content opacity" default, in percent (Rex UI G14).
pub const REX_INACTIVE_DIMMING: u8 = 70;
const QUOTA_MIN: u8 = 50;
/// The largest level the dropdown offers (`accounts_screen::WARNING_LEVELS`).
const QUOTA_MAX: u8 = 90;
/// Undo Close: how long a closed pane's session is kept, in seconds (0 is off).
pub const UNDO_CLOSE_DEFAULT: u32 = 30;
pub const UNDO_CLOSE_MAX: u32 = 600;

fn default_undo_close_secs() -> u32 {
    UNDO_CLOSE_DEFAULT
}

/// The default is not written, so a file saved before the setting existed (and never
/// changed) saves back byte for byte.
fn is_default_undo_close_secs(v: &u32) -> bool {
    *v == UNDO_CLOSE_DEFAULT
}

fn default_true() -> bool {
    true
}

/// An on-by-default switch is not written while on.
fn is_true(v: &bool) -> bool {
    *v
}

pub type SharedSettings = Arc<Mutex<Settings>>;

/// The scheme named by `value` (`TWENTY2ND_SCHEME`): `light`, `dark` or `auto`, any case;
/// anything else, or nothing, names none.
pub fn scheme_override_from(value: Option<&str>) -> Option<Scheme> {
    match value.map(str::to_ascii_lowercase).as_deref() {
        Some("light") => Some(Scheme::Light),
        Some("dark") => Some(Scheme::Dark),
        Some("auto") => Some(Scheme::Auto),
        _ => None,
    }
}

/// `Some` only when `TWENTY2ND_SCHEME` is set to `light`, `dark` or `auto`: it then beats the
/// scheme saved in `settings.json` (tests and screenshots).
pub fn scheme_override() -> Option<Scheme> {
    scheme_override_from(std::env::var("TWENTY2ND_SCHEME").ok().as_deref())
}

/// Serde for [`Scheme`] (the ui crate has no serde): `auto`, `light`, `dark`.
mod scheme_serde {
    use super::Scheme;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(v: &Scheme, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Scheme::Auto => "auto",
            Scheme::Light => "light",
            Scheme::Dark => "dark",
        }
        .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Scheme, D::Error> {
        match String::deserialize(d)?.as_str() {
            "auto" => Ok(Scheme::Auto),
            "light" => Ok(Scheme::Light),
            "dark" => Ok(Scheme::Dark),
            other => Err(serde::de::Error::custom(format!("unknown scheme {other}"))),
        }
    }
}

/// Serde for [`UiTextSize`]: `small`, `medium`, `large`.
mod text_size_serde {
    use super::UiTextSize;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(v: &UiTextSize, s: S) -> Result<S::Ok, S::Error> {
        match v {
            UiTextSize::Small => "small",
            UiTextSize::Medium => "medium",
            UiTextSize::Large => "large",
        }
        .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<UiTextSize, D::Error> {
        match String::deserialize(d)?.as_str() {
            "small" => Ok(UiTextSize::Small),
            "medium" => Ok(UiTextSize::Medium),
            "large" => Ok(UiTextSize::Large),
            other => Err(serde::de::Error::custom(format!("unknown size {other}"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabBarPosition {
    Above,
    Left,
    Right,
    Below,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Always,
    OnHover,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabIcons {
    Always,
    ActiveOnly,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaneStyle {
    Comfortable,
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outline {
    Accent,
    White,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyle {
    Block,
    Bar,
    Underline,
}

/// G3: what a ⌘-click on a link that opens another app (`file://`, `mailto:`) does (Rex's
/// Settings > Terminal > Links, "Links that open apps"). Web links always open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinksOpenApps {
    /// The dialog band asks first.
    #[default]
    Ask,
    Always,
    Never,
}

fn is_default_links_open_apps(v: &LinksOpenApps) -> bool {
    *v == LinksOpenApps::default()
}

/// The window material (spec §9): Glass only where the spike passed (`glass::supported`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceStyle {
    #[default]
    Classic,
    Glass,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub version: u32,
    #[serde(with = "scheme_serde")]
    pub scheme: Scheme,
    #[serde(with = "text_size_serde")]
    pub ui_text_size: UiTextSize,
    pub tab_bar_position: TabBarPosition,
    pub tab_bar_behaviour: Visibility,
    pub status_on_tabs: bool,
    pub coloured_tab_icons: TabIcons,
    pub pane_style: PaneStyle,
    pub pane_header: Visibility,
    pub active_outline: Outline,
    /// `None`: the theme's default (`Theme::inactive_dim`); else 30..=100, 100 is off.
    pub inactive_dimming: Option<u8>,
    pub reopen_on_launch: bool,
    pub font_size: f32,
    pub improve_contrast: bool,
    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    pub show_quota_in_status_bar: bool,
    pub quota_warning_level: u8,
    // Phase 4: themes.
    /// The Dark scheme's theme id. Kept as written even when no such theme exists (an imported
    /// file was removed, or a newer build wrote it): it then resolves to 22nd Dark, and the id
    /// is only replaced when the owner picks a theme.
    pub dark_theme: String,
    /// The Light scheme's theme id; like `dark_theme`, falling back to 22nd Light.
    pub light_theme: String,
    /// Off: the chosen themes' terminal colours and accent on 22nd Dark's or Light's chrome.
    pub tint_with_theme: bool,
    // Phase 4: updates. Not in `Prefs`: the General page reads these, and the view reads the
    // update checker.
    pub update_channel: UpdateChannel,
    pub auto_update_check: bool,
    /// The last successful check; `None` until one worked.
    pub last_update_check: Option<LastCheck>,
    /// The app icon (Dock / taskbar); Auto follows the colour scheme.
    pub app_icon: AppIcon,
    /// Classic or Glass; Glass draws only where `glass::supported()` (else Classic is used and
    /// the stored value kept).
    pub interface_style: InterfaceStyle,
    /// Undo Close (gpui only): seconds a closed pane or tab can be reopened, 0..=600, 0 off.
    #[serde(
        default = "default_undo_close_secs",
        skip_serializing_if = "is_default_undo_close_secs"
    )]
    pub undo_close_secs: u32,
    /// Codex status hooks (gpui only, with `Features::agent_hooks`): the owner's opt-in, off by
    /// default, because `codex -c notify=…` replaces a `notify` program set in their Codex
    /// config while 22nd runs it. Not written while off, like `undo_close_secs`'s default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub codex_hook: bool,
    /// Copy on selection (gpui only; Rex's Terminal > Selection): finishing a mouse selection
    /// copies it, as ⌘C does. Off by default and not written while off, like `codex_hook`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub copy_on_select: bool,
    /// Tabs in the sidebar (gpui only, with `Features::sidebar_tabs`; Rex B2): the selected
    /// worktree lists its tabs under its row. On by default and not written while on.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub sidebar_tabs: bool,
    /// Program resume (F1, gpui only; Rex's default, on): after a daemon restart or a reboot,
    /// a rebuilt pane that ran Claude Code or Codex resumes that conversation. On by default
    /// and not written while on, so files saved before it existed round-trip unchanged.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub resume_agents: bool,
    /// Quick Terminal (gpui only, with `Features::quick_terminal`; Rex's Quick Terminal, F5):
    /// the global hotkey that shows and hides it, in gpui keystroke syntax ("ctrl-" and the
    /// backtick key is the suggested ⌃`).
    /// Empty: off, the default, and not written while empty. `settings.json` only (the
    /// Settings window has no chord field yet).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quick_terminal_hotkey: String,
    /// G3 (gpui only): ⌘-click on a `file://` or `mailto:` link asks first (the default),
    /// always opens, or never opens. Not written at its default.
    #[serde(default, skip_serializing_if = "is_default_links_open_apps")]
    pub links_open_apps: LinksOpenApps,
    /// Autobalance Splits (G8, gpui only, with `Features::autobalance_splits`; Rex's
    /// Interface > Splits & Focus): a split or a pane close evens the tab's panes, keeping
    /// dividers the owner dragged. Off by default (Rex's default is not documented) and not
    /// written while off, like `copy_on_select`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub autobalance_splits: bool,
    /// The Rex layout's defaults were adopted once (gpui only, [`Settings::adopt_rex_layout`]):
    /// from then on a tab bar position, focus outline or dimming the owner picks stays. Not
    /// written while false, so egui's files round-trip unchanged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rex_layout: bool,
    /// The file existed but could not be read: these are the defaults, and saving them would
    /// overwrite the owner's file, so the view does not save this run. Never written.
    #[serde(skip)]
    pub unreadable: bool,
    /// Keys this version does not know, written back untouched.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: SETTINGS_VERSION,
            scheme: Scheme::Auto,
            ui_text_size: UiTextSize::Medium,
            tab_bar_position: TabBarPosition::Above,
            tab_bar_behaviour: Visibility::Always,
            status_on_tabs: true,
            coloured_tab_icons: TabIcons::Always,
            pane_style: PaneStyle::Comfortable,
            pane_header: Visibility::Always,
            active_outline: Outline::Accent,
            inactive_dimming: None,
            reopen_on_launch: true,
            font_size: 14.0,
            improve_contrast: true,
            cursor_style: CursorStyle::Block,
            cursor_blink: false,
            show_quota_in_status_bar: true,
            quota_warning_level: 80,
            dark_theme: "22nd-dark".to_owned(),
            light_theme: "22nd-light".to_owned(),
            tint_with_theme: true,
            update_channel: UpdateChannel::Stable,
            auto_update_check: true,
            last_update_check: None,
            app_icon: AppIcon::Auto,
            interface_style: InterfaceStyle::Classic,
            undo_close_secs: UNDO_CLOSE_DEFAULT,
            codex_hook: false,
            copy_on_select: false,
            sidebar_tabs: true,
            resume_agents: true,
            quick_terminal_hotkey: String::new(),
            links_open_apps: LinksOpenApps::Ask,
            autobalance_splits: false,
            rex_layout: false,
            unreadable: false,
            extra: Map::new(),
        }
    }
}

/// Remove `key` from `map` and read it with `read`; `None` when absent or unreadable.
fn take<T>(
    map: &mut Map<String, Value>,
    key: &str,
    read: impl FnOnce(Value) -> Result<T, serde_json::Error>,
) -> Option<T> {
    map.remove(key).and_then(|v| read(v).ok())
}

fn take_as<T: serde::de::DeserializeOwned>(map: &mut Map<String, Value>, key: &str) -> Option<T> {
    take(map, key, serde_json::from_value)
}

fn take_number(map: &mut Map<String, Value>, key: &str) -> Option<f64> {
    take_as::<f64>(map, key)
}

fn round_half(v: f32) -> f32 {
    (v * 2.0).round() / 2.0
}

fn clamp_font(v: f32) -> f32 {
    round_half(v).clamp(FONT_MIN, FONT_MAX)
}

fn clamp_percent(v: f64, min: u8, max: u8) -> u8 {
    v.round().clamp(f64::from(min), f64::from(max)) as u8
}

static TMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

impl Settings {
    pub fn path(root: &Path) -> PathBuf {
        root.join("settings.json")
    }

    /// The settings in `root/settings.json`; see the module docs for what a damaged file does.
    pub fn load(root: &Path) -> Settings {
        let path = Self::path(root);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Settings::default(),
            Err(e) => {
                eprintln!("22nd: reading settings.json failed ({e}); not saving over it");
                return Settings {
                    unreadable: true,
                    ..Settings::default()
                };
            }
        };
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(map)) => {
                let version = map.get("version").and_then(Value::as_u64).unwrap_or(1);
                let mut backed_up = true;
                if version > u64::from(SETTINGS_VERSION) {
                    let backup = root.join(format!("settings.json.v{version}.bak"));
                    if !backup.exists() {
                        if let Err(e) = std::fs::copy(&path, &backup) {
                            eprintln!("22nd: backing up settings.json failed: {e}");
                            backed_up = false;
                        }
                    }
                }
                let settings = Settings::from_map(map);
                if backed_up {
                    settings
                } else {
                    // A newer build's file with no backup: saving as version 1 would drop what
                    // this build can't read, so never save over it this run.
                    Settings {
                        unreadable: true,
                        ..settings
                    }
                }
            }
            _ => {
                let bad = root.join("settings.json.bad");
                if let Err(e) = std::fs::rename(&path, &bad) {
                    eprintln!("22nd: moving a damaged settings.json aside failed: {e}");
                    // The damaged file is still the only copy: never save over it this run.
                    return Settings {
                        unreadable: true,
                        ..Settings::default()
                    };
                }
                Settings::default()
            }
        }
    }

    /// One line per field: its default when the key is missing or wrong, clamped when a number.
    fn from_map(mut m: Map<String, Value>) -> Settings {
        let d = Settings::default();
        m.remove("version");
        let s = Settings {
            version: SETTINGS_VERSION,
            scheme: take(&mut m, "scheme", scheme_serde::deserialize).unwrap_or(d.scheme),
            ui_text_size: take(&mut m, "ui_text_size", text_size_serde::deserialize)
                .unwrap_or(d.ui_text_size),
            tab_bar_position: take_as(&mut m, "tab_bar_position").unwrap_or(d.tab_bar_position),
            tab_bar_behaviour: take_as(&mut m, "tab_bar_behaviour").unwrap_or(d.tab_bar_behaviour),
            status_on_tabs: take_as(&mut m, "status_on_tabs").unwrap_or(d.status_on_tabs),
            coloured_tab_icons: take_as(&mut m, "coloured_tab_icons")
                .unwrap_or(d.coloured_tab_icons),
            pane_style: take_as(&mut m, "pane_style").unwrap_or(d.pane_style),
            pane_header: take_as(&mut m, "pane_header").unwrap_or(d.pane_header),
            active_outline: take_as(&mut m, "active_outline").unwrap_or(d.active_outline),
            inactive_dimming: take_number(&mut m, "inactive_dimming")
                .map(|v| clamp_percent(v, DIM_MIN, DIM_MAX)),
            reopen_on_launch: take_as(&mut m, "reopen_on_launch").unwrap_or(d.reopen_on_launch),
            font_size: take_number(&mut m, "font_size")
                .map_or(d.font_size, |v| clamp_font(v as f32)),
            improve_contrast: take_as(&mut m, "improve_contrast").unwrap_or(d.improve_contrast),
            cursor_style: take_as(&mut m, "cursor_style").unwrap_or(d.cursor_style),
            cursor_blink: take_as(&mut m, "cursor_blink").unwrap_or(d.cursor_blink),
            show_quota_in_status_bar: take_as(&mut m, "show_quota_in_status_bar")
                .unwrap_or(d.show_quota_in_status_bar),
            quota_warning_level: take_number(&mut m, "quota_warning_level")
                .map_or(d.quota_warning_level, |v| {
                    clamp_percent(v, QUOTA_MIN, QUOTA_MAX)
                }),
            dark_theme: take_as(&mut m, "dark_theme").unwrap_or(d.dark_theme),
            light_theme: take_as(&mut m, "light_theme").unwrap_or(d.light_theme),
            tint_with_theme: take_as(&mut m, "tint_with_theme").unwrap_or(d.tint_with_theme),
            update_channel: take_as(&mut m, "update_channel").unwrap_or(d.update_channel),
            auto_update_check: take_as(&mut m, "auto_update_check").unwrap_or(d.auto_update_check),
            last_update_check: take_as(&mut m, "last_update_check"),
            app_icon: take_as(&mut m, "app_icon").unwrap_or(d.app_icon),
            interface_style: take_as(&mut m, "interface_style").unwrap_or(d.interface_style),
            undo_close_secs: take_number(&mut m, "undo_close_secs")
                .map_or(d.undo_close_secs, |v| {
                    v.round().clamp(0.0, f64::from(UNDO_CLOSE_MAX)) as u32
                }),
            codex_hook: take_as(&mut m, "codex_hook").unwrap_or(d.codex_hook),
            copy_on_select: take_as(&mut m, "copy_on_select").unwrap_or(d.copy_on_select),
            sidebar_tabs: take_as(&mut m, "sidebar_tabs").unwrap_or(d.sidebar_tabs),
            resume_agents: take_as(&mut m, "resume_agents").unwrap_or(d.resume_agents),
            quick_terminal_hotkey: take_as(&mut m, "quick_terminal_hotkey")
                .unwrap_or(d.quick_terminal_hotkey),
            links_open_apps: take_as(&mut m, "links_open_apps").unwrap_or(d.links_open_apps),
            autobalance_splits: take_as(&mut m, "autobalance_splits")
                .unwrap_or(d.autobalance_splits),
            rex_layout: take_as(&mut m, "rex_layout").unwrap_or(d.rex_layout),
            unreadable: false,
            extra: Map::new(),
        };
        Settings { extra: m, ..s }
    }

    /// Write `root/settings.json` (version 1, pretty) through a temp file in the same folder.
    pub fn save(&self, root: &Path) -> io::Result<()> {
        let mut value = serde_json::to_value(self).map_err(io::Error::other)?;
        if let Some(map) = value.as_object_mut() {
            map.insert("version".into(), SETTINGS_VERSION.into());
        }
        let mut json = serde_json::to_vec_pretty(&value).map_err(io::Error::other)?;
        json.push(b'\n');
        let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = root.join(format!("settings.json.tmp-{}-{n}", std::process::id()));
        let written = (|| {
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(&json)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&tmp, Self::path(root))
        })();
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        written
    }

    /// The Rex layout's defaults, adopted once (gpui only, Rex UI G1 / G14; egui never calls
    /// this, so its defaults stay): the tab bar position Above becomes Left (the sidebar
    /// layout, no tab bars), the Accent focus outline becomes Off and the theme's inactive
    /// dimming becomes [`REX_INACTIVE_DIMMING`]. Only values still at the old defaults move.
    /// True when this run adopted them (the caller saves); false once adopted.
    pub fn adopt_rex_layout(&mut self) -> bool {
        if self.rex_layout {
            return false;
        }
        self.rex_layout = true;
        if self.tab_bar_position == TabBarPosition::Above {
            self.tab_bar_position = TabBarPosition::Left;
        }
        if self.active_outline == Outline::Accent {
            self.active_outline = Outline::Off;
        }
        if self.inactive_dimming.is_none() {
            self.inactive_dimming = Some(REX_INACTIVE_DIMMING);
        }
        true
    }

    /// The font size back to its default (G5 Reset Font Size); true when it changed.
    pub fn reset_font_size(&mut self) -> bool {
        let default = Settings::default().font_size;
        let changed = self.font_size != default;
        self.font_size = default;
        changed
    }

    /// Change the terminal font size by `by` points within `FONT_MIN..=FONT_MAX`; false when
    /// that leaves it unchanged.
    pub fn step_font_size(&mut self, by: f32) -> bool {
        let next = clamp_font(self.font_size + by);
        let changed = next != self.font_size;
        self.font_size = next;
        changed
    }

    /// The per-frame copy; `scheme_override` (`TWENTY2ND_SCHEME`) beats the saved scheme.
    pub fn prefs(&self, scheme_override: Option<Scheme>) -> Prefs {
        Prefs {
            scheme: scheme_override.unwrap_or(self.scheme),
            ui_text_size: self.ui_text_size,
            tab_bar_position: self.tab_bar_position,
            tab_bar_behaviour: self.tab_bar_behaviour,
            status_on_tabs: self.status_on_tabs,
            coloured_tab_icons: self.coloured_tab_icons,
            pane_style: self.pane_style,
            pane_header: self.pane_header,
            active_outline: self.active_outline,
            inactive_dimming: self.inactive_dimming,
            reopen_on_launch: self.reopen_on_launch,
            font_size: self.font_size,
            improve_contrast: self.improve_contrast,
            cursor_style: self.cursor_style,
            cursor_blink: self.cursor_blink,
            show_quota_in_status_bar: self.show_quota_in_status_bar,
            quota_warning_level: self.quota_warning_level,
            themes: pair(&self.dark_theme, &self.light_theme, self.tint_with_theme),
            app_icon: self.app_icon,
            interface_style: self.interface_style,
            copy_on_select: self.copy_on_select,
            sidebar_tabs: self.sidebar_tabs,
            links_open_apps: self.links_open_apps,
        }
    }
}

/// Every setting the main window reads, as one `Copy` value it takes each frame (one lock per
/// frame).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prefs {
    /// Already resolved through the `TWENTY2ND_SCHEME` override.
    pub scheme: Scheme,
    pub ui_text_size: UiTextSize,
    pub tab_bar_position: TabBarPosition,
    pub tab_bar_behaviour: Visibility,
    pub status_on_tabs: bool,
    pub coloured_tab_icons: TabIcons,
    pub pane_style: PaneStyle,
    pub pane_header: Visibility,
    pub active_outline: Outline,
    pub inactive_dimming: Option<u8>,
    pub reopen_on_launch: bool,
    pub font_size: f32,
    pub improve_contrast: bool,
    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    pub show_quota_in_status_bar: bool,
    pub quota_warning_level: u8,
    // Phase 4.
    /// The chosen dark and light themes (unknown ids already fallen back, tint applied).
    pub themes: ThemePair,
    pub app_icon: AppIcon,
    pub interface_style: InterfaceStyle,
    /// The terminal copies a finished mouse selection (gpui only).
    pub copy_on_select: bool,
    /// The selected worktree lists its tabs in the sidebar (gpui, `Features::sidebar_tabs`).
    pub sidebar_tabs: bool,
    /// G3: ⌘-click on a `file://` or `mailto:` link (gpui only).
    pub links_open_apps: LinksOpenApps,
}

impl Prefs {
    /// How strongly an inactive pane's text shows, 0..=1: the theme's default
    /// (`Theme::inactive_dim`: 22nd Dark 0.55, 22nd Light 0.62, ruling R17) or the chosen
    /// percentage.
    pub fn dim_level(&self, theme: &Theme) -> f32 {
        match self.inactive_dimming {
            Some(p) => f32::from(p) / 100.0,
            None => theme.inactive_dim,
        }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Settings::default().prefs(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_env::tempdir;
    use twenty2nd_design::theme::{dark, light};

    #[test]
    fn scheme_override_value() {
        assert_eq!(scheme_override_from(Some("light")), Some(Scheme::Light));
        assert_eq!(scheme_override_from(Some("LIGHT")), Some(Scheme::Light));
        assert_eq!(scheme_override_from(Some("Dark")), Some(Scheme::Dark));
        assert_eq!(scheme_override_from(Some("auto")), Some(Scheme::Auto));
        assert_eq!(scheme_override_from(Some("sepia")), None);
        assert_eq!(scheme_override_from(Some("")), None);
        assert_eq!(scheme_override_from(None), None);
    }

    fn write(root: &Path, text: &str) {
        std::fs::write(Settings::path(root), text).unwrap();
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempdir();
        let s = Settings::load(dir.path());
        assert_eq!(s.version, 1);
        assert_eq!(s.scheme, Scheme::Auto);
        assert_eq!(s.ui_text_size, UiTextSize::Medium);
        assert_eq!(s.tab_bar_position, TabBarPosition::Above);
        assert_eq!(s.tab_bar_behaviour, Visibility::Always);
        assert!(s.status_on_tabs);
        assert_eq!(s.coloured_tab_icons, TabIcons::Always);
        assert_eq!(s.pane_style, PaneStyle::Comfortable);
        assert_eq!(s.pane_header, Visibility::Always);
        assert_eq!(s.active_outline, Outline::Accent);
        assert_eq!(s.inactive_dimming, None);
        assert!(s.reopen_on_launch);
        assert_eq!(s.font_size, 14.0);
        assert!(s.improve_contrast);
        assert_eq!(s.cursor_style, CursorStyle::Block);
        assert!(!s.cursor_blink);
        assert!(s.show_quota_in_status_bar);
        assert_eq!(s.quota_warning_level, 80);
        assert!(s.extra.is_empty());
    }

    #[test]
    fn unknown_channel_value_defaults_to_stable() {
        let dir = tempdir();
        write(
            dir.path(),
            r#"{"update_channel":"nightly","auto_update_check":false,"font_size":18,
                "last_update_check":{"at_unix":5,"channel":"preview","latest_tag":"v1.0.0"}}"#,
        );
        let s = Settings::load(dir.path());
        assert_eq!(s.update_channel, UpdateChannel::Stable);
        assert!(!s.auto_update_check, "the other fields are kept");
        assert_eq!(s.font_size, 18.0);
        assert_eq!(
            s.last_update_check,
            Some(LastCheck {
                at_unix: 5,
                channel: UpdateChannel::Preview,
                latest_tag: "v1.0.0".into()
            })
        );
        // A wrong-typed record is dropped alone.
        write(
            dir.path(),
            r#"{"update_channel":"preview","last_update_check":{"at_unix":"x"}}"#,
        );
        let s = Settings::load(dir.path());
        assert_eq!(s.update_channel, UpdateChannel::Preview);
        assert_eq!(s.last_update_check, None);
        // It round-trips.
        let s = Settings {
            update_channel: UpdateChannel::Preview,
            last_update_check: Some(LastCheck {
                at_unix: 9,
                channel: UpdateChannel::Preview,
                latest_tag: "v2.0.0-rc.1".into(),
            }),
            ..Default::default()
        };
        s.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()), s);
    }

    #[test]
    fn round_trip_keeps_values_and_unknown_keys() {
        let dir = tempdir();
        write(
            dir.path(),
            r#"{"scheme":"light","tab_bar_position":"left","pane_header":"on_hover",
                "coloured_tab_icons":"active_only","inactive_dimming":70,
                "ui_text_size":"large","future_key":{"a":1}}"#,
        );
        let first = Settings::load(dir.path());
        assert_eq!(first.scheme, Scheme::Light);
        assert_eq!(first.pane_header, Visibility::OnHover);
        assert_eq!(first.inactive_dimming, Some(70));
        assert_eq!(first.extra["future_key"]["a"], 1);
        first.save(dir.path()).unwrap();
        let second = Settings::load(dir.path());
        assert_eq!(first, second);
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(text.contains("\"future_key\""), "{text}");
        assert!(text.contains("\"on_hover\""), "{text}");
    }

    #[test]
    fn one_bad_field_keeps_the_others() {
        let dir = tempdir();
        write(dir.path(), r#"{"font_size":"big","pane_style":"compact"}"#);
        let s = Settings::load(dir.path());
        assert_eq!(s.font_size, 14.0);
        assert_eq!(s.pane_style, PaneStyle::Compact);
        write(
            dir.path(),
            r#"{"scheme":7,"cursor_style":"sparkle","cursor_blink":true}"#,
        );
        let s = Settings::load(dir.path());
        assert_eq!(s.scheme, Scheme::Auto);
        assert_eq!(s.cursor_style, CursorStyle::Block);
        assert!(s.cursor_blink);
    }

    #[test]
    fn out_of_range_values_clamp() {
        let dir = tempdir();
        let load = |text: &str| {
            write(dir.path(), text);
            Settings::load(dir.path())
        };
        assert_eq!(load(r#"{"font_size":99}"#).font_size, 24.0);
        assert_eq!(load(r#"{"font_size":3}"#).font_size, 10.0);
        assert_eq!(load(r#"{"font_size":13.3}"#).font_size, 13.5);
        assert_eq!(
            load(r#"{"quota_warning_level":300}"#).quota_warning_level,
            90
        );
        assert_eq!(load(r#"{"quota_warning_level":1}"#).quota_warning_level, 50);
        assert_eq!(load(r#"{"inactive_dimming":5}"#).inactive_dimming, Some(30));
        assert_eq!(
            load(r#"{"inactive_dimming":500}"#).inactive_dimming,
            Some(100)
        );
        assert_eq!(load(r#"{"inactive_dimming":null}"#).inactive_dimming, None);
    }

    #[test]
    fn non_object_file_is_moved_to_bad() {
        for text in ["[1,2]", "not json"] {
            let dir = tempdir();
            write(dir.path(), text);
            let s = Settings::load(dir.path());
            assert_eq!(s, Settings::default());
            let bad = dir.path().join("settings.json.bad");
            assert_eq!(std::fs::read_to_string(bad).unwrap(), text);
            assert!(!Settings::path(dir.path()).exists());
        }
    }

    /// Review A1: bytes that are not UTF-8 are damaged like bad JSON: moved aside.
    #[test]
    fn non_utf8_file_is_moved_to_bad() {
        let dir = tempdir();
        let bytes = [b'{', 0xff, 0xfe, b'}'];
        std::fs::write(Settings::path(dir.path()), bytes).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s, Settings::default());
        let bad = dir.path().join("settings.json.bad");
        assert_eq!(std::fs::read(bad).unwrap(), bytes);
        assert!(!Settings::path(dir.path()).exists());
    }

    /// A damaged file that cannot be moved aside (here a folder already named
    /// `settings.json.bad`) must not be overwritten by the next save.
    #[test]
    fn damaged_file_that_cannot_be_moved_is_never_saved_over() {
        let dir = tempdir();
        write(dir.path(), "not json");
        std::fs::create_dir(dir.path().join("settings.json.bad")).unwrap();
        let s = Settings::load(dir.path());
        assert!(s.unreadable, "saving would destroy the only copy");
        assert_eq!(
            std::fs::read_to_string(Settings::path(dir.path())).unwrap(),
            "not json"
        );
    }

    /// Review A1: a file that exists but cannot be read (here a folder in its place; a
    /// permission error or a Windows sharing lock alike) gives the defaults marked
    /// `unreadable`, and is neither moved nor touched.
    #[test]
    fn unreadable_file_gives_defaults_marked_unreadable() {
        let dir = tempdir();
        std::fs::create_dir(Settings::path(dir.path())).unwrap();
        let s = Settings::load(dir.path());
        assert!(s.unreadable);
        assert_eq!(
            Settings {
                unreadable: false,
                ..s
            },
            Settings::default()
        );
        assert!(Settings::path(dir.path()).is_dir());
        assert!(!dir.path().join("settings.json.bad").exists());
        // A missing file is not unreadable.
        let empty = tempdir();
        assert!(!Settings::load(empty.path()).unreadable);
    }

    /// A newer build's file whose backup can't be written (here the backup path is a dangling
    /// symlink into a missing folder) must not be saved over: its values would be lost.
    #[cfg(unix)]
    #[test]
    fn newer_version_without_a_backup_is_never_saved_over() {
        let dir = tempdir();
        write(dir.path(), r#"{"version":2,"font_size":16}"#);
        std::os::unix::fs::symlink(
            dir.path().join("missing/target"),
            dir.path().join("settings.json.v2.bak"),
        )
        .unwrap();
        let s = Settings::load(dir.path());
        assert!(s.unreadable, "saving would drop the newer build's values");
        assert_eq!(s.font_size, 16.0);
    }

    #[test]
    fn newer_version_is_backed_up_once() {
        let dir = tempdir();
        write(
            dir.path(),
            r#"{"version":7,"pane_style":"compact","later":true}"#,
        );
        let s = Settings::load(dir.path());
        assert_eq!(s.pane_style, PaneStyle::Compact);
        assert_eq!(s.extra["later"], true);
        let bak = dir.path().join("settings.json.v7.bak");
        assert!(std::fs::read_to_string(&bak).unwrap().contains("\"later\""));
        // A second load leaves the first backup alone, even when the file changed.
        write(dir.path(), r#"{"version":7,"pane_style":"comfortable"}"#);
        Settings::load(dir.path());
        assert!(std::fs::read_to_string(&bak).unwrap().contains("\"later\""));
        s.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()).version, 1);
    }

    #[test]
    fn save_is_atomic_and_leaves_no_temp_file() {
        let dir = tempdir();
        let s = Settings {
            font_size: 16.5,
            ..Default::default()
        };
        s.save(dir.path()).unwrap();
        s.save(dir.path()).unwrap();
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["settings.json".to_owned()]);
        assert_eq!(Settings::load(dir.path()).font_size, 16.5);
        // A failed save (no such folder) reports the error and creates nothing.
        let missing = dir.path().join("nope");
        assert!(s.save(&missing).is_err());
        assert!(!missing.exists());
    }

    #[test]
    fn reset_font_size_goes_back_to_the_default() {
        let mut s = Settings::default();
        assert!(!s.reset_font_size(), "already at the default");
        s.font_size = 19.0;
        assert!(s.reset_font_size());
        assert_eq!(s.font_size, Settings::default().font_size);
        assert_eq!(s.font_size, 14.0);
    }

    #[test]
    fn step_font_size_stops_at_the_limits() {
        let mut s = Settings::default();
        assert!(s.step_font_size(1.0));
        assert_eq!(s.font_size, 15.0);
        s.font_size = 23.5;
        assert!(s.step_font_size(1.0));
        assert_eq!(s.font_size, 24.0);
        assert!(!s.step_font_size(1.0));
        assert_eq!(s.font_size, 24.0);
        s.font_size = 10.5;
        assert!(s.step_font_size(-1.0));
        assert_eq!(s.font_size, 10.0);
        assert!(!s.step_font_size(-1.0));
        assert_eq!(s.font_size, 10.0);
    }

    #[test]
    fn interface_style_unknown_value_defaults_classic() {
        let dir = tempdir();
        assert_eq!(Settings::default().interface_style, InterfaceStyle::Classic);
        write(
            dir.path(),
            r#"{"interface_style":"frosted","font_size":18}"#,
        );
        let s = Settings::load(dir.path());
        assert_eq!(s.interface_style, InterfaceStyle::Classic);
        assert_eq!(s.font_size, 18.0, "the other fields are kept");
        write(dir.path(), r#"{"interface_style":7}"#);
        assert_eq!(
            Settings::load(dir.path()).interface_style,
            InterfaceStyle::Classic
        );
        write(dir.path(), r#"{"interface_style":"glass"}"#);
        let s = Settings::load(dir.path());
        assert_eq!(s.interface_style, InterfaceStyle::Glass);
        assert_eq!(s.prefs(None).interface_style, InterfaceStyle::Glass);
        // Serialised as "classic" / "glass", and it round-trips.
        s.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(text.contains(r#""interface_style": "glass""#), "{text}");
        assert_eq!(Settings::load(dir.path()), s);
        assert_eq!(
            serde_json::to_value(InterfaceStyle::Classic).unwrap(),
            "classic"
        );
    }

    #[test]
    fn env_override_beats_saved_scheme() {
        let s = Settings {
            scheme: Scheme::Dark,
            ..Default::default()
        };
        assert_eq!(s.prefs(Some(Scheme::Light)).scheme, Scheme::Light);
        assert_eq!(s.prefs(None).scheme, Scheme::Dark);
    }

    /// Review Focus 1: a `settings.json` written by the pre-move build (every field non-default,
    /// plus a key this build does not know) loads and saves back byte for byte.
    #[test]
    fn settings_fixture_round_trips_bytes() {
        let fixture = include_bytes!("../../tests/fixtures/settings-v1.json");
        let dir = tempdir();
        std::fs::write(Settings::path(dir.path()), fixture).unwrap();
        let s = Settings::load(dir.path());
        assert_ne!(s, Settings::default());
        assert_eq!(s.scheme, Scheme::Dark);
        assert_eq!(s.inactive_dimming, Some(40));
        assert_eq!(s.extra["future_key"]["a"], 1);
        assert!(!s.unreadable);
        s.save(dir.path()).unwrap();
        let saved = std::fs::read(Settings::path(dir.path())).unwrap();
        assert_eq!(saved, fixture);
    }

    #[test]
    fn undo_close_secs_defaults_and_clamps() {
        let load = |json: &str| {
            let dir = tempdir();
            std::fs::write(Settings::path(dir.path()), json).unwrap();
            Settings::load(dir.path())
        };
        assert_eq!(Settings::default().undo_close_secs, 30);
        assert_eq!(load(r#"{"version":1}"#).undo_close_secs, 30);
        assert_eq!(load(r#"{"undo_close_secs":900}"#).undo_close_secs, 600);
        assert_eq!(load(r#"{"undo_close_secs":-5}"#).undo_close_secs, 0);
        assert_eq!(load(r#"{"undo_close_secs":0}"#).undo_close_secs, 0);
        assert_eq!(load(r#"{"undo_close_secs":60}"#).undo_close_secs, 60);
        let s = load(r#"{"undo_close_secs":"x","later_key":[1]}"#);
        assert_eq!(s.undo_close_secs, 30);
        assert_eq!(s.extra["later_key"][0], 1, "unknown keys are kept");
        assert!(!s.extra.contains_key("undo_close_secs"));
        // A changed value is written and read back; the default is not written.
        let dir = tempdir();
        let changed = Settings {
            undo_close_secs: 120,
            ..Settings::default()
        };
        changed.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()).undo_close_secs, 120);
        Settings::default().save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(!text.contains("undo_close_secs"), "{text}");
    }

    #[test]
    fn codex_hook_defaults_off_and_is_not_written_off() {
        let load = |json: &str| {
            let dir = tempdir();
            std::fs::write(Settings::path(dir.path()), json).unwrap();
            Settings::load(dir.path())
        };
        assert!(!Settings::default().codex_hook);
        assert!(
            !load(r#"{"version":1}"#).codex_hook,
            "older files load it off"
        );
        assert!(load(r#"{"codex_hook":true}"#).codex_hook);
        let s = load(r#"{"codex_hook":"yes","later_key":1}"#);
        assert!(!s.codex_hook, "a wrong type keeps the default");
        assert_eq!(s.extra["later_key"], 1, "unknown keys are kept");
        // On is written and read back; off is not written at all.
        let dir = tempdir();
        let on = Settings {
            codex_hook: true,
            ..Settings::default()
        };
        on.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(text.contains("\"codex_hook\": true"), "{text}");
        assert!(Settings::load(dir.path()).codex_hook);
        Settings::default().save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(!text.contains("codex_hook"), "{text}");
    }

    #[test]
    fn resume_agents_defaults_on_and_is_not_written_on() {
        let load = |json: &str| {
            let dir = tempdir();
            std::fs::write(Settings::path(dir.path()), json).unwrap();
            Settings::load(dir.path())
        };
        assert!(Settings::default().resume_agents);
        assert!(
            load(r#"{"version":1}"#).resume_agents,
            "older files load it on"
        );
        assert!(!load(r#"{"resume_agents":false}"#).resume_agents);
        assert!(
            load(r#"{"resume_agents":"no"}"#).resume_agents,
            "a wrong type keeps the default"
        );
        // Off is written and read back; on is not written at all.
        let dir = tempdir();
        let off = Settings {
            resume_agents: false,
            ..Settings::default()
        };
        off.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(text.contains("\"resume_agents\": false"), "{text}");
        assert_eq!(Settings::load(dir.path()), off);
        Settings::default().save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(!text.contains("resume_agents"), "{text}");
    }

    #[test]
    fn links_open_apps_defaults_to_ask_and_is_not_written_at_ask() {
        let load = |json: &str| {
            let dir = tempdir();
            std::fs::write(Settings::path(dir.path()), json).unwrap();
            Settings::load(dir.path())
        };
        assert_eq!(Settings::default().links_open_apps, LinksOpenApps::Ask);
        assert_eq!(
            Settings::default().prefs(None).links_open_apps,
            LinksOpenApps::Ask
        );
        assert_eq!(
            load(r#"{"version":1}"#).links_open_apps,
            LinksOpenApps::Ask,
            "older files load Ask"
        );
        for (json, want) in [
            (r#"{"links_open_apps":"always"}"#, LinksOpenApps::Always),
            (r#"{"links_open_apps":"never"}"#, LinksOpenApps::Never),
            (r#"{"links_open_apps":"ask"}"#, LinksOpenApps::Ask),
            // A wrong value or type keeps the default.
            (r#"{"links_open_apps":"sometimes"}"#, LinksOpenApps::Ask),
            (r#"{"links_open_apps":true}"#, LinksOpenApps::Ask),
        ] {
            let s = load(json);
            assert_eq!(s.links_open_apps, want, "{json}");
            assert_eq!(
                s.prefs(None).links_open_apps,
                want,
                "the views read it in Prefs"
            );
            assert!(s.extra.is_empty(), "{json}: not kept as an unknown key");
        }
        // Always and Never are written and read back; Ask is not written at all.
        let dir = tempdir();
        for v in [LinksOpenApps::Always, LinksOpenApps::Never] {
            let s = Settings {
                links_open_apps: v,
                ..Settings::default()
            };
            s.save(dir.path()).unwrap();
            let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
            assert!(text.contains("\"links_open_apps\": \""), "{text}");
            assert_eq!(Settings::load(dir.path()), s);
        }
        Settings::default().save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(!text.contains("links_open_apps"), "{text}");
    }

    #[test]
    fn copy_on_select_defaults_off_and_is_not_written_off() {
        let load = |json: &str| {
            let dir = tempdir();
            std::fs::write(Settings::path(dir.path()), json).unwrap();
            Settings::load(dir.path())
        };
        assert!(!Settings::default().copy_on_select);
        assert!(!Settings::default().prefs(None).copy_on_select);
        assert!(
            !load(r#"{"version":1}"#).copy_on_select,
            "older files load it off"
        );
        let on = load(r#"{"copy_on_select":true}"#);
        assert!(on.copy_on_select);
        assert!(on.prefs(None).copy_on_select, "the views read it in Prefs");
        assert!(
            !load(r#"{"copy_on_select":"yes"}"#).copy_on_select,
            "a wrong type keeps the default"
        );
        // On is written and read back; off is not written at all.
        let dir = tempdir();
        let on = Settings {
            copy_on_select: true,
            ..Settings::default()
        };
        on.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(text.contains("\"copy_on_select\": true"), "{text}");
        assert_eq!(Settings::load(dir.path()), on);
        Settings::default().save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(!text.contains("copy_on_select"), "{text}");
    }

    #[test]
    fn autobalance_splits_defaults_off_and_is_not_written_off() {
        let load = |json: &str| {
            let dir = tempdir();
            std::fs::write(Settings::path(dir.path()), json).unwrap();
            Settings::load(dir.path())
        };
        assert!(!Settings::default().autobalance_splits);
        assert!(
            !load(r#"{"version":1}"#).autobalance_splits,
            "older files load it off"
        );
        assert!(load(r#"{"autobalance_splits":true}"#).autobalance_splits);
        assert!(
            !load(r#"{"autobalance_splits":"yes"}"#).autobalance_splits,
            "a wrong type keeps the default"
        );
        // On is written and read back; off is not written at all.
        let dir = tempdir();
        let on = Settings {
            autobalance_splits: true,
            ..Settings::default()
        };
        on.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(text.contains("\"autobalance_splits\": true"), "{text}");
        assert_eq!(Settings::load(dir.path()), on);
        Settings::default().save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(!text.contains("autobalance_splits"), "{text}");
    }

    /// Rex UI G1 / G14: the gpui app adopts the Rex layout once. A saved `above` (or a
    /// missing key) becomes `left`, the Accent outline Off and the theme dimming 70 %; a
    /// later choice of Above stays, and the marker round-trips.
    #[test]
    fn adopt_rex_layout_migrates_above_to_left_once() {
        let dir = tempdir();
        std::fs::write(
            Settings::path(dir.path()),
            r#"{"version":1,"tab_bar_position":"above"}"#,
        )
        .unwrap();
        let mut s = Settings::load(dir.path());
        assert_eq!(s.tab_bar_position, TabBarPosition::Above);
        assert!(!s.rex_layout);
        assert!(s.adopt_rex_layout(), "the first run adopts");
        assert_eq!(s.tab_bar_position, TabBarPosition::Left);
        assert_eq!(s.active_outline, Outline::Off);
        assert_eq!(s.inactive_dimming, Some(REX_INACTIVE_DIMMING));
        assert!((s.prefs(None).dim_level(dark()) - 0.7).abs() < 1e-6);
        s.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(text.contains("\"tab_bar_position\": \"left\""), "{text}");
        assert!(text.contains("\"rex_layout\": true"), "{text}");
        // The owner goes back to Above: it stays, run after run.
        let mut again = Settings::load(dir.path());
        assert!(again.rex_layout);
        again.tab_bar_position = TabBarPosition::Above;
        assert!(!again.adopt_rex_layout(), "only once");
        assert_eq!(again.tab_bar_position, TabBarPosition::Above);
        // Values the owner had chosen are kept.
        let mut chosen = Settings {
            tab_bar_position: TabBarPosition::Below,
            active_outline: Outline::White,
            inactive_dimming: Some(40),
            ..Settings::default()
        };
        assert!(chosen.adopt_rex_layout());
        assert_eq!(chosen.tab_bar_position, TabBarPosition::Below);
        assert_eq!(chosen.active_outline, Outline::White);
        assert_eq!(chosen.inactive_dimming, Some(40));
        // A fresh install (no file) lands on Left; egui's defaults are unchanged.
        let mut fresh = Settings::load(tempdir().path());
        assert!(fresh.adopt_rex_layout());
        assert_eq!(fresh.tab_bar_position, TabBarPosition::Left);
        assert_eq!(Settings::default().tab_bar_position, TabBarPosition::Above);
        // Not written while false (egui files round-trip unchanged).
        let d = tempdir();
        Settings::default().save(d.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(d.path())).unwrap();
        assert!(!text.contains("rex_layout"), "{text}");
    }

    #[test]
    fn sidebar_tabs_defaults_on_and_is_not_written_on() {
        let load = |json: &str| {
            let dir = tempdir();
            std::fs::write(Settings::path(dir.path()), json).unwrap();
            Settings::load(dir.path())
        };
        assert!(Settings::default().sidebar_tabs);
        assert!(Settings::default().prefs(None).sidebar_tabs);
        assert!(
            load(r#"{"version":1}"#).sidebar_tabs,
            "older files load it on"
        );
        assert!(!load(r#"{"sidebar_tabs":false}"#).sidebar_tabs);
        let s = load(r#"{"sidebar_tabs":"no","later_key":1}"#);
        assert!(s.sidebar_tabs, "a wrong type keeps the default");
        assert_eq!(s.extra["later_key"], 1, "unknown keys are kept");
        // Off is written and read back; on is not written at all.
        let dir = tempdir();
        let off = Settings {
            sidebar_tabs: false,
            ..Settings::default()
        };
        off.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(text.contains("\"sidebar_tabs\": false"), "{text}");
        let back = Settings::load(dir.path());
        assert!(!back.sidebar_tabs);
        assert!(!back.prefs(None).sidebar_tabs);
        Settings::default().save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(!text.contains("sidebar_tabs"), "{text}");
    }

    /// F5: the Quick Terminal's global hotkey. Empty (off) by default and not written while
    /// empty; any string loads (the gpui app validates it when it registers the hotkey).
    #[test]
    fn quick_terminal_hotkey_defaults_off_and_is_not_written_off() {
        let load = |json: &str| {
            let dir = tempdir();
            std::fs::write(Settings::path(dir.path()), json).unwrap();
            Settings::load(dir.path())
        };
        assert_eq!(Settings::default().quick_terminal_hotkey, "");
        assert_eq!(load(r#"{"version":1}"#).quick_terminal_hotkey, "");
        let on = load(r#"{"quick_terminal_hotkey":"ctrl-`"}"#);
        assert_eq!(on.quick_terminal_hotkey, "ctrl-`");
        let s = load(r#"{"quick_terminal_hotkey":7,"later_key":1}"#);
        assert_eq!(
            s.quick_terminal_hotkey, "",
            "a wrong type keeps the default"
        );
        assert_eq!(s.extra["later_key"], 1, "unknown keys are kept");
        // Set is written and read back; empty is not written at all.
        let dir = tempdir();
        on.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(
            text.contains("\"quick_terminal_hotkey\": \"ctrl-`\""),
            "{text}"
        );
        assert_eq!(Settings::load(dir.path()), on);
        Settings::default().save(dir.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(!text.contains("quick_terminal_hotkey"), "{text}");
    }

    #[test]
    fn dim_level_default_follows_theme() {
        let mut s = Settings::default();
        assert_eq!(s.prefs(None).dim_level(dark()), 0.55);
        assert_eq!(s.prefs(None).dim_level(light()), 0.62);
        s.inactive_dimming = Some(100);
        assert_eq!(s.prefs(None).dim_level(dark()), 1.0);
        s.inactive_dimming = Some(40);
        assert_eq!(s.prefs(None).dim_level(light()), 0.4);
    }
}

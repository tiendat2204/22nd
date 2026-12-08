//! The Settings window's navigation model: the pages in list order, the page history and the
//! search that jumps between pages, and the left column's daemon row. No drawing: the egui
//! window and the gpui one both build on it.

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;

use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::{contrast, dim_toward, t, Theme};
use twenty2nd_design::Rgba;

use crate::accounts::screen::LABELS as ACCOUNTS_LABELS;
use crate::commands::{hint, view_hint, Command, Platform, ViewKey};
use crate::prefs::update_check::{UpdateState, RUNNING};
use crate::workspace::snapshot::tilde;

/// The Settings window's size, and the least size it may be made (both frontends).
pub const WINDOW_SIZE: (f32, f32) = (860.0, 620.0);
pub const MIN_SIZE: (f32, f32) = (640.0, 420.0);

/// Themes page rows (also the page's own section titles).
pub const THEMES_DARK: &str = "Dark mode";
pub const THEMES_LIGHT: &str = "Light mode";
pub const THEMES_IMPORT: &str = "Import a Ghostty or iTerm theme";

/// Every row label the Themes page draws (the search index).
pub const THEMES_LABELS: &[&str] = &[THEMES_DARK, THEMES_LIGHT, THEMES_IMPORT];

/// Every row label the Notifications page draws (the search index).
pub const NOTIFICATIONS_LABELS: &[&str] = &["Notifications", "Claude", "Codex"];

// Setting row labels other code names too (the full palette's setting actions).
pub const UPDATE_CHANNEL: &str = "Update channel";
pub const CHECK_FOR_UPDATES: &str = "Check for updates automatically";
pub const APP_ICON: &str = "App icon";
pub const REOPEN_ON_LAUNCH: &str = "Reopen tabs and panes on launch";
pub const INTERFACE_STYLE: &str = "Interface style";
pub const COLOUR_SCHEME: &str = "Colour scheme";
pub const TINT_WITH_THEME: &str = "Tint with theme";
pub const UI_TEXT_SIZE: &str = "UI text size";
pub const TAB_BAR_POSITION: &str = "Tab bar position";
pub const TAB_BAR_BEHAVIOUR: &str = "Tab bar behaviour";
pub const STATUS_ON_TABS: &str = "Status on tabs";
pub const COLOURED_TAB_ICONS: &str = "Coloured tab icons";
pub const PANE_STYLE: &str = "Pane style";
pub const PANE_HEADER: &str = "Pane header";
pub const ACTIVE_PANE_OUTLINE: &str = "Active pane outline";
pub const IMPROVE_TEXT_CONTRAST: &str = "Improve text contrast";
pub const CURSOR_STYLE: &str = "Cursor style";
pub const CURSOR_BLINK: &str = "Blink";

pub const GENERAL_LABELS: &[&str] = &[
    "Updates",
    UPDATE_CHANNEL,
    CHECK_FOR_UPDATES,
    APP_ICON,
    REOPEN_ON_LAUNCH,
    "Keep the computer awake while agents run",
    "Data folder",
];

pub const INTERFACE_LABELS: &[&str] = &[
    INTERFACE_STYLE,
    COLOUR_SCHEME,
    TINT_WITH_THEME,
    UI_TEXT_SIZE,
    TAB_BAR_POSITION,
    TAB_BAR_BEHAVIOUR,
    STATUS_ON_TABS,
    COLOURED_TAB_ICONS,
    PANE_STYLE,
    PANE_HEADER,
    ACTIVE_PANE_OUTLINE,
    "Inactive pane dimming",
];

pub const TERMINAL_LABELS: &[&str] = &[
    "Font size",
    IMPROVE_TEXT_CONTRAST,
    "Font",
    "Cursor preview",
    CURSOR_STYLE,
    CURSOR_BLINK,
];

pub const SHORTCUTS_LABELS: &[&str] = &[
    "New terminal tab",
    "Close tab",
    "Close pane",
    "Next tab",
    "Previous tab",
    "Go to tab 1 to 9",
    "Split pane right",
    "Split pane down",
    "Focus next pane",
    "Focus previous pane",
    "Zoom pane",
    "Split group right",
    "Split group down",
    "Focus next group",
    "Focus previous group",
    "Next worktree",
    "Previous worktree",
    "New worktree",
    "Add repo",
    "Show or hide changes",
    "Show or hide sidebar",
    "Open launcher",
    "New Claude tab",
    "New Codex tab",
    "Open settings",
    "Bigger terminal text",
    "Smaller terminal text",
    "Find",
    "Find next",
    "Find previous",
    "Copy selection",
];

// ----- Page helpers both frontends draw from -----

/// What a Shortcuts page row's keys are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutKeys {
    Command(Command),
    View(ViewKey),
    /// The launcher's plain terminal: the launcher's chord, then Enter.
    NewTab,
    /// Tabs 1 to 9.
    SelectTab,
}

/// One Shortcuts card: its title and rows.
pub type ShortcutGroup = (&'static str, &'static [(&'static str, ShortcutKeys)]);

/// The Shortcuts page, in order. A command the launcher lists keeps the launcher's label.
pub const SHORTCUT_GROUPS: &[ShortcutGroup] = &[
    (
        "Tabs and panes",
        &[
            ("New terminal tab", ShortcutKeys::NewTab),
            ("Close tab", ShortcutKeys::Command(Command::CloseTab)),
            ("Close pane", ShortcutKeys::Command(Command::ClosePane)),
            ("Next tab", ShortcutKeys::Command(Command::NextTab)),
            ("Previous tab", ShortcutKeys::Command(Command::PrevTab)),
            ("Go to tab 1 to 9", ShortcutKeys::SelectTab),
            (
                "Split pane right",
                ShortcutKeys::Command(Command::SplitRight),
            ),
            ("Split pane down", ShortcutKeys::Command(Command::SplitDown)),
            (
                "Focus next pane",
                ShortcutKeys::Command(Command::FocusNextPane),
            ),
            (
                "Focus previous pane",
                ShortcutKeys::Command(Command::FocusPrevPane),
            ),
            ("Zoom pane", ShortcutKeys::Command(Command::ZoomPane)),
            (
                "Split group right",
                ShortcutKeys::Command(Command::SplitGroupRight),
            ),
            (
                "Split group down",
                ShortcutKeys::Command(Command::SplitGroupDown),
            ),
            (
                "Focus next group",
                ShortcutKeys::Command(Command::FocusNextGroup),
            ),
            (
                "Focus previous group",
                ShortcutKeys::Command(Command::FocusPrevGroup),
            ),
        ],
    ),
    (
        "Worktrees",
        &[
            (
                "Next worktree",
                ShortcutKeys::Command(Command::NextWorktree),
            ),
            (
                "Previous worktree",
                ShortcutKeys::Command(Command::PrevWorktree),
            ),
            ("New worktree", ShortcutKeys::Command(Command::NewWorktree)),
            ("Add repo", ShortcutKeys::Command(Command::AddRepo)),
            (
                "Show or hide changes",
                ShortcutKeys::Command(Command::ToggleChanges),
            ),
            (
                "Show or hide sidebar",
                ShortcutKeys::Command(Command::ToggleSidebar),
            ),
        ],
    ),
    (
        "Agents and tools",
        &[
            (
                "Open launcher",
                ShortcutKeys::Command(Command::OpenLauncher),
            ),
            (
                "New Claude tab",
                ShortcutKeys::Command(Command::NewClaudeTab),
            ),
            ("New Codex tab", ShortcutKeys::Command(Command::NewCodexTab)),
            (
                "Open settings",
                ShortcutKeys::Command(Command::OpenSettings),
            ),
        ],
    ),
    (
        "Terminal",
        &[
            (
                "Bigger terminal text",
                ShortcutKeys::Command(Command::TermFontBigger),
            ),
            (
                "Smaller terminal text",
                ShortcutKeys::Command(Command::TermFontSmaller),
            ),
            ("Find", ShortcutKeys::View(ViewKey::Find)),
            ("Find next", ShortcutKeys::View(ViewKey::FindNext)),
            ("Find previous", ShortcutKeys::View(ViewKey::FindPrev)),
            ("Copy selection", ShortcutKeys::View(ViewKey::CopySelection)),
        ],
    ),
];

/// The keys shown for `keys` on `p`.
pub fn shortcut_keys_text(p: Platform, keys: ShortcutKeys) -> String {
    match keys {
        ShortcutKeys::Command(c) => hint(p, c).to_owned(),
        ShortcutKeys::View(v) => view_hint(p, v).to_owned(),
        ShortcutKeys::NewTab => match p {
            Platform::Mac => format!("{} then ↩", hint(p, Command::OpenLauncher)),
            Platform::Windows => format!("{} then Enter", hint(p, Command::OpenLauncher)),
        },
        ShortcutKeys::SelectTab => match p {
            Platform::Mac => "⌘1 to ⌘9".to_owned(),
            Platform::Windows => "Ctrl+Alt+1 to 9".to_owned(),
        },
    }
}

/// The Terminal page's font sizes, in points.
pub const FONT_SIZES: [f32; 11] = [
    11.0, 12.0, 13.0, 13.5, 14.0, 15.0, 16.0, 18.0, 20.0, 22.0, 24.0,
];

/// The sub line under "Font size": the platform's keys.
pub fn font_hint(platform: Platform) -> &'static str {
    match platform {
        Platform::Mac => "⌘+ / ⌘− change it",
        Platform::Windows => "Ctrl+= / Ctrl+− change it",
    }
}

/// The font dropdown's entries: the list, plus the current size when ⌘+/⌘− left it between.
pub fn font_size_options(current: f32) -> Vec<(f32, String)> {
    let mut sizes = FONT_SIZES.to_vec();
    if !sizes.contains(&current) {
        sizes.push(current);
        sizes.sort_by(f32::total_cmp);
    }
    sizes.into_iter().map(|v| (v, v.to_string())).collect()
}

/// The dimming levels offered, in percent (`Default` and `Off` are added around them).
pub const DIM_LEVELS: [u8; 7] = [30, 40, 50, 60, 70, 80, 90];

/// The dimming percentages that keep inactive text at 4.5:1 in `th` (R6).
pub fn readable_dim_levels(th: &Theme) -> Vec<u8> {
    DIM_LEVELS
        .into_iter()
        .filter(|&p| {
            let text = dim_toward(th.term_fg, th.pane_inactive, f32::from(p) / 100.0);
            contrast(text, th.pane_inactive) >= 4.5
        })
        .collect()
}

/// The dimming dropdown's entries: `Default` (None), the readable levels, `Off` (100). A
/// stored level that is not offered (another theme, a hand edit) shows as its own entry.
pub fn dimming_options(current: Option<u8>, th: &Theme) -> Vec<(Option<u8>, String)> {
    let mut levels = readable_dim_levels(th);
    if let Some(p) = current.filter(|p| *p != 100 && !levels.contains(p)) {
        levels.push(p);
        levels.sort_unstable();
    }
    let mut v = vec![(None, "Default".to_owned())];
    v.extend(levels.into_iter().map(|p| (Some(p), format!("{p} %"))));
    v.push((Some(100), "Off".to_owned()));
    v
}

/// "checked just now", "checked 17m ago", "checked 3h ago", "checked 2d ago" (a clock that
/// went back reads "just now").
pub fn checked_text(at_unix: u64, now_unix: u64) -> String {
    let mins = now_unix.saturating_sub(at_unix) / 60;
    match mins {
        0 => "checked just now".to_owned(),
        1..=59 => format!("checked {mins}m ago"),
        60..=1439 => format!("checked {}h ago", mins / 60),
        _ => format!("checked {}d ago", mins / 1440),
    }
}

/// The General page's update card title and sub line for `state` (`RUNNING` is this build).
pub fn update_card_text(state: &UpdateState, now_unix: u64) -> (String, Option<String>) {
    match state {
        UpdateState::NotChecked => (format!("22nd v{RUNNING}"), Some("Not checked yet".into())),
        UpdateState::Checking => ("Checking for updates…".into(), None),
        UpdateState::UpToDate { at_unix } => (
            "22nd is up to date".into(),
            Some(format!("v{RUNNING} · {}", checked_text(*at_unix, now_unix))),
        ),
        UpdateState::Available { tag, .. } => (
            format!("22nd {tag} is available"),
            Some(format!("You have v{RUNNING}")),
        ),
        UpdateState::Failed { error, at_unix } => (
            "Couldn't check for updates".into(),
            Some(match at_unix {
                Some(at) => format!("{error} · {}", checked_text(*at, now_unix)),
                None => error.to_string(),
            }),
        ),
    }
}

/// The Data folder row's text: `~/…` on the Mac, the plain path on Windows (no `~` form
/// there, and `~/` would mix separators).
pub fn data_folder_text(root: &Path, home: Option<&Path>, platform: Platform) -> String {
    match platform {
        Platform::Mac => tilde(root, home),
        Platform::Windows => root.display().to_string(),
    }
}

/// The program and arguments that open `path` in the file manager.
pub fn reveal_command(path: &Path, p: Platform) -> (String, Vec<OsString>) {
    let arg = vec![path.as_os_str().to_owned()];
    match p {
        Platform::Mac => ("open".to_owned(), arg),
        // explorer.exe sits in the Windows folder, one above System32.
        Platform::Windows => (
            twenty2nd_os::winpath::system32_exe(
                std::env::var("SystemRoot").ok().as_deref(),
                "..\\explorer.exe",
            ),
            arg,
        ),
    }
}

/// Open `path` in Finder / Explorer. Detached; a failure goes to stderr only.
pub fn reveal(path: &Path) {
    let (program, args) = reveal_command(path, Platform::CURRENT);
    match std::process::Command::new(&program)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            // Reaped off the UI thread.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => eprintln!("22nd: could not open {}: {e}", path.display()),
    }
}

/// True when `label` matches the lowercased `query` (an empty query matches everything).
pub fn matches(query: &str, label: &str) -> bool {
    query.is_empty() || label.to_lowercase().contains(query)
}

/// The query as the Settings rows keep it.
pub fn normalize(query: &str) -> String {
    query.trim().to_lowercase()
}

/// One page of the window, in list order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Accounts,
    General,
    Interface,
    Themes,
    Terminal,
    Shortcuts,
    Notifications,
}

impl Page {
    /// List order; groups break after General and after Themes.
    pub const ALL: [Page; 7] = [
        Page::Accounts,
        Page::General,
        Page::Interface,
        Page::Themes,
        Page::Terminal,
        Page::Shortcuts,
        Page::Notifications,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::Accounts => "Accounts",
            Page::General => "General",
            Page::Interface => "Interface",
            Page::Themes => "Themes",
            Page::Terminal => "Terminal",
            Page::Shortcuts => "Shortcuts",
            Page::Notifications => "Notifications",
        }
    }

    /// The page's search index: every row label it draws.
    pub fn labels(self) -> &'static [&'static str] {
        match self {
            Page::Accounts => ACCOUNTS_LABELS,
            Page::General => GENERAL_LABELS,
            Page::Interface => INTERFACE_LABELS,
            Page::Themes => THEMES_LABELS,
            Page::Terminal => TERMINAL_LABELS,
            Page::Shortcuts => SHORTCUTS_LABELS,
            Page::Notifications => NOTIFICATIONS_LABELS,
        }
    }

    /// A gap follows this page in the list.
    pub fn group_break(self) -> bool {
        matches!(self, Page::General | Page::Themes)
    }

    /// Some row label matches the normalised `query`.
    pub fn hit(self, query: &str) -> bool {
        self.labels().iter().any(|l| matches(query, l))
    }
}

/// G4: the Notifications page's state × channel grid (its section title and search label).
pub const PROGRAM_ACTIVITY: &str = "Program activity";
/// G4: the grid's rows, in `StateMatrix` order, and its columns, in `Channels` order (Dock
/// is the badge).
pub const ACTIVITY_STATES: [&str; 4] = ["Working", "Blocked", "Error", "Done"];
pub const ACTIVITY_CHANNELS: [&str; 4] = ["Tab", "Notify", "Dock", "Sound"];
/// G4: which tabs' OSC 9 / 777 notifications show (Notifications page).
pub const TERMINAL_NOTIFICATIONS: &str = "Terminal notifications";
/// G4: how long a closed tab or pane can be reopened (Interface page).
pub const UNDO_CLOSE: &str = "Undo close";

/// G4: the Notifications page's gpui-only rows: the grid (title, states, channels), then the
/// terminal notifications dropdown.
pub const NOTIFICATIONS_EXTRA_LABELS: &[&str] = &[
    PROGRAM_ACTIVITY,
    ACTIVITY_STATES[0],
    ACTIVITY_STATES[1],
    ACTIVITY_STATES[2],
    ACTIVITY_STATES[3],
    ACTIVITY_CHANNELS[0],
    ACTIVITY_CHANNELS[1],
    ACTIVITY_CHANNELS[2],
    ACTIVITY_CHANNELS[3],
    TERMINAL_NOTIFICATIONS,
];
/// F1: rebuilt panes resume their Claude Code / Codex conversation (Interface page).
pub const RESUME_AGENTS: &str = "Resume agents";
/// G8: a split or a close evens the tab's panes, keeping dragged dividers (Interface page,
/// Rex's Interface > Splits & Focus).
pub const AUTOBALANCE_SPLITS: &str = "Autobalance splits";
/// G4: the Interface page's gpui-only rows (and F1's, G8's).
pub const INTERFACE_EXTRA_LABELS: &[&str] = &[UNDO_CLOSE, RESUME_AGENTS, AUTOBALANCE_SPLITS];
/// Copy a finished mouse selection (Terminal page, Rex's Terminal > Selection).
pub const COPY_ON_SELECTION: &str = "Copy on selection";
/// G3: what ⌘-click on a `file://` or `mailto:` link does (Terminal page, Rex's Terminal >
/// Links).
pub const LINKS_OPEN_APPS: &str = "Links that open apps";
/// The Terminal page's gpui-only rows.
pub const TERMINAL_EXTRA_LABELS: &[&str] = &[COPY_ON_SELECTION, LINKS_OPEN_APPS];

/// The Undo close steps the dropdown offers (seconds; 0 is off).
pub const UNDO_CLOSE_STEPS: [u32; 5] = [0, 10, 30, 60, 300];

/// The Undo close dropdown's entries: the steps, plus `current` as its own entry when it is
/// not one of them (a hand edit), as the quota warning dropdown does.
pub fn undo_close_options(current: u32) -> Vec<(u32, String)> {
    let mut secs = UNDO_CLOSE_STEPS.to_vec();
    if !secs.contains(&current) {
        secs.push(current);
        secs.sort_unstable();
    }
    secs.into_iter()
        .map(|s| {
            let text = match s {
                0 => "Off".to_owned(),
                s if s % 60 == 0 => format!("{} min", s / 60),
                s => format!("{s} s"),
            };
            (s, text)
        })
        .collect()
}

/// Row labels only the gpui Settings window draws on `page` (the Rex-adopt rows: program
/// activity, terminal notifications, Undo Close); its search uses [`Page::labels`] plus
/// these ([`hit_with_extra`]). The egui window searches `labels` alone.
pub fn extra_labels(page: Page) -> &'static [&'static str] {
    match page {
        // G4: the activity grid and terminal notifications; Undo close.
        Page::Notifications => NOTIFICATIONS_EXTRA_LABELS,
        Page::Interface => INTERFACE_EXTRA_LABELS,
        // G9: each tool's "Status hooks" row and Codex's hook opt-in.
        Page::Accounts => crate::accounts::screen::HOOK_LABELS,
        // Copy on selection; links that open apps (G3).
        Page::Terminal => TERMINAL_EXTRA_LABELS,
        Page::General | Page::Themes | Page::Shortcuts => &[],
    }
}

/// The gpui window's search: some row label of `page`, its [`extra_labels`] included, matches
/// the normalised `query`.
pub fn hit_with_extra(page: Page, query: &str) -> bool {
    page.hit(query) || extra_labels(page).iter().any(|l| matches(query, l))
}

/// Where the terminals live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DaemonState {
    /// A daemon the app is connected to.
    Running,
    /// In the app's own process (`--in-process`, Windows today).
    InProcess,
    /// The daemon's epoch is unknown: reconnecting.
    Reconnecting,
}

/// The left column's daemon row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DaemonRow {
    pub state: DaemonState,
    pub terminals: usize,
}

impl DaemonRow {
    /// "Running · 3 terminals", "In-app · 3 terminals" or "Reconnecting…".
    pub fn text(&self) -> String {
        let n = match self.terminals {
            1 => "1 terminal".to_owned(),
            n => format!("{n} terminals"),
        };
        match self.state {
            DaemonState::Running => format!("Running · {n}"),
            DaemonState::InProcess => format!("In-app · {n}"),
            DaemonState::Reconnecting => "Reconnecting…".to_owned(),
        }
    }

    /// The avatar's fill, from the current theme.
    pub fn color(&self) -> Rgba {
        match self.state {
            DaemonState::Running => t().running,
            DaemonState::InProcess => t().dim,
            DaemonState::Reconnecting => t().waiting,
        }
    }

    pub fn icon(&self) -> Icon {
        match self.state {
            DaemonState::Running => Icon::Activity,
            DaemonState::InProcess => Icon::SquareTerminal,
            DaemonState::Reconnecting => Icon::Unplug,
        }
    }
}

/// The page history and the search; kept while the window is closed (it reopens on the
/// page it showed), the search cleared on close. Both windows use it: `default` (egui)
/// searches [`Page::labels`]; [`Nav::with_extra_labels`] (gpui) adds [`extra_labels`].
#[derive(Debug)]
pub struct Nav {
    history: Vec<Page>,
    at: usize,
    /// The search as typed.
    query: String,
    /// The search covers [`extra_labels`] too (the gpui window's rows).
    extra: bool,
}

impl Default for Nav {
    fn default() -> Self {
        Nav {
            history: vec![Page::Accounts],
            at: 0,
            query: String::new(),
            extra: false,
        }
    }
}

impl Nav {
    /// The gpui window's nav: its search also finds the rows only gpui draws.
    pub fn with_extra_labels() -> Nav {
        Nav {
            extra: true,
            ..Nav::default()
        }
    }

    /// Some row of `page` this nav searches matches the normalised `query`.
    fn hit(&self, page: Page, query: &str) -> bool {
        if self.extra {
            hit_with_extra(page, query)
        } else {
            page.hit(query)
        }
    }

    pub fn page(&self) -> Page {
        self.history[self.at]
    }

    /// Show `page`, dropping the forward history (as a browser does).
    pub fn go(&mut self, page: Page) {
        if page == self.page() {
            return;
        }
        self.history.truncate(self.at + 1);
        self.history.push(page);
        self.at += 1;
    }

    pub fn back(&mut self) {
        self.at = self.at.saturating_sub(1);
    }

    pub fn forward(&mut self) {
        if self.at + 1 < self.history.len() {
            self.at += 1;
        }
    }

    pub fn can_back(&self) -> bool {
        self.at > 0
    }

    pub fn can_forward(&self) -> bool {
        self.at + 1 < self.history.len()
    }

    /// The search as typed.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Set the search; when the shown page has no hit, open the first page that has one.
    pub fn set_query(&mut self, q: &str) {
        self.query = q.to_owned();
        let query = normalize(q);
        if query.is_empty() || self.hit(self.page(), &query) {
            return;
        }
        if let Some(first) = Page::ALL.into_iter().find(|p| self.hit(*p, &query)) {
            self.go(first);
        }
    }

    /// Each page in list order with whether the search has a hit on it (all, with no search).
    pub fn hits(&self) -> Vec<(Page, bool)> {
        let q = normalize(&self.query);
        Page::ALL
            .into_iter()
            .map(|p| (p, self.hit(p, &q)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_back_forward_follow_history() {
        let mut nav = Nav::default();
        assert_eq!(nav.page(), Page::Accounts, "the first page");
        assert!(!nav.can_back() && !nav.can_forward());
        nav.go(Page::General);
        nav.go(Page::Terminal);
        assert_eq!(nav.page(), Page::Terminal);
        nav.back();
        assert_eq!(nav.page(), Page::General);
        nav.back();
        nav.back();
        assert_eq!(nav.page(), Page::Accounts, "stops at the start");
        assert!(!nav.can_back() && nav.can_forward());
        nav.forward();
        nav.forward();
        nav.forward();
        assert_eq!(nav.page(), Page::Terminal, "stops at the end");
        assert!(nav.can_back() && !nav.can_forward());
        nav.back();
        nav.go(Page::Shortcuts);
        nav.forward();
        assert_eq!(
            nav.page(),
            Page::Shortcuts,
            "a new page drops the forward history"
        );
        nav.back();
        assert_eq!(nav.page(), Page::General);
        nav.go(Page::General);
        assert!(nav.can_forward(), "going to the shown page changes nothing");
    }

    /// "outline" is a row of the Interface page, and nowhere earlier in the list.
    #[test]
    fn nav_query_jumps_to_first_hit() {
        let mut nav = Nav::default();
        nav.set_query("outline");
        assert_eq!(nav.page(), Page::Interface);
        assert_eq!(nav.query(), "outline");
        let hits = nav.hits();
        assert_eq!(hits.len(), Page::ALL.len());
        assert_eq!(
            hits.iter()
                .filter(|(_, h)| *h)
                .map(|(p, _)| *p)
                .collect::<Vec<_>>(),
            [Page::Interface]
        );
        // The shown page keeps the view while it still has a hit.
        nav.set_query("tab");
        assert_eq!(nav.page(), Page::Interface);
        // "Import" is a row of the Themes page only.
        let mut nav = Nav::default();
        nav.set_query("Import");
        assert_eq!(nav.page(), Page::Themes);
        // No search: every page is a hit.
        nav.set_query("");
        assert!(nav.hits().iter().all(|(_, h)| *h));
    }

    /// Review Focus 5.
    #[test]
    fn nav_no_hit_keeps_page() {
        for q in ["zzz", "Cỡ chữ", "🙂"] {
            let mut nav = Nav::default();
            nav.go(Page::Shortcuts);
            nav.set_query(q);
            assert_eq!(nav.page(), Page::Shortcuts, "{q}");
            assert!(nav.hits().iter().all(|(_, h)| !*h), "{q}");
            nav.set_query("");
            assert_eq!(nav.page(), Page::Shortcuts, "{q}");
        }
    }

    #[test]
    fn pages_in_list_order_with_group_breaks() {
        let breaks: Vec<Page> = Page::ALL.into_iter().filter(|p| p.group_break()).collect();
        assert_eq!(breaks, [Page::General, Page::Themes]);
        assert_eq!(Page::ALL[0].title(), "Accounts");
        assert_eq!(Page::ALL[6].title(), "Notifications");
    }

    // ----- Moved from egui's settings_window/{shortcuts, interface, general}.rs -----

    #[test]
    fn labels_are_the_groups_rows() {
        let rows: Vec<&str> = SHORTCUT_GROUPS
            .iter()
            .flat_map(|(_, e)| e.iter().map(|(l, _)| *l))
            .collect();
        assert_eq!(rows, SHORTCUTS_LABELS);
    }

    #[test]
    fn every_row_has_keys_on_both_platforms() {
        for p in [Platform::Mac, Platform::Windows] {
            for (_, entries) in SHORTCUT_GROUPS {
                for (label, keys) in *entries {
                    assert!(!shortcut_keys_text(p, *keys).is_empty(), "{p:?} {label}");
                }
            }
        }
        assert_eq!(
            shortcut_keys_text(Platform::Mac, ShortcutKeys::NewTab),
            "⌘T then ↩"
        );
        assert_eq!(
            shortcut_keys_text(Platform::Windows, ShortcutKeys::View(ViewKey::Find)),
            "Ctrl+Shift+F"
        );
    }

    /// A command the launcher lists has the launcher's label here.
    #[test]
    fn listed_commands_keep_their_labels() {
        for &(c, label) in crate::commands::LISTED {
            let here = SHORTCUT_GROUPS
                .iter()
                .flat_map(|(_, e)| e.iter())
                .find(|(_, k)| {
                    matches!((k, c), (ShortcutKeys::Command(x), _) if *x == c)
                        || matches!((k, c), (ShortcutKeys::NewTab, Command::NewTab))
                });
            let (l, _) = here.unwrap_or_else(|| panic!("{c:?} is not on the page"));
            assert_eq!(*l, label, "{c:?}");
        }
    }

    /// No level offered may make inactive text fail 4.5:1 in the theme; a stored level
    /// outside the list still shows.
    #[test]
    fn dimming_levels_stay_readable() {
        use twenty2nd_design::theme::{dark, light};
        for th in [dark(), light()] {
            for p in DIM_LEVELS {
                let text = dim_toward(th.term_fg, th.pane_inactive, f32::from(p) / 100.0);
                let ok = contrast(text, th.pane_inactive) >= 4.5;
                if !ok {
                    assert!(p < 100, "{} {p}", th.name);
                }
            }
            assert!(
                contrast(
                    dim_toward(th.term_fg, th.pane_inactive, 1.0),
                    th.pane_inactive
                ) >= 4.5
            );
            for (v, _) in &dimming_options(None, th) {
                if let Some(p) = v {
                    let text = dim_toward(th.term_fg, th.pane_inactive, f32::from(*p) / 100.0);
                    assert!(contrast(text, th.pane_inactive) >= 4.5, "{} {p}", th.name);
                }
            }
            let stored = dimming_options(Some(30), th);
            assert!(stored.iter().any(|(v, _)| *v == Some(30)));
        }
    }

    /// Review A10: the Mac shows `~/…`; Windows shows the path as is (a `~/` prefix there
    /// would mix separators and is not a Windows form).
    #[test]
    fn data_folder_text_per_platform() {
        let root = Path::new("/home/me/data/22nd");
        let home = Some(Path::new("/home/me"));
        assert_eq!(data_folder_text(root, home, Platform::Mac), "~/data/22nd");
        assert_eq!(
            data_folder_text(root, home, Platform::Windows),
            root.display().to_string()
        );
    }

    #[test]
    fn reveal_command_per_platform() {
        let p = Path::new("/data/22nd");
        let (prog, args) = reveal_command(p, Platform::Mac);
        assert_eq!(prog, "open");
        assert_eq!(args, [OsString::from("/data/22nd")]);
        let (prog, args) = reveal_command(p, Platform::Windows);
        assert!(
            // `%SystemRoot%` may be `C:\\WINDOWS` (review A7).
            prog.to_lowercase().ends_with("\\explorer.exe")
                && prog.to_lowercase().contains("windows"),
            "{prog}"
        );
        assert_eq!(args, [OsString::from("/data/22nd")]);
    }

    #[test]
    fn window_is_860_by_620_at_least_640_by_420() {
        assert_eq!(WINDOW_SIZE, (860.0, 620.0));
        assert_eq!(MIN_SIZE, (640.0, 420.0));
    }

    #[test]
    fn daemon_row_text() {
        let row = |state, terminals| DaemonRow { state, terminals };
        assert_eq!(row(DaemonState::Running, 1).text(), "Running · 1 terminal");
        assert_eq!(
            row(DaemonState::InProcess, 3).text(),
            "In-app · 3 terminals"
        );
        assert_eq!(row(DaemonState::Reconnecting, 3).text(), "Reconnecting…");
    }

    // ----- G4: the gpui-only rows (program activity, terminal notifications, Undo Close) -----

    /// egui's search index is what it was before Rex adopt: the new rows are `extra_labels`.
    #[test]
    fn egui_labels_unchanged() {
        let today: [(Page, &[&str]); 7] = [
            (
                Page::Accounts,
                &[
                    "Claude",
                    "Codex",
                    "MCP servers",
                    "Add account",
                    "In progress",
                    "Login failed",
                    "Accounts unavailable",
                    "No tools found",
                    "Show quota in status bar",
                    "Quota warning level",
                    "Usage quota",
                    "Read Claude token from Keychain",
                    "Quota",
                ],
            ),
            (
                Page::General,
                &[
                    "Updates",
                    "Update channel",
                    "Check for updates automatically",
                    "App icon",
                    "Reopen tabs and panes on launch",
                    "Keep the computer awake while agents run",
                    "Data folder",
                ],
            ),
            (
                Page::Interface,
                &[
                    "Interface style",
                    "Colour scheme",
                    "Tint with theme",
                    "UI text size",
                    "Tab bar position",
                    "Tab bar behaviour",
                    "Status on tabs",
                    "Coloured tab icons",
                    "Pane style",
                    "Pane header",
                    "Active pane outline",
                    "Inactive pane dimming",
                ],
            ),
            (
                Page::Themes,
                &["Dark mode", "Light mode", "Import a Ghostty or iTerm theme"],
            ),
            (
                Page::Terminal,
                &[
                    "Font size",
                    "Improve text contrast",
                    "Font",
                    "Cursor preview",
                    "Cursor style",
                    "Blink",
                ],
            ),
            (Page::Shortcuts, SHORTCUTS_LABELS),
            (Page::Notifications, &["Notifications", "Claude", "Codex"]),
        ];
        for (page, labels) in today {
            assert_eq!(page.labels(), labels, "{page:?}");
        }
        assert_eq!(SHORTCUTS_LABELS.len(), 31);
        // egui's search never sees the gpui rows.
        for q in [
            "program activity",
            "terminal notifications",
            "undo close",
            "sound",
        ] {
            assert!(Page::ALL.iter().all(|p| !p.hit(q)), "{q}");
        }
    }

    #[test]
    fn extra_labels_are_the_gpui_rows() {
        assert_eq!(
            extra_labels(Page::Notifications),
            [
                PROGRAM_ACTIVITY,
                "Working",
                "Blocked",
                "Error",
                "Done",
                "Tab",
                "Notify",
                "Dock",
                "Sound",
                TERMINAL_NOTIFICATIONS,
            ]
        );
        assert_eq!(
            extra_labels(Page::Interface),
            [UNDO_CLOSE, RESUME_AGENTS, AUTOBALANCE_SPLITS]
        );
        assert_eq!(RESUME_AGENTS, "Resume agents");
        assert_eq!(
            extra_labels(Page::Terminal),
            [COPY_ON_SELECTION, LINKS_OPEN_APPS]
        );
        assert_eq!(LINKS_OPEN_APPS, "Links that open apps");
        assert_eq!(AUTOBALANCE_SPLITS, "Autobalance splits");
        assert_eq!(COPY_ON_SELECTION, "Copy on selection");
        assert_eq!(PROGRAM_ACTIVITY, "Program activity");
        assert_eq!(TERMINAL_NOTIFICATIONS, "Terminal notifications");
        assert_eq!(UNDO_CLOSE, "Undo close");
        // Nothing a page already searches.
        for p in Page::ALL {
            for l in extra_labels(p) {
                assert!(!p.labels().contains(l), "{p:?} {l:?}");
            }
        }
    }

    /// The gpui nav searches `labels` plus `extra_labels`.
    #[test]
    fn nav_search_finds_the_gpui_rows() {
        for (q, want) in [
            ("program activity", Page::Notifications),
            ("Terminal notif", Page::Notifications),
            ("sound", Page::Notifications),
            ("blocked", Page::Notifications),
            ("undo", Page::Interface),
            ("copy on sel", Page::Terminal),
            ("links that open", Page::Terminal),
            ("resume ag", Page::Interface),
        ] {
            let mut nav = Nav::with_extra_labels();
            nav.set_query(q);
            assert_eq!(nav.page(), want, "{q}");
            let hits: Vec<Page> = nav
                .hits()
                .into_iter()
                .filter(|(_, h)| *h)
                .map(|(p, _)| p)
                .collect();
            assert_eq!(hits, [want], "{q}");
        }
        assert!(hit_with_extra(Page::Interface, "undo close"));
        assert!(!Page::Interface.hit("undo close"));
    }

    /// egui's nav (`default`) never jumps to a page for a row only gpui draws.
    #[test]
    fn egui_nav_ignores_the_gpui_rows() {
        for q in [
            "undo",
            "sound",
            "blocked",
            "program activity",
            "terminal notif",
            "copy on sel",
            "resume ag",
        ] {
            let mut nav = Nav::default();
            nav.set_query(q);
            assert_eq!(nav.page(), Page::Accounts, "{q}");
            assert!(nav.hits().iter().all(|(_, h)| !*h), "{q}");
        }
    }

    #[test]
    fn undo_close_options_offer_the_steps_and_a_hand_edit() {
        let steps = [
            (0, "Off"),
            (10, "10 s"),
            (30, "30 s"),
            (60, "1 min"),
            (300, "5 min"),
        ];
        let want: Vec<(u32, String)> = steps.iter().map(|(v, s)| (*v, (*s).to_owned())).collect();
        assert_eq!(undo_close_options(30), want);
        assert_eq!(undo_close_options(0), want);
        let with = |v: u32, s: &str| {
            let mut w = want.clone();
            w.push((v, s.to_owned()));
            w.sort_by_key(|(v, _)| *v);
            w
        };
        assert_eq!(undo_close_options(45), with(45, "45 s"));
        assert_eq!(undo_close_options(600), with(600, "10 min"));
        assert_eq!(undo_close_options(90), with(90, "90 s"));
    }
}

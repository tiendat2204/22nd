//! The Settings window's navigation model: the pages in list order, the page history and the
//! search that jumps between pages, and the left column's daemon row. No drawing: the egui
//! window and the gpui one both build on it.

use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::t;
use twenty2nd_design::Rgba;

use crate::accounts::screen::LABELS as ACCOUNTS_LABELS;

/// Themes page rows (also the page's own section titles).
pub const THEMES_DARK: &str = "Dark mode";
pub const THEMES_LIGHT: &str = "Light mode";
pub const THEMES_IMPORT: &str = "Import a Ghostty or iTerm theme";

/// Every row label the Themes page draws (the search index).
pub const THEMES_LABELS: &[&str] = &[THEMES_DARK, THEMES_LIGHT, THEMES_IMPORT];

/// Every row label the Notifications page draws (the search index).
pub const NOTIFICATIONS_LABELS: &[&str] = &["Notifications", "Claude", "Codex"];

pub const GENERAL_LABELS: &[&str] = &[
    "Updates",
    "Update channel",
    "Check for updates automatically",
    "App icon",
    "Reopen tabs and panes on launch",
    "Keep the computer awake while agents run",
    "Data folder",
];

pub const INTERFACE_LABELS: &[&str] = &[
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
];

pub const TERMINAL_LABELS: &[&str] = &[
    "Font size",
    "Improve text contrast",
    "Font",
    "Cursor preview",
    "Cursor style",
    "Blink",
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
/// page it showed), the search cleared on close.
#[derive(Debug)]
pub struct Nav {
    history: Vec<Page>,
    at: usize,
    /// The search as typed.
    query: String,
}

impl Default for Nav {
    fn default() -> Self {
        Nav {
            history: vec![Page::Accounts],
            at: 0,
            query: String::new(),
        }
    }
}

impl Nav {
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
        if query.is_empty() || self.page().hit(&query) {
            return;
        }
        if let Some(first) = Page::ALL.into_iter().find(|p| p.hit(&query)) {
            self.go(first);
        }
    }

    /// Each page in list order with whether the search has a hit on it (all, with no search).
    pub fn hits(&self) -> Vec<(Page, bool)> {
        let q = normalize(&self.query);
        Page::ALL.into_iter().map(|p| (p, p.hit(&q))).collect()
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
}

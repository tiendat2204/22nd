//! The Settings Accounts page model (spec section 7, mockup `#p-accounts`): what one pass of
//! the page reads ([`ScreenModel`]) and what the owner can ask for on it ([`ScreenEvent`]),
//! plus its fixed copy and the quota options. Frontends draw the page; the panel runs the
//! events (nothing here calls `AccountsHome` or the usage service). Never reads credentials.

use std::time::SystemTime;

use twenty2nd_accounts::{Account, Tool};
use twenty2nd_usage::{ServiceConfig, UsageEntry};

use crate::accounts::view::{AccountAction, ToolState};

/// The note under the Keychain switch (spec, "Quota Claude").
pub const KEYCHAIN_NOTE: &str = "Reads each Claude account's token from the macOS Keychain only to fetch usage. Never stored or sent elsewhere. If macOS asks, choose Allow — not Always Allow.";

/// Shown in the Claude card: MCP servers live in the system account.
pub const MCP_NOTE: &str =
    "MCP servers: add them with the system account; 22nd copies them to every account.";

/// The system login's name in an account block (and the picker).
pub const SYSTEM_LOGIN: &str = "System (your login)";

/// The add band's prompt line.
pub const ADD_PROMPT: &str = "A label for the new account";

/// Why a block shows dashes when there is no usage service.
pub const QUOTA_UNAVAILABLE: &str = "usage quota is not available";

/// The "No tools found" row's note.
pub const NO_TOOLS_NOTE: &str = "No Claude or Codex found on this machine.";

/// The "Quota warning level" row's note.
pub const WARNING_LEVEL_NOTE: &str = "Yellow dot on ⚙";

/// The "Usage quota" switch's note.
pub const USAGE_QUOTA_NOTE: &str = "Shows how much of each account's 5h / weekly limit is used.";

/// A tool's section title (and its account blocks' search label).
pub fn tool_title(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => "Claude",
        Tool::Codex => "Codex",
    }
}

/// The log-out band's first line.
pub fn log_out_message(account: &Account) -> String {
    format!("Signs {} out of {}.", account.label, account.tool.name())
}

/// Every row label the page draws (the Settings search index).
pub const LABELS: &[&str] = &[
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
];

/// The gpui Accounts page's agent hook rows (Rex adopt G9): each tool's "Status hooks" row and
/// Codex's opt-in, listed by `settings_nav::extra_labels` (egui draws none of them).
pub const HOOK_LABELS: &[&str] = &[
    "Claude status hooks",
    "Codex status hooks",
    "Send Codex turns to 22nd",
];

/// The warning levels the dropdown offers.
pub const WARNING_LEVELS: [u8; 4] = [60, 70, 80, 90];

/// The warning dropdown's entries: the offered levels, plus `current` as its own entry when
/// it is not one of them (a hand edit), as Interface's dimming dropdown does.
pub fn warning_options(current: u8) -> Vec<(u8, String)> {
    let mut levels = WARNING_LEVELS.to_vec();
    if !levels.contains(&current) {
        levels.push(current);
        levels.sort_unstable();
    }
    levels.into_iter().map(|p| (p, format!("{p}%"))).collect()
}

/// What the usage service knows, copied out for one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageModel {
    pub entries: Vec<UsageEntry>,
    pub enabled: bool,
    pub claude_keychain: bool,
}

/// The page's own options: two from `settings.json`, and whether the Keychain switch is
/// drawn (macOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaOptions {
    pub show_in_status_bar: bool,
    pub warning_level: u8,
    pub keychain_row: bool,
}

impl Default for QuotaOptions {
    fn default() -> Self {
        QuotaOptions {
            show_in_status_bar: true,
            warning_level: 80,
            keychain_row: true,
        }
    }
}

/// Everything one pass of the page needs.
pub struct ScreenModel<'a> {
    /// Installed tools only.
    pub tools: &'a [ToolState],
    /// `None`: no usage service (quota shows `—`, its switches are not drawn).
    pub usage: Option<&'a UsageModel>,
    /// What runs in the background (`loading accounts…`).
    pub busy: Option<&'a str>,
    /// A notice shown instead of the tools: the setup problem (`accounts unavailable: …`) or,
    /// where accounts are deferred (Windows before W3), the "arrive in W3" notice from
    /// `AccountsPanel::screen_notice`.
    pub banner: Option<&'a str>,
    /// The last thing that went wrong (a login that could not start); sections stay usable.
    pub problem: Option<&'a str>,
    pub now: SystemTime,
    pub options: QuotaOptions,
}

/// What the owner asked for on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenEvent {
    Action(AccountAction),
    /// Open the add band for the tool.
    Add(Tool),
    /// Open the confirm band (the remove itself is an `Action` after the band).
    AskRemove(Account),
    SetEnabled(bool),
    SetClaudeKeychain(bool),
    RefreshQuota,
    /// Settings: "Show quota in status bar".
    ShowQuota(bool),
    /// Settings: "Quota warning level" (percent).
    WarningLevel(u8),
    /// Forget the last login failure (its row and the ⚙ dot).
    DismissProblem,
}

/// "quota refreshes every 15 minutes": today's poll interval of the usage service.
pub fn refresh_note() -> String {
    let mins = ServiceConfig::default()
        .poll_interval
        .as_secs()
        .div_ceil(60);
    match mins {
        1 => "quota refreshes every minute".to_owned(),
        m => format!("quota refreshes every {m} minutes"),
    }
}

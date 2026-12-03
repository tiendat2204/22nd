//! Report types shared by the fetchers, the service and the UI.

use std::time::SystemTime;

use twenty2nd_accounts::{AccountId, Tool};

/// Label of the 5-hour session window.
pub const LABEL_5H: &str = "5h";
/// Label of the weekly window.
pub const LABEL_WEEK: &str = "week";

/// Which login of a tool: the owner's own (`~/.claude` / `~/.codex`) or a 22nd account.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AccountRef {
    System,
    Account(AccountId),
}

/// One (tool, account) pair the service polls.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UsageTarget {
    pub tool: Tool,
    pub account: AccountRef,
}

/// One quota window: `"5h"`, `"week"`, `"month"`, `"<n>h"`/`"<n>d"`, or a model name such as
/// `"Fable"` (Claude per-model weekly limit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub label: String,
    /// Percent used, clamped to 0..=100.
    pub used_pct: u8,
    pub resets_at: Option<SystemTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageStatus {
    Ok,
    /// Fetch failed; the reason is a short fixed phrase (never subprocess output or secrets).
    Unknown(String),
    /// Kill switch off (globally, or the Claude Keychain switch for Claude targets).
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageReport {
    pub tool: Tool,
    pub account: AccountRef,
    /// Empty unless `status` is `Ok`.
    pub windows: Vec<Window>,
    pub fetched_at: SystemTime,
    pub status: UsageStatus,
}

impl UsageReport {
    pub fn ok(target: &UsageTarget, windows: Vec<Window>) -> UsageReport {
        UsageReport::with_status(target, windows, UsageStatus::Ok)
    }

    pub fn unknown(target: &UsageTarget, reason: &str) -> UsageReport {
        UsageReport::with_status(target, Vec::new(), UsageStatus::Unknown(reason.to_owned()))
    }

    pub fn disabled(target: &UsageTarget) -> UsageReport {
        UsageReport::with_status(target, Vec::new(), UsageStatus::Disabled)
    }

    fn with_status(target: &UsageTarget, windows: Vec<Window>, status: UsageStatus) -> UsageReport {
        UsageReport {
            tool: target.tool,
            account: target.account.clone(),
            windows,
            fetched_at: SystemTime::now(),
            status,
        }
    }

    pub fn target(&self) -> UsageTarget {
        UsageTarget {
            tool: self.tool,
            account: self.account.clone(),
        }
    }

    /// The window with this label, if any.
    pub fn window(&self, label: &str) -> Option<&Window> {
        self.windows.iter().find(|w| w.label == label)
    }
}

/// Clamps and rounds a JSON percentage; `None` for non-numbers or non-finite values.
pub(crate) fn pct(v: &serde_json::Value) -> Option<u8> {
    let f = v.as_f64()?;
    if !f.is_finite() {
        return None;
    }
    Some(f.clamp(0.0, 100.0).round() as u8)
}

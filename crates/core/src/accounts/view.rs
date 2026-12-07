//! Per-tool account picker state for the ⚙ popover: pure state plus actions. The view never
//! calls `AccountsHome` (calls can block up to 15 s); it returns `AccountAction`s and the caller
//! runs them on a background job. The picker is rows inline in the popover; add and remove are
//! bands docked at the bottom of the main column (frontends draw both).
//! Statuses and e-mails are shown from memory only and never logged.

use std::collections::HashMap;

use twenty2nd_accounts::store::validate_label;
use twenty2nd_accounts::{Account, AccountError, AccountId, AccountStatus, Selection, Tool};
use twenty2nd_design::theme::t;
use twenty2nd_design::Rgba;

/// What the owner asked for; the caller performs it off the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountAction {
    Select(Tool, Selection),
    Add(Tool, String),
    LogIn(Tool, AccountId),
    Remove(Tool, AccountId),
    Relink(Tool, AccountId, String),
    /// Sign the account out, keep it (Accounts page).
    LogOut(Tool, AccountId),
    /// Fresh quota numbers and login states.
    Refresh,
}

/// Everything the view needs to draw one tool.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolState {
    pub tool: Tool,
    pub accounts: Vec<Account>,
    pub selection: Selection,
    pub statuses: HashMap<AccountId, AccountStatus>,
    pub diverged: HashMap<AccountId, Vec<String>>,
    /// The tool is set up on this machine (its shared folder exists, or it has accounts).
    pub installed: bool,
}

/// A picker row's side padding and height (points); its name starts 22 pt after the padding,
/// past the lead icon.
pub const PICKER_PAD: f32 = 14.0;
pub const PICKER_ROW_H: f32 = 30.0;
pub const PICKER_NAME_X: f32 = PICKER_PAD + 22.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerRow {
    pub text: String,
    pub detail: String,
    pub detail_color: Rgba,
    pub selected: bool,
    pub select: Selection,
}

/// `system` first (detail: the shared dir), then accounts in registry order.
pub fn picker_rows(state: &ToolState) -> Vec<PickerRow> {
    let mut rows = vec![PickerRow {
        text: "system".to_owned(),
        detail: state.tool.shared_display().to_owned(),
        detail_color: t().faint,
        selected: state.selection == Selection::System,
        select: Selection::System,
    }];
    for a in &state.accounts {
        let (detail, detail_color) = state
            .statuses
            .get(&a.id)
            .map_or((String::new(), t().faint), status_text);
        rows.push(PickerRow {
            text: a.label.clone(),
            detail,
            detail_color,
            selected: state.selection == Selection::Account(a.id.clone()),
            select: Selection::Account(a.id.clone()),
        });
    }
    rows
}

pub fn status_text(s: &AccountStatus) -> (String, Rgba) {
    match s {
        AccountStatus::Unknown => (String::new(), t().faint),
        AccountStatus::Checking => ("checking…".to_owned(), t().faint),
        AccountStatus::SignedOut => ("not signed in".to_owned(), t().waiting),
        AccountStatus::SignedIn { email: Some(e), .. } => (format!("signed in · {e}"), t().dim),
        AccountStatus::SignedIn { email: None, .. } => ("signed in".to_owned(), t().dim),
    }
}

pub fn remove_message(account: &Account) -> Vec<String> {
    vec![
        format!(
            "Removes {} ({}) from 22nd and deletes its private folder.",
            account.label,
            account.tool.name()
        ),
        "It is signed out first.".to_owned(),
        format!(
            "Shared config in {} is not touched.",
            account.tool.shared_display()
        ),
    ]
}

/// The second warning line: running agents of the tool whose account is unknown (adopted
/// after a restart) may be using this one.
pub fn unknown_agents_note(tool: Tool, n: usize) -> Option<String> {
    let name = match tool {
        Tool::Claude => "Claude",
        Tool::Codex => "Codex",
    };
    match n {
        0 => None,
        1 => Some(format!("1 running {name} agent may use this account.")),
        n => Some(format!("{n} running {name} agents may use this account.")),
    }
}

/// The warning line of the Remove and Log out bands: running agents use the account.
pub fn running_agents_note(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some("1 running agent was launched with this account and will lose it.".to_owned()),
        n => Some(format!(
            "{n} running agents were launched with this account and will lose it."
        )),
    }
}

pub fn diverged_text(name: &str) -> String {
    format!("{name} is no longer shared (the agent saved its own copy).")
}

/// Label shown in the collapsed tool row.
pub fn selected_label(state: &ToolState) -> String {
    match &state.selection {
        Selection::System => "system".to_owned(),
        Selection::Account(id) => state
            .accounts
            .iter()
            .find(|a| &a.id == id)
            .map_or_else(|| id.to_string(), |a| a.label.clone()),
    }
}

/// The account status badge: signed in, signed out, or unknown (also while checking).
pub fn account_badge(
    status: Option<&AccountStatus>,
) -> twenty2nd_design::status::BadgeKind<'static> {
    use twenty2nd_design::status::BadgeKind;
    match status {
        Some(AccountStatus::SignedIn { .. }) => BadgeKind::SignedIn,
        Some(AccountStatus::SignedOut) => BadgeKind::SignedOut,
        Some(AccountStatus::Checking | AccountStatus::Unknown) | None => BadgeKind::AccountUnknown,
    }
}

/// Display text of a picker row; `system` is the owner's own login.
pub fn row_name(row: &PickerRow) -> String {
    if row.select == Selection::System {
        crate::accounts::screen::SYSTEM_LOGIN.to_owned()
    } else {
        row.text.clone()
    }
}

fn label_error(e: &AccountError) -> String {
    match e {
        AccountError::InvalidLabel(why) => format!("Label is invalid: {why}."),
        other => other.to_string(),
    }
}

/// The add band's state.
pub struct AddDialog {
    pub tool: Tool,
    pub label: String,
    pub error: Option<String>,
    pub fresh: bool,
}

/// The remove (and log out) band's state.
pub struct RemoveDialog {
    pub account: Account,
    /// Focus Cancel on the first frame only, so Tab can still reach Remove.
    pub fresh: bool,
}

impl AddDialog {
    /// The label as the frontend's field holds it (checked by `submit_add`).
    pub fn set_label(&mut self, label: &str) {
        label.clone_into(&mut self.label);
    }

    /// True on the band's first frame only (its field takes the focus then).
    pub fn take_fresh(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }
}

impl RemoveDialog {
    /// True on the band's first frame only (Cancel takes the focus then).
    pub fn take_fresh(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }
}

#[derive(Default)]
pub struct AccountsView {
    open: Option<Tool>,
    add: Option<AddDialog>,
    remove: Option<RemoveDialog>,
    /// Log out, asked first when running agents use the account.
    logout: Option<RemoveDialog>,
    /// Running agents per account they were launched with (set by the view each frame).
    agents: HashMap<(Tool, AccountId), usize>,
    /// Running agents per tool whose account is unknown.
    unknown: HashMap<Tool, usize>,
}

impl AccountsView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn toggle(&mut self, tool: Tool) {
        self.open = if self.open == Some(tool) {
            None
        } else {
            Some(tool)
        };
    }

    pub fn start_add(&mut self, tool: Tool) {
        self.remove = None;
        self.add = Some(AddDialog {
            tool,
            label: String::new(),
            error: None,
            fresh: true,
        });
    }

    /// Validates the label; on success closes the dialog and returns the action.
    pub fn submit_add(&mut self) -> Option<AccountAction> {
        let d = self.add.as_mut()?;
        match validate_label(&d.label) {
            Ok(label) => {
                let tool = d.tool;
                self.add = None;
                Some(AccountAction::Add(tool, label))
            }
            Err(e) => {
                d.error = Some(label_error(&e));
                None
            }
        }
    }

    pub fn set_agents(
        &mut self,
        agents: HashMap<(Tool, AccountId), usize>,
        unknown: HashMap<Tool, usize>,
    ) {
        self.agents = agents;
        self.unknown = unknown;
    }

    /// Running agents of the account's tool whose account is not known.
    pub fn unknown_using(&self, account: &Account) -> usize {
        self.unknown.get(&account.tool).copied().unwrap_or(0)
    }

    /// Agents known to use `account` plus those that might: what Remove and Log out warn of.
    pub fn agents_at_risk(&self, account: &Account) -> usize {
        self.agents_using(account) + self.unknown_using(account)
    }

    /// Running agents launched with `account`.
    pub fn agents_using(&self, account: &Account) -> usize {
        self.agents
            .get(&(account.tool, account.id.clone()))
            .copied()
            .unwrap_or(0)
    }

    pub fn start_log_out(&mut self, account: Account) {
        self.add = None;
        self.remove = None;
        self.logout = Some(RemoveDialog {
            account,
            fresh: true,
        });
    }

    pub fn confirm_log_out(&mut self) -> Option<AccountAction> {
        let a = self.logout.take()?.account;
        Some(AccountAction::LogOut(a.tool, a.id))
    }

    pub fn start_remove(&mut self, account: Account) {
        self.add = None;
        self.logout = None;
        self.remove = Some(RemoveDialog {
            account,
            fresh: true,
        });
    }

    pub fn confirm_remove(&mut self) -> Option<AccountAction> {
        let a = self.remove.take()?.account;
        Some(AccountAction::Remove(a.tool, a.id))
    }

    pub fn cancel(&mut self) {
        self.add = None;
        self.remove = None;
        self.logout = None;
    }

    pub fn has_dialog(&self) -> bool {
        self.add.is_some() || self.remove.is_some() || self.logout.is_some()
    }

    /// The tool's picker is open.
    pub fn is_open(&self, tool: Tool) -> bool {
        self.open == Some(tool)
    }

    /// Close the open picker; `false` when none was open.
    pub fn close_picker(&mut self) -> bool {
        self.open.take().is_some()
    }

    /// The tool whose picker is open.
    pub fn open_tool(&self) -> Option<Tool> {
        self.open
    }

    /// The open add band, for drawing.
    pub fn add_dialog(&mut self) -> Option<&mut AddDialog> {
        self.add.as_mut()
    }

    /// The open remove band, for drawing.
    pub fn remove_dialog(&mut self) -> Option<&mut RemoveDialog> {
        self.remove.as_mut()
    }

    /// The open log-out band, for drawing.
    pub fn logout_dialog(&mut self) -> Option<&mut RemoveDialog> {
        self.logout.as_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_badge_per_status() {
        use twenty2nd_design::status::BadgeKind;
        let signed_in = AccountStatus::SignedIn {
            email: None,
            org: None,
            plan: None,
        };
        assert_eq!(account_badge(Some(&signed_in)), BadgeKind::SignedIn);
        assert_eq!(
            account_badge(Some(&AccountStatus::SignedOut)),
            BadgeKind::SignedOut
        );
        assert_eq!(
            account_badge(Some(&AccountStatus::Checking)),
            BadgeKind::AccountUnknown
        );
        assert_eq!(account_badge(None), BadgeKind::AccountUnknown);
    }

    fn acct(id: &str, label: &str, tool: Tool) -> Account {
        Account {
            id: AccountId::parse(id).unwrap(),
            tool,
            label: label.to_owned(),
            created_unix: 0,
        }
    }

    fn state(tool: Tool, sel: Selection) -> ToolState {
        ToolState {
            tool,
            accounts: vec![acct("a", "A", tool), acct("b", "B", tool)],
            selection: sel,
            statuses: HashMap::new(),
            diverged: HashMap::new(),
            installed: true,
        }
    }

    #[test]
    fn rows_system_first_then_accounts() {
        let st = state(
            Tool::Claude,
            Selection::Account(AccountId::parse("b").unwrap()),
        );
        let rows = picker_rows(&st);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].text, "system");
        assert_eq!(rows[0].detail, "~/.claude");
        assert!(!rows[0].selected && !rows[1].selected && rows[2].selected);
        assert_eq!(rows[1].text, "A");
        assert_eq!(row_name(&rows[0]), "System (your login)");
    }

    #[test]
    fn rows_for_codex_use_codex_dir() {
        let rows = picker_rows(&state(Tool::Codex, Selection::System));
        assert_eq!(rows[0].detail, "~/.codex");
        assert!(rows[0].selected);
    }

    #[test]
    fn status_text_cases() {
        assert_eq!(
            status_text(&AccountStatus::Unknown),
            (String::new(), t().faint)
        );
        assert_eq!(
            status_text(&AccountStatus::Checking),
            ("checking…".into(), t().faint)
        );
        assert_eq!(
            status_text(&AccountStatus::SignedOut),
            ("not signed in".into(), t().waiting)
        );
        let some = AccountStatus::SignedIn {
            email: Some("a@b.c".into()),
            org: None,
            plan: None,
        };
        assert_eq!(status_text(&some), ("signed in · a@b.c".into(), t().dim));
        let none = AccountStatus::SignedIn {
            email: None,
            org: None,
            plan: None,
        };
        assert_eq!(status_text(&none), ("signed in".into(), t().dim));
    }

    #[test]
    fn remove_message_copy() {
        assert_eq!(
            remove_message(&acct("work", "Work", Tool::Claude)),
            vec![
                "Removes Work (claude) from 22nd and deletes its private folder.",
                "It is signed out first.",
                "Shared config in ~/.claude is not touched.",
            ]
        );
    }

    #[test]
    fn diverged_copy() {
        assert_eq!(
            diverged_text("settings.json"),
            "settings.json is no longer shared (the agent saved its own copy)."
        );
    }

    #[test]
    fn add_flow_validates_then_emits_trimmed_label() {
        let mut v = AccountsView::new();
        v.start_add(Tool::Codex);
        assert_eq!(v.submit_add(), None);
        assert!(v.add.as_ref().unwrap().error.is_some());
        v.add.as_mut().unwrap().label = "  Work  ".into();
        assert_eq!(
            v.submit_add(),
            Some(AccountAction::Add(Tool::Codex, "Work".into()))
        );
        assert!(!v.has_dialog());
    }

    /// A frontend whose field owns the text hands the label over, and focuses the band's
    /// first control once.
    #[test]
    fn add_band_takes_its_label_and_is_fresh_once() {
        let mut v = AccountsView::new();
        v.start_add(Tool::Claude);
        let d = v.add_dialog().unwrap();
        assert!(d.take_fresh());
        assert!(!d.take_fresh(), "once");
        d.set_label(" Home ");
        assert_eq!(
            v.submit_add(),
            Some(AccountAction::Add(Tool::Claude, "Home".into()))
        );
        v.start_remove(acct("w", "W", Tool::Claude));
        let d = v.remove_dialog().unwrap();
        assert!(d.take_fresh() && !d.take_fresh());
        v.start_log_out(acct("w", "W", Tool::Claude));
        let d = v.logout_dialog().unwrap();
        assert!(d.take_fresh() && !d.take_fresh());
    }

    #[test]
    fn remove_needs_confirm_and_cancel_emits_nothing() {
        let mut v = AccountsView::new();
        let a = acct("w", "W", Tool::Claude);
        v.start_remove(a.clone());
        v.cancel();
        assert_eq!(v.confirm_remove(), None);
        v.start_remove(a.clone());
        assert_eq!(
            v.confirm_remove(),
            Some(AccountAction::Remove(Tool::Claude, a.id))
        );
    }

    #[test]
    fn toggle_opens_and_closes_one_tool() {
        let mut v = AccountsView::new();
        v.toggle(Tool::Claude);
        assert_eq!(v.open, Some(Tool::Claude));
        v.toggle(Tool::Codex);
        assert_eq!(v.open, Some(Tool::Codex));
        v.toggle(Tool::Codex);
        assert_eq!(v.open, None);
    }
}

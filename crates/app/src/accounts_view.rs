//! Per-tool account picker for the sidebar: pure state plus actions. The view never calls
//! `AccountsHome` (calls can block up to 15 s); it returns `AccountAction`s and the caller runs
//! them on a background job. Presented inline (no floating popup), square corners.
//! Statuses and e-mails are shown from memory only and never logged.

use std::collections::HashMap;

use eframe::egui::{self, Color32, CornerRadius, Frame, Key, RichText, Stroke};
use twenty2nd_accounts::store::validate_label;
use twenty2nd_accounts::{Account, AccountError, AccountId, AccountStatus, Selection, Tool};

use crate::draw::{self, bold, mono, UI};
use crate::theme::{BG, DIM, FAINT, FG, HAIRLINE, SURFACE, YELLOW};

/// What the owner asked for; the caller performs it off the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountAction {
    Select(Tool, Selection),
    Add(Tool, String),
    LogIn(Tool, AccountId),
    Remove(Tool, AccountId),
    Relink(Tool, AccountId, String),
    Refresh,
}

/// Everything the view needs to draw one tool.
#[derive(Debug, Clone)]
pub struct ToolState {
    pub tool: Tool,
    pub accounts: Vec<Account>,
    pub selection: Selection,
    pub statuses: HashMap<AccountId, AccountStatus>,
    pub diverged: HashMap<AccountId, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerRow {
    pub text: String,
    pub detail: String,
    pub detail_color: Color32,
    pub selected: bool,
    pub select: Selection,
}

/// `system` first (detail: the shared dir), then accounts in registry order.
pub fn picker_rows(state: &ToolState) -> Vec<PickerRow> {
    let mut rows = vec![PickerRow {
        text: "system".to_owned(),
        detail: state.tool.shared_display().to_owned(),
        detail_color: FAINT,
        selected: state.selection == Selection::System,
        select: Selection::System,
    }];
    for a in &state.accounts {
        let (detail, detail_color) = state
            .statuses
            .get(&a.id)
            .map_or((String::new(), FAINT), status_text);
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

pub fn status_text(s: &AccountStatus) -> (String, Color32) {
    match s {
        AccountStatus::Unknown => (String::new(), FAINT),
        AccountStatus::Checking => ("checking…".to_owned(), FAINT),
        AccountStatus::SignedOut => ("not signed in".to_owned(), YELLOW),
        AccountStatus::SignedIn { email: Some(e), .. } => (format!("signed in · {e}"), DIM),
        AccountStatus::SignedIn { email: None, .. } => ("signed in".to_owned(), DIM),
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

pub fn diverged_text(name: &str) -> String {
    format!("{name} is no longer shared (the agent saved its own copy).")
}

/// Label shown in the collapsed tool row.
fn selected_label(state: &ToolState) -> String {
    match &state.selection {
        Selection::System => "system".to_owned(),
        Selection::Account(id) => state
            .accounts
            .iter()
            .find(|a| &a.id == id)
            .map_or_else(|| id.to_string(), |a| a.label.clone()),
    }
}

/// Display text of a picker row; `system` is the owner's own login.
fn row_name(row: &PickerRow) -> String {
    if row.select == Selection::System {
        "System (your login)".to_owned()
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

struct AddDialog {
    tool: Tool,
    label: String,
    error: Option<String>,
    fresh: bool,
}

struct RemoveDialog {
    account: Account,
    /// Focus Cancel on the first frame only, so Tab can still reach Remove.
    fresh: bool,
}

#[derive(Default)]
pub struct AccountsView {
    open: Option<Tool>,
    add: Option<AddDialog>,
    remove: Option<RemoveDialog>,
    /// What runs in the background right now (shown under the heading).
    busy: Option<String>,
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

    #[cfg(test)]
    pub fn is_open(&self, tool: Tool) -> bool {
        self.open == Some(tool)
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

    pub fn start_remove(&mut self, account: Account) {
        self.add = None;
        self.remove = Some(RemoveDialog {
            account,
            fresh: true,
        });
    }

    pub fn confirm_remove(&mut self) -> Option<AccountAction> {
        let a = self.remove.take()?.account;
        Some(AccountAction::Remove(a.tool, a.id))
    }

    pub fn set_busy(&mut self, busy: Option<String>) {
        self.busy = busy;
    }

    pub fn cancel(&mut self) {
        self.add = None;
        self.remove = None;
    }

    pub fn has_dialog(&self) -> bool {
        self.add.is_some() || self.remove.is_some()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, states: &[ToolState]) -> Vec<AccountAction> {
        let mut actions = Vec::new();
        if self.has_dialog() && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.cancel();
        }
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::ZERO, HAIRLINE);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // Spec-sheet caption, like the sidebar's other labels.
            let w = draw::caps_width(ui.painter(), "Accounts");
            let (r, _) = ui.allocate_exact_size(egui::vec2(w, UI + 6.0), egui::Sense::hover());
            draw::caps(
                ui.painter(),
                egui::pos2(r.min.x, r.center().y),
                egui::Align2::LEFT_CENTER,
                "Accounts",
                FAINT,
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if text_button(ui, "refresh").clicked() {
                    actions.push(AccountAction::Refresh);
                }
            });
        });
        if let Some(busy) = &self.busy {
            ui.label(RichText::new(busy).font(mono(UI - 2.0)).color(FAINT));
        }
        for state in states {
            self.tool_ui(ui, state, &mut actions);
            // The add and remove bands sit right under the picker they came from.
            if self.add.as_ref().is_some_and(|d| d.tool == state.tool) {
                self.add_ui(ui, &mut actions);
            }
            if self
                .remove
                .as_ref()
                .is_some_and(|d| d.account.tool == state.tool)
            {
                self.remove_ui(ui, &mut actions);
            }
        }
        actions
    }

    fn tool_ui(&mut self, ui: &mut egui::Ui, state: &ToolState, actions: &mut Vec<AccountAction>) {
        let open = self.open == Some(state.tool);
        let head = click_row(
            ui,
            &format!("{}  {}", state.tool.name(), selected_label(state)),
            FG,
            Some((if open { "▴" } else { "▾" }, DIM)),
        );
        if head.clicked() {
            self.toggle(state.tool);
        }
        if !open {
            return;
        }
        panel(ui, 4.0, |ui| {
            for row in picker_rows(state) {
                self.row_ui(ui, state, &row, actions);
            }
            if text_button(ui, "+ add account").clicked() {
                self.start_add(state.tool);
            }
            if state.tool == Tool::Claude {
                ui.label(
                    RichText::new("MCP servers: add them with account system; 22nd copies them.")
                        .font(mono(UI - 2.0))
                        .color(FAINT),
                );
            }
        });
    }

    fn row_ui(
        &mut self,
        ui: &mut egui::Ui,
        state: &ToolState,
        row: &PickerRow,
        actions: &mut Vec<AccountAction>,
    ) {
        let prefix = if row.selected { "▸ " } else { "  " };
        let color = if row.selected { FG } else { DIM };
        let is_account = matches!(row.select, Selection::Account(_));
        // `system` shows its (short) detail on the row; an account's status goes on the line
        // below, where a long e-mail has room.
        let right = (!is_account).then_some((row.detail.as_str(), row.detail_color));
        let name = format!("{prefix}{}", row_name(row));
        if click_row(ui, &name, color, right).clicked() {
            actions.push(AccountAction::Select(state.tool, row.select.clone()));
        }
        let Selection::Account(id) = &row.select else {
            return;
        };
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            if !row.detail.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(&row.detail)
                            .font(mono(UI - 1.0))
                            .color(row.detail_color),
                    )
                    .truncate()
                    .selectable(false),
                );
            }
        });
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            if text_button(ui, "log in").clicked() {
                actions.push(AccountAction::LogIn(state.tool, id.clone()));
            }
            ui.add_space(8.0);
            if text_button(ui, "remove").clicked() {
                if let Some(a) = state.accounts.iter().find(|a| &a.id == id) {
                    self.start_remove(a.clone());
                }
            }
        });
        for name in state.diverged.get(id).into_iter().flatten() {
            // Indented as a block, so wrapped lines line up under the first one.
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(diverged_text(name))
                                .font(mono(UI - 2.0))
                                .color(YELLOW),
                        )
                        .wrap()
                        .selectable(false),
                    );
                    if text_button(ui, "re-share").clicked() {
                        actions.push(AccountAction::Relink(state.tool, id.clone(), name.clone()));
                    }
                });
            });
        }
    }

    fn add_ui(&mut self, ui: &mut egui::Ui, actions: &mut Vec<AccountAction>) {
        let mut submit = false;
        let mut cancel = false;
        if let Some(d) = self.add.as_mut() {
            panel(ui, 6.0, |ui| {
                ui.label(
                    RichText::new(format!("Add {} account", d.tool.name()))
                        .font(bold(14.0))
                        .color(FG),
                );
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut d.label)
                        .hint_text("label")
                        .desired_width(f32::INFINITY)
                        .font(mono(UI)),
                );
                if d.fresh {
                    edit.request_focus();
                    d.fresh = false;
                }
                if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit = true;
                }
                if let Some(e) = &d.error {
                    ui.label(RichText::new(e).font(mono(UI)).color(YELLOW));
                }
                ui.horizontal(|ui| {
                    cancel = text_button(ui, "cancel").clicked();
                    ui.add_space(8.0);
                    submit |= primary_button(ui, "add and log in").clicked();
                });
            });
        }
        if cancel {
            self.cancel();
        }
        if submit {
            actions.extend(self.submit_add());
        }
    }

    fn remove_ui(&mut self, ui: &mut egui::Ui, actions: &mut Vec<AccountAction>) {
        let mut cancel = false;
        let mut confirm = false;
        if let Some(d) = self.remove.as_mut() {
            panel(ui, 6.0, |ui| {
                ui.label(RichText::new("Remove account").font(bold(14.0)).color(FG));
                for line in remove_message(&d.account) {
                    ui.label(RichText::new(line).font(mono(UI)).color(DIM));
                }
                ui.horizontal(|ui| {
                    let c = text_button(ui, "cancel");
                    if std::mem::take(&mut d.fresh) {
                        c.request_focus();
                    }
                    cancel = c.clicked();
                    ui.add_space(8.0);
                    confirm = primary_button(ui, "remove").clicked();
                });
            });
        }
        if cancel {
            self.cancel();
        }
        if confirm {
            actions.extend(self.confirm_remove());
        }
    }
}

/// A full-width row that takes the click itself (labels inside a row would take it instead):
/// `left` text, optional `right` text, `SURFACE` on hover.
fn click_row(
    ui: &mut egui::Ui,
    left: &str,
    color: Color32,
    right: Option<(&str, Color32)>,
) -> egui::Response {
    let row_h = UI + 8.0;
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), row_h),
        egui::Sense::click(),
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if resp.hovered() {
            painter.rect_filled(rect, CornerRadius::ZERO, SURFACE);
        }
        let y = rect.center().y;
        painter.text(
            egui::pos2(rect.min.x, y),
            egui::Align2::LEFT_CENTER,
            left,
            mono(UI),
            color,
        );
        if let Some((text, c)) = right {
            painter.text(
                egui::pos2(rect.max.x, y),
                egui::Align2::RIGHT_CENTER,
                text,
                mono(UI - 1.0),
                c,
            );
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Full-width square-cornered band with a 1 px `SURFACE` border.
fn panel(ui: &mut egui::Ui, margin: f32, add: impl FnOnce(&mut egui::Ui)) {
    Frame::NONE
        .fill(BG)
        .stroke(Stroke::new(1.0, SURFACE))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

/// Text-only button in `DIM`, `FG` when hovered or focused (from this frame's response).
fn text_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    styled_button(ui, text, DIM)
}

/// The dialog's main action: same shape as [`text_button`], in `FG`.
fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    styled_button(ui, text, FG)
}

fn styled_button(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), mono(UI), color);
    let (rect, response) = ui.allocate_exact_size(galley.size(), egui::Sense::click());
    let lit = response.hovered() || response.has_focus();
    let color = if lit { FG } else { color };
    if ui.is_rect_visible(rect) {
        ui.painter()
            .galley_with_override_text_color(rect.min, galley, color);
        if response.has_focus() {
            let y = rect.max.y + 0.5;
            ui.painter().hline(rect.x_range(), y, Stroke::new(1.0, FG));
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(status_text(&AccountStatus::Unknown), (String::new(), FAINT));
        assert_eq!(
            status_text(&AccountStatus::Checking),
            ("checking…".into(), FAINT)
        );
        assert_eq!(
            status_text(&AccountStatus::SignedOut),
            ("not signed in".into(), YELLOW)
        );
        let some = AccountStatus::SignedIn {
            email: Some("a@b.c".into()),
            org: None,
            plan: None,
        };
        assert_eq!(status_text(&some), ("signed in · a@b.c".into(), DIM));
        let none = AccountStatus::SignedIn {
            email: None,
            org: None,
            plan: None,
        };
        assert_eq!(status_text(&none), ("signed in".into(), DIM));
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

    #[test]
    fn ui_draws_without_panicking_and_emits_nothing_idle() {
        let ctx = egui::Context::default();
        let mut v = AccountsView::new();
        v.toggle(Tool::Claude);
        let states = [
            state(Tool::Claude, Selection::System),
            state(Tool::Codex, Selection::System),
        ];
        let mut out = Vec::new();
        let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
            out = v.ui(ui, &states);
        });
        full.textures_delta.clear();
        assert!(out.is_empty());
    }

    #[test]
    fn clicking_a_tool_row_opens_its_picker() {
        let ctx = egui::Context::default();
        let mut v = AccountsView::new();
        let states = [
            state(Tool::Claude, Selection::System),
            state(Tool::Codex, Selection::System),
        ];
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut full = ctx.run_ui(input, |ui| {
                v.ui(ui, &states);
            });
            full.textures_delta.clear();
        };
        frame(vec![]);
        // The claude row sits under the hairline and the heading.
        let pos = egui::pos2(20.0, 40.0);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(pos)]);
        frame(vec![button(true)]);
        frame(vec![button(false)]);
        assert_eq!(v.open, Some(Tool::Claude));
    }

    /// Click at `pos` (move, press, release) and return what the view asked for.
    fn click_at(
        ctx: &egui::Context,
        v: &mut AccountsView,
        states: &[ToolState],
        pos: egui::Pos2,
    ) -> Vec<AccountAction> {
        let mut out = Vec::new();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(pos)],
            vec![button(true)],
            vec![button(false)],
        ] {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut full = ctx.run_ui(input, |ui| out.extend(v.ui(ui, states)));
            full.textures_delta.clear();
        }
        out
    }

    #[test]
    fn rows_and_text_buttons_take_clicks() {
        let ctx = egui::Context::default();
        let mut v = AccountsView::new();
        v.toggle(Tool::Claude);
        let states = [state(Tool::Claude, Selection::System)];
        let a = AccountId::parse("a").unwrap();
        let (mut selected, mut logged_in) = (false, false);
        for y in (20..260).step_by(3) {
            let at = |x: f32| egui::pos2(x, y as f32);
            for act in click_at(&ctx, &mut v, &states, at(40.0)) {
                selected |=
                    act == AccountAction::Select(Tool::Claude, Selection::Account(a.clone()));
            }
            for act in click_at(&ctx, &mut v, &states, at(30.0)) {
                logged_in |= act == AccountAction::LogIn(Tool::Claude, a.clone());
            }
            if v.open.is_none() {
                v.toggle(Tool::Claude);
            }
        }
        assert!(selected, "no row selects account a");
        assert!(logged_in, "no log in button for account a");
    }
}

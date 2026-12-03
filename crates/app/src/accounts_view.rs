//! Per-tool account picker for the sidebar: pure state plus actions. The view never calls
//! `AccountsHome` (calls can block up to 15 s); it returns `AccountAction`s and the caller runs
//! them on a background job. The picker is spec-sheet rows inline in the sidebar; add and
//! remove are bands docked at the bottom of the main column.
//! Statuses and e-mails are shown from memory only and never logged.

use std::collections::HashMap;

use eframe::egui::{self, Color32, Key, Rect, RichText, Sense};
use twenty2nd_accounts::store::validate_label;
use twenty2nd_accounts::{Account, AccountError, AccountId, AccountStatus, Selection, Tool};
use twenty2nd_ui::badge::{badge, BadgeKind};
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;

use crate::band;
use crate::controls::{self, Action};
use crate::draw::mono;
use crate::theme::{DIM, FAINT, FG, HAIRLINE, PANEL, ROW_HOVER, RULE2, SEL, YELLOW};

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
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        // Header: caption and the refresh plate.
        let (head, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), HEAD_H), Sense::hover());
        caption(
            ui.painter(),
            egui::pos2(head.min.x + PAD, head.center().y),
            "Accounts",
        );
        let refresh = Rect::from_min_max(
            egui::pos2(head.max.x - 200.0, head.min.y),
            egui::pos2(head.max.x - 8.0, head.max.y),
        );
        let (refresh_clicked, manage_clicked) = controls::in_rect(ui, refresh, true, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let r = controls::button(ui, Action::RefreshInline, true).clicked();
            let m = controls::button(ui, Action::ManageAccounts, true).clicked();
            (r, m)
        });
        if refresh_clicked {
            actions.push(AccountAction::Refresh);
        }
        if manage_clicked {
            // Until the full-screen Accounts view lands, "manage" opens the inline picker.
            self.open = match self.open {
                Some(_) => None,
                None => states.first().map(|s| s.tool),
            };
        }
        rule(ui.painter(), head, RULE2);
        if let Some(busy) = &self.busy {
            let (r, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), Sense::hover());
            ui.painter().text(
                egui::pos2(r.min.x + PAD, r.center().y),
                egui::Align2::LEFT_CENTER,
                format!("{} {busy}", Icon::LoaderCircle),
                mono(10.5),
                FAINT,
            );
            rule(ui.painter(), r, RULE2);
        }
        for state in states {
            self.tool_ui(ui, state, &mut actions);
        }
        actions
    }

    /// The add and remove bands, docked at the bottom of `area` (the main column).
    pub fn dialog_ui(&mut self, ctx: &egui::Context, area: Rect) -> Vec<AccountAction> {
        let mut actions = Vec::new();
        if self.add.is_some() {
            self.add_ui(ctx, area, &mut actions);
        } else if self.remove.is_some() {
            self.remove_ui(ctx, area, &mut actions);
        }
        actions
    }

    fn tool_ui(&mut self, ui: &mut egui::Ui, state: &ToolState, actions: &mut Vec<AccountAction>) {
        let open = self.open == Some(state.tool);
        let (row, head) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), TOOL_H), Sense::click());
        head.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("{} accounts", state.tool.name()),
            )
        });
        if ui.is_rect_visible(row) {
            let painter = ui.painter();
            if head.hovered() {
                painter.rect_filled(row, 0.0, ROW_HOVER);
            }
            painter.text(
                egui::pos2(row.min.x + PAD, row.center().y),
                egui::Align2::LEFT_CENTER,
                state.tool.name(),
                fonts::body(),
                DIM,
            );
            let label = selected_label(state);
            let kind = match state.selection {
                Selection::System => BadgeKind::System,
                Selection::Account(_) => BadgeKind::AccountSelected(&label),
            };
            let cell = Rect::from_min_max(
                egui::pos2(row.min.x + PAD + 60.0, row.min.y),
                egui::pos2(row.max.x - 30.0, row.max.y),
            );
            controls::in_rect(ui, cell, false, |ui| badge(ui, kind));
            let chevron = if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            let painter = ui.painter();
            painter.text(
                egui::pos2(row.max.x - 12.0, row.center().y),
                egui::Align2::RIGHT_CENTER,
                chevron.to_string(),
                fonts::icon(13.0),
                FAINT,
            );
            rule(painter, row, RULE2);
        }
        if head
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.toggle(state.tool);
        }
        if !open {
            return;
        }
        let top = ui.cursor().min.y;
        let bg = ui.painter().add(egui::Shape::Noop);
        for row in picker_rows(state) {
            self.row_ui(ui, state, &row, actions);
        }
        // Add account, with the MCP note for claude.
        let (r, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ADD_H), Sense::hover());
        let mut add = false;
        controls::in_rect(ui, r.shrink2(egui::vec2(PAD, 0.0)), false, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            add = controls::button(ui, Action::AddAccountRow, true).clicked();
            if state.tool == Tool::Claude {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "MCP servers: add with the system account; 22nd copies them.",
                        )
                        .font(mono(10.5))
                        .color(FAINT),
                    )
                    .wrap()
                    .selectable(false),
                );
            }
        });
        if add {
            self.start_add(state.tool);
        }
        let bottom = ui.cursor().min.y;
        let full = Rect::from_min_max(
            egui::pos2(ui.max_rect().min.x, top),
            egui::pos2(ui.max_rect().max.x, bottom),
        );
        ui.painter()
            .set(bg, egui::Shape::rect_filled(full, 0.0, PANEL));
        rule(ui.painter(), full, HAIRLINE);
    }

    fn row_ui(
        &mut self,
        ui: &mut egui::Ui,
        state: &ToolState,
        row: &PickerRow,
        actions: &mut Vec<AccountAction>,
    ) {
        let id = match &row.select {
            Selection::Account(id) => Some(id.clone()),
            Selection::System => None,
        };
        let status = id.as_ref().and_then(|id| state.statuses.get(id));
        let signed_out = matches!(status, Some(AccountStatus::SignedOut));
        let (r, resp) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, row_name(row)));
        if row.selected {
            ui.painter().rect_filled(r, 0.0, SEL);
            ui.painter().rect_filled(
                Rect::from_min_size(r.min, egui::vec2(2.0, r.height())),
                0.0,
                FG,
            );
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 0.0, ROW_HOVER);
        }
        let lead = match (&row.select, row.selected) {
            (_, true) => Icon::Check,
            (Selection::System, false) => Icon::Monitor,
            (Selection::Account(_), false) => Icon::UserRound,
        };
        let painter = ui.painter();
        painter.text(
            egui::pos2(r.min.x + PAD, r.center().y),
            egui::Align2::LEFT_CENTER,
            lead.to_string(),
            fonts::icon(13.0),
            FAINT,
        );
        // Right part first: the name and detail are cut to what is left.
        let right = Rect::from_min_max(
            egui::pos2(r.min.x + PAD + 22.0, r.min.y),
            egui::pos2(r.max.x - 10.0, r.max.y),
        );
        let mut log_in = false;
        let right_min = controls::in_rect(ui, right, true, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if signed_out {
                log_in = controls::button(ui, Action::LogIn, true).clicked();
            }
            match &id {
                None => badge(ui, BadgeKind::System),
                Some(_) => badge(ui, controls::account_badge(status)),
            };
            ui.min_rect().min.x
        });
        // M3's `▸` marks the selected row for readers of the text.
        let name = format!("{}{}", if row.selected { "▸ " } else { "" }, row_name(row));
        let font = if row.selected {
            fonts::strong(12.5)
        } else {
            fonts::body()
        };
        let room = right_min - 8.0 - (r.min.x + PAD + 22.0);
        let painter = ui.painter();
        let name = crate::sidebar::fit(painter, &name, font.clone(), room);
        let name_r = painter.text(
            egui::pos2(r.min.x + PAD + 22.0, r.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            font,
            if row.selected { FG } else { DIM },
        );
        if id.is_none() {
            let detail_room = right_min - 8.0 - (name_r.max.x + 8.0);
            if crate::draw::width(painter, &row.detail, mono(11.0)) <= detail_room {
                painter.text(
                    egui::pos2(name_r.max.x + 8.0, r.center().y),
                    egui::Align2::LEFT_CENTER,
                    &row.detail,
                    mono(11.0),
                    FAINT,
                );
            }
        }
        rule(ui.painter(), r, RULE2);
        if log_in {
            if let Some(id) = &id {
                actions.push(AccountAction::LogIn(state.tool, id.clone()));
            }
        } else if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            actions.push(AccountAction::Select(state.tool, row.select.clone()));
        }
        let Some(id) = id else {
            return;
        };
        // Sub row: e-mail or status, then log in (inline) and remove.
        let (sub, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), SUB_H), Sense::hover());
        let mut remove = false;
        let mut again = false;
        let buttons = controls::in_rect(ui, sub.shrink2(egui::vec2(6.0, 0.0)), true, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            remove = controls::button(ui, Action::RemoveAccountInline, true).clicked();
            if !signed_out {
                again = controls::button(ui, Action::LogInInline, true).clicked();
            }
            ui.min_rect().min.x
        });
        if !row.detail.is_empty() {
            let detail = crate::sidebar::fit(
                ui.painter(),
                &row.detail,
                mono(10.5),
                buttons - sub.min.x - 36.0 - 8.0,
            );
            ui.painter().text(
                egui::pos2(sub.min.x + 36.0, sub.center().y),
                egui::Align2::LEFT_CENTER,
                detail,
                mono(10.5),
                row.detail_color,
            );
        }
        rule(ui.painter(), sub, RULE2);
        if again {
            actions.push(AccountAction::LogIn(state.tool, id.clone()));
        }
        if remove {
            if let Some(a) = state.accounts.iter().find(|a| a.id == id) {
                self.start_remove(a.clone());
            }
        }
        for name in state.diverged.get(&id).into_iter().flatten() {
            let top = ui.cursor().min.y;
            let mut reshare = false;
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.spacing_mut().item_spacing.x = 8.0;
                let w = ui.available_width() - 10.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(w, 0.0),
                    egui::Layout::left_to_right(egui::Align::Min),
                    |ui| {
                        ui.add_space(0.0);
                        ui.label(
                            RichText::new(Icon::TriangleAlert.to_string())
                                .font(fonts::icon(13.0))
                                .color(YELLOW),
                        );
                        let text_w = (ui.available_width() - 100.0).max(60.0);
                        ui.allocate_ui(egui::vec2(text_w, 0.0), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(diverged_text(name))
                                        .font(mono(11.5))
                                        .color(YELLOW),
                                )
                                .wrap()
                                .selectable(false),
                            );
                        });
                        reshare = controls::button(ui, Action::Reshare, true).clicked();
                    },
                );
            });
            ui.add_space(8.0);
            let r = Rect::from_min_max(
                egui::pos2(ui.max_rect().min.x, top),
                egui::pos2(ui.max_rect().max.x, ui.cursor().min.y),
            );
            rule(ui.painter(), r, RULE2);
            if reshare {
                actions.push(AccountAction::Relink(state.tool, id.clone(), name.clone()));
            }
        }
    }

    fn add_ui(&mut self, ctx: &egui::Context, area: Rect, actions: &mut Vec<AccountAction>) {
        let mut submit = false;
        let mut cancel = false;
        let Some(d) = self.add.as_mut() else {
            return;
        };
        let caption = format!("{} account", d.tool.name());
        let spec = band::BandSpec {
            tone: band::Tone::Primary,
            icon: Icon::UserPlus,
            kind: "add",
            title: "account",
            caption: &caption,
        };
        band::band(ctx, area, "22nd-add-account", &spec, |ui| {
            band::line(
                ui,
                Icon::UserRound,
                FAINT,
                "A label for the new account",
                DIM,
            );
            let edit = ui
                .scope(|ui| {
                    ui.spacing_mut().text_edit_width = ui.available_width().min(560.0);
                    twenty2nd_ui::widgets::field(ui, &mut d.label, "label")
                })
                .inner;
            if d.fresh {
                edit.request_focus();
                d.fresh = false;
            }
            if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            if let Some(e) = &d.error {
                band::line(ui, Icon::TriangleAlert, YELLOW, e, YELLOW);
            }
            band::foot(ui, "esc cancels · enter adds and logs in", |ui| {
                submit |= controls::plate(Action::AddAccount, Some("add and log in"))
                    .shortcut("↵")
                    .show(ui)
                    .clicked();
                cancel = controls::plate(Action::Cancel, None)
                    .shortcut("esc")
                    .show(ui)
                    .clicked();
            });
        });
        if cancel {
            self.cancel();
        }
        if submit {
            actions.extend(self.submit_add());
        }
    }

    fn remove_ui(&mut self, ctx: &egui::Context, area: Rect, actions: &mut Vec<AccountAction>) {
        let mut cancel = false;
        let mut confirm = false;
        let Some(d) = self.remove.as_mut() else {
            return;
        };
        let caption = format!("{} account", d.account.tool.name());
        let spec = band::BandSpec {
            tone: band::Tone::Destructive,
            icon: Icon::UserX,
            kind: "destructive",
            title: "remove",
            caption: &caption,
        };
        band::band(ctx, area, "22nd-remove-account", &spec, |ui| {
            let lines = remove_message(&d.account);
            for (i, line) in lines.iter().enumerate() {
                let (icon, color) = match i {
                    0 => (Icon::UserX, FG),
                    1 => (Icon::LogOut, DIM),
                    _ => (Icon::Folder, DIM),
                };
                band::line(ui, icon, FAINT, line, color);
            }
            band::foot(ui, "esc cancels · focus starts on cancel", |ui| {
                confirm = controls::plate(Action::RemoveAccount, None)
                    .show(ui)
                    .clicked();
                let c = controls::plate(Action::Cancel, None)
                    .shortcut("esc")
                    .show(ui);
                if std::mem::take(&mut d.fresh) {
                    c.request_focus();
                }
                cancel = c.clicked();
            });
        });
        if cancel {
            self.cancel();
        }
        if confirm {
            actions.extend(self.confirm_remove());
        }
    }
}

const PAD: f32 = 14.0;
const HEAD_H: f32 = 30.0;
const TOOL_H: f32 = 32.0;
const ROW_H: f32 = 30.0;
const SUB_H: f32 = 26.0;
const ADD_H: f32 = 44.0;

/// Spec-sheet caption (CAPS, tracked, faint).
fn caption(painter: &egui::Painter, pos: egui::Pos2, text: &str) {
    let galley = painter.layout_job(fonts::tracked(
        &fonts::cap_text(text),
        mono(9.5),
        FAINT,
        1.3,
    ));
    let rect = egui::Align2::LEFT_CENTER.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, FAINT);
}

/// Hairline under `r`.
fn rule(painter: &egui::Painter, r: Rect, color: Color32) {
    twenty2nd_ui::paint::hline(painter, r.max.y - 0.5, r.x_range(), color);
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
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(300.0, 800.0),
                )),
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
            // Log in sits at the right of the account's row (restyle R4).
            for x in (150..300).step_by(10) {
                if logged_in {
                    break;
                }
                for act in click_at(&ctx, &mut v, &states, at(x as f32)) {
                    logged_in |= act == AccountAction::LogIn(Tool::Claude, a.clone());
                }
                if v.open.is_none() {
                    v.toggle(Tool::Claude);
                }
            }
            if v.open.is_none() {
                v.toggle(Tool::Claude);
            }
        }
        assert!(selected, "no row selects account a");
        assert!(logged_in, "no log in button for account a");
    }
}

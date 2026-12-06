//! Per-tool account picker for the ⚙ popover, drawn with egui. The state and actions live in
//! `twenty2nd_core::accounts::view`; this file draws the picker rows inline in the popover
//! and the add and remove bands docked at the bottom of the main column.
//! Statuses and e-mails are shown from memory only and never logged.

use eframe::egui::{self, Color32, Key, Rect, Sense};
use twenty2nd_accounts::Selection;
use twenty2nd_ui::badge::{badge, BadgeKind};
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;

use crate::band;
use crate::controls::{self, Action};
use crate::draw::mono;
use crate::theme::t;
use twenty2nd_core::accounts::view::{
    PICKER_NAME_X as NAME_X, PICKER_PAD as PAD, PICKER_ROW_H as ROW_H,
};

pub use twenty2nd_core::accounts::view::*;

/// The picker rows of `state`'s tool (`system` first, then its accounts) when its picker is
/// open; a click selects. It only selects: management lives on the Settings Accounts page.
pub fn picker_ui(v: &mut AccountsView, ui: &mut egui::Ui, state: &ToolState) -> Vec<AccountAction> {
    let mut actions = Vec::new();
    if !v.is_open(state.tool) {
        return actions;
    }
    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
    for row in picker_rows(state) {
        row_ui(v, ui, state, &row, &mut actions);
    }
    actions
}

/// The add and remove bands, docked at the bottom of `area` (the main column).
pub fn dialog_ui(v: &mut AccountsView, ctx: &egui::Context, area: Rect) -> Vec<AccountAction> {
    let mut actions = Vec::new();
    if v.add_dialog().is_some() {
        add_ui(v, ctx, area, &mut actions);
    } else if v.remove_dialog().is_some() {
        remove_ui(v, ctx, area, &mut actions);
    } else if v.logout_dialog().is_some() {
        logout_ui(v, ctx, area, &mut actions);
    }
    actions
}

pub fn row_ui(
    _v: &mut AccountsView,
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
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, row_name(row)));
    if row.selected {
        ui.painter().rect_filled(r, 0.0, t().selection);
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, egui::vec2(2.0, r.height())),
            0.0,
            t().fg,
        );
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 0.0, t().surface);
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
        t().faint,
    );
    // Right part first: the name and detail are cut to what is left.
    let right = Rect::from_min_max(
        egui::pos2(r.min.x + NAME_X, r.min.y),
        egui::pos2(r.max.x - 10.0, r.max.y),
    );
    let right_min = controls::in_rect(ui, right, true, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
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
    let room = right_min - 8.0 - (r.min.x + NAME_X);
    let painter = ui.painter();
    let name = crate::sidebar::fit(painter, &name, font.clone(), room);
    let name_r = painter.text(
        egui::pos2(r.min.x + NAME_X, r.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        font,
        if row.selected { t().fg } else { t().dim },
    );
    if id.is_none() {
        let detail_room = right_min - 8.0 - (name_r.max.x + 8.0);
        if crate::draw::width(painter, &row.detail, mono(11.0)) <= detail_room {
            painter.text(
                egui::pos2(name_r.max.x + 8.0, r.center().y),
                egui::Align2::LEFT_CENTER,
                &row.detail,
                mono(11.0),
                t().faint,
            );
        }
    }
    rule(ui.painter(), r, t().rule2);
    if resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        actions.push(AccountAction::Select(state.tool, row.select.clone()));
    }
}

pub fn add_ui(
    v: &mut AccountsView,
    ctx: &egui::Context,
    area: Rect,
    actions: &mut Vec<AccountAction>,
) {
    let mut submit = false;
    let mut cancel = false;
    let Some(d) = v.add_dialog() else {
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
            t().faint,
            "A label for the new account",
            t().dim,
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
            band::line(ui, Icon::TriangleAlert, t().waiting, e, t().waiting);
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
        v.cancel();
    }
    if submit {
        actions.extend(v.submit_add());
    }
}

pub fn logout_ui(
    v: &mut AccountsView,
    ctx: &egui::Context,
    area: Rect,
    actions: &mut Vec<AccountAction>,
) {
    let mut cancel = false;
    let mut confirm = false;
    let Some(account) = v.logout_dialog().map(|d| d.account.clone()) else {
        return;
    };
    let agents = v.agents_using(&account);
    let unknown = v.unknown_using(&account);
    let Some(d) = v.logout_dialog() else {
        return;
    };
    let caption = format!("{} account", d.account.tool.name());
    let spec = band::BandSpec {
        tone: band::Tone::Destructive,
        icon: Icon::LogOut,
        kind: "destructive",
        title: "log out",
        caption: &caption,
    };
    band::band(ctx, area, "22nd-logout-account", &spec, |ui| {
        band::line(
            ui,
            Icon::LogOut,
            t().faint,
            &format!(
                "Signs {} out of {}.",
                d.account.label,
                d.account.tool.name()
            ),
            t().fg,
        );
        for note in running_agents_note(agents)
            .into_iter()
            .chain(unknown_agents_note(d.account.tool, unknown))
        {
            band::line(ui, Icon::CircleStop, t().faint, &note, t().error);
        }
        band::foot(ui, "esc cancels · focus starts on cancel", |ui| {
            confirm = controls::plate(Action::RemoveAccount, Some("log out"))
                .icon(Icon::LogOut)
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
        v.cancel();
    }
    if confirm {
        actions.extend(v.confirm_log_out());
    }
}

pub fn remove_ui(
    v: &mut AccountsView,
    ctx: &egui::Context,
    area: Rect,
    actions: &mut Vec<AccountAction>,
) {
    let mut cancel = false;
    let mut confirm = false;
    let Some(account) = v.remove_dialog().map(|d| d.account.clone()) else {
        return;
    };
    let agents = v.agents_using(&account);
    let unknown = v.unknown_using(&account);
    let Some(d) = v.remove_dialog() else {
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
        let mut lines = remove_message(&d.account);
        let base = lines.len();
        lines.extend(running_agents_note(agents));
        lines.extend(unknown_agents_note(d.account.tool, unknown));
        for (i, line) in lines.iter().enumerate() {
            let (icon, color) = match i {
                0 => (Icon::UserX, t().fg),
                1 => (Icon::LogOut, t().dim),
                n if n >= base => (Icon::CircleStop, t().error),
                _ => (Icon::Folder, t().dim),
            };
            band::line(ui, icon, t().faint, line, color);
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
        v.cancel();
    }
    if confirm {
        actions.extend(v.confirm_remove());
    }
}

/// Hairline under `r`.
fn rule(painter: &egui::Painter, r: Rect, color: Color32) {
    twenty2nd_ui::paint::hline(painter, r.max.y - 0.5, r.x_range(), color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use twenty2nd_accounts::{Account, AccountId, Tool};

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

    fn band_text(v: &mut AccountsView) -> String {
        let ctx = egui::Context::default();
        let mut out = egui::FullOutput::default();
        // A few passes: the band sizes itself from the previous one.
        for _ in 0..4 {
            out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000.0, 700.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    dialog_ui(
                        v,
                        ui.ctx(),
                        Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0)),
                    );
                },
            );
            out.textures_delta.clear();
        }
        let mut text = String::new();
        fn walk(s: &egui::Shape, text: &mut String) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, text)),
                egui::Shape::Text(t) => {
                    text.push_str(t.galley.text());
                    text.push('\n');
                }
                _ => {}
            }
        }
        for c in &out.shapes {
            walk(&c.shape, &mut text);
        }
        text
    }

    #[test]
    fn remove_and_log_out_bands_warn_about_running_agents() {
        assert_eq!(running_agents_note(0), None);
        assert!(running_agents_note(1)
            .unwrap()
            .starts_with("1 running agent was"));
        assert!(running_agents_note(3)
            .unwrap()
            .starts_with("3 running agents were"));
        let work = acct("work", "Work", Tool::Claude);
        let mut v = AccountsView::new();
        v.set_agents(
            HashMap::from([((Tool::Claude, work.id.clone()), 2)]),
            HashMap::new(),
        );
        assert_eq!(v.agents_using(&work), 2);
        assert_eq!(v.agents_using(&acct("side", "Side", Tool::Claude)), 0);
        v.start_remove(work.clone());
        assert!(band_text(&mut v).contains("2 running agents were launched"));
        v.cancel();
        v.start_log_out(work.clone());
        assert!(v.has_dialog());
        assert!(band_text(&mut v).contains("2 running agents were launched"));
        assert_eq!(
            v.confirm_log_out(),
            Some(AccountAction::LogOut(Tool::Claude, work.id.clone()))
        );
        assert!(!v.has_dialog());
        // Without running agents there is no warning line.
        v.set_agents(HashMap::new(), HashMap::new());
        v.start_remove(work);
        assert!(!band_text(&mut v).contains("running agent"));
        // Agents of the tool with no known account may use it.
        v.cancel();
        v.set_agents(HashMap::new(), HashMap::from([(Tool::Claude, 2)]));
        assert_eq!(v.agents_at_risk(&acct("work", "Work", Tool::Claude)), 2);
        assert_eq!(v.agents_at_risk(&acct("w", "W", Tool::Codex)), 0);
        v.start_remove(acct("work", "Work", Tool::Claude));
        assert!(band_text(&mut v).contains("2 running Claude agents may use this account"));
        v.cancel();
        v.start_log_out(acct("work", "Work", Tool::Claude));
        assert!(band_text(&mut v).contains("2 running Claude agents may use this account"));
        assert_eq!(
            unknown_agents_note(Tool::Codex, 1).as_deref(),
            Some("1 running Codex agent may use this account.")
        );
    }

    #[test]
    fn picker_draws_without_panicking_and_emits_nothing_idle() {
        let ctx = egui::Context::default();
        let mut v = AccountsView::new();
        v.toggle(Tool::Claude);
        let states = [
            state(Tool::Claude, Selection::System),
            state(Tool::Codex, Selection::System),
        ];
        let mut out = Vec::new();
        let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
            for s in &states {
                out.extend(picker_ui(&mut v, ui, s));
            }
        });
        full.textures_delta.clear();
        assert!(out.is_empty());
    }

    #[test]
    fn only_the_open_tool_draws_its_rows() {
        let ctx = egui::Context::default();
        let mut v = AccountsView::new();
        v.toggle(Tool::Codex);
        let claude = state(Tool::Claude, Selection::System);
        let mut h = 0.0;
        let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
            let top = ui.cursor().min.y;
            picker_ui(&mut v, ui, &claude);
            h = ui.cursor().min.y - top;
        });
        full.textures_delta.clear();
        assert_eq!(h, 0.0, "a closed picker draws nothing");
        assert!(v.is_open(Tool::Codex) && !v.is_open(Tool::Claude));
        assert!(v.close_picker());
        assert!(!v.close_picker(), "nothing left to close");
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
            let mut full = ctx.run_ui(input, |ui| {
                for s in states {
                    out.extend(picker_ui(v, ui, s));
                }
            });
            full.textures_delta.clear();
        }
        out
    }

    /// The popover picker only selects: management lives on the Settings Accounts page.
    #[test]
    fn picker_rows_select_and_never_manage() {
        let ctx = egui::Context::default();
        let mut v = AccountsView::new();
        v.toggle(Tool::Claude);
        let states = [state(Tool::Claude, Selection::System)];
        let a = AccountId::parse("a").unwrap();
        let mut selected = false;
        for y in (0..240).step_by(3) {
            for x in (20..290).step_by(15) {
                for act in click_at(&ctx, &mut v, &states, egui::pos2(x as f32, y as f32)) {
                    selected |=
                        act == AccountAction::Select(Tool::Claude, Selection::Account(a.clone()));
                    assert!(
                        matches!(act, AccountAction::Select(..)),
                        "management action {act:?} in the picker"
                    );
                }
                if v.open_tool().is_none() {
                    v.toggle(Tool::Claude);
                }
            }
        }
        assert!(selected, "no row selects account a");
        assert!(!v.has_dialog(), "the picker opens no add/remove band");
    }
}

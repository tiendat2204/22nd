//! The full-window Accounts screen (Orca-style settings page, spec sheet look): one section per
//! installed tool with a row per account (name, status, default marker, actions, quota), then
//! the usage-quota switches. Pure drawing: `show` reads a [`ScreenModel`] and returns
//! [`ScreenEvent`]s; the panel runs them (nothing here calls `AccountsHome` or the usage
//! service, so nothing here can block the UI thread). Never reads credentials.

use std::time::SystemTime;

use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, RichText, Sense, Ui, UiBuilder};
use twenty2nd_accounts::{Account, AccountStatus, Selection, Tool};
use twenty2nd_ui::badge::{badge, BadgeKind};
use twenty2nd_ui::fonts::{self, cap_text, tracked};
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::hline;
use twenty2nd_ui::tokens::{FONT_CAP_TRACKING, LAYOUT_TITLE_HEIGHT};
use twenty2nd_usage::{AccountRef, UsageEntry, UsageTarget, Window};

use crate::accounts_view::{diverged_text, status_text, AccountAction, ToolState};
use crate::controls::{self, Action};
use crate::draw::mono;
use crate::quota::{self, QuotaCell};
use crate::theme::t;

/// The note under the Keychain switch (spec, "Quota Claude").
pub const KEYCHAIN_NOTE: &str = "Reads each Claude account's token from the macOS Keychain only to fetch usage. Never stored or sent elsewhere. If macOS asks, choose Allow — not Always Allow.";

/// Shown under the Claude section head: MCP servers live in the system account.
pub const MCP_NOTE: &str =
    "MCP servers: add them with the system account; 22nd copies them to every account.";

/// Widest the content column grows.
const MAX_W: f32 = 940.0;
const PAD: f32 = 24.0;
/// Width of the quota column of an account row.
const QUOTA_W: f32 = 380.0;
const ROW_MIN_H: f32 = 78.0;
const WINDOW_H: f32 = 20.0;
const BAR_W: f32 = 120.0;
const BAR_H: f32 = 6.0;

/// What the usage service knows, copied out for one frame.
#[derive(Debug, Clone)]
pub struct UsageModel {
    pub entries: Vec<UsageEntry>,
    pub enabled: bool,
    pub claude_keychain: bool,
}

/// Everything one frame of the screen needs.
pub struct ScreenModel<'a> {
    /// Installed tools only.
    pub tools: &'a [ToolState],
    /// `None`: no usage service (quota shows `—`).
    pub usage: Option<&'a UsageModel>,
    /// What runs in the background (`loading accounts…`).
    pub busy: Option<&'a str>,
    /// A notice shown instead of the tools: the setup problem (`accounts unavailable: …`,
    /// management is off) or, where accounts are deferred (Windows before W3), the "arrive in
    /// W3" notice from `AccountsPanel::screen_notice`.
    pub banner: Option<&'a str>,
    /// The last thing that went wrong (a login that could not start); sections stay usable.
    pub problem: Option<&'a str>,
    pub now: SystemTime,
}

/// What the owner asked for on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenEvent {
    Back,
    Action(AccountAction),
    /// Open the add band for the tool.
    Add(Tool),
    /// Open the confirm band (the remove itself is an `Action` after the band).
    AskRemove(Account),
    SetEnabled(bool),
    SetClaudeKeychain(bool),
    RefreshQuota,
}

/// One account line.
struct Row<'a> {
    state: &'a ToolState,
    account: Option<&'a Account>,
}

impl Row<'_> {
    fn selection(&self) -> Selection {
        self.account
            .map_or(Selection::System, |a| Selection::Account(a.id.clone()))
    }

    fn target(&self) -> UsageTarget {
        UsageTarget {
            tool: self.state.tool,
            account: self
                .account
                .map_or(AccountRef::System, |a| AccountRef::Account(a.id.clone())),
        }
    }

    fn status(&self) -> Option<&AccountStatus> {
        self.state.statuses.get(&self.account?.id)
    }

    fn selected(&self) -> bool {
        self.state.selection == self.selection()
    }

    fn name(&self) -> String {
        self.account
            .map_or_else(|| "System (your login)".to_owned(), |a| a.label.clone())
    }

    fn detail(&self) -> String {
        match self.account {
            None => self.state.tool.shared_display().to_owned(),
            Some(_) => self.status().map(|s| status_text(s).0).unwrap_or_default(),
        }
    }

    fn diverged(&self) -> &[String] {
        self.account
            .and_then(|a| self.state.diverged.get(&a.id))
            .map_or(&[], Vec::as_slice)
    }
}

/// Caption: CAPS, tracked, faint.
fn caption(painter: &egui::Painter, pos: egui::Pos2, text: &str, color: Color32) -> Rect {
    let galley = painter.layout_job(tracked(
        &cap_text(text),
        mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
        color,
        1.4,
    ));
    let rect = Align2::LEFT_CENTER.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// A full-width row of height `h`; returns it centred in a column of at most `MAX_W`.
fn column_row(ui: &mut Ui, h: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let w = (r.width() - 2.0 * PAD).clamp(0.0, MAX_W);
    let x = r.min.x + (r.width() - w) / 2.0;
    Rect::from_min_size(pos2(x, r.min.y), vec2(w, h))
}

/// Draw the screen into `rect`; returns what was asked.
pub fn show(ui: &mut Ui, rect: Rect, model: &ScreenModel) -> Vec<ScreenEvent> {
    let mut events = Vec::new();
    ui.painter().rect_filled(rect, 0.0, t().bg);
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), LAYOUT_TITLE_HEIGHT));
    top_bar(ui, bar, model, &mut events);
    let body = Rect::from_min_max(pos2(rect.min.x, bar.max.y), rect.max);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(body)
            .id_salt("22nd-accounts-screen")
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    egui::ScrollArea::vertical()
        .id_salt("22nd-accounts-screen-scroll")
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            heading(ui, model);
            if let Some(problem) = model.problem {
                notice(ui, problem);
            }
            if let Some(banner) = model.banner {
                notice(ui, banner);
            } else {
                for state in model.tools {
                    tool_section(ui, state, model, &mut events);
                }
                if model.tools.is_empty() {
                    notice(ui, "No Claude or Codex found on this machine.");
                }
            }
            settings_section(ui, model, &mut events);
            ui.add_space(40.0);
        });
    events
}

/// Back plate after the traffic lights, window drag over the rest.
fn top_bar(ui: &mut Ui, bar: Rect, model: &ScreenModel, events: &mut Vec<ScreenEvent>) {
    crate::chrome::drag_area(ui, bar, ui.scope_id().with("22nd-accounts-drag"));
    let x = bar.min.x + crate::chrome::traffic_lights_width(twenty2nd_os::Platform::CURRENT) + 18.0;
    let back = Rect::from_min_max(pos2(x, bar.min.y), pos2(x + 160.0, bar.max.y));
    let clicked = controls::in_rect(ui, back, false, |ui| {
        controls::plate(Action::BackFromScreen, None)
            .shortcut("esc")
            .small()
            .show(ui)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    });
    if clicked {
        events.push(ScreenEvent::Back);
    }
    if let Some(busy) = model.busy {
        ui.painter().text(
            pos2(bar.max.x - PAD, bar.center().y),
            Align2::RIGHT_CENTER,
            format!("{} {busy}", Icon::LoaderCircle),
            mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
            t().faint,
        );
    }
    hline(ui.painter(), bar.max.y - 0.5, bar.x_range(), t().rule);
}

fn heading(ui: &mut Ui, model: &ScreenModel) {
    let c = column_row(ui, 92.0);
    let painter = ui.painter();
    let title = painter.layout_job(tracked(
        "ACCOUNTS",
        fonts::side_title(),
        t().fg,
        twenty2nd_ui::tokens::FONT_SIDE_TITLE_TRACKING,
    ));
    painter.galley(pos2(c.min.x, c.min.y + 26.0), title, t().fg);
    let sub = match model.usage {
        Some(u) if u.enabled => "Sign in, pick a default and watch quota per account.",
        _ => "Sign in and pick a default per account. Quota is off.",
    };
    painter.text(
        pos2(c.min.x, c.max.y - 14.0),
        Align2::LEFT_CENTER,
        sub,
        mono(11.0),
        t().faint,
    );
}

fn notice(ui: &mut Ui, text: &str) {
    let c = column_row(ui, 40.0);
    ui.painter().text(
        pos2(c.min.x, c.center().y),
        Align2::LEFT_CENTER,
        text,
        mono(11.5),
        t().waiting,
    );
}

fn tool_section(
    ui: &mut Ui,
    state: &ToolState,
    model: &ScreenModel,
    events: &mut Vec<ScreenEvent>,
) {
    // Section head: tool name, its shared folder, and the add plate.
    let head = column_row(ui, 40.0);
    let painter = ui.painter();
    let name = caption(
        painter,
        pos2(head.min.x, head.center().y),
        state.tool.name(),
        t().fg,
    );
    painter.text(
        pos2(name.max.x + 12.0, head.center().y),
        Align2::LEFT_CENTER,
        state.tool.shared_display(),
        mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
        t().faint,
    );
    let add = controls::in_rect(ui, head, true, |ui| {
        controls::plate(Action::AddAccountRow, None)
            .small()
            .show(ui)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    });
    if add {
        events.push(ScreenEvent::Add(state.tool));
    }
    hline(ui.painter(), head.max.y - 0.5, head.x_range(), t().rule);
    if state.tool == Tool::Claude {
        let note = column_row(ui, 26.0);
        ui.painter().text(
            pos2(note.min.x + 14.0, note.center().y),
            Align2::LEFT_CENTER,
            crate::sidebar::fit(
                ui.painter(),
                MCP_NOTE,
                mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
                note.width() - 28.0,
            ),
            mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
            t().faint,
        );
        hline(ui.painter(), note.max.y - 0.5, note.x_range(), t().rule2);
    }
    let rows = std::iter::once(Row {
        state,
        account: None,
    })
    .chain(state.accounts.iter().map(|a| Row {
        state,
        account: Some(a),
    }));
    for row in rows {
        account_row(ui, &row, model, events);
    }
    ui.add_space(20.0);
}

fn account_row(ui: &mut Ui, row: &Row, model: &ScreenModel, events: &mut Vec<ScreenEvent>) {
    let tool = row.state.tool;
    let entry = model
        .usage
        .and_then(|u| u.entries.iter().find(|e| e.target == row.target()));
    let cell = if model.usage.is_some() {
        quota::cell(entry)
    } else {
        QuotaCell::Dash {
            reason: "usage quota is not available".to_owned(),
        }
    };
    let windows = match &cell {
        QuotaCell::Bars { windows, .. } => windows.len().max(1),
        QuotaCell::Dash { .. } => 1,
    };
    let diverged = row.diverged();
    let h = ROW_MIN_H.max(windows as f32 * WINDOW_H + 28.0);
    let c = column_row(ui, h);
    let left = Rect::from_min_max(c.min, pos2(c.max.x - QUOTA_W, c.max.y));
    let right = Rect::from_min_max(pos2(c.max.x - QUOTA_W, c.min.y), c.max);
    if row.selected() {
        ui.painter().rect_filled(
            Rect::from_min_size(c.min, vec2(2.0, c.height())),
            0.0,
            t().fg,
        );
    }
    // Line 1: icon, name, status badge, default marker.
    let line1 = Rect::from_min_size(
        pos2(left.min.x + 14.0, left.min.y + 10.0),
        vec2(left.width() - 14.0, 24.0),
    );
    controls::in_rect(ui, line1, false, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let icon = if row.account.is_some() {
            Icon::UserRound
        } else {
            Icon::Monitor
        };
        ui.label(
            RichText::new(icon.to_string())
                .font(fonts::icon(13.0))
                .color(t().faint),
        );
        let name = ui.add(
            egui::Label::new(
                RichText::new(row.name())
                    .font(if row.selected() {
                        fonts::strong(12.5)
                    } else {
                        fonts::body()
                    })
                    .color(if row.selected() { t().fg } else { t().dim }),
            )
            .truncate()
            .selectable(false),
        );
        name.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Label,
                true,
                format!("{} {}", tool.name(), row.name()),
            )
        });
        match row.account {
            None => {
                badge(ui, BadgeKind::System);
            }
            Some(_) => {
                badge(ui, controls::account_badge(row.status()));
            }
        }
        if row.selected() {
            ui.label(
                RichText::new(format!("{} default", Icon::Check))
                    .font(mono(twenty2nd_ui::tokens::FONT_CAP_SIZE))
                    .color(t().fg),
            );
        }
    });
    // Line 2: e-mail / status text.
    let detail = row.detail();
    if !detail.is_empty() {
        let color = match row.status() {
            Some(AccountStatus::SignedOut) => t().waiting,
            _ => t().faint,
        };
        ui.painter().text(
            pos2(left.min.x + 14.0 + 21.0, left.min.y + 44.0),
            Align2::LEFT_CENTER,
            crate::sidebar::fit(
                ui.painter(),
                &detail,
                mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
                left.width() - 14.0 - 21.0 - 8.0,
            ),
            mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
            color,
        );
    }
    // Line 3: actions.
    let actions = Rect::from_min_size(
        pos2(left.min.x + 14.0 + 12.0, left.max.y - 32.0),
        vec2(left.width() - 26.0, 22.0),
    );
    let signed_out = matches!(row.status(), Some(AccountStatus::SignedOut));
    let signed_in = matches!(row.status(), Some(AccountStatus::SignedIn { .. }));
    controls::in_rect(ui, actions, false, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if !row.selected() && controls::button(ui, Action::SetDefault, true).clicked() {
            events.push(ScreenEvent::Action(AccountAction::Select(
                tool,
                row.selection(),
            )));
        }
        let Some(account) = row.account else {
            return;
        };
        if signed_out {
            if controls::button(ui, Action::LogIn, true).clicked() {
                events.push(ScreenEvent::Action(AccountAction::LogIn(
                    tool,
                    account.id.clone(),
                )));
            }
        } else if controls::button(ui, Action::LogInInline, true).clicked() {
            events.push(ScreenEvent::Action(AccountAction::LogIn(
                tool,
                account.id.clone(),
            )));
        }
        if signed_in && controls::button(ui, Action::LogOutInline, true).clicked() {
            events.push(ScreenEvent::Action(AccountAction::LogOut(
                tool,
                account.id.clone(),
            )));
        }
        if controls::button(ui, Action::RemoveAccountInline, true).clicked() {
            events.push(ScreenEvent::AskRemove(account.clone()));
        }
    });
    quota_cell(
        ui,
        right,
        &cell,
        model.now,
        row.account.is_none() && tool == Tool::Claude,
    );
    hline(ui.painter(), c.max.y - 0.5, c.x_range(), t().rule2);
    // One warning band per diverged entry.
    let mut ids = Vec::new();
    for name in diverged {
        let w = column_row(ui, 34.0);
        let text = diverged_text(name);
        ui.painter().text(
            pos2(w.min.x + 14.0, w.center().y),
            Align2::LEFT_CENTER,
            format!("{}  {text}", Icon::TriangleAlert),
            mono(11.0),
            t().waiting,
        );
        let clicked = controls::in_rect(ui, w, true, |ui| {
            controls::button(ui, Action::Reshare, true).clicked()
        });
        if clicked {
            ids.push(name.clone());
        }
        hline(ui.painter(), w.max.y - 0.5, w.x_range(), t().rule2);
    }
    if let Some(a) = row.account {
        for name in ids {
            events.push(ScreenEvent::Action(AccountAction::Relink(
                tool,
                a.id.clone(),
                name,
            )));
        }
    }
}

/// Bar colour by how full the window is.
pub fn bar_color(pct: u8) -> Color32 {
    quota::level_color(pct)
}

fn quota_cell(ui: &mut Ui, rect: Rect, cell: &QuotaCell, now: SystemTime, _system_claude: bool) {
    let x0 = rect.min.x + 12.0;
    match cell {
        QuotaCell::Dash { reason } => {
            let at = pos2(x0, rect.min.y + 20.0);
            let r = ui
                .painter()
                .text(at, Align2::LEFT_CENTER, "—", mono(12.0), t().faint);
            let hit = Rect::from_min_size(r.min, vec2(QUOTA_W - 12.0, 24.0));
            ui.interact(
                hit,
                ui.scope_id().with(("22nd-quota-dash", rect.min.y as i32)),
                Sense::hover(),
            )
            .on_hover_text(reason);
            ui.painter().text(
                pos2(x0 + 22.0, rect.min.y + 20.0),
                Align2::LEFT_CENTER,
                crate::sidebar::fit(
                    ui.painter(),
                    reason,
                    mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
                    QUOTA_W - 40.0,
                ),
                mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
                t().faint,
            );
        }
        QuotaCell::Bars { windows, updated } => {
            for (i, w) in windows.iter().enumerate() {
                let y = rect.min.y + 20.0 + i as f32 * WINDOW_H;
                window_line(ui, x0, y, w, now);
            }
            let _ = updated;
        }
    }
}

fn window_line(ui: &mut Ui, x0: f32, y: f32, w: &Window, now: SystemTime) {
    let painter = ui.painter();
    painter.text(
        pos2(x0, y),
        Align2::LEFT_CENTER,
        crate::sidebar::fit(
            painter,
            &w.label,
            mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
            52.0,
        ),
        mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
        t().dim,
    );
    let bar = Rect::from_min_size(pos2(x0 + 58.0, y - BAR_H / 2.0), vec2(BAR_W, BAR_H));
    painter.rect_filled(bar, 0.0, t().surface);
    let fill = Rect::from_min_size(bar.min, vec2(BAR_W * f32::from(w.used_pct) / 100.0, BAR_H));
    painter.rect_filled(fill, 0.0, bar_color(w.used_pct));
    painter.text(
        pos2(bar.max.x + 8.0, y),
        Align2::LEFT_CENTER,
        format!("{}%", w.used_pct),
        mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
        t().fg,
    );
    let reset = quota::reset_text(w.resets_at, now);
    painter.text(
        pos2(bar.max.x + 48.0, y),
        Align2::LEFT_CENTER,
        reset,
        mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
        t().faint,
    );
}

fn settings_section(ui: &mut Ui, model: &ScreenModel, events: &mut Vec<ScreenEvent>) {
    let head = column_row(ui, 40.0);
    caption(
        ui.painter(),
        pos2(head.min.x, head.center().y),
        "usage quota",
        t().fg,
    );
    let updated = model
        .usage
        .and_then(|u| quota::last_updated(&u.entries))
        .map(|t| format!("updated {}", quota::clock_of(t)))
        .unwrap_or_else(|| "updated —".to_owned());
    let refresh = controls::in_rect(ui, head, true, |ui| {
        let clicked = controls::plate(Action::RefreshQuota, None)
            .small()
            .show(ui)
            .on_hover_text("Asks for fresh numbers; the service spaces and backs off requests")
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
        ui.add_space(8.0);
        ui.label(
            RichText::new(updated)
                .font(mono(twenty2nd_ui::tokens::FONT_CAP_SIZE))
                .color(t().faint),
        );
        clicked
    });
    if refresh {
        events.push(ScreenEvent::RefreshQuota);
    }
    hline(ui.painter(), head.max.y - 0.5, head.x_range(), t().rule);
    let (enabled, keychain) = model
        .usage
        .map_or((false, false), |u| (u.enabled, u.claude_keychain));
    let available = model.usage.is_some();
    if let Some(on) = switch_row(
        ui,
        "Usage quota",
        "Shows how much of each account's 5h / weekly limit is used.",
        enabled,
        available,
        56.0,
    ) {
        events.push(ScreenEvent::SetEnabled(on));
    }
    if let Some(on) = switch_row(
        ui,
        "Read Claude token from Keychain",
        KEYCHAIN_NOTE,
        keychain,
        available,
        84.0,
    ) {
        events.push(ScreenEvent::SetClaudeKeychain(on));
    }
}

/// A row with a label, a note under it and an ON / OFF switch at the right. `Some(new)` when
/// clicked.
fn switch_row(
    ui: &mut Ui,
    label: &str,
    note: &str,
    on: bool,
    enabled: bool,
    h: f32,
) -> Option<bool> {
    let c = column_row(ui, h);
    ui.painter().rect_filled(c, 0.0, t().card);
    let switch_w = 64.0;
    let text_w = c.width() - switch_w - 3.0 * 14.0;
    ui.painter().text(
        pos2(c.min.x + 14.0, c.min.y + 18.0),
        Align2::LEFT_CENTER,
        label,
        fonts::strong(12.5),
        t().fg,
    );
    let galley = ui.painter().layout(
        note.to_owned(),
        mono(twenty2nd_ui::tokens::FONT_CAP_SIZE),
        t().faint,
        text_w,
    );
    ui.painter()
        .galley(pos2(c.min.x + 14.0, c.min.y + 32.0), galley, t().faint);
    let sw = Rect::from_min_size(
        pos2(c.max.x - 14.0 - switch_w, c.min.y + 8.0),
        vec2(switch_w, 22.0),
    );
    let resp = ui.interact(
        sw,
        ui.scope_id().with(("22nd-switch", label)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, label));
    let (fill, fg, text) = if on {
        (t().running, t().ink_on(t().running), "ON")
    } else {
        (t().surface, t().dim, "OFF")
    };
    let fill = if enabled { fill } else { t().surface };
    ui.painter().rect_filled(sw, 0.0, fill);
    let galley = ui.painter().layout_job(tracked(
        text,
        fonts::strong(twenty2nd_ui::tokens::FONT_CAP_SIZE),
        fg,
        FONT_CAP_TRACKING,
    ));
    let at = Align2::CENTER_CENTER.anchor_size(sw.center(), galley.size());
    ui.painter().galley(at.min, galley, fg);
    hline(ui.painter(), c.max.y - 0.5, c.x_range(), t().rule2);
    if enabled
        && resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        Some(!on)
    } else {
        None
    }
}

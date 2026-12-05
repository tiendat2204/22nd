//! The Settings Accounts page (spec section 7, mockup `#p-accounts`): one section per
//! installed tool with a card holding a block per account (logo, name, status, Use / In use,
//! its quota bars, its actions) and an "Add account" row, then the Options card (status-bar
//! quota, warning level, the usage-quota switches, refresh). Drawn with the Settings rows.
//! Pure drawing: [`page`] reads a [`ScreenModel`] and returns [`ScreenEvent`]s; the panel
//! runs them (nothing here calls `AccountsHome` or the usage service, so nothing here can
//! block the UI thread). Never reads credentials.

use std::time::SystemTime;

use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Id, Rect, Sense, Ui, Vec2};
use twenty2nd_accounts::{Account, AccountStatus, Selection, Tool};
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::logos::Logo;
use twenty2nd_usage::{AccountRef, ServiceConfig, UsageEntry, UsageTarget, LABEL_5H, LABEL_WEEK};

use crate::accounts_view::{diverged_text, status_text, AccountAction, ToolState};
use crate::draw::mono;
use crate::quota::{self, Bar, QuotaCell};
use crate::settings_window::rows::{self, ButtonKind, Rows, BUTTON_RADIUS};
use crate::theme::t;

/// The note under the Keychain switch (spec, "Quota Claude").
pub const KEYCHAIN_NOTE: &str = "Reads each Claude account's token from the macOS Keychain only to fetch usage. Never stored or sent elsewhere. If macOS asks, choose Allow — not Always Allow.";

/// Shown in the Claude card: MCP servers live in the system account.
pub const MCP_NOTE: &str =
    "MCP servers: add them with the system account; 22nd copies them to every account.";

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

const LOGO: f32 = 16.0;
/// Text column of a block: right of the logo.
const TEXT_X: f32 = LOGO + 8.0;
const NAME_SIZE: f32 = 13.0;
const SMALL: f32 = 11.5;
const BTN_H: f32 = 24.0;
const BAR_LINE_H: f32 = 20.0;
const BAR_H: f32 = 6.0;
const BAR_LABEL_W: f32 = 84.0;
const PCT_W: f32 = 44.0;
const RESET_W: f32 = 112.0;

/// What the usage service knows, copied out for one frame.
#[derive(Debug, Clone)]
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

/// One account block.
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

/// The section title and the block's search label.
fn display_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => "Claude",
        Tool::Codex => "Codex",
    }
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

/// Draw the page with `rows`; returns what was asked.
pub fn page(ui: &mut Ui, rows: &mut Rows, model: &ScreenModel) -> Vec<ScreenEvent> {
    let mut events = Vec::new();
    if model.busy.is_some() || model.problem.is_some() || model.banner.is_some() {
        rows::card(ui, rows, |ui, rows| {
            if let Some(busy) = model.busy {
                rows::info_row(ui, rows, "In progress", Some(busy), "");
            }
            if let Some(problem) = model.problem {
                if rows::button_row(
                    ui,
                    rows,
                    "Login failed",
                    Some(problem),
                    &[("Dismiss", ButtonKind::Plain)],
                )
                .is_some()
                {
                    events.push(ScreenEvent::DismissProblem);
                }
            }
            if let Some(banner) = model.banner {
                rows::info_row(ui, rows, "Accounts unavailable", Some(banner), "");
            }
        });
    }
    if model.banner.is_none() {
        for state in model.tools {
            tool_section(ui, rows, state, model, &mut events);
        }
        if model.tools.is_empty() {
            rows::card(ui, rows, |ui, rows| {
                rows::info_row(
                    ui,
                    rows,
                    "No tools found",
                    Some("No Claude or Codex found on this machine."),
                    "",
                );
            });
        }
    }
    options(ui, rows, model, &mut events);
    events
}

fn tool_section(
    ui: &mut Ui,
    rows: &mut Rows,
    state: &ToolState,
    model: &ScreenModel,
    events: &mut Vec<ScreenEvent>,
) {
    let title = display_name(state.tool);
    let quota_on = model.usage.is_some_and(|u| u.enabled);
    if state.tool == Tool::Claude && quota_on {
        rows::section_sub(ui, rows, title, &refresh_note());
    } else {
        rows::section(ui, rows, title);
    }
    rows::card(ui, rows, |ui, rows| {
        if state.tool == Tool::Claude {
            rows::info_row(ui, rows, "MCP servers", Some(MCP_NOTE), "");
        }
        let blocks = std::iter::once(Row {
            state,
            account: None,
        })
        .chain(state.accounts.iter().map(|a| Row {
            state,
            account: Some(a),
        }));
        for row in blocks {
            rows::block(ui, rows, title, |ui| account_block(ui, &row, model, events));
        }
        if rows::button_row(
            ui,
            rows,
            "Add account",
            None,
            &[("Add…", ButtonKind::Primary)],
        )
        .is_some()
        {
            events.push(ScreenEvent::Add(state.tool));
        }
    });
}

/// A plain button (mockup `.btn`) at `rect`; true when clicked.
fn button(ui: &mut Ui, rect: Rect, text: &str, id: Id) -> bool {
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let fill = if resp.hovered() {
        t().secondary_hover
    } else {
        t().surface
    };
    let painter = ui.painter();
    painter.rect_filled(rect, BUTTON_RADIUS, fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        mono(12.0),
        t().ink_on(fill),
    );
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn button_w(ui: &Ui, text: &str) -> f32 {
    crate::draw::width(ui.painter(), text, mono(12.0)) + 20.0
}

/// One account: header (logo, name, status, Use / In use), its bars, its notes and actions.
fn account_block(ui: &mut Ui, row: &Row, model: &ScreenModel, events: &mut Vec<ScreenEvent>) {
    let tool = row.state.tool;
    let w = ui.available_width();
    let base = Id::unique(("22nd-accounts-block", tool.name(), row.selection_key()));

    // Header.
    let (head, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let painter = ui.painter().clone();
    let logo = match tool {
        Tool::Claude => Logo::Claude,
        Tool::Codex => Logo::OpenAi,
    };
    let px = if ui.ctx().pixels_per_point() >= 1.5 {
        32
    } else {
        16
    };
    let tex = twenty2nd_ui::logos::texture(ui.ctx(), logo, px, t().dark);
    let logo_r = Rect::from_min_size(pos2(head.min.x, head.min.y + 2.0), Vec2::splat(LOGO));
    painter.image(
        tex.id(),
        logo_r,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    // Right: In use, or Use.
    let right_w = if row.selected() {
        let r = painter.text(
            pos2(head.max.x, head.min.y + 10.0),
            Align2::RIGHT_CENTER,
            "In use",
            mono(12.0),
            t().dim,
        );
        r.width()
    } else {
        let bw = button_w(ui, "Use");
        let b = Rect::from_min_size(pos2(head.max.x - bw, head.min.y), vec2(bw, BTN_H));
        if button(ui, b, "Use", base.with("use")) {
            events.push(ScreenEvent::Action(AccountAction::Select(
                tool,
                row.selection(),
            )));
        }
        bw
    };
    let text_room = (head.width() - TEXT_X - right_w - 12.0).max(20.0);
    let name = row.name();
    let name_font = fonts::strong(NAME_SIZE);
    painter.text(
        pos2(head.min.x + TEXT_X, head.min.y + 10.0),
        Align2::LEFT_CENTER,
        crate::sidebar::fit(&painter, &name, name_font.clone(), text_room),
        name_font,
        t().fg,
    );
    let name_hit =
        Rect::from_min_size(pos2(head.min.x, head.min.y), vec2(TEXT_X + text_room, 20.0));
    ui.interact(name_hit, base.with("name"), Sense::hover())
        .widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{} {name}", tool.name()))
        });
    let detail = row.detail();
    if !detail.is_empty() {
        let color = match row.status() {
            Some(AccountStatus::SignedOut) => t().waiting,
            _ => t().faint,
        };
        painter.text(
            pos2(head.min.x + TEXT_X, head.min.y + 27.0),
            Align2::LEFT_CENTER,
            crate::sidebar::fit(&painter, &detail, mono(SMALL), text_room),
            mono(SMALL),
            color,
        );
    }

    // Bars.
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
    ui.add_space(6.0);
    match &cell {
        QuotaCell::Bars { windows, .. } => {
            for w in windows {
                bar_line(
                    ui,
                    &Bar {
                        label: w.label.clone(),
                        pct: Some(w.used_pct),
                        resets_at: w.resets_at,
                    },
                    model.now,
                );
            }
        }
        QuotaCell::Dash { reason } => {
            for label in [LABEL_5H, LABEL_WEEK] {
                bar_line(
                    ui,
                    &Bar {
                        label: label.to_owned(),
                        pct: None,
                        resets_at: None,
                    },
                    model.now,
                );
            }
            let (line, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
            let painter = ui.painter();
            painter.text(
                pos2(line.min.x + TEXT_X, line.center().y),
                Align2::LEFT_CENTER,
                crate::sidebar::fit(painter, reason, mono(SMALL), w - TEXT_X),
                mono(SMALL),
                t().faint,
            );
        }
    }

    // Diverged entries: a note and Re-share each.
    for name in row.diverged() {
        ui.add_space(4.0);
        let (line, _) = ui.allocate_exact_size(vec2(w, BTN_H), Sense::hover());
        let bw = button_w(ui, "Re-share");
        let b = Rect::from_min_size(pos2(line.max.x - bw, line.min.y), vec2(bw, BTN_H));
        let painter = ui.painter();
        painter.text(
            pos2(line.min.x + TEXT_X, line.center().y),
            Align2::LEFT_CENTER,
            crate::sidebar::fit(
                painter,
                &format!("{}  {}", Icon::TriangleAlert, diverged_text(name)),
                mono(SMALL),
                line.width() - TEXT_X - bw - 8.0,
            ),
            mono(SMALL),
            t().waiting,
        );
        if button(ui, b, "Re-share", base.with(("reshare", name))) {
            if let Some(a) = row.account {
                events.push(ScreenEvent::Action(AccountAction::Relink(
                    tool,
                    a.id.clone(),
                    name.clone(),
                )));
            }
        }
    }

    // Actions (22nd accounts only).
    let Some(account) = row.account else {
        return;
    };
    ui.add_space(6.0);
    let (line, _) = ui.allocate_exact_size(vec2(w, BTN_H), Sense::hover());
    let signed_in = matches!(row.status(), Some(AccountStatus::SignedIn { .. }));
    let mut x = line.min.x + TEXT_X;
    let mut next = |ui: &mut Ui, text: &str, key: &str| -> bool {
        let bw = button_w(ui, text);
        let b = Rect::from_min_size(pos2(x, line.min.y), vec2(bw, BTN_H));
        x += bw + 6.0;
        button(ui, b, text, base.with(key))
    };
    if next(ui, "Log in", "login") {
        events.push(ScreenEvent::Action(AccountAction::LogIn(
            tool,
            account.id.clone(),
        )));
    }
    if signed_in && next(ui, "Log out", "logout") {
        events.push(ScreenEvent::Action(AccountAction::LogOut(
            tool,
            account.id.clone(),
        )));
    }
    if next(ui, "Remove…", "remove") {
        events.push(ScreenEvent::AskRemove(account.clone()));
    }
}

impl Row<'_> {
    /// A stable key for the block's widget ids.
    fn selection_key(&self) -> String {
        self.account
            .map_or_else(|| "system".to_owned(), |a| a.id.to_string())
    }
}

/// One window: label, bar, percent coloured by level (`—` in `faint` on a grey empty bar
/// when unknown), time to reset (none without `resets_at`).
fn bar_line(ui: &mut Ui, b: &Bar, now: SystemTime) {
    let w = ui.available_width();
    let (line, _) = ui.allocate_exact_size(vec2(w, BAR_LINE_H), Sense::hover());
    let painter = ui.painter();
    let x0 = line.min.x + TEXT_X;
    let y = line.center().y;
    painter.text(
        pos2(x0, y),
        Align2::LEFT_CENTER,
        crate::sidebar::fit(painter, &b.label, mono(SMALL), BAR_LABEL_W - 6.0),
        mono(SMALL),
        t().dim,
    );
    let bar_x = x0 + BAR_LABEL_W;
    let bar_w = (line.max.x - bar_x - PCT_W - RESET_W).max(40.0);
    let bar = Rect::from_min_size(pos2(bar_x, y - BAR_H / 2.0), vec2(bar_w, BAR_H));
    quota::draw_bar(painter, bar, b.pct);
    let (text, color) = match b.pct {
        Some(p) => (format!("{p}%"), quota::level_color(p)),
        None => ("—".to_owned(), t().faint),
    };
    painter.text(
        pos2(bar.max.x + PCT_W - 4.0, y),
        Align2::RIGHT_CENTER,
        text,
        mono(SMALL),
        color,
    );
    let reset = quota::reset_text(b.resets_at, now);
    if !reset.is_empty() {
        painter.text(
            pos2(line.max.x, y),
            Align2::RIGHT_CENTER,
            crate::sidebar::fit(painter, &reset, mono(SMALL), RESET_W - 8.0),
            mono(SMALL),
            t().faint,
        );
    }
}

fn options(ui: &mut Ui, rows: &mut Rows, model: &ScreenModel, events: &mut Vec<ScreenEvent>) {
    rows::section(ui, rows, "Options");
    rows::card(ui, rows, |ui, rows| {
        let mut show = model.options.show_in_status_bar;
        if rows::toggle_row(ui, rows, "Show quota in status bar", None, &mut show) {
            events.push(ScreenEvent::ShowQuota(show));
        }
        let mut level = model.options.warning_level;
        let labels = warning_options(level);
        let choices: Vec<(u8, &str)> = labels.iter().map(|(p, s)| (*p, s.as_str())).collect();
        if rows::dropdown_row(
            ui,
            rows,
            "Quota warning level",
            Some("Yellow dot on ⚙"),
            &mut level,
            &choices,
        ) {
            events.push(ScreenEvent::WarningLevel(level));
        }
        if let Some(usage) = model.usage {
            let mut enabled = usage.enabled;
            if rows::toggle_row(
                ui,
                rows,
                "Usage quota",
                Some("Shows how much of each account's 5h / weekly limit is used."),
                &mut enabled,
            ) {
                events.push(ScreenEvent::SetEnabled(enabled));
            }
            if model.options.keychain_row {
                let mut keychain = usage.claude_keychain;
                if rows::toggle_row(
                    ui,
                    rows,
                    "Read Claude token from Keychain",
                    Some(KEYCHAIN_NOTE),
                    &mut keychain,
                ) {
                    events.push(ScreenEvent::SetClaudeKeychain(keychain));
                }
            }
        }
        let updated = model
            .usage
            .and_then(|u| quota::last_updated(&u.entries))
            .map(|t| format!("updated {}", quota::clock_of(t)))
            .unwrap_or_else(|| "updated —".to_owned());
        if rows::button_row(
            ui,
            rows,
            "Quota",
            Some(&updated),
            &[("Refresh", ButtonKind::Plain)],
        )
        .is_some()
        {
            events.push(ScreenEvent::RefreshQuota);
        }
    });
}

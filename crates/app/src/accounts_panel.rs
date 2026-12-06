//! The accounts panel lives in `twenty2nd_core::accounts::panel` (every `AccountsHome` call
//! runs on its own job thread, never the UI thread). This file draws it with egui: the
//! Settings Accounts page, the add / remove / log-out band and the ⚙ popover's picker.
//! Statuses and e-mails live only in memory and are never logged.

use std::time::SystemTime;

use eframe::egui::{self, Rect};

use crate::accounts_screen::{self, QuotaOptions, ScreenEvent, ScreenModel};
use crate::accounts_view::{self, ToolState};
use crate::settings_window::rows::Rows;

pub use twenty2nd_core::accounts::panel::*;

/// Draw the Settings Accounts page with `rows`, run what was asked, then the open band
/// docked at the bottom of the page's visible content. Esc closes an open band (and is
/// consumed, so Settings stays open).
pub fn page_ui(
    panel: &mut AccountsPanel,
    ui: &mut egui::Ui,
    rows: &mut Rows,
    options: &mut QuotaOptions,
) {
    let states: Vec<ToolState> = panel.states().into_iter().filter(|s| s.installed).collect();
    let usage = panel.usage_model();
    let busy = panel.busy().map(str::to_owned);
    let model = ScreenModel {
        tools: &states,
        usage: usage.as_ref(),
        busy: busy.as_deref(),
        banner: panel.screen_notice(),
        problem: panel.problem(),
        now: SystemTime::now(),
        options: *options,
    };
    let events = accounts_screen::page(ui, rows, &model);
    for event in events {
        match event {
            ScreenEvent::ShowQuota(on) => options.show_in_status_bar = on,
            ScreenEvent::WarningLevel(pct) => options.warning_level = pct,
            event => panel.screen_event(event),
        }
    }
    // The visible part of the page (the scroll area's viewport), not its whole content.
    let area = ui.clip_rect();
    let ctx = ui.ctx().clone();
    dialog_ui(panel, &ctx, area);
}

/// Draw the add / remove band, if one is open, docked at the bottom of `area`. Esc
/// closes the band (and nothing else: it is consumed).
pub fn dialog_ui(panel: &mut AccountsPanel, ctx: &egui::Context, area: Rect) {
    if !panel.can_pick() {
        return;
    }
    if panel.has_dialog()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        panel.cancel_dialog();
        return;
    }
    for a in accounts_view::dialog_ui(panel.view_mut(), ctx, area) {
        panel.act(a);
    }
}

/// The open picker's rows for `state`'s tool, drawn where `ui` is (the ⚙ popover); a
/// click selects that login.
pub fn picker_ui(panel: &mut AccountsPanel, ui: &mut egui::Ui, state: &ToolState) {
    if !panel.can_pick() {
        return;
    }
    for a in accounts_view::picker_ui(panel.view_mut(), ui, state) {
        panel.act(a);
    }
}

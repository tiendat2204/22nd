//! The Notifications page: only what `NotifyConfig` backs, written through the
//! [`SettingsHooks`](crate::settings_window::SettingsHooks) notify hook.

use gpui::Context;
use twenty2nd_core::notify::StatusAction;

use super::PageCx;
use crate::settings_window::rows::{card, section, toggle_row};
use crate::settings_window::{hooks, SettingsView};

pub fn show(p: &mut PageCx, cx: &mut Context<SettingsView>) {
    let chip = hooks::notify_chip(cx);
    section(p.rows, "Agents");
    card(p.rows, |rows, c| {
        c.push(toggle_row(
            rows,
            "Notifications",
            Some("When an agent waits for you or finishes"),
            chip.notifications,
            |on, _, cx| hooks::set_notify(StatusAction::Notifications, on, cx),
        ));
        c.push(toggle_row(
            rows,
            "Claude",
            None,
            chip.claude,
            |on, _, cx| hooks::set_notify(StatusAction::Claude, on, cx),
        ));
        c.push(toggle_row(rows, "Codex", None, chip.codex, |on, _, cx| {
            hooks::set_notify(StatusAction::Codex, on, cx)
        }));
    });
    rex_rows(p, cx);
}

/// Rex adopt (G4): "Program activity" (the state × channel grid) and "Terminal
/// notifications" after the Agents card. Scaffold (A2): no rows yet.
fn rex_rows(_p: &mut PageCx, _cx: &mut Context<SettingsView>) {}

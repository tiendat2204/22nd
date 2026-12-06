//! The egui drawing of the daemon gate and the quit confirmation (their state lives in
//! `twenty2nd_core::daemon`): a full-width error band with Retry and, only when no daemon runs
//! at all, "Run without daemon". Never a silent fallback (owner decision after the M1-M3
//! review). Once terminals run in the app process, quitting asks first.

#[cfg(unix)]
use eframe::egui::Color32;
use eframe::egui::{self, RichText};
use twenty2nd_core::daemon::quit::{quit_message, QuitGuard};
#[cfg(unix)]
use twenty2nd_core::daemon::wiring::{FailureKind, Wiring};
#[cfg(unix)]
use twenty2nd_core::daemon::{gate::RUN_WITHOUT_DAEMON, DaemonGate, GateAction};

use crate::theme::t;

/// Error band background (dark red), its accent, and its text: a self-consistent dark band in
/// either theme (22nd Dark's `fg` and `dim` on the dark red), so it reads on Light's page too.
/// The page around it and its border follow the theme.
#[cfg(unix)]
const BAND_BG: Color32 = Color32::from_rgb(0x3b, 0x0d, 0x0d);
#[cfg(unix)]
const BAND_ACCENT: Color32 = Color32::from_rgb(0xf8, 0x71, 0x71);
#[cfg(unix)]
const BAND_TEXT: Color32 = Color32::from_rgb(0xf4, 0xf4, 0xf5);
#[cfg(unix)]
const BAND_DETAIL: Color32 = Color32::from_rgb(0xc4, 0xc4, 0xcc);

/// Draw the band across the top of the window; returns the wiring once the app can start.
#[cfg(unix)]
pub fn gate_ui(gate: &mut DaemonGate, ui: &mut egui::Ui) -> Option<Wiring> {
    if let Some(w) = gate.poll() {
        return Some(w);
    }
    if ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(e, egui::Event::Key { key: egui::Key::Q, pressed: true, modifiers, .. } if modifiers.mac_cmd)
        })
    }) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t().bg);
    let (headline, body) = gate.copy();
    let mut action = None;
    egui::Frame::NONE
        .fill(BAND_BG)
        .stroke(egui::Stroke::new(1.0, t().surface))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(full.width() - 32.0);
            ui.label(RichText::new(headline).color(BAND_ACCENT).strong());
            ui.label(RichText::new(body).color(BAND_TEXT));
            ui.label(
                RichText::new(gate.failure_message())
                    .color(BAND_DETAIL)
                    .small(),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let busy = gate.busy();
                let retry = match (gate.failure_kind(), busy) {
                    (_, true) => "Connecting…",
                    (FailureKind::Unreachable, false) => "Retry",
                    (FailureKind::Refused, false) => "Retry upgrade",
                };
                if ui.add_enabled(!busy, egui::Button::new(retry)).clicked() {
                    action = Some(GateAction::Retry);
                }
                if gate.offers_in_process()
                    && ui
                        .add_enabled(!busy, egui::Button::new(RUN_WITHOUT_DAEMON))
                        .clicked()
                {
                    action = Some(GateAction::RunWithoutDaemon);
                }
            });
        });
    let waker = crate::egui_adapt::waker(ui.ctx());
    action.and_then(|a| gate.act(a, Some(&waker)))
}

/// The confirmation, while asking. Quit closes the window.
pub fn quit_ui(guard: &mut QuitGuard, ctx: &egui::Context) {
    let Some(n) = guard.asking() else {
        return;
    };
    let mut choice = None;
    egui::Modal::new(egui::Id::unique("22nd-quit-in-process"))
        .frame(
            egui::Frame::NONE
                .fill(t().bg)
                .stroke(egui::Stroke::new(1.0, t().surface))
                .inner_margin(egui::Margin::same(20)),
        )
        .show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new("Quit 22nd?").color(t().fg).strong());
            ui.label(RichText::new(quit_message(n)).color(t().dim));
            ui.horizontal(|ui| {
                if ui.button("Quit").clicked() {
                    choice = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    choice = Some(false);
                }
            });
        });
    match choice {
        Some(true) => {
            guard.confirm();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        Some(false) => guard.cancel(),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    /// The band is a dark pair in both themes: Dark's text colours, readable on its red.
    #[cfg(unix)]
    #[test]
    fn band_text_is_dark_themes_and_reads() {
        use super::*;
        use twenty2nd_ui::theme::{contrast, dark};
        assert_eq!((BAND_TEXT, BAND_DETAIL), (dark().fg, dark().dim));
        for c in [BAND_TEXT, BAND_DETAIL, BAND_ACCENT] {
            assert!(contrast(c, BAND_BG) >= 4.5, "{c:?}");
        }
    }
}

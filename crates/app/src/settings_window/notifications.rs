//! The Notifications page: only what `NotifyConfig` backs (spec call 5).

use eframe::egui;

use super::rows::{card, section, toggle_row};
use super::PageCx;

/// Every row label this page draws (the search index).
#[cfg(test)]
pub const LABELS: &[&str] = twenty2nd_core::settings_nav::NOTIFICATIONS_LABELS;

pub fn show(ui: &mut egui::Ui, cx: &mut PageCx) {
    let rows = &mut *cx.rows;
    let notify = &mut *cx.notify;
    let chip = notify.chip();
    section(ui, rows, "Agents");
    card(ui, rows, |ui, rows| {
        let mut on = chip.notifications;
        if toggle_row(
            ui,
            rows,
            "Notifications",
            Some("When an agent waits for you or finishes"),
            &mut on,
        ) {
            notify.update_config(|c| c.notifications_enabled = on);
        }
        let mut claude = chip.claude;
        if toggle_row(ui, rows, "Claude", None, &mut claude) {
            notify.update_config(|c| c.notify_claude = claude);
        }
        let mut codex = chip.codex;
        if toggle_row(ui, rows, "Codex", None, &mut codex) {
            notify.update_config(|c| c.notify_codex = codex);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::interface::tests::Fx;
    use super::*;

    #[test]
    fn notification_rows_follow_notify_config() {
        let mut fx = Fx::new(show);
        fx.notify_saves_to_root();
        fx.toggle("Claude");
        fx.toggle("Notifications");
        assert!(!fx.notify.chip().claude && !fx.notify.chip().notifications);
        assert!(fx.notify.chip().codex);
        let c = fx.saved_notify(|c| !c.notify_claude && !c.notifications_enabled);
        assert!(!c.notify_claude && !c.notifications_enabled && c.notify_codex);
        // The rows redraw from the config: Codex off shows after toggling it.
        let mut fx = Fx::new(show);
        fx.toggle("Codex");
        assert!(!fx.notify.chip().codex);
    }

    #[test]
    fn no_unbacked_notification_rows() {
        let mut fx = Fx::new(show);
        fx.run(vec![]);
        assert_eq!(fx.recorded(), ["Notifications", "Claude", "Codex"]);
        assert_eq!(LABELS, fx.recorded());
    }
}

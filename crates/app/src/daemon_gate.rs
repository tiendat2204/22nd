//! When the daemon cannot be used at startup: a full-width error band with Retry and (only
//! when no daemon runs at all) "Run without daemon". Never a silent fallback (owner decision
//! after the M1-M3 review). Once terminals run in the app process, quitting asks first.

//!
//! The gate needs a daemon (Unix only): Windows starts in-process until W2 and keeps only the
//! quit confirmation.

#[cfg(unix)]
use std::sync::mpsc::{self, Receiver};
#[cfg(unix)]
use std::sync::Arc;

#[cfg(unix)]
use eframe::egui::Color32;
use eframe::egui::{self, RichText};
#[cfg(unix)]
use twenty2nd_client::Workspace;
#[cfg(unix)]
use twenty2nd_proto::paths::Paths;

use crate::theme::t;
#[cfg(unix)]
use crate::wiring::{self, DaemonFailure, FailureKind, Wiring};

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

/// Label of the opt-in button; says what it costs.
#[cfg(unix)]
pub const RUN_WITHOUT_DAEMON: &str = "Run without daemon (terminals close when the app quits)";

#[cfg(unix)]
type ConnectFn =
    Arc<dyn Fn(&Paths, Arc<dyn Workspace>) -> Result<Wiring, DaemonFailure> + Send + Sync>;

/// What the owner can do from the band.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateAction {
    Retry,
    RunWithoutDaemon,
}

#[cfg(unix)]
pub struct DaemonGate {
    paths: Paths,
    ws: Arc<dyn Workspace>,
    failure: DaemonFailure,
    retrying: Option<Receiver<Result<Wiring, DaemonFailure>>>,
    connect: ConnectFn,
}

#[cfg(unix)]
impl DaemonGate {
    pub fn new(paths: Paths, ws: Arc<dyn Workspace>, failure: DaemonFailure) -> DaemonGate {
        DaemonGate::with_connect(paths, ws, failure, Arc::new(wiring::connect))
    }

    fn with_connect(
        paths: Paths,
        ws: Arc<dyn Workspace>,
        failure: DaemonFailure,
        connect: ConnectFn,
    ) -> DaemonGate {
        DaemonGate {
            paths,
            ws,
            failure,
            retrying: None,
            connect,
        }
    }

    /// Running terminals in the app is offered only when no daemon runs: next to a daemon
    /// that refused us it would split the sessions between two owners.
    pub fn offers_in_process(&self) -> bool {
        self.failure.kind == FailureKind::Unreachable
    }

    /// A retry is under way.
    pub fn busy(&self) -> bool {
        self.retrying.is_some()
    }

    /// Run `action`. `RunWithoutDaemon` wires the in-process backend at once (when offered);
    /// `Retry` connects off the UI thread, and [`poll`](Self::poll) hands over the result.
    pub fn act(&mut self, action: GateAction, ctx: Option<&egui::Context>) -> Option<Wiring> {
        match action {
            GateAction::RunWithoutDaemon if self.offers_in_process() && !self.busy() => {
                Some(wiring::in_process(Arc::clone(&self.ws)))
            }
            GateAction::RunWithoutDaemon => None,
            GateAction::Retry => {
                if self.busy() {
                    return None;
                }
                let (tx, rx) = mpsc::channel();
                let (paths, ws, connect) = (
                    self.paths.clone(),
                    Arc::clone(&self.ws),
                    Arc::clone(&self.connect),
                );
                let ctx = ctx.cloned();
                std::thread::Builder::new()
                    .name("22nd-daemon-retry".into())
                    .spawn(move || {
                        let _ = tx.send(connect(&paths, ws));
                        if let Some(ctx) = ctx {
                            ctx.request_repaint();
                        }
                    })
                    .ok()?;
                self.retrying = Some(rx);
                None
            }
        }
    }

    /// The wiring once a retry reached the daemon; a failed retry updates the error shown
    /// (and whether running without the daemon is offered).
    pub fn poll(&mut self) -> Option<Wiring> {
        let rx = self.retrying.as_ref()?;
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(DaemonFailure {
                kind: self.failure.kind,
                message: "the retry stopped unexpectedly".to_owned(),
            }),
        };
        self.retrying = None;
        match result {
            Ok(w) => Some(w),
            Err(f) => {
                self.failure = f;
                None
            }
        }
    }

    /// Headline and explanation for the band.
    pub fn copy(&self) -> (&'static str, &'static str) {
        match self.failure.kind {
            FailureKind::Unreachable => (
                "22nd could not reach its daemon.",
                "Terminals run in the daemon so they keep running when the app quits. Retry, or run without it for now.",
            ),
            FailureKind::Refused => (
                "A 22nd daemon is running but refused this app.",
                "It is another version that could not be upgraded in place, so no terminal was started next to it. Retry the upgrade, or quit the other 22nd first.",
            ),
        }
    }

    /// Draw the band across the top of the window; returns the wiring once the app can start.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<Wiring> {
        if let Some(w) = self.poll() {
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
        let (headline, body) = self.copy();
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
                    RichText::new(&self.failure.message)
                        .color(BAND_DETAIL)
                        .small(),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let busy = self.busy();
                    let retry = match (self.failure.kind, busy) {
                        (_, true) => "Connecting…",
                        (FailureKind::Unreachable, false) => "Retry",
                        (FailureKind::Refused, false) => "Retry upgrade",
                    };
                    if ui.add_enabled(!busy, egui::Button::new(retry)).clicked() {
                        action = Some(GateAction::Retry);
                    }
                    if self.offers_in_process()
                        && ui
                            .add_enabled(!busy, egui::Button::new(RUN_WITHOUT_DAEMON))
                            .clicked()
                    {
                        action = Some(GateAction::RunWithoutDaemon);
                    }
                });
            });
        let ctx = ui.ctx().clone();
        action.and_then(|a| self.act(a, Some(&ctx)))
    }
}

/// With terminals in the app process, quitting (Cmd+Q or closing the window) closes them:
/// ask first while any exist.
#[derive(Debug, Default)]
pub struct QuitGuard {
    enabled: bool,
    /// Asking now, about this many terminals.
    asking: Option<usize>,
    confirmed: bool,
}

impl QuitGuard {
    pub fn new(in_process: bool) -> QuitGuard {
        QuitGuard {
            enabled: in_process,
            ..QuitGuard::default()
        }
    }

    /// The window was asked to close: `true` when the close must be cancelled (the
    /// confirmation is then showing).
    pub fn on_close_requested(&mut self, terminals: usize) -> bool {
        if !self.enabled || self.confirmed || terminals == 0 {
            return false;
        }
        self.asking = Some(terminals);
        true
    }

    pub fn asking(&self) -> Option<usize> {
        self.asking
    }

    /// Quit was confirmed: the next close goes through.
    pub fn confirm(&mut self) {
        self.confirmed = true;
        self.asking = None;
    }

    pub fn cancel(&mut self) {
        self.asking = None;
    }

    /// The confirmation, while asking. Quit closes the window.
    pub fn ui(&mut self, ctx: &egui::Context) {
        let Some(n) = self.asking() else {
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
                self.confirm();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some(false) => self.cancel(),
            None => {}
        }
    }
}

/// Body of the quit confirmation.
pub fn quit_message(terminals: usize) -> String {
    match terminals {
        1 => "1 terminal runs inside the app (no daemon) and will close.".to_owned(),
        n => format!("{n} terminals run inside the app (no daemon) and will close."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::time::{Duration, Instant};
    #[cfg(unix)]
    use twenty2nd_client::MemoryWorkspace;

    /// The band is a dark pair in both themes: Dark's text colours, readable on its red.
    #[cfg(unix)]
    #[test]
    fn band_text_is_dark_themes_and_reads() {
        use twenty2nd_ui::theme::{contrast, dark};
        assert_eq!((BAND_TEXT, BAND_DETAIL), (dark().fg, dark().dim));
        for c in [BAND_TEXT, BAND_DETAIL, BAND_ACCENT] {
            assert!(contrast(c, BAND_BG) >= 4.5, "{c:?}");
        }
    }

    #[cfg(unix)]
    fn gate(kind: FailureKind, connect: ConnectFn) -> DaemonGate {
        DaemonGate::with_connect(
            Paths {
                root: "/tmp/22nd-gate-test".into(),
            },
            Arc::new(MemoryWorkspace::new(Vec::new())),
            DaemonFailure {
                kind,
                message: "boom".into(),
            },
            connect,
        )
    }

    #[cfg(unix)]
    fn failing(kind: FailureKind) -> ConnectFn {
        Arc::new(move |_, _| {
            Err(DaemonFailure {
                kind,
                message: "still down".into(),
            })
        })
    }

    #[cfg(unix)]
    fn wait(g: &mut DaemonGate) -> Option<Wiring> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while g.busy() && Instant::now() < deadline {
            if let Some(w) = g.poll() {
                return Some(w);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!g.busy(), "retry never finished");
        None
    }

    #[cfg(unix)]
    #[test]
    fn running_without_daemon_is_an_explicit_opt_in() {
        let mut g = gate(FailureKind::Unreachable, failing(FailureKind::Unreachable));
        assert!(g.offers_in_process());
        let w = g
            .act(GateAction::RunWithoutDaemon, None)
            .expect("in-process wiring");
        assert!(w.in_process);
        assert_eq!(w.banner.as_deref(), Some(wiring::IN_PROCESS_BANNER));
    }

    #[cfg(unix)]
    #[test]
    fn a_refusing_daemon_is_never_run_next_to() {
        let mut g = gate(FailureKind::Refused, failing(FailureKind::Refused));
        assert!(!g.offers_in_process());
        assert!(g.act(GateAction::RunWithoutDaemon, None).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn failed_retry_updates_the_error_and_the_offer() {
        // Unreachable at first; a retry finds a daemon that refuses us.
        let mut g = gate(FailureKind::Unreachable, failing(FailureKind::Refused));
        assert!(g.act(GateAction::Retry, None).is_none());
        assert!(g.busy());
        assert!(wait(&mut g).is_none());
        assert_eq!(g.failure.message, "still down");
        assert!(
            !g.offers_in_process(),
            "offer withdrawn once a daemon answers"
        );
    }

    #[cfg(unix)]
    #[test]
    fn successful_retry_hands_over_the_daemon_wiring() {
        let connect: ConnectFn = Arc::new(|_, ws| {
            let mut w = wiring::in_process(ws);
            // Stands in for a daemon wiring.
            w.in_process = false;
            w.banner = None;
            Ok(w)
        });
        let mut g = gate(FailureKind::Unreachable, connect);
        g.act(GateAction::Retry, None);
        let w = wait(&mut g).expect("connected");
        assert!(!w.in_process);
    }

    #[test]
    fn quitting_in_process_asks_while_terminals_exist() {
        let mut q = QuitGuard::new(true);
        assert!(!q.on_close_requested(0), "nothing to lose: quit at once");
        assert!(q.on_close_requested(2), "close cancelled to ask");
        assert_eq!(q.asking(), Some(2));
        q.cancel();
        assert_eq!(q.asking(), None);
        assert!(q.on_close_requested(1));
        q.confirm();
        assert!(
            !q.on_close_requested(1),
            "confirmed: the close goes through"
        );
        assert_eq!(
            quit_message(1),
            "1 terminal runs inside the app (no daemon) and will close."
        );
    }

    #[test]
    fn quitting_with_the_daemon_never_asks() {
        let mut q = QuitGuard::new(false);
        assert!(!q.on_close_requested(5));
        assert_eq!(q.asking(), None);
    }
}

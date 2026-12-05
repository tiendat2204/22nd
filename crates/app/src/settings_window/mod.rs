//! The Settings window (spec section 8): one instance, drawn last in the main window's pass
//! by whichever host the spike chose (`host::HOST`).

pub mod host;

use eframe::egui;
use host::{Host, HostState, HOST};

/// The Settings window: closed, or open on its host.
#[derive(Debug)]
pub struct SettingsWindow {
    host: Host,
    /// `Some` while open.
    state: Option<HostState>,
}

impl Default for SettingsWindow {
    fn default() -> Self {
        SettingsWindow::new()
    }
}

impl SettingsWindow {
    pub fn new() -> Self {
        SettingsWindow::with_host(HOST)
    }

    pub fn with_host(host: Host) -> Self {
        SettingsWindow { host, state: None }
    }

    /// Opens the window, or brings the open one to the front.
    pub fn open(&mut self) {
        match &mut self.state {
            Some(state) => state.request_focus(),
            None => self.state = Some(HostState::new(self.host)),
        }
    }

    pub fn close(&mut self) {
        self.state = None;
    }

    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "the commands that open Settings (Task 3) read it")
    )]
    pub fn is_open(&self) -> bool {
        self.state.is_some()
    }

    /// Draws the window around `body` while open (call every pass); closes it when the
    /// owner does.
    pub fn show_with(&mut self, ctx: &egui::Context, body: impl FnMut(&mut egui::Ui)) {
        let Some(state) = &mut self.state else {
            return;
        };
        if host::show(ctx, state, body).close {
            self.close();
        }
    }
}

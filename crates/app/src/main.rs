#[cfg(test)]
#[allow(dead_code, reason = "parts used by the dialog tests in D6")]
mod fake_backend;
#[allow(dead_code, reason = "wired into the workspace view in D5")]
mod layout;
#[allow(dead_code, reason = "wired into the workspace view in D5")]
mod panes;
mod selection;
#[allow(dead_code, reason = "wired into the workspace view in D5")]
mod shortcuts;
#[allow(dead_code, reason = "wired into the workspace view in D5")]
mod terminal_view;
mod theme;

use std::sync::Arc;

use eframe::egui;
use terminal_view::TerminalView;
use twenty2nd_client::{Backend, InProcessBackend};
use twenty2nd_proto::SpawnSpec;
use twenty2nd_term::{CommandSpec, Size};

struct App {
    terminal: TerminalView,
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BG.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let rect = ui.max_rect();
        self.terminal.ui(ui, rect, true);
    }
}

/// Start directory for the shell: `$HOME`, or `/` when it is unset or empty.
fn shell_cwd(home: Option<std::ffi::OsString>) -> std::path::PathBuf {
    match home {
        Some(h) if !h.is_empty() => h.into(),
        _ => "/".into(),
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("22nd")
            .with_inner_size([1100.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native(
        "22nd",
        options,
        Box::new(|cc| {
            theme::install_fonts(&cc.egui_ctx);
            let mut command = CommandSpec::login_shell();
            command.cwd = Some(shell_cwd(std::env::var_os("HOME")));
            let backend: Arc<dyn Backend> = Arc::new(InProcessBackend::new());
            let repaint = cc.egui_ctx.clone();
            backend.set_wakeup(Arc::new(move || repaint.request_repaint()));
            let tag = command
                .cwd
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let id = backend.spawn(SpawnSpec { command, tag }, Size { cols: 80, rows: 24 })?;
            let terminal = TerminalView::new(backend, id);
            Ok(Box::new(App { terminal }))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::shell_cwd;

    #[test]
    fn shell_cwd_uses_home_or_root() {
        assert_eq!(
            shell_cwd(Some("/Users/x".into())),
            std::path::PathBuf::from("/Users/x")
        );
        assert_eq!(shell_cwd(None), std::path::PathBuf::from("/"));
        assert_eq!(shell_cwd(Some("".into())), std::path::PathBuf::from("/"));
    }
}

#[allow(dead_code, reason = "wired into the workspace view in D5")]
mod layout;
#[allow(dead_code, reason = "wired into the workspace view in D5")]
mod panes;
mod selection;
mod terminal_view;
mod theme;

use eframe::egui;
use terminal_view::TerminalView;
use twenty2nd_term::CommandSpec;

struct App {
    terminal: TerminalView,
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BG.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.terminal.ui(ui);
        if let Some(exit) = self.terminal.exited() {
            let rect = ui.max_rect();
            ui.painter_at(rect).text(
                rect.left_bottom() + egui::vec2(12.0, -12.0),
                egui::Align2::LEFT_BOTTOM,
                exit_message(exit.code),
                egui::FontId::monospace(14.0),
                theme::DIM,
            );
        }
    }
}

/// Start directory for the shell: `$HOME`, or `/` when it is unset or empty.
fn shell_cwd(home: Option<std::ffi::OsString>) -> std::path::PathBuf {
    match home {
        Some(h) if !h.is_empty() => h.into(),
        _ => "/".into(),
    }
}

fn exit_message(code: Option<i32>) -> String {
    match code {
        Some(code) => format!("process exited (code {code})"),
        None => "process exited".to_owned(),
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
            let mut cmd = CommandSpec::login_shell();
            cmd.cwd = Some(shell_cwd(std::env::var_os("HOME")));
            let terminal = TerminalView::spawn(&cc.egui_ctx, cmd)?;
            Ok(Box::new(App { terminal }))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::{exit_message, shell_cwd};

    #[test]
    fn exit_message_includes_code() {
        assert_eq!(exit_message(Some(0)), "process exited (code 0)");
        assert_eq!(exit_message(Some(130)), "process exited (code 130)");
        assert_eq!(exit_message(None), "process exited");
    }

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

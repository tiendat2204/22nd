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
            let terminal = TerminalView::spawn(&cc.egui_ctx, CommandSpec::login_shell())?;
            Ok(Box::new(App { terminal }))
        }),
    )
}

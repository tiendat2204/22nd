mod accounts_panel;
mod accounts_view;
mod band;
mod bundle_paths;
mod chrome;
mod controls;
mod daemon_link;
mod dialogs;
mod draw;
#[cfg(test)]
#[allow(dead_code, reason = "parts used by the dialog tests")]
mod fake_backend;
mod info_panel;
mod jobs;
mod layout;
mod panes;
mod selection;
mod shortcuts;
mod sidebar;
mod status_line;
mod tabs;
mod terminal_view;
mod theme;
mod wiring;
mod workspace_view;

use std::sync::Arc;

use eframe::egui;
use twenty2nd_proto::paths::Paths;
use workspace_view::WorkspaceView;

struct App {
    view: WorkspaceView,
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BG.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.view.ui(ui);
    }
}

/// The 256 px app icon (the bundle uses `22nd.icns`; this one is for `cargo run`).
fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/22nd-256.png"))
        .unwrap_or_default()
}

fn main() -> eframe::Result {
    let args = wiring::parse_args(std::env::args().skip(1));
    let paths = match Paths::from_env() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("22nd: cannot locate the data directory: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = paths.ensure() {
        eprintln!("22nd: cannot create {}: {e}", paths.root.display());
    }
    // Before the window opens, so connecting never stalls a frame.
    let wiring = wiring::make(&args, &paths);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("22nd")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 500.0])
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "22nd",
        options,
        Box::new(move |cc| {
            theme::install_fonts(&cc.egui_ctx);
            theme::install_style(&cc.egui_ctx);
            let wiring::Wiring {
                backend,
                ws,
                epoch,
                scope,
                banner,
            } = wiring;
            let repaint = cc.egui_ctx.clone();
            backend.set_wakeup(Arc::new(move || repaint.request_repaint()));
            let mut view = WorkspaceView::new(&cc.egui_ctx, backend, ws, paths.layout());
            view.set_epoch_source(epoch, scope);
            view.set_banner(banner);
            if let Some(home) = wiring::accounts(&paths) {
                view.set_accounts(accounts_panel::AccountsPanel::start(
                    &cc.egui_ctx,
                    home,
                    accounts_panel::login_path_probe(),
                ));
            }
            Ok(Box::new(App { view }))
        }),
    )
}

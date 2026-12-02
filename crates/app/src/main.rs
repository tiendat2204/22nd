use eframe::egui;

const BACKGROUND: egui::Color32 = egui::Color32::from_rgb(0x09, 0x09, 0x0b);

struct App;

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BACKGROUND.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.painter().rect_filled(ui.max_rect(), 0.0, BACKGROUND);
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("22nd")
            .with_inner_size([1100.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native("22nd", options, Box::new(|_cc| Ok(Box::new(App))))
}

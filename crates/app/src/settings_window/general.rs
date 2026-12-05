//! The General page: what starts with the app, keeping the machine awake, the data folder.
//! Phase 4 adds an update card at the top and an App icon section right after it.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

use eframe::egui;
use twenty2nd_os::Platform;

use super::rows::{block, card, info_row, section, toggle_row, Rows};
use super::PageCx;
use crate::app_icon::{self, AppIcon, Variant};
use crate::draw::mono;
use crate::workspace_view::tilde;
use twenty2nd_ui::theme::t;

/// Every row label this page draws (the search index).
pub const LABELS: &[&str] = &[
    "App icon",
    "Reopen tabs and panes on launch",
    "Keep the computer awake while agents run",
    "Data folder",
];

/// The program and arguments that open `path` in the file manager.
pub fn reveal_command(path: &Path, p: Platform) -> (String, Vec<OsString>) {
    let arg = vec![path.as_os_str().to_owned()];
    match p {
        Platform::Mac => ("open".to_owned(), arg),
        // explorer.exe sits in the Windows folder, one above System32.
        Platform::Windows => (
            twenty2nd_os::winpath::system32_exe(
                std::env::var("SystemRoot").ok().as_deref(),
                "..\\explorer.exe",
            ),
            arg,
        ),
    }
}

/// Open `path` in Finder / Explorer. Detached; a failure goes to stderr only.
pub fn reveal(path: &Path) {
    let (program, args) = reveal_command(path, Platform::CURRENT);
    match Command::new(&program)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            // Reaped off the UI thread.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => eprintln!("22nd: could not open {}: {e}", path.display()),
    }
}

fn home() -> Option<std::path::PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(Into::into)
}

/// Preview size of an icon tile.
const TILE_PREVIEW: f32 = 56.0;
/// Width of a tile (preview and the text under it) and the gap between two.
const TILE_W: f32 = 84.0;
const TILE_GAP: f32 = 8.0;

/// The "App icon" section: Auto, a rule, then one tile per drawn icon. The chosen tile has a
/// 2 px accent outline.
fn icon_section(ui: &mut egui::Ui, rows: &mut Rows, value: &mut AppIcon) {
    section(ui, rows, "App icon");
    card(ui, rows, |ui, rows| {
        block(ui, rows, "App icon", |ui| {
            let tiles = app_icon::tiles(ui.ctx());
            let choices = [
                (
                    AppIcon::Auto,
                    "Auto",
                    Some("Follows the colour scheme"),
                    None,
                ),
                (AppIcon::Night, "Night", None, Some(Variant::Night)),
                (AppIcon::Paper, "Paper", None, Some(Variant::Paper)),
                (
                    AppIcon::BlueViolet,
                    "Blue-violet",
                    None,
                    Some(Variant::BlueViolet),
                ),
                (AppIcon::Terminal, "Terminal", None, Some(Variant::Terminal)),
            ];
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(TILE_GAP, 0.0);
                for (i, (icon, name, sub, variant)) in choices.into_iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(TILE_W, TILE_PREVIEW + 40.0),
                        egui::Sense::click(),
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::RadioButton,
                            true,
                            *value == icon,
                            name,
                        )
                    });
                    let on = *value == icon;
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        *value = icon;
                    }
                    let preview = egui::Rect::from_center_size(
                        egui::pos2(rect.center().x, rect.min.y + 4.0 + TILE_PREVIEW / 2.0),
                        egui::Vec2::splat(TILE_PREVIEW),
                    );
                    paint_preview(ui, &tiles, preview, variant);
                    if on {
                        ui.painter().rect_stroke(
                            preview.expand(3.0),
                            egui::CornerRadius::same(14),
                            egui::Stroke::new(2.0, t().accent),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let painter = ui.painter();
                    let name_y = preview.max.y + 10.0;
                    let color = if on { t().fg } else { t().dim };
                    let g = painter.text(
                        egui::pos2(rect.center().x, name_y),
                        egui::Align2::CENTER_TOP,
                        name,
                        mono(12.0),
                        color,
                    );
                    if let Some(sub) = sub {
                        let sg = painter.layout(sub.to_owned(), mono(10.5), t().faint, TILE_W);
                        let at = egui::pos2(rect.center().x - sg.size().x / 2.0, g.max.y + 2.0);
                        painter.galley(at, sg, t().faint);
                    }
                    if i == 0 {
                        let x = rect.max.x + TILE_GAP;
                        painter.vline(
                            x,
                            egui::Rangef::new(rect.min.y + 4.0, preview.max.y),
                            egui::Stroke::new(1.0, t().rule2),
                        );
                        ui.add_space(TILE_GAP + 1.0);
                    }
                }
            });
        });
    });
}

/// A tile's picture: the icon, or for Auto the Night icon's left half beside Paper's right half
/// (icon previews draw the icons' own colours).
fn paint_preview(ui: &egui::Ui, tiles: &app_icon::Tiles, r: egui::Rect, v: Option<Variant>) {
    let painter = ui.painter();
    let white = egui::Color32::WHITE;
    let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    match v {
        Some(v) => {
            painter.image(tiles.get(v).id(), r, full, white);
        }
        None => {
            let (left, right) = (
                egui::Rect::from_min_max(r.min, egui::pos2(r.center().x, r.max.y)),
                egui::Rect::from_min_max(egui::pos2(r.center().x, r.min.y), r.max),
            );
            let uv = |x0: f32, x1: f32| {
                egui::Rect::from_min_max(egui::pos2(x0, 0.0), egui::pos2(x1, 1.0))
            };
            painter.image(tiles.get(Variant::Night).id(), left, uv(0.0, 0.5), white);
            painter.image(tiles.get(Variant::Paper).id(), right, uv(0.5, 1.0), white);
        }
    }
}

pub fn show(ui: &mut egui::Ui, cx: &mut PageCx) {
    let rows = &mut *cx.rows;
    let settings = &mut *cx.settings;
    let notify = &mut *cx.notify;
    let data_root = cx.data_root;
    icon_section(ui, rows, &mut settings.app_icon);
    section(ui, rows, "Startup");
    card(ui, rows, |ui, rows| {
        toggle_row(
            ui,
            rows,
            "Reopen tabs and panes on launch",
            Some("Takes effect next launch"),
            &mut settings.reopen_on_launch,
        );
        let mut awake = notify.chip().keep_awake;
        if toggle_row(
            ui,
            rows,
            "Keep the computer awake while agents run",
            None,
            &mut awake,
        ) {
            notify.update_config(|c| c.keep_awake = awake);
        }
        let shown = tilde(data_root, home().as_deref());
        if info_row(ui, rows, "Data folder", None, &shown).clicked() {
            reveal(data_root);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::interface::tests::Fx;
    use super::*;

    #[test]
    fn reveal_command_per_platform() {
        let p = Path::new("/data/22nd");
        let (prog, args) = reveal_command(p, Platform::Mac);
        assert_eq!(prog, "open");
        assert_eq!(args, [OsString::from("/data/22nd")]);
        let (prog, args) = reveal_command(p, Platform::Windows);
        assert!(
            prog.ends_with("\\explorer.exe") && prog.contains("Windows"),
            "{prog}"
        );
        assert_eq!(args, [OsString::from("/data/22nd")]);
    }

    #[test]
    fn keep_awake_row_writes_notify_json() {
        let mut fx = Fx::new(show);
        fx.notify_saves_to_root();
        fx.toggle("Keep the computer awake while agents run");
        let c = fx.saved_notify(|c| !c.keep_awake);
        assert!(!c.keep_awake);
        assert!(c.notifications_enabled && c.notify_claude && c.notify_codex);
        assert!(
            !fx.root.path().join("settings.json").exists(),
            "settings.json untouched"
        );
    }

    #[test]
    fn general_icon_tile_selects_variant() {
        let mut fx = Fx::new(show);
        assert_eq!(fx.settings.app_icon, AppIcon::Auto);
        for (name, icon) in [
            ("Night", AppIcon::Night),
            ("Paper", AppIcon::Paper),
            ("Blue-violet", AppIcon::BlueViolet),
            ("Terminal", AppIcon::Terminal),
            ("Auto", AppIcon::Auto),
        ] {
            let at = fx.find(name).expect(name).center();
            fx.click_at(at);
            assert_eq!(fx.settings.app_icon, icon, "{name}");
        }
        assert!(fx.find("Follows the colour scheme").is_some());
        assert!(fx.recorded().contains(&"App icon"));
    }

    #[test]
    fn reopen_row_writes_settings_and_page_rows() {
        let mut fx = Fx::new(show);
        assert!(fx.settings.reopen_on_launch);
        fx.toggle("Reopen tabs and panes on launch");
        assert!(!fx.settings.reopen_on_launch);
        assert_eq!(fx.recorded(), LABELS);
    }
}

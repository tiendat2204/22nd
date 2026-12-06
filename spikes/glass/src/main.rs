//! Glass spike (UI refresh phase 4, Task 8). Throwaway.
//!
//! A transparent eframe window with a translucent 240 px sidebar and 38 px title row over the
//! platform's blur (macOS `NSVisualEffectView`, Windows 11 Mica, else Acrylic), and two opaque
//! panes of mono text on top. `--classic` starts in Classic; `G` toggles Glass live. The effect
//! is applied or cleared once per change, never once per frame. See `README.md`.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect};

const SIDEBAR_W: f32 = 240.0;
const TITLE_H: f32 = 38.0;
const GAP: f32 = 8.0;
const PANE_RADIUS: u8 = 11;
/// `#0b0b0e`, the window background.
const BG: Color32 = Color32::from_rgb(11, 11, 14);
/// `#16181d`, the opaque panes.
const PANE: Color32 = Color32::from_rgb(22, 24, 29);
const FG: Color32 = Color32::from_rgb(222, 224, 230);
const DIM: Color32 = Color32::from_rgb(150, 154, 166);
const ACCENT: Color32 = Color32::from_rgb(140, 170, 255);
/// Sidebar and title row: `#0b0b0e` at alpha 140 (mockup `rgba(11,11,14,.55)`).
const CHROME: Color32 = Color32::from_rgba_unmultiplied_const(11, 11, 14, 140);
const LINES: usize = 40;

/// Plex Mono SemiBold, the one Plex cut the app embeds: closer to the app's text than egui's Hack.
const PLEX_TTF: &[u8] = include_bytes!("../../../crates/design/assets/fonts/IBMPlexMono-SemiBold.ttf");

/// The native effect currently on the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    None,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Vibrancy,
    #[cfg_attr(not(windows), allow(dead_code))]
    Mica,
    #[cfg_attr(not(windows), allow(dead_code))]
    Acrylic,
}

struct Spike {
    /// What the owner asked for (`G` flips it).
    want_glass: bool,
    /// What is on the window now.
    effect: Effect,
    /// Whether frames clear to transparent. Changes one frame apart from `effect`, so no
    /// frame is ever transparent without the effect under it (see `sync_effect`).
    see_through: bool,
    /// Set once applying failed; the spike then stays Classic.
    unavailable: bool,
    /// Effect changes so far (shows that applying is not per frame).
    applies: u32,
    started: Instant,
    frames: u64,
}

impl Spike {
    /// Move one step towards `want_glass`; returns whether a step was taken (the caller then
    /// draws another frame).
    ///
    /// Turning on applies the effect first and clears to transparent only from the next
    /// frame; turning off goes opaque first and removes the effect on the next frame. Done in
    /// one frame, the clear colour reaches the screen before or after the effect view does
    /// (Metal presents outside the Core Animation transaction), and the frame between shows
    /// the desktop unblurred: the probe measured one such frame on every toggle.
    fn sync_effect(&mut self, frame: &eframe::Frame) -> bool {
        let want = self.want_glass && !self.unavailable;
        let has_effect = self.effect != Effect::None;
        match (want, has_effect, self.see_through) {
            (true, false, _) => {
                self.applies += 1;
                match apply(frame) {
                    Ok(effect) => self.effect = effect,
                    Err(e) => {
                        println!("glass unavailable ({e})");
                        self.unavailable = true;
                        self.want_glass = false;
                    }
                }
                true
            }
            (true, true, false) => {
                self.see_through = true;
                true
            }
            (false, _, true) => {
                self.see_through = false;
                true
            }
            (false, true, false) => {
                self.applies += 1;
                if let Err(e) = clear(frame, self.effect) {
                    println!("clearing the effect failed: {e}");
                }
                self.effect = Effect::None;
                true
            }
            (true, true, true) | (false, false, false) => false,
        }
    }
}

#[cfg(target_os = "macos")]
fn apply(frame: &eframe::Frame) -> Result<Effect, window_vibrancy::Error> {
    use window_vibrancy::{apply_vibrancy, NSVisualEffectMaterial, NSVisualEffectState};
    apply_vibrancy(
        frame,
        NSVisualEffectMaterial::Sidebar,
        Some(NSVisualEffectState::FollowsWindowActiveState),
        None,
    )?;
    if std::env::var_os("GLASS_NO_LAYER_FIX").is_none() {
        if let Err(e) = raise_metal_layer(frame) {
            // Without the raise the blur hides everything: take it off again.
            let _ = window_vibrancy::clear_vibrancy(frame);
            return Err(e);
        }
    }
    Ok(Effect::Vibrancy)
}

/// Put wgpu's Metal layer back above the blur.
///
/// window-vibrancy adds its `NSVisualEffectView` as a subview of winit's content view. wgpu
/// (through raw-window-metal) draws into a `CAMetalLayer` it added as a sublayer of that same
/// view's layer, so the effect view's layer, added later, lands above it and covers everything
/// egui draws: the window shows only blur (`GLASS_NO_LAYER_FIX=1` reproduces this). AppKit
/// does not manage that Metal layer, so raising its `zPosition` above its siblings is safe and
/// survives the effect view being re-laid-out. Runs once per apply.
#[cfg(target_os = "macos")]
fn raise_metal_layer(frame: &eframe::Frame) -> Result<(), window_vibrancy::Error> {
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(handle) = frame.window_handle()?.as_raw() else {
        return Err(window_vibrancy::Error::UnsupportedPlatform(
            "not an AppKit window",
        ));
    };
    let Some(metal) = AnyClass::get(c"CAMetalLayer") else {
        return Err(window_vibrancy::Error::UnsupportedPlatform(
            "no CAMetalLayer class",
        ));
    };
    let view = handle.ns_view.as_ptr().cast::<AnyObject>();
    let mut raised = 0;
    // SAFETY: `view` is winit's live content view and this runs on the main thread (inside
    // `App::ui`). Every message is a plain AppKit/Core Animation getter or `setZPosition:`.
    unsafe {
        let layer: *mut AnyObject = objc2::msg_send![view, layer];
        if !layer.is_null() {
            let sublayers: *mut AnyObject = objc2::msg_send![layer, sublayers];
            let count: usize = if sublayers.is_null() {
                0
            } else {
                objc2::msg_send![sublayers, count]
            };
            for i in 0..count {
                let sub: *mut AnyObject = objc2::msg_send![sublayers, objectAtIndex: i];
                let is_metal: Bool = objc2::msg_send![sub, isKindOfClass: metal];
                if is_metal.as_bool() {
                    let _: () = objc2::msg_send![sub, setZPosition: 1.0f64];
                    raised += 1;
                }
            }
        }
    }
    if raised == 0 {
        return Err(window_vibrancy::Error::UnsupportedPlatform(
            "no Metal layer under the content view",
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn apply(frame: &eframe::Frame) -> Result<Effect, window_vibrancy::Error> {
    use window_vibrancy::{apply_acrylic, apply_mica};
    match apply_mica(frame, Some(true)) {
        Ok(()) => Ok(Effect::Mica),
        Err(mica) => {
            println!("mica failed ({mica}), trying acrylic");
            apply_acrylic(frame, Some((11, 11, 14, 140)))?;
            Ok(Effect::Acrylic)
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn apply(_frame: &eframe::Frame) -> Result<Effect, window_vibrancy::Error> {
    Err(window_vibrancy::Error::UnsupportedPlatform(
        "glass is macOS and Windows only",
    ))
}

fn clear(frame: &eframe::Frame, effect: Effect) -> Result<(), window_vibrancy::Error> {
    match effect {
        Effect::None => Ok(()),
        Effect::Vibrancy => window_vibrancy::clear_vibrancy(frame).map(drop),
        Effect::Mica => window_vibrancy::clear_mica(frame),
        Effect::Acrylic => window_vibrancy::clear_acrylic(frame),
    }
}

impl eframe::App for Spike {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.see_through {
            [0.0; 4]
        } else {
            BG.to_normalized_gamma_f32()
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let toggle = ctx.input(|i| i.key_pressed(egui::Key::G) && i.modifiers.is_none());
        if toggle {
            if self.unavailable {
                println!("glass unavailable");
            } else {
                self.want_glass = !self.want_glass;
            }
        }
        if self.sync_effect(frame) {
            ctx.request_repaint();
        }
        self.frames += 1;
        self.window_keys(&ctx);

        let full = ctx.content_rect();
        let painter = ui.painter().clone();
        let title = Rect::from_min_max(full.min, Pos2::new(full.max.x, full.min.y + TITLE_H));
        let sidebar = Rect::from_min_max(
            Pos2::new(full.min.x, title.max.y),
            Pos2::new(full.min.x + SIDEBAR_W, full.max.y),
        );
        let main = Rect::from_min_max(Pos2::new(sidebar.max.x, title.max.y), full.max);

        // Translucent chrome; the main area is opaque so only chrome shows the desktop.
        painter.rect_filled(title, 0.0, CHROME);
        painter.rect_filled(sidebar, 0.0, CHROME);
        painter.rect_filled(main, 0.0, BG);

        self.title_row(ui, title);
        self.sidebar(&painter, sidebar);
        self.panes(&painter, main.shrink(GAP));

        #[cfg(windows)]
        resize_edges(ui, full);

        // The ticking line changes once per second; nothing else repaints while idle.
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let to_next = Duration::from_millis(1000 - u64::from(now.subsec_millis()));
        ctx.request_repaint_after(to_next);
    }
}

impl Spike {
    /// P3 test aids for scripts: `F` toggles full screen, `M` minimises (restore from the Dock;
    /// eframe draws no frames while minimised, so the spike cannot restore itself).
    fn window_keys(&mut self, ctx: &egui::Context) {
        let (full, mini) = ctx.input(|i| {
            let plain = i.modifiers.is_none();
            (
                plain && i.key_pressed(egui::Key::F),
                plain && i.key_pressed(egui::Key::M),
            )
        });
        if full {
            let on = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!on));
        }
        if mini {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    fn title_row(&self, ui: &mut egui::Ui, title: Rect) {
        let ctx = ui.ctx().clone();
        let drag = ui.interact(
            title,
            ui.scope_id().with("title-drag"),
            egui::Sense::click_and_drag(),
        );
        if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
        // Leave room for the macOS traffic lights.
        let left = if cfg!(target_os = "macos") {
            84.0
        } else {
            14.0
        };
        let mode = if self.unavailable {
            "Classic (glass unavailable)".to_owned()
        } else if self.effect != Effect::None {
            format!("Glass ({:?})", self.effect)
        } else {
            "Classic".to_owned()
        };
        let text = format!(
            "22nd glass spike  ·  {mode}  ·  G toggles  ·  effect changes {}",
            self.applies
        );
        ui.painter().text(
            Pos2::new(title.min.x + left, title.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            FontId::monospace(12.0),
            FG,
        );
        #[cfg(windows)]
        window_buttons(ui, title);
    }

    fn sidebar(&self, painter: &egui::Painter, sidebar: Rect) {
        let font = FontId::monospace(12.5);
        let mut y = sidebar.min.y + 14.0;
        for (i, name) in ["22nd", "api-server", "web", "infra", "notes", "scratch"]
            .iter()
            .enumerate()
        {
            let colour = if i == 1 { FG } else { DIM };
            painter.text(
                Pos2::new(sidebar.min.x + 16.0, y),
                egui::Align2::LEFT_TOP,
                *name,
                font.clone(),
                colour,
            );
            y += 24.0;
        }
    }

    fn panes(&self, painter: &egui::Painter, area: Rect) {
        let w = ((area.width() - GAP) / 2.0).max(0.0);
        let left = Rect::from_min_size(area.min, egui::vec2(w, area.height()));
        let right = Rect::from_min_size(
            Pos2::new(left.max.x + GAP, area.min.y),
            egui::vec2(w, area.height()),
        );
        let secs = self.started.elapsed().as_secs();
        for (n, pane) in [left, right].into_iter().enumerate() {
            painter.rect_filled(pane, CornerRadius::same(PANE_RADIUS), PANE);
            let clip = painter.with_clip_rect(pane.shrink(10.0));
            let font = FontId::monospace(13.0);
            let row = 17.0;
            let mut y = pane.min.y + 12.0;
            for i in 0..LINES {
                let line = sample_line(n, i);
                let colour = if i % 7 == 0 {
                    ACCENT
                } else if i % 3 == 0 {
                    DIM
                } else {
                    FG
                };
                clip.text(
                    Pos2::new(pane.min.x + 14.0, y),
                    egui::Align2::LEFT_TOP,
                    line,
                    font.clone(),
                    colour,
                );
                y += row;
            }
            let tick = format!(
                "$ tick {secs:>6}s  frames {:>7}  Tiếng Việt có dấu",
                self.frames
            );
            clip.text(
                Pos2::new(pane.min.x + 14.0, y),
                egui::Align2::LEFT_TOP,
                tick,
                font,
                ACCENT,
            );
        }
    }
}

fn sample_line(pane: usize, i: usize) -> String {
    const WORDS: [&str; 8] = [
        "cargo build --release",
        "Compiling twenty2nd-ui v0.1.0",
        "fn draw(&mut self, ui: &mut Ui) -> Response {",
        "    let rect = ui.max_rect().shrink(8.0);",
        "drwxr-xr-x  12 dev  staff   384 Dec  5 10:42 src",
        "git log --oneline -n 3  # 43b901e docs: UI refresh",
        "warning: unused variable `x` --> src/main.rs:12:9",
        "0123456789 abcdefghijklmnopqrstuvwxyz {}[]()<>=!",
    ];
    format!("{:>3}  {}", i + 1, WORDS[(i + pane * 3) % WORDS.len()])
}

#[cfg(windows)]
fn window_buttons(ui: &mut egui::Ui, title: Rect) {
    let ctx = ui.ctx().clone();
    let size = egui::vec2(46.0, TITLE_H);
    let labels = ["—", "□", "×"];
    for (k, label) in labels.iter().enumerate() {
        let x = title.max.x - size.x * (3 - k) as f32;
        let rect = Rect::from_min_size(Pos2::new(x, title.min.y), size);
        let r = ui.interact(
            rect,
            ui.scope_id().with(("win-btn", k)),
            egui::Sense::click(),
        );
        if r.hovered() {
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_white_alpha(24));
        }
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            *label,
            FontId::proportional(14.0),
            FG,
        );
        if r.clicked() {
            let cmd = match k {
                0 => egui::ViewportCommand::Minimized(true),
                1 => {
                    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    egui::ViewportCommand::Maximized(!max)
                }
                _ => egui::ViewportCommand::Close,
            };
            ctx.send_viewport_cmd(cmd);
        }
    }
}

/// `decorations(false)` drops the native resize border; 6 px edges stand in for it.
#[cfg(windows)]
fn resize_edges(ui: &mut egui::Ui, full: Rect) {
    use egui::viewport::ResizeDirection as D;
    use egui::CursorIcon as C;
    let e = 6.0;
    let edges = [
        (
            Rect::from_min_max(full.min, Pos2::new(full.max.x, full.min.y + e)),
            D::North,
            C::ResizeVertical,
        ),
        (
            Rect::from_min_max(Pos2::new(full.min.x, full.max.y - e), full.max),
            D::South,
            C::ResizeVertical,
        ),
        (
            Rect::from_min_max(full.min, Pos2::new(full.min.x + e, full.max.y)),
            D::West,
            C::ResizeHorizontal,
        ),
        (
            Rect::from_min_max(Pos2::new(full.max.x - e, full.min.y), full.max),
            D::East,
            C::ResizeHorizontal,
        ),
        (
            Rect::from_min_size(
                Pos2::new(full.max.x - 2.0 * e, full.max.y - 2.0 * e),
                egui::vec2(2.0 * e, 2.0 * e),
            ),
            D::SouthEast,
            C::ResizeNwSe,
        ),
    ];
    for (k, (rect, dir, cursor)) in edges.into_iter().enumerate() {
        let r = ui.interact(rect, ui.scope_id().with(("edge", k)), egui::Sense::drag());
        if r.hovered() {
            ui.ctx().set_cursor_icon(cursor);
        }
        if r.drag_started() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}

/// wgpu's DX12 swapchain on a plain HWND offers only an opaque alpha mode, so the transparent
/// clear colour would show black instead of Mica. A swapchain on a DirectComposition visual
/// supports alpha; eframe reads both choices from the environment when it creates the wgpu
/// instance. `--hwnd` keeps wgpu's defaults, to compare. Runs before any thread starts.
#[cfg(windows)]
fn windows_swapchain(args: &[String]) {
    if args.iter().any(|a| a == "--hwnd") {
        return;
    }
    for (key, value) in [
        ("WGPU_BACKEND", "dx12"),
        ("WGPU_DX12_PRESENTATION_SYSTEM", "Visual"),
    ] {
        if std::env::var_os(key).is_none() {
            std::env::set_var(key, value);
        }
    }
}

fn fonts() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    defs.font_data
        .insert("plex".to_owned(), Arc::new(FontData::from_static(PLEX_TTF)));
    if let Some(chain) = defs.families.get_mut(&FontFamily::Monospace) {
        chain.insert(0, "plex".to_owned());
    }
    defs
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let classic = args.iter().any(|a| a == "--classic");
    // `--zoom 2` draws at 2 px per point on a 1x display: the P2 check at 2x without a Retina
    // panel (egui rasterises text for the physical pixel density either way).
    let zoom = args
        .iter()
        .position(|a| a == "--zoom")
        .and_then(|i| args.get(i + 1))
        .and_then(|z| z.parse::<f32>().ok());
    let viewport = egui::ViewportBuilder::default()
        .with_title("22nd glass spike")
        .with_inner_size([1100.0, 720.0])
        .with_min_inner_size([600.0, 400.0])
        .with_transparent(true);
    #[cfg(target_os = "macos")]
    let viewport = viewport
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false);
    #[cfg(windows)]
    let viewport = viewport.with_decorations(false);
    #[cfg(windows)]
    windows_swapchain(&args);
    #[cfg_attr(not(feature = "glow"), allow(unused_mut))]
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    // `--features glow` + `--glow`: the OpenGL renderer, in case wgpu's swapchain on Windows
    // offers only an opaque alpha mode (then Glass shows black instead of Mica).
    #[cfg(feature = "glow")]
    if args.iter().any(|a| a == "--glow") {
        options.renderer = eframe::Renderer::Glow;
    }
    println!("pid {}", std::process::id());
    eframe::run_native(
        "22nd glass spike",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_fonts(fonts());
            if let Some(zoom) = zoom {
                cc.egui_ctx.set_zoom_factor(zoom);
            }
            Ok(Box::new(Spike {
                want_glass: !classic,
                effect: Effect::None,
                see_through: false,
                unavailable: false,
                applies: 0,
                started: Instant::now(),
                frames: 0,
            }))
        }),
    )
}

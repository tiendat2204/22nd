//! Render the direction-A component sheet offscreen to a PNG.
//!
//! `cargo run -p twenty2nd-ui --example gallery --release -- [out.png] [pixels_per_point]`
//! (defaults: `components-gallery.png`, 1). Compare with
//! `docs/design/m4/components/sheet-a.png`.

mod raster;
mod sheet;

use egui::{Pos2, RawInput, Rect};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args
        .next()
        .unwrap_or_else(|| "components-gallery.png".to_owned());
    let ppp: f32 = args
        .next()
        .map_or(1.0, |s| s.parse().expect("pixels_per_point"));

    let ctx = egui::Context::default();
    ctx.set_fonts(sheet::font_definitions());
    twenty2nd_ui::style::apply(&ctx, twenty2nd_ui::theme::t());
    let screen = Rect::from_min_size(Pos2::ZERO, sheet::SIZE);
    let mut textures = raster::Textures::default();
    let mut last = None;
    // Pass 1 measures, later passes settle fonts and the anatomy layer's transform.
    for _ in 0..3 {
        let mut input = RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(ppp);
        let mut output = ctx.run_ui(input, sheet::show);
        textures.apply(&output.textures_delta);
        output.textures_delta.clear();
        last = Some(output);
    }
    let output = last.expect("ran");
    let ppp = output.pixels_per_point;
    let primitives = ctx.tessellate(output.shapes, ppp);
    let size = [
        (sheet::SIZE.x * ppp).round() as usize,
        (sheet::SIZE.y * ppp).round() as usize,
    ];
    let fb = raster::render(
        &primitives,
        &textures,
        size,
        ppp,
        twenty2nd_ui::color::c32(twenty2nd_ui::tokens::COLOR_BG),
    );
    std::fs::write(&out, raster::png(&fb, size)).expect("write png");
    println!("{out} {}x{}", size[0], size[1]);
}

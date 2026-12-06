//! The component sheet (the `gallery` example) as a whole: square shapes at 1x/1.5x/2x, idle
//! after it settles, every icon drawn, and the offscreen renderer's PNG.

#[path = "../examples/gallery/raster.rs"]
mod raster;
#[path = "../examples/gallery/sheet.rs"]
mod sheet;

use std::time::Duration;

use egui::{FullOutput, Pos2, RawInput, Rect, Shape};
use twenty2nd_ui::audit::assert_portfolio_shapes;
use twenty2nd_ui::icons::Icon;

/// `n` passes of the sheet; texture uploads are replayed into the returned `Textures`.
fn passes(ppp: f32, n: usize) -> (egui::Context, Vec<FullOutput>, raster::Textures) {
    let ctx = egui::Context::default();
    ctx.set_fonts(sheet::font_definitions());
    twenty2nd_ui::style::apply(&ctx, twenty2nd_ui::theme::t());
    ctx.set_pixels_per_point(ppp);
    let mut textures = raster::Textures::default();
    let outs = (0..n)
        .map(|_| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, sheet::SIZE)),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, sheet::show);
            textures.apply(&out.textures_delta);
            out.textures_delta.clear();
            out
        })
        .collect();
    (ctx, outs, textures)
}

#[test]
fn sheet_is_square_at_every_scale() {
    for ppp in [1.0, 1.5, 2.0] {
        let (_, mut outs, _) = passes(ppp, 2);
        let out = outs.pop().unwrap();
        assert_portfolio_shapes(&out.shapes);
    }
}

#[test]
fn sheet_goes_idle() {
    let (_, outs, _) = passes(1.0, 4);
    for (pass, out) in outs.iter().enumerate().skip(2) {
        let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert_eq!(delay, Duration::MAX, "pass {pass}");
    }
}

#[test]
fn sheet_draws_every_icon() {
    let (_, mut outs, _) = passes(1.0, 2);
    let out = outs.pop().unwrap();
    let texts: Vec<String> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    for icon in Icon::ALL {
        assert!(texts.contains(&icon.to_string()), "{icon:?}");
    }
}

#[test]
fn renders_a_png() {
    let (ctx, outs, textures) = passes(1.0, 2);
    let out = outs.into_iter().last().unwrap();
    let primitives = ctx.tessellate(out.shapes, 1.0);
    // A corner of the sheet is enough to exercise the rasteriser.
    let size = [120, 80];
    let fb = raster::render(
        &primitives,
        &textures,
        size,
        1.0,
        twenty2nd_ui::color::c32(twenty2nd_ui::tokens::COLOR_BG),
    );
    let png = raster::png(&fb, size);
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    // "COMPONENTS" in Doto paints light pixels on the dark sheet.
    assert!(fb.iter().any(|p| p[0] > 0.8), "title rendered");
}

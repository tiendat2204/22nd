//! `design::Rgba` <-> `egui::Color32`: the same premultiplied bytes (Review Focus 3).

use egui::Color32;
use twenty2nd_design::Rgba;
use twenty2nd_ui::color::{c32, rgba};

#[test]
fn translucent_token_keeps_premultiplied_bytes() {
    // `#fafafa12` through the token emitter, as `build.rs` makes the token consts.
    use twenty2nd_design::tokens_schema::{emit_rust, parse};
    let shipped = include_str!("../../design/assets/design.tokens");
    let src: String = shipped
        .lines()
        .map(|l| {
            if l.starts_with("color.hatch =") {
                "color.hatch = #fafafa12"
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let out = emit_rust(&parse(&src).unwrap());
    let line = out
        .lines()
        .find(|l| l.starts_with("pub const COLOR_HATCH:"))
        .unwrap();
    assert_eq!(
        line,
        "pub const COLOR_HATCH: crate::Rgba = crate::Rgba::from_rgba_premultiplied(18, 18, 18, 18);"
    );
    let token = Rgba::from_rgba_premultiplied(18, 18, 18, 18);
    assert_eq!(c32(token), Color32::from_rgba_premultiplied(18, 18, 18, 18));
    assert_eq!(
        c32(Rgba::from_rgba_unmultiplied(0xfa, 0xfa, 0xfa, 0x12)),
        Color32::from_rgba_unmultiplied(0xfa, 0xfa, 0xfa, 0x12)
    );
    // A shipped translucent token: the generated const paints as the bytes it always had.
    assert_eq!(
        c32(twenty2nd_design::tokens::COLOR_KEY_RULE),
        Color32::from_rgba_premultiplied(2, 2, 2, 0x38)
    );
}

#[test]
fn gamma_multiply_matches_egui() {
    for a in [0x00u8, 0x12, 0x80, 0xff] {
        for f in [0.3f32, 0.55] {
            for (r, g, b) in [(0, 0, 0), (a / 2, a / 3, a), (a, a, a), (17, 200, 255)] {
                let ours = c32(Rgba::from_rgba_premultiplied(r, g, b, a).gamma_multiply(f));
                let egui = Color32::from_rgba_premultiplied(r, g, b, a).gamma_multiply(f);
                assert_eq!(ours, egui, "({r}, {g}, {b}, {a}) * {f}");
            }
        }
    }
}

#[test]
fn unmultiplied_matches_egui() {
    for a in (0..=255u8).step_by(5) {
        for v in (0..=255u8).step_by(17) {
            for (r, g, b) in [(v, v, v), (v, 255 - v, v / 2)] {
                assert_eq!(
                    c32(Rgba::from_rgba_unmultiplied(r, g, b, a)),
                    Color32::from_rgba_unmultiplied(r, g, b, a),
                    "({r}, {g}, {b}, {a})"
                );
            }
        }
    }
}

#[test]
fn conversion_round_trips() {
    for c in [
        Color32::from_rgba_premultiplied(1, 2, 3, 4),
        Color32::WHITE,
        Color32::TRANSPARENT,
        Color32::PLACEHOLDER,
    ] {
        assert_eq!(c32(rgba(c)), c);
        assert_eq!(rgba(c).to_array(), c.to_array());
    }
    assert_eq!(c32(Rgba::PLACEHOLDER), Color32::PLACEHOLDER);
    assert_eq!(c32(Rgba::WHITE), Color32::WHITE);
    assert_eq!(c32(Rgba::BLACK), Color32::BLACK);
    assert_eq!(c32(Rgba::TRANSPARENT), Color32::TRANSPARENT);
    assert_eq!(c32(Rgba::from_gray(9)), Color32::from_gray(9));
}

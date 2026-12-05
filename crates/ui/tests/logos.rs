//! Build-time rasterised provider logos.

use twenty2nd_ui::logos::{mask, mask_texture, raster, snap, texture, Logo};

#[test]
fn logos_are_square_and_have_transparent_corners() {
    for logo in [Logo::Claude, Logo::OpenAi] {
        for dark in [false, true] {
            for px in [16u32, 32, 48] {
                let rgba = raster(logo, px, dark);
                assert_eq!(rgba.len(), (px * px * 4) as usize, "{logo:?} {px}");
                assert_eq!(rgba[3], 0, "{logo:?} {px} corner (0,0) is transparent");
                assert!(rgba.chunks(4).any(|p| p[3] > 0), "{logo:?} {px} has ink");
            }
        }
    }
}

#[test]
fn openai_mark_follows_the_theme() {
    let ink = |dark| {
        let px = raster(Logo::OpenAi, 48, dark);
        let p = px.chunks(4).find(|p| p[3] == 255).expect("opaque pixel");
        [p[0], p[1], p[2]]
    };
    assert_eq!(ink(true), [255, 255, 255]);
    assert_eq!(ink(false), [0, 0, 0]);
}

#[test]
fn texture_is_cached_per_size() {
    let ctx = egui::Context::default();
    let a = texture(&ctx, Logo::Claude, 32, true);
    let b = texture(&ctx, Logo::Claude, 32, true);
    assert_eq!(a.id(), b.id());
    assert_eq!(a.resolution(), [32, 32]);
}

#[test]
fn texture_ids_follow_the_theme_only_for_openai() {
    let ctx = egui::Context::default();
    let id = |logo, dark| texture(&ctx, logo, 16, dark).id();
    assert_ne!(id(Logo::OpenAi, true), id(Logo::OpenAi, false));
    assert_eq!(id(Logo::Claude, true), id(Logo::Claude, false));
}

#[test]
fn unsupported_sizes_snap_to_the_nearest() {
    for (px, want) in [
        (0, 16),
        (23, 16),
        (24, 32),
        (39, 32),
        (40, 48),
        (41, 48),
        (100, 48),
    ] {
        assert_eq!(snap(px), want, "snap({px})");
    }
    assert_eq!(raster(Logo::Claude, 40, true).len(), 48 * 48 * 4);
}

#[test]
fn mask_is_white_with_the_logo_alpha() {
    for logo in [Logo::Claude, Logo::OpenAi] {
        for px in [16u32, 32, 48] {
            let m = mask(logo, px);
            let src = raster(logo, px, true);
            assert_eq!(m.len(), src.len());
            for (a, b) in m.chunks(4).zip(src.chunks(4)) {
                assert_eq!(a, [255, 255, 255, b[3]], "{logo:?} {px}");
            }
        }
    }
    let ctx = egui::Context::default();
    let a = mask_texture(&ctx, Logo::Claude, 32);
    assert_eq!(a.id(), mask_texture(&ctx, Logo::Claude, 32).id());
    assert_ne!(a.id(), texture(&ctx, Logo::Claude, 32, true).id());
}

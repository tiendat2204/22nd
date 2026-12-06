//! Build-time rasterised provider logos.

use twenty2nd_ui::logos::{mask, mask_texture, raster, texture, Logo};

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

//! Provider logos (Claude, OpenAI) as egui textures. The rasters (16, 32 and 48 px, made by
//! `twenty2nd_design`'s `build.rs`) live in [`twenty2nd_design::logos`].

pub use twenty2nd_design::logos::{mask, raster, snap, Logo};

/// The logo as an egui texture at `snap(px)`, uploaded once per (logo, size, theme) and cached in `ctx`.
pub fn texture(ctx: &egui::Context, logo: Logo, px: u32, dark: bool) -> egui::TextureHandle {
    let px = snap(px);
    let dark = dark && logo == Logo::OpenAi; // Claude's mark is theme-independent
    let key = egui::Id::unique(("twenty2nd-ui-logo", logo, px, dark));
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return handle;
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([px as usize; 2], raster(logo, px, dark));
    let handle = ctx.load_texture(
        match logo {
            Logo::Claude => format!("logo-claude-{px}"),
            Logo::OpenAi => format!("logo-openai-{px}-{dark}"),
        },
        image,
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(key, handle.clone()));
    handle
}

/// [`mask`] as an egui texture, uploaded once per (logo, size) and cached in `ctx`.
pub fn mask_texture(ctx: &egui::Context, logo: Logo, px: u32) -> egui::TextureHandle {
    let px = snap(px);
    let key = egui::Id::unique(("twenty2nd-ui-logo-mask", logo, px));
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return handle;
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([px as usize; 2], &mask(logo, px));
    let name = match logo {
        Logo::Claude => format!("logo-claude-mask-{px}"),
        Logo::OpenAi => format!("logo-openai-mask-{px}"),
    };
    let handle = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, handle.clone()));
    handle
}

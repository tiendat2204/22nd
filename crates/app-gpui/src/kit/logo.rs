//! A provider logo (Claude, OpenAI) as a one-colour mark: `design::logos::mask` (the build-time
//! raster's alpha) tinted with a theme colour. Monochrome on purpose (design decision 11): the
//! sidebar footer and plates carry no brand colour.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{img, px, Img, RenderImage, Styled as _};
use twenty2nd_design::logos::{mask, snap, Logo};
use twenty2nd_design::Rgba;

/// Images by (logo, tint bytes, raster side).
type Cache = HashMap<(Logo, [u8; 4], u32), Arc<RenderImage>>;

thread_local! {
    /// One image per (logo, tint): gpui keys its sprite atlas by image id, so a new image per
    /// frame would upload again every frame.
    static CACHE: RefCell<Cache> = RefCell::default();
}

/// The tinted BGRA pixels (straight alpha, gpui's `RenderImage` layout) of `logo`.
/// `raster` is the side in pixels (snapped to 16, 32 or 48).
pub fn tinted_bgra(logo: Logo, tint: Rgba, raster: u32) -> Vec<u8> {
    let c = crate::color::rgba(tint);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (r, g, b) = (byte(c.r), byte(c.g), byte(c.b));
    mask(logo, raster)
        .chunks(4)
        .flat_map(|p| [b, g, r, byte(p[3] as f32 / 255.0 * c.a)])
        .collect()
}

fn image(logo: Logo, tint: Rgba, raster: u32) -> Arc<RenderImage> {
    let side = snap(raster);
    CACHE.with(|cache| {
        Arc::clone(
            cache
                .borrow_mut()
                .entry((logo, tint.to_array(), side))
                .or_insert_with(|| {
                    let buffer =
                        image::RgbaImage::from_raw(side, side, tinted_bgra(logo, tint, side))
                            .expect("a square raster");
                    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
                        buffer
                    )]))
                }),
        )
    })
}

/// The raster side for `size` points at `scale`: 16, 32 or 48 px.
pub fn raster_for(size: f32, scale: f32) -> u32 {
    snap((size * scale).round().max(1.0) as u32)
}

/// `logo` at `size` points in `tint`, rastered for `scale` (the window's scale factor): the
/// nearest of 16 / 32 / 48 px to `size * scale`, so a 1x display gets no soft downscale.
pub fn logo(logo: Logo, size: f32, tint: Rgba, scale: f32) -> Img {
    img(image(logo, tint, raster_for(size, scale)))
        .flex_none()
        .size(px(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raster_follows_the_scale() {
        assert_eq!(raster_for(13.0, 1.0), 16);
        assert_eq!(raster_for(13.0, 2.0), 32);
        assert_eq!(raster_for(16.0, 3.0), 48);
    }

    #[test]
    fn tint_keeps_the_mask_alpha() {
        let tint = Rgba::from_rgb(0x80, 0x40, 0x20);
        let px = tinted_bgra(Logo::Claude, tint, 32);
        let m = mask(Logo::Claude, 32);
        assert_eq!(px.len(), m.len());
        for (p, q) in px.chunks(4).zip(m.chunks(4)) {
            assert_eq!(&p[..3], &[0x20, 0x40, 0x80]);
            assert_eq!(p[3], q[3]);
        }
        assert!(m.chunks(4).any(|p| p[3] > 0), "the mark is not empty");
    }
}

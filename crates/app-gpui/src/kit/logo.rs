//! A provider logo (Claude, OpenAI) as a one-colour mark: `design::logos::mask` (the build-time
//! raster's alpha) tinted with a theme colour. Monochrome on purpose (design decision 11): the
//! sidebar footer and plates carry no brand colour.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{img, px, Img, RenderImage, Styled as _};
use twenty2nd_design::logos::{mask, snap, Logo};
use twenty2nd_design::Rgba;

/// The raster size used: 32 px stays sharp at 13-16 pt on a Retina screen.
const RASTER: u32 = 32;

/// Images by (logo, tint bytes).
type Cache = HashMap<(Logo, [u8; 4]), Arc<RenderImage>>;

thread_local! {
    /// One image per (logo, tint): gpui keys its sprite atlas by image id, so a new image per
    /// frame would upload again every frame.
    static CACHE: RefCell<Cache> = RefCell::default();
}

/// The tinted BGRA pixels (straight alpha, gpui's `RenderImage` layout) of `logo`.
pub fn tinted_bgra(logo: Logo, tint: Rgba) -> Vec<u8> {
    let c = crate::color::rgba(tint);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (r, g, b) = (byte(c.r), byte(c.g), byte(c.b));
    mask(logo, RASTER)
        .chunks(4)
        .flat_map(|p| [b, g, r, byte(p[3] as f32 / 255.0 * c.a)])
        .collect()
}

fn image(logo: Logo, tint: Rgba) -> Arc<RenderImage> {
    CACHE.with(|cache| {
        Arc::clone(
            cache
                .borrow_mut()
                .entry((logo, tint.to_array()))
                .or_insert_with(|| {
                    let side = snap(RASTER);
                    let buffer = image::RgbaImage::from_raw(side, side, tinted_bgra(logo, tint))
                        .expect("a square raster");
                    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
                        buffer
                    )]))
                }),
        )
    })
}

/// `logo` at `size` points in `tint`.
pub fn logo(logo: Logo, size: f32, tint: Rgba) -> Img {
    img(image(logo, tint)).flex_none().size(px(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tint_keeps_the_mask_alpha() {
        let tint = Rgba::from_rgb(0x80, 0x40, 0x20);
        let px = tinted_bgra(Logo::Claude, tint);
        let m = mask(Logo::Claude, RASTER);
        assert_eq!(px.len(), m.len());
        for (p, q) in px.chunks(4).zip(m.chunks(4)) {
            assert_eq!(&p[..3], &[0x20, 0x40, 0x80]);
            assert_eq!(p[3], q[3]);
        }
        assert!(m.chunks(4).any(|p| p[3] > 0), "the mark is not empty");
    }
}

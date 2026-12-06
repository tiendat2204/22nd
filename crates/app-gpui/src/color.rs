//! `design::Rgba` (premultiplied sRGB bytes) to gpui colours (straight alpha, 0..1 floats).

use twenty2nd_design::Rgba;

/// Straight-alpha gpui colour from premultiplied bytes.
pub fn rgba(c: Rgba) -> gpui::Rgba {
    let [r, g, b, a] = c.to_array();
    if a == 0 {
        return gpui::Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        };
    }
    let alpha = a as f32 / 255.0;
    let channel = |v: u8| ((v as f32 / 255.0) / alpha).min(1.0);
    gpui::Rgba {
        r: channel(r),
        g: channel(g),
        b: channel(b),
        a: alpha,
    }
}

pub fn hsla(c: Rgba) -> gpui::Hsla {
    rgba(c).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsla_demultiplies() {
        let c = rgba(Rgba::from_rgba_premultiplied(18, 18, 18, 18));
        for ch in [c.r, c.g, c.b] {
            assert!((ch - 1.0).abs() < 1e-4, "{c:?}");
        }
        assert!((c.a - 18.0 / 255.0).abs() <= 0.002, "{c:?}");
        let h = hsla(Rgba::from_rgba_premultiplied(18, 18, 18, 18));
        assert!((h.l - 1.0).abs() < 1e-3, "{h:?}");
        assert!((h.a - 18.0 / 255.0).abs() <= 0.002, "{h:?}");
    }

    #[test]
    fn opaque_and_transparent() {
        let c = rgba(Rgba::from_rgb(0x0b, 0x0b, 0x0e));
        assert_eq!(c.a, 1.0);
        assert!((c.b - 14.0 / 255.0).abs() < 1e-6);
        assert_eq!(rgba(Rgba::TRANSPARENT).a, 0.0);
    }
}

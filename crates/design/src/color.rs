//! [`Rgba`]: an sRGB colour with premultiplied alpha, byte for byte what `egui::Color32` holds,
//! so a frontend converts it losslessly (the gpui frontend demultiplies).

/// An sRGB colour, 8 bits per channel, alpha premultiplied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgba([u8; 4]);

/// `val * frac / 255`, rounded, with no float or division (egui's `mul_frac_round`).
const fn mul_frac_round(val: u8, frac: u8) -> u8 {
    let p = (val as u16) * (frac as u16) + 128;
    ((p + (p >> 8)) >> 8) as u8
}

impl Rgba {
    pub const WHITE: Rgba = Rgba::from_rgb(255, 255, 255);
    pub const BLACK: Rgba = Rgba::from_rgb(0, 0, 0);
    pub const TRANSPARENT: Rgba = Rgba::from_rgba_premultiplied(0, 0, 0, 0);
    /// A colour that stands out, for things not yet given one (egui's `Color32::PLACEHOLDER`).
    pub const PLACEHOLDER: Rgba = Rgba::from_rgba_premultiplied(64, 254, 0, 128);

    /// Opaque.
    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba([r, g, b, 255])
    }

    /// From bytes that are already premultiplied by `a`.
    pub const fn from_rgba_premultiplied(r: u8, g: u8, b: u8, a: u8) -> Rgba {
        Rgba([r, g, b, a])
    }

    /// From straight (unmultiplied) alpha, rounded exactly as egui's
    /// `Color32::from_rgba_unmultiplied` does.
    pub const fn from_rgba_unmultiplied(r: u8, g: u8, b: u8, a: u8) -> Rgba {
        match a {
            0 => Rgba::TRANSPARENT,
            255 => Rgba::from_rgb(r, g, b),
            a => Rgba([
                mul_frac_round(r, a),
                mul_frac_round(g, a),
                mul_frac_round(b, a),
                a,
            ]),
        }
    }

    /// Opaque grey.
    pub const fn from_gray(l: u8) -> Rgba {
        Rgba([l, l, l, 255])
    }

    pub const fn r(self) -> u8 {
        self.0[0]
    }

    pub const fn g(self) -> u8 {
        self.0[1]
    }

    pub const fn b(self) -> u8 {
        self.0[2]
    }

    pub const fn a(self) -> u8 {
        self.0[3]
    }

    /// The premultiplied bytes `[r, g, b, a]`.
    pub const fn to_array(self) -> [u8; 4] {
        self.0
    }

    /// Every byte (alpha included) times `factor`, rounded (egui's `gamma_multiply`).
    pub fn gamma_multiply(self, factor: f32) -> Rgba {
        let f = |v: u8| (v as f32 * factor + 0.5) as u8;
        let [r, g, b, a] = self.0;
        Rgba([f(r), f(g), f(b), f(a)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmultiplied_premultiplies_and_keeps_the_fast_paths() {
        assert_eq!(
            Rgba::from_rgba_unmultiplied(250, 250, 250, 0x12).to_array(),
            [18, 18, 18, 18]
        );
        assert_eq!(Rgba::from_rgba_unmultiplied(1, 2, 3, 0), Rgba::TRANSPARENT);
        assert_eq!(
            Rgba::from_rgba_unmultiplied(1, 2, 3, 255),
            Rgba::from_rgb(1, 2, 3)
        );
    }

    #[test]
    fn gamma_multiply_scales_every_byte() {
        let c = Rgba::from_rgba_premultiplied(100, 50, 10, 200).gamma_multiply(0.5);
        assert_eq!(c.to_array(), [50, 25, 5, 100]);
    }

    #[test]
    fn accessors_and_consts() {
        let c = Rgba::from_rgba_premultiplied(1, 2, 3, 4);
        assert_eq!([c.r(), c.g(), c.b(), c.a()], [1, 2, 3, 4]);
        assert_eq!(Rgba::from_gray(7).to_array(), [7, 7, 7, 255]);
        assert_eq!(Rgba::WHITE.to_array(), [255; 4]);
        assert_eq!(Rgba::BLACK.to_array(), [0, 0, 0, 255]);
        assert_eq!(Rgba::default(), Rgba::TRANSPARENT);
        assert_eq!(Rgba::PLACEHOLDER.to_array(), [64, 254, 0, 128]);
    }
}

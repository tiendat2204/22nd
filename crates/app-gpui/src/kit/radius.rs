//! The corner-radius scale (`design.tokens` `radius.*`, UX1) and the nests that must stay
//! concentric. Every `rounded(...)` in the app takes one of these, a pill (`rounded_full`), or
//! [`around`] of one (a ring or track around an inner corner, across its gap and border);
//! `tests/radii.rs` checks it.

pub use twenty2nd_design::tokens::{RADIUS_LG, RADIUS_MD, RADIUS_PANE, RADIUS_SM, RADIUS_XS};

/// The scale, smallest first.
pub const SCALE: [f32; 5] = [RADIUS_XS, RADIUS_SM, RADIUS_MD, RADIUS_PANE, RADIUS_LG];

/// The radius of a corner `pad` outside an `inner` corner: concentric with it.
pub const fn around(inner: f32, pad: f32) -> f32 {
    inner + pad
}

/// Where corners nest: (what, outer radius, padding between them, the outer's border width,
/// inner radius). Each holds `outer − pad − border = inner`.
pub const NESTS: &[(&str, f32, f32, f32, f32)] = &[
    (
        "popover / menu → its rows",
        RADIUS_MD,
        crate::kit::popover::PAD,
        crate::kit::popover::BORDER,
        RADIUS_SM,
    ),
    (
        "launcher account submenu → its rows",
        RADIUS_MD,
        crate::launcher::SUB_PAD,
        1.0,
        RADIUS_SM,
    ),
    (
        "dropdown menu → its options",
        RADIUS_MD,
        crate::kit::dropdown::MENU_PAD,
        1.0,
        RADIUS_SM,
    ),
    (
        "segmented track → selected segment",
        crate::kit::segmented::RADIUS,
        crate::kit::segmented::PAD,
        0.0,
        RADIUS_SM,
    ),
    (
        "Settings nav row → page plate (vertical and horizontal inset)",
        RADIUS_MD,
        crate::settings_window::nav::PLATE_INSET,
        0.0,
        RADIUS_SM,
    ),
    (
        "band focus ring → button",
        crate::band::RING_RADIUS,
        crate::band::RING_PAD,
        crate::band::RING_BORDER,
        RADIUS_SM,
    ),
    (
        "theme card outline → preview (gap 1, border 2)",
        crate::settings_window::pages::themes::OUTLINE_RADIUS,
        1.0,
        2.0,
        RADIUS_MD,
    ),
    (
        "pane card → terminal body (same edge)",
        RADIUS_PANE,
        0.0,
        0.0,
        RADIUS_PANE,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_is_increasing_and_tokens_match() {
        assert_eq!(SCALE, [4.0, 6.0, 10.0, 12.0, 14.0]);
        assert!(SCALE.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn nests_are_concentric_and_inner_corners_are_on_the_scale() {
        for (what, outer, pad, border, inner) in NESTS {
            assert_eq!(outer - pad - border, *inner, "{what}");
            assert!(SCALE.contains(inner), "{what}: inner {inner} off the scale");
            assert!(
                SCALE.contains(outer) || SCALE.iter().any(|r| around(*r, pad + border) == *outer),
                "{what}: outer {outer} neither on the scale nor around it"
            );
        }
    }
}

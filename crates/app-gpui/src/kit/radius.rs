//! The corner-radius scale (`design.tokens` `radius.*`, UX1) and the nests that must stay
//! concentric. Every `rounded(...)` in the app takes one of these, a pill (`rounded_full`), or
//! [`around`] of one (a ring or track around an inner corner); `tests/radii.rs` checks it.

pub use twenty2nd_design::tokens::{RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XS};

/// The scale, smallest first.
pub const SCALE: [f32; 4] = [RADIUS_XS, RADIUS_SM, RADIUS_MD, RADIUS_LG];

/// The radius of a corner `pad` outside an `inner` corner: concentric with it.
pub const fn around(inner: f32, pad: f32) -> f32 {
    inner + pad
}

/// Where corners nest: (what, outer radius, padding between them, inner radius). Each holds
/// `outer − pad = inner`.
pub const NESTS: &[(&str, f32, f32, f32)] = &[
    (
        "popover / menu → its rows",
        RADIUS_MD,
        crate::kit::popover::PAD,
        RADIUS_SM,
    ),
    (
        "launcher account submenu → its rows",
        RADIUS_MD,
        crate::launcher::SUB_PAD,
        RADIUS_SM,
    ),
    (
        "dropdown menu → its options",
        RADIUS_MD,
        crate::kit::dropdown::MENU_PAD,
        RADIUS_SM,
    ),
    (
        "segmented track → selected segment",
        crate::kit::segmented::RADIUS,
        crate::kit::segmented::PAD,
        RADIUS_SM,
    ),
    (
        "Settings nav row → page plate",
        RADIUS_MD,
        (crate::settings_window::nav::NAV_ROW_H - crate::settings_window::nav::PLATE) / 2.0,
        RADIUS_SM,
    ),
    (
        "band focus ring → button",
        crate::band::RING_RADIUS,
        crate::band::RING_PAD,
        RADIUS_SM,
    ),
    (
        "theme card outline → preview",
        crate::settings_window::pages::themes::OUTLINE_RADIUS,
        crate::settings_window::pages::themes::OUTLINE_PAD,
        RADIUS_MD,
    ),
    (
        "pane card → terminal body (same edge)",
        RADIUS_MD,
        0.0,
        RADIUS_MD,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_is_increasing_and_tokens_match() {
        assert_eq!(SCALE, [4.0, 6.0, 10.0, 14.0]);
        assert!(SCALE.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn nests_are_concentric_and_inner_corners_are_on_the_scale() {
        for (what, outer, pad, inner) in NESTS {
            assert_eq!(outer - pad, *inner, "{what}");
            assert!(SCALE.contains(inner), "{what}: inner {inner} off the scale");
            assert!(
                SCALE.contains(outer) || SCALE.iter().any(|r| around(*r, *pad) == *outer),
                "{what}: outer {outer} neither on the scale nor around it"
            );
        }
    }
}

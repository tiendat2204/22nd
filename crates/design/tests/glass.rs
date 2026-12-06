//! The Glass maths: tint alpha per theme and the measured desktop materials.

use twenty2nd_design::theme::{dark, light};
use twenty2nd_design::Rgba;

/// R6 under Glass: every UI text colour of every built-in theme (and its untinted variant,
/// "Tint with theme" off) stays >= 4.5:1 on its tint at the chosen alpha, composited over the
/// measured material behind a white and a black desktop, active and inactive window.
#[test]
fn glass_text_readable_over_any_desktop() {
    use twenty2nd_design::glass::{glass_alpha, glass_backdrop, glass_materials};
    use twenty2nd_design::theme::contrast;
    use twenty2nd_design::themes::{builtins, untinted};
    for def in builtins() {
        for theme in [def.theme, untinted(def.theme)] {
            let a = glass_alpha(theme);
            for m in glass_materials(theme.dark) {
                let behind = glass_backdrop(theme, a, *m);
                for (name, c) in [
                    ("fg", theme.fg),
                    ("dim", theme.dim),
                    ("faint", theme.faint),
                    ("running", theme.running),
                    ("waiting", theme.waiting),
                    ("error", theme.error),
                    ("accent_text", theme.accent_text),
                ] {
                    let k = contrast(c, behind);
                    assert!(
                        k >= 4.5,
                        "{} {name} {k:.2} on {behind:?} (alpha {a}, material {m:?})",
                        theme.name
                    );
                }
            }
        }
    }
}

/// The material model reproduces the live measurements (macOS 27, see `glass_materials`):
/// 22nd Dark at alpha 140 over the white desktop read #333334, over black #19191a; 22nd Light
/// #f0f0f0 / #e7e7e7.
#[test]
fn glass_model_matches_measurements() {
    use twenty2nd_design::glass::{glass_backdrop, glass_materials};
    let near = |a: Rgba, b: Rgba| {
        (a.r() as i32 - b.r() as i32).abs() <= 2
            && (a.g() as i32 - b.g() as i32).abs() <= 2
            && (a.b() as i32 - b.b() as i32).abs() <= 2
    };
    let rgb = Rgba::from_rgb;
    let [black, white] = [glass_materials(true)[0], glass_materials(true)[2]];
    assert!(near(
        glass_backdrop(dark(), 140, white),
        rgb(0x33, 0x33, 0x34)
    ));
    assert!(near(
        glass_backdrop(dark(), 140, black),
        rgb(0x19, 0x19, 0x1a)
    ));
    let [lblack, lwhite] = [glass_materials(false)[0], glass_materials(false)[1]];
    assert!(near(
        glass_backdrop(light(), 140, lwhite),
        rgb(0xf0, 0xf0, 0xf0)
    ));
    assert!(near(
        glass_backdrop(light(), 140, lblack),
        rgb(0xe7, 0xe7, 0xe7)
    ));
}

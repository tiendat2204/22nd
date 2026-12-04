use egui::Color32;
use twenty2nd_ui::theme;

#[test]
fn every_builtin_meets_contrast() {
    for t in [theme::dark(), theme::light()] {
        for bg in [t.bg, t.pane, t.card] {
            assert!(theme::contrast(t.fg, bg) >= 7.0, "{} fg", t.name);
            assert!(theme::contrast(t.dim, bg) >= 7.0, "{} dim", t.name);
            assert!(theme::contrast(t.faint, bg) >= 4.5, "{} faint", t.name);
        }
    }
}

#[test]
fn dark_matches_spec_values() {
    let t = theme::dark();
    assert_eq!(t.bg, Color32::from_rgb(0x0b, 0x0b, 0x0e));
    assert_eq!(t.accent, Color32::from_rgb(0x3b, 0x82, 0xf6));
    assert_eq!(t.waiting, Color32::from_rgb(0xfa, 0xcc, 0x15));
}

#[test]
fn contrast_of_black_on_white_is_21() {
    assert!((theme::contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
}

//! Filled spec plates (direction A): colours per (variant, state) against the components
//! README / sheet-a.html, and every rendered state against the shape audit.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use egui::{
    pos2, Color32, Event, FontData, FontDefinitions, FontFamily, FullOutput, Id, Pos2, RawInput,
    Rect, Shape, Ui,
};
use twenty2nd_ui::audit::assert_portfolio_shapes;
use twenty2nd_ui::color::c32;
use twenty2nd_ui::fonts::with_ui_fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::plate::*;
use twenty2nd_ui::theme::t;
use twenty2nd_ui::tokens::*;

const SCREEN: Rect = Rect {
    min: Pos2::ZERO,
    max: Pos2 {
        x: 1400.0,
        y: 900.0,
    },
};

fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn defs() -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    defs.font_data.insert(
        "plex-mono".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../design/assets/fonts/IBMPlexMono-Regular.ttf"
        ))),
    );
    let mut chain = vec!["plex-mono".to_owned()];
    if let Ok(menlo) = std::fs::read("/System/Library/Fonts/Menlo.ttc") {
        defs.font_data
            .insert("menlo".into(), Arc::new(FontData::from_owned(menlo)));
        chain.push("menlo".into());
    }
    for family in [FontFamily::Monospace, FontFamily::Proportional] {
        defs.families.insert(family, chain.clone());
    }
    with_ui_fonts(defs)
}

fn ctx_at(ppp: f32) -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(defs());
    twenty2nd_ui::style::apply(&ctx, twenty2nd_ui::theme::t());
    ctx.set_pixels_per_point(ppp);
    ctx
}

fn run(ctx: &egui::Context, events: Vec<Event>, ui_fn: impl FnMut(&mut Ui)) -> FullOutput {
    let input = RawInput {
        screen_rect: Some(SCREEN),
        focused: true,
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, ui_fn);
    out.textures_delta.clear();
    out
}

// ---------------------------------------------------------------- colours (pure)
// Theme colours are 22nd Dark's: nothing in this file changes the current theme.

#[test]
fn default_colours_match_readme_table() {
    let table = [
        (Variant::Primary, Some(hex(0xf4f4f5)), hex(0x0b0b0e)),
        (Variant::Secondary, Some(hex(0x24242b)), hex(0xf4f4f5)),
        (Variant::Destructive, Some(hex(0x7f1d1d)), hex(0xfef2f2)),
        (Variant::Success, Some(hex(0x4ade80)), hex(0x0b0b0e)),
        (Variant::Warning, Some(hex(0xfacc15)), hex(0x0b0b0e)),
        (Variant::Ghost, None, hex(0xc4c4cc)),
        (Variant::GhostDanger, None, hex(0xf87171)),
        (Variant::IconOnly, None, hex(0xc4c4cc)),
        (Variant::IconOnlyDanger, None, hex(0xc4c4cc)),
    ];
    for (variant, fill, text) in table {
        let look = plate_look(variant, PlateState::Default);
        assert_eq!(look.fill, fill, "{variant:?} fill");
        assert_eq!(look.text, text, "{variant:?} text");
        assert!(!look.hatch && !look.stripes && !look.marks, "{variant:?}");
    }
}

#[test]
fn hover_lightens_and_pressed_darkens() {
    let table = [
        (Variant::Primary, 0xd4d4d8, 0xa1a1aa, 0x0b0b0e),
        (Variant::Secondary, 0x3f3f46, 0x18181b, 0xc4c4cc),
        (Variant::Destructive, 0x991b1b, 0x450a0a, 0xfca5a5),
        (Variant::Success, 0x86efac, 0x16a34a, 0x0b0b0e),
        (Variant::Warning, 0xfde047, 0xca8a04, 0x0b0b0e),
        (Variant::Ghost, 0x1b2b47, 0x24242b, 0xf4f4f5),
        (Variant::GhostDanger, 0x2a0f0f, 0x7f1d1d, 0xfef2f2),
        (Variant::IconOnly, 0x24242b, 0xf4f4f5, 0x0b0b0e),
        (Variant::IconOnlyDanger, 0x7f1d1d, 0x450a0a, 0xfca5a5),
    ];
    for (variant, hover, pressed, pressed_text) in table {
        assert_eq!(
            plate_look(variant, PlateState::Hover).fill,
            Some(hex(hover)),
            "{variant:?} hover"
        );
        let look = plate_look(variant, PlateState::Pressed);
        assert_eq!(look.fill, Some(hex(pressed)), "{variant:?} pressed");
        assert_eq!(look.text, hex(pressed_text), "{variant:?} pressed text");
    }
    // Hover text per sheet-a.html.
    assert_eq!(
        plate_look(Variant::Destructive, PlateState::Hover).text,
        hex(0xfef2f2)
    );
    assert_eq!(
        plate_look(Variant::GhostDanger, PlateState::Hover).text,
        hex(0xfca5a5)
    );
    assert_eq!(
        plate_look(Variant::Ghost, PlateState::Hover).text,
        hex(0xf4f4f5)
    );
    assert_eq!(
        plate_look(Variant::IconOnlyDanger, PlateState::Hover).text,
        hex(0xfef2f2)
    );
}

#[test]
fn focus_is_default_plus_marks() {
    for variant in Variant::ALL {
        let focus = plate_look(variant, PlateState::Focus);
        let default = plate_look(variant, PlateState::Default);
        assert!(focus.marks, "{variant:?}");
        assert_eq!(
            PlateLook {
                marks: false,
                ..focus
            },
            default,
            "{variant:?}: focus changes nothing but the marks"
        );
    }
}

#[test]
fn disabled_plates_are_hatched() {
    for variant in Variant::ALL {
        let look = plate_look(variant, PlateState::Disabled);
        assert!(!look.marks && !look.stripes, "{variant:?}");
        if variant.is_filled() {
            assert_eq!(look.fill, Some(hex(0x0f0f11)), "{variant:?}");
            assert!(look.hatch, "{variant:?}");
            assert_eq!(look.text, hex(0x52525b), "{variant:?}");
            assert_eq!(
                look.key_rule,
                twenty2nd_ui::theme::dark().rule,
                "{variant:?}"
            );
        } else {
            // Ghost and icon-only plates have no block to hatch: g3 text only (sheet-a).
            assert_eq!(look.fill, None, "{variant:?}");
            assert!(!look.hatch, "{variant:?}");
            assert_eq!(look.text, hex(0x3f3f46), "{variant:?}");
        }
    }
}

#[test]
fn busy_keeps_colour_under_stripes() {
    for variant in Variant::ALL {
        let busy = plate_look(variant, PlateState::Busy);
        let default = plate_look(variant, PlateState::Default);
        assert_eq!(busy.text, default.text, "{variant:?}");
        if variant.is_filled() {
            assert_eq!(busy.fill, default.fill, "{variant:?}");
            assert!(busy.stripes && !busy.hatch, "{variant:?}");
        } else {
            assert_eq!(busy.fill, None, "{variant:?}");
            assert!(busy.hatch && !busy.stripes, "{variant:?}");
        }
    }
}

#[test]
fn key_rules_per_variant() {
    let rule = |v| plate_look(v, PlateState::Default).key_rule;
    assert_eq!(rule(Variant::Primary), c32(COLOR_KEY_RULE));
    assert_eq!(COLOR_KEY_RULE.a(), 0x38, "bg at 22 % ink");
    assert_eq!(rule(Variant::Success), rule(Variant::Primary));
    assert_eq!(rule(Variant::Secondary), hex(0x3f3f46));
    assert_eq!(rule(Variant::Destructive), hex(0x450a0a));
    assert_eq!(rule(Variant::Ghost), hex(0x24242b));
}

#[test]
fn state_priority() {
    use PlateState::*;
    // (enabled, busy, pressed, hovered, focused)
    assert_eq!(resolve_state(true, false, false, false, false), Default);
    assert_eq!(resolve_state(true, false, false, false, true), Focus);
    assert_eq!(resolve_state(true, false, false, true, true), Hover);
    assert_eq!(resolve_state(true, false, true, true, true), Pressed);
    assert_eq!(resolve_state(false, false, true, true, true), Disabled);
    assert_eq!(resolve_state(false, true, true, true, true), Busy);
}

#[test]
fn plate_widths_follow_the_anatomy() {
    let ctx = ctx_at(1.0);
    let rects = RefCell::new(Vec::new());
    run(&ctx, vec![], |ui| {
        let mut r = rects.borrow_mut();
        r.push(
            plate_button(
                ui,
                Variant::IconOnly,
                Some(Icon::Columns2),
                "split right",
                None,
            )
            .rect,
        );
        r.push(
            PlateButton::new(Variant::IconOnly, "split right")
                .icon(Icon::Columns2)
                .small()
                .show(ui)
                .rect,
        );
        r.push(
            plate_button(
                ui,
                Variant::Primary,
                Some(Icon::GitBranchPlus),
                "create",
                Some("↵"),
            )
            .rect,
        );
        r.push(
            PlateButton::new(Variant::Primary, "create")
                .icon(Icon::GitBranchPlus)
                .shortcut("↵")
                .small()
                .show(ui)
                .rect,
        );
    });
    let r = rects.borrow();
    assert_eq!(r[0].size(), egui::vec2(26.0, 26.0));
    assert_eq!(r[1].size(), egui::vec2(22.0, 22.0));
    assert_eq!(r[2].height(), 26.0);
    assert_eq!(r[3].height(), 22.0);
    // pad 9 + icon 13 + gap 7 + CREATE + gap 7 + 3 + rule 1 + pad 8 + ↵ + pad 9
    assert!(r[2].width() > 9.0 + 13.0 + 7.0 + 7.0 + 3.0 + 1.0 + 8.0 + 9.0 + 40.0);
    assert!(r[3].width() < r[2].width());
}

// ---------------------------------------------------------------- rendering

/// The sheet-a row of `variant`: icon, label, shortcut, busy label.
fn row(variant: Variant) -> (Icon, &'static str, Option<&'static str>, &'static str) {
    match variant {
        Variant::Primary => (Icon::GitBranchPlus, "create", Some("↵"), "creating…"),
        Variant::Secondary => (Icon::X, "cancel", Some("esc"), "refreshing…"),
        Variant::Destructive => (Icon::Trash2, "delete", Some("⌘⌫"), "stopping…"),
        Variant::Success => (Icon::Play, "run", Some("⌘K"), "starting…"),
        Variant::Warning => (Icon::Link2, "re-share", None, "linking…"),
        Variant::Ghost => (Icon::LogOut, "log out", None, "logging out…"),
        Variant::GhostDanger => (Icon::UserX, "remove", None, "removing…"),
        Variant::IconOnly => (Icon::Columns2, "split right", None, "splitting"),
        Variant::IconOnlyDanger => (Icon::X, "close tab", None, "closing"),
    }
}

/// Every variant in every state, forced, one row per variant as on sheet-a; returns each
/// plate's rect.
fn sheet(ui: &mut Ui) -> Vec<(Variant, PlateState, Rect)> {
    let mut out = Vec::new();
    ui.spacing_mut().item_spacing = egui::vec2(16.0, 12.0);
    for variant in Variant::ALL {
        let (icon, label, shortcut, busy) = row(variant);
        ui.horizontal(|ui| {
            for state in PlateState::ALL {
                let mut plate = PlateButton::new(variant, label)
                    .icon(icon)
                    .busy_label(busy)
                    .force_state(state);
                if let Some(key) = shortcut {
                    plate = plate.shortcut(key);
                }
                out.push((variant, state, plate.show(ui).rect));
            }
        });
    }
    out
}

fn segments_in(out: &FullOutput, rect: Rect) -> usize {
    fn count(shape: &Shape, rect: Rect) -> usize {
        match shape {
            Shape::Vec(v) => v.iter().map(|s| count(s, rect)).sum(),
            Shape::LineSegment { points, .. } => {
                usize::from(rect.contains(points[0]) && rect.contains(points[1]))
            }
            _ => 0,
        }
    }
    out.shapes.iter().map(|c| count(&c.shape, rect)).sum()
}

#[test]
fn every_variant_and_state_renders_square_at_1x_and_2x() {
    for ppp in [1.0, 1.5, 2.0] {
        let ctx = ctx_at(ppp);
        let out = run(&ctx, vec![], |ui| {
            sheet(ui);
        });
        assert_portfolio_shapes(&out.shapes);
    }
}

#[test]
fn disabled_and_busy_are_hatched_others_are_not() {
    let ctx = ctx_at(1.0);
    let plates = RefCell::new(Vec::new());
    let out = run(&ctx, vec![], |ui| *plates.borrow_mut() = sheet(ui));
    assert_eq!(plates.borrow().len(), 54);
    for (variant, state, rect) in plates.borrow().iter().copied() {
        assert!(
            SCREEN.contains_rect(rect),
            "{variant:?} {state:?} is on screen"
        );
        let lines = segments_in(&out, rect);
        let expect_lines = match state {
            PlateState::Busy => true,
            PlateState::Disabled => variant.is_filled(),
            _ => false,
        };
        // The key-plate rule is one vertical segment; hatch and stripes are many.
        assert_eq!(
            lines > 2,
            expect_lines,
            "{variant:?} {state:?}: {lines} segments"
        );
    }
}

#[test]
fn focus_marks_sit_outside_and_no_ring() {
    let ctx = ctx_at(1.0);
    let id = RefCell::new(Id::NULL);
    let rect = RefCell::new(Rect::NOTHING);
    let mut show = |ui: &mut Ui| {
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            let r = plate_button(ui, Variant::Secondary, Some(Icon::X), "cancel", Some("esc"));
            *id.borrow_mut() = r.id;
            *rect.borrow_mut() = r.rect;
        });
    };
    run(&ctx, vec![], &mut show);
    ctx.memory_mut(|m| m.request_focus(*id.borrow()));
    let out = run(&ctx, vec![], &mut show);
    assert_portfolio_shapes(&out.shapes);
    let rect = *rect.borrow();
    let marks: Vec<[Pos2; 2]> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            Shape::LineSegment { points, stroke } if stroke.color == t().fg => Some(*points),
            _ => None,
        })
        .collect();
    assert_eq!(marks.len(), 8, "four 7 px crosses of two strokes");
    for [a, b] in marks {
        assert!((a.distance(b) - PLATE_MARK_ARM).abs() < 0.01);
        let mid = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        assert!(
            !rect.contains(mid),
            "cross centre {mid:?} is outside {rect:?}"
        );
        assert!(rect.expand(PLATE_MARK_ARM).contains(mid));
    }
}

#[test]
fn clicks_only_when_enabled_and_not_busy() {
    let ctx = ctx_at(1.0);
    let clicked = RefCell::new([false; 3]);
    let rects = RefCell::new([Rect::NOTHING; 3]);
    let mut show = |ui: &mut Ui| {
        let a = plate_button(ui, Variant::Success, Some(Icon::Play), "run", Some("⌘K"));
        let b = ui
            .add_enabled_ui(false, |ui| {
                plate_button(ui, Variant::Success, Some(Icon::Play), "run", None)
            })
            .inner;
        let c = PlateButton::new(Variant::Success, "run")
            .busy(true)
            .busy_label("starting…")
            .show(ui);
        let mut k = clicked.borrow_mut();
        let mut r = rects.borrow_mut();
        for (i, resp) in [a, b, c].into_iter().enumerate() {
            k[i] |= resp.clicked();
            r[i] = resp.rect;
        }
    };
    run(&ctx, vec![], &mut show);
    for i in 0..3 {
        let at = rects.borrow()[i].center();
        run(&ctx, vec![Event::PointerMoved(at)], &mut show);
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(&ctx, vec![press(true)], &mut show);
        run(&ctx, vec![press(false)], &mut show);
    }
    assert_eq!(*clicked.borrow(), [true, false, false]);
}

#[test]
fn idle_plates_do_not_repaint() {
    let ctx = ctx_at(1.0);
    for pass in 0..4 {
        let out = run(&ctx, vec![], |ui| {
            sheet(ui);
        });
        if pass >= 2 {
            let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            assert_eq!(delay, Duration::MAX, "pass {pass}");
        }
    }
}

#[test]
fn icons_render_as_glyphs_in_plates() {
    let ctx = ctx_at(1.0);
    let out = run(&ctx, vec![], |ui| {
        plate_button(
            ui,
            Variant::Destructive,
            Some(Icon::Trash2),
            "delete",
            Some("⌘⌫"),
        );
    });
    let texts: Vec<String> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&Icon::Trash2.to_string()), "{texts:?}");
    assert!(texts.contains(&"DELETE".to_owned()), "{texts:?}");
    assert!(texts.contains(&"⌘⌫".to_owned()), "{texts:?}");
}

/// Every enabled plate state keeps its label readable (≥ 4.5:1) in both built-in themes; a
/// plate without a fill is read against the theme background. Disabled plates are exempt.
#[test]
fn labels_stay_readable_in_both_themes() {
    use twenty2nd_ui::theme::{contrast, dark, light};
    for theme in [dark(), light()] {
        for variant in Variant::ALL {
            for state in [
                PlateState::Default,
                PlateState::Focus,
                PlateState::Hover,
                PlateState::Pressed,
                PlateState::Busy,
            ] {
                let look = plate_look_in(theme, variant, state);
                let behind = look.fill.unwrap_or(theme.bg);
                let ratio = contrast(look.text, behind);
                assert!(
                    ratio >= 4.5,
                    "{} {variant:?} {state:?}: {ratio:.2}",
                    theme.name
                );
            }
        }
    }
}

#[test]
fn plate_look_reads_the_current_theme() {
    let theme = twenty2nd_ui::theme::t();
    for variant in Variant::ALL {
        assert_eq!(
            plate_look(variant, PlateState::Hover),
            plate_look_in(theme, variant, PlateState::Hover)
        );
    }
}

use egui::{pos2, Shape};
use twenty2nd_ui::status_mark::{status_mark, MarkKind};
use twenty2nd_ui::theme;

fn paint(kind: MarkKind) -> Vec<Shape> {
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let p = ui.ctx().layer_painter(egui::LayerId::background());
        status_mark(&p, pos2(20.0, 20.0), kind, 0.3, theme::dark());
    });
    out.textures_delta.clear();
    out.shapes.into_iter().map(|c| c.shape).collect()
}

#[test]
fn every_kind_paints_something() {
    for k in [
        MarkKind::Running,
        MarkKind::Waiting,
        MarkKind::Done,
        MarkKind::Idle,
    ] {
        assert!(!paint(k).is_empty(), "{k:?}");
    }
}

#[test]
fn idle_is_faint_at_reduced_alpha() {
    let t = theme::dark();
    let shapes = paint(MarkKind::Idle);
    let Shape::Circle(c) = &shapes[0] else {
        panic!("expected a circle");
    };
    assert_eq!(c.fill, t.faint.gamma_multiply(0.55));
    assert!(c.fill.a() < t.faint.a());
}

#[test]
fn waiting_paints_halo_and_dot() {
    let shapes = paint(MarkKind::Waiting);
    let circles = shapes
        .iter()
        .filter(|s| matches!(s, Shape::Circle(_)))
        .count();
    assert_eq!(circles, 2);
}

#[test]
fn running_paints_a_path() {
    let shapes = paint(MarkKind::Running);
    assert!(shapes
        .iter()
        .any(|s| matches!(s, Shape::Path(_) | Shape::LineSegment { .. })));
}

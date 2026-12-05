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

/// Repaint delay egui reports after a few settled frames (egui's first frames always ask for
/// an immediate repaint of their own).
fn repaint_delay(clip: egui::Rect) -> std::time::Duration {
    let ctx = egui::Context::default();
    let mut delay = std::time::Duration::ZERO;
    for i in 0..4 {
        let raw = egui::RawInput {
            time: Some(i as f64 * 0.1),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            let p = ui
                .ctx()
                .layer_painter(egui::LayerId::background())
                .with_clip_rect(clip);
            status_mark(&p, pos2(20.0, 20.0), MarkKind::Running, 0.3, theme::dark());
        });
        out.textures_delta.clear();
        delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    }
    delay
}

#[test]
fn running_outside_clip_schedules_no_repaint() {
    let clip = egui::Rect::from_min_size(pos2(200.0, 200.0), egui::vec2(50.0, 50.0));
    assert!(repaint_delay(clip) > std::time::Duration::from_secs(1));
}

#[test]
fn running_inside_clip_schedules_a_repaint() {
    let clip = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(100.0, 100.0));
    assert!(repaint_delay(clip) <= std::time::Duration::from_millis(100));
}

/// The running mark's shapes and the repaint delay after a few frames at `time`s, with the
/// window focused or not.
fn running_in_window(focused: bool, time: f64) -> (Vec<Shape>, std::time::Duration) {
    let ctx = egui::Context::default();
    let mut last = (Vec::new(), std::time::Duration::ZERO);
    for i in 0..4 {
        let mut raw = egui::RawInput {
            time: Some(i as f64 * 0.1),
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .focused = Some(focused);
        let mut out = ctx.run_ui(raw, |ui| {
            let p = ui.ctx().layer_painter(egui::LayerId::background());
            status_mark(&p, pos2(20.0, 20.0), MarkKind::Running, time, theme::dark());
        });
        out.textures_delta.clear();
        last = (
            out.shapes.into_iter().map(|c| c.shape).collect(),
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
        );
    }
    last
}

#[test]
fn running_in_an_unfocused_window_is_static_and_schedules_no_repaint() {
    let (a, delay) = running_in_window(false, 0.3);
    let (b, _) = running_in_window(false, 0.6);
    assert!(!a.is_empty(), "still drawn");
    assert_eq!(format!("{a:?}"), format!("{b:?}"), "no animation");
    assert!(delay > std::time::Duration::from_secs(1), "{delay:?}");
    // Focused: it turns and asks for its next frame.
    let (c, delay) = running_in_window(true, 0.3);
    let (d, _) = running_in_window(true, 0.6);
    assert_ne!(format!("{c:?}"), format!("{d:?}"));
    assert!(delay <= std::time::Duration::from_millis(100), "{delay:?}");
}

//! The pane/tab status mark, with egui's geometry (`crates/ui/src/status_mark.rs`): a spinner
//! (Running), a dot with a halo (Waiting) or a dot (Done, Idle).

use std::f32::consts::TAU;

use gpui::{
    canvas, fill, point, px, size, Bounds, Hsla, IntoElement, PathBuilder, Pixels, Point,
    Styled as _, Window,
};
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::Theme;

use crate::color::hsla;
use crate::kit::spinner;

/// Outer diameter of the spinner, in points.
pub const SPINNER_SIZE: f32 = 11.0;
/// Visible part of the spinner arc, in turns.
pub const SWEEP_TURNS: f32 = 0.75;
/// The spinner's stroke width.
pub const STROKE: f32 = 2.0;
/// Radius of the Waiting / Done / Idle dots.
pub const DOT_RADIUS: f32 = 4.0;
/// Width of the Waiting halo around the dot.
pub const HALO: f32 = 3.0;
/// Alpha of the Waiting halo, as a factor of `waiting`.
pub const HALO_ALPHA: f32 = 0.25;
/// Alpha of the Idle dot, as a factor of `faint`.
pub const IDLE_ALPHA: f32 = 0.55;
/// The mark's box: the halo's diameter (the widest mark).
pub const BOX: f32 = 2.0 * (DOT_RADIUS + HALO);

fn with_alpha(mut c: Hsla, factor: f32) -> Hsla {
    c.a *= factor;
    c
}

/// The mark for `kind`, centred in a [`BOX`]-point square. A Running mark starts its arc at
/// `phase` turns (the caller passes `Spinner::phase(now)`) and registers with the spinner
/// ([`spinner::painted`]); in an inactive window it is drawn still, like egui's.
pub fn status_mark(kind: MarkKind, theme: &Theme, phase: f32) -> impl IntoElement {
    let running = hsla(theme.running);
    let waiting = hsla(theme.waiting);
    let faint = hsla(theme.faint);
    let error = hsla(theme.error);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let c = bounds.center();
            match kind {
                MarkKind::Running => {
                    let active = window.is_window_active();
                    spinner::painted(window, cx);
                    let start = if active { phase } else { 0.0 };
                    paint_arc(window, c, start, running);
                }
                MarkKind::Waiting => {
                    dot(
                        window,
                        c,
                        DOT_RADIUS + HALO,
                        with_alpha(waiting, HALO_ALPHA),
                    );
                    dot(window, c, DOT_RADIUS, waiting);
                }
                MarkKind::Done => dot(window, c, DOT_RADIUS, running),
                MarkKind::Idle => dot(window, c, DOT_RADIUS, with_alpha(faint, IDLE_ALPHA)),
                // Scaffold (A0): a plain dot until G1 draws the ring; only reachable with
                // `Features::program_status` on.
                MarkKind::Error => dot(window, c, DOT_RADIUS, error),
            }
        },
    )
    .flex_none()
    .size(px(BOX))
}

fn dot(window: &mut Window, c: Point<Pixels>, r: f32, color: Hsla) {
    let b = Bounds::centered_at(c, size(px(2.0 * r), px(2.0 * r)));
    // radius: pill (a dot of radius `r`).
    window.paint_quad(fill(b, color).corner_radii(px(r)));
}

/// The arc's points: 25 from `start` turns over [`SWEEP_TURNS`], at the stroke's centre radius.
pub fn arc_points(c: (f32, f32), start_turns: f32) -> Vec<(f32, f32)> {
    let r = SPINNER_SIZE / 2.0 - 1.0;
    let start = start_turns * TAU;
    let sweep = TAU * SWEEP_TURNS;
    (0..=24)
        .map(|i| {
            let a = start + sweep * (i as f32 / 24.0);
            (c.0 + a.cos() * r, c.1 + a.sin() * r)
        })
        .collect()
}

fn paint_arc(window: &mut Window, c: Point<Pixels>, start: f32, color: Hsla) {
    let pts = arc_points((f32::from(c.x), f32::from(c.y)), start);
    let mut path = PathBuilder::stroke(px(STROKE));
    for (i, &(x, y)) in pts.iter().enumerate() {
        let p = point(px(x), px(y));
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_is_egui_s() {
        assert_eq!(BOX, 14.0);
        let pts = arc_points((0.0, 0.0), 0.0);
        assert_eq!(pts.len(), 25);
        // Radius 4.5 (11 pt outer diameter, 2 pt stroke centred 1 pt in).
        for &(x, y) in &pts {
            assert!(((x * x + y * y).sqrt() - 4.5).abs() < 1e-4);
        }
        assert!((pts[0].0 - 4.5).abs() < 1e-4 && pts[0].1.abs() < 1e-4);
        // Three quarters of a turn: the arc ends at -90°.
        let end = pts[24];
        assert!(end.0.abs() < 1e-3 && (end.1 + 4.5).abs() < 1e-3, "{end:?}");
        // A quarter-turn phase starts at +90°.
        let q = arc_points((0.0, 0.0), 0.25)[0];
        assert!(q.0.abs() < 1e-3 && (q.1 - 4.5).abs() < 1e-3, "{q:?}");
    }
}

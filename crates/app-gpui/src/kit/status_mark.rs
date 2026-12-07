//! The pane/tab status mark, with egui's geometry (`crates/ui/src/status_mark.rs`): a spinner
//! (Running), a dot with a halo (Waiting) or a dot (Done, Idle). Rex adopt (G1): a Running
//! program that reports progress shows a static pie instead of the spinner, and Error is a dot
//! in `error` inside a thin ring of it. Colour only where it carries meaning (decision 11):
//! the pie is `running`, the Error mark `error`.
//!
//! [`shapes`] says what a mark draws (the tests read it); [`status_mark`] paints it, and
//! [`still_mark`] paints it without ever asking the spinner for frames (the watched pane's).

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
/// The progress pie's diameter (the spinner's, so the mark does not jump).
pub const PIE_SIZE: f32 = SPINNER_SIZE;
/// Alpha of the pie's track (the part still to go), as a factor of `running`.
pub const PIE_TRACK_ALPHA: f32 = HALO_ALPHA;
/// The Error mark: its dot's radius, and its ring's width and centre-line radius (outer edge
/// 6 pt, inside the [`BOX`]; a 1.5 pt gap between dot and ring).
pub const ERROR_DOT: f32 = 3.0;
pub const ERROR_RING: f32 = 1.5;
pub const ERROR_RING_RADIUS: f32 = 5.25;

/// One part of a mark, centred in its box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// The spinner's arc from `start` turns (see [`arc_points`]).
    Arc { start: f32, color: Hsla },
    /// A filled disc of radius `r`.
    Dot { r: f32, color: Hsla },
    /// A circle stroked `width` wide on radius `r`.
    Ring { r: f32, width: f32, color: Hsla },
    /// A wedge of the pie ([`PIE_SIZE`]) from 12 o'clock, clockwise, `fraction` of a turn.
    Pie { fraction: f32, color: Hsla },
}

fn with_alpha(mut c: Hsla, factor: f32) -> Hsla {
    c.a *= factor;
    c
}

/// What the mark for `kind` draws, back to front. A Running mark with `progress` (0–100) is a
/// pie; without, the spinner's arc (at phase 0: [`status_mark`] turns it). `progress` means
/// nothing to the other kinds.
pub fn shapes(kind: MarkKind, theme: &Theme, progress: Option<u8>) -> Vec<Shape> {
    let running = hsla(theme.running);
    let waiting = hsla(theme.waiting);
    match kind {
        MarkKind::Running => match progress {
            Some(p) => {
                let track = Shape::Dot {
                    r: PIE_SIZE / 2.0,
                    color: with_alpha(running, PIE_TRACK_ALPHA),
                };
                let fraction = f32::from(p.min(100)) / 100.0;
                if fraction > 0.0 {
                    vec![
                        track,
                        Shape::Pie {
                            fraction,
                            color: running,
                        },
                    ]
                } else {
                    vec![track]
                }
            }
            None => vec![Shape::Arc {
                start: 0.0,
                color: running,
            }],
        },
        MarkKind::Waiting => vec![
            Shape::Dot {
                r: DOT_RADIUS + HALO,
                color: with_alpha(waiting, HALO_ALPHA),
            },
            Shape::Dot {
                r: DOT_RADIUS,
                color: waiting,
            },
        ],
        MarkKind::Done => vec![Shape::Dot {
            r: DOT_RADIUS,
            color: running,
        }],
        MarkKind::Idle => vec![Shape::Dot {
            r: DOT_RADIUS,
            color: with_alpha(hsla(theme.faint), IDLE_ALPHA),
        }],
        MarkKind::Error => {
            let error = hsla(theme.error);
            vec![
                Shape::Ring {
                    r: ERROR_RING_RADIUS,
                    width: ERROR_RING,
                    color: error,
                },
                Shape::Dot {
                    r: ERROR_DOT,
                    color: error,
                },
            ]
        }
    }
}

/// The mark for `kind`, centred in a [`BOX`]-point square. A spinning Running mark starts its
/// arc at `phase` turns (the caller passes `Spinner::phase(now)`) and registers with the
/// spinner ([`spinner::painted`]); in an inactive window it is drawn still, like egui's. With
/// `progress` a Running mark is a static pie and asks for no frames.
pub fn status_mark(
    kind: MarkKind,
    theme: &Theme,
    phase: f32,
    progress: Option<u8>,
) -> impl IntoElement {
    mark(kind, theme, Some(phase), progress)
}

/// [`status_mark`] that never animates: the spinner's arc stands at its start and no frame is
/// asked for (the mark of the pane being watched).
pub fn still_mark(kind: MarkKind, theme: &Theme, progress: Option<u8>) -> impl IntoElement {
    mark(kind, theme, None, progress)
}

fn mark(
    kind: MarkKind,
    theme: &Theme,
    phase: Option<f32>,
    progress: Option<u8>,
) -> impl IntoElement {
    let parts = shapes(kind, theme, progress);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let c = bounds.center();
            for part in &parts {
                match *part {
                    Shape::Arc { color, .. } => {
                        let start = match phase {
                            Some(phase) => {
                                let active = window.is_window_active();
                                spinner::painted(window, cx);
                                if active {
                                    phase
                                } else {
                                    0.0
                                }
                            }
                            None => 0.0,
                        };
                        paint_arc(window, c, start, color);
                    }
                    Shape::Dot { r, color } => dot(window, c, r, color),
                    Shape::Ring { r, width, color } => ring(window, c, r, width, color),
                    Shape::Pie { fraction, color } => pie(window, c, fraction, color),
                }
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

/// Points on a circle of radius `r` around `c`, from `start` turns (0 = 3 o'clock, as
/// [`arc_points`]) over `turns`, `n + 1` of them.
fn circle_points(c: (f32, f32), r: f32, start: f32, turns: f32, n: usize) -> Vec<(f32, f32)> {
    (0..=n)
        .map(|i| {
            let a = (start + turns * (i as f32 / n as f32)) * TAU;
            (c.0 + a.cos() * r, c.1 + a.sin() * r)
        })
        .collect()
}

fn ring(window: &mut Window, c: Point<Pixels>, r: f32, width: f32, color: Hsla) {
    let pts = circle_points((f32::from(c.x), f32::from(c.y)), r, 0.0, 1.0, 48);
    let mut path = PathBuilder::stroke(px(width));
    for (i, &(x, y)) in pts.iter().enumerate() {
        let p = point(px(x), px(y));
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// The wedge's outline: the centre, then the rim from 12 o'clock clockwise over `fraction`.
pub fn pie_points(c: (f32, f32), fraction: f32) -> Vec<(f32, f32)> {
    let n = ((fraction * 48.0).ceil() as usize).max(2);
    let mut pts = vec![c];
    // Screen y grows downwards: -0.25 turns is 12 o'clock, increasing turns go clockwise.
    pts.extend(circle_points(c, PIE_SIZE / 2.0, -0.25, fraction, n));
    pts
}

fn pie(window: &mut Window, c: Point<Pixels>, fraction: f32, color: Hsla) {
    if fraction >= 1.0 {
        dot(window, c, PIE_SIZE / 2.0, color);
        return;
    }
    let pts = pie_points((f32::from(c.x), f32::from(c.y)), fraction);
    let mut path = PathBuilder::fill();
    for (i, &(x, y)) in pts.iter().enumerate() {
        let p = point(px(x), px(y));
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// The arc's points: 25 from `start` turns over [`SWEEP_TURNS`], at the stroke's centre radius.
pub fn arc_points(c: (f32, f32), start_turns: f32) -> Vec<(f32, f32)> {
    circle_points(c, SPINNER_SIZE / 2.0 - 1.0, start_turns, SWEEP_TURNS, 24)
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
    use twenty2nd_design::theme::{dark, light};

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

    #[test]
    fn error_is_a_dot_in_a_ring_inside_the_box() {
        for theme in [dark(), light()] {
            let e = hsla(theme.error);
            assert_eq!(
                shapes(MarkKind::Error, theme, Some(50)),
                vec![
                    Shape::Ring {
                        r: ERROR_RING_RADIUS,
                        width: ERROR_RING,
                        color: e
                    },
                    Shape::Dot {
                        r: ERROR_DOT,
                        color: e
                    },
                ]
            );
        }
        // The ring's outer edge stays in the box, with a gap to the dot.
        const { assert!(ERROR_RING_RADIUS + ERROR_RING / 2.0 <= BOX / 2.0) };
        const { assert!(ERROR_RING_RADIUS - ERROR_RING / 2.0 > ERROR_DOT) };
    }

    #[test]
    fn pie_starts_at_twelve_and_goes_clockwise() {
        let pts = pie_points((0.0, 0.0), 0.25);
        assert_eq!(pts[0], (0.0, 0.0), "the centre");
        let top = pts[1];
        assert!(top.0.abs() < 1e-4 && (top.1 + 5.5).abs() < 1e-4, "{top:?}");
        let end = *pts.last().unwrap();
        assert!((end.0 - 5.5).abs() < 1e-3 && end.1.abs() < 1e-3, "{end:?}");
        // Progress is clamped to a whole turn; 0 is the track alone.
        let t = dark();
        let full = shapes(MarkKind::Running, t, Some(250));
        assert!(matches!(full[1], Shape::Pie { fraction, .. } if fraction == 1.0));
        assert_eq!(shapes(MarkKind::Running, t, Some(0)).len(), 1);
        // Progress does not change the other marks.
        assert_eq!(
            shapes(MarkKind::Waiting, t, Some(30)),
            shapes(MarkKind::Waiting, t, None)
        );
    }
}

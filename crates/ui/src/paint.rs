//! Painters: pixel-snapped hairlines, the diagonal hatch and `+` marks.
//!
//! A hairline is 1 point rounded to whole physical pixels, so rules stay crisp at 1x, 1.5x and
//! 2x. Hatch lines are the rising diagonals `x + y = k * pitch` in window coordinates, so
//! adjacent hatched areas line up.

use egui::{pos2, Color32, Painter, Pos2, Rangef, Rect, Shape, Stroke};

use crate::theme::t;
use crate::tokens::{HATCH_PITCH, MARK_ARM};

/// Physical pixels of a hairline at `ppp` pixels per point.
pub fn hair_px(ppp: f32) -> f32 {
    ppp.round().max(1.0)
}

/// Width of a hairline in points.
pub fn hair_width(ppp: f32) -> f32 {
    hair_px(ppp) / ppp
}

/// Position (points) of a hairline centre near `v`: an odd pixel count is centred on the
/// pixel containing `v`, an even one on the nearest pixel boundary.
pub fn snap(v: f32, ppp: f32) -> f32 {
    let px = v * ppp;
    if hair_px(ppp) as u32 % 2 == 1 {
        (px.floor() + 0.5) / ppp
    } else {
        px.round() / ppp
    }
}

fn ppp(painter: &Painter) -> f32 {
    painter.pixels_per_point()
}

/// One horizontal hairline at `y` across `x`.
pub fn hline(painter: &Painter, y: f32, x: Rangef, color: Color32) {
    let ppp = ppp(painter);
    let y = snap(y, ppp);
    painter.line_segment(
        [pos2(x.min, y), pos2(x.max, y)],
        Stroke::new(hair_width(ppp), color),
    );
}

/// One vertical hairline at `x` across `y`.
pub fn vline(painter: &Painter, x: f32, y: Rangef, color: Color32) {
    let ppp = ppp(painter);
    let x = snap(x, ppp);
    painter.line_segment(
        [pos2(x, y.min), pos2(x, y.max)],
        Stroke::new(hair_width(ppp), color),
    );
}

/// The hatch diagonals `x + y = k * pitch` clipped to `rect`, each from its lower-left to its
/// upper-right end; zero-length pieces (corners) are dropped.
pub fn hatch_segments(rect: Rect, pitch: f32) -> Vec<[Pos2; 2]> {
    if pitch.is_nan() || pitch <= 0.0 || !rect.is_positive() {
        return Vec::new();
    }
    let first = ((rect.min.x + rect.min.y) / pitch).ceil() as i64;
    let last = ((rect.max.x + rect.max.y) / pitch).floor() as i64;
    (first..=last)
        .filter_map(|k| {
            let c = k as f32 * pitch;
            let x0 = rect.min.x.max(c - rect.max.y);
            let x1 = rect.max.x.min(c - rect.min.y);
            (x1 > x0).then(|| [pos2(x0, c - x0), pos2(x1, c - x1)])
        })
        .collect()
}

/// Hatch `rect` with `HATCH_PITCH` diagonals in the theme's `hatch`, one hairline wide.
pub fn hatch(painter: &Painter, rect: Rect) {
    let stroke = Stroke::new(hair_width(ppp(painter)), t().hatch);
    painter.extend(
        hatch_segments(rect, HATCH_PITCH)
            .into_iter()
            .map(|points| Shape::LineSegment { points, stroke }),
    );
}

/// A `+`: a horizontal then a vertical segment of length `arm` centred on `center`.
pub fn mark_segments(center: Pos2, arm: f32) -> [[Pos2; 2]; 2] {
    let h = arm / 2.0;
    [
        [pos2(center.x - h, center.y), pos2(center.x + h, center.y)],
        [pos2(center.x, center.y - h), pos2(center.x, center.y + h)],
    ]
}

/// A `MARK_ARM` `+` mark at `center`, both strokes snapped to whole pixels.
pub fn plus_mark(painter: &Painter, center: Pos2, color: Color32) {
    let ppp = ppp(painter);
    let center = pos2(snap(center.x, ppp), snap(center.y, ppp));
    let stroke = Stroke::new(hair_width(ppp), color);
    for points in mark_segments(center, MARK_ARM) {
        painter.line_segment(points, stroke);
    }
}

/// An `arm`-long `+` mark at `center`, both strokes snapped to whole pixels.
pub fn plus_mark_sized(painter: &Painter, center: Pos2, arm: f32, color: Color32) {
    let ppp = ppp(painter);
    let center = pos2(snap(center.x, ppp), snap(center.y, ppp));
    let stroke = Stroke::new(hair_width(ppp), color);
    for points in mark_segments(center, arm) {
        painter.line_segment(points, stroke);
    }
}

/// Centres of four marks `out` points diagonally outside each corner of `rect`
/// (top-left, top-right, bottom-left, bottom-right).
pub fn outside_mark_centers(rect: Rect, out: f32) -> [Pos2; 4] {
    [
        pos2(rect.min.x - out, rect.min.y - out),
        pos2(rect.max.x + out, rect.min.y - out),
        pos2(rect.min.x - out, rect.max.y + out),
        pos2(rect.max.x + out, rect.max.y + out),
    ]
}

/// The plates' focus: `arm`-long `+` crosses `out` points outside each corner of `rect`, never
/// touching it (no outline ring).
pub fn corner_marks_outside(painter: &Painter, rect: Rect, arm: f32, out: f32, color: Color32) {
    for center in outside_mark_centers(rect, out) {
        plus_mark_sized(painter, center, arm, color);
    }
}

/// Rising diagonal stripes `width` points wide every `pitch` (in `x + y`) in `color`, clipped to
/// `rect` (the busy plate's dark stripes).
pub fn stripes(painter: &Painter, rect: Rect, pitch: f32, width: f32, color: Color32) {
    let clipped = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let stroke = Stroke::new(width, color);
    clipped.extend(
        hatch_segments(rect, pitch)
            .into_iter()
            .map(|points| Shape::LineSegment { points, stroke }),
    );
}

/// [`hatch`] clipped to `rect`, so the hairlines' half pixels stay inside it.
pub fn hatch_clipped(painter: &Painter, rect: Rect) {
    hatch(
        &painter.with_clip_rect(rect.intersect(painter.clip_rect())),
        rect,
    );
}

/// `+` marks on the four corners of `rect` (keyboard focus, sidebar joints).
pub fn corner_marks(painter: &Painter, rect: Rect, color: Color32) {
    for corner in [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ] {
        plus_mark(painter, corner, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hair_width_values() {
        assert_eq!(hair_width(1.0), 1.0);
        assert_eq!(hair_width(2.0), 1.0);
        assert_eq!(hair_width(1.5), 2.0 / 1.5);
        assert_eq!(hair_px(0.5), 1.0);
    }

    #[test]
    fn snap_at_1x() {
        assert_eq!(snap(10.0, 1.0), 10.5);
        assert_eq!(snap(10.7, 1.0), 10.5);
    }

    #[test]
    fn snap_at_2x() {
        assert_eq!(snap(10.0, 2.0), 10.0);
        assert_eq!(snap(10.3, 2.0), 10.5);
    }

    #[test]
    fn snap_at_1_5x() {
        assert_eq!(snap(10.0, 1.5), 10.0);
        // A 3x display has a 3-pixel (odd) hairline: centre of the pixel.
        assert_eq!(snap(10.0, 3.0), 30.5 / 3.0);
    }

    #[test]
    fn hatch_count_20_square() {
        let segs = hatch_segments(Rect::from_min_max(pos2(0.0, 0.0), pos2(20.0, 20.0)), 10.0);
        assert_eq!(segs.len(), 3);
        for (seg, k) in segs.iter().zip([1.0, 2.0, 3.0]) {
            for p in seg {
                assert_eq!(p.x + p.y, k * 10.0);
            }
        }
    }

    #[test]
    fn hatch_segments_inside_rect() {
        let rect = Rect::from_min_max(pos2(13.0, 7.0), pos2(171.0, 45.5));
        let segs = hatch_segments(rect, 10.0);
        assert!(!segs.is_empty());
        for [a, b] in segs {
            assert!(rect.contains(a) && rect.contains(b), "{a:?} {b:?}");
            assert!(a.distance(b) > 0.0);
            assert!(b.x > a.x && b.y < a.y, "rising diagonal");
        }
    }

    #[test]
    fn hatch_is_anchored_to_window() {
        let left = hatch_segments(Rect::from_min_max(pos2(0.0, 0.0), pos2(20.0, 20.0)), 10.0);
        let right = hatch_segments(Rect::from_min_max(pos2(20.0, 0.0), pos2(40.0, 20.0)), 10.0);
        let crossing: Vec<Pos2> = left
            .iter()
            .map(|s| s[1])
            .filter(|p| p.x == 20.0 && p.y > 0.0)
            .collect();
        assert!(!crossing.is_empty());
        for p in crossing {
            assert!(right.iter().any(|s| s[0] == p), "{p:?} does not continue");
        }
    }

    #[test]
    fn hatch_empty_rect_is_empty() {
        assert!(hatch_segments(Rect::NOTHING, 10.0).is_empty());
        let flat = Rect::from_min_max(pos2(0.0, 5.0), pos2(30.0, 5.0));
        assert!(hatch_segments(flat, 10.0).is_empty());
    }

    #[test]
    fn plus_mark_geometry() {
        assert_eq!(
            mark_segments(pos2(304.0, 36.0), 11.0),
            [
                [pos2(298.5, 36.0), pos2(309.5, 36.0)],
                [pos2(304.0, 30.5), pos2(304.0, 41.5)],
            ]
        );
    }

    #[test]
    fn outside_marks_clear_the_rect() {
        let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(110.0, 46.0));
        let [tl, tr, bl, br] = outside_mark_centers(rect, 3.5);
        assert_eq!(tl, pos2(6.5, 16.5));
        assert_eq!(tr, pos2(113.5, 16.5));
        assert_eq!(bl, pos2(6.5, 49.5));
        assert_eq!(br, pos2(113.5, 49.5));
        // A 7 px cross 3.5 px out ends exactly on the corner's row and column.
        for [a, b] in mark_segments(tl, 7.0) {
            assert!(a.x <= rect.min.x && b.x <= rect.min.x && a.y <= rect.min.y);
        }
    }

    #[test]
    fn hline_is_one_hair_at_2x() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(2.0);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            hline(ui.painter(), 10.3, Rangef::new(0.0, 100.0), Color32::WHITE);
        });
        out.textures_delta.clear();
        let lines: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                Shape::LineSegment { points, stroke } => Some((*points, *stroke)),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 1);
        let (points, stroke) = lines[0];
        assert_eq!(stroke.width, 1.0);
        assert_eq!(points[0].y, snap(10.3, 2.0));
        assert_eq!(points[1].y, snap(10.3, 2.0));
    }
}

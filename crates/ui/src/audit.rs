//! Shape audit: the CI "square everything" check on headless `Context::run_ui` output.
//!
//! Flags rounded rects, shadows (blurred rects), painted circles and ellipses, outline boxes
//! (stroked rects or closed paths with no fill), framed fills (a filled rect or closed path
//! with any stroke but the rule hairline: 1 hair in the theme's `rule`, kept for popups and
//! menus) and dashed lines (six or more collinear, equal-length segments with equal gaps). Text
//! glyphs are not shapes and always pass.

use egui::epaint::{ClippedShape, ColorMode, CornerRadius, Shape};
use egui::{Color32, Pos2, Rect, Stroke};

use crate::color::c32;
use crate::theme::t;
use crate::tokens::COLOR_BUSY_STRIPE;

/// A shape the portfolio design language forbids.
#[derive(Debug, Clone, PartialEq)]
pub enum Violation {
    RoundedRect(Rect),
    Shadow(Rect),
    Circle(Pos2),
    OutlineBox(Rect),
    /// A filled rect or closed path with a frame stroke other than the rule hairline.
    StrokedFill(Rect),
    Dashed,
}

/// Every violation in `shapes`, recursing into `Shape::Vec`.
pub fn audit(shapes: &[ClippedShape]) -> Vec<Violation> {
    let mut found = Vec::new();
    let mut segments = Vec::new();
    for clipped in shapes {
        visit(&clipped.shape, &mut found, &mut segments);
    }
    found.extend(dashed_runs(segments));
    found
}

fn visit(shape: &Shape, found: &mut Vec<Violation>, segments: &mut Vec<[Pos2; 2]>) {
    match shape {
        Shape::Vec(shapes) => {
            for shape in shapes {
                visit(shape, found, segments);
            }
        }
        Shape::Rect(rect) => {
            if rect.corner_radius != CornerRadius::ZERO {
                found.push(Violation::RoundedRect(rect.rect));
            }
            if rect.blur_width > 0.0 {
                found.push(Violation::Shadow(rect.rect));
            }
            if rect.stroke.width > 0.0 && rect.fill.a() == 0 {
                found.push(Violation::OutlineBox(rect.rect));
            } else if rect.fill.a() > 0 && !allowed_frame(rect.stroke) {
                found.push(Violation::StrokedFill(rect.rect));
            }
        }
        Shape::Circle(circle) => found.push(Violation::Circle(circle.center)),
        Shape::Ellipse(ellipse) => found.push(Violation::Circle(ellipse.center)),
        Shape::Path(path) => {
            let bounds = || Rect::from_points(&path.points);
            let width = path.stroke.width;
            if path.closed && width > 0.0 && path.fill.a() == 0 {
                found.push(Violation::OutlineBox(bounds()));
            } else if path.closed && path.fill.a() > 0 && width > 0.0 {
                // A gradient (UV) frame is never the rule hairline.
                let color = match path.stroke.color {
                    ColorMode::Solid(color) => color,
                    ColorMode::UV(_) => Color32::RED,
                };
                if !allowed_frame(Stroke::new(width, color)) {
                    found.push(Violation::StrokedFill(bounds()));
                }
            }
        }
        Shape::LineSegment { points, stroke }
            if stroke.width > 0.0 && points[0] != points[1] && !is_pattern(stroke.color) =>
        {
            segments.push(*points);
        }
        _ => {}
    }
}

/// Hatch and busy-stripe diagonals are area fills: hatched plates side by side line up into
/// equal pieces on one diagonal, which is not a dashed frame.
fn is_pattern(color: Color32) -> bool {
    color == t().hatch || color == c32(COLOR_BUSY_STRIPE)
}

/// No frame, or the rule hairline: the current theme's `rule`, at most 1.5 points (one hair up
/// to 1.5x).
fn allowed_frame(stroke: Stroke) -> bool {
    stroke.width <= 0.0
        || stroke.color.a() == 0
        || (stroke.color == t().rule && stroke.width <= 1.5)
}

/// Fewest equal dashes with equal gaps that make a dashed line.
const MIN_DASHES: usize = 6;
const EPS: f32 = 1e-3;

/// Quantized direction (x, y) and offset of an infinite line.
type LineKey = (i64, i64, i64);

/// One [`Violation::Dashed`] per line holding a run of [`MIN_DASHES`] collinear segments of
/// equal length separated by equal, non-zero gaps.
fn dashed_runs(segments: Vec<[Pos2; 2]>) -> Vec<Violation> {
    // Group segments by line: canonical direction plus signed distance from the origin.
    let mut lines: Vec<(LineKey, Vec<(f32, f32)>)> = Vec::new();
    for [a, b] in segments {
        let mut dir = (b - a).normalized();
        if dir.x < 0.0 || (dir.x == 0.0 && dir.y < 0.0) {
            dir = -dir;
        }
        let offset = dir.x * a.y - dir.y * a.x;
        let q = |v: f32| (v * 1000.0).round() as i64;
        let key = (q(dir.x), q(dir.y), q(offset / 10.0));
        let (ta, tb) = (a.to_vec2().dot(dir), b.to_vec2().dot(dir));
        let span = (ta.min(tb), ta.max(tb));
        match lines.iter_mut().find(|(k, _)| *k == key) {
            Some((_, spans)) => spans.push(span),
            None => lines.push((key, vec![span])),
        }
    }
    lines
        .into_iter()
        .filter(|(_, spans)| has_dash_run(spans.clone()))
        .map(|_| Violation::Dashed)
        .collect()
}

fn has_dash_run(mut spans: Vec<(f32, f32)>) -> bool {
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut count = 1;
    let mut run_gap = 0.0;
    for pair in spans.windows(2) {
        let [(a0, a1), (b0, b1)] = [pair[0], pair[1]];
        let gap = b0 - a1;
        let dash_pair = gap > EPS && ((b1 - b0) - (a1 - a0)).abs() < EPS;
        if dash_pair && count > 1 && (gap - run_gap).abs() < EPS {
            count += 1;
        } else if dash_pair {
            count = 2;
            run_gap = gap;
        } else {
            count = 1;
        }
        if count >= MIN_DASHES {
            return true;
        }
    }
    false
}

/// Panic listing every violation in `shapes`.
pub fn assert_portfolio_shapes(shapes: &[ClippedShape]) {
    let violations = audit(shapes);
    assert!(
        violations.is_empty(),
        "non-portfolio shapes: {violations:#?}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::{RectShape, Stroke, StrokeKind};
    use egui::{pos2, Color32, Shadow};

    const FG: Color32 = Color32::WHITE;

    fn clipped(shapes: impl IntoIterator<Item = Shape>) -> Vec<ClippedShape> {
        shapes
            .into_iter()
            .map(|shape| ClippedShape::new(Rect::EVERYTHING, shape))
            .collect()
    }

    fn square() -> Rect {
        Rect::from_min_max(pos2(10.0, 10.0), pos2(50.0, 30.0))
    }

    #[test]
    fn rounded_rect_flagged() {
        let shapes = clipped([Shape::Rect(RectShape::filled(square(), 4, FG))]);
        assert_eq!(audit(&shapes), vec![Violation::RoundedRect(square())]);
    }

    #[test]
    fn shadow_flagged() {
        let shadow = Shadow {
            offset: [0, 4],
            blur: 8,
            spread: 0,
            color: Color32::BLACK,
        };
        let shapes = clipped([Shape::Rect(shadow.as_shape(square(), CornerRadius::ZERO))]);
        assert!(audit(&shapes)
            .iter()
            .any(|v| matches!(v, Violation::Shadow(_))));
    }

    #[test]
    fn outline_box_flagged() {
        let stroke = Stroke::new(1.0, FG);
        let shapes = clipped([
            Shape::rect_stroke(square(), 0, stroke, StrokeKind::Inside),
            Shape::closed_line(
                vec![
                    pos2(0.0, 0.0),
                    pos2(10.0, 0.0),
                    pos2(10.0, 10.0),
                    pos2(0.0, 10.0),
                ],
                stroke,
            ),
        ]);
        let found = audit(&shapes);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.iter().all(|v| matches!(v, Violation::OutlineBox(_))));
    }

    #[test]
    fn stroked_filled_rect_flagged() {
        let red = Stroke::new(1.0, Color32::RED);
        let thick_rule = Stroke::new(2.0, t().rule);
        let shapes = clipped([
            Shape::Rect(RectShape::new(square(), 0, FG, red, StrokeKind::Inside)),
            Shape::Rect(RectShape::new(
                square(),
                0,
                FG,
                thick_rule,
                StrokeKind::Inside,
            )),
            Shape::convex_polygon(
                vec![pos2(0.0, 0.0), pos2(9.0, 0.0), pos2(0.0, 9.0)],
                FG,
                red,
            ),
        ]);
        let found = audit(&shapes);
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found.iter().all(|v| matches!(v, Violation::StrokedFill(_))));
    }

    #[test]
    fn rule_hairline_on_filled_rect_passes() {
        // R2 ruling: popups and menus keep a 1 px hairline in the rule colour (also the badge inset).
        let rule = Stroke::new(1.0, t().rule);
        let shapes = clipped([Shape::Rect(RectShape::new(
            square(),
            0,
            FG,
            rule,
            StrokeKind::Inside,
        ))]);
        assert!(audit(&shapes).is_empty());
        // At 1.5x a hairline is 2 physical pixels = 1.33 points.
        let rule_15 = Stroke::new(2.0 / 1.5, t().rule);
        let shapes = clipped([Shape::Rect(RectShape::new(
            square(),
            0,
            FG,
            rule_15,
            StrokeKind::Inside,
        ))]);
        assert!(audit(&shapes).is_empty());
    }

    #[test]
    fn circle_flagged() {
        let shapes = clipped([
            Shape::circle_filled(pos2(5.0, 5.0), 3.0, FG),
            Shape::ellipse_filled(pos2(9.0, 9.0), egui::vec2(3.0, 2.0), FG),
        ]);
        assert_eq!(
            audit(&shapes),
            vec![
                Violation::Circle(pos2(5.0, 5.0)),
                Violation::Circle(pos2(9.0, 9.0))
            ]
        );
    }

    #[test]
    fn filled_square_rect_passes() {
        let shapes = clipped([
            Shape::rect_filled(square(), 0, FG),
            Shape::line_segment([pos2(0.0, 0.5), pos2(100.0, 0.5)], Stroke::new(1.0, FG)),
            // An open polyline (not a box).
            Shape::line(
                vec![pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0)],
                Stroke::new(1.0, FG),
            ),
        ]);
        assert!(audit(&shapes).is_empty());
    }

    #[test]
    fn nested_vec_is_audited() {
        let inner = Shape::Vec(vec![Shape::circle_filled(pos2(1.0, 2.0), 1.0, FG)]);
        let shapes = clipped([Shape::Vec(vec![Shape::Noop, inner])]);
        assert_eq!(audit(&shapes), vec![Violation::Circle(pos2(1.0, 2.0))]);
    }

    #[test]
    fn dashed_line_flagged() {
        let dashes = Shape::dashed_line(
            &[pos2(0.0, 5.0), pos2(200.0, 5.0)],
            Stroke::new(1.0, FG),
            6.0,
            4.0,
        );
        assert_eq!(
            audit(&clipped([Shape::Vec(dashes.clone())])),
            vec![Violation::Dashed]
        );
        // Also when each dash is its own clipped shape.
        assert_eq!(audit(&clipped(dashes)), vec![Violation::Dashed]);
        // Five dashes are not a dashed frame; contiguous equal segments (tab rules) are not dashes.
        let five = Shape::dashed_line(
            &[pos2(0.0, 5.0), pos2(46.0, 5.0)],
            Stroke::new(1.0, FG),
            6.0,
            4.0,
        );
        assert!(audit(&clipped(five)).is_empty());
        let contiguous = (0..8).map(|i| {
            let x = i as f32 * 10.0;
            Shape::line_segment([pos2(x, 0.5), pos2(x + 10.0, 0.5)], Stroke::new(1.0, FG))
        });
        assert!(audit(&clipped(contiguous)).is_empty());
    }

    #[test]
    fn hatched_plates_in_a_row_are_not_dashes() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            for i in 0..8 {
                let x = i as f32 * 40.0;
                let rect = Rect::from_min_max(pos2(x, 0.0), pos2(x + 30.0, 26.0));
                crate::paint::hatch(ui.painter(), rect);
                crate::paint::stripes(ui.painter(), rect, 10.0, 2.0, c32(COLOR_BUSY_STRIPE));
            }
        });
        out.textures_delta.clear();
        assert_portfolio_shapes(&out.shapes);
        // The same pieces in any other colour are still a dashed line.
        let dashes = Shape::dashed_line(
            &[pos2(0.0, 200.0), pos2(200.0, 0.0)],
            Stroke::new(1.0, FG),
            6.0,
            4.0,
        );
        assert_eq!(audit(&clipped(dashes)), vec![Violation::Dashed]);
    }

    #[test]
    fn hatch_passes() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            crate::paint::hatch(
                ui.painter(),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(300.0, 200.0)),
            );
            crate::paint::corner_marks(ui.painter(), square(), FG);
        });
        out.textures_delta.clear();
        assert!(out.shapes.len() > 6);
        assert_portfolio_shapes(&out.shapes);
    }

    #[test]
    fn glyph_dot_passes() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.label("● ○");
        });
        out.textures_delta.clear();
        assert!(out.shapes.iter().any(|c| matches!(c.shape, Shape::Text(_))));
        assert_portfolio_shapes(&out.shapes);
    }
}

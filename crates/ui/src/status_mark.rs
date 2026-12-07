//! The pane/tab status mark: spinner, dot or halo dot.

use std::f32::consts::TAU;
use std::time::Duration;

use egui::{Painter, Pos2, Shape, Stroke};

use crate::theme::Theme;

pub use twenty2nd_design::status::MarkKind;

/// Seconds per spinner turn.
const TURN_SECS: f64 = 0.9;
/// Outer diameter of the spinner, in points.
const SPINNER_SIZE: f32 = 11.0;
/// Radius of the Waiting/Done/Idle dots, in points.
const DOT_RADIUS: f32 = 4.0;
/// Width of the Waiting halo around the dot, in points.
const HALO: f32 = 3.0;
/// Visible part of the spinner arc, in turns.
const SWEEP_TURNS: f32 = 0.75;
/// Spinner repaint interval (about 20 fps keeps CPU low).
const SPINNER_FRAME: Duration = Duration::from_millis(50);

/// Paints the mark centred on `center`. Running animates from `time` (seconds) and asks for a
/// repaint only while the spinner is actually visible (painter visible and the spinner inside
/// its clip rect) and the window is focused (unknown counts as focused), so it never keeps
/// the UI awake for a mark nobody watches; otherwise the spinner is drawn still.
pub fn status_mark(painter: &Painter, center: Pos2, kind: MarkKind, time: f64, theme: &Theme) {
    match kind {
        MarkKind::Running => {
            let focused = painter
                .ctx()
                .input(|i| i.viewport().focused)
                .unwrap_or(true);
            let start = if focused {
                ((time / TURN_SECS).fract() as f32) * TAU
            } else {
                0.0
            };
            let sweep = TAU * SWEEP_TURNS;
            let r = SPINNER_SIZE / 2.0 - 1.0;
            let points: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let a = start + sweep * (i as f32 / 24.0);
                    center + egui::vec2(a.cos(), a.sin()) * r
                })
                .collect();
            painter.add(Shape::line(points, Stroke::new(2.0, theme.running)));
            let bounds = egui::Rect::from_center_size(center, egui::Vec2::splat(SPINNER_SIZE));
            if focused && painter.is_visible() && bounds.intersects(painter.clip_rect()) {
                painter.ctx().request_repaint_after(SPINNER_FRAME);
            }
        }
        // `Error`: unreachable in egui: Features::NONE.
        MarkKind::Waiting | MarkKind::Error => {
            painter.circle_filled(
                center,
                DOT_RADIUS + HALO,
                theme.waiting.gamma_multiply(0.25),
            );
            painter.circle_filled(center, DOT_RADIUS, theme.waiting);
        }
        MarkKind::Done => {
            painter.circle_filled(center, DOT_RADIUS, theme.running);
        }
        MarkKind::Idle => {
            painter.circle_filled(center, DOT_RADIUS, theme.faint.gamma_multiply(0.55));
        }
    }
}

//! The pane/tab status mark: spinner, dot or halo dot.

use std::f32::consts::TAU;

use egui::{Painter, Pos2, Shape, Stroke};

use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Running,
    Waiting,
    Done,
    Idle,
}

/// Seconds per spinner turn.
const TURN_SECS: f64 = 0.9;

/// Paints the mark centred on `center`. Running animates from `time` (seconds) and asks for a
/// repaint, so it only keeps the UI awake while it is drawn.
pub fn status_mark(painter: &Painter, center: Pos2, kind: MarkKind, time: f64, theme: &Theme) {
    match kind {
        MarkKind::Running => {
            let start = ((time / TURN_SECS).fract() as f32) * TAU;
            let sweep = TAU * 0.75;
            let r = 11.0 / 2.0 - 1.0;
            let points: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let a = start + sweep * (i as f32 / 24.0);
                    center + egui::vec2(a.cos(), a.sin()) * r
                })
                .collect();
            painter.add(Shape::line(points, Stroke::new(2.0, theme.running)));
            painter.ctx().request_repaint();
        }
        MarkKind::Waiting => {
            painter.circle_filled(center, 4.0 + 3.0, theme.waiting.gamma_multiply(0.25));
            painter.circle_filled(center, 4.0, theme.waiting);
        }
        MarkKind::Done => {
            painter.circle_filled(center, 4.0, theme.running);
        }
        MarkKind::Idle => {
            painter.circle_filled(center, 4.0, theme.faint.gamma_multiply(0.55));
        }
    }
}

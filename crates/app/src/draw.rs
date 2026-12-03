//! Small painting helpers shared by the sidebar, tab bar, panes and status line.

use eframe::egui::{
    self, text::LayoutJob, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke,
    TextFormat,
};

use crate::theme::{HATCH, MONO_BOLD};

/// UI text size (chrome, not terminal cells).
pub const UI: f32 = 12.5;
/// Small caps labels.
pub const CAPS: f32 = 10.0;

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MONO_BOLD.into()))
}

/// Diagonal hatch filling `rect` (empty areas).
pub fn hatch(painter: &Painter, rect: Rect) {
    let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let step = 10.0;
    let h = rect.height();
    let mut x = rect.min.x - h;
    // Snap the pattern to a global grid so neighbouring hatched areas line up.
    x -= x.rem_euclid(step);
    while x < rect.max.x {
        p.line_segment(
            [Pos2::new(x, rect.max.y), Pos2::new(x + h, rect.min.y)],
            Stroke::new(1.0, HATCH),
        );
        x += step;
    }
}

/// Upper-case label with wide letter spacing, like the spec-sheet captions.
pub fn caps(painter: &Painter, pos: Pos2, align: Align2, label: &str, color: Color32) -> Rect {
    caps_sized(painter, pos, align, label, color, CAPS, 1.2)
}

pub fn caps_sized(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    label: &str,
    color: Color32,
    size: f32,
    spacing: f32,
) -> Rect {
    let mut job = LayoutJob::default();
    job.append(
        &label.to_uppercase(),
        0.0,
        TextFormat {
            font_id: mono(size),
            color,
            extra_letter_spacing: spacing,
            ..Default::default()
        },
    );
    let galley = painter.layout_job(job);
    let rect = align.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// Width of a [`caps`] label.
pub fn caps_width(painter: &Painter, label: &str) -> f32 {
    let mut job = LayoutJob::default();
    job.append(
        &label.to_uppercase(),
        0.0,
        TextFormat {
            font_id: mono(CAPS),
            extra_letter_spacing: 1.2,
            ..Default::default()
        },
    );
    painter.layout_job(job).size().x
}

/// `label` cut from the left (`…tail`) until its [`caps`] width fits `max_w`.
pub fn fit_caps_left(painter: &Painter, label: &str, max_w: f32) -> String {
    if caps_width(painter, label) <= max_w {
        return label.to_owned();
    }
    let chars: Vec<char> = label.chars().collect();
    for start in 1..chars.len() {
        let s: String = std::iter::once('…')
            .chain(chars[start..].iter().copied())
            .collect();
        if caps_width(painter, &s) <= max_w {
            return s;
        }
    }
    String::new()
}

/// Coloured spans laid out on one line from `pos` (left, vertically centred); returns the end x.
pub fn spans(painter: &Painter, pos: Pos2, parts: &[(&str, Color32, bool)]) -> f32 {
    let mut job = LayoutJob::default();
    for (s, color, is_bold) in parts {
        job.append(
            s,
            0.0,
            TextFormat {
                font_id: if *is_bold { bold(UI) } else { mono(UI) },
                color: *color,
                ..Default::default()
            },
        );
    }
    let galley = painter.layout_job(job);
    let rect = Align2::LEFT_CENTER.anchor_size(pos, galley.size());
    let end = rect.max.x;
    painter.galley(rect.min, galley, Color32::WHITE);
    end
}

/// Hairline along the bottom edge of `rect`.
pub fn bottom_rule(painter: &Painter, rect: Rect, color: Color32) {
    painter.hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, color));
}

/// Hairline along the right edge of `rect`.
pub fn right_rule(painter: &Painter, rect: Rect, color: Color32) {
    painter.vline(rect.max.x - 0.5, rect.y_range(), Stroke::new(1.0, color));
}

/// Width `s` takes in `font`.
pub fn width(painter: &Painter, s: &str, font: FontId) -> f32 {
    painter
        .layout_no_wrap(s.to_owned(), font, Color32::WHITE)
        .size()
        .x
}

/// Shorten `s` to at most `max` chars with a trailing ellipsis.
pub fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub fn rect_at(min: Pos2, w: f32, h: f32) -> Rect {
    Rect::from_min_size(min, egui::vec2(w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsize_keeps_short_and_cuts_long() {
        assert_eq!(ellipsize("main", 8), "main");
        assert_eq!(ellipsize("feat/very-long", 8), "feat/ve…");
    }
}

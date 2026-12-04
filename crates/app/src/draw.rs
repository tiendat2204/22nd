//! Small painting helpers shared by the sidebar, tab bar, panes and status line.

use eframe::egui::{
    text::LayoutJob, Align2, Color32, FontFamily, FontId, Painter, Pos2, TextFormat,
};

use crate::theme::MONO_BOLD;

/// UI text size (chrome, not terminal cells).
pub const UI: f32 = twenty2nd_ui::tokens::FONT_BODY_SIZE;
/// Small caps labels.
pub const CAPS: f32 = twenty2nd_ui::tokens::FONT_CAP_SIZE;

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MONO_BOLD.into()))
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

/// Width `s` takes in `font`.
pub fn width(painter: &Painter, s: &str, font: FontId) -> f32 {
    painter
        .layout_no_wrap(s.to_owned(), font, Color32::WHITE)
        .size()
        .x
}

/// `s` cut with a trailing `…` so it is at most `max_w` wide in `font` (whole when it fits).
pub fn fit_width(painter: &Painter, s: &str, font: FontId, max_w: f32) -> String {
    if width(painter, s, font.clone()) <= max_w {
        return s.to_owned();
    }
    // Largest char count whose ellipsized form fits (the width grows with the count).
    let (mut lo, mut hi) = (1, s.chars().count());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width(painter, &ellipsize(s, mid), font.clone()) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    ellipsize(s, lo)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsize_keeps_short_and_cuts_long() {
        assert_eq!(ellipsize("main", 8), "main");
        assert_eq!(ellipsize("feat/very-long", 8), "feat/ve…");
    }
}

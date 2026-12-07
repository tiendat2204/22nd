//! The 18 pt badge (status line facts, account states in the picker), egui's
//! `twenty2nd_ui::badge` over design's look table (`design::status::badge_look_in`): a flat
//! block (solid, none, or hatched for unknown / absent), an optional Lucide glyph, the
//! signed-in square, then the label, CAPS ones letter-spaced.

use gpui::prelude::FluentBuilder as _;
use gpui::{div, pattern_slash, px, Div, FontWeight, ParentElement as _, Styled as _};
use twenty2nd_core::models::measure::{Measure, TextStyle};
use twenty2nd_design::status::{
    badge_look_in, badge_text, AgentState, BadgeFill, BadgeFont, BadgeKind, BadgeLook,
};
use twenty2nd_design::theme::Theme;
use twenty2nd_design::tokens::{
    BADGE_DOT, BADGE_GAP, BADGE_HEIGHT, BADGE_ICON, BADGE_NUM_SIZE, BADGE_PAD, HATCH_PITCH,
};
use twenty2nd_design::Rgba;

use crate::color::hsla;
use crate::kit::icon;
use crate::kit::measure::font_for;
use crate::kit::radius::RADIUS_XS;

/// The measure style of a badge's label (egui: `fonts::strong(size)` or a plain monospace).
pub fn label_style(font: &BadgeFont) -> TextStyle {
    if font.strong {
        TextStyle::Strong(font.size)
    } else {
        TextStyle::Mono(font.size)
    }
}

/// `kind`'s look and its glyph's colour. egui's table (`badge_look_in`) for every badge but the
/// status line's agent counts, which are calm here (UX1, as Rex): no block, the state's colour
/// on the glyph only, the number `dim` (`faint` at 0) in the count type. The glyph of every
/// other badge takes the label's ink.
pub fn look_of(theme: &Theme, kind: &BadgeKind) -> (BadgeLook, Rgba) {
    let look = badge_look_in(theme, kind);
    match *kind {
        BadgeKind::AgentCount(state, n) => {
            let glyph = match state {
                AgentState::Run | AgentState::Done => theme.running,
                AgentState::Wait => theme.waiting,
                AgentState::Idle | AgentState::Unknown => theme.faint,
                AgentState::Error => theme.error,
            };
            let calm = BadgeLook {
                fill: BadgeFill::None,
                text: if n == 0 { theme.faint } else { theme.dim },
                font: BadgeFont {
                    strong: false,
                    size: BADGE_NUM_SIZE,
                    tracking: 0.0,
                    caps: false,
                },
                ..look
            };
            (calm, glyph)
        }
        _ => (look, look.text),
    }
}

/// The width [`badge`] takes for `kind` (egui's `badge_width`): padding, glyph, square and the
/// label with its letter spacing (which also follows the last letter, as in CSS), rounded.
pub fn badge_width(m: &dyn Measure, theme: &Theme, kind: &BadgeKind) -> f32 {
    let (look, _) = look_of(theme, kind);
    let text = badge_text(kind);
    let letters = text.chars().count() as f32;
    let mut w = BADGE_PAD * 2.0 + m.width(&text, label_style(&look.font)) + look.font.tracking;
    if look.font.tracking > 0.0 {
        // `width` measured the letters without spacing; egui's galley spaces every gap.
        w += look.font.tracking * (letters - 1.0).max(0.0);
    }
    if look.icon.is_some() {
        w += BADGE_ICON + BADGE_GAP;
    }
    if look.dot.is_some() {
        w += BADGE_DOT + BADGE_GAP;
    }
    w.round()
}

/// One badge for `kind` in `theme`, `width` wide (from [`badge_width`]).
pub fn badge(kind: &BadgeKind, theme: &Theme, width: f32) -> Div {
    let (look, glyph_ink) = look_of(theme, kind);
    let text = badge_text(kind);
    let ink = hsla(look.text);
    let (font, size) = font_for(label_style(&look.font));
    let weight = if look.font.strong {
        FontWeight::SEMIBOLD
    } else {
        FontWeight::NORMAL
    };
    let label = if look.font.tracking > 0.0 {
        // gpui has no letter spacing: one box per letter, spaced like egui's galley.
        let tracking = look.font.tracking;
        div().flex().children(
            text.chars()
                .map(move |c| div().mr(px(tracking)).child(c.to_string())),
        )
    } else {
        div().child(text)
    };
    let mut el = div()
        .flex_none()
        .relative()
        .w(px(width))
        .h(px(BADGE_HEIGHT))
        .flex()
        .items_center()
        .px(px(BADGE_PAD))
        .gap(px(BADGE_GAP))
        .rounded(px(RADIUS_XS))
        .overflow_hidden()
        .font_family(font.family)
        .font_weight(weight)
        .text_size(px(size))
        .line_height(px(BADGE_HEIGHT))
        .text_color(ink);
    match look.fill {
        BadgeFill::None => {}
        BadgeFill::Solid(c) => el = el.bg(hsla(c)),
        BadgeFill::Hatch => {
            el = el
                .bg(hsla(theme.hatch_base))
                .border_1()
                .border_color(hsla(theme.rule))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(RADIUS_XS))
                        .bg(pattern_slash(hsla(theme.hatch), 1.0, HATCH_PITCH - 1.0)),
                );
        }
    }
    el.when_some(look.icon, |d, glyph| {
        d.child(icon(glyph, BADGE_ICON, hsla(glyph_ink)))
    })
    .when_some(look.dot, |d, dot| {
        d.child(div().flex_none().size(px(BADGE_DOT)).bg(hsla(dot)))
    })
    .child(label.relative())
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::dark;

    /// Every letter is 7 pt wide.
    struct Fixed;
    impl Measure for Fixed {
        fn width(&self, text: &str, _: TextStyle) -> f32 {
            7.0 * text.chars().count() as f32
        }
    }

    /// UX1 C: the status line's agent counts are calm: no block, the state's colour only on
    /// its glyph, the number neutral (`dim`, `faint` at 0).
    #[test]
    fn agent_counts_are_a_coloured_glyph_and_a_neutral_number() {
        for t in [dark(), twenty2nd_design::theme::light()] {
            for (state, hue) in [
                (AgentState::Run, t.running),
                (AgentState::Wait, t.waiting),
                (AgentState::Done, t.running),
                (AgentState::Idle, t.faint),
            ] {
                for n in [0, 2] {
                    let (look, glyph) = look_of(t, &BadgeKind::AgentCount(state, n));
                    assert_eq!(look.fill, BadgeFill::None, "{state:?}");
                    assert_eq!(glyph, hue, "{state:?}");
                    assert_eq!(look.text, if n == 0 { t.faint } else { t.dim });
                    assert!(!look.font.caps && look.font.tracking == 0.0);
                }
            }
            // Every other badge keeps egui's look, its glyph in the label's ink.
            let (look, glyph) = look_of(t, &BadgeKind::Agent(AgentState::Run));
            assert_eq!(look, badge_look_in(t, &BadgeKind::Agent(AgentState::Run)));
            assert_eq!(glyph, look.text);
        }
    }

    #[test]
    fn widths_follow_egui_s_formula() {
        let t = dark();
        // `run` in CAPS: pad 12 + 3 letters 21 + tracking 3 × 0.8 + glyph 11 + gap 5.
        let run = badge_width(&Fixed, t, &BadgeKind::Agent(AgentState::Run));
        assert_eq!(run, (12.0_f32 + 21.0 + 2.4 + 16.0).round());
        // A branch: no tracking, glyph.
        let branch = badge_width(&Fixed, t, &BadgeKind::Branch("main"));
        assert_eq!(branch, 12.0 + 28.0 + 16.0);
        // Signed in: glyph and the square.
        let signed = badge_width(&Fixed, t, &BadgeKind::SignedIn);
        let letters = "SIGNED IN".len() as f32;
        assert_eq!(
            signed,
            (12.0 + 7.0 * letters + 0.8 * letters + 16.0 + 11.0).round()
        );
        // The session plate: text only.
        assert_eq!(
            badge_width(&Fixed, t, &BadgeKind::Session("[22nd]")),
            12.0 + 42.0
        );
    }
}

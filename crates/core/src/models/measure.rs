//! Text measuring for the view-models: the frontend says how wide a string is in one of the
//! chrome's text styles ([`Measure`]); cutting text to fit is shared here.

/// The chrome's text styles, as the frontend maps them to its fonts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextStyle {
    /// UI body text (launcher rows, dialogs).
    Body,
    /// Sidebar body text.
    Side,
    /// The sidebar head's title (`WORKTREES`).
    SideHead,
    /// Status line text.
    Status,
    /// Captions.
    Cap,
    /// The semibold face at this size, stepped by the text-size setting.
    Strong(f32),
    /// The monospace face at this exact size.
    Mono(f32),
}

/// How wide text is, in points, as the frontend lays it out on one line.
pub trait Measure {
    fn width(&self, text: &str, style: TextStyle) -> f32;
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

/// `s` cut with a trailing `…` so it is at most `max_w` wide in `style` (whole when it fits).
pub fn fit_width(m: &dyn Measure, s: &str, style: TextStyle, max_w: f32) -> String {
    fit_width_by(s, max_w, |t| m.width(t, style))
}

/// [`fit_width`] with the width given by `width`, for a frontend measuring in a font that is not
/// one of the [`TextStyle`]s.
pub fn fit_width_by(s: &str, max_w: f32, width: impl Fn(&str) -> f32) -> String {
    if width(s) <= max_w {
        return s.to_owned();
    }
    // Largest char count whose ellipsized form fits (the width grows with the count).
    let (mut lo, mut hi) = (1, s.chars().count());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width(&ellipsize(s, mid)) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    ellipsize(s, lo)
}

/// `s` cut from the left (`…tail`) so it is at most `max_w` wide in `style` (whole when it fits;
/// empty when not even `…` plus the last char does).
pub fn fit_left(m: &dyn Measure, s: &str, style: TextStyle, max_w: f32) -> String {
    fit_left_by(s, max_w, |t| m.width(t, style))
}

/// [`fit_left`] with the width given by `width`, for a frontend measuring in a font that is not
/// one of the [`TextStyle`]s.
pub fn fit_left_by(s: &str, max_w: f32, width: impl Fn(&str) -> f32) -> String {
    if width(s) <= max_w {
        return s.to_owned();
    }
    let chars: Vec<char> = s.chars().collect();
    (1..chars.len())
        .map(|start| {
            std::iter::once('…')
                .chain(chars[start..].iter().copied())
                .collect()
        })
        .find(|t: &String| width(t) <= max_w)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsize_keeps_short_and_cuts_long() {
        assert_eq!(ellipsize("main", 8), "main");
        assert_eq!(ellipsize("feat/very-long", 8), "feat/ve…");
    }

    /// Every char 7 points wide, whatever the style.
    struct Fixed;

    impl Measure for Fixed {
        fn width(&self, text: &str, _: TextStyle) -> f32 {
            7.0 * text.chars().count() as f32
        }
    }

    #[test]
    fn fit_width_with_fixed_advance() {
        assert_eq!(
            fit_width(&Fixed, "abcdefghij", TextStyle::Status, 49.0),
            "abcdef…"
        );
        assert_eq!(
            fit_width(&Fixed, "abcdefg", TextStyle::Status, 49.0),
            "abcdefg"
        );
    }

    #[test]
    fn fit_left_keeps_the_tail() {
        let w = |s: &str| s.chars().count() as f32;
        assert_eq!(fit_left_by("~/code", 10.0, w), "~/code");
        assert_eq!(fit_left_by("~/code/work", 6.0, w), "…/work");
        assert_eq!(fit_left_by("abc", 0.0, w), "");
    }

    #[test]
    fn fit_left_with_fixed_advance_and_wide_chars() {
        assert_eq!(
            fit_left(&Fixed, "abcdefghij", TextStyle::Status, 49.0),
            "…efghij"
        );
        assert_eq!(
            fit_left(&Fixed, "abcdefg", TextStyle::Status, 49.0),
            "abcdefg"
        );
        // Multi-byte chars are cut on char boundaries.
        assert_eq!(fit_left(&Fixed, "đường/dẫn", TextStyle::Body, 28.0), "…dẫn");
        assert_eq!(
            fit_left(&Fixed, "日本語のパス", TextStyle::Body, 21.0),
            "…パス"
        );
    }
}

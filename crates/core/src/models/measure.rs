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

/// Rounding slack when fitting text to a room (far below a pixel).
pub const FIT_SLACK: f32 = 0.01;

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
///
/// Whole when it fits; else the longest proper prefix plus `…` that fits (a binary search, the
/// width growing with the prefix); `…` alone when only it fits; empty when not even `…` does.
pub fn fit_width_by(s: &str, max_w: f32, width: impl Fn(&str) -> f32) -> String {
    // A room computed as `right − left` from window positions can come out a few ulps under the
    // width it was sized from (23.4 → 23.399994): such a text still fits (UX1, `z…` tabs).
    let max_w = max_w + FIT_SLACK;
    if width(s) <= max_w {
        return s.to_owned();
    }
    let with_tail = |n: usize| -> String {
        let mut out: String = s.chars().take(n).collect();
        out.push('…');
        out
    };
    if width("…") > max_w {
        return String::new();
    }
    // Largest prefix length n < len whose `prefix…` fits; n = 0 is known to fit.
    let (mut lo, mut hi) = (0, s.chars().count().saturating_sub(1));
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width(&with_tail(mid)) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    with_tail(lo)
}

/// `s` cut from the left (`…tail`) so it is at most `max_w` wide in `style` (whole when it fits;
/// empty when not even `…` plus the last char does).
pub fn fit_left(m: &dyn Measure, s: &str, style: TextStyle, max_w: f32) -> String {
    fit_left_by(s, max_w, |t| m.width(t, style))
}

/// [`fit_left`] with the width given by `width`, for a frontend measuring in a font that is not
/// one of the [`TextStyle`]s.
pub fn fit_left_by(s: &str, max_w: f32, width: impl Fn(&str) -> f32) -> String {
    let max_w = max_w + FIT_SLACK;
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
    fn a_room_rounded_under_its_text_still_fits() {
        let w = |t: &str| t.chars().count() as f32 * 7.8;
        let room = 364.4_f32 - 341.0;
        assert!(room < w("zsh"), "the float case this guards: {room}");
        assert_eq!(fit_width_by("zsh", room, w), "zsh");
        assert_eq!(fit_width_by("zshx", room, w), "zs…");
        // Exactly at the edge of the slack, and just past it.
        let exact = w("zsh") - FIT_SLACK;
        assert_eq!(fit_width_by("zsh", exact, w), "zsh");
        assert_eq!(fit_left_by("zsh", exact, w), "zsh");
        let past = w("zsh") - 2.0 * FIT_SLACK;
        assert_eq!(fit_width_by("zsh", past, w), "z…");
        assert_ne!(fit_left_by("zsh", past, w), "zsh");
    }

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

    /// The linear search egui's sidebar used: longest proper prefix plus `…` that fits, with
    /// the same rounding slack as [`fit_width_by`].
    fn linear(s: &str, max_w: f32, w: &dyn Fn(&str) -> f32) -> String {
        let max_w = max_w + FIT_SLACK;
        if w(s) <= max_w {
            return s.to_owned();
        }
        let chars: Vec<char> = s.chars().collect();
        for n in (0..chars.len()).rev() {
            let t: String = chars[..n].iter().copied().chain(Some('…')).collect();
            if w(&t) <= max_w {
                return t;
            }
        }
        String::new()
    }

    #[test]
    fn fit_width_tiny_rooms() {
        let w = |s: &str| 7.0 * s.chars().count() as f32;
        // A 1-char string that does not fit becomes `…` when that fits.
        assert_eq!(fit_width_by("x", 3.0, w), "");
        assert_eq!(fit_width_by("x", 7.0, w), "x");
        let wide = |s: &str| if s == "x" { 20.0 } else { w(s) };
        assert_eq!(fit_width_by("x", 10.0, wide), "…");
        // Narrower than `…`: empty.
        assert_eq!(fit_width_by("abc", 5.0, w), "");
        assert_eq!(fit_width_by("abc", 0.0, w), "");
        assert_eq!(fit_width_by("", -1.0, w), "");
    }

    #[test]
    fn fit_width_matches_the_linear_search() {
        // Per-char advances: narrow ASCII, wider marks-bearing Vietnamese, double-width CJK.
        let w = |s: &str| {
            s.chars()
                .map(|c| match c {
                    '…' => 6.0,
                    c if c.is_ascii() => 5.0 + (c as u32 % 3) as f32,
                    c if (c as u32) < 0x3000 => 7.5,
                    _ => 13.0,
                })
                .sum::<f32>()
        };
        let strings = [
            "",
            "x",
            "main",
            "feat/very-long-branch-name",
            "Dự án 1 — một cái tên dài",
            "Đường dẫn tới thư mục làm việc",
            "日本語のパスと名前",
            "mix 日本 và tiếng Việt ok",
        ];
        for s in strings {
            for step in 0..=120 {
                let max_w = step as f32 * 3.0 - 6.0;
                assert_eq!(
                    fit_width_by(s, max_w, w),
                    linear(s, max_w, &w),
                    "{s:?} in {max_w}"
                );
            }
        }
    }
}

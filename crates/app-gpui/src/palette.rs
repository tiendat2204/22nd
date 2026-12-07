//! Colour only where it carries meaning (design decision 11): the neutral tokens the views use for
//! repo squares, program plates and Δ counts, and every text/background pair the gpui views draw
//! (checked ≥ 4.5:1 in 22nd Dark and Light by `contrast_pairs_meet_4_5`).
//!
//! Each view task appends its pairs to [`contrast_pairs`].

use twenty2nd_design::band::{BAND_ACCENT, BAND_BG, BAND_BUTTON, BAND_DETAIL, BAND_TEXT};
use twenty2nd_design::theme::Theme;
use twenty2nd_design::tokens::{COLOR_DESTRUCTIVE, COLOR_DESTRUCTIVE_FG};
use twenty2nd_design::Rgba;

/// The neutral tokens derived from a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// Repo squares and program plates: `fg` at alpha 20 (Dark) / 18 (Light).
    pub plate: Rgba,
    /// A glyph with emphasis (the active tab's, or every tab's with `Always`).
    pub glyph_on: Rgba,
    /// A glyph without emphasis.
    pub glyph: Rgba,
    /// A Δ count above zero.
    pub delta: Rgba,
    /// A Δ count of zero.
    pub delta_zero: Rgba,
}

impl Palette {
    pub fn of(theme: &Theme) -> Palette {
        let alpha = if theme.dark { 20 } else { 18 };
        let fg = theme.fg;
        Palette {
            plate: Rgba::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), alpha),
            glyph_on: theme.fg,
            glyph: theme.dim,
            delta: theme.dim,
            delta_zero: theme.faint,
        }
    }
}

/// Every text/background pair the gpui views draw in `theme`: (where, text, background).
pub fn contrast_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    let mut pairs = vec![
        // G1: the placeholder title row and main area.
        ("title row text", theme.dim, theme.window),
        ("main area text", theme.fg, theme.bg),
        ("wiring banner", theme.waiting, theme.window),
        // G1: the daemon gate band and its buttons (the same dark band in both themes).
        ("gate headline", BAND_ACCENT, BAND_BG),
        ("gate body", BAND_TEXT, BAND_BG),
        ("gate detail", BAND_DETAIL, BAND_BG),
        ("gate button", BAND_TEXT, BAND_BUTTON),
        ("gate button busy", BAND_DETAIL, BAND_BUTTON),
        // G1b: the widget kit. Text fields, dropdown triggers and segmented controls sit on
        // the window, a pane or a settings card.
        ("text field text", theme.fg, theme.bg),
        ("text field text on card", theme.fg, theme.card),
        ("text field placeholder", theme.dim, theme.bg),
        ("text field placeholder on card", theme.dim, theme.card),
        ("dropdown value", theme.dim, theme.bg),
        ("dropdown value on card", theme.dim, theme.card),
        ("dropdown value open", theme.dim, theme.surface),
        ("dropdown entry", theme.fg, theme.card),
        ("dropdown entry highlighted", theme.fg, theme.selection),
        ("segment selected", theme.fg, theme.card),
        ("segment", theme.dim, theme.surface),
        ("tooltip", theme.fg, theme.card),
        ("popover text", theme.fg, theme.card),
        // G2: the terminal pane (cell colours are the program's; these are the view's own).
        ("terminal text", theme.term_fg, theme.term_bg),
        ("terminal placeholder", theme.faint, theme.term_bg),
        ("terminal exit line", theme.dim, theme.term_bg),
        ("terminal preedit", theme.term_fg, theme.term_bg),
        ("terminal block cursor glyph", theme.term_bg, theme.term_fg),
        ("terminal selected text", theme.term_fg, theme.selection),
        // G9a: the Settings window. Left column on `window`, the selected page row and the
        // search field on `surface`, the page on `bg`, rows on `card`, buttons on their fill.
        ("settings column text", theme.fg, theme.window),
        ("settings page without a hit", theme.faint, theme.window),
        // UX1: the version line at the foot of General.
        ("general version", theme.faint, theme.bg),
        ("settings no results (column)", theme.faint, theme.window),
        ("settings daemon running", theme.running, theme.window),
        ("settings daemon in-app", theme.dim, theme.window),
        ("settings daemon reconnecting", theme.waiting, theme.window),
        ("settings selected page", theme.fg, theme.surface),
        ("settings search text", theme.fg, theme.surface),
        ("settings search placeholder", theme.dim, theme.surface),
        ("settings back / forward", theme.dim, theme.surface),
        ("settings page title", theme.fg, theme.bg),
        ("settings section title", theme.fg, theme.bg),
        ("settings section note", theme.faint, theme.bg),
        ("settings no results (page)", theme.faint, theme.bg),
        ("settings row label", theme.fg, theme.card),
        ("settings row sub line", theme.faint, theme.card),
        ("settings row value", theme.dim, theme.card),
        (
            "settings primary button",
            theme.ink_on(theme.accent),
            theme.accent,
        ),
        (
            "settings plain button",
            theme.ink_on(theme.surface),
            theme.surface,
        ),
        ("settings disabled button", theme.dim, theme.surface),
        ("settings cursor preview", theme.term_fg, theme.term_bg),
        (
            "settings primary button hover",
            theme.ink_on(theme.accent),
            theme.primary_hover,
        ),
        ("settings icon tile name", theme.dim, theme.card),
        ("settings icon tile name selected", theme.fg, theme.card),
        ("settings icon tile caption", theme.faint, theme.card),
        // G9a: the page plates are neutral (decision 11): a `dim` glyph on `card` with a
        // `rule` border; the selected page's plate is `accent` with its ink.
        ("settings page plate glyph", theme.dim, theme.card),
        (
            "settings selected plate glyph",
            theme.ink_on(theme.accent),
            theme.accent,
        ),
        // G6: the status line (on `bg`), its badges on their fills, the quota popover and the
        // chip menu (on `card`), the picker's hovered / selected rows.
        ("status location", theme.fg, theme.bg),
        ("status facts", theme.dim, theme.bg),
        ("status warning", theme.waiting, theme.bg),
        ("status usage low", theme.running, theme.bg),
        ("status usage high", theme.error, theme.bg),
        ("status chip awake", theme.running, theme.bg),
        // UX1: the calm agent counts (a coloured glyph, a neutral number) on `bg`.
        ("status count", theme.dim, theme.bg),
        ("status count zero", theme.faint, theme.bg),
        ("status count glyph waiting", theme.waiting, theme.bg),
        (
            "badge on running",
            theme.ink_on(theme.running),
            theme.running,
        ),
        (
            "badge on waiting",
            theme.ink_on(theme.waiting),
            theme.waiting,
        ),
        ("badge on surface", theme.fg, theme.surface),
        ("badge dim on surface", theme.dim, theme.surface),
        ("badge branch", theme.fg, theme.rule2),
        ("badge inverse", theme.bg, theme.fg),
        ("badge hatched", theme.faint, theme.hatch_base),
        ("badge error", COLOR_DESTRUCTIVE_FG, COLOR_DESTRUCTIVE),
        ("popover dim", theme.dim, theme.card),
        ("popover faint", theme.faint, theme.card),
        ("popover usage low", theme.running, theme.card),
        ("popover usage mid", theme.waiting, theme.card),
        ("popover usage high", theme.error, theme.card),
        ("popover button hovered", theme.fg, theme.surface),
        ("popover login open", theme.dim, theme.surface),
        ("picker selected row", theme.fg, theme.selection),
        ("chip menu row", theme.fg, theme.card),
        // G3: the IME preedit sits on the pane surface when the shell sets one.
        ("terminal preedit on pane", theme.term_fg, theme.pane),
    ];
    // G4: the sidebar.
    pairs.extend(crate::sidebar::contrast_pairs(theme));
    // G5a: the workspace shell (title cell, tab capsules, pane headers, empty state).
    pairs.extend([
        ("title cell name", theme.fg, theme.bg),
        ("title cell version", theme.dim, theme.bg),
        ("tab title active", theme.fg, theme.card),
        ("tab title", theme.dim, theme.surface),
        ("tab title hovered", theme.fg, theme.surface),
        ("bar menu entry", theme.fg, theme.card),
        ("pane header title focused", theme.fg, theme.pane),
        ("pane header title", theme.dim, theme.pane_inactive),
        ("pane header running", theme.running, theme.pane),
        (
            "pane header running unfocused",
            theme.running,
            theme.pane_inactive,
        ),
        ("pane header waiting", theme.waiting, theme.pane),
        (
            "pane header waiting unfocused",
            theme.waiting,
            theme.pane_inactive,
        ),
        ("pane starting", theme.dim, theme.pane),
        ("pane starting unfocused", theme.dim, theme.pane_inactive),
        ("empty state prompt", theme.running, theme.pane),
        ("empty state path", theme.dim, theme.pane),
        ("empty state hint", theme.dim, theme.pane),
    ]);
    // G7: the find bar and the launcher (both on `card`; the selected row on `selection`,
    // a hovered one on `surface`).
    pairs.extend([
        ("find counter", theme.dim, theme.card),
        ("find counter nothing found", theme.faint, theme.card),
        ("find case toggle", theme.dim, theme.card),
        ("find case toggle hovered", theme.dim, theme.surface),
        ("find case toggle on", theme.bg, theme.fg),
        ("launcher row", theme.fg, theme.card),
        ("launcher row selected", theme.fg, theme.selection),
        ("launcher row hovered", theme.fg, theme.surface),
        ("launcher detail and hint", theme.faint, theme.card),
        ("launcher detail selected", theme.faint, theme.selection),
        ("launcher detail hovered", theme.faint, theme.surface),
        ("launcher icon", theme.dim, theme.card),
        ("launcher caption", theme.dim, theme.card),
        ("launcher footer", theme.faint, theme.card),
        ("launcher no match", theme.faint, theme.card),
        ("launcher account error", theme.error, theme.card),
        (
            "launcher account error selected",
            theme.error,
            theme.selection,
        ),
    ]);
    // G9b: the Settings Accounts page (blocks and bars on `card`), its band (on `card`, its
    // buttons on their fills) and the Themes page.
    pairs.extend([
        ("accounts name", theme.fg, theme.card),
        ("accounts detail", theme.faint, theme.card),
        ("accounts signed out", theme.waiting, theme.card),
        ("accounts in use", theme.dim, theme.card),
        ("accounts bar label", theme.dim, theme.card),
        ("accounts usage low", theme.running, theme.card),
        ("accounts usage mid", theme.waiting, theme.card),
        ("accounts usage high", theme.error, theme.card),
        ("accounts dash and reset", theme.faint, theme.card),
        ("accounts diverged", theme.waiting, theme.card),
        (
            "accounts button",
            theme.ink_on(theme.surface),
            theme.surface,
        ),
        (
            "accounts button hover",
            theme.ink_on(theme.surface),
            theme.secondary_hover,
        ),
        ("band text", theme.fg, theme.card),
        ("band line dim", theme.dim, theme.card),
        ("band warning", theme.error, theme.card),
        ("band refusal", theme.waiting, theme.card),
        ("band hint", theme.faint, theme.card),
        ("band caption", theme.dim, theme.card),
        ("band field", theme.fg, theme.bg),
        (
            "band destructive button",
            theme.ink_on(COLOR_DESTRUCTIVE),
            COLOR_DESTRUCTIVE,
        ),
        ("band add button", theme.ink_on(theme.accent), theme.accent),
        ("themes in use mark", theme.accent_text, theme.bg),
        ("themes card name", theme.dim, theme.card),
        ("themes card name chosen", theme.fg, theme.card),
        ("themes import done", theme.dim, theme.card),
        ("themes import unsaved", theme.waiting, theme.card),
        ("themes import error", theme.error, theme.card),
    ]);
    // G8: the dialog band (on `card`, its plates on their fills) and CHANGES (on `bg`).
    pairs.extend(crate::band::contrast_pairs(theme));
    pairs.extend(crate::diff_view::contrast_pairs(theme));
    // G10: the sidebar's and title row's text over the Glass backdrop (the tint at
    // `glass_alpha` over each measured material).
    pairs.extend(crate::glass::contrast_pairs(theme));
    // G5b: the dragged tab's ghost (a capsule on `card`).
    pairs.push(("tab ghost title", theme.fg, theme.card));
    // Rex adopt (A0): the Error status on the pane header and the agent badge.
    pairs.extend([
        ("pane header error", theme.error, theme.pane),
        (
            "pane header error unfocused",
            theme.error,
            theme.pane_inactive,
        ),
        ("badge on error", theme.ink_on(theme.error), theme.error),
    ]);
    // Rex adopt: the tab status (G1), the palette rows (G6), the Activity list (G7) and the
    // title-cell tools (G8).
    pairs.extend(crate::tab_status::contrast_pairs(theme));
    pairs.extend(crate::launcher::contrast_pairs(theme));
    pairs.extend(crate::activity_view::contrast_pairs(theme));
    pairs.extend(crate::title_tools::contrast_pairs(theme));
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::{contrast, dark, light};

    #[test]
    fn palette_plate_is_fg_at_20_and_18() {
        for (theme, alpha) in [(dark(), 20), (light(), 18)] {
            let p = Palette::of(theme);
            assert_eq!(p.plate.a(), alpha, "{}", theme.name);
            let c = crate::color::rgba(p.plate);
            let fg = crate::color::rgba(theme.fg);
            for (a, b) in [(c.r, fg.r), (c.g, fg.g), (c.b, fg.b)] {
                // Premultiplied bytes at alpha 18-20 keep about 4 bits per channel.
                assert!((a - b).abs() < 0.05, "{}: {c:?} vs {fg:?}", theme.name);
            }
            assert_eq!(
                (p.glyph_on, p.glyph, p.delta, p.delta_zero),
                (theme.fg, theme.dim, theme.dim, theme.faint)
            );
        }
    }

    #[test]
    fn contrast_pairs_meet_4_5() {
        for theme in [dark(), light()] {
            for (name, text, bg) in contrast_pairs(theme) {
                let ratio = contrast(text, bg);
                assert!(ratio >= 4.5, "{} {name}: {ratio:.2}", theme.name);
            }
        }
    }
}

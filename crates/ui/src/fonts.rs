//! Doto Black (titles), IBM Plex Mono SemiBold (strong text) and the Lucide icon subset, plus
//! `FontId` helpers at the token sizes.
//!
//! Sources (both SIL OFL 1.1; licence texts ship next to the TTFs in `assets/fonts/`):
//! - `Doto[ROND,wght].ttf` from github.com/google/fonts/tree/main/ofl/doto,
//!   sha256 6f4fe7d37853b91df3698daa84cde2dbe1c9695d88c986e6510134910337d426;
//!   `OFL.txt` (as `OFL-Doto.txt`) sha256
//!   26a7b58bdba6cda8a78ca6e8b3791d8013b8abc6d5e6519f84193893aee02020.
//!   `Doto-Black.ttf` is the static instance cut with
//!   `fonttools varLib.instancer 'Doto[ROND,wght].ttf' wght=900 ROND=drop -o Doto-Black.ttf`
//!   (ROND pinned to its default 0, so no variation tables remain),
//!   sha256 c4c29590e29c32e4c954503d363ceecab6d897a25842d2b39596f1672e59d52f.
//! - `IBMPlexMono-SemiBold.ttf` from github.com/IBM/plex
//!   (packages/plex-mono/fonts/complete/ttf), sha256
//!   f04d7c488ddf7d1fa99f2574efc3406ea4cbe17bb1af3a1ab960f84d0c96a172; `LICENSE.txt` (as
//!   `OFL-IBMPlexMono.txt`) sha256
//!   7e6b2818edbd8f6a01ae80641cc8f16a51080d08fb4e532be3a0b6f74adb07da.
//! - `lucide-22nd.ttf`: the Lucide subset (ISC); provenance in [`crate::icons`].

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

use egui::epaint::text::FontTweak;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};

use crate::tokens::{
    FONT_BODY_SIZE, FONT_CAP_SIZE, FONT_SIDE_SIZE, FONT_SIDE_TITLE_SIZE, FONT_STATE_SIZE,
    FONT_STATUS_SIZE, FONT_TERM_SIZE, FONT_TITLE_SIZE, ICON_BASELINE,
};

/// Font and family name of Doto Black.
pub const DOTO: &str = "doto";
/// Font and family name of IBM Plex Mono SemiBold.
pub const SEMIBOLD: &str = "plex-semibold";

const DOTO_TTF: &[u8] = include_bytes!("../assets/fonts/Doto-Black.ttf");
const SEMIBOLD_TTF: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-SemiBold.ttf");
/// Font and family name of the Lucide icon subset (see [`crate::icons::Icon`]).
pub const LUCIDE: &str = "lucide";
const LUCIDE_TTF: &[u8] = include_bytes!("../assets/fonts/lucide-22nd.ttf");

/// Add Doto and Plex SemiBold to `defs`, each as its own family that falls back to the
/// current Monospace chain (so glyphs they lack, such as Vietnamese in Doto, still render).
///
/// Lucide becomes a family of its own and the first fallback (second font) of Monospace and
/// Proportional (when they have a font) and of both new families, so `Icon` glyphs render inline with text. It holds only
/// private-use glyphs, so it never replaces a text glyph, and it sits ahead of egui's own icon
/// fonts, which also use the private-use area. Its glyphs sit `ICON_BASELINE` em lower, onto
/// Plex Mono's cap band.
pub fn with_ui_fonts(mut defs: FontDefinitions) -> FontDefinitions {
    defs.font_data.insert(
        LUCIDE.to_owned(),
        Arc::new(FontData::from_static(LUCIDE_TTF).tweak(FontTweak {
            y_offset_factor: ICON_BASELINE,
            ..Default::default()
        })),
    );
    // Icons first, so the new families below inherit the fallback through Monospace.
    for family in [FontFamily::Monospace, FontFamily::Proportional] {
        if let Some(chain) = defs.families.get_mut(&family) {
            add_icon_fallback(chain);
        }
    }
    defs.families
        .insert(FontFamily::Name(LUCIDE.into()), vec![LUCIDE.to_owned()]);
    let mono = defs
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    for (name, bytes) in [(DOTO, DOTO_TTF), (SEMIBOLD, SEMIBOLD_TTF)] {
        defs.font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
        let mut chain = vec![name.to_owned()];
        chain.extend(mono.iter().filter(|n| n.as_str() != name).cloned());
        add_icon_fallback(&mut chain);
        defs.families.insert(FontFamily::Name(name.into()), chain);
    }
    defs
}

/// Put Lucide second in `chain`: after the primary font (which sets the row height), before
/// every other fallback. An empty chain stays empty, so Lucide never becomes a primary font.
fn add_icon_fallback(chain: &mut Vec<String>) {
    chain.retain(|n| n != LUCIDE);
    if !chain.is_empty() {
        chain.insert(1, LUCIDE.to_owned());
    }
}

fn doto(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DOTO.into()))
}

/// Lucide icons alone at `size` (one em wide; see [`crate::icons::Icon`]).
pub fn icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(LUCIDE.into()))
}

/// `22nd` in the title cell (Doto Black).
pub fn title() -> FontId {
    doto(FONT_TITLE_SIZE)
}

/// `WORKTREES` in the sidebar head (Doto Black).
pub fn side_title() -> FontId {
    doto(FONT_SIDE_TITLE_SIZE)
}

/// The interface text size setting: chrome text steps around its token size; the terminal
/// grid and the Doto titles do not follow it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiTextSize {
    Small,
    #[default]
    Medium,
    Large,
}

static UI_TEXT_SIZE: AtomicU8 = AtomicU8::new(1);

/// `base` stepped for `size`: -1.0 / +0 / +1.5 points.
pub fn chrome_size(base: f32, size: UiTextSize) -> f32 {
    base + match size {
        UiTextSize::Small => -1.0,
        UiTextSize::Medium => 0.0,
        UiTextSize::Large => 1.5,
    }
}

/// Set the text size every chrome font helper reads (one atomic; call once per frame).
pub fn set_ui_text_size(size: UiTextSize) {
    UI_TEXT_SIZE.store(size as u8, Ordering::Relaxed);
}

/// The text size last set with [`set_ui_text_size`] (`Medium` before any).
pub fn ui_text_size() -> UiTextSize {
    match UI_TEXT_SIZE.load(Ordering::Relaxed) {
        0 => UiTextSize::Small,
        2 => UiTextSize::Large,
        _ => UiTextSize::Medium,
    }
}

fn chrome(base: f32) -> f32 {
    chrome_size(base, ui_text_size())
}

/// Body text (terminal-native chrome).
pub fn body() -> FontId {
    FontId::monospace(chrome(FONT_BODY_SIZE))
}

/// Terminal grid text.
pub fn term() -> FontId {
    FontId::monospace(FONT_TERM_SIZE)
}

/// Sidebar body text.
pub fn side() -> FontId {
    FontId::monospace(chrome(FONT_SIDE_SIZE))
}

/// Uppercase captions (use with [`cap_text`] and `FONT_CAP_TRACKING`).
pub fn cap() -> FontId {
    FontId::monospace(chrome(FONT_CAP_SIZE))
}

/// RUN/WAIT/IDLE states (use with `FONT_STATE_TRACKING`).
pub fn state() -> FontId {
    FontId::monospace(chrome(FONT_STATE_SIZE))
}

/// Status line text.
pub fn status() -> FontId {
    FontId::monospace(chrome(FONT_STATUS_SIZE))
}

/// Plex Mono SemiBold at `size`, stepped by the text size (repo rows, active tab, chips).
pub fn strong(size: f32) -> FontId {
    FontId::new(chrome(size), FontFamily::Name(SEMIBOLD.into()))
}

/// One-section layout job with `tracking` points between letters. The text is used as given.
pub fn tracked(text: &str, font: FontId, color: Color32, tracking: f32) -> LayoutJob {
    LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: font,
            color,
            extra_letter_spacing: tracking,
            ..Default::default()
        },
    )
}

/// Caption text is uppercase.
pub fn cap_text(s: &str) -> String {
    s.to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Serialises tests that set a non-default text size (it is process-wide).
    static SIZE_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn chrome_size_steps() {
        assert_eq!(chrome_size(13.0, UiTextSize::Small), 12.0);
        assert_eq!(chrome_size(13.0, UiTextSize::Medium), 13.0);
        assert_eq!(chrome_size(13.0, UiTextSize::Large), 14.5);
    }

    #[test]
    fn term_and_title_fonts_ignore_text_size() {
        let _guard = SIZE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_ui_text_size(UiTextSize::Medium);
        let medium = [
            term().size,
            title().size,
            side_title().size,
            icon(16.0).size,
        ];
        let chrome_medium = [body().size, side().size, status().size, strong(13.0).size];
        set_ui_text_size(UiTextSize::Large);
        let large = [
            term().size,
            title().size,
            side_title().size,
            icon(16.0).size,
        ];
        let chrome_large = [body().size, side().size, status().size, strong(13.0).size];
        set_ui_text_size(UiTextSize::Medium);
        assert_eq!(medium, large);
        for (m, l) in chrome_medium.iter().zip(chrome_large) {
            assert_eq!(l, m + 1.5);
        }
    }
}

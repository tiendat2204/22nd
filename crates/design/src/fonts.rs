//! The bundled fonts as bytes: Doto Black (titles), IBM Plex Mono SemiBold (strong text), the
//! Lucide icon subset and IBM Plex Mono Regular and Bold (the terminal grid), plus the interface
//! text size setting. Frontends register the bytes under the family names below.
//!
//! Sources (all SIL OFL 1.1 but Lucide; licence texts ship next to the TTFs in `assets/fonts/`):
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
//! - `IBMPlexMono-Regular.ttf` and `IBMPlexMono-Bold.ttf` from the same IBM Plex release
//!   (licence as `OFL.txt`).
//! - `lucide-22nd.ttf`: the Lucide subset (ISC); provenance in [`crate::icons`]. It holds only
//!   private-use glyphs, plus U+006D mapped to its first glyph by `scripts/patch-lucide-m.py`,
//!   because gpui skips fonts without an `m` glyph.

use std::sync::atomic::{AtomicU8, Ordering};

/// Font and family name of Doto Black.
pub const DOTO: &str = "doto";
/// Font and family name of IBM Plex Mono SemiBold.
pub const SEMIBOLD: &str = "plex-semibold";
/// Font and family name of the Lucide icon subset (see [`crate::icons::Icon`]).
pub const LUCIDE: &str = "lucide";

/// Doto Black.
pub const DOTO_TTF: &[u8] = include_bytes!("../assets/fonts/Doto-Black.ttf");
/// IBM Plex Mono SemiBold.
pub const SEMIBOLD_TTF: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-SemiBold.ttf");
/// The Lucide icon subset.
pub const LUCIDE_TTF: &[u8] = include_bytes!("../assets/fonts/lucide-22nd.ttf");
/// IBM Plex Mono Regular (the terminal grid and chrome text).
pub const PLEX_MONO_TTF: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf");
/// IBM Plex Mono Bold (bold terminal text).
pub const PLEX_MONO_BOLD_TTF: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-Bold.ttf");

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

/// Caption text is uppercase.
pub fn cap_text(s: &str) -> String {
    s.to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_size_steps() {
        assert_eq!(chrome_size(13.0, UiTextSize::Small), 12.0);
        assert_eq!(chrome_size(13.0, UiTextSize::Medium), 13.0);
        assert_eq!(chrome_size(13.0, UiTextSize::Large), 14.5);
    }
}

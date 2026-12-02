//! Doto Black (titles) and IBM Plex Mono SemiBold (strong text), plus `FontId` helpers at the
//! token sizes.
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

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};

use crate::tokens::{
    FONT_BODY_SIZE, FONT_CAP_SIZE, FONT_SIDE_SIZE, FONT_SIDE_TITLE_SIZE, FONT_STATE_SIZE,
    FONT_STATUS_SIZE, FONT_TERM_SIZE, FONT_TITLE_SIZE,
};

/// Font and family name of Doto Black.
pub const DOTO: &str = "doto";
/// Font and family name of IBM Plex Mono SemiBold.
pub const SEMIBOLD: &str = "plex-semibold";

const DOTO_TTF: &[u8] = include_bytes!("../assets/fonts/Doto-Black.ttf");
const SEMIBOLD_TTF: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-SemiBold.ttf");

/// Add Doto and Plex SemiBold to `defs`, each as its own family that falls back to the
/// current Monospace chain (so glyphs they lack, such as Vietnamese in Doto, still render).
pub fn with_ui_fonts(mut defs: FontDefinitions) -> FontDefinitions {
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
        defs.families.insert(FontFamily::Name(name.into()), chain);
    }
    defs
}

fn doto(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DOTO.into()))
}

/// `22nd` in the title cell (Doto Black).
pub fn title() -> FontId {
    doto(FONT_TITLE_SIZE)
}

/// `WORKTREES` in the sidebar head (Doto Black).
pub fn side_title() -> FontId {
    doto(FONT_SIDE_TITLE_SIZE)
}

/// Body text (terminal-native chrome).
pub fn body() -> FontId {
    FontId::monospace(FONT_BODY_SIZE)
}

/// Terminal grid text.
pub fn term() -> FontId {
    FontId::monospace(FONT_TERM_SIZE)
}

/// Sidebar body text.
pub fn side() -> FontId {
    FontId::monospace(FONT_SIDE_SIZE)
}

/// Uppercase captions (use with [`cap_text`] and `FONT_CAP_TRACKING`).
pub fn cap() -> FontId {
    FontId::monospace(FONT_CAP_SIZE)
}

/// RUN/WAIT/IDLE states (use with `FONT_STATE_TRACKING`).
pub fn state() -> FontId {
    FontId::monospace(FONT_STATE_SIZE)
}

/// Status line text.
pub fn status() -> FontId {
    FontId::monospace(FONT_STATUS_SIZE)
}

/// Plex Mono SemiBold at `size` (repo rows, active tab, chips).
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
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

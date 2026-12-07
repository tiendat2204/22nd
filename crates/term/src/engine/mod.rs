//! The terminal emulator behind a session, as one trait over two backends: alacritty_terminal
//! (every platform, always built) and libghostty-vt (macOS, cargo feature `ghostty`).
//!
//! Everything sessions, search and state export ask of an emulator goes through
//! [`TermEngine`]. The OSC side scanner (`osc.rs`, `program.rs`) stays outside: it reads the
//! same bytes on either engine.

use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::screen::{Screen, Size};
use crate::session::EventProxy;

pub(crate) mod alacritty;
#[cfg(test)]
pub(crate) mod conformance;
#[cfg(all(feature = "ghostty", target_os = "macos"))]
pub(crate) mod ghostty;
#[cfg(any(test, all(feature = "ghostty", target_os = "macos")))]
pub(crate) mod kitty_reply;
#[cfg(all(test, feature = "ghostty", target_os = "macos"))]
mod replies_tests;
pub(crate) mod sync_scan;

/// Which emulator runs a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineKind {
    Alacritty,
    Ghostty,
}

impl EngineKind {
    /// The tag a state export names its layout with.
    pub fn tag(self) -> &'static str {
        match self {
            // Equal to `state::ALACRITTY`; both are pinned to Cargo.lock by tests.
            EngineKind::Alacritty => "alacritty_terminal 0.26.0",
            EngineKind::Ghostty => "libghostty-vt 1.0.2 snapshot v1",
        }
    }

    /// Whether this build can run the engine.
    pub fn available(self) -> bool {
        match self {
            EngineKind::Alacritty => true,
            EngineKind::Ghostty => cfg!(all(feature = "ghostty", target_os = "macos")),
        }
    }
}

/// One cell's characters for search.
pub(crate) struct Raw {
    pub c: char,
    /// Live-relative row (negative: history).
    pub line: i32,
    pub col: u16,
    /// Columns the owning cell spans (2 for a wide character).
    pub width: u16,
    /// First char of its cell (later ones are zero-width marks).
    pub first: bool,
}

/// A terminal emulator: parses a session's output and answers for its screen and history.
///
/// Lines are live-relative: 0 is the top row of the live screen, negative lines are history.
/// Always used behind the session's `Mutex`.
pub(crate) trait TermEngine: Send {
    fn kind(&self) -> EngineKind;
    /// Parse `bytes`; keeps [`rows_scrolled`](Self::rows_scrolled) current.
    fn write(&mut self, bytes: &[u8]);
    /// While a synchronized update (DEC 2026) holds output back: when the hold must end.
    ///
    /// A snapshot during a hold does not show held output: alacritty buffers the held bytes,
    /// so it shows the screen from before the hold; Ghostty parses them at once and returns
    /// the screen as it was when the hold began. So on Ghostty a viewport scroll
    /// ([`scroll_display`](Self::scroll_display)) during a hold shows only once the hold ends
    /// (until then snapshots keep the pre-hold viewport); alacritty shows it at once. Woken
    /// clients never see a held screen:
    /// the session skips the wakeup while a hold is active and runs it after
    /// [`end_sync`](Self::end_sync) (GE4).
    fn sync_deadline(&self) -> Option<Instant>;
    /// The hold's deadline passed: show what it held (nothing when no hold is active).
    fn end_sync(&mut self);
    /// A hold keeps output written to the engine unparsed (alacritty buffers it in its
    /// parser), so the cursor, history and count are still from before the hold. `false` on
    /// an engine that parses held output at once (Ghostty).
    #[cfg_attr(not(unix), allow(dead_code))] // prompt marks: Unix sessions only
    fn holds_unparsed(&self) -> bool {
        false
    }
    /// `size` is already normalized (`session::normalize`).
    fn resize(&mut self, size: Size);
    fn size(&self) -> Size;
    fn snapshot(&self) -> Screen;
    /// The alternate screen is active (cheap; no snapshot needed).
    #[cfg_attr(not(unix), allow(dead_code))] // prompt marks: Unix sessions only
    fn alt_screen(&self) -> bool;
    /// Live-relative row of the cursor.
    #[cfg_attr(not(unix), allow(dead_code))] // prompt marks: Unix sessions only
    fn cursor_line(&self) -> i32;
    fn history_size(&self) -> usize;
    #[cfg_attr(not(unix), allow(dead_code))] // prompt marks: Unix sessions only
    fn display_offset(&self) -> usize;
    /// Scroll the viewport; positive moves up into history.
    fn scroll_display(&mut self, delta: i32);
    /// Scroll so `line` is visible; when it was not, put it in the middle row.
    fn scroll_to(&mut self, line: i32);
    /// Rows ever pushed into the primary screen's history, also once it is full (rows pushed
    /// while the alternate screen is active are not counted): a line seen at `L` when the
    /// count was `c` is at `L - (c' - c)` when it is `c'`, while it is still in history.
    /// Kept by [`write`](Self::write) and [`end_sync`](Self::end_sync). A
    /// [`resize`](Self::resize) keeps the cursor's row exact (rows a resize pushes into or
    /// pulls out of history are counted); a width change reflows rows, so lines well above the
    /// cursor may shift.
    ///
    /// Always the live count: it pairs with [`row`](Self::row), [`wraps`](Self::wraps),
    /// [`history_size`](Self::history_size), [`cursor_line`](Self::cursor_line) and
    /// [`display_offset`](Self::display_offset), also during a hold. Pair a
    /// [`snapshot`](Self::snapshot) with [`shown_rows_scrolled`](Self::shown_rows_scrolled).
    fn rows_scrolled(&self) -> u64;
    /// The count that pairs with [`snapshot`](Self::snapshot): during a hold on an engine
    /// whose snapshot keeps the screen from before it (Ghostty), the count kept with that
    /// screen; otherwise [`rows_scrolled`](Self::rows_scrolled). alacritty leaves held bytes
    /// unparsed, so its live count is the shown one.
    fn shown_rows_scrolled(&self) -> u64 {
        self.rows_scrolled()
    }
    /// Bumped when rows moved by an amount the engine could not count (alacritty: a resize on
    /// the alternate screen with the primary history at its cap): absolute rows taken from
    /// [`rows_scrolled`](Self::rows_scrolled) before name other rows now. Prompt marks are
    /// dropped when it moves. An engine that always counts exactly returns a constant.
    #[cfg_attr(not(unix), allow(dead_code))] // prompt marks: Unix sessions only
    fn scroll_epoch(&self) -> u64;
    /// Row `line` continues on the next row (soft wrap); false out of range.
    fn wraps(&self, line: i32) -> bool;
    /// Append row `line`'s cells to `out`, wide-character spacers skipped; nothing out of
    /// range.
    fn row(&self, line: i32, out: &mut Vec<Raw>);
    /// The engine's own state bytes (not the envelope), trimmed to fit `budget`; also says
    /// whether anything was dropped.
    #[cfg_attr(not(unix), allow(dead_code))] // handoff: Unix sessions only
    fn export_within(
        &mut self,
        title: Option<&str>,
        budget: Option<usize>,
    ) -> anyhow::Result<(Vec<u8>, bool)>;
    /// The whole state, if it encodes to at most `cap` bytes.
    #[cfg_attr(not(unix), allow(dead_code))] // handoff: Unix sessions only
    fn export_whole(&mut self, title: Option<&str>, cap: usize) -> anyhow::Result<Option<Vec<u8>>>;
}

/// A new, empty engine of `kind`.
pub(crate) fn new_engine(
    kind: EngineKind,
    size: Size,
    sink: EventProxy,
) -> anyhow::Result<Box<dyn TermEngine>> {
    match kind {
        EngineKind::Alacritty => Ok(Box::new(alacritty::AlacrittyEngine::new(size, sink))),
        #[cfg(all(feature = "ghostty", target_os = "macos"))]
        EngineKind::Ghostty => Ok(Box::new(ghostty::GhosttyEngine::new(size, sink)?)),
        #[cfg(not(all(feature = "ghostty", target_os = "macos")))]
        EngineKind::Ghostty => anyhow::bail!("this build has no {} engine", kind.tag()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::conformance::test_sink;

    #[test]
    fn tags_and_availability() {
        assert_eq!(EngineKind::Alacritty.tag(), "alacritty_terminal 0.26.0");
        assert_eq!(EngineKind::Ghostty.tag(), "libghostty-vt 1.0.2 snapshot v1");
        assert!(EngineKind::Alacritty.available());
        assert_eq!(
            EngineKind::Ghostty.available(),
            cfg!(all(feature = "ghostty", target_os = "macos"))
        );
    }

    #[test]
    fn alacritty_tag_names_the_version_in_cargo_lock() {
        let lock =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock"))
                .expect("Cargo.lock");
        let block = lock
            .split("[[package]]")
            .find(|b| b.contains("name = \"alacritty_terminal\""))
            .expect("alacritty_terminal in Cargo.lock");
        let version = block
            .lines()
            .find_map(|l| l.strip_prefix("version = \""))
            .and_then(|v| v.strip_suffix('"'))
            .expect("version line");
        assert_eq!(
            EngineKind::Alacritty.tag(),
            format!("alacritty_terminal {version}")
        );
    }

    #[test]
    fn new_engine_makes_the_kind_asked_for() {
        let size = Size { cols: 20, rows: 5 };
        let e = new_engine(EngineKind::Alacritty, size, test_sink()).unwrap();
        assert_eq!((e.kind(), e.size()), (EngineKind::Alacritty, size));
        let ghostty = new_engine(EngineKind::Ghostty, size, test_sink());
        if EngineKind::Ghostty.available() {
            let e = ghostty.expect("ghostty in this build");
            assert_eq!((e.kind(), e.size()), (EngineKind::Ghostty, size));
        } else {
            let err = ghostty.err().expect("no ghostty in this build").to_string();
            assert!(err.contains("libghostty-vt 1.0.2"), "{err}");
        }
    }
}

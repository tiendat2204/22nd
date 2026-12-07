//! Terminal core for 22nd: PTY session and screen snapshot.

mod engine;
mod input;
pub mod kill;
mod osc;
#[cfg(any(windows, test))]
mod port;
pub mod program;
mod screen;
mod search;
mod session;
pub mod shell;
pub mod state;

pub use input::{encode_key, encode_paste, encode_text, Key, Mods};
pub use osc::{parse_osc7, OscScanner, ScanEvent, ShellMark, ShellPhase, ShellState};
pub use screen::{palette, Cell, Rgb, Screen, Size};
pub use search::{Match, SearchOpts};
#[cfg(unix)]
pub use session::Frozen;
pub use session::{CommandSpec, Exit, Session, TermEvent};

/// Proves a crate-level `pub type` over `PortSession` (as T5's Windows `Session` will be)
/// passes the `private_bounds` / `private_interfaces` lints.
#[cfg(test)]
#[doc(hidden)]
pub type FakePortSession = port::PortSession<port::fake::FakePort>;

/// Lines of scrollback each terminal keeps (owner decision: 5000, as Orca's
/// `terminalScrollbackRows`; alacritty's default is 10000, about 38 MB for a full session).
/// The one place to change the default; `TWENTY2ND_SCROLLBACK_LINES` in the daemon's
/// environment overrides it (0 to [`MAX_SCROLLBACK_LINES`]).
pub const SCROLLBACK_LINES: usize = 5000;
/// Upper bound for the `TWENTY2ND_SCROLLBACK_LINES` override.
pub const MAX_SCROLLBACK_LINES: usize = 100_000;

/// [`SCROLLBACK_LINES`], or the `TWENTY2ND_SCROLLBACK_LINES` override (read once per process).
pub fn scrollback_lines() -> usize {
    static LINES: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *LINES.get_or_init(|| {
        std::env::var("TWENTY2ND_SCROLLBACK_LINES")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .map_or(SCROLLBACK_LINES, |n| n.min(MAX_SCROLLBACK_LINES))
    })
}

/// The emulator config every terminal (new, adopted or restored) is built with.
pub(crate) fn term_config() -> alacritty_terminal::term::Config {
    alacritty_terminal::term::Config {
        scrolling_history: scrollback_lines(),
        ..Default::default()
    }
}

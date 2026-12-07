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

pub use engine::EngineKind;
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

/// The engine new sessions run on: `TWENTY2ND_ENGINE` (`alacritty` or `ghostty`, any case,
/// trimmed), else the platform default. Read once per process. An unknown value, or an engine
/// this build cannot run, falls back to the default and says so once on stderr.
///
/// Only spawns ask: an adopted session keeps the engine its state names, and Windows sessions
/// always run alacritty.
pub fn engine_for_new_sessions() -> EngineKind {
    static KIND: std::sync::OnceLock<EngineKind> = std::sync::OnceLock::new();
    *KIND.get_or_init(|| {
        let var = std::env::var("TWENTY2ND_ENGINE").ok();
        let default = platform_engine();
        let kind = parse_engine(var.as_deref(), EngineKind::available, default);
        if let Some(v) = var.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            if !v.eq_ignore_ascii_case(engine_name(kind)) {
                use std::io::Write;
                // Not `eprintln!`: a closed stderr must not panic a spawn.
                let _ = writeln!(
                    std::io::stderr().lock(),
                    "22nd: engine {} unavailable, using {}",
                    v.escape_debug(),
                    engine_name(default)
                );
            }
        }
        kind
    })
}

/// New sessions' engine when `TWENTY2ND_ENGINE` does not pick one.
fn platform_engine() -> EngineKind {
    EngineKind::Alacritty
}

/// The name `TWENTY2ND_ENGINE` uses for `kind`.
fn engine_name(kind: EngineKind) -> &'static str {
    match kind {
        EngineKind::Alacritty => "alacritty",
        EngineKind::Ghostty => "ghostty",
    }
}

/// The engine a `TWENTY2ND_ENGINE` value asks for, if `available`; else `default`. Unset or
/// blank means `default`.
fn parse_engine(
    var: Option<&str>,
    available: impl Fn(EngineKind) -> bool,
    default: EngineKind,
) -> EngineKind {
    let Some(v) = var.map(str::trim).filter(|v| !v.is_empty()) else {
        return default;
    };
    [EngineKind::Alacritty, EngineKind::Ghostty]
        .into_iter()
        .find(|&k| v.eq_ignore_ascii_case(engine_name(k)))
        .filter(|&k| available(k))
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_env_parsing() {
        use EngineKind::{Alacritty, Ghostty};
        let all = |_: EngineKind| true;
        let no_ghostty = |k: EngineKind| k != Ghostty;
        assert_eq!(parse_engine(None, all, Alacritty), Alacritty);
        assert_eq!(parse_engine(None, all, Ghostty), Ghostty);
        assert_eq!(parse_engine(Some("  "), all, Alacritty), Alacritty);
        assert_eq!(parse_engine(Some("ghostty"), all, Alacritty), Ghostty);
        assert_eq!(parse_engine(Some("GHOSTTY\n"), all, Alacritty), Ghostty);
        assert_eq!(parse_engine(Some(" Alacritty "), all, Ghostty), Alacritty);
        assert_eq!(parse_engine(Some("foo"), all, Alacritty), Alacritty);
        assert_eq!(parse_engine(Some("foo"), all, Ghostty), Ghostty);
        assert_eq!(
            parse_engine(Some("ghostty"), no_ghostty, Alacritty),
            Alacritty
        );
        // The platform default until GE11 flips it.
        assert_eq!(platform_engine(), Alacritty);
        // This build: Ghostty only with the feature, on macOS.
        assert_eq!(
            parse_engine(Some("ghostty"), EngineKind::available, Alacritty),
            if cfg!(all(feature = "ghostty", target_os = "macos")) {
                Ghostty
            } else {
                Alacritty
            }
        );
    }

    /// A spawned session runs the engine `engine_for_new_sessions` picks (Windows: always
    /// alacritty, which is also all it can pick there).
    #[test]
    fn spawned_session_reports_engine() {
        #[cfg(unix)]
        let cmd = CommandSpec {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "sleep 5".into()],
            cwd: None,
            env: Vec::new(),
            env_remove: Vec::new(),
        };
        #[cfg(windows)]
        let cmd = CommandSpec {
            program: "cmd.exe".into(),
            args: vec!["/c".into(), "ping -n 3 127.0.0.1 >NUL".into()],
            cwd: None,
            env: Vec::new(),
            env_remove: Vec::new(),
        };
        let s = Session::spawn(cmd, Size { cols: 80, rows: 24 }).expect("spawn");
        assert_eq!(s.engine(), engine_for_new_sessions());
        if cfg!(windows) {
            assert_eq!(s.engine(), EngineKind::Alacritty);
        }
        if !EngineKind::Ghostty.available() {
            assert_eq!(s.engine(), EngineKind::Alacritty);
        }
    }
}

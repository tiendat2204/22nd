//! Quick Terminal (F5; Rex `docs/reference/mac-settings`, Quick Terminal): a global hotkey
//! shows or hides a borderless window pinned to the top of the active screen, with one shell
//! in `$HOME` that lives on while the window is hidden. The pure parts live here: the
//! session's tag, the hotkey setting read with F4's chord parser, the macOS (Carbon) key code
//! and modifier mask for it, and the window's frame. The session itself is
//! `workspace::quick`; the window and the hotkey registration are the gpui app's.

use crate::commands::Chord;
use crate::input::Key;
use crate::keybindings::{keystroke, parse_chord};

/// The tag the quick session is spawned with: never a worktree path (those are absolute), so
/// no layout, sidebar row or worktree delete ever takes it.
pub const QUICK_TAG: &str = "22nd:quick";

/// The value the owner is told to set (⌃`).
pub const SUGGESTED_HOTKEY: &str = "ctrl-`";

/// The window's height as a share of the screen's usable height.
pub const HEIGHT_FRACTION: f64 = 0.4;

/// The `quick_terminal_hotkey` setting: `Ok(None)` when empty (off), the chord when it parses
/// (F4's syntax and rules) and macOS can register it, else why not.
pub fn hotkey(setting: &str) -> Result<Option<Chord>, String> {
    if setting.trim().is_empty() {
        return Ok(None);
    }
    let chord = parse_chord(setting)?;
    if carbon_hotkey(chord).is_none() {
        return Err(format!(
            "\"{}\" cannot be a global hotkey (use the unshifted key with shift)",
            setting.trim()
        ));
    }
    Ok(Some(chord))
}

/// The setting as the debug report shows it: `off`, the chord in keystroke syntax, or
/// `invalid` (never the raw text: it could be anything).
pub fn describe(setting: &str) -> String {
    match hotkey(setting) {
        Ok(None) => "off".to_owned(),
        Ok(Some(c)) => keystroke(c),
        Err(_) => "invalid".to_owned(),
    }
}

/// Carbon's modifier bits (`Events.h`): cmdKey, shiftKey, optionKey, controlKey.
pub const CARBON_CMD: u32 = 1 << 8;
pub const CARBON_SHIFT: u32 = 1 << 9;
pub const CARBON_OPTION: u32 = 1 << 11;
pub const CARBON_CONTROL: u32 = 1 << 12;

/// `chord` as `RegisterEventHotKey` takes it: the virtual key code (`kVK_*`, the key's place
/// on an ANSI keyboard) and the modifier mask. `None` for keys that are a shifted symbol on
/// that keyboard (`|`, `?`, `{`, …): name the unshifted key with `shift` instead.
pub fn carbon_hotkey(chord: Chord) -> Option<(u32, u32)> {
    let (key, m) = chord;
    let code = key_code(key)?;
    let mut mods = 0;
    if m.mac_cmd || m.command {
        mods |= CARBON_CMD;
    }
    if m.shift {
        mods |= CARBON_SHIFT;
    }
    if m.alt {
        mods |= CARBON_OPTION;
    }
    if m.ctrl {
        mods |= CARBON_CONTROL;
    }
    Some((code, mods))
}

/// `kVK_*` from `HIToolbox/Events.h`.
fn key_code(key: Key) -> Option<u32> {
    Some(match key {
        Key::A => 0x00,
        Key::S => 0x01,
        Key::D => 0x02,
        Key::F => 0x03,
        Key::H => 0x04,
        Key::G => 0x05,
        Key::Z => 0x06,
        Key::X => 0x07,
        Key::C => 0x08,
        Key::V => 0x09,
        Key::B => 0x0B,
        Key::Q => 0x0C,
        Key::W => 0x0D,
        Key::E => 0x0E,
        Key::R => 0x0F,
        Key::Y => 0x10,
        Key::T => 0x11,
        Key::Num1 => 0x12,
        Key::Num2 => 0x13,
        Key::Num3 => 0x14,
        Key::Num4 => 0x15,
        Key::Num6 => 0x16,
        Key::Num5 => 0x17,
        Key::Equals => 0x18,
        Key::Num9 => 0x19,
        Key::Num7 => 0x1A,
        Key::Minus => 0x1B,
        Key::Num8 => 0x1C,
        Key::Num0 => 0x1D,
        Key::CloseBracket => 0x1E,
        Key::O => 0x1F,
        Key::U => 0x20,
        Key::OpenBracket => 0x21,
        Key::I => 0x22,
        Key::P => 0x23,
        Key::Enter => 0x24,
        Key::L => 0x25,
        Key::J => 0x26,
        Key::Quote => 0x27,
        Key::K => 0x28,
        Key::Semicolon => 0x29,
        Key::Backslash => 0x2A,
        Key::Comma => 0x2B,
        Key::Slash => 0x2C,
        Key::N => 0x2D,
        Key::M => 0x2E,
        Key::Period => 0x2F,
        Key::Tab => 0x30,
        Key::Space => 0x31,
        Key::Backtick => 0x32,
        Key::Backspace => 0x33,
        Key::Escape => 0x35,
        Key::F17 => 0x40,
        Key::F18 => 0x4F,
        Key::F19 => 0x50,
        Key::F20 => 0x5A,
        Key::F5 => 0x60,
        Key::F6 => 0x61,
        Key::F7 => 0x62,
        Key::F3 => 0x63,
        Key::F8 => 0x64,
        Key::F9 => 0x65,
        Key::F11 => 0x67,
        Key::F13 => 0x69,
        Key::F16 => 0x6A,
        Key::F14 => 0x6B,
        Key::F10 => 0x6D,
        Key::F12 => 0x6F,
        Key::F15 => 0x71,
        // kVK_Help: where Insert sits on a PC keyboard.
        Key::Insert => 0x72,
        Key::Home => 0x73,
        Key::PageUp => 0x74,
        // kVK_ForwardDelete.
        Key::Delete => 0x75,
        Key::F4 => 0x76,
        Key::End => 0x77,
        Key::F2 => 0x78,
        Key::PageDown => 0x79,
        Key::F1 => 0x7A,
        Key::ArrowLeft => 0x7B,
        Key::ArrowRight => 0x7C,
        Key::ArrowDown => 0x7D,
        Key::ArrowUp => 0x7E,
        _ => return None,
    })
}

/// The window's frame on a screen whose usable area (`NSScreen.visibleFrame`: below the menu
/// bar, beside the Dock) is `visible`, both as `(x, y, width, height)` in AppKit's screen
/// coordinates (origin bottom left): the full width, [`HEIGHT_FRACTION`] of the height, its
/// top edge on the usable area's top.
pub fn frame_on(visible: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    let (x, y, w, h) = visible;
    let height = (h * HEIGHT_FRACTION).round();
    (x, y + h - height, w, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Modifiers;

    fn ctrl() -> Modifiers {
        Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        }
    }

    #[test]
    fn the_setting_is_off_when_empty_and_parses_with_f4s_rules() {
        assert_eq!(hotkey(""), Ok(None));
        assert_eq!(hotkey("  "), Ok(None));
        assert_eq!(hotkey(SUGGESTED_HOTKEY), Ok(Some((Key::Backtick, ctrl()))));
        assert_eq!(
            hotkey(" Ctrl-Alt-Space "),
            Ok(Some((
                Key::Space,
                Modifiers {
                    alt: true,
                    ..ctrl()
                }
            )))
        );
        // F4's refusals: no modifier, an unknown key, a reserved chord.
        for bad in ["`", "ctrl-nope", "cmd-c", "cmd-q", "hyper-a"] {
            assert!(hotkey(bad).is_err(), "{bad}");
        }
        // A shifted symbol has no key of its own on the keyboard.
        let e = hotkey("ctrl-|").unwrap_err();
        assert!(e.contains("global hotkey"), "{e}");
    }

    #[test]
    fn carbon_codes_and_masks() {
        assert_eq!(
            carbon_hotkey((Key::Backtick, ctrl())),
            Some((0x32, CARBON_CONTROL))
        );
        assert_eq!(
            hotkey("cmd-shift-t").map(|c| c.and_then(carbon_hotkey)),
            Ok(Some((0x11, CARBON_CMD | CARBON_SHIFT)))
        );
        assert_eq!(
            hotkey("alt-f5").map(|c| c.and_then(carbon_hotkey)),
            Ok(Some((0x60, CARBON_OPTION)))
        );
        assert_eq!(
            (CARBON_CMD, CARBON_SHIFT, CARBON_OPTION, CARBON_CONTROL),
            (0x100, 0x200, 0x800, 0x1000)
        );
    }

    /// Every key F4 accepts in a chord either has its own key code (no two keys share one) or
    /// is a shifted symbol.
    #[test]
    fn every_bindable_key_has_one_code_or_is_a_shifted_symbol() {
        let shifted = [
            Key::Colon,
            Key::Pipe,
            Key::Questionmark,
            Key::Exclamationmark,
            Key::OpenCurlyBracket,
            Key::CloseCurlyBracket,
            Key::Plus,
        ];
        let mut seen = std::collections::BTreeMap::new();
        for &k in Key::ALL {
            if parse_chord(&format!("ctrl-alt-{}", crate::keybindings::key_name(k))).is_err() {
                continue;
            }
            match key_code(k) {
                Some(code) => {
                    if let Some(other) = seen.insert(code, k) {
                        panic!("{k:?} and {other:?} share {code:#x}");
                    }
                }
                None => assert!(shifted.contains(&k), "{k:?} has no key code"),
            }
        }
        assert_eq!(
            seen.len(),
            82,
            "letters, digits, F1–F20, arrows, 11 editing keys, 11 symbols"
        );
    }

    #[test]
    fn the_frame_hangs_from_the_top_of_the_usable_area() {
        assert_eq!(
            frame_on((0.0, 0.0, 1440.0, 875.0)),
            (0.0, 525.0, 1440.0, 350.0)
        );
        // A second screen left of and above the first.
        assert_eq!(
            frame_on((-1920.0, 100.0, 1920.0, 1000.0)),
            (-1920.0, 700.0, 1920.0, 400.0)
        );
    }

    #[test]
    fn the_report_shows_the_parsed_chord_only() {
        assert_eq!(describe(""), "off");
        assert_eq!(describe("CTRL-`"), "ctrl-`");
        assert_eq!(describe("x\nos: fake"), "invalid");
    }

    #[test]
    fn the_tag_is_no_path() {
        assert!(!std::path::Path::new(QUICK_TAG).is_absolute());
    }
}

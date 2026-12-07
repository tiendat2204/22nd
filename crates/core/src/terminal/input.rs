//! One frame of input events for a focused terminal: key chords, IME commits, clipboard events
//! and the wheel, translated into PTY bytes with the platform's conventions.

use crate::commands::{view_key_on, Platform, ViewKey};
use crate::input::{ImeEvent, InputEvent, Key, Modifiers, WheelUnit};
use std::path::PathBuf;
use twenty2nd_term::{
    encode_key, encode_paste, encode_text, Key as TermKey, Mods as TermMods, Screen,
};

/// What one frame of input events means for the terminal.
#[derive(Debug, Default, PartialEq)]
pub struct TermInput {
    /// Encoded bytes for the PTY, in event order.
    pub bytes: Vec<u8>,
    /// New IME composition text, if it changed (empty once committed or cancelled).
    pub preedit: Option<String>,
    /// Wheel movement in lines; positive scrolls back into history.
    pub wheel_lines: f32,
    /// The platform's quit key was pressed (Cmd+Q; Alt+F4, which winit normally keeps).
    pub quit: bool,
    /// Copy the selection (Cmd+C; on Windows Ctrl+Shift+C, or Ctrl+C, with a selection).
    pub copy: bool,
}

/// What one clipboard event (egui's `Copy` / `Cut` / `Paste`) does in a focused terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipAction {
    CopySelection,
    Send(Vec<u8>),
    Paste(String),
    None,
}

/// egui's clipboard events per platform. Mac: Copy -> CopySelection, Cut -> None, Paste -> Paste
/// (today's behaviour). Windows: Copy -> CopySelection if `has_selection`, else nothing with
/// Shift `held`, else Send([0x03]); Cut -> Send([0x18]); Paste -> Paste.
///
/// On Windows egui-winit turns Ctrl+C, Ctrl+Shift+C and Ctrl+Insert into `Copy`, Ctrl+X and
/// Shift+Delete into `Cut`, Ctrl+V and Shift+Insert into `Paste`, with no key event saying
/// which. `held` (the frame's modifiers) tells Ctrl+Shift+C apart: Windows Terminal's safe copy,
/// which never interrupts. Ctrl+Insert cannot be told from Ctrl+C, so without a selection it
/// also sends ^C, and Shift+Delete sends ^X (PSReadLine's Cut either way).
pub fn clipboard_action(
    p: Platform,
    ev: &InputEvent,
    has_selection: bool,
    held: Modifiers,
) -> ClipAction {
    match (p, ev) {
        (_, InputEvent::Paste(text)) => ClipAction::Paste(text.clone()),
        (Platform::Mac, InputEvent::Copy) => ClipAction::CopySelection,
        (Platform::Windows, InputEvent::Copy) if has_selection => ClipAction::CopySelection,
        (Platform::Windows, InputEvent::Copy) if held.shift => ClipAction::None,
        (Platform::Windows, InputEvent::Copy) => ClipAction::Send(vec![0x03]),
        (Platform::Windows, InputEvent::Cut) => ClipAction::Send(vec![0x18]),
        _ => ClipAction::None,
    }
}

/// A chord the app owns, never typed into the terminal. Mac: anything with Cmd. Windows: the
/// view keys (find, copy, quit); app commands were already taken by `take_commands`, and every
/// other Ctrl / Ctrl+Shift chord reaches the shell (Ctrl+Shift+E is ^E, as in Windows Terminal).
pub fn is_app_chord(p: Platform, key: Key, m: Modifiers) -> bool {
    match p {
        Platform::Mac => m.mac_cmd,
        Platform::Windows => view_key_on(p, key, m).is_some(),
    }
}

/// Marks `InputEvent::Text`s that only repeat an IME commit.
///
/// A string the IME commits must reach the PTY once. On macOS winit suppresses the key event
/// for IME-handled keys, but an integration could also report the commit as `Text`. Such a
/// copy sits right next to its `Commit`, so only a `Text` immediately after (or else before)
/// a non-empty `Commit` with the same string counts, and each `Commit` cancels at most one.
/// Any other matching `Text` was a separate keystroke and is kept.
pub fn ime_duplicate_texts(events: &[InputEvent]) -> Vec<bool> {
    let mut duplicate = vec![false; events.len()];
    for (i, event) in events.iter().enumerate() {
        let InputEvent::Ime(ImeEvent::Commit(commit)) = event else {
            continue;
        };
        if commit.is_empty() {
            continue;
        }
        let neighbours = [i.checked_add(1), i.checked_sub(1)];
        for j in neighbours.into_iter().flatten() {
            if matches!(events.get(j), Some(InputEvent::Text(t)) if t == commit) && !duplicate[j] {
                duplicate[j] = true;
                break;
            }
        }
    }
    duplicate
}

/// One frame of `events` for the terminal, with `p`'s key conventions. `held`: the modifiers
/// held as the frame starts, followed through its `ModifiersChanged` events (Windows: Shift
/// held at a `Copy` means Ctrl+Shift+C). `has_selection`: a non-empty selection exists (on
/// Windows Ctrl+C then copies instead of sending ^C).
pub fn translate(
    p: Platform,
    events: &[InputEvent],
    held: Modifiers,
    screen: &Screen,
    has_selection: bool,
    hovered: bool,
    cell_h: f32,
) -> TermInput {
    let duplicate = ime_duplicate_texts(events);
    // egui-winit 0.38 reports Ctrl+C / Ctrl+X as Copy / Cut with no key event. Should a frame
    // ever carry both, the key is the same press: drop it so ^C / ^X go out once.
    let has_copy = events.iter().any(|e| matches!(e, InputEvent::Copy));
    let has_cut = events.iter().any(|e| matches!(e, InputEvent::Cut));
    let mut input = TermInput::default();
    // Windows: the last key pressed was Alt+character (not AltGr, which is Ctrl+Alt). winit
    // reports its text, which goes out as ESC + text (xterm meta, as Windows Terminal sends).
    let mut meta = false;
    let mut held = held;
    for (i, event) in events.iter().enumerate() {
        match event {
            InputEvent::ModifiersChanged(m) => held = *m,
            InputEvent::Text(_) if duplicate[i] => {}
            InputEvent::Text(text) => {
                if std::mem::take(&mut meta) {
                    input.bytes.push(0x1b);
                }
                input.bytes.extend(encode_text(text));
            }
            InputEvent::Ime(ImeEvent::Commit(text)) => {
                input.preedit = Some(String::new());
                input.bytes.extend(encode_text(text));
            }
            InputEvent::Ime(ImeEvent::Preedit(text)) => input.preedit = Some(text.clone()),
            InputEvent::Copy | InputEvent::Cut | InputEvent::Paste(_) => {
                match clipboard_action(p, event, has_selection, held) {
                    ClipAction::CopySelection => input.copy = true,
                    ClipAction::Send(bytes) => {
                        // ^C / ^X go to the shell; an uncommitted composition is abandoned.
                        input.preedit = Some(String::new());
                        input.bytes.extend(bytes);
                    }
                    ClipAction::Paste(text) => input.bytes.extend(encode_paste(
                        &text,
                        screen.bracketed_paste,
                        p == Platform::Windows,
                    )),
                    ClipAction::None => {}
                }
            }
            InputEvent::Key {
                key,
                pressed: true,
                modifiers,
            } => {
                meta = false;
                if is_app_chord(p, *key, *modifiers) {
                    // App chords are dropped rather than typed. Mac: Cmd+V/C arrive as
                    // Paste/Copy and Cmd+Q quits. Windows: Alt+F4 quits (Ctrl+Shift+C arrives
                    // as `Copy`; should it come as a key, it copies too, never ^C).
                    match p {
                        Platform::Mac => input.quit |= *key == Key::Q,
                        Platform::Windows => match view_key_on(p, *key, *modifiers) {
                            Some(ViewKey::Quit) => input.quit = true,
                            Some(ViewKey::CopySelection) => input.copy = true,
                            _ => {}
                        },
                    }
                    continue;
                }
                let ctrl_only = modifiers.ctrl && !modifiers.alt && !modifiers.shift;
                if p == Platform::Windows
                    && ctrl_only
                    && (*key == Key::C && has_copy || *key == Key::X && has_cut)
                {
                    continue;
                }
                if let Some(k) = map_key(*key, *modifiers) {
                    input
                        .bytes
                        .extend(encode_key(k, mods(*modifiers), screen.app_cursor));
                } else {
                    meta = p == Platform::Windows
                        && modifiers.alt
                        && !modifiers.ctrl
                        && !modifiers.mac_cmd;
                }
            }
            InputEvent::MouseWheel { unit, delta_y } if hovered => {
                input.wheel_lines += match unit {
                    WheelUnit::Point => delta_y / cell_h,
                    WheelUnit::Line => *delta_y,
                    WheelUnit::Page => delta_y * screen.size.rows as f32,
                };
            }
            _ => {}
        }
    }
    input
}

/// What dropping `paths` (Finder files or folders) on a pane types: each path as one shell word,
/// space-joined, with one trailing space so the next word can follow (Terminal.app, iTerm2,
/// Rex's Insert File). It goes out as a paste, so bracketed paste applies.
///
/// A path of only `A-Z a-z 0-9 @ % + : , . / _ -` is typed bare, as Terminal.app types a plain
/// path (and Python's `shlex.quote`, less `=`, which zsh expands at a word's start); anything
/// else is POSIX single-quoted, `'` as `'\''`. Single quotes keep spaces, `$`, `\`, `!`,
/// unicode and even a newline literal in sh, bash and zsh (fish reads them too, but folds a
/// `\\` in a name to `\`).
pub fn dropped_paths_text(paths: &[PathBuf]) -> String {
    let mut out = String::new();
    for path in paths {
        let path = path.to_string_lossy();
        let safe = !path.is_empty()
            && path
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "@%+:,./_-".contains(c));
        if safe {
            out.push_str(&path);
        } else {
            out.push('\'');
            out.push_str(&path.replace('\'', r"'\''"));
            out.push('\'');
        }
        out.push(' ');
    }
    out
}

pub fn mods(m: Modifiers) -> TermMods {
    TermMods {
        ctrl: m.ctrl,
        alt: m.alt,
        shift: m.shift,
    }
}

/// Keys that are not plain text. Printable characters arrive as `InputEvent::Text` (which also
/// covers Option-composed characters on macOS), so letters and symbols map here only with Ctrl.
pub fn map_key(key: Key, m: Modifiers) -> Option<TermKey> {
    use Key as E;
    let named = match key {
        E::Enter => Some(TermKey::Enter),
        E::Backspace => Some(TermKey::Backspace),
        E::Tab => Some(TermKey::Tab),
        E::Escape => Some(TermKey::Escape),
        E::ArrowUp => Some(TermKey::Up),
        E::ArrowDown => Some(TermKey::Down),
        E::ArrowLeft => Some(TermKey::Left),
        E::ArrowRight => Some(TermKey::Right),
        E::Home => Some(TermKey::Home),
        E::End => Some(TermKey::End),
        E::PageUp => Some(TermKey::PageUp),
        E::PageDown => Some(TermKey::PageDown),
        E::Delete => Some(TermKey::Delete),
        _ => None,
    };
    if named.is_some() || !m.ctrl {
        return named;
    }
    let c = match key {
        E::Space => ' ',
        E::OpenBracket => '[',
        E::Backslash => '\\',
        E::CloseBracket => ']',
        E::Num2 => '@',
        E::Num6 => '^',
        E::Minus | E::Slash => '_',
        _ => {
            let name = key.name();
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_alphabetic() => c.to_ascii_lowercase(),
                _ => return None,
            }
        }
    };
    Some(TermKey::Char(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_term::Size;

    fn screen() -> Screen {
        Screen {
            size: Size { cols: 80, rows: 24 },
            cells: Vec::new(),
            wrapped: Vec::new(),
            cursor: (0, 0),
            cursor_visible: true,
            app_cursor: false,
            alt_screen: false,
            bracketed_paste: true,
            display_offset: 0,
        }
    }

    fn key(key: Key, modifiers: Modifiers) -> InputEvent {
        InputEvent::Key {
            key,
            pressed: true,
            modifiers,
        }
    }

    fn bytes(events: &[InputEvent]) -> Vec<u8> {
        translate(
            Platform::Mac,
            events,
            Modifiers::NONE,
            &screen(),
            false,
            true,
            16.0,
        )
        .bytes
    }

    #[test]
    fn ime_commit_is_sent_once_even_with_matching_text() {
        let commit = InputEvent::Ime(ImeEvent::Commit("ệ".into()));
        let text = InputEvent::Text("ệ".into());
        assert_eq!(bytes(std::slice::from_ref(&commit)), "ệ".as_bytes());
        assert_eq!(bytes(&[commit.clone(), text.clone()]), "ệ".as_bytes());
        assert_eq!(bytes(&[text, commit]), "ệ".as_bytes());
    }

    #[test]
    fn ime_dedupe_only_adjacent() {
        let commit = InputEvent::Ime(ImeEvent::Commit("a".into()));
        let events = [
            commit,
            InputEvent::Text("b".into()),
            InputEvent::Text("a".into()),
        ];
        assert_eq!(bytes(&events), b"aba");
    }

    #[test]
    fn preedit_is_not_sent() {
        let preedit = InputEvent::Ime(ImeEvent::Preedit("tie".into()));
        let input = translate_on(Platform::Mac, &[preedit], false);
        assert!(input.bytes.is_empty());
        assert_eq!(input.preedit.as_deref(), Some("tie"));
    }

    #[test]
    fn plain_letter_is_sent_once_via_text() {
        let events = [key(Key::A, Modifiers::NONE), InputEvent::Text("a".into())];
        assert_eq!(bytes(&events), b"a");
    }

    #[test]
    fn ctrl_letter_is_control_byte() {
        assert_eq!(bytes(&[key(Key::C, Modifiers::CTRL)]), b"\x03");
    }

    #[test]
    fn shift_enter_is_esc_cr() {
        assert_eq!(bytes(&[key(Key::Enter, Modifiers::SHIFT)]), b"\x1b\r");
        assert_eq!(bytes(&[key(Key::Enter, Modifiers::NONE)]), b"\r");
    }

    #[test]
    fn cmd_keys_are_not_typed_and_cmd_q_quits() {
        let cmd = Modifiers {
            mac_cmd: true,
            command: true,
            ..Modifiers::NONE
        };
        let input = translate_on(Platform::Mac, &[key(Key::K, cmd)], false);
        assert!(input.bytes.is_empty() && !input.quit);
        let input = translate_on(Platform::Mac, &[key(Key::Q, cmd)], false);
        assert!(input.bytes.is_empty() && input.quit);
    }

    #[test]
    fn copy_event_requests_copy_and_types_nothing() {
        let input = translate_on(Platform::Mac, &[InputEvent::Copy], false);
        assert!(input.copy && input.bytes.is_empty());
        assert!(!translate_on(Platform::Mac, &[InputEvent::Text("c".into())], false).copy);
    }

    const W: Platform = Platform::Windows;

    fn ctrl_shift() -> Modifiers {
        Modifiers {
            ctrl: true,
            command: true,
            shift: true,
            ..Modifiers::NONE
        }
    }

    fn translate_on(p: Platform, events: &[InputEvent], has_selection: bool) -> TermInput {
        translate_held(p, events, has_selection, Modifiers::NONE)
    }

    /// `translate_on` with `held` as the frame's modifiers.
    fn translate_held(
        p: Platform,
        events: &[InputEvent],
        has_selection: bool,
        held: Modifiers,
    ) -> TermInput {
        translate(p, events, held, &screen(), has_selection, true, 16.0)
    }

    /// Windows (M3): egui-winit reports Ctrl+Shift+C as the same `Copy` as Ctrl+C; Shift held
    /// in the frame makes it copy-or-nothing, never ^C.
    #[test]
    fn windows_ctrl_shift_c_copies_or_does_nothing() {
        assert_eq!(
            clipboard_action(W, &InputEvent::Copy, false, ctrl_shift()),
            ClipAction::None
        );
        assert_eq!(
            clipboard_action(W, &InputEvent::Copy, true, ctrl_shift()),
            ClipAction::CopySelection
        );
        let input = translate_held(W, &[InputEvent::Copy], false, ctrl_shift());
        assert!(input.bytes.is_empty() && !input.copy && input.preedit.is_none());
        let input = translate_held(W, &[InputEvent::Copy], true, ctrl_shift());
        assert!(input.copy && input.bytes.is_empty());
        // Twice in one frame, nothing selected: still nothing.
        let input = translate_held(
            W,
            &[InputEvent::Copy, InputEvent::Copy],
            false,
            ctrl_shift(),
        );
        assert!(input.bytes.is_empty());
        // What counts is Shift at the `Copy`, as egui-winit reported it, not at the frame's end.
        let changed = |m| InputEvent::ModifiersChanged(m);
        let tap = [
            changed(ctrl_shift()),
            InputEvent::Copy,
            changed(Modifiers::NONE),
        ];
        assert!(translate_held(W, &tap, false, Modifiers::NONE)
            .bytes
            .is_empty());
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let shift_let_go = [changed(ctrl), InputEvent::Copy];
        assert_eq!(
            translate_held(W, &shift_let_go, false, ctrl_shift()).bytes,
            b"\x03"
        );
        // Plain Ctrl+C keeps interrupting.
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        assert_eq!(
            translate_held(W, &[InputEvent::Copy], false, ctrl).bytes,
            b"\x03"
        );
        // macOS ignores the frame's modifiers: Copy is always a copy.
        for sel in [false, true] {
            assert_eq!(
                clipboard_action(Platform::Mac, &InputEvent::Copy, sel, ctrl_shift()),
                ClipAction::CopySelection
            );
        }
    }

    fn alt_key(k: Key, shift: bool) -> InputEvent {
        let m = Modifiers {
            alt: true,
            shift,
            ..Modifiers::NONE
        };
        key(k, m)
    }

    /// Windows (M2b): Alt+key text goes out as ESC + text (xterm meta, as Windows Terminal).
    #[test]
    fn windows_alt_text_is_meta_prefixed() {
        let ev = [alt_key(Key::B, false), InputEvent::Text("b".into())];
        assert_eq!(translate_on(W, &ev, false).bytes, b"\x1bb");
        let ev = [alt_key(Key::V, true), InputEvent::Text("V".into())];
        assert_eq!(translate_on(W, &ev, false).bytes, b"\x1bV");
        let ev = [alt_key(Key::Period, false), InputEvent::Text(".".into())];
        assert_eq!(translate_on(W, &ev, false).bytes, b"\x1b.");
        // Only the chord's own text: the next plain key types plainly.
        let ev = [
            alt_key(Key::F, false),
            InputEvent::Text("f".into()),
            key(Key::A, Modifiers::NONE),
            InputEvent::Text("a".into()),
        ];
        assert_eq!(translate_on(W, &ev, false).bytes, b"\x1bfa");
        // A named Alt key keeps its own encoding and marks no text.
        let ev = [alt_key(Key::ArrowLeft, false), InputEvent::Text("x".into())];
        assert_eq!(translate_on(W, &ev, false).bytes, b"\x1b[Dx");
        // Text with no key before it (an IME, a dead key) is plain.
        assert_eq!(
            translate_on(W, &[InputEvent::Text("é".into())], false).bytes,
            "é".as_bytes()
        );
    }

    /// AltGr arrives as Ctrl+Alt: never a meta prefix for its character.
    #[test]
    fn windows_altgr_text_is_untouched() {
        let altgr = Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::NONE
        };
        let ev = [key(Key::E, altgr), InputEvent::Text("€".into())];
        let bytes = translate_on(W, &ev, false).bytes;
        assert!(bytes.ends_with("€".as_bytes()), "{bytes:?}");
        assert!(!bytes.ends_with("\x1b€".as_bytes()), "{bytes:?}");
        assert_eq!(
            bytes,
            translate_on(Platform::Mac, &ev, false).bytes,
            "same bytes as before M2"
        );
    }

    /// macOS: Option composes characters; its text is never meta-prefixed.
    #[test]
    fn mac_option_text_is_plain() {
        let ev = [alt_key(Key::B, false), InputEvent::Text("∫".into())];
        assert_eq!(bytes(&ev), "∫".as_bytes());
    }

    #[test]
    fn mac_clipboard_unchanged() {
        let m = Platform::Mac;
        for sel in [false, true] {
            assert_eq!(
                clipboard_action(m, &InputEvent::Copy, sel, Modifiers::NONE),
                ClipAction::CopySelection
            );
            assert_eq!(
                clipboard_action(m, &InputEvent::Cut, sel, Modifiers::NONE),
                ClipAction::None
            );
        }
        assert_eq!(
            clipboard_action(m, &InputEvent::Paste("x".into()), false, Modifiers::NONE),
            ClipAction::Paste("x".into())
        );
        assert_eq!(
            clipboard_action(m, &InputEvent::Text("c".into()), true, Modifiers::NONE),
            ClipAction::None
        );
        let input = translate_on(m, &[InputEvent::Copy, InputEvent::Cut], false);
        assert!(input.copy && input.bytes.is_empty());
        let cmd_shift = Modifiers {
            shift: true,
            ..Modifiers::MAC_CMD
        };
        // Every Cmd chord is dropped; Cmd+Q (with or without Shift) quits.
        let input = translate_on(m, &[key(Key::F, Modifiers::MAC_CMD)], false);
        assert!(input.bytes.is_empty() && !input.quit && !input.copy);
        assert!(translate_on(m, &[key(Key::Q, cmd_shift)], false).quit);
        // Ctrl+Shift+F is not an app chord on the Mac.
        assert_eq!(
            translate_on(m, &[key(Key::F, ctrl_shift())], false).bytes,
            b"\x06"
        );
    }

    #[test]
    fn windows_ctrl_c_without_selection_sends_etx() {
        assert_eq!(
            clipboard_action(W, &InputEvent::Copy, false, Modifiers::NONE),
            ClipAction::Send(vec![0x03])
        );
        let input = translate_on(W, &[InputEvent::Copy], false);
        assert_eq!(input.bytes, b"\x03");
        assert!(!input.copy);
    }

    #[test]
    fn windows_ctrl_c_with_selection_copies() {
        assert_eq!(
            clipboard_action(W, &InputEvent::Copy, true, Modifiers::NONE),
            ClipAction::CopySelection
        );
        let input = translate_on(W, &[InputEvent::Copy], true);
        assert!(input.copy && input.bytes.is_empty());
        // egui-winit sends Ctrl+Shift+C as `Copy`; should it ever arrive as a key, it copies
        // too, and without a selection does nothing (never ^C).
        let input = translate_on(W, &[key(Key::C, ctrl_shift())], true);
        assert!(input.copy && input.bytes.is_empty());
        let input = translate_on(W, &[key(Key::C, ctrl_shift())], false);
        assert!(input.bytes.is_empty());
    }

    #[test]
    fn windows_copy_and_key_in_one_frame_send_etx_once() {
        let ctrl_c = key(Key::C, Modifiers::COMMAND | Modifiers::CTRL);
        let ctrl_x = key(Key::X, Modifiers::COMMAND | Modifiers::CTRL);
        for events in [
            vec![InputEvent::Copy, ctrl_c.clone()],
            vec![ctrl_c.clone(), InputEvent::Copy],
        ] {
            assert_eq!(translate_on(W, &events, false).bytes, b"\x03", "{events:?}");
            let input = translate_on(W, &events, true);
            assert!(input.copy && input.bytes.is_empty(), "{events:?}");
        }
        assert_eq!(
            translate_on(W, &[InputEvent::Cut, ctrl_x], false).bytes,
            b"\x18"
        );
        // Without a clipboard event in the frame, Ctrl+C is still the plain control byte.
        assert_eq!(translate_on(W, &[ctrl_c], false).bytes, b"\x03");
    }

    #[test]
    fn windows_interrupt_clears_the_preedit() {
        let preedit = InputEvent::Ime(ImeEvent::Preedit("vi".into()));
        for ev in [InputEvent::Copy, InputEvent::Cut] {
            let input = translate_on(W, &[preedit.clone(), ev.clone()], false);
            assert_eq!(input.preedit.as_deref(), Some(""), "{ev:?}");
        }
        // A copy that only copies leaves the composition alone.
        let input = translate_on(W, &[preedit, InputEvent::Copy], true);
        assert_eq!(input.preedit.as_deref(), Some("vi"));
    }

    #[test]
    fn windows_cut_sends_ctrl_x() {
        for sel in [false, true] {
            assert_eq!(
                clipboard_action(W, &InputEvent::Cut, sel, Modifiers::NONE),
                ClipAction::Send(vec![0x18])
            );
        }
        assert_eq!(translate_on(W, &[InputEvent::Cut], true).bytes, b"\x18");
    }

    #[test]
    fn windows_paste_bracketed() {
        let paste = InputEvent::Paste("a\nb".into());
        assert_eq!(
            clipboard_action(W, &paste, false, Modifiers::NONE),
            ClipAction::Paste("a\nb".into())
        );
        assert_eq!(
            translate_on(W, std::slice::from_ref(&paste), false).bytes,
            b"\x1b[200~a\nb\x1b[201~"
        );
        let crlf = InputEvent::Paste("a\r\nb".into());
        assert_eq!(
            translate_on(W, std::slice::from_ref(&crlf), false).bytes,
            b"\x1b[200~a\rb\x1b[201~"
        );
        let mut plain = screen();
        plain.bracketed_paste = false;
        assert_eq!(
            translate(W, &[crlf], Modifiers::NONE, &plain, false, true, 16.0).bytes,
            b"a\rb"
        );
        assert_eq!(
            translate(W, &[paste], Modifiers::NONE, &plain, false, true, 16.0).bytes,
            b"a\rb"
        );
    }

    #[test]
    fn windows_ctrl_shift_letter_not_typed_when_bound() {
        let input = translate_on(W, &[key(Key::F, ctrl_shift())], false);
        assert!(input.bytes.is_empty() && !input.quit && !input.copy);
        assert!(is_app_chord(W, Key::F, ctrl_shift()));
        assert!(!is_app_chord(W, Key::F, Modifiers::CTRL));
        let input = translate_on(W, &[key(Key::F4, Modifiers::ALT)], false);
        assert!(input.bytes.is_empty() && input.quit);
        // F3 belongs to find; plain Ctrl+letter stays the terminal's.
        assert!(translate_on(W, &[key(Key::F3, Modifiers::NONE)], false)
            .bytes
            .is_empty());
        assert_eq!(
            translate_on(W, &[key(Key::F, Modifiers::CTRL)], false).bytes,
            b"\x06"
        );
    }

    #[test]
    fn windows_unbound_ctrl_shift_letter_reaches_terminal_as_ctrl() {
        assert!(!is_app_chord(W, Key::E, ctrl_shift()));
        assert_eq!(
            translate_on(W, &[key(Key::E, ctrl_shift())], false).bytes,
            b"\x05"
        );
    }

    #[test]
    fn paste_uses_bracketed_mode() {
        assert_eq!(
            bytes(&[InputEvent::Paste("a\nb".into())]),
            b"\x1b[200~a\nb\x1b[201~"
        );
    }

    #[test]
    fn mac_bracketed_paste_keeps_crlf_as_m4() {
        // Only Windows folds CRLF inside the markers; macOS bytes are the m4 bytes.
        assert_eq!(
            bytes(&[InputEvent::Paste("a\r\nb".into())]),
            b"\x1b[200~a\r\nb\x1b[201~"
        );
    }

    #[test]
    fn wheel_points_become_lines_only_when_hovered() {
        let wheel = InputEvent::MouseWheel {
            unit: WheelUnit::Point,
            delta_y: 48.0,
        };
        let s = screen();
        assert_eq!(
            translate(
                Platform::Mac,
                std::slice::from_ref(&wheel),
                Modifiers::NONE,
                &s,
                false,
                true,
                16.0
            )
            .wheel_lines,
            3.0
        );
        assert_eq!(
            translate(
                Platform::Mac,
                &[wheel],
                Modifiers::NONE,
                &s,
                false,
                false,
                16.0
            )
            .wheel_lines,
            0.0
        );
    }

    fn dropped(paths: &[&str]) -> String {
        let paths: Vec<std::path::PathBuf> = paths.iter().map(std::path::PathBuf::from).collect();
        dropped_paths_text(&paths)
    }

    #[test]
    fn a_safe_path_is_typed_bare_with_a_trailing_space() {
        // Terminal.app types a plain path as is; Claude Code reads it as an image path.
        assert_eq!(dropped(&["/Users/me/shot.png"]), "/Users/me/shot.png ");
        assert_eq!(
            dropped(&["/tmp/a-b_c.d/x+y@z%1,2:3"]),
            "/tmp/a-b_c.d/x+y@z%1,2:3 "
        );
    }

    #[test]
    fn a_path_with_spaces_is_single_quoted() {
        assert_eq!(
            dropped(&["/Users/me/Screen Shot 2026.png"]),
            "'/Users/me/Screen Shot 2026.png' "
        );
    }

    #[test]
    fn a_single_quote_is_closed_escaped_and_reopened() {
        assert_eq!(dropped(&["/tmp/it's.png"]), r"'/tmp/it'\''s.png' ");
        assert_eq!(dropped(&["/tmp/'"]), r"'/tmp/'\''' ");
    }

    #[test]
    fn shell_metacharacters_are_quoted() {
        for name in [
            "/tmp/$HOME",
            "/tmp/a\"b",
            r"/tmp/a\b",
            "/tmp/a*b",
            "/tmp/a;b",
            "/tmp/a&b",
            "/tmp/(a)",
            "/tmp/`a`",
            "/tmp/a!b",
            "/tmp/~a",
            "/tmp/a#b",
            "/tmp/a=b",
            "/tmp/a|b",
        ] {
            assert_eq!(dropped(&[name]), format!("'{name}' "), "{name}");
        }
    }

    #[test]
    fn unicode_names_are_quoted_and_kept_whole() {
        // Vietnamese (precomposed and decomposed, as APFS may hand back) and an emoji.
        assert_eq!(dropped(&["/tmp/ảnh chụp.png"]), "'/tmp/ảnh chụp.png' ");
        assert_eq!(dropped(&["/tmp/a\u{300}nh.png"]), "'/tmp/a\u{300}nh.png' ");
        assert_eq!(dropped(&["/tmp/🐱.png"]), "'/tmp/🐱.png' ");
    }

    #[test]
    fn a_newline_in_a_name_stays_inside_the_quotes() {
        assert_eq!(dropped(&["/tmp/two\nlines.png"]), "'/tmp/two\nlines.png' ");
    }

    #[test]
    fn several_paths_are_space_joined_with_one_trailing_space() {
        assert_eq!(
            dropped(&["/tmp/a.png", "/tmp/b c.png", "/tmp/dir"]),
            "/tmp/a.png '/tmp/b c.png' /tmp/dir "
        );
    }

    #[test]
    fn no_paths_type_nothing_and_an_empty_path_is_an_empty_word() {
        assert_eq!(dropped(&[]), "");
        assert_eq!(dropped(&[""]), "'' ");
    }

    #[test]
    fn dropped_paths_go_out_as_one_bracketed_paste() {
        let text = dropped(&["/tmp/a b.png"]);
        let out = translate(
            Platform::Mac,
            &[InputEvent::Paste(text)],
            Modifiers::NONE,
            &screen(),
            false,
            false,
            16.0,
        );
        assert_eq!(out.bytes, b"\x1b[200~'/tmp/a b.png' \x1b[201~");
    }
}

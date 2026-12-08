//! One frame of input events for a focused terminal: key chords, IME commits, clipboard events
//! and the wheel, translated into PTY bytes with the platform's conventions.

use crate::commands::{view_key_on, Chord, Platform, ViewKey};
use crate::features::Features;
use crate::input::{ImeEvent, InputEvent, Key, Modifiers, WheelUnit};
use crate::keybindings::Keymap;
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

/// A chord the app owns, never typed into the terminal. Mac: anything with Cmd (G1's
/// text-editing chords are typed before this check, by `translate_with`). Windows: the
/// view keys (find, copy, quit); app commands were already taken by `take_commands`, and every
/// other Ctrl / Ctrl+Shift chord reaches the shell (Ctrl+Shift+E is ^E, as in Windows Terminal).
pub fn is_app_chord(p: Platform, key: Key, m: Modifiers) -> bool {
    match p {
        Platform::Mac => m.mac_cmd,
        Platform::Windows => view_key_on(p, key, m).is_some(),
    }
}

const CMD: Modifiers = Modifiers {
    mac_cmd: true,
    command: true,
    ..Modifiers::NONE
};

/// G1: macOS's text-editing chords and the bytes the terminal types for them. The chords are
/// Rex's Send Key defaults; the bytes are the common macOS terminal convention (iTerm2's and
/// Ghostty's): an inference, as Rex documents only the chords. ⌘← line start (^A), ⌘→ line
/// end (^E), ⌘⌫ kill to line start (^U), ⌥← / ⌥→ word back / forward (readline's ESC b /
/// ESC f). ⌥⌫ is not here: it already types ESC DEL.
const TEXT_EDIT: [(Key, Modifiers, &[u8]); 5] = [
    (Key::ArrowLeft, CMD, b"\x01"),
    (Key::ArrowRight, CMD, b"\x05"),
    (Key::Backspace, CMD, b"\x15"),
    (Key::ArrowLeft, Modifiers::ALT, b"\x1bb"),
    (Key::ArrowRight, Modifiers::ALT, b"\x1bf"),
];

/// The bytes of the macOS text-editing chord `key` + `m`, if it is one (exactly those
/// modifiers: ⇧⌘← or ⌥⌘← is not). The cursor-key mode makes no difference.
pub fn mac_text_edit(key: Key, m: Modifiers) -> Option<&'static [u8]> {
    let pressed = |m: Modifiers| (m.ctrl, m.alt, m.shift, m.mac_cmd || m.command);
    TEXT_EDIT
        .iter()
        .find(|&&(k, tm, _)| k == key && pressed(tm) == pressed(m))
        .map(|&(_, _, bytes)| bytes)
}

/// The text-editing chords a terminal types ([`mac_text_edit`]): with
/// `Features::text_edit_keys`, those no command holds in the effective keymap (a default chord
/// or one bound in `keybindings.json`: the command wins). [`EditKeys::NONE`] (the egui app,
/// Windows tests) types none of them, which is the behaviour before G1.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditKeys(Vec<Chord>);

impl EditKeys {
    pub const NONE: EditKeys = EditKeys(Vec::new());

    /// The chords `keymap` leaves free, when `f` turns the keys on.
    pub fn effective(f: Features, keymap: &Keymap) -> EditKeys {
        if !f.text_edit_keys {
            return EditKeys::NONE;
        }
        EditKeys(
            TEXT_EDIT
                .iter()
                .map(|&(k, m, _)| (k, m))
                .filter(|&chord| keymap.command_on(chord).is_none())
                .collect(),
        )
    }

    /// How many of the chords are typed.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The bytes `key` + `m` types, if it is one of these chords.
    pub fn bytes(&self, key: Key, m: Modifiers) -> Option<&'static [u8]> {
        let bytes = mac_text_edit(key, m)?;
        self.0
            .iter()
            .any(|&(k, km)| k == key && mac_text_edit(k, km) == Some(bytes))
            .then_some(bytes)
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
/// Windows Ctrl+C then copies instead of sending ^C). No text-editing keys: see
/// [`translate_with`].
pub fn translate(
    p: Platform,
    events: &[InputEvent],
    held: Modifiers,
    screen: &Screen,
    has_selection: bool,
    hovered: bool,
    cell_h: f32,
) -> TermInput {
    translate_with(
        p,
        &EditKeys::NONE,
        events,
        held,
        screen,
        has_selection,
        hovered,
        cell_h,
    )
}

/// [`translate`], and on the Mac the text-editing chords in `edit` type their bytes (G1)
/// instead of being dropped as app chords (⌘) or losing their Alt (⌥← / ⌥→).
///
/// Only keys that reach the terminal get here: a mode that owns the keys (copy mode, the find
/// field) takes them before calling this, and in gpui a chord bound to a command runs its
/// action first, which stops the key; `edit` leaves such chords out as well.
#[allow(
    clippy::too_many_arguments,
    reason = "translate's frame plus the text-editing keys"
)]
pub fn translate_with(
    p: Platform,
    edit: &EditKeys,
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
                if let Some(bytes) = edit.bytes(*key, *modifiers).filter(|_| p == Platform::Mac) {
                    input.bytes.extend_from_slice(bytes);
                    continue;
                }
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

/// What dropping files or folders on a pane types ([`dropped_paths_text`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DroppedPaths {
    /// The escaped paths, space-joined, with one trailing space; empty when none was typed.
    pub text: String,
    /// Paths left out: a control character in the name, a name that is not UTF-8, or empty.
    pub skipped: usize,
}

impl DroppedPaths {
    /// The status-line warning for the skipped paths, if any.
    pub fn notice(&self) -> Option<String> {
        dropped_skip_notice(self.skipped)
    }
}

/// The status-line warning for `skipped` refused dropped paths, if any.
pub fn dropped_skip_notice(skipped: usize) -> Option<String> {
    skip_notice("dropped", skipped)
}

/// The warning for `skipped` paths [`dropped_paths_text`] refused, `how` they came
/// ("dropped", "pasted").
pub(crate) fn skip_notice(how: &str, skipped: usize) -> Option<String> {
    match skipped {
        0 => None,
        1 => Some(format!(
            "Skipped 1 {how} file: its name has a control character or is not UTF-8."
        )),
        n => Some(format!(
            "Skipped {n} {how} files: their names have control characters or are not UTF-8."
        )),
    }
}

/// What dropping `paths` (Finder files or folders) on a pane types: each path as one shell word,
/// space-joined, with one trailing space so the next word can follow (Terminal.app, iTerm2,
/// Ghostty, Rex's Insert File). It goes out as a paste, so bracketed paste applies.
///
/// Escaping is Terminal.app's, iTerm2's and Ghostty's: each ASCII character outside
/// `A-Z a-z 0-9 @ % + : , . / _ -` gets a backslash (`/a b` types `/a\ b`); non-ASCII stays
/// bare. A backslash outside quotes means the same in sh, bash, zsh, fish and tcsh (where
/// `\!` also stops history expansion), so no name can end a quote or start a command. Single
/// quotes are not used: inside them fish reads `\'` as a quote and `\\` as one backslash, so
/// a crafted name could close them.
///
/// A name with a control character (C0 such as a newline or ESC, DEL, C1) is skipped rather
/// than typed some other way (`\<LF>` is a line continuation, and the paste filter would drop
/// the rest, naming a different file); so is a name that is not UTF-8 (a lossy one would
/// name another file) and an empty one. `skipped` counts them for a notice.
///
/// Paths are expected absolute, as `ExternalPaths` gives them: a leading `-` or `~` can then
/// only follow a `/` (and `~` is escaped anyway). A relative `-x` would be typed bare.
pub fn dropped_paths_text(paths: &[PathBuf]) -> DroppedPaths {
    let mut out = DroppedPaths::default();
    for path in paths {
        let Some(name) = path.to_str().filter(|n| !n.is_empty()) else {
            out.skipped += 1;
            continue;
        };
        if name.chars().any(char::is_control) {
            out.skipped += 1;
            continue;
        }
        for c in name.chars() {
            let safe = !c.is_ascii() || c.is_ascii_alphanumeric() || "@%+:,./_-".contains(c);
            if !safe {
                out.text.push('\\');
            }
            out.text.push(c);
        }
        out.text.push(' ');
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

    fn dropped_all(paths: &[&str]) -> DroppedPaths {
        let paths: Vec<std::path::PathBuf> = paths.iter().map(std::path::PathBuf::from).collect();
        dropped_paths_text(&paths)
    }

    fn dropped(paths: &[&str]) -> String {
        let out = dropped_all(paths);
        assert_eq!(out.skipped, 0, "{paths:?}");
        out.text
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
    fn spaces_quotes_and_backslashes_are_backslash_escaped() {
        assert_eq!(
            dropped(&["/Users/me/Screen Shot 2026.png"]),
            r"/Users/me/Screen\ Shot\ 2026.png "
        );
        assert_eq!(dropped(&["/tmp/it's.png"]), r"/tmp/it\'s.png ");
        assert_eq!(dropped(&["/tmp/a\"b"]), r#"/tmp/a\"b "#);
        assert_eq!(dropped(&[r"/tmp/a\b"]), r"/tmp/a\\b ");
        assert_eq!(dropped(&[r"/tmp/a\\b"]), r"/tmp/a\\\\b ");
        assert_eq!(dropped(&[r"/tmp/ends\"]), r"/tmp/ends\\ ");
    }

    #[test]
    fn the_fish_quote_breakout_is_one_inert_word() {
        // Single-quoted, fish read `\'` as a quote and ran `open` (review C1). Escaped, every
        // shell reads one word: backslash, quote, semicolon, space and hash all literal.
        assert_eq!(
            dropped(&[r"/tmp/x\';open -a Calculator;#"]),
            r"/tmp/x\\\'\;open\ -a\ Calculator\;\# "
        );
    }

    #[test]
    fn every_shell_metacharacter_is_escaped() {
        // `!` too: csh / tcsh expand history even inside single quotes, never after `\`.
        for c in "$\"\\*;&()`!~#=|<>?[]{}^' \t"
            .chars()
            .filter(|c| *c != '\t')
        {
            let name = format!("/tmp/a{c}b");
            assert_eq!(dropped(&[&name]), format!("/tmp/a\\{c}b "), "{name}");
        }
    }

    #[test]
    fn unicode_names_stay_bare_and_whole() {
        // Vietnamese (precomposed and decomposed, as APFS may hand back) and an emoji; the
        // space is still escaped.
        assert_eq!(dropped(&["/tmp/ảnh chụp.png"]), r"/tmp/ảnh\ chụp.png ");
        assert_eq!(dropped(&["/tmp/a\u{300}nh.png"]), "/tmp/a\u{300}nh.png ");
        assert_eq!(dropped(&["/tmp/🐱.png"]), "/tmp/🐱.png ");
    }

    #[test]
    fn a_leading_dash_or_tilde_only_follows_a_slash() {
        // Finder's paths are absolute: `-` or `~` never starts the word, and `~` is escaped.
        assert_eq!(dropped(&["/-rf"]), "/-rf ");
        assert_eq!(dropped(&["/~a/b"]), r"/\~a/b ");
        // The documented limit: a relative `-x` would be typed bare (escaping cannot help).
        assert_eq!(dropped(&["-x"]), "-x ");
    }

    #[test]
    fn names_with_control_characters_are_skipped_not_altered() {
        // A newline (`\<LF>` is a line continuation), a tab, ESC, DEL and a C1 control.
        for name in [
            "/tmp/two\nlines.png",
            "/tmp/a\rb",
            "/tmp/a\tb",
            "/tmp/report\u{1}.pdf",
            "/tmp/a\u{7f}b",
            "/tmp/a\u{9b}b",
        ] {
            let out = dropped_all(&[name, "/tmp/ok.png"]);
            assert_eq!(out.text, "/tmp/ok.png ", "{name:?}");
            assert_eq!(out.skipped, 1, "{name:?}");
        }
        assert_eq!(
            dropped_all(&["/tmp/\n", "/tmp/\u{1b}"]).notice().as_deref(),
            Some("Skipped 2 dropped files: their names have control characters or are not UTF-8.")
        );
        assert_eq!(dropped_all(&["/tmp/ok"]).notice(), None);
    }

    #[test]
    fn a_name_ending_the_bracketed_paste_is_skipped() {
        // Review M2: the name never reaches the paste.
        let out = dropped_all(&["/tmp/a\u{1b}[201~;id\n"]);
        assert_eq!((out.text.as_str(), out.skipped), ("", 1));
        assert_eq!(
            out.notice().as_deref(),
            Some("Skipped 1 dropped file: its name has a control character or is not UTF-8.")
        );
        // And should such text reach a paste, ESC is still filtered: one end bracket, last.
        let raw = translate(
            Platform::Mac,
            &[InputEvent::Paste("/tmp/a\u{1b}[201~;id\n".into())],
            Modifiers::NONE,
            &screen(),
            false,
            false,
            16.0,
        )
        .bytes;
        assert!(raw.starts_with(b"\x1b[200~") && raw.ends_with(b"\x1b[201~"));
        assert_eq!(raw.iter().filter(|b| **b == 0x1b).count(), 2);
    }

    #[test]
    fn an_empty_or_non_utf8_name_is_skipped() {
        assert_eq!(dropped_all(&[""]).skipped, 1);
        #[cfg(unix)]
        let bad = {
            use std::os::unix::ffi::OsStrExt as _;
            std::path::PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/caf\xe9.png"))
        };
        #[cfg(windows)]
        let bad = {
            use std::os::windows::ffi::OsStringExt as _;
            std::path::PathBuf::from(std::ffi::OsString::from_wide(&[0x2f, 0xd800, 0x61]))
        };
        let out = dropped_paths_text(&[bad, "/tmp/ok".into()]);
        assert_eq!((out.text.as_str(), out.skipped), ("/tmp/ok ", 1));
    }

    #[test]
    fn several_paths_are_space_joined_with_one_trailing_space() {
        assert_eq!(
            dropped(&["/tmp/a.png", "/tmp/b c.png", "/tmp/dir"]),
            r"/tmp/a.png /tmp/b\ c.png /tmp/dir "
        );
        assert_eq!(dropped(&[]), "");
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
        assert_eq!(out.bytes, b"\x1b[200~/tmp/a\\ b.png \x1b[201~");
    }

    /// G1: the macOS text-editing keys (Rex's Send Key defaults).
    mod text_edit {
        use super::*;
        use crate::commands::Command;
        use crate::features::Features;
        use crate::keybindings::Keymap;

        const CMD: Modifiers = Modifiers {
            mac_cmd: true,
            command: true,
            ..Modifiers::NONE
        };

        /// The five chords and their bytes (common macOS convention; Rex lists only chords).
        const TABLE: [(Key, Modifiers, &[u8]); 5] = [
            (Key::ArrowLeft, CMD, b"\x01"),
            (Key::ArrowRight, CMD, b"\x05"),
            (Key::Backspace, CMD, b"\x15"),
            (Key::ArrowLeft, Modifiers::ALT, b"\x1bb"),
            (Key::ArrowRight, Modifiers::ALT, b"\x1bf"),
        ];

        fn gpui() -> EditKeys {
            EditKeys::effective(Features::GPUI, &Keymap::default())
        }

        fn typed(
            p: Platform,
            edit: &EditKeys,
            k: Key,
            m: Modifiers,
            app_cursor: bool,
        ) -> TermInput {
            let screen = Screen {
                app_cursor,
                ..screen()
            };
            translate_with(
                p,
                edit,
                &[key(k, m)],
                Modifiers::NONE,
                &screen,
                false,
                false,
                16.0,
            )
        }

        #[test]
        fn the_chords_map_to_their_bytes() {
            for (k, m, want) in TABLE {
                assert_eq!(mac_text_edit(k, m), Some(want), "{k:?} {m:?}");
            }
            // Other modifiers, other keys: not text-editing keys.
            let cmd_shift = Modifiers { shift: true, ..CMD };
            let cmd_alt = Modifiers { alt: true, ..CMD };
            assert_eq!(mac_text_edit(Key::ArrowLeft, cmd_shift), None);
            assert_eq!(mac_text_edit(Key::ArrowLeft, cmd_alt), None);
            assert_eq!(mac_text_edit(Key::ArrowLeft, Modifiers::CTRL), None);
            assert_eq!(mac_text_edit(Key::ArrowLeft, Modifiers::NONE), None);
            assert_eq!(mac_text_edit(Key::ArrowUp, CMD), None);
            assert_eq!(mac_text_edit(Key::Backspace, Modifiers::ALT), None);
            assert_eq!(mac_text_edit(Key::Backspace, Modifiers::NONE), None);
        }

        #[test]
        fn each_chord_types_its_bytes_in_either_cursor_mode() {
            let edit = gpui();
            for (k, m, want) in TABLE {
                for app_cursor in [false, true] {
                    let out = typed(Platform::Mac, &edit, k, m, app_cursor);
                    assert_eq!(out.bytes, want, "{k:?} {m:?} app_cursor={app_cursor}");
                    assert!(!out.quit && !out.copy);
                }
            }
        }

        #[test]
        fn option_backspace_and_other_keys_are_unchanged() {
            let edit = gpui();
            let alt_bs = typed(Platform::Mac, &edit, Key::Backspace, Modifiers::ALT, false);
            assert_eq!(alt_bs.bytes, b"\x1b\x7f");
            let alt_bs = typed(Platform::Mac, &edit, Key::Backspace, Modifiers::ALT, true);
            assert_eq!(alt_bs.bytes, b"\x1b\x7f");
            assert_eq!(
                typed(Platform::Mac, &edit, Key::ArrowLeft, Modifiers::NONE, false).bytes,
                b"\x1b[D"
            );
            assert_eq!(
                typed(Platform::Mac, &edit, Key::ArrowLeft, Modifiers::NONE, true).bytes,
                b"\x1bOD"
            );
            // ⌥↑ keeps today's encoding; ⇧⌘← and ⌘K stay app chords; ⌘Q still quits.
            assert_eq!(
                typed(Platform::Mac, &edit, Key::ArrowUp, Modifiers::ALT, false).bytes,
                b"\x1b[A"
            );
            let cmd_shift = Modifiers { shift: true, ..CMD };
            assert!(
                typed(Platform::Mac, &edit, Key::ArrowLeft, cmd_shift, false)
                    .bytes
                    .is_empty()
            );
            assert!(typed(Platform::Mac, &edit, Key::K, CMD, false)
                .bytes
                .is_empty());
            assert!(typed(Platform::Mac, &edit, Key::Q, CMD, false).quit);
        }

        #[test]
        fn with_the_flag_off_nothing_changes() {
            let off = EditKeys::effective(Features::NONE, &Keymap::default());
            assert_eq!(off, EditKeys::NONE);
            for edit in [&off, &EditKeys::NONE] {
                for app_cursor in [false, true] {
                    for k in [Key::ArrowLeft, Key::ArrowRight, Key::Backspace] {
                        let out = typed(Platform::Mac, edit, k, CMD, app_cursor);
                        assert!(out.bytes.is_empty(), "⌘{k:?} is dropped as before");
                    }
                }
                // ⌥← / ⌥→ lose their Alt, as before.
                let left = typed(Platform::Mac, edit, Key::ArrowLeft, Modifiers::ALT, false);
                assert_eq!(left.bytes, b"\x1b[D");
                let right = typed(Platform::Mac, edit, Key::ArrowRight, Modifiers::ALT, false);
                assert_eq!(right.bytes, b"\x1b[C");
            }
            // `translate` is the flag-off path (the egui app).
            let cmd_left = [key(Key::ArrowLeft, CMD)];
            assert!(bytes(&cmd_left).is_empty());
            assert_eq!(bytes(&[key(Key::ArrowLeft, Modifiers::ALT)]), b"\x1b[D");
        }

        #[test]
        fn windows_never_uses_them() {
            let edit = gpui();
            let alt_left = typed(W, &edit, Key::ArrowLeft, Modifiers::ALT, false);
            assert_eq!(alt_left.bytes, b"\x1b[D");
        }

        /// No default command takes a text-editing chord (⌥⌘←/→ are the group keys, a
        /// different chord), so the gpui set has all five.
        #[test]
        fn no_default_command_takes_a_text_edit_chord() {
            let km = Keymap::default();
            for (k, m, _) in TABLE {
                assert_eq!(km.command_on((k, m)), None, "{k:?} {m:?}");
            }
            assert_eq!(gpui().len(), TABLE.len());
        }

        /// A chord bound to a command in keybindings.json stays the command's: the terminal
        /// leaves it alone (the command's action takes it first in gpui).
        #[test]
        fn a_user_bound_chord_wins() {
            let km = Keymap::from_json(
                r#"[{ "command": "split_right", "keys": "cmd-left" },
                    { "command": "focus_next_pane", "keys": "alt-right" },
                    { "command": "close_pane", "keys": "cmd-backspace" }]"#,
            );
            assert!(km.warnings().is_empty(), "{:?}", km.warnings());
            assert_eq!(
                km.command_on((Key::ArrowLeft, CMD)),
                Some(Command::SplitRight)
            );
            let edit = EditKeys::effective(Features::GPUI, &km);
            assert_eq!(edit.len(), 2);
            // Bound: dropped (⌘) or encoded as before (⌥), never the text-edit bytes.
            let out = typed(Platform::Mac, &edit, Key::ArrowLeft, CMD, false);
            assert!(out.bytes.is_empty());
            let out = typed(Platform::Mac, &edit, Key::Backspace, CMD, false);
            assert!(out.bytes.is_empty());
            let out = typed(Platform::Mac, &edit, Key::ArrowRight, Modifiers::ALT, false);
            assert_eq!(out.bytes, b"\x1b[C");
            // Free: still typed.
            let out = typed(Platform::Mac, &edit, Key::ArrowRight, CMD, false);
            assert_eq!(out.bytes, b"\x05");
            let out = typed(Platform::Mac, &edit, Key::ArrowLeft, Modifiers::ALT, false);
            assert_eq!(out.bytes, b"\x1bb");
            // A default chord moved away frees nothing it did not hold; unbinding a command
            // that never held one changes nothing.
            let km = Keymap::from_json(r#"[{ "command": "split_right", "keys": null }]"#);
            assert_eq!(EditKeys::effective(Features::GPUI, &km), gpui());
        }
    }
}

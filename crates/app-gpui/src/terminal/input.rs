//! gpui keyboard events → core's `InputEvent`s, for `core::terminal::input::translate`.
//!
//! The split with the input method: a key-down gives only its `Key` press here. Printable text,
//! Option-composed characters (Option types text on macOS, as in egui) and everything an input
//! method composes arrive through the input handler (`ime.rs`) as `Text` / `Ime` events. A
//! frame's events go through `translate` together, so the bytes are egui's.
//!
//! The clipboard: ⌘C / ⌘V are the `Copy` / `Paste` actions in the `Terminal` context, which the
//! view turns into `InputEvent::Copy` / `InputEvent::Paste(text)` (`clipboard_action`).

use gpui::{App, KeyBinding, KeyDownEvent, Keystroke};
use twenty2nd_core::input::{InputEvent, Key, Modifiers};
use twenty2nd_core::terminal::copy_mode::CopyKey;

use crate::keymap::{Copy, Paste, TERMINAL};

/// gpui's modifiers as core's (macOS: `command` is Cmd, as egui reports it).
pub fn modifiers(m: &gpui::Modifiers) -> Modifiers {
    Modifiers {
        alt: m.alt,
        ctrl: m.control,
        shift: m.shift,
        mac_cmd: m.platform,
        command: m.platform,
    }
}

/// The core key for gpui's key name (`Keystroke::key`: `"enter"`, `"left"`, `"a"`, `"["`).
/// Letters are lower case in gpui; a shifted symbol may come as its own character.
pub fn key(name: &str) -> Option<Key> {
    use Key as K;
    let k = match name {
        "down" => K::ArrowDown,
        "left" => K::ArrowLeft,
        "right" => K::ArrowRight,
        "up" => K::ArrowUp,
        "escape" => K::Escape,
        "tab" => K::Tab,
        "backspace" => K::Backspace,
        "enter" => K::Enter,
        "space" | " " => K::Space,
        "insert" => K::Insert,
        "delete" => K::Delete,
        "home" => K::Home,
        "end" => K::End,
        "pageup" => K::PageUp,
        "pagedown" => K::PageDown,
        ":" => K::Colon,
        "," => K::Comma,
        "\\" => K::Backslash,
        "/" => K::Slash,
        "|" => K::Pipe,
        "?" => K::Questionmark,
        "!" => K::Exclamationmark,
        "[" => K::OpenBracket,
        "]" => K::CloseBracket,
        "{" => K::OpenCurlyBracket,
        "}" => K::CloseCurlyBracket,
        "`" => K::Backtick,
        "-" => K::Minus,
        "." => K::Period,
        "+" => K::Plus,
        "=" => K::Equals,
        ";" => K::Semicolon,
        "'" => K::Quote,
        _ => return single_or_function(name),
    };
    Some(k)
}

/// Letters, digits and F-keys: matched by core's names ("A", "1", "F3").
fn single_or_function(name: &str) -> Option<Key> {
    let upper = name.to_ascii_uppercase();
    let is_f =
        upper.len() > 1 && upper.starts_with('F') && upper[1..].chars().all(|c| c.is_ascii_digit());
    let single = upper.len() == 1 && upper.chars().all(|c| c.is_ascii_alphanumeric());
    if !(is_f || single) {
        return None;
    }
    Key::ALL.iter().copied().find(|k| k.name() == upper)
}

/// The key press of `ev`, as core sees it (none for a key core has no name for). Its text, if
/// any, comes from the input handler.
pub fn key_events(ev: &KeyDownEvent) -> Vec<InputEvent> {
    let ks = &ev.keystroke;
    key(&ks.key)
        .map(|key| InputEvent::Key {
            key,
            pressed: true,
            modifiers: modifiers(&ks.modifiers),
        })
        .into_iter()
        .collect()
}

/// The copy-mode key a key press stands for (F3): the typed character with Shift applied
/// (`G`, `$`, `?`), Control with a letter, Esc, Enter and the arrows. `None` for ⌘ chords (the
/// app's) and keys copy mode has no use for; the view swallows those too, so none reaches the
/// session.
pub fn copy_key(ks: &Keystroke) -> Option<CopyKey> {
    let m = &ks.modifiers;
    if m.platform || m.function {
        return None;
    }
    let named = match ks.key.as_str() {
        "escape" => Some(CopyKey::Escape),
        "enter" => Some(CopyKey::Enter),
        "left" => Some(CopyKey::Left),
        "right" => Some(CopyKey::Right),
        "up" => Some(CopyKey::Up),
        "down" => Some(CopyKey::Down),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    let single = |s: &str| {
        let mut chars = s.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        }
    };
    if m.control {
        let c = single(&ks.key)?;
        return c
            .is_ascii_alphabetic()
            .then(|| CopyKey::Ctrl(c.to_ascii_lowercase()));
    }
    let c = match ks.key_char.as_deref() {
        Some(text) => single(text)?,
        // No typed text reported: the key, Shift applied to a letter.
        None => {
            let c = single(&ks.key)?;
            if m.shift {
                c.to_ascii_uppercase()
            } else {
                c
            }
        }
    };
    (!c.is_control()).then_some(CopyKey::Char(c))
}

/// ⌘C / ⌘V in a terminal: the clipboard actions. Bound after `keymap::bindings`, so they take
/// precedence over `CopySelection` on the same chord (the view handles both alike).
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-c", Copy, Some(TERMINAL)),
        KeyBinding::new("cmd-v", Paste, Some(TERMINAL)),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::keystroke;

    fn down(s: &str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: gpui::Keystroke::parse_with_os(s, gpui::OperatingSystem::Mac).unwrap(),
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn gpui_names_map_to_core_keys() {
        assert_eq!(key("enter"), Some(Key::Enter));
        assert_eq!(key("a"), Some(Key::A));
        assert_eq!(key("z"), Some(Key::Z));
        assert_eq!(key("7"), Some(Key::Num7));
        assert_eq!(key("f12"), Some(Key::F12));
        assert_eq!(key("["), Some(Key::OpenBracket));
        assert_eq!(key("space"), Some(Key::Space));
        assert_eq!(key("∫"), None);
        assert_eq!(key("ab"), None);
        assert_eq!(key("fx"), None);
        // Every key the keymap names in gpui syntax maps back (the shortcut chords' keys).
        for &k in Key::ALL {
            let name = keystroke((k, Modifiers::NONE));
            if let Some(back) = key(&name) {
                assert_eq!(back, k, "{name}");
            }
        }
        for k in [
            Key::ArrowUp,
            Key::PageDown,
            Key::Backtick,
            Key::F35,
            Key::Num0,
        ] {
            assert_eq!(key(&keystroke((k, Modifiers::NONE))), Some(k));
        }
    }

    #[test]
    fn modifiers_map_like_egui_on_mac() {
        let m = modifiers(&gpui::Modifiers {
            platform: true,
            shift: true,
            ..Default::default()
        });
        assert_eq!(
            m,
            Modifiers {
                shift: true,
                mac_cmd: true,
                command: true,
                ..Modifiers::NONE
            }
        );
        let m = modifiers(&gpui::Modifiers {
            control: true,
            alt: true,
            ..Default::default()
        });
        assert_eq!(m, Modifiers::CTRL | Modifiers::ALT);
    }

    #[test]
    fn copy_keys_from_key_presses() {
        let k =
            |s: &str| copy_key(&Keystroke::parse_with_os(s, gpui::OperatingSystem::Mac).unwrap());
        assert_eq!(k("j"), Some(CopyKey::Char('j')));
        assert_eq!(k("shift-g"), Some(CopyKey::Char('G')));
        assert_eq!(k("G"), Some(CopyKey::Char('G')));
        assert_eq!(k("$"), Some(CopyKey::Char('$')));
        assert_eq!(k("shift-4->$"), Some(CopyKey::Char('$')));
        assert_eq!(k("shift-/->?"), Some(CopyKey::Char('?')));
        assert_eq!(k("ctrl-u"), Some(CopyKey::Ctrl('u')));
        assert_eq!(k("ctrl-d"), Some(CopyKey::Ctrl('d')));
        assert_eq!(k("escape"), Some(CopyKey::Escape));
        assert_eq!(k("enter"), Some(CopyKey::Enter));
        assert_eq!(k("up"), Some(CopyKey::Up));
        assert_eq!(k("left"), Some(CopyKey::Left));
        // The app's chords and keys without a character are not copy keys.
        assert_eq!(k("cmd-c"), None);
        assert_eq!(k("cmd-shift-x"), None);
        assert_eq!(k("ctrl-["), None);
        assert_eq!(k("f5"), None);
        assert_eq!(k("tab"), None);
    }

    #[test]
    fn key_events_give_the_press_only() {
        assert_eq!(
            key_events(&down("ctrl-c")),
            vec![InputEvent::Key {
                key: Key::C,
                pressed: true,
                modifiers: Modifiers::CTRL,
            }]
        );
        assert_eq!(key_events(&down("shift-enter")).len(), 1);
        // A key core has no name for gives nothing (its text comes from the input handler).
        assert!(key_events(&down("∫")).is_empty());
    }
}

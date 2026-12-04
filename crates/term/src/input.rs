//! Key, text and paste encoding into PTY bytes. egui-free: the app maps UI events onto these types.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Backspace,
    Tab,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Delete,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// Encode a key press. `app_cursor` is DECCKM (arrows and Home/End use `ESC O x`).
pub fn encode_key(key: Key, mods: Mods, app_cursor: bool) -> Vec<u8> {
    let cursor = |final_byte: u8| -> Vec<u8> {
        let intro = if app_cursor { b'O' } else { b'[' };
        vec![0x1b, intro, final_byte]
    };
    let mut out = match key {
        Key::Char(c) => {
            if mods.ctrl {
                if let Some(b) = ctrl_byte(c) {
                    return with_alt(vec![b], mods.alt);
                }
            }
            let mut buf = [0u8; 4];
            c.encode_utf8(&mut buf).as_bytes().to_vec()
        }
        // Shift+Enter is sent like Alt+Enter (ESC CR), which line editors such as Claude Code
        // read as "insert a newline" instead of "submit".
        Key::Enter if mods.shift => b"\x1b\r".to_vec(),
        Key::Enter => b"\r".to_vec(),
        Key::Backspace => b"\x7f".to_vec(),
        Key::Tab if mods.shift => b"\x1b[Z".to_vec(),
        Key::Tab => b"\t".to_vec(),
        Key::Escape => b"\x1b".to_vec(),
        Key::Up => cursor(b'A'),
        Key::Down => cursor(b'B'),
        Key::Right => cursor(b'C'),
        Key::Left => cursor(b'D'),
        Key::Home => cursor(b'H'),
        Key::End => cursor(b'F'),
        Key::PageUp => b"\x1b[5~".to_vec(),
        Key::PageDown => b"\x1b[6~".to_vec(),
        Key::Delete => b"\x1b[3~".to_vec(),
    };
    // Alt on a plain byte key is an ESC prefix; escape sequences are left as they are.
    if mods.alt && !out.starts_with(b"\x1b") {
        out = with_alt(out, true);
    }
    out
}

fn with_alt(mut bytes: Vec<u8>, alt: bool) -> Vec<u8> {
    if alt {
        bytes.insert(0, 0x1b);
    }
    bytes
}

fn ctrl_byte(c: char) -> Option<u8> {
    match c {
        'a'..='z' => Some(c as u8 - b'a' + 1),
        'A'..='Z' => Some(c as u8 - b'A' + 1),
        '@' | ' ' => Some(0),
        '[' => Some(0x1b),
        '\\' => Some(0x1c),
        ']' => Some(0x1d),
        '^' => Some(0x1e),
        '_' => Some(0x1f),
        _ => None,
    }
}

/// Committed text (typing, IME commit) goes to the PTY verbatim, once.
pub fn encode_text(text: &str) -> Vec<u8> {
    text.as_bytes().to_vec()
}

/// Paste: wrapped in bracketed-paste markers when the program asked for it,
/// otherwise newlines become CR like typed Enter. Inside the markers the text is kept
/// as it is, except that with `fold_crlf` (Windows, where the clipboard holds CRLF) each
/// CRLF becomes one CR (as unbracketed); a lone LF or CR is always kept. macOS passes
/// `false`, so its bytes are unchanged.
///
/// C0 controls and DEL (except tab, LF, CR) are always stripped, so pasted text
/// cannot contain the end marker, signal characters (Ctrl+C/D/Z) or any other
/// control sequence.
pub fn encode_paste(text: &str, bracketed: bool, fold_crlf: bool) -> Vec<u8> {
    let text: String = text
        .chars()
        .filter(|&c| !(c < ' ' || c == '\x7f') || matches!(c, '\t' | '\n' | '\r'))
        .collect();
    if bracketed {
        let mut out = b"\x1b[200~".to_vec();
        if fold_crlf {
            out.extend_from_slice(text.replace("\r\n", "\r").as_bytes());
        } else {
            out.extend_from_slice(text.as_bytes());
        }
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods {
        ctrl: false,
        alt: false,
        shift: false,
    };

    #[test]
    fn enter_is_cr() {
        assert_eq!(encode_key(Key::Enter, NONE, false), b"\r");
    }

    #[test]
    fn shift_enter_is_esc_cr() {
        let shift = Mods {
            shift: true,
            ..NONE
        };
        let alt = Mods { alt: true, ..NONE };
        assert_eq!(encode_key(Key::Enter, shift, false), b"\x1b\r");
        assert_eq!(encode_key(Key::Enter, alt, false), b"\x1b\r");
    }

    #[test]
    fn backspace_is_del() {
        assert_eq!(encode_key(Key::Backspace, NONE, false), b"\x7f");
    }

    #[test]
    fn ctrl_c() {
        let m = Mods { ctrl: true, ..NONE };
        assert_eq!(encode_key(Key::Char('c'), m, false), b"\x03");
    }

    #[test]
    fn alt_is_esc_prefix() {
        let m = Mods { alt: true, ..NONE };
        assert_eq!(encode_key(Key::Char('b'), m, false), b"\x1bb");
    }

    #[test]
    fn arrows_respect_app_cursor_mode() {
        assert_eq!(encode_key(Key::Up, NONE, false), b"\x1b[A");
        assert_eq!(encode_key(Key::Up, NONE, true), b"\x1bOA");
    }

    #[test]
    fn shift_tab() {
        let m = Mods {
            shift: true,
            ..NONE
        };
        assert_eq!(encode_key(Key::Tab, m, false), b"\x1b[Z");
    }

    #[test]
    fn ime_commit_emits_text_once() {
        assert_eq!(encode_text("ệ"), "ệ".as_bytes());
    }

    #[test]
    fn bracketed_paste_strips_end_marker() {
        for fold in [false, true] {
            assert_eq!(
                encode_paste("a\x1b[201~rm x\r", true, fold),
                b"\x1b[200~a[201~rm x\r\x1b[201~"
            );
        }
    }

    #[test]
    fn paste_strips_escape_unbracketed() {
        for fold in [false, true] {
            assert_eq!(encode_paste("a\x1bb", false, fold), b"ab");
        }
    }

    #[test]
    fn paste_strips_control_chars() {
        for fold in [false, true] {
            assert_eq!(encode_paste("a\u{3}b\u{4}c\td", false, fold), b"abc\td");
            assert_eq!(
                encode_paste("a\u{3}b\u{4}c\td", true, fold),
                b"\x1b[200~abc\td\x1b[201~"
            );
        }
    }

    #[test]
    fn windows_bracketed_paste_folds_crlf_to_cr_and_keeps_lf() {
        // CRLF is one line break (as unbracketed), a lone CR stays CR, and LF is unchanged.
        assert_eq!(
            encode_paste("a\r\nb\rc\nd", true, true),
            b"\x1b[200~a\rb\rc\nd\x1b[201~"
        );
        assert_eq!(encode_paste("a\r\nb\rc", false, true), b"a\rb\rc");
    }

    #[test]
    fn mac_bracketed_paste_keeps_crlf_bytes() {
        // macOS: the m4 bytes, CRLF from the clipboard included.
        assert_eq!(
            encode_paste("a\r\nb\rc\nd", true, false),
            b"\x1b[200~a\r\nb\rc\nd\x1b[201~"
        );
        assert_eq!(encode_paste("a\r\nb\rc", false, false), b"a\rb\rc");
    }

    #[test]
    fn bracketed_paste() {
        for fold in [false, true] {
            assert_eq!(encode_paste("a\nb", true, fold), b"\x1b[200~a\nb\x1b[201~");
            assert_eq!(encode_paste("a\nb", false, fold), b"a\rb");
        }
    }
}

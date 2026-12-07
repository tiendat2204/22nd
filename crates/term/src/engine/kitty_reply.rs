//! Keeps the kitty keyboard protocol unannounced on Ghostty, as on alacritty.
//!
//! alacritty_terminal runs with `kitty_keyboard` off (its default), so it never answers the
//! protocol's query `CSI ? u`. libghostty-vt implements the protocol with no option to turn it
//! off, and answers `CSI ? <flags> u`. A program that sees that answer may switch on kitty key
//! encoding, which our key encoder (`input.rs`) does not speak. So the Ghostty engine drops that
//! answer from what it writes back (`on_write_pty`); programs then fall back to legacy keys, as
//! on alacritty.

use std::borrow::Cow;

/// `bytes` (one write-back from the engine) without any complete `ESC [ ? <digits> u`
/// sequence: the kitty keyboard flags report. Everything else passes through unchanged, in
/// order. A report cut across two writes is not recognised and passes through.
pub(crate) fn drop_kitty_keyboard_reports(bytes: &[u8]) -> Cow<'_, [u8]> {
    let mut out: Option<Vec<u8>> = None;
    // Bytes before `kept` are already in `out` or dropped.
    let mut kept = 0;
    let mut i = 0;
    while let Some(at) = bytes[i..].iter().position(|&b| b == 0x1b) {
        let start = i + at;
        match report_len(&bytes[start..]) {
            Some(len) => {
                out.get_or_insert_with(|| Vec::with_capacity(bytes.len()))
                    .extend_from_slice(&bytes[kept..start]);
                kept = start + len;
                i = kept;
            }
            None => i = start + 1,
        }
    }
    match out {
        None => Cow::Borrowed(bytes),
        Some(mut out) => {
            out.extend_from_slice(&bytes[kept..]);
            Cow::Owned(out)
        }
    }
}

/// The length of the flags report at the start of `b`, if one starts there.
fn report_len(b: &[u8]) -> Option<usize> {
    let rest = b.strip_prefix(b"\x1b[?")?;
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    (digits > 0 && rest.get(digits) == Some(&b'u')).then_some(3 + digits + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(b: &[u8]) -> Vec<u8> {
        drop_kitty_keyboard_reports(b).into_owned()
    }

    #[test]
    fn drops_whole_reports() {
        for r in [&b"\x1b[?0u"[..], b"\x1b[?1u", b"\x1b[?31u", b"\x1b[?0001u"] {
            assert_eq!(kept(r), b"", "{}", r.escape_ascii());
        }
        assert_eq!(kept(b"\x1b[?0u\x1b[?15u"), b"");
    }

    #[test]
    fn keeps_what_surrounds_a_report() {
        assert_eq!(
            kept(b"\x1b[?6c\x1b[?0u\x1b[0n"),
            b"\x1b[?6c\x1b[0n".to_vec()
        );
        assert_eq!(kept(b"a\x1b[?3ub\x1b[?0u"), b"ab".to_vec());
        assert_eq!(kept(b"\x1b\x1b[?0u\x1b"), b"\x1b\x1b".to_vec());
    }

    #[test]
    fn lookalikes_pass_through_untouched() {
        for r in [
            &b"\x1b[?6c"[..],     // DA1
            b"\x1b[5u",           // no '?'
            b"\x1b[?u",           // no digits (the query, not a report)
            b"\x1b[?2026;2$y",    // DECRQM
            b"\x1b[?1;2u",        // a parameter list
            b"\x1b[?0",           // cut short (end of this write)
            b"\x1b[?0U",          // other final byte
            b"\x1bP>|22nd\x1b\\", // XTVERSION
            b"\x1b]11;rgb:1111/2222/3333\x07",
            b"[?0u", // no ESC
            b"",
        ] {
            assert!(
                matches!(drop_kitty_keyboard_reports(r), Cow::Borrowed(_)),
                "{}",
                r.escape_ascii()
            );
        }
    }
}

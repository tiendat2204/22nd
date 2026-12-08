//! Finds DEC private mode sequences (`CSI ? … h|l`) in a byte stream cut into arbitrary writes.
//! - [`SyncStart`]: where a synchronized update starts (mode 2026 set). The Ghostty engine
//!   splits a write there, so it can keep the screen as it was just before the hold
//!   (libghostty-vt parses held output at once).
//! - [`AltSwitch`]: each alternate-screen switch (mode 47, 1047 or 1049, set or reset). Both
//!   engines parse its final byte as a piece of its own, so the rows-scrolled count sees the
//!   switch wherever a write ends: rows pushed on the primary screen right before or after it
//!   are counted, and entering records the primary history (alacritty's `count_scrolled`,
//!   Ghostty's `history.rs`).
//!
//! Pure Rust, built on every target so its tests run everywhere.

/// Parameter values above this are only "none of the modes" (saturating keeps the state small).
const PARAM_CAP: u32 = 100_000;

/// Finds the final byte of each sequence that sets mode 2026; state kept between writes.
// Only the Ghostty engine uses it.
#[cfg_attr(not(all(feature = "ghostty", target_os = "macos")), allow(dead_code))]
#[derive(Debug)]
pub(crate) struct SyncStart(ModeScan);

impl Default for SyncStart {
    fn default() -> SyncStart {
        SyncStart(ModeScan::new(&[2026], false))
    }
}

#[cfg_attr(not(all(feature = "ghostty", target_os = "macos")), allow(dead_code))]
impl SyncStart {
    /// Scan `bytes` up to and including the final byte of the first sequence that sets mode
    /// 2026, and return that byte's index; `None` when there is none (all of `bytes` scanned).
    /// The sequence may have begun in an earlier write.
    pub(crate) fn find(&mut self, bytes: &[u8]) -> Option<usize> {
        self.0.find(bytes)
    }
}

/// Finds the final byte of each alternate-screen switch; state kept between writes.
#[derive(Debug)]
pub(crate) struct AltSwitch(ModeScan);

impl Default for AltSwitch {
    fn default() -> AltSwitch {
        AltSwitch(ModeScan::new(&[47, 1047, 1049], true))
    }
}

impl AltSwitch {
    /// As [`SyncStart::find`], for a sequence that sets or resets mode 47, 1047 or 1049.
    pub(crate) fn find(&mut self, bytes: &[u8]) -> Option<usize> {
        self.0.find(bytes)
    }
}

/// Scanner state and what it looks for.
#[derive(Debug)]
struct ModeScan {
    state: State,
    /// The modes looked for.
    modes: &'static [u32],
    /// Resets (`l`) count too, not only sets (`h`).
    resets: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    #[default]
    Ground,
    Esc,
    Csi(Csi),
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
struct Csi {
    /// Parameter bytes seen so far (the private marker counts).
    len: u32,
    /// Started with `?` (DEC private).
    private: bool,
    /// The parameter being read, and whether it has digits.
    param: u32,
    digits: bool,
    /// An earlier parameter was one of the modes.
    found: bool,
    /// Something that rules out a plain DECSET (another marker, subparameters, intermediates).
    other: bool,
}

impl ModeScan {
    fn new(modes: &'static [u32], resets: bool) -> ModeScan {
        ModeScan {
            state: State::Ground,
            modes,
            resets,
        }
    }

    /// Scan `bytes` up to and including the final byte of the first sequence looked for, and
    /// return that byte's index; `None` when there is none (all of `bytes` scanned). Follows
    /// the parser only as far as needed: C0 controls inside a CSI do not end it, CAN/SUB
    /// cancel it, ESC restarts.
    fn find(&mut self, bytes: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < bytes.len() {
            if self.state == State::Ground {
                i += bytes[i..].iter().position(|&b| b == 0x1b)?;
            }
            let b = bytes[i];
            let (next, hit) = self.step(b);
            self.state = next;
            if hit {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn is_mode(&self, c: &Csi) -> bool {
        c.digits && self.modes.contains(&c.param)
    }

    /// One byte: the next state, and whether `b` ended a sequence looked for.
    fn step(&self, b: u8) -> (State, bool) {
        match (self.state, b) {
            (_, 0x1b) => (State::Esc, false),
            (_, 0x18 | 0x1a) => (State::Ground, false),
            (State::Esc, b'[') => (State::Csi(Csi::default()), false),
            (State::Csi(mut c), 0x30..=0x3f) => {
                match b {
                    b'?' if c.len == 0 => c.private = true,
                    b'0'..=b'9' => {
                        c.param = (c.param * 10 + u32::from(b - b'0')).min(PARAM_CAP);
                        c.digits = true;
                    }
                    b';' => {
                        c.found |= self.is_mode(&c);
                        c.param = 0;
                        c.digits = false;
                    }
                    // `:` subparameters, `<=>` markers, or `?` later on.
                    _ => c.other = true,
                }
                c.len = c.len.saturating_add(1);
                (State::Csi(c), false)
            }
            (State::Csi(mut c), 0x20..=0x2f) => {
                c.other = true;
                (State::Csi(c), false)
            }
            (State::Csi(c), 0x40..=0x7e) => {
                let last = b == b'h' || (self.resets && b == b'l');
                let hit = last && c.private && !c.other && (c.found || self.is_mode(&c));
                (State::Ground, hit)
            }
            // Other C0 controls, DEL and high bytes inside a CSI leave it running.
            (state @ State::Csi(_), _) => (state, false),
            _ => (State::Ground, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every hit's index when `chunks` are fed in order, as (chunk, index).
    fn hits(chunks: &[&[u8]]) -> Vec<(usize, usize)> {
        let mut s = SyncStart::default();
        let mut out = Vec::new();
        for (n, chunk) in chunks.iter().enumerate() {
            let mut base = 0;
            while let Some(i) = s.find(&chunk[base..]) {
                out.push((n, base + i));
                base += i + 1;
            }
        }
        out
    }

    #[test]
    fn finds_the_final_byte_of_a_2026_set() {
        assert_eq!(hits(&[b"ab\x1b[?2026hcd"]), [(0, 9)]);
        assert_eq!(
            hits(&[b"\x1b[?2026h\x1b[?2026l\x1b[?2026h"]),
            [(0, 7), (0, 23)]
        );
        // Several modes at once, 2026 first, last or in the middle.
        assert_eq!(hits(&[b"\x1b[?2026;25h"]), [(0, 10)]);
        assert_eq!(hits(&[b"\x1b[?25;2026h"]), [(0, 10)]);
        assert_eq!(hits(&[b"\x1b[?1;2026;1049h"]), [(0, 14)]);
        // A C0 control inside the CSI does not end it.
        assert_eq!(hits(&[b"\x1b[?20\n26h"]), [(0, 8)]);
    }

    #[test]
    fn finds_it_across_writes() {
        assert_eq!(hits(&[b"x\x1b", b"[?20", b"26", b"h!"]), [(3, 0)]);
        assert_eq!(hits(&[b"\x1b[?2026", b"h"]), [(1, 0)]);
        assert_eq!(hits(&[b"\x1b[?202", b"6;7hz"]), [(1, 3)]);
    }

    #[test]
    fn ignores_everything_else() {
        for bytes in [
            &b"\x1b[?2026l"[..], // reset
            b"\x1b[2026h",       // ANSI mode, not DEC
            b"\x1b[?20261h",
            b"\x1b[?202h",
            b"\x1b[?12026h",
            b"\x1b[>2026h",
            b"\x1b[?2026:1h",
            b"\x1b[?2026$h",    // intermediate
            b"\x1b[??2026h",    // second marker
            b"\x1b[?20\x1826h", // CAN cancels
            b"\x1b[?20\x1b[26h",
            b"\x1b?2026h",
            b"?2026h",
        ] {
            let found = hits(&[bytes]);
            assert!(found.is_empty(), "{bytes:?}: {found:?}");
        }
        // An ESC inside an OSC string ends it (as in the parser), so what follows counts.
        assert_eq!(hits(&[b"\x1b]2;t\x1b[?2026h"]), [(0, 12)]);
        // A huge parameter saturates instead of overflowing, and is not 2026.
        assert!(hits(&[b"\x1b[?99999999999999999999h"]).is_empty());
    }

    /// Every alternate-screen switch's final byte when `chunks` are fed in order.
    fn switches(chunks: &[&[u8]]) -> Vec<(usize, usize)> {
        let mut s = AltSwitch::default();
        let mut out = Vec::new();
        for (n, chunk) in chunks.iter().enumerate() {
            let mut base = 0;
            while let Some(i) = s.find(&chunk[base..]) {
                out.push((n, base + i));
                base += i + 1;
            }
        }
        out
    }

    #[test]
    fn finds_alt_screen_switches_only() {
        assert_eq!(
            switches(&[b"ab\x1b[?1049hcd\x1b[?25lef\x1b[?1;47l\x1b[?1047h"]),
            [(0, 9), (0, 27), (0, 35)]
        );
        assert_eq!(switches(&[b"\x1b[?1049h\x1b[?1049h"]), [(0, 7), (0, 15)]);
        for bytes in [
            &b"\x1b[?2026h"[..],
            b"\x1b[1049h",
            b"\x1b[?10490h",
            b"\x1b[?1049:1h",
            b"\x1b[?1049$l",
            b"\x1b[?1049m",
            b"\x1b[?10\x1849h",
            b"\x1b[?1049",
        ] {
            let found = switches(&[bytes]);
            assert!(found.is_empty(), "{bytes:?}: {found:?}");
        }
    }

    #[test]
    fn finds_alt_screen_switches_across_writes() {
        assert_eq!(switches(&[b"\x1b[?104", b"9hvim"]), [(1, 1)]);
        assert_eq!(switches(&[b"x\x1b", b"[", b"?1049", b"l\r\n"]), [(3, 0)]);
        assert_eq!(switches(&[b"\x1b[?2026;10", b"47h"]), [(1, 2)]);
    }
}

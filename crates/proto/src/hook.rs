//! Agent hook reports: the per-session token and the bounded report body carried by
//! `ClientMsg::HookReport`.
//!
//! A hook program (`22nd-daemon hook`) runs without a controlling terminal, so it reports to
//! the daemon over `daemon.sock` instead of writing OSC 7501 to a tty. The daemon issues one
//! random [`HookToken`] per session at spawn and exports it to the session as
//! [`HOOK_TOKEN_ENV`] (hex, [`HookToken::to_hex`]), next to the socket path in
//! [`HOOK_SOCKET_ENV`]. The hook sends the token back with the report; the daemon looks it up
//! with [`HookToken::ct_eq`] to find the session.
//!
//! The token routes a report to its session and dies with it. It is not a same-user security
//! boundary (any same-uid process can already drive the 0600 socket). Still, it is a secret in
//! the logging sense: `Debug` never prints it, there is no `Display`, and it never goes on
//! argv. It is never carried across a takeover.

use std::fmt;

use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

/// Env var carrying the daemon socket path into a session (set only with agent hooks on).
pub const HOOK_SOCKET_ENV: &str = "TWENTY2ND_HOOK_SOCKET";
/// Env var carrying the session's [`HookToken`] as hex (set only with agent hooks on).
pub const HOOK_TOKEN_ENV: &str = "TWENTY2ND_HOOK_TOKEN";

/// Largest report body, in bytes: the whole OSC payload cap (`term::osc::MAX_PAYLOAD`).
pub const MAX_HOOK_REPORT: usize = 4096;

/// Per-session hook token: 16 random bytes, on the wire as 16 raw bytes (no length prefix).
///
/// Equality is constant time ([`HookToken::ct_eq`]); there is deliberately no `Hash`, so a
/// lookup compares against every live token instead of hashing attacker-chosen bytes.
#[derive(Clone, Copy, Eq, Serialize, Deserialize)]
pub struct HookToken([u8; 16]);

impl HookToken {
    pub const LEN: usize = 16;

    /// Wrap bytes the caller drew from a CSPRNG (the daemon uses `arc4random_buf`).
    pub const fn from_bytes(bytes: [u8; 16]) -> HookToken {
        HookToken(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Lowercase hex, 32 chars: the [`HOOK_TOKEN_ENV`] value. Never log it.
    pub fn to_hex(&self) -> String {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut s = String::with_capacity(32);
        for b in self.0 {
            s.push(char::from(DIGITS[usize::from(b >> 4)]));
            s.push(char::from(DIGITS[usize::from(b & 0xf)]));
        }
        s
    }

    /// Parse exactly 32 hex digits (either case). Anything else is `None`.
    pub fn from_hex(s: &str) -> Option<HookToken> {
        let s = s.as_bytes();
        if s.len() != 32 {
            return None;
        }
        let nibble = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        };
        let mut out = [0u8; 16];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = (nibble(s[2 * i])? << 4) | nibble(s[2 * i + 1])?;
        }
        Some(HookToken(out))
    }

    /// Constant-time comparison: the time taken does not depend on where the tokens differ.
    pub fn ct_eq(&self, other: &HookToken) -> bool {
        let mut diff = 0u8;
        for (a, b) in self.0.iter().zip(other.0.iter()) {
            diff |= a ^ b;
        }
        std::hint::black_box(diff) == 0
    }
}

impl PartialEq for HookToken {
    fn eq(&self, other: &Self) -> bool {
        self.ct_eq(other)
    }
}

impl fmt::Debug for HookToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HookToken(<redacted>)")
    }
}

/// The body of an OSC 7501 report (the text after `7501;`, as `term::program::parse_report`
/// takes it), at most [`MAX_HOOK_REPORT`] bytes. Construction and decoding both enforce the
/// cap; on the wire it is a plain postcard string.
#[derive(Clone, PartialEq, Eq)]
pub struct HookReportBody(String);

impl HookReportBody {
    /// `None` when `body` is over [`MAX_HOOK_REPORT`] bytes.
    pub fn new(body: impl Into<String>) -> Option<HookReportBody> {
        let body = body.into();
        (body.len() <= MAX_HOOK_REPORT).then_some(HookReportBody(body))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Prints the length only.
impl fmt::Debug for HookReportBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}

impl Serialize for HookReportBody {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for HookReportBody {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Bounded;

        impl Visitor<'_> for Bounded {
            type Value = HookReportBody;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a string of at most {MAX_HOOK_REPORT} bytes")
            }

            // The length is checked before anything is copied.
            fn visit_str<E: de::Error>(self, v: &str) -> Result<HookReportBody, E> {
                if v.len() > MAX_HOOK_REPORT {
                    return Err(E::invalid_length(v.len(), &self));
                }
                Ok(HookReportBody(v.to_owned()))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<HookReportBody, E> {
                if v.len() > MAX_HOOK_REPORT {
                    return Err(E::invalid_length(v.len(), &self));
                }
                Ok(HookReportBody(v))
            }
        }

        d.deserialize_str(Bounded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips_and_rejects_bad_input() {
        let t = HookToken::from_bytes([
            0x00, 0x01, 0x7f, 0x80, 0xab, 0xcd, 0xef, 0xff, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60,
            0x70, 0x9a,
        ]);
        let hex = t.to_hex();
        assert_eq!(hex, "00017f80abcdefff102030405060709a");
        assert_eq!(HookToken::from_hex(&hex), Some(t));
        assert_eq!(HookToken::from_hex(&hex.to_uppercase()), Some(t));
        assert_eq!(HookToken::from_hex(&hex[..31]), None);
        assert_eq!(HookToken::from_hex(&format!("{hex}0")), None);
        assert_eq!(HookToken::from_hex(&hex.replace('a', "g")), None);
        assert_eq!(HookToken::from_hex(""), None);
        // A multi-byte char must not slice through UTF-8.
        assert_eq!(HookToken::from_hex(&format!("é{}", &hex[..30])), None);
    }

    #[test]
    fn ct_eq_compares_every_byte() {
        let a = HookToken::from_bytes([7; 16]);
        assert!(a.ct_eq(&HookToken::from_bytes([7; 16])));
        for i in 0..16 {
            let mut b = [7u8; 16];
            b[i] ^= 1;
            assert!(!a.ct_eq(&HookToken::from_bytes(b)), "byte {i}");
            assert_ne!(a, HookToken::from_bytes(b));
        }
    }

    #[test]
    fn debug_hides_token_and_body() {
        let t = HookToken::from_bytes([0xab; 16]);
        let s = format!("{t:?} {t:#?}");
        assert!(!s.contains("ab"), "{s}");
        assert!(!s.contains("171"), "{s}");
        let b = HookReportBody::new("state=working").unwrap();
        let s = format!("{b:?}");
        assert!(!s.contains("working"), "{s}");
        assert!(s.contains("13"), "{s}");
    }

    #[test]
    fn body_cap_on_construction() {
        assert!(HookReportBody::new("x".repeat(MAX_HOOK_REPORT)).is_some());
        assert!(HookReportBody::new("x".repeat(MAX_HOOK_REPORT + 1)).is_none());
    }
}

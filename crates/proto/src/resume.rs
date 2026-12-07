//! Program resume (F1): which agent conversation a session runs, so a layout rebuilt after a
//! daemon restart or a reboot can start it again (`claude --resume <id>`, `codex resume <id>`).
//!
//! The id comes from an agent hook's payload (untrusted) and is later typed into a shell, so
//! [`ResumeId`] only ever holds a canonical UUID (`8-4-4-4-12` hex digits): no character a
//! shell treats specially can get through. Every way in checks it: [`ResumeId::parse`], and
//! deserializing (the wire and `layout.json`) goes through the same check.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::AgentKind;

/// A conversation id: a canonical UUID, `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx` with hex
/// digits (either case). Nothing else parses or deserializes.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ResumeId(String);

impl ResumeId {
    /// Length of a canonical UUID.
    pub const LEN: usize = 36;

    /// `Some` only for a canonical UUID.
    pub fn parse(s: &str) -> Option<ResumeId> {
        let ok = s.len() == Self::LEN
            && s.bytes().enumerate().all(|(i, b)| match i {
                8 | 13 | 18 | 23 => b == b'-',
                _ => b.is_ascii_hexdigit(),
            });
        ok.then(|| ResumeId(s.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ResumeId {
    type Error = String;

    fn try_from(s: String) -> Result<ResumeId, String> {
        ResumeId::parse(&s).ok_or_else(|| "not a canonical uuid".to_owned())
    }
}

impl From<ResumeId> for String {
    fn from(id: ResumeId) -> String {
        id.0
    }
}

impl fmt::Debug for ResumeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ResumeId({})", self.0)
    }
}

impl fmt::Display for ResumeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The agent conversation a session runs now: carried by `DaemonMsg::Resume`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ResumeRef {
    pub agent: AgentKind,
    pub id: ResumeId,
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";

    #[test]
    fn only_canonical_uuids_parse() {
        assert_eq!(ResumeId::parse(GOOD).unwrap().as_str(), GOOD);
        assert!(ResumeId::parse(&GOOD.to_uppercase()).is_some());
        for bad in [
            "",
            "3f2a9c1e7b4d4e8a9c0f1a2b3c4d5e6f",
            "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6",
            "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f0",
            "3f2a9c1e-7b4d-4e8a-9c0f_1a2b3c4d5e6f",
            "3f2a9c1g-7b4d-4e8a-9c0f-1a2b3c4d5e6f",
            "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e;f",
            "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c$(id)",
            "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6\n",
            " 3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6",
            "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5é",
            "--dangerously-skip-permissions-xxxx",
        ] {
            assert!(ResumeId::parse(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn deserializing_checks_the_id() {
        let bytes = postcard::to_stdvec(&GOOD.to_owned()).unwrap();
        let ok: ResumeId = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(ok.as_str(), GOOD);
        let bytes = postcard::to_stdvec(&"x; rm -rf ~".to_owned()).unwrap();
        assert!(postcard::from_bytes::<ResumeId>(&bytes).is_err());
        let r = ResumeRef {
            agent: AgentKind::Codex,
            id: ok,
        };
        let bytes = postcard::to_stdvec(&r).unwrap();
        assert_eq!(postcard::from_bytes::<ResumeRef>(&bytes).unwrap(), r);
    }
}

//! OSC 7501 program status: what a program in the terminal says it is doing.
//!
//! Wire format: `https://www.superlogical.com/rex/docs/build/program-status` (implemented from
//! the spec; only key names and the feature reply are taken from it). Everything here comes
//! from untrusted output: reports are parsed strictly and dropped whole when anything is off.
//!
//! The types are the wire scaffold (they cross the daemon socket inside
//! `DaemonMsg::Report` / `DaemonMsg::Notice`); the parser and the record store are filled in
//! by the next step, so `parse_report` refuses everything and `Records` keeps nothing yet.
//!
//! `Debug` of `msg`, `title` and `body` prints byte lengths only: program text may hold
//! anything, so `{:?}` of these types is safe to log.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The fixed answer to the feature query `OSC 7501 ; ?`: the only bytes a report ever makes
/// the terminal write back.
pub const QUERY_REPLY: &[u8] =
    b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";

/// Records kept per terminal; the least recently updated one goes when a new one would exceed
/// it.
pub const MAX_RECORDS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProgramState {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}

/// Why a program is blocked (only with [`ProgramState::Blocked`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BlockKind {
    Permission,
    Question,
    Auth,
}

/// One status record (`id` `None` = the root record). `title` / `msg` are decoded and
/// sanitized.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub id: Option<String>,
    pub state: ProgramState,
    pub kind: Option<BlockKind>,
    /// 0–100.
    pub progress: Option<u8>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
}

/// One parsed `OSC 7501` body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Report {
    /// Replace (or create) the record.
    Set(Record),
    /// `state=clear`: remove the id and its subtree (`None`: every record).
    Clear { id: Option<String> },
    /// `?`: the feature query, answered with [`QUERY_REPLY`].
    Query,
}

/// Why a report was dropped. Never shown to the user or logged with the report's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reject {
    /// The parser is not implemented yet (scaffold).
    Unsupported,
    /// Not a report at all (empty, bad pair syntax).
    Malformed,
    /// No `state` key.
    MissingState,
    UnknownState,
    BadId,
    /// Bad base64, or a control character after decoding.
    BadValue,
    /// A limit of the spec was exceeded.
    TooLong,
}

/// OSC 9;4 progress (ConEmu / Windows Terminal), mapped to the root record until a 7501
/// report arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Progress94 {
    /// `9;4;0`.
    Remove,
    /// `9;4;1;pr`.
    Set(u8),
    /// `9;4;2[;pr]`.
    Error(Option<u8>),
    /// `9;4;3`.
    Indeterminate,
    /// `9;4;4;pr`.
    Paused(u8),
}

/// What the app shows for a terminal: the root record when present, else the most urgent one.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramView {
    pub state: ProgramState,
    pub kind: Option<BlockKind>,
    pub progress: Option<u8>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
}

/// A session's latest program status and working directory, as the daemon sends it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SessionReport {
    pub program: Option<ProgramView>,
    /// Last OSC 7 directory.
    pub cwd: Option<String>,
}

/// A one-shot notification asked for by the program (OSC 9 / OSC 777), sanitized and cut.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermNotice {
    pub title: Option<String>,
    pub body: String,
}

/// The records of one terminal. Scaffold: keeps nothing until the store is implemented.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Records {}

impl Records {
    /// Apply one report; `seq` orders updates (newest wins a tie in [`view`](Self::view)).
    pub fn apply(&mut self, _r: Report, _seq: u64) {}

    /// OSC 133;A: a prompt is back, so live records (idle, working, blocked) end.
    pub fn on_prompt(&mut self) {}

    /// The child exited: as [`on_prompt`](Self::on_prompt).
    pub fn on_exit(&mut self) {}

    /// RIS (`ESC c`): drop every record.
    pub fn reset(&mut self) {}

    /// OSC 9;4, mapped to the root record until any 7501 report was applied.
    pub fn apply_progress94(&mut self, _p: Progress94, _seq: u64) {}

    /// The folded status, `None` when there is nothing to show.
    pub fn view(&self) -> Option<ProgramView> {
        None
    }

    pub fn len(&self) -> usize {
        0
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Parse the body of an `OSC 7501` (the text after `7501;`). Scaffold: refuses everything.
pub fn parse_report(_body: &str) -> Result<Report, Reject> {
    Err(Reject::Unsupported)
}

/// Text from a report or notice, made safe to show: `None` when it holds a control character
/// (C0, C1, DEL). Scaffold: the bidi / invisible stripping comes with the parser.
pub fn sanitize(text: &str) -> Option<String> {
    (!text.chars().any(char::is_control)).then(|| text.to_owned())
}

/// Prints `N bytes` (or `None`) instead of the text.
struct Len<'a>(&'a Option<String>);

impl fmt::Debug for Len<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(s) => write!(f, "Some({} bytes)", s.len()),
            None => f.write_str("None"),
        }
    }
}

impl fmt::Debug for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Record")
            .field("id", &self.id)
            .field("state", &self.state)
            .field("kind", &self.kind)
            .field("progress", &self.progress)
            .field("app", &self.app)
            .field("title", &Len(&self.title))
            .field("msg", &Len(&self.msg))
            .finish()
    }
}

impl fmt::Debug for ProgramView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProgramView")
            .field("state", &self.state)
            .field("kind", &self.kind)
            .field("progress", &self.progress)
            .field("app", &self.app)
            .field("title", &Len(&self.title))
            .field("msg", &Len(&self.msg))
            .finish()
    }
}

impl fmt::Debug for TermNotice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TermNotice")
            .field("title", &Len(&self.title))
            .field("body", &format_args!("{} bytes", self.body.len()))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_is_a_stub_until_implemented() {
        assert_eq!(parse_report("state=working"), Err(Reject::Unsupported));
        assert_eq!(Records::default().view(), None);
    }

    #[test]
    fn debug_prints_lengths_only() {
        let rec = Record {
            id: Some("a".into()),
            state: ProgramState::Blocked,
            kind: Some(BlockKind::Permission),
            progress: None,
            app: Some("claude".into()),
            title: Some("secret-title".into()),
            msg: Some("secret-msg".into()),
        };
        let view = ProgramView {
            state: rec.state,
            kind: rec.kind,
            progress: rec.progress,
            app: rec.app.clone(),
            title: rec.title.clone(),
            msg: rec.msg.clone(),
        };
        let notice = TermNotice {
            title: Some("secret".into()),
            body: "secret body".into(),
        };
        let s = format!(
            "{rec:?} {view:#?} {notice:?} {:?}",
            Report::Set(rec.clone())
        );
        assert!(!s.contains("secret"), "{s}");
        assert!(s.contains("10 bytes"), "{s}");
        assert!(s.contains("claude"), "{s}");
    }

    #[test]
    fn query_reply_is_one_st_terminated_osc() {
        assert!(QUERY_REPLY.starts_with(b"\x1b]7501;?:"));
        assert!(QUERY_REPLY.ends_with(b"\x1b\\"));
        assert_eq!(QUERY_REPLY.iter().filter(|&&b| b == 0x1b).count(), 2);
    }
}

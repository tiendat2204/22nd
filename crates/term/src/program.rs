//! OSC 7501 program status: what a program in the terminal says it is doing.
//!
//! Wire format: `https://www.superlogical.com/rex/docs/build/program-status` (implemented from
//! the spec; only key names and the feature reply are taken from it). Everything here comes
//! from untrusted output: reports are parsed strictly and dropped whole when anything is off.
//!
//! The types cross the daemon socket inside `DaemonMsg::Report` / `DaemonMsg::Notice`.
//! [`parse_report`] turns one OSC body into a [`Report`] (pure, bounded work, no panics on any
//! input); [`Records`] is one terminal's record store and folds it into a [`ProgramView`].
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
    /// Not produced by the parser (kept from the scaffold so the wire enum stays stable).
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

/// The records of one terminal: at most [`MAX_RECORDS`], each stored exactly as its last
/// report said (`app` inheritance is resolved when folding, in [`view`](Self::view)).
///
/// `Serialize` only: the store never crosses the wire inbound (clients get [`ProgramView`]s),
/// so nothing can hand a terminal a store that breaks its own invariants.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Records {
    entries: Vec<Entry>,
    /// Any 7501 report (`Set` or `Clear`) was applied since the last reset: OSC 9;4 is no
    /// longer mapped.
    seen_7501: bool,
    /// Bumped on every update; the smallest `touched` is the least recently updated record.
    clock: u64,
    /// `(seq, touched)` of the newest live root record a prompt or exit dropped. Without a
    /// root, [`view`](Self::view) skips descendant Error records not newer than it: they were
    /// already outranked by that root and must not resurface once it is gone.
    dropped_root: Option<(u64, u64)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Entry {
    rec: Record,
    /// The caller's order, for the tie-break in `view`.
    seq: u64,
    touched: u64,
}

impl Records {
    /// Apply one report; `seq` orders updates (newest wins a tie in [`view`](Self::view)).
    pub fn apply(&mut self, r: Report, seq: u64) {
        match r {
            Report::Set(rec) => {
                self.seen_7501 = true;
                self.upsert(rec, seq);
            }
            Report::Clear { id } => {
                self.seen_7501 = true;
                match id {
                    None => self.entries.clear(),
                    Some(id) => self
                        .entries
                        .retain(|e| !e.rec.id.as_deref().is_some_and(|x| in_subtree(x, &id))),
                }
            }
            Report::Query => {}
        }
    }

    /// OSC 133;A: a prompt is back, so live records (idle, working, blocked) end.
    pub fn on_prompt(&mut self) {
        let live = |e: &Entry| !matches!(e.rec.state, ProgramState::Done | ProgramState::Error);
        if let Some(root) = self.entries.iter().find(|e| e.rec.id.is_none() && live(e)) {
            let stamp = (root.seq, root.touched);
            self.dropped_root = self.dropped_root.max(Some(stamp));
        }
        self.entries.retain(|e| !live(e));
    }

    /// The child exited: as [`on_prompt`](Self::on_prompt).
    pub fn on_exit(&mut self) {
        self.on_prompt();
    }

    /// RIS (`ESC c`): drop every record and map OSC 9;4 again.
    pub fn reset(&mut self) {
        self.entries.clear();
        self.seen_7501 = false;
        self.dropped_root = None;
    }

    /// OSC 9;4, mapped to the root record until any 7501 report was applied.
    pub fn apply_progress94(&mut self, p: Progress94, seq: u64) {
        if self.seen_7501 {
            return;
        }
        let (state, progress) = match p {
            Progress94::Remove => {
                self.entries.retain(|e| e.rec.id.is_some());
                return;
            }
            Progress94::Set(pr) | Progress94::Paused(pr) => {
                (ProgramState::Working, Some(pr.min(100)))
            }
            Progress94::Indeterminate => (ProgramState::Working, None),
            Progress94::Error(_) => (ProgramState::Error, None),
        };
        self.upsert(
            Record {
                id: None,
                state,
                kind: None,
                progress,
                app: None,
                title: None,
                msg: None,
            },
            seq,
        );
    }

    /// The folded status, `None` when there is nothing to show: the root record when present,
    /// else the most urgent one (blocked, error, working, done, idle), the newest on a tie.
    ///
    /// Over a calmer root (S8), a descendant still shows when it needs the user: a blocked one
    /// always, one in error only when it reported after the root did. `on_prompt` / `on_exit`
    /// keep Error records, so an old child error must not outrank a root that has since moved
    /// on (e.g. reported working again). A shown descendant without a title takes the root's.
    /// Without a root, a descendant error not newer than the live root the last prompt / exit
    /// dropped stays hidden, for the same reason (X1a).
    pub fn view(&self) -> Option<ProgramView> {
        let key = |e: &Entry| (urgency(e.rec.state), e.seq, e.touched);
        let root = self.entries.iter().find(|e| e.rec.id.is_none());
        let e = match root {
            Some(root) => self
                .entries
                .iter()
                .filter(|e| e.rec.id.is_some())
                .filter(|e| match e.rec.state {
                    ProgramState::Blocked => true,
                    ProgramState::Error => (e.seq, e.touched) > (root.seq, root.touched),
                    _ => false,
                })
                .filter(|e| urgency(e.rec.state) > urgency(root.rec.state))
                .max_by_key(|e| key(e))
                .unwrap_or(root),
            None => self
                .entries
                .iter()
                .filter(|e| {
                    !(e.rec.id.is_some()
                        && e.rec.state == ProgramState::Error
                        && Some((e.seq, e.touched)) <= self.dropped_root)
                })
                .max_by_key(|e| key(e))?,
        };
        let r = &e.rec;
        Some(ProgramView {
            state: r.state,
            kind: r.kind,
            progress: r.progress,
            app: self.app_for(r.id.as_deref()),
            title: r
                .title
                .clone()
                .or_else(|| root.and_then(|root| root.rec.title.clone())),
            msg: r.msg.clone(),
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Replace the record with this id, or add it, evicting the least recently updated one
    /// when the store is full.
    fn upsert(&mut self, rec: Record, seq: u64) {
        self.clock += 1;
        let touched = self.clock;
        if let Some(e) = self.entries.iter_mut().find(|e| e.rec.id == rec.id) {
            *e = Entry { rec, seq, touched };
            return;
        }
        if self.entries.len() >= MAX_RECORDS {
            if let Some(oldest) = (0..self.entries.len()).min_by_key(|&i| self.entries[i].touched) {
                self.entries.swap_remove(oldest);
            }
        }
        self.entries.push(Entry { rec, seq, touched });
    }

    /// `app` of the record `id`, or of its nearest ancestor that has one (the root last).
    fn app_for(&self, id: Option<&str>) -> Option<String> {
        let find = |id: Option<&str>| {
            self.entries
                .iter()
                .find(|e| e.rec.id.as_deref() == id)
                .and_then(|e| e.rec.app.clone())
        };
        let mut cur = id;
        loop {
            if let Some(app) = find(cur) {
                return Some(app);
            }
            cur = cur?.rsplit_once('/').map(|(parent, _)| parent);
        }
    }
}

/// `id` is `root` or lies beneath it.
fn in_subtree(id: &str, root: &str) -> bool {
    id.strip_prefix(root)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn urgency(s: ProgramState) -> u8 {
    match s {
        ProgramState::Blocked => 4,
        ProgramState::Error => 3,
        ProgramState::Working => 2,
        ProgramState::Done => 1,
        ProgramState::Idle => 0,
    }
}

/// Spec limits (bytes). The whole sequence is capped by the scanner (`osc::MAX_PAYLOAD`);
/// the body cap here only keeps the parser's own work bounded when called directly.
const MAX_BODY: usize = 4096;
const MAX_KEY: usize = 16;
const MAX_MSG_ENCODED: usize = 2732;
const MAX_MSG: usize = 2048;
const MAX_TITLE_ENCODED: usize = 256;
const MAX_TITLE: usize = 192;
const MAX_APP: usize = 32;
const MAX_ID: usize = 128;
const MAX_SEGMENT: usize = 32;
const MAX_DEPTH: usize = 8;

fn is_value_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b',' | b'+' | b'/' | b'=' | b'-')
}

/// The id segment / `app` set `[A-Za-z0-9_.+-]`.
fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-')
}

/// Parse the body of an `OSC 7501` (the text after `7501;`). Every pair is checked before
/// anything is returned; a report breaking any rule comes back as a [`Reject`] and nothing of
/// it is applied.
pub fn parse_report(body: &str) -> Result<Report, Reject> {
    if body.len() > MAX_BODY {
        return Err(Reject::TooLong);
    }
    if body == "?" {
        return Ok(Report::Query);
    }
    // Last repeat wins; only the known keys are kept.
    let (mut state, mut id, mut kind, mut progress) = (None, None, None, None);
    let (mut app, mut title, mut msg) = (None, None, None);
    let mut any_pair = false;
    for pair in body.split(':') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        // Key grammar first: a malformed "key" of any length is just a skipped pair.
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_lowercase()) {
            continue;
        }
        if key.len() > MAX_KEY {
            return Err(Reject::TooLong);
        }
        if !value.bytes().all(is_value_byte) {
            // A bad id must never fall back to the root record (or clear everything).
            if key == "id" {
                return Err(Reject::BadId);
            }
            continue;
        }
        any_pair = true;
        let slot = match key {
            "state" => &mut state,
            "id" => &mut id,
            "kind" => &mut kind,
            "progress" => &mut progress,
            "app" => &mut app,
            "title" => &mut title,
            "msg" => &mut msg,
            _ => continue,
        };
        *slot = Some(value);
    }
    if !any_pair {
        return Err(Reject::Malformed);
    }
    let state = state.ok_or(Reject::MissingState)?;
    let id = id.map(check_id).transpose()?;
    let title = title
        .map(|v| decode_text(v, MAX_TITLE_ENCODED, MAX_TITLE))
        .transpose()?
        .flatten();
    let msg = msg
        .map(|v| decode_text(v, MAX_MSG_ENCODED, MAX_MSG))
        .transpose()?
        .flatten();
    let app = match app {
        Some(a) if a.len() > MAX_APP => return Err(Reject::TooLong),
        Some(a) if !a.is_empty() && a.bytes().all(is_name_byte) => Some(a.to_owned()),
        _ => None,
    };
    let state = match state {
        "idle" => ProgramState::Idle,
        "working" => ProgramState::Working,
        "done" => ProgramState::Done,
        "blocked" => ProgramState::Blocked,
        "error" => ProgramState::Error,
        "clear" => return Ok(Report::Clear { id }),
        _ => return Err(Reject::UnknownState),
    };
    let kind = match (state, kind) {
        (ProgramState::Blocked, Some("permission")) => Some(BlockKind::Permission),
        (ProgramState::Blocked, Some("question")) => Some(BlockKind::Question),
        (ProgramState::Blocked, Some("auth")) => Some(BlockKind::Auth),
        _ => None,
    };
    let progress = match state {
        ProgramState::Working | ProgramState::Blocked => progress.and_then(parse_percent),
        _ => None,
    };
    Ok(Report::Set(Record {
        id,
        state,
        kind,
        progress,
        app,
        title,
        msg,
    }))
}

/// `id := segment ("/" segment)*`, `segment := [A-Za-z0-9_.+-]{1,32}`, ≤ 128 bytes, ≤ 8 deep.
fn check_id(id: &str) -> Result<String, Reject> {
    if id.len() > MAX_ID {
        return Err(Reject::BadId);
    }
    let mut depth = 0;
    for seg in id.split('/') {
        depth += 1;
        if depth > MAX_DEPTH
            || seg.is_empty()
            || seg.len() > MAX_SEGMENT
            || !seg.bytes().all(is_name_byte)
        {
            return Err(Reject::BadId);
        }
    }
    Ok(id.to_owned())
}

/// `0`–`100` in plain digits; anything else is absent.
fn parse_percent(v: &str) -> Option<u8> {
    if v.is_empty() || v.len() > 3 || !v.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    v.parse::<u8>().ok().filter(|&p| p <= 100)
}

/// Base64 (standard alphabet, padding optional) of UTF-8 text, limits checked before and after
/// decoding, then [`sanitize`]d. `Ok(None)` when nothing is left to show.
fn decode_text(v: &str, max_encoded: usize, max_decoded: usize) -> Result<Option<String>, Reject> {
    use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
    use base64::Engine as _;
    const ENGINE: GeneralPurpose = GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    if v.len() > max_encoded {
        return Err(Reject::TooLong);
    }
    let bytes = ENGINE.decode(v).map_err(|_| Reject::BadValue)?;
    if bytes.len() > max_decoded {
        return Err(Reject::TooLong);
    }
    let text = String::from_utf8(bytes).map_err(|_| Reject::BadValue)?;
    let clean = sanitize(&text).ok_or(Reject::BadValue)?;
    Ok((!clean.is_empty()).then_some(clean))
}

/// Text direction overrides and invisible format characters that [`sanitize`] removes.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}' // soft hyphen
            | '\u{034F}' // combining grapheme joiner
            | '\u{061C}'
            | '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}' // Hangul fillers
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}' // interlinear annotation
            | '\u{E0000}'..='\u{E007F}' // tag characters
    )
}

/// Characters refused like controls: C0, C1, DEL, and U+2028 / U+2029, which text layout
/// breaks lines on (a "single line" value could otherwise fake a second line).
fn is_refused(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// Pictographic blocks emoji come from (a superset of Extended_Pictographic in the BMP, plus
/// the whole SMP symbol plane, skin tones included).
fn is_pictograph(c: char) -> bool {
    matches!(
        c,
        '\u{00A9}' | '\u{00AE}' | '\u{203C}' | '\u{2049}' | '\u{2122}' | '\u{2139}'
            | '\u{2194}'..='\u{21AA}'
            | '\u{231A}'..='\u{23FF}'
            | '\u{24C2}'
            | '\u{25AA}'..='\u{25FE}'
            | '\u{2600}'..='\u{27BF}'
            | '\u{2934}' | '\u{2935}'
            | '\u{2B05}'..='\u{2B55}'
            | '\u{3030}' | '\u{303D}' | '\u{3297}' | '\u{3299}'
            | '\u{1F000}'..='\u{1FFFD}'
    )
}

/// A ZERO WIDTH JOINER at `i` that sits between two emoji (the first maybe followed by VS16),
/// as in 👩‍💻: kept so the sequence shows as one glyph (G01).
fn joins_emoji(chars: &[char], i: usize) -> bool {
    if chars[i] != '\u{200D}' || !chars.get(i + 1).is_some_and(|&c| is_pictograph(c)) {
        return false;
    }
    let before = &chars[..i];
    let before = before.strip_suffix(&['\u{FE0F}']).unwrap_or(before);
    before.last().is_some_and(|&c| is_pictograph(c))
}

/// Text from a report or notice, made safe to show: `None` when it holds a control character
/// (C0, C1, DEL) or a line / paragraph separator (U+2028 / U+2029); otherwise the text with bidi
/// overrides and invisible format characters removed, but for a ZWJ between two emoji.
pub fn sanitize(text: &str) -> Option<String> {
    if text.chars().any(is_refused) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    Some(
        chars
            .iter()
            .enumerate()
            .filter(|&(i, &c)| !is_invisible(c) || joins_emoji(&chars, i))
            .map(|(_, &c)| c)
            .collect(),
    )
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

    use base64::engine::general_purpose::STANDARD;
    use base64::Engine as _;

    fn b64(s: &str) -> String {
        STANDARD.encode(s)
    }

    fn set(body: &str) -> Record {
        match parse_report(body) {
            Ok(Report::Set(r)) => r,
            other => panic!("{body}: {other:?}"),
        }
    }

    fn rec(id: Option<&str>, state: ProgramState) -> Record {
        Record {
            id: id.map(str::to_owned),
            state,
            kind: None,
            progress: None,
            app: None,
            title: None,
            msg: None,
        }
    }

    fn ids(r: &Records) -> Vec<Option<String>> {
        let mut v: Vec<_> = r.entries.iter().map(|e| e.rec.id.clone()).collect();
        v.sort();
        v
    }

    #[test]
    fn parses_spec_examples() {
        let r = set("state=working:progress=40");
        assert_eq!(r.state, ProgramState::Working);
        assert_eq!(r.progress, Some(40));
        assert_eq!(r.id, None);

        let r = set(&format!(
            "state=blocked:kind=permission:msg={}",
            b64("Allow pnpm db:migrate?")
        ));
        assert_eq!(r.state, ProgramState::Blocked);
        assert_eq!(r.kind, Some(BlockKind::Permission));
        assert_eq!(r.msg.as_deref(), Some("Allow pnpm db:migrate?"));

        let r = set("state=done:id=build/web:app=vite");
        assert_eq!(r.state, ProgramState::Done);
        assert_eq!(r.id.as_deref(), Some("build/web"));
        assert_eq!(r.app.as_deref(), Some("vite"));

        assert_eq!(parse_report("state=clear"), Ok(Report::Clear { id: None }));
        assert_eq!(
            parse_report("state=clear:id=us-east"),
            Ok(Report::Clear {
                id: Some("us-east".into())
            })
        );

        // The spec's own examples: padded, unpadded, whitespace around pairs.
        let r = set("state=blocked:kind=permission:app=terraform:msg=QXBwbHkgMyB0byBhZGQsIDEgdG8gY2hhbmdlLCAwIHRvIGRlc3Ryb3k/");
        assert_eq!(
            r.msg.as_deref(),
            Some("Apply 3 to add, 1 to change, 0 to destroy?")
        );
        let r = set("state=working:app=brew:msg=SW5zdGFsbGluZyB1cGRhdGVz");
        assert_eq!(r.msg.as_deref(), Some("Installing updates"));
        let r = set("state=done:msg=SGVhbHRoeQ");
        assert_eq!(r.msg.as_deref(), Some("Healthy"));
        let r = set(" state = idle : app = x ");
        assert_eq!(r.state, ProgramState::Idle);
        assert_eq!(r.app.as_deref(), Some("x"));
    }

    #[test]
    fn query_is_query() {
        assert_eq!(parse_report("?"), Ok(Report::Query));
        assert_ne!(parse_report("??"), Ok(Report::Query));
        assert_ne!(parse_report("?:state=idle"), Ok(Report::Query));
    }

    #[test]
    fn unknown_state_drops_report() {
        assert_eq!(parse_report("state=sleeping"), Err(Reject::UnknownState));
        assert_eq!(parse_report("state="), Err(Reject::UnknownState));
        assert_eq!(parse_report("state=Working"), Err(Reject::UnknownState));
        assert_eq!(parse_report("app=x"), Err(Reject::MissingState));
        assert_eq!(parse_report(""), Err(Reject::Malformed));
        assert_eq!(parse_report("nonsense"), Err(Reject::Malformed));
    }

    #[test]
    fn bad_id_drops_report() {
        let seg33 = "a".repeat(33);
        let nine = ["a"; 9].join("/");
        let long = vec!["b".repeat(32); 4].join("/") + "/c"; // 134 bytes, 5 levels
        for id in [
            "a//b",
            "/a",
            "a/",
            seg33.as_str(),
            nine.as_str(),
            long.as_str(),
            "a,b",
            "a=b",
            "a b",
            "",
        ] {
            assert!(
                parse_report(&format!("state=idle:id={id}")).is_err(),
                "{id}"
            );
            assert!(
                parse_report(&format!("state=clear:id={id}")).is_err(),
                "{id}"
            );
        }
        // A bad id never falls back to the root record or a clear of everything.
        assert_eq!(parse_report("state=clear:id=a b"), Err(Reject::BadId));
        assert_eq!(parse_report("state=done:id=a;b"), Err(Reject::BadId));
        assert_eq!(parse_report("state=done:id=é"), Err(Reject::BadId));
        let ok32 = "a".repeat(32);
        let eight = ["a"; 8].join("/");
        for id in [ok32.as_str(), eight.as_str(), "A-z_0.9+"] {
            assert_eq!(set(&format!("state=idle:id={id}")).id.as_deref(), Some(id));
        }
    }

    #[test]
    fn bad_base64_drops_report() {
        assert_eq!(
            parse_report("state=done:msg=@@"),
            Ok(Report::Set(rec(None, ProgramState::Done))),
            "@ is outside the value set: pair skipped"
        );
        assert_eq!(parse_report("state=done:msg=a"), Err(Reject::BadValue));
        assert_eq!(parse_report("state=done:msg=a-b_"), Err(Reject::BadValue));
        assert_eq!(
            parse_report("state=done:title=Zm9v="),
            Err(Reject::BadValue)
        );
        // Not UTF-8 after decoding.
        let bad = STANDARD.encode([0xff, 0xfe]);
        assert_eq!(
            parse_report(&format!("state=done:msg={bad}")),
            Err(Reject::BadValue)
        );
        // Even on a clear, nothing from a bad report is applied.
        assert_eq!(parse_report("state=clear:msg=a"), Err(Reject::BadValue));
    }

    #[test]
    fn rejects_control_chars_after_decode() {
        for text in [
            "a\u{7}b",
            "\u{9b}",
            "line\n",
            "tab\t",
            "\u{0}",
            "\u{7f}",
            "fake\u{2028}second line",
            "fake\u{2029}paragraph",
        ] {
            assert_eq!(
                parse_report(&format!("state=done:msg={}", b64(text))),
                Err(Reject::BadValue),
                "{text:?}"
            );
            assert_eq!(
                parse_report(&format!("state=done:title={}", b64(text))),
                Err(Reject::BadValue),
                "{text:?}"
            );
            assert_eq!(sanitize(text), None, "{text:?}");
        }
        // `\e[6n` decoded from a report never reaches a record.
        assert_eq!(
            parse_report(&format!("state=done:msg={}", b64("\u{1b}[6n"))),
            Err(Reject::BadValue)
        );
    }

    #[test]
    fn strips_bidi_and_invisible() {
        let text = "a\u{202e}b\u{200b}c\u{2066}d\u{2069}e\u{feff}f\u{61c}g\u{200f}h\u{2060}i\u{2064}j\u{202a}k";
        assert_eq!(sanitize(text).as_deref(), Some("abcdefghijk"));
        assert_eq!(
            set(&format!(
                "state=done:msg={}:title={}",
                b64(text),
                b64("\u{202d}t")
            ))
            .msg
            .as_deref(),
            Some("abcdefghijk")
        );
        // Every further group of invisible formatting characters, each at both ends of its range.
        let groups: &[(&str, &[char])] = &[
            ("tags", &['\u{E0000}', '\u{E0041}', '\u{E007F}']),
            ("deprecated format", &['\u{206A}', '\u{206F}']),
            ("mongolian vowel separator", &['\u{180E}']),
            ("soft hyphen", &['\u{00AD}']),
            ("grapheme joiner", &['\u{034F}']),
            (
                "interlinear annotation",
                &['\u{FFF9}', '\u{FFFA}', '\u{FFFB}'],
            ),
            (
                "hangul fillers",
                &['\u{115F}', '\u{1160}', '\u{3164}', '\u{FFA0}'],
            ),
        ];
        for (name, chars) in groups {
            for &c in *chars {
                let text = format!("x{c}y");
                assert_eq!(sanitize(&text).as_deref(), Some("xy"), "{name} {c:?}");
                assert_eq!(
                    set(&format!("state=done:title={}", b64(&text)))
                        .title
                        .as_deref(),
                    Some("xy"),
                    "{name} {c:?}"
                );
            }
        }
        // Neighbours of the ranges are ordinary text.
        for c in [
            '\u{DFFFF}',
            '\u{E0080}',
            '\u{2070}',
            '\u{FFF8}',
            '\u{FFFC}',
            '\u{3165}',
        ] {
            let text = format!("x{c}y");
            assert_eq!(sanitize(&text), Some(text.clone()), "{c:?}");
        }
        assert_eq!(
            sanitize("plain ünïcode 日本").as_deref(),
            Some("plain ünïcode 日本")
        );
        // Nothing left after stripping: absent.
        assert_eq!(
            set(&format!("state=done:msg={}", b64("\u{200b}"))).msg,
            None
        );
    }

    /// G01: a ZWJ between two emoji is kept, so ZWJ sequences show as one glyph; every other ZWJ
    /// and every other format character still goes.
    #[test]
    fn keeps_zwj_only_between_emoji() {
        for kept in [
            "👩\u{200D}💻",
            "👨\u{200D}👩\u{200D}👧\u{200D}👦",
            "👩🏽\u{200D}💻",                   // skin tone before the joiner
            "❤\u{FE0F}\u{200D}🔥",            // emoji presentation before the joiner
            "🏳\u{FE0F}\u{200D}⚧\u{FE0F}",     // BMP emoji after it
            "build 🐻\u{200D}❄\u{FE0F} done", // inside text
        ] {
            assert_eq!(sanitize(kept).as_deref(), Some(kept), "{kept:?}");
            assert_eq!(
                set(&format!("state=done:title={}", b64(kept)))
                    .title
                    .as_deref(),
                Some(kept),
                "{kept:?}"
            );
        }
        for (text, want) in [
            ("a\u{200D}b", "ab"),
            ("👩\u{200D}b", "👩b"),
            ("a\u{200D}💻", "a💻"),
            ("\u{200D}💻", "💻"),
            ("👩\u{200D}", "👩"),
            ("👩\u{200D}\u{200D}💻", "👩💻"),
            ("👩\u{200B}\u{200D}💻", "👩💻"),
            ("👩\u{200D}\u{200B}💻", "👩💻"),
            ("👩\u{200C}💻", "👩💻"),
            ("👩\u{202E}💻", "👩💻"),
        ] {
            assert_eq!(sanitize(text).as_deref(), Some(want), "{text:?}");
        }
    }

    #[test]
    fn msg_and_title_limits() {
        let ok = set(&format!("state=done:msg={}", b64(&"m".repeat(2048))));
        assert_eq!(ok.msg.map(|m| m.len()), Some(2048));
        assert_eq!(
            parse_report(&format!("state=done:msg={}", b64(&"m".repeat(2049)))),
            Err(Reject::TooLong)
        );
        // Encoded size is checked before decoding.
        assert_eq!(
            parse_report(&format!("state=done:msg={}", "A".repeat(2733))),
            Err(Reject::TooLong)
        );
        let ok = set(&format!("state=done:title={}", b64(&"t".repeat(192))));
        assert_eq!(ok.title.map(|m| m.len()), Some(192));
        assert_eq!(
            parse_report(&format!("state=done:title={}", b64(&"t".repeat(193)))),
            Err(Reject::TooLong)
        );
        // Multibyte: the limit is in bytes.
        assert_eq!(
            parse_report(&format!("state=done:title={}", b64(&"é".repeat(97)))),
            Err(Reject::TooLong)
        );
        // Other limits: key, app, whole body. A long string that is not a key at all is a
        // malformed pair (skipped), not a broken limit.
        let r = set(&format!(
            "state=idle:{}=1:{}=2",
            "K".repeat(40),
            "k-".repeat(20)
        ));
        assert_eq!(r.state, ProgramState::Idle);
        assert_eq!(
            parse_report(&format!("state=idle:{}=1", "k".repeat(17))),
            Err(Reject::TooLong)
        );
        assert!(parse_report(&format!("state=idle:{}=1", "k".repeat(16))).is_ok());
        assert_eq!(
            parse_report(&format!("state=idle:app={}", "a".repeat(33))),
            Err(Reject::TooLong)
        );
        assert_eq!(
            set(&format!("state=idle:app={}", "a".repeat(32)))
                .app
                .map(|a| a.len()),
            Some(32)
        );
        assert_eq!(
            set("state=idle:app=a,b").app,
            None,
            "outside the app set: absent"
        );
        assert_eq!(set("state=idle:app=").app, None);
        let huge = format!("state=idle:x={}", "a".repeat(5000));
        assert_eq!(parse_report(&huge), Err(Reject::TooLong));
    }

    #[test]
    fn last_repeat_wins_and_unknown_keys_ignored() {
        let r = set("state=working:state=done:future=1:app=a:app=b:x=");
        assert_eq!(r.state, ProgramState::Done);
        assert_eq!(r.app.as_deref(), Some("b"));
        // Malformed pairs are skipped, the rest still applies.
        let r = set("noequals:=v:Bad=1:state=idle:app=x y:kind=permission:msg=a;b");
        assert_eq!(r, rec(None, ProgramState::Idle));
        // A bad earlier repeat is overridden by the last one.
        let r = set(&format!("state=done:msg=a:msg={}", b64("ok")));
        assert_eq!(r.msg.as_deref(), Some("ok"));
    }

    #[test]
    fn kind_ignored_unless_blocked() {
        assert_eq!(set("state=working:kind=auth").kind, None);
        assert_eq!(set("state=done:kind=question").kind, None);
        assert_eq!(set("state=blocked:kind=auth").kind, Some(BlockKind::Auth));
        assert_eq!(
            set("state=blocked:kind=question").kind,
            Some(BlockKind::Question)
        );
        assert_eq!(set("state=blocked:kind=coffee").kind, None);
        assert_eq!(set("state=blocked").kind, None);
    }

    #[test]
    fn progress_ignored_unless_working_or_blocked() {
        assert_eq!(set("state=working:progress=0").progress, Some(0));
        assert_eq!(set("state=blocked:progress=100").progress, Some(100));
        assert_eq!(set("state=done:progress=50").progress, None);
        assert_eq!(set("state=idle:progress=50").progress, None);
        assert_eq!(set("state=error:progress=50").progress, None);
        for bad in ["101", "-1", "4.5", "", "+5", "99999999999999999999", "1e2"] {
            assert_eq!(
                set(&format!("state=working:progress={bad}")).progress,
                None,
                "{bad}"
            );
        }
    }

    #[test]
    fn report_replaces_record_whole() {
        let mut r = Records::default();
        r.apply(
            parse_report(&format!(
                "state=blocked:kind=auth:app=brew:progress=5:title={}:msg={}",
                b64("t"),
                b64("m")
            ))
            .unwrap(),
            1,
        );
        r.apply(parse_report("state=working").unwrap(), 2);
        assert_eq!(r.len(), 1);
        let v = r.view().unwrap();
        assert_eq!(v.state, ProgramState::Working);
        assert_eq!(
            (v.kind, v.progress, v.app, v.title, v.msg),
            (None, None, None, None, None)
        );
    }

    #[test]
    fn clear_removes_subtree() {
        let mut r = Records::default();
        for (i, id) in ["build", "build/web", "build/web/x", "builder", "test"]
            .iter()
            .enumerate()
        {
            r.apply(Report::Set(rec(Some(id), ProgramState::Working)), i as u64);
        }
        r.apply(Report::Set(rec(None, ProgramState::Idle)), 9);
        r.apply(
            Report::Clear {
                id: Some("build".into()),
            },
            10,
        );
        assert_eq!(
            ids(&r),
            vec![None, Some("builder".into()), Some("test".into())]
        );
        r.apply(
            Report::Clear {
                id: Some("nope".into()),
            },
            11,
        );
        assert_eq!(r.len(), 3);
        r.apply(Report::Clear { id: None }, 12);
        assert!(r.is_empty());
        assert_eq!(r.view(), None);
    }

    #[test]
    fn app_is_inherited() {
        let mut r = Records::default();
        r.apply(parse_report("state=working:app=deploy").unwrap(), 1);
        r.apply(parse_report("state=blocked:id=eu/west/1").unwrap(), 2);
        // The root wins the view, so look at the child through the fold helper.
        assert_eq!(r.app_for(Some("eu/west/1")).as_deref(), Some("deploy"));
        r.apply(parse_report("state=idle:id=eu:app=cloud").unwrap(), 3);
        assert_eq!(r.app_for(Some("eu/west/1")).as_deref(), Some("cloud"));
        r.apply(Report::Clear { id: None }, 4);
        r.apply(parse_report("state=idle:id=eu:app=cloud").unwrap(), 5);
        r.apply(parse_report("state=blocked:id=eu/west").unwrap(), 6);
        let v = r.view().unwrap();
        assert_eq!(v.state, ProgramState::Blocked);
        assert_eq!(v.app.as_deref(), Some("cloud"));
        // Own app beats the ancestor's; "eu" is not an ancestor of "europe".
        r.apply(parse_report("state=blocked:id=europe").unwrap(), 7);
        assert_eq!(r.app_for(Some("europe")), None);
        r.apply(parse_report("state=blocked:id=eu/west:app=own").unwrap(), 8);
        assert_eq!(r.app_for(Some("eu/west")).as_deref(), Some("own"));
    }

    #[test]
    fn prompt_and_exit_drop_live_records_only() {
        let fill = |r: &mut Records| {
            for (i, (id, st)) in [
                ("i", ProgramState::Idle),
                ("w", ProgramState::Working),
                ("b", ProgramState::Blocked),
                ("d", ProgramState::Done),
                ("e", ProgramState::Error),
            ]
            .into_iter()
            .enumerate()
            {
                r.apply(Report::Set(rec(Some(id), st)), i as u64);
            }
        };
        let mut r = Records::default();
        fill(&mut r);
        r.on_prompt();
        assert_eq!(ids(&r), vec![Some("d".into()), Some("e".into())]);
        let mut r = Records::default();
        fill(&mut r);
        r.on_exit();
        assert_eq!(ids(&r), vec![Some("d".into()), Some("e".into())]);
    }

    #[test]
    fn record_cap_evicts_least_recently_updated() {
        let mut r = Records::default();
        for i in 0..MAX_RECORDS {
            r.apply(
                Report::Set(rec(Some(&format!("r{i}")), ProgramState::Working)),
                i as u64,
            );
        }
        // Touch the oldest so r1 becomes the least recently updated.
        r.apply(Report::Set(rec(Some("r0"), ProgramState::Done)), 1000);
        r.apply(Report::Set(rec(Some("new"), ProgramState::Working)), 1001);
        assert_eq!(r.len(), MAX_RECORDS);
        let have = ids(&r);
        assert!(have.contains(&Some("r0".into())));
        assert!(have.contains(&Some("new".into())));
        assert!(!have.contains(&Some("r1".into())));
        // Replacing an existing id never evicts.
        r.apply(Report::Set(rec(Some("r2"), ProgramState::Done)), 1002);
        assert_eq!(r.len(), MAX_RECORDS);
        assert!(ids(&r).contains(&Some("r3".into())));
    }

    #[test]
    fn progress94_maps_until_first_7501() {
        let mut r = Records::default();
        r.apply_progress94(Progress94::Set(40), 1);
        let v = r.view().unwrap();
        assert_eq!((v.state, v.progress), (ProgramState::Working, Some(40)));
        r.apply_progress94(Progress94::Indeterminate, 2);
        let v = r.view().unwrap();
        assert_eq!((v.state, v.progress), (ProgramState::Working, None));
        r.apply_progress94(Progress94::Paused(70), 3);
        let v = r.view().unwrap();
        assert_eq!((v.state, v.progress), (ProgramState::Working, Some(70)));
        r.apply_progress94(Progress94::Set(250), 3);
        assert_eq!(r.view().unwrap().progress, Some(100));
        r.apply_progress94(Progress94::Error(Some(10)), 4);
        let v = r.view().unwrap();
        assert_eq!((v.state, v.progress), (ProgramState::Error, None));
        r.apply_progress94(Progress94::Remove, 5);
        assert_eq!(r.view(), None);

        // A query is not a report: mapping continues.
        r.apply(Report::Query, 6);
        r.apply_progress94(Progress94::Set(1), 7);
        assert_eq!(r.len(), 1);

        r.apply(parse_report("state=blocked:kind=question").unwrap(), 8);
        r.apply_progress94(Progress94::Set(50), 9);
        r.apply_progress94(Progress94::Remove, 10);
        let v = r.view().unwrap();
        assert_eq!(
            (v.state, v.kind),
            (ProgramState::Blocked, Some(BlockKind::Question))
        );
        // A clear is a 7501 report too.
        let mut r = Records::default();
        r.apply(Report::Clear { id: None }, 1);
        r.apply_progress94(Progress94::Set(5), 2);
        assert!(r.is_empty());

        // RIS re-arms the mapping.
        r.reset();
        r.apply_progress94(Progress94::Set(5), 3);
        assert_eq!(r.view().unwrap().progress, Some(5));
    }

    #[test]
    fn reset_drops_everything() {
        let mut r = Records::default();
        r.apply(Report::Set(rec(None, ProgramState::Done)), 1);
        r.apply(Report::Set(rec(Some("a"), ProgramState::Error)), 2);
        r.reset();
        assert!(r.is_empty());
        assert_eq!(r.view(), None);
    }

    #[test]
    fn view_prefers_root_then_urgency() {
        let mut r = Records::default();
        assert_eq!(r.view(), None);
        r.apply(Report::Set(rec(Some("i"), ProgramState::Idle)), 1);
        assert_eq!(r.view().unwrap().state, ProgramState::Idle);
        r.apply(Report::Set(rec(Some("d"), ProgramState::Done)), 2);
        assert_eq!(r.view().unwrap().state, ProgramState::Done);
        r.apply(Report::Set(rec(Some("w"), ProgramState::Working)), 3);
        assert_eq!(r.view().unwrap().state, ProgramState::Working);
        r.apply(Report::Set(rec(Some("e"), ProgramState::Error)), 4);
        assert_eq!(r.view().unwrap().state, ProgramState::Error);
        r.apply(Report::Set(rec(Some("b"), ProgramState::Blocked)), 5);
        assert_eq!(r.view().unwrap().state, ProgramState::Blocked);

        // Newest seq on a tie.
        let mut b2 = rec(Some("b2"), ProgramState::Blocked);
        b2.msg = Some("newer".into());
        r.apply(Report::Set(b2), 6);
        assert_eq!(r.view().unwrap().msg.as_deref(), Some("newer"));
        let mut b3 = rec(Some("b3"), ProgramState::Blocked);
        b3.msg = Some("older".into());
        r.apply(Report::Set(b3), 0);
        assert_eq!(r.view().unwrap().msg.as_deref(), Some("newer"));

        // A root record does not hide a blocked descendant (S8)...
        r.apply(Report::Set(rec(None, ProgramState::Idle)), 7);
        assert_eq!(r.view().unwrap().msg.as_deref(), Some("newer"));
        for id in ["b", "b2", "b3"] {
            r.apply(
                Report::Clear {
                    id: Some(id.into()),
                },
                8,
            );
        }
        // The descendant error "e" is older than the root: the root wins.
        assert_eq!(r.view().unwrap().state, ProgramState::Idle);
        // A newer one shows.
        r.apply(Report::Set(rec(Some("e"), ProgramState::Error)), 8);
        assert_eq!(r.view().unwrap().state, ProgramState::Error);
        // ... but a root as urgent wins (the root in error over the descendant "e")...
        let mut root_err = rec(None, ProgramState::Error);
        root_err.msg = Some("root".into());
        r.apply(Report::Set(root_err), 9);
        assert_eq!(r.view().unwrap().msg.as_deref(), Some("root"));
        // ... and a blocked descendant still shows over a root in error.
        let mut sub = rec(Some("e/ask"), ProgramState::Blocked);
        sub.msg = Some("ask".into());
        r.apply(Report::Set(sub), 10);
        assert_eq!(r.view().unwrap().msg.as_deref(), Some("ask"));
        r.apply(
            Report::Clear {
                id: Some("e".into()),
            },
            10,
        );
        // Otherwise the root record wins, even when idle.
        r.apply(Report::Set(rec(None, ProgramState::Idle)), 11);
        assert_eq!(r.view().unwrap().state, ProgramState::Idle);
        r.apply(Report::Clear { id: None }, 12);
        assert_eq!(r.view(), None);
    }

    #[test]
    fn old_child_error_does_not_outrank_a_newer_root() {
        let mut r = Records::default();
        let mut root = rec(None, ProgramState::Working);
        root.title = Some("build".into());
        r.apply(Report::Set(root.clone()), 1);
        r.apply(Report::Set(rec(Some("lint"), ProgramState::Error)), 2);
        // The child's error is newer than the root: it shows, with the root's title.
        let v = r.view().unwrap();
        assert_eq!(v.state, ProgramState::Error);
        assert_eq!(v.title.as_deref(), Some("build"));
        // The root reports working again after it: the root wins, and keeps winning after a
        // prompt (which keeps the child's Error record).
        r.apply(Report::Set(root), 3);
        assert_eq!(r.view().unwrap().state, ProgramState::Working);
        r.on_prompt();
        r.apply(Report::Set(rec(None, ProgramState::Idle)), 4);
        assert_eq!(r.len(), 2);
        assert_eq!(r.view().unwrap().state, ProgramState::Idle);
        // A blocked child shows over the root however old it is, with its own title.
        let mut ask = rec(Some("ask"), ProgramState::Blocked);
        ask.title = Some("question".into());
        r.apply(Report::Set(ask), 0);
        r.apply(Report::Set(rec(None, ProgramState::Working)), 5);
        let v = r.view().unwrap();
        assert_eq!(v.state, ProgramState::Blocked);
        assert_eq!(v.title.as_deref(), Some("question"));
    }

    #[test]
    fn prompt_clears_stale_child_error() {
        let mut r = Records::default();
        r.apply(Report::Set(rec(Some("lint"), ProgramState::Error)), 1);
        r.apply(Report::Set(rec(None, ProgramState::Working)), 2);
        assert_eq!(r.view().unwrap().state, ProgramState::Working);
        // The prompt drops the root; the child's Error is older than it, so it does not show
        // (the record itself is kept, as the spec asks).
        r.on_prompt();
        assert_eq!(r.len(), 1);
        assert_eq!(r.view(), None);
        // Same on exit.
        let mut r = Records::default();
        r.apply(Report::Set(rec(Some("lint"), ProgramState::Error)), 1);
        r.apply(Report::Set(rec(None, ProgramState::Working)), 2);
        r.on_exit();
        assert_eq!(r.view(), None);
    }

    #[test]
    fn child_error_after_the_prompt_still_shows() {
        let mut r = Records::default();
        r.apply(Report::Set(rec(Some("lint"), ProgramState::Error)), 1);
        r.apply(Report::Set(rec(None, ProgramState::Working)), 2);
        r.on_prompt();
        assert_eq!(r.view(), None);
        // A child Error reported after the prompt shows.
        let mut test = rec(Some("test"), ProgramState::Error);
        test.msg = Some("failed".into());
        r.apply(Report::Set(test), 3);
        let v = r.view().unwrap();
        assert_eq!(v.state, ProgramState::Error);
        assert_eq!(v.msg.as_deref(), Some("failed"));
        // The stale child reporting its Error again shows too.
        let mut r = Records::default();
        r.apply(Report::Set(rec(Some("lint"), ProgramState::Error)), 1);
        r.apply(Report::Set(rec(None, ProgramState::Working)), 2);
        r.on_prompt();
        r.apply(Report::Set(rec(Some("lint"), ProgramState::Error)), 3);
        assert_eq!(r.view().unwrap().state, ProgramState::Error);
        // A child Error newer than the dropped root was showing before the prompt and keeps
        // showing after it.
        let mut r = Records::default();
        r.apply(Report::Set(rec(None, ProgramState::Working)), 1);
        r.apply(Report::Set(rec(Some("lint"), ProgramState::Error)), 2);
        assert_eq!(r.view().unwrap().state, ProgramState::Error);
        r.on_prompt();
        assert_eq!(r.view().unwrap().state, ProgramState::Error);
        // Without a root at the prompt, a child Error is not stale.
        let mut r = Records::default();
        r.apply(Report::Set(rec(Some("lint"), ProgramState::Error)), 1);
        r.on_prompt();
        assert_eq!(r.view().unwrap().state, ProgramState::Error);
    }

    /// xorshift64*: deterministic, no extra dev-dependency.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    #[test]
    fn fuzz_parser_and_records_never_panic_and_stay_bounded() {
        const KEYS: &[&str] = &[
            "state", "id", "app", "kind", "progress", "msg", "title", "x", "Bad", "",
        ];
        const VALUES: &[&str] = &[
            "working",
            "blocked",
            "done",
            "idle",
            "error",
            "clear",
            "sleeping",
            "permission",
            "auth",
            "40",
            "100",
            "101",
            "QQ==",
            "QQ",
            "4oCu",
            "Gw==",
            "a",
            "a/b",
            "a//b",
            "",
            " x ",
            "+",
            "=",
            ",",
            "\u{202e}",
            "\u{9b}",
        ];
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut records = Records::default();
        let mut accepted = 0usize;
        for seq in 0..40_000u64 {
            let body = if rng.below(3) == 0 {
                let len = rng.below(64);
                let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
                String::from_utf8_lossy(&bytes).into_owned()
            } else {
                // Mostly well-formed pairs, so the store sees real traffic too.
                let mut s = String::from("state=");
                s.push_str(VALUES[rng.below(6)]);
                for _ in 0..rng.below(8) {
                    s.push(if rng.below(20) == 0 { ';' } else { ':' });
                    s.push_str(KEYS[rng.below(KEYS.len())]);
                    s.push('=');
                    s.push_str(VALUES[rng.below(VALUES.len())]);
                    if rng.below(3) == 0 {
                        s.push_str(&format!("r{}", rng.below(400)));
                    }
                }
                s
            };
            let parsed = parse_report(&body);
            if let Ok(report) = parsed {
                accepted += 1;
                if let Report::Set(r) = &report {
                    for t in [&r.msg, &r.title].into_iter().flatten() {
                        assert!(!t.chars().any(char::is_control));
                        assert!(!t.chars().any(is_invisible));
                    }
                    assert!(r.progress.is_none_or(|p| p <= 100));
                }
                records.apply(report, seq);
            }
            match rng.below(50) {
                0 => records.on_prompt(),
                1 => records.reset(),
                2 => records.apply_progress94(Progress94::Set(rng.next() as u8), seq),
                _ => {}
            }
            assert!(records.len() <= MAX_RECORDS);
            let _ = records.view();
            let _ = sanitize(&body);
        }
        assert!(accepted > 1000, "fuzz corpus too weak: {accepted}");

        // Phase 2: no resets, ~400 distinct ids, some ~4 KB bodies: eviction must run and the
        // cap must hold.
        let mut records = Records::default();
        let mut max_len = 0;
        let big_msg = b64(&"m".repeat(2000));
        for seq in 0..20_000u64 {
            let id = format!("w{}/x{}", rng.below(20), rng.below(20));
            let state = ["working", "blocked", "done", "idle", "error"][rng.below(5)];
            let body = match rng.below(400) {
                0..=39 => format!(
                    "state={state}:id={id}:msg={big_msg}:pad={}",
                    "p".repeat(1200)
                ),
                40 => format!("state=clear:id=w{}", rng.below(20)),
                41..=80 => {
                    let len = 3900 + rng.below(300);
                    let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
                    String::from_utf8_lossy(&bytes).into_owned()
                }
                _ => format!("state={state}:id={id}:app=a{}", rng.below(5)),
            };
            if let Ok(report) = parse_report(&body) {
                records.apply(report, seq);
            }
            if rng.below(2000) == 0 {
                records.on_prompt();
            }
            assert!(records.len() <= MAX_RECORDS);
            max_len = max_len.max(records.len());
            let _ = records.view();
        }
        assert_eq!(max_len, MAX_RECORDS, "eviction never ran");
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

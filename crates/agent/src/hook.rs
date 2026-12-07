//! Agent hook reports: one hook event of Claude Code or Codex turned into an OSC 7501 body.
//!
//! `22nd-daemon hook <claude|codex> [event]` reads the event (Claude: JSON on stdin; Codex
//! `notify`: JSON as the last argument), maps it with [`report_for`] and sends the body to the
//! daemon (`twenty2nd_client::hook::send_report`). The table is the one in
//! `docs/research/2026-12-07-agent-hooks-spike.md` ("Event → state table").
//!
//! The payload is untrusted and may hold prompts, tool input and assistant text. Only
//! `hook_event_name`, `tool_name`, `notification_type`, `message`, `error`, `session_id`
//! (Claude) and `type`, `thread-id` (Codex) are read, and only `tool_name`, `message`, `error`
//! and `tool_input.description` can reach `msg`: sanitized, cut to 2048 bytes on a char
//! boundary, base64. The conversation id (`session_id` / `thread-id`) goes out as
//! `sid=<uuid>` for program resume (`crate::resume`), and only when it is a canonical UUID.
//! Nothing here prints or logs.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::{Map, Value};
use twenty2nd_proto::ResumeId;

use crate::resume::SID_KEY;

/// The most of a Claude event (stdin) a hook parses; a larger event gives no report (the rest
/// is drained, see [`read_bounded`]). Large events are tool results, which report only
/// `working`.
pub const MAX_STDIN: usize = 65536;

/// The largest Codex `notify` payload (one argv argument, which carries the turn's input and
/// last message, so it can be large) a hook parses.
pub const MAX_ARGV: usize = 1 << 20;

/// The longest decoded `msg` a report carries (the OSC 7501 spec limit).
pub const MAX_MSG: usize = 2048;

/// Which agent's hook machinery called us.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookTool {
    Claude,
    Codex,
}

impl HookTool {
    /// `claude` / `codex` (the subcommand's first argument).
    pub fn from_arg(arg: &str) -> Option<HookTool> {
        match arg {
            "claude" => Some(HookTool::Claude),
            "codex" => Some(HookTool::Codex),
            _ => None,
        }
    }
}

/// The OSC 7501 body (the text after `7501;`, without `ESC ] 7501 ;` or the terminator) for
/// one hook event, or `None` when the event reports nothing or the payload is oversized,
/// malformed or not a JSON object. Payload caps: [`MAX_STDIN`] for Claude, [`MAX_ARGV`] for
/// Codex. `event` overrides the event name in the payload
/// (`hook_event_name` for Claude, `type` for Codex).
pub fn report_for(tool: HookTool, event: Option<&str>, payload: &[u8]) -> Option<String> {
    let cap = match tool {
        HookTool::Claude => MAX_STDIN,
        HookTool::Codex => MAX_ARGV,
    };
    if payload.len() > cap {
        return None;
    }
    let value: Value = serde_json::from_slice(payload).ok()?;
    let obj = value.as_object()?;
    match tool {
        HookTool::Claude => claude(event, obj),
        HookTool::Codex => codex(event, obj),
    }
}

fn str_field<'a>(obj: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str)
}

const WORKING: &str = "state=working";
const DONE: &str = "state=done";
const CLEAR: &str = "state=clear";
const ERROR: &str = "state=error";
const PERMISSION: &str = "state=blocked:kind=permission";
const QUESTION: &str = "state=blocked:kind=question";

fn claude(event: Option<&str>, obj: &Map<String, Value>) -> Option<String> {
    let event = event.or_else(|| str_field(obj, "hook_event_name"))?;
    let tool_name = str_field(obj, "tool_name");
    let message = || str_field(obj, "message").map(str::to_owned);
    let (state, msg) = match event {
        "UserPromptSubmit" | "PostToolUse" | "PostToolUseFailure" => (WORKING, None),
        "PreToolUse" if tool_name == Some("AskUserQuestion") => (QUESTION, None),
        "PreToolUse" => (WORKING, None),
        "PermissionRequest" => {
            let description = obj
                .get("tool_input")
                .and_then(|input| input.get("description"))
                .and_then(Value::as_str);
            let msg = tool_name
                .map(|t| format!("Allow {t}?"))
                .or_else(|| description.map(str::to_owned));
            (PERMISSION, msg)
        }
        "Notification" => match str_field(obj, "notification_type")? {
            "permission_prompt" => (PERMISSION, message()),
            "elicitation_dialog" | "elicitation_url_dialog" => (QUESTION, message()),
            // `idle_prompt` fires ~60 s after `Stop`: reporting it would turn every finished
            // session "waiting" (spike O1). Other types carry no state.
            _ => return None,
        },
        "Elicitation" => (QUESTION, message()),
        "Stop" => (DONE, None),
        // The error enum value only, never `last_assistant_message`.
        "StopFailure" => (ERROR, str_field(obj, "error").map(str::to_owned)),
        "SessionEnd" => (CLEAR, None),
        _ => return None,
    };
    // A clear ends the conversation's record: it names none.
    let sid = sid_of(obj, "session_id").filter(|_| state != CLEAR);
    Some(body(state, "claude", msg.as_deref(), sid.as_ref()))
}

fn codex(event: Option<&str>, obj: &Map<String, Value>) -> Option<String> {
    match event.or_else(|| str_field(obj, "type"))? {
        "agent-turn-complete" => Some(body(DONE, "codex", None, sid_of(obj, "thread-id").as_ref())),
        _ => None,
    }
}

/// The conversation id in `key`, when it is a canonical UUID.
fn sid_of(obj: &Map<String, Value>, key: &str) -> Option<ResumeId> {
    str_field(obj, key).and_then(ResumeId::parse)
}

fn body(state: &str, app: &str, msg: Option<&str>, sid: Option<&ResumeId>) -> String {
    let mut out = format!("{state}:app={app}");
    if let Some(encoded) = msg.and_then(encode_msg) {
        out.push_str(":msg=");
        out.push_str(&encoded);
    }
    if let Some(sid) = sid {
        out.push_str(&format!(":{SID_KEY}={sid}"));
    }
    out
}

/// Single-line, sanitized, at most [`MAX_MSG`] bytes, base64 (standard, padded). `None` when
/// nothing is left. Controls and line separators become spaces (the parser would drop the
/// whole report for one), invisible and bidi characters go (`program::sanitize`).
fn encode_msg(text: &str) -> Option<String> {
    let single_line: String = text
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = twenty2nd_term::program::sanitize(&single_line)?;
    let mut cut = clean.trim();
    if cut.len() > MAX_MSG {
        let mut end = MAX_MSG;
        while !cut.is_char_boundary(end) {
            end -= 1;
        }
        cut = cut[..end].trim_end();
    }
    (!cut.is_empty()).then(|| STANDARD.encode(cut))
}

/// Read `fd` to end of file, keeping at most `max` bytes, giving up at `deadline`. `None` when
/// the input was larger than `max`, the deadline passed first, or a read failed. Past `max` the
/// rest is still read and discarded until end of file (or the deadline), so the writer (the
/// agent) never sees a broken pipe because the hook exited early. Never changes the
/// descriptor's flags (stdin may be shared with the agent).
#[cfg(unix)]
pub fn read_bounded(
    fd: std::os::fd::RawFd,
    max: usize,
    deadline: std::time::Instant,
) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut over = false;
    read_until_eof(fd, deadline, |bytes| {
        if !over && out.len() + bytes.len() <= max {
            out.extend_from_slice(bytes);
        } else {
            over = true;
            out = Vec::new();
        }
    })?;
    (!over).then_some(out)
}

/// Read and discard `fd` until end of file or `deadline`, so a writer finishing its write
/// does not get `EPIPE`. Does nothing when `fd` is a terminal (a person running the command by
/// hand would otherwise wait for the deadline).
#[cfg(unix)]
pub fn drain(fd: std::os::fd::RawFd, deadline: std::time::Instant) {
    // SAFETY: isatty only inspects the descriptor.
    if unsafe { libc::isatty(fd) } == 1 {
        return;
    }
    let _ = read_until_eof(fd, deadline, |_| {});
}

/// Feed every chunk read from `fd` to `sink` until end of file (`Some`), the deadline or a
/// read error (`None`).
#[cfg(unix)]
fn read_until_eof(
    fd: std::os::fd::RawFd,
    deadline: std::time::Instant,
    mut sink: impl FnMut(&[u8]),
) -> Option<()> {
    use std::io::{Error, ErrorKind};
    use std::time::Instant;
    let mut chunk = [0u8; 16384];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let ms = i32::try_from(left.as_millis() + 1).unwrap_or(i32::MAX);
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd for the duration of the call.
        let ready = unsafe { libc::poll(&mut pfd, 1, ms) };
        if ready < 0 {
            if Error::last_os_error().kind() == ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        if ready == 0 {
            continue;
        }
        // SAFETY: `chunk` is valid for its whole length.
        let n = unsafe { libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len()) };
        if n < 0 {
            match Error::last_os_error().kind() {
                ErrorKind::Interrupted | ErrorKind::WouldBlock => continue,
                _ => return None,
            }
        }
        let n = usize::try_from(n).ok()?;
        if n == 0 {
            return Some(());
        }
        sink(&chunk[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_term::program::{parse_report, BlockKind, ProgramState, Record, Report};

    fn claude_json(fields: &str) -> Vec<u8> {
        format!(r#"{{"session_id":"s","transcript_path":"/t","cwd":"/c",{fields}}}"#).into_bytes()
    }

    fn record(
        state: ProgramState,
        kind: Option<BlockKind>,
        app: &str,
        msg: Option<&str>,
    ) -> Report {
        Report::Set(Record {
            id: None,
            state,
            kind,
            progress: None,
            app: Some(app.to_owned()),
            title: None,
            msg: msg.map(str::to_owned),
        })
    }

    fn parsed(body: &str) -> Report {
        parse_report(body).unwrap_or_else(|e| panic!("{body:?} rejected: {e:?}"))
    }

    use BlockKind::{Permission, Question};
    use ProgramState::{Blocked, Done, Error, Working};

    /// Every row of the spike's Claude table: (payload fields, expected report).
    fn claude_rows() -> Vec<(&'static str, Option<Report>)> {
        let working = Some(record(Working, None, "claude", None));
        vec![
            (
                r#""hook_event_name":"UserPromptSubmit","prompt":"secret""#,
                working.clone(),
            ),
            (
                r#""hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"ls"}"#,
                working.clone(),
            ),
            (
                r#""hook_event_name":"PreToolUse","tool_name":"AskUserQuestion""#,
                Some(record(Blocked, Some(Question), "claude", None)),
            ),
            (
                r#""hook_event_name":"PostToolUse","tool_name":"Bash""#,
                working.clone(),
            ),
            (
                r#""hook_event_name":"PostToolUseFailure","tool_name":"Bash""#,
                working,
            ),
            (
                r#""hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"rm -rf x","description":"Remove x"}"#,
                Some(record(
                    Blocked,
                    Some(Permission),
                    "claude",
                    Some("Allow Bash?"),
                )),
            ),
            (
                r#""hook_event_name":"PermissionRequest","tool_input":{"description":"Remove x"}"#,
                Some(record(
                    Blocked,
                    Some(Permission),
                    "claude",
                    Some("Remove x"),
                )),
            ),
            (
                r#""hook_event_name":"Notification","notification_type":"permission_prompt","message":"Claude needs your permission to use Bash""#,
                Some(record(
                    Blocked,
                    Some(Permission),
                    "claude",
                    Some("Claude needs your permission to use Bash"),
                )),
            ),
            (
                r#""hook_event_name":"Notification","notification_type":"elicitation_dialog","message":"Pick one""#,
                Some(record(Blocked, Some(Question), "claude", Some("Pick one"))),
            ),
            (
                r#""hook_event_name":"Notification","notification_type":"elicitation_url_dialog","message":"Open a page""#,
                Some(record(
                    Blocked,
                    Some(Question),
                    "claude",
                    Some("Open a page"),
                )),
            ),
            (
                r#""hook_event_name":"Elicitation","message":"Server asks""#,
                Some(record(
                    Blocked,
                    Some(Question),
                    "claude",
                    Some("Server asks"),
                )),
            ),
            (
                r#""hook_event_name":"Notification","notification_type":"idle_prompt","message":"Claude is waiting for your input""#,
                None,
            ),
            (
                r#""hook_event_name":"Notification","notification_type":"auth_success","message":"ok""#,
                None,
            ),
            (
                r#""hook_event_name":"Stop","last_assistant_message":"secret","stop_hook_active":false"#,
                Some(record(Done, None, "claude", None)),
            ),
            (
                r#""hook_event_name":"StopFailure","error":"rate_limit","last_assistant_message":"secret""#,
                Some(record(Error, None, "claude", Some("rate_limit"))),
            ),
            (
                r#""hook_event_name":"SessionEnd","reason":"other""#,
                Some(Report::Clear { id: None }),
            ),
            (
                r#""hook_event_name":"SessionStart","source":"startup""#,
                None,
            ),
            (r#""hook_event_name":"PreCompact""#, None),
        ]
    }

    #[test]
    fn claude_events_map_to_states() {
        for (fields, want) in claude_rows() {
            let got = report_for(HookTool::Claude, None, &claude_json(fields));
            assert_eq!(got.as_deref().map(parsed), want, "row {fields}");
        }
    }

    #[test]
    fn report_parses_back() {
        for (fields, want) in claude_rows() {
            let Some(body) = report_for(HookTool::Claude, None, &claude_json(fields)) else {
                continue;
            };
            assert!(
                !body.contains('\x1b') && !body.starts_with("7501"),
                "{body:?}"
            );
            assert_eq!(Some(parsed(&body)), want, "row {fields}");
            // Prompt, tool input and assistant text never reach the report.
            assert!(!body.contains("secret") && !body.contains("rm -rf"));
        }
        let codex = report_for(
            HookTool::Codex,
            None,
            br#"{"type":"agent-turn-complete","thread-id":"t","turn-id":"1","cwd":"/c","input-messages":["hi"],"last-assistant-message":"secret"}"#,
        )
        .expect("codex report");
        assert_eq!(parsed(&codex), record(Done, None, "codex", None));
        assert!(!codex.contains("secret"));
    }

    #[test]
    fn event_argument_overrides_the_payload() {
        let payload = claude_json(r#""hook_event_name":"Stop""#);
        let body = report_for(HookTool::Claude, Some("UserPromptSubmit"), &payload).unwrap();
        assert_eq!(parsed(&body), record(Working, None, "claude", None));
        assert_eq!(
            report_for(
                HookTool::Codex,
                Some("other"),
                br#"{"type":"agent-turn-complete"}"#
            ),
            None
        );
        assert_eq!(
            report_for(HookTool::Codex, None, br#"{"type":"approval"}"#),
            None
        );
    }

    #[test]
    fn permission_message_is_base64_and_sanitized() {
        // Controls and line separators become spaces, bidi / invisible characters go.
        let payload = serde_json::json!({
            "hook_event_name": "PermissionRequest",
            "tool_name": "Ba\u{202E}sh\u{200B}\nrm\u{2028}x\u{1b}[31m",
        })
        .to_string();
        let body = report_for(HookTool::Claude, None, payload.as_bytes()).unwrap();
        let encoded = body.split(":msg=").nth(1).expect("msg pair");
        let decoded = String::from_utf8(STANDARD.decode(encoded).unwrap()).unwrap();
        assert_eq!(decoded, "Allow Bash rm x [31m?");
        assert_eq!(
            parsed(&body),
            record(
                Blocked,
                Some(Permission),
                "claude",
                Some("Allow Bash rm x [31m?")
            )
        );

        // A long multi-byte message is cut to 2048 bytes on a char boundary.
        let long = "é".repeat(3000);
        let payload = serde_json::json!({
            "hook_event_name": "Notification",
            "notification_type": "permission_prompt",
            "message": long,
        })
        .to_string();
        let body = report_for(HookTool::Claude, None, payload.as_bytes()).unwrap();
        let Report::Set(rec) = parsed(&body) else {
            panic!("set")
        };
        let msg = rec.msg.expect("msg");
        assert_eq!(msg.len(), MAX_MSG);
        assert!(msg.chars().all(|c| c == 'é'));

        // Nothing left after sanitizing: no msg pair at all.
        let payload = serde_json::json!({
            "hook_event_name": "Notification",
            "notification_type": "permission_prompt",
            "message": "\u{200B}\n\u{FEFF}",
        })
        .to_string();
        let body = report_for(HookTool::Claude, None, payload.as_bytes()).unwrap();
        assert_eq!(body, "state=blocked:kind=permission:app=claude");
    }

    #[test]
    fn oversized_payload_gives_none() {
        let pad = "x".repeat(MAX_STDIN);
        let payload = claude_json(&format!(r#""hook_event_name":"Stop","pad":"{pad}""#));
        assert!(payload.len() > MAX_STDIN);
        assert_eq!(report_for(HookTool::Claude, None, &payload), None);

        // Codex argv carries the turn's text: up to MAX_ARGV still reports.
        let codex = |pad: usize| {
            format!(
                r#"{{"type":"agent-turn-complete","last-assistant-message":"{}"}}"#,
                "x".repeat(pad)
            )
        };
        let big = codex(200_000);
        let body = report_for(HookTool::Codex, None, big.as_bytes()).expect("200 KB codex");
        assert_eq!(parsed(&body), record(Done, None, "codex", None));
        let huge = codex(MAX_ARGV);
        assert!(huge.len() > MAX_ARGV);
        assert_eq!(report_for(HookTool::Codex, None, huge.as_bytes()), None);
    }

    #[test]
    fn malformed_json_gives_none() {
        for payload in [
            &b""[..],
            b"garbage",
            b"{\"hook_event_name\":\"Stop\"",
            b"[\"Stop\"]",
            b"\"Stop\"",
            b"{\"hook_event_name\":42}",
            b"{}",
            b"\xff\xfe{}",
        ] {
            assert_eq!(
                report_for(HookTool::Claude, None, payload),
                None,
                "{payload:?}"
            );
            assert_eq!(
                report_for(HookTool::Codex, None, payload),
                None,
                "{payload:?}"
            );
        }
        // A Notification without its type reports nothing.
        let payload = claude_json(r#""hook_event_name":"Notification","message":"m""#);
        assert_eq!(report_for(HookTool::Claude, None, &payload), None);
    }

    /// F1: the conversation id rides along as `sid=` when it is a canonical uuid, and the
    /// report still parses to the same state.
    #[test]
    fn conversation_id_is_reported_only_as_a_uuid() {
        use crate::resume::{update_of, ResumeUpdate};
        use twenty2nd_proto::{AgentKind, ResumeRef};
        const ID: &str = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";
        let claude = |sid: &str, event: &str| {
            serde_json::json!({ "session_id": sid, "hook_event_name": event }).to_string()
        };
        let body = report_for(HookTool::Claude, None, claude(ID, "Stop").as_bytes()).unwrap();
        assert_eq!(body, format!("state=done:app=claude:sid={ID}"));
        assert_eq!(parsed(&body), record(Done, None, "claude", None));
        assert_eq!(
            update_of(&parsed(&body), &body),
            ResumeUpdate::Set(ResumeRef {
                agent: AgentKind::Claude,
                id: ResumeId::parse(ID).unwrap(),
            })
        );
        // SessionEnd clears, naming no conversation.
        let body = report_for(HookTool::Claude, None, claude(ID, "SessionEnd").as_bytes()).unwrap();
        assert_eq!(body, "state=clear:app=claude");
        // Anything but a canonical uuid never reaches the body.
        for bad in [
            "s",
            "x:state=clear",
            "$(touch /tmp/p)",
            "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f; rm -rf ~",
            "--dangerously-skip-permissions",
        ] {
            let body = report_for(HookTool::Claude, None, claude(bad, "Stop").as_bytes()).unwrap();
            assert_eq!(body, "state=done:app=claude", "{bad}");
        }
        let codex = serde_json::json!({ "type": "agent-turn-complete", "thread-id": ID });
        let body = report_for(HookTool::Codex, None, codex.to_string().as_bytes()).unwrap();
        assert_eq!(body, format!("state=done:app=codex:sid={ID}"));
        assert_eq!(parsed(&body), record(Done, None, "codex", None));
    }

    #[test]
    fn tool_names_parse() {
        assert_eq!(HookTool::from_arg("claude"), Some(HookTool::Claude));
        assert_eq!(HookTool::from_arg("codex"), Some(HookTool::Codex));
        assert_eq!(HookTool::from_arg("Claude"), None);
    }

    #[cfg(unix)]
    mod read {
        use super::super::read_bounded;
        use std::io::Write;
        use std::os::fd::AsRawFd;
        use std::os::unix::net::UnixStream;
        use std::time::{Duration, Instant};

        #[test]
        fn reads_to_eof_within_the_cap() {
            let (mut w, r) = UnixStream::pair().unwrap();
            w.write_all(b"hello").unwrap();
            drop(w);
            let deadline = Instant::now() + Duration::from_secs(5);
            assert_eq!(
                read_bounded(r.as_raw_fd(), 5, deadline).as_deref(),
                Some(&b"hello"[..])
            );
        }

        #[test]
        fn over_the_cap_is_none() {
            let (mut w, r) = UnixStream::pair().unwrap();
            w.write_all(b"hello!").unwrap();
            drop(w);
            let deadline = Instant::now() + Duration::from_secs(5);
            assert_eq!(read_bounded(r.as_raw_fd(), 5, deadline), None);
        }

        /// A writer of far more than the cap finishes its `write_all` (no EPIPE): the reader
        /// drains the rest, then reports "too large".
        #[test]
        fn over_the_cap_is_drained_to_eof() {
            let (mut w, r) = UnixStream::pair().unwrap();
            let writer = std::thread::spawn(move || {
                w.write_all(&vec![b'x'; 300_000]).expect("whole write");
            });
            let deadline = Instant::now() + Duration::from_secs(5);
            assert_eq!(read_bounded(r.as_raw_fd(), 1000, deadline), None);
            writer.join().expect("writer finished");
        }

        #[test]
        fn drain_reads_to_eof() {
            let (mut w, r) = UnixStream::pair().unwrap();
            let writer = std::thread::spawn(move || {
                w.write_all(&vec![b'x'; 300_000]).expect("whole write");
            });
            super::super::drain(r.as_raw_fd(), Instant::now() + Duration::from_secs(5));
            writer.join().expect("writer finished");
            let mut rest = [0u8; 1];
            assert_eq!(
                std::io::Read::read(&mut &r, &mut rest).unwrap(),
                0,
                "at EOF"
            );
        }

        #[test]
        fn a_writer_that_never_closes_hits_the_deadline() {
            let (mut w, r) = UnixStream::pair().unwrap();
            w.write_all(b"{\"partial\":").unwrap();
            let start = Instant::now();
            assert_eq!(
                read_bounded(r.as_raw_fd(), 100, start + Duration::from_millis(150)),
                None
            );
            assert!(start.elapsed() < Duration::from_secs(1));
            drop(w);
        }
    }
}

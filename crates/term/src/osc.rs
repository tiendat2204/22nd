//! Side scanner for the sequences alacritty_terminal ignores (OSC 7 / 133 / 9;9 shell marks,
//! OSC 7501 program status, OSC 9;4 progress, OSC 9 / 777 notifications) plus RIS, and the
//! shell state derived from the marks. Pure code: no I/O. Everything read here is untrusted.

use crate::program::{self, Progress94, Report, TermNotice};

/// One shell-integration mark found in the raw output stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellMark {
    /// OSC 7 (decoded) or OSC 9;9.
    Cwd(String),
    /// OSC 133;A.
    PromptStart,
    /// OSC 133;B (prompt ended, user types).
    CommandStart,
    /// OSC 133;C (not emitted by our PowerShell script; accepted).
    CommandExecuted,
    /// OSC 133;D[;code].
    CommandFinished(Option<i32>),
}

/// Something the side scanner found in the output stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanEvent {
    /// OSC 7 / 133 / 9;9.
    Shell(ShellMark),
    /// OSC 7501 (rejected reports are dropped).
    Program(Report),
    /// OSC 9;4.
    Progress(Progress94),
    /// OSC 9 text / OSC 777 notify.
    Notice(TermNotice),
    /// RIS (`ESC c`) in ground state.
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShellPhase {
    #[default]
    Unknown,
    Prompt,
    Input,
    Running,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShellState {
    pub cwd: Option<String>,
    pub phase: ShellPhase,
    pub last_exit: Option<i32>,
    /// At least one 133 mark seen: the shell is integrated.
    pub integrated: bool,
}

impl ShellState {
    pub fn apply(&mut self, mark: &ShellMark) {
        match mark {
            ShellMark::Cwd(p) => {
                self.cwd = Some(p.clone());
                return;
            }
            ShellMark::PromptStart => self.phase = ShellPhase::Prompt,
            ShellMark::CommandStart => self.phase = ShellPhase::Input,
            ShellMark::CommandExecuted => self.phase = ShellPhase::Running,
            ShellMark::CommandFinished(code) => {
                self.phase = ShellPhase::Unknown;
                self.last_exit = *code;
            }
        }
        self.integrated = true;
    }
}

const MAX_PAYLOAD: usize = 4096;
/// Max chars of a notice's title or body (`twenty2nd_notify::notifier::MAX_TEXT`).
const MAX_NOTICE_CHARS: usize = 80;
const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum St {
    Ground,
    /// Saw ESC outside an OSC.
    Esc,
    /// Inside `ESC ]`, collecting the payload.
    Osc,
    /// Saw ESC inside the payload (maybe the start of ST).
    OscEsc,
    /// Payload too long: drop until the terminator.
    Overflow,
    OverflowEsc,
}

/// Incremental: sequences may be split across chunks; `ESC ] .. (BEL | ESC \)` only; payload
/// capped at 4096 bytes (longer ones dropped, scanner resyncs); other OSCs ignored.
pub struct OscScanner {
    st: St,
    buf: Vec<u8>,
    /// Last 9;4 percentage emitted (0 when none, or after `9;4;0` / RIS): a bare `9;4;4`
    /// keeps it, as in ConEmu / Ghostty.
    last_pr: u8,
}

impl Default for OscScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl OscScanner {
    pub fn new() -> Self {
        Self {
            st: St::Ground,
            buf: Vec::new(),
            last_pr: 0,
        }
    }

    /// Shell marks only (the Windows port's view of [`feed_events`](Self::feed_events)).
    pub fn feed(&mut self, bytes: &[u8], out: &mut Vec<ShellMark>) {
        self.scan(bytes, |_, e| {
            if let ScanEvent::Shell(m) = e {
                out.push(m);
            }
        });
    }

    /// Every event in `bytes`, each with the offset just past its terminator in `bytes`, so a
    /// caller can feed the terminal up to that point before applying it.
    pub fn feed_events(&mut self, bytes: &[u8], out: &mut Vec<(usize, ScanEvent)>) {
        self.scan(bytes, |end, e| out.push((end, e)));
    }

    fn scan(&mut self, bytes: &[u8], mut emit: impl FnMut(usize, ScanEvent)) {
        for (i, &b) in bytes.iter().enumerate() {
            let end = i + 1;
            self.st = match (self.st, b) {
                (St::Ground | St::Esc, ESC) => St::Esc,
                (St::Esc, b']') => {
                    self.buf.clear();
                    St::Osc
                }
                // RIS. As in vte, an `ESC` inside an OSC ends it, so `ESC c` there (the payload
                // dropped, normal or overflowed) is RIS too.
                (St::Esc | St::OscEsc | St::OverflowEsc, b'c') => {
                    self.buf.clear();
                    self.last_pr = 0;
                    emit(end, ScanEvent::Reset);
                    St::Ground
                }
                (St::Ground | St::Esc, _) => St::Ground,

                (St::Osc, BEL) => self.finish(end, &mut emit),
                (St::Osc, ESC) => St::OscEsc,
                // CAN / SUB abort the sequence.
                (St::Osc, 0x18 | 0x1a) => St::Ground,
                (St::Osc, _) => {
                    if self.buf.len() >= MAX_PAYLOAD {
                        self.buf.clear();
                        St::Overflow
                    } else {
                        self.buf.push(b);
                        St::Osc
                    }
                }
                (St::OscEsc, b'\\') => self.finish(end, &mut emit),
                (St::OscEsc, b']') => {
                    self.buf.clear();
                    St::Osc
                }
                (St::OscEsc, ESC) => St::Esc,
                (St::OscEsc, _) => {
                    self.buf.clear();
                    St::Ground
                }

                (St::Overflow, BEL) => St::Ground,
                (St::Overflow, ESC) => St::OverflowEsc,
                (St::Overflow, 0x18 | 0x1a) => St::Ground,
                (St::Overflow, _) => St::Overflow,
                (St::OverflowEsc, b'\\') => St::Ground,
                (St::OverflowEsc, b']') => {
                    self.buf.clear();
                    St::Osc
                }
                (St::OverflowEsc, ESC) => St::OverflowEsc,
                (St::OverflowEsc, _) => St::Ground,
            };
        }
    }

    fn finish(&mut self, end: usize, emit: &mut impl FnMut(usize, ScanEvent)) -> St {
        if let Some(e) = parse_payload(&self.buf, self.last_pr) {
            if let ScanEvent::Progress(p) = &e {
                self.last_pr = match *p {
                    Progress94::Remove => 0,
                    Progress94::Set(pr) | Progress94::Paused(pr) | Progress94::Error(Some(pr)) => {
                        pr
                    }
                    Progress94::Error(None) | Progress94::Indeterminate => self.last_pr,
                };
            }
            emit(end, e);
        }
        self.buf.clear();
        St::Ground
    }
}

/// `last_pr`: the pr a bare `9;4;4` keeps.
fn parse_payload(p: &[u8], last_pr: u8) -> Option<ScanEvent> {
    if let Some(m) = parse_shell_mark(p) {
        return Some(ScanEvent::Shell(m));
    }
    let s = std::str::from_utf8(p).ok()?;
    let (ps, rest) = s.split_once(';')?;
    match ps {
        // Rejected reports are dropped silently.
        "7501" => program::parse_report(rest).ok().map(ScanEvent::Program),
        "9" => parse_osc9(rest, last_pr),
        "777" => parse_osc777(rest),
        _ => None,
    }
}

/// `9;4;st[;pr]` -> progress; `9;<n>[;…]` (ConEmu codes, incl. an empty `9;9;`) -> nothing;
/// any other text -> a notice.
fn parse_osc9(rest: &str, last_pr: u8) -> Option<ScanEvent> {
    if let Some(args) = rest.strip_prefix("4;") {
        return parse_progress94(args, last_pr).map(ScanEvent::Progress);
    }
    let first = rest.split(';').next().unwrap_or(rest);
    if is_number(first) {
        return None;
    }
    notice(None, rest).map(ScanEvent::Notice)
}

/// `st[;pr[;…]]`: st 0–4, pr clamped to 0–100 (missing or not a number: 0 for Set,
/// `last_pr` for Paused, `None` for Error).
fn parse_progress94(args: &str, last_pr: u8) -> Option<Progress94> {
    let mut it = args.split(';');
    let st = it.next()?;
    let pr = it.next().filter(|p| is_number(p)).map(|p| {
        // All digits: only overflow can fail, and that is above 100 anyway.
        p.parse::<u64>().unwrap_or(u64::MAX).min(100) as u8
    });
    Some(match st {
        "0" => Progress94::Remove,
        "1" => Progress94::Set(pr.unwrap_or(0)),
        "2" => Progress94::Error(pr),
        "3" => Progress94::Indeterminate,
        "4" => Progress94::Paused(pr.unwrap_or(last_pr)),
        _ => return None,
    })
}

/// `notify;title;body` (the body may hold `;`); other 777 commands -> nothing.
fn parse_osc777(rest: &str) -> Option<ScanEvent> {
    let args = rest.strip_prefix("notify;")?;
    let (title, body) = args.split_once(';').unwrap_or((args, ""));
    notice(Some(title), body).map(ScanEvent::Notice)
}

/// Sanitized and cut notice; `None` when any part holds a control character or nothing is
/// left to show.
fn notice(title: Option<&str>, body: &str) -> Option<TermNotice> {
    let clean = |t: &str| program::sanitize(t).map(|t| t.chars().take(MAX_NOTICE_CHARS).collect());
    let title: Option<String> = match title {
        Some(t) => Some(clean(t)?).filter(|t: &String| !t.is_empty()),
        None => None,
    };
    let body: String = clean(body)?;
    (title.is_some() || !body.is_empty()).then_some(TermNotice { title, body })
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn parse_shell_mark(p: &[u8]) -> Option<ShellMark> {
    let s = std::str::from_utf8(p).ok()?;
    let (ps, rest) = s.split_once(';')?;
    match ps {
        "7" => is_local_osc7(rest)
            .then(|| parse_osc7(rest))
            .flatten()
            .map(ShellMark::Cwd),
        // ConEmu's cwd carries no host, so a remote shell (ssh) could set a local cwd with it:
        // only the Windows shells, whose integration sends it, are trusted with it.
        "9" if cfg!(windows) => {
            let path = rest.strip_prefix("9;")?;
            let path = match path.strip_prefix('"') {
                Some(q) => q.strip_suffix('"').unwrap_or(q),
                None => path,
            };
            (!path.is_empty()).then(|| ShellMark::Cwd(path.to_string()))
        }
        "133" => {
            let mut it = rest.split(';');
            match it.next()? {
                "A" => Some(ShellMark::PromptStart),
                "B" => Some(ShellMark::CommandStart),
                "C" => Some(ShellMark::CommandExecuted),
                "D" => Some(ShellMark::CommandFinished(it.next().and_then(|c| {
                    // Clamp codes outside i32; u32-style codes wrap as on Windows.
                    let c = c.trim();
                    c.parse::<i32>()
                        .ok()
                        .or_else(|| c.parse::<u32>().ok().map(|u| u as i32))
                        .or_else(|| {
                            c.parse::<i64>()
                                .ok()
                                .map(|v| v.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
                        })
                }))),
                _ => None,
            }
        }
        _ => None,
    }
}

/// True when the OSC 7 URI names this machine: empty host, `localhost`, or the machine
/// hostname (`gethostname`, or `COMPUTERNAME` / `HOSTNAME` when set; a `.local` suffix on
/// either side is ignored, as zsh's `$HOST` on macOS has it). Remote (ssh) cwds are not usable.
fn is_local_osc7(uri: &str) -> bool {
    let Some(rest) = uri.get(7..) else {
        return true; // parse_osc7 rejects it anyway
    };
    let host = &rest[..rest.find('/').unwrap_or(rest.len())];
    host.is_empty()
        || host.eq_ignore_ascii_case("localhost")
        || ["COMPUTERNAME", "HOSTNAME"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .chain(machine_hostname().map(str::to_owned))
            .any(|h| same_host(&h, host))
}

/// Host names equal ignoring ASCII case and one trailing `.local` on either side.
fn same_host(a: &str, b: &str) -> bool {
    fn bare(h: &str) -> &str {
        let n = h.len();
        if n > 6 && h.is_char_boundary(n - 6) && h[n - 6..].eq_ignore_ascii_case(".local") {
            &h[..n - 6]
        } else {
            h
        }
    }
    let (a, b) = (bare(a), bare(b));
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

/// `gethostname(3)`, read once.
#[cfg(unix)]
fn machine_hostname() -> Option<&'static str> {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let mut buf = [0u8; 256];
        // SAFETY: gethostname writes at most `buf.len()` bytes into a valid buffer.
        if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
            return None;
        }
        let end = buf.iter().position(|&b| b == 0)?;
        std::str::from_utf8(&buf[..end])
            .ok()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    })
    .as_deref()
}

#[cfg(not(unix))]
fn machine_hostname() -> Option<&'static str> {
    None
}

/// `file://host/C:/Users/x%20y` -> `C:\Users\x y`; `file://host/Users/x` -> `/Users/x`;
/// `file:///c%3A/a` -> `C:\a`. Rejects non-file schemes and bad percent-escapes.
pub fn parse_osc7(uri: &str) -> Option<String> {
    let scheme = uri.get(..7)?;
    if !scheme.eq_ignore_ascii_case("file://") {
        return None;
    }
    let rest = &uri[7..];
    let path = &rest[rest.find('/')?..];
    let path = &path[..path.find(['?', '#']).unwrap_or(path.len())];
    let bytes = path.as_bytes();
    let mut dec = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = path.get(i + 1..i + 3)?;
            if !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            dec.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            dec.push(bytes[i]);
            i += 1;
        }
    }
    let dec = String::from_utf8(dec).ok()?;
    if dec.chars().any(|c| c.is_control()) {
        return None;
    }
    let b = dec.as_bytes();
    if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        let drive = (b[1] as char).to_ascii_uppercase();
        let tail = &dec[3..];
        let tail = if tail.is_empty() { "/" } else { tail };
        return Some(format!("{drive}:{}", tail.replace('/', "\\")));
    }
    Some(dec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(chunks: &[&[u8]]) -> Vec<ShellMark> {
        let mut s = OscScanner::new();
        let mut out = Vec::new();
        for c in chunks {
            s.feed(c, &mut out);
        }
        out
    }

    /// Every input the tests in this module feed the scanner, as chunks.
    fn corpus() -> Vec<Vec<Vec<u8>>> {
        let one = |b: &[u8]| vec![b.to_vec()];
        let mut long = b"\x1b]7;file://localhost/".to_vec();
        long.extend(std::iter::repeat_n(b'a', 5000));
        long.extend_from_slice(b"\x07\x1b]133;A\x07");
        let mut cap = b"\x1b]7;file://localhost/".to_vec();
        cap.extend(std::iter::repeat_n(b'a', MAX_PAYLOAD - 19));
        cap.push(0x07);
        let split = b"ab\x1b]7;file://localhost/C:/a\x1b\\cd\x1b]133;D;2\x07";
        vec![
            one(b"\x1b]9;9;\"C:\\Users\\x y\"\x07"),
            one(b"\x1b]9;9;C:\\a\x07"),
            one(b"\x1b]133;A\x07x\x1b]133;B\x1b\\\x1b]133;C\x07"),
            one(b"\x1b]133;D\x07\x1b]133;D;1\x07\x1b]133;D;0\x1b\\"),
            split.chunks(1).map(<[u8]>::to_vec).collect(),
            vec![long],
            vec![cap],
            one(b"\x1b]0;title\x07\x1b]8;;http://x\x1b\\link\x1b]8;;\x1b\\\x1b]133;A\x07"),
            one(b"\x1b]7;file://some.remote.example/home/x\x07"),
            one(b"\x1b]7;file:///home/x\x07\x1b]7;file://LocalHost/y\x07"),
            one(b"\x1b]133;D;4294967295\x07\x1b]133;D;99999999999999\x07"),
            one(b"\x1b]7;file://localhost/x\x18\x1b]133;B\x07"),
        ]
    }

    #[test]
    fn feed_matches_feed_events_shell_marks() {
        for chunks in corpus() {
            let mut a = OscScanner::new();
            let mut b = OscScanner::new();
            let mut marks = Vec::new();
            let mut events = Vec::new();
            for c in &chunks {
                a.feed(c, &mut marks);
                b.feed_events(c, &mut events);
            }
            let from_events: Vec<ShellMark> = events
                .into_iter()
                .filter_map(|(_, e)| match e {
                    ScanEvent::Shell(m) => Some(m),
                    _ => None,
                })
                .collect();
            assert_eq!(marks, from_events);
        }
    }

    #[test]
    fn feed_events_offsets_point_past_terminator() {
        let data = b"ab\x1b]133;A\x07cd\x1b]133;B\x1b\\e";
        let mut s = OscScanner::new();
        let mut out = Vec::new();
        s.feed_events(data, &mut out);
        assert_eq!(
            out,
            vec![
                (10, ScanEvent::Shell(ShellMark::PromptStart)),
                (21, ScanEvent::Shell(ShellMark::CommandStart)),
            ]
        );
        assert_eq!(data[9], 0x07);
        assert_eq!(&data[19..21], b"\x1b\\");
        // Split: the offset is within the chunk that holds the terminator.
        let mut s = OscScanner::new();
        let mut out = Vec::new();
        s.feed_events(b"x\x1b]133;", &mut out);
        assert!(out.is_empty());
        s.feed_events(b"D;7\x07yy", &mut out);
        assert_eq!(
            out,
            vec![(4, ScanEvent::Shell(ShellMark::CommandFinished(Some(7))))]
        );
    }

    #[test]
    fn osc7_windows_drive_path() {
        assert_eq!(
            parse_osc7("file://host/C:/Users/x%20y").as_deref(),
            Some(r"C:\Users\x y")
        );
        assert_eq!(parse_osc7("file:///c%3A/a").as_deref(), Some(r"C:\a"));
    }

    #[test]
    fn osc7_percent_decoding_utf8() {
        assert_eq!(
            parse_osc7("file://h/C:/T%C3%A0i%20li%E1%BB%87u").as_deref(),
            Some(r"C:\Tài liệu")
        );
    }

    #[test]
    fn osc7_unix_path_kept() {
        assert_eq!(
            parse_osc7("file://host/Users/x").as_deref(),
            Some("/Users/x")
        );
    }

    #[test]
    fn osc7_rejects_http() {
        assert_eq!(parse_osc7("http://host/a"), None);
        assert_eq!(parse_osc7(""), None);
    }

    #[test]
    fn osc7_rejects_bad_escape() {
        assert_eq!(parse_osc7("file://h/a%zz"), None);
        assert_eq!(parse_osc7("file://h/a%2"), None);
        assert_eq!(parse_osc7("file://h/a%FF"), None);
    }

    /// Windows only: elsewhere a ConEmu cwd (no host) could come from a remote shell.
    #[test]
    fn osc9_9_quoted_and_unquoted() {
        let cwd = |p: &str| {
            if cfg!(windows) {
                vec![ShellMark::Cwd(p.into())]
            } else {
                vec![]
            }
        };
        assert_eq!(
            scan(&[b"\x1b]9;9;\"C:\\Users\\x y\"\x07"]),
            cwd(r"C:\Users\x y")
        );
        assert_eq!(scan(&[b"\x1b]9;9;C:\\a\x07"]), cwd(r"C:\a"));
    }

    #[test]
    fn osc7_host_is_the_machine_hostname() {
        assert!(same_host("Mac.local", "mac"));
        assert!(same_host("mac", "MAC.LOCAL"));
        assert!(!same_host("mac", "mac.example.com"));
        assert!(!same_host(".local", ""));
        assert!(!is_local_osc7("file://some.remote.example/x"));
        if let Some(h) = machine_hostname() {
            let bare = h.strip_suffix(".local").unwrap_or(h);
            for host in [h.to_owned(), bare.to_owned(), format!("{bare}.local")] {
                assert!(is_local_osc7(&format!("file://{host}/x")), "{host}");
            }
        }
    }

    #[test]
    fn osc133_marks_bel_and_st_terminated() {
        assert_eq!(
            scan(&[b"\x1b]133;A\x07x\x1b]133;B\x1b\\\x1b]133;C\x07"]),
            vec![
                ShellMark::PromptStart,
                ShellMark::CommandStart,
                ShellMark::CommandExecuted
            ]
        );
    }

    #[test]
    fn osc133_d_with_and_without_code() {
        assert_eq!(
            scan(&[b"\x1b]133;D\x07\x1b]133;D;1\x07\x1b]133;D;0\x1b\\"]),
            vec![
                ShellMark::CommandFinished(None),
                ShellMark::CommandFinished(Some(1)),
                ShellMark::CommandFinished(Some(0))
            ]
        );
    }

    #[test]
    fn split_across_chunks_byte_by_byte() {
        let data = b"ab\x1b]7;file://localhost/C:/a\x1b\\cd\x1b]133;D;2\x07";
        let chunks: Vec<&[u8]> = data.chunks(1).collect();
        assert_eq!(
            scan(&chunks),
            vec![
                ShellMark::Cwd(r"C:\a".into()),
                ShellMark::CommandFinished(Some(2))
            ]
        );
    }

    #[test]
    fn oversized_payload_dropped_then_resync() {
        let mut data = b"\x1b]7;file://localhost/".to_vec();
        data.extend(std::iter::repeat_n(b'a', 5000));
        data.extend_from_slice(b"\x07\x1b]133;A\x07");
        assert_eq!(scan(&[&data]), vec![ShellMark::PromptStart]);
        // Exactly at the cap still works.
        let mut ok = b"\x1b]7;file://localhost/".to_vec();
        ok.extend(std::iter::repeat_n(b'a', MAX_PAYLOAD - 19));
        ok.push(0x07);
        assert_eq!(scan(&[&ok]).len(), 1);
    }

    #[test]
    fn other_osc_ignored() {
        assert_eq!(
            scan(&[b"\x1b]0;title\x07\x1b]8;;http://x\x1b\\link\x1b]8;;\x1b\\\x1b]133;A\x07"]),
            vec![ShellMark::PromptStart]
        );
    }

    #[test]
    fn state_cycle() {
        let mut s = ShellState::default();
        assert!(!s.integrated);
        s.apply(&ShellMark::PromptStart);
        assert_eq!(s.phase, ShellPhase::Prompt);
        assert!(s.integrated);
        s.apply(&ShellMark::CommandStart);
        assert_eq!(s.phase, ShellPhase::Input);
        s.apply(&ShellMark::CommandExecuted);
        assert_eq!(s.phase, ShellPhase::Running);
        s.apply(&ShellMark::CommandFinished(Some(1)));
        assert_eq!(s.last_exit, Some(1));
        assert_ne!(s.phase, ShellPhase::Running);
    }

    #[test]
    fn cwd_kept_when_marks_lack_it() {
        let mut s = ShellState::default();
        s.apply(&ShellMark::Cwd("/a".into()));
        assert!(!s.integrated);
        s.apply(&ShellMark::PromptStart);
        s.apply(&ShellMark::CommandFinished(Some(0)));
        assert_eq!(s.cwd.as_deref(), Some("/a"));
    }

    #[test]
    fn overflow_resyncs_on_esc_cancel_and_can() {
        let long = |n: usize| {
            let mut d = b"\x1b]7;file://localhost/".to_vec();
            d.extend(std::iter::repeat_n(b'a', n));
            d
        };
        // Unterminated overlong OSC, then a fresh OSC 7.
        let mut d = long(5000);
        d.extend_from_slice(b"\x1b]7;file://localhost/x\x07");
        assert_eq!(scan(&[&d]), vec![ShellMark::Cwd("/x".into())]);
        // ESC + non-backslash aborts the overflow; the following OSC is seen.
        let mut d = long(5000);
        d.extend_from_slice(b"\x1bX\x1b]133;A\x07");
        assert_eq!(scan(&[&d]), vec![ShellMark::PromptStart]);
        // CAN aborts the overflow; a bare 133 needs its own ESC ].
        for c in [0x18u8, 0x1a] {
            let mut d = long(5000);
            d.push(c);
            d.extend_from_slice(b"\x1b]133;B\x07");
            assert_eq!(scan(&[&d]), vec![ShellMark::CommandStart]);
        }
    }

    #[test]
    fn fuzz_never_panics_and_finds_valid_sequences() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut valid: Vec<(&[u8], ShellMark)> = vec![
            (
                b"\x1b]7;file://localhost/C:/a%20b\x07",
                ShellMark::Cwd(r"C:\a b".into()),
            ),
            (b"\x1b]133;A\x1b\\", ShellMark::PromptStart),
            (b"\x1b]133;D;3\x07", ShellMark::CommandFinished(Some(3))),
        ];
        if cfg!(windows) {
            valid.push((b"\x1b]9;9;\"C:\\z\"\x07", ShellMark::Cwd(r"C:\z".into())));
        }
        let specials = [
            0x1bu8, b']', 0x07, b'\\', b'%', 0x18, 0x1a, b';', 0xc3, 0xa0, b'7',
        ];
        for _round in 0..300 {
            let mut s = OscScanner::new();
            let mut out = Vec::new();
            // Garbage, sometimes huge.
            let n = (rnd() % 6000) as usize;
            let junk: Vec<u8> = (0..n)
                .map(|_| {
                    let r = rnd();
                    if r % 3 == 0 {
                        specials[(r >> 8) as usize % specials.len()]
                    } else {
                        (r >> 16) as u8
                    }
                })
                .collect();
            // Reset sequence (CAN, then a terminated ST), then a valid sequence.
            let (seq, mark) = &valid[rnd() as usize % valid.len()];
            let mut data = junk;
            data.extend_from_slice(b"\x18\x18\x1b\\\x07");
            data.extend_from_slice(seq);
            let mut rest: &[u8] = &data;
            while !rest.is_empty() {
                let k = ((rnd() % 700) as usize + 1).min(rest.len());
                s.feed(&rest[..k], &mut out);
                assert!(s.buf.len() <= MAX_PAYLOAD);
                rest = &rest[k..];
            }
            assert_eq!(out.last(), Some(mark));
            let _ = parse_osc7(&String::from_utf8_lossy(&data));
        }
    }

    #[test]
    fn osc7_hardening() {
        assert_eq!(parse_osc7("file://h/a%00b"), None);
        assert_eq!(parse_osc7("file://h/a%1bb"), None);
        assert_eq!(parse_osc7("file://h/a%0Ab"), None);
        assert_eq!(parse_osc7("file://h/a/b?x=1#f").as_deref(), Some("/a/b"));
        assert_eq!(parse_osc7("file://h/a/b#f").as_deref(), Some("/a/b"));
    }

    #[test]
    fn osc7_remote_host_ignored_by_scanner() {
        assert_eq!(
            scan(&[b"\x1b]7;file://some.remote.example/home/x\x07"]),
            vec![]
        );
        assert_eq!(
            scan(&[b"\x1b]7;file:///home/x\x07\x1b]7;file://LocalHost/y\x07"]),
            vec![
                ShellMark::Cwd("/home/x".into()),
                ShellMark::Cwd("/y".into())
            ]
        );
    }

    #[test]
    fn finished_without_code_clears_last_exit_and_big_codes_clamp() {
        let mut s = ShellState::default();
        s.apply(&ShellMark::CommandFinished(Some(1)));
        s.apply(&ShellMark::CommandFinished(None));
        assert_eq!(s.last_exit, None);
        assert_eq!(
            scan(&[b"\x1b]133;D;4294967295\x07\x1b]133;D;99999999999999\x07"]),
            vec![
                ShellMark::CommandFinished(Some(-1)),
                ShellMark::CommandFinished(Some(i32::MAX))
            ]
        );
    }

    fn events(chunks: &[&[u8]]) -> Vec<ScanEvent> {
        let mut s = OscScanner::new();
        let mut out = Vec::new();
        for c in chunks {
            s.feed_events(c, &mut out);
        }
        out.into_iter().map(|(_, e)| e).collect()
    }

    fn note(title: Option<&str>, body: &str) -> ScanEvent {
        ScanEvent::Notice(TermNotice {
            title: title.map(str::to_owned),
            body: body.to_owned(),
        })
    }

    #[test]
    fn osc9_text_is_notice() {
        assert_eq!(
            events(&[b"\x1b]9;Build finished\x07"]),
            vec![note(None, "Build finished")]
        );
        // The body keeps its `;`; ST works as well as BEL.
        assert_eq!(events(&[b"\x1b]9;a;b c\x1b\\"]), vec![note(None, "a;b c")]);
        // A digit-led field that is not a number is text.
        assert_eq!(
            events(&[b"\x1b]9;3 tests failed\x07"]),
            vec![note(None, "3 tests failed")]
        );
        // Empty text is nothing; the cwd form stays a shell mark (Windows), never a notice.
        assert_eq!(events(&[b"\x1b]9;\x07"]), vec![]);
        let cwd = if cfg!(windows) {
            vec![ScanEvent::Shell(ShellMark::Cwd(r"C:\a".into()))]
        } else {
            vec![]
        };
        assert_eq!(events(&[b"\x1b]9;9;C:\\a\x07"]), cwd);
    }

    #[test]
    fn osc9_numeric_codes_are_ignored() {
        for p in [
            &b"\x1b]9;1\x07"[..],
            b"\x1b]9;2;x\x07",
            b"\x1b]9;9\x07",
            b"\x1b]9;9;\x07",
            b"\x1b]9;12;hello\x07",
            b"\x1b]9;4\x07",
            b"\x1b]9;4;\x07",
            b"\x1b]9;4;5;10\x07",
            b"\x1b]9;4;x\x07",
            b"\x1b]9;0042\x07",
        ] {
            assert_eq!(events(&[p]), vec![], "{}", String::from_utf8_lossy(p));
        }
    }

    #[test]
    fn osc9_4_states_and_clamp() {
        let cases: [(&[u8], Progress94); 11] = [
            (b"\x1b]9;4;0\x07", Progress94::Remove),
            (b"\x1b]9;4;0;50\x07", Progress94::Remove),
            (b"\x1b]9;4;1;40\x07", Progress94::Set(40)),
            (b"\x1b]9;4;1;250\x07", Progress94::Set(100)),
            (
                b"\x1b]9;4;1;99999999999999999999999\x07",
                Progress94::Set(100),
            ),
            (b"\x1b]9;4;1\x07", Progress94::Set(0)),
            (b"\x1b]9;4;1;-5\x07", Progress94::Set(0)),
            (b"\x1b]9;4;2\x07", Progress94::Error(None)),
            (b"\x1b]9;4;2;70\x1b\\", Progress94::Error(Some(70))),
            (b"\x1b]9;4;3\x07", Progress94::Indeterminate),
            (b"\x1b]9;4;4;101;x\x07", Progress94::Paused(100)),
        ];
        for (p, want) in cases {
            assert_eq!(
                events(&[p]),
                vec![ScanEvent::Progress(want)],
                "{}",
                String::from_utf8_lossy(p)
            );
        }
        // Not seen by `feed` (shell marks only).
        assert_eq!(scan(&[b"\x1b]9;4;1;40\x07"]), vec![]);
    }

    #[test]
    fn osc777_notify_title_body() {
        assert_eq!(
            events(&[b"\x1b]777;notify;Claude;Needs input; now\x07"]),
            vec![note(Some("Claude"), "Needs input; now")]
        );
        assert_eq!(
            events(&[b"\x1b]777;notify;;body only\x1b\\"]),
            vec![note(None, "body only")]
        );
        assert_eq!(
            events(&[b"\x1b]777;notify;Title only\x07"]),
            vec![note(Some("Title only"), "")]
        );
        for p in [
            &b"\x1b]777;notify;;\x07"[..],
            b"\x1b]777;notify\x07",
            b"\x1b]777;preexec;x\x07",
            b"\x1b]777;Notify;a;b\x07",
        ] {
            assert_eq!(events(&[p]), vec![], "{}", String::from_utf8_lossy(p));
        }
    }

    #[test]
    fn ris_emits_reset_only_in_ground() {
        let data = b"ab\x1bcd";
        let mut s = OscScanner::new();
        let mut out = Vec::new();
        s.feed_events(data, &mut out);
        assert_eq!(out, vec![(4, ScanEvent::Reset)]);
        // Split across chunks; ESC ESC c is still RIS.
        assert_eq!(events(&[b"x\x1b", b"c"]), vec![ScanEvent::Reset]);
        assert_eq!(events(&[b"\x1b\x1bc"]), vec![ScanEvent::Reset]);
        // A `c` in a payload is not RIS.
        assert_eq!(events(&[b"\x1b]9;c\x07"]), vec![note(None, "c")]);
        // `ESC c` aborting an OSC (normal or overflowed) is RIS, as in vte; the payload is
        // dropped and the scanner is back in ground.
        assert_eq!(
            events(&[b"\x1b]133;A\x1bc\x1b]133;B\x07"]),
            vec![ScanEvent::Reset, ScanEvent::Shell(ShellMark::CommandStart)]
        );
        assert_eq!(
            events(&[b"\x1b]9;4;1;40\x1b", b"c"]),
            vec![ScanEvent::Reset]
        );
        let mut d = b"\x1b]9;".to_vec();
        d.extend(std::iter::repeat_n(b'a', 5000));
        d.extend_from_slice(b"\x1bc\x1b]133;A\x07");
        assert_eq!(
            events(&[&d]),
            vec![ScanEvent::Reset, ScanEvent::Shell(ShellMark::PromptStart)]
        );
        assert_eq!(events(&[b"c\x1b[c"]), vec![]);
        // The scanner is in ground afterwards: the next OSC is seen.
        assert_eq!(
            events(&[b"\x1bc\x1b]133;A\x07"]),
            vec![ScanEvent::Reset, ScanEvent::Shell(ShellMark::PromptStart)]
        );
        // `feed` (shell marks only) is unchanged.
        assert_eq!(
            scan(&[b"\x1bc\x1b]133;A\x07"]),
            vec![ShellMark::PromptStart]
        );
    }

    fn progress(chunks: &[&[u8]]) -> Vec<Progress94> {
        events(chunks)
            .into_iter()
            .map(|e| match e {
                ScanEvent::Progress(p) => p,
                e => panic!("not progress: {e:?}"),
            })
            .collect()
    }

    /// As in ConEmu / Ghostty, a bare `9;4;4` keeps the last percentage the scanner emitted
    /// (0 when there is none); an explicit pr is used as is.
    #[test]
    fn osc9_4_bare_pause_keeps_last_pr() {
        use Progress94::*;
        assert_eq!(
            progress(&[b"\x1b]9;4;1;40\x07\x1b]9;4;4\x07"]),
            vec![Set(40), Paused(40)]
        );
        assert_eq!(progress(&[b"\x1b]9;4;4\x07"]), vec![Paused(0)]);
        // Missing or not a number counts as bare.
        assert_eq!(
            progress(&[b"\x1b]9;4;1;40\x07\x1b]9;4;4;\x07\x1b]9;4;4;x\x07"]),
            vec![Set(40), Paused(40), Paused(40)]
        );
        // The last pr of Set, Paused or Error; Error without pr and Indeterminate keep it.
        assert_eq!(
            progress(&[
                b"\x1b]9;4;4;70\x07\x1b]9;4;4\x07",
                b"\x1b]9;4;2;55\x07\x1b]9;4;3\x07\x1b]9;4;2\x07\x1b]9;4;4\x1b\\",
            ]),
            vec![
                Paused(70),
                Paused(70),
                Error(Some(55)),
                Indeterminate,
                Error(None),
                Paused(55)
            ]
        );
        // An explicit pr is unchanged and becomes the last one; a bare Set is still 0.
        assert_eq!(
            progress(&[b"\x1b]9;4;1;40\x07\x1b]9;4;4;0\x07\x1b]9;4;4\x07"]),
            vec![Set(40), Paused(0), Paused(0)]
        );
        assert_eq!(
            progress(&[b"\x1b]9;4;1;40\x07\x1b]9;4;1\x07\x1b]9;4;4\x07"]),
            vec![Set(40), Set(0), Paused(0)]
        );
        // Clamped values are remembered clamped.
        assert_eq!(
            progress(&[b"\x1b]9;4;1;250\x07\x1b]9;4;4\x07"]),
            vec![Set(100), Paused(100)]
        );
    }

    #[test]
    fn osc9_4_remove_and_ris_clear_last_pr() {
        use Progress94::*;
        assert_eq!(
            progress(&[b"\x1b]9;4;1;40\x07\x1b]9;4;0\x07\x1b]9;4;4\x07"]),
            vec![Set(40), Remove, Paused(0)]
        );
        assert_eq!(
            events(&[b"\x1b]9;4;1;40\x07\x1bc\x1b]9;4;4\x07"]),
            vec![
                ScanEvent::Progress(Set(40)),
                ScanEvent::Reset,
                ScanEvent::Progress(Paused(0))
            ]
        );
        // RIS aborting an OSC clears it too.
        assert_eq!(
            events(&[b"\x1b]9;4;1;40\x07\x1b]9;4;1;60\x1bc\x1b]9;4;4\x07"]),
            vec![
                ScanEvent::Progress(Set(40)),
                ScanEvent::Reset,
                ScanEvent::Progress(Paused(0))
            ]
        );
        // Remembered again after the clear.
        assert_eq!(
            progress(&[b"\x1b]9;4;0\x07\x1b]9;4;1;9\x07\x1b]9;4;4\x07"]),
            vec![Remove, Set(9), Paused(9)]
        );
    }

    #[test]
    fn osc9_4_last_pr_survives_chunk_splits() {
        use Progress94::*;
        let data = b"\x1b]9;4;1;42\x1b\\x\x1b]9;4;4\x07";
        for k in 1..data.len() {
            let chunks: Vec<&[u8]> = data.chunks(k).collect();
            assert_eq!(progress(&chunks), vec![Set(42), Paused(42)], "chunk {k}");
        }
        assert_eq!(
            progress(&[b"\x1b]9;4;1;4", b"2\x07\x1b]9;4", b";4\x07"]),
            vec![Set(42), Paused(42)]
        );
    }

    #[test]
    fn notice_text_sanitized_and_cut() {
        // Control characters (C1 here, as UTF-8) drop the whole notice.
        assert_eq!(events(&["\x1b]9;a\u{9b}b\x07".as_bytes()]), vec![]);
        assert_eq!(events(&[b"\x1b]9;a\tb\x07"]), vec![]);
        assert_eq!(
            events(&["\x1b]777;notify;t\u{85};b\x07".as_bytes()]),
            vec![]
        );
        assert_eq!(events(&[b"\x1b]777;notify;t;b\x7f\x07"]), vec![]);
        // Invalid UTF-8 is nothing.
        assert_eq!(events(&[b"\x1b]9;a\xffb\x07"]), vec![]);
        // Cut to 80 chars (not bytes), title and body alike.
        let long = "\u{e0}".repeat(200);
        let want = "\u{e0}".repeat(MAX_NOTICE_CHARS);
        let p = format!("\x1b]777;notify;{long};{long}\x07");
        assert_eq!(events(&[p.as_bytes()]), vec![note(Some(&want), &want)]);
        let p = format!("\x1b]9;{long}\x07");
        assert_eq!(events(&[p.as_bytes()]), vec![note(None, &want)]);
    }

    #[test]
    fn osc7501_rejects_are_dropped_and_scanner_continues() {
        assert_eq!(
            events(&[b"\x1b]7501;state=nonsense:id=a//b\x07\x1b]133;A\x07"]),
            vec![ScanEvent::Shell(ShellMark::PromptStart)]
        );
        assert_eq!(events(&[b"\x1b]7501\x07\x1b]7501;\x07"]), vec![]);
    }

    #[test]
    fn osc7501_dispatches_to_parser() {
        for body in ["state=working:progress=40", "state=clear", "?"] {
            let want = crate::program::parse_report(body).expect(body);
            let p = format!("\x1b]7501;{body}\x1b\\");
            assert_eq!(events(&[p.as_bytes()]), vec![ScanEvent::Program(want)]);
        }
    }

    #[test]
    fn fuzz_events_never_panic_and_stay_bounded() {
        let mut seed = 0xD1B5_4A32_D192_ED03u64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let valid: [(&[u8], ScanEvent); 6] = [
            (
                b"\x1b]7;file://localhost/C:/a%20b\x07",
                ScanEvent::Shell(ShellMark::Cwd(r"C:\a b".into())),
            ),
            (
                b"\x1b]133;D;3\x07",
                ScanEvent::Shell(ShellMark::CommandFinished(Some(3))),
            ),
            (
                b"\x1b]9;4;1;77\x1b\\",
                ScanEvent::Progress(Progress94::Set(77)),
            ),
            (b"\x1b]9;done\x07", note(None, "done")),
            (b"\x1b]777;notify;t;b\x07", note(Some("t"), "b")),
            (b"\x1bc", ScanEvent::Reset),
        ];
        let specials = [
            0x1bu8, b']', 0x07, b'\\', b'%', 0x18, 0x1a, b';', 0xc3, 0xa0, b'7', b'9', b'4', b'c',
            b'1', 0x9b, b'n',
        ];
        let prefixes: [&[u8]; 5] = [
            b"\x1b]9;",
            b"\x1b]9;4;",
            b"\x1b]777;notify;",
            b"\x1b]7501;",
            b"\x1b]133;",
        ];
        for _round in 0..300 {
            let mut s = OscScanner::new();
            let mut out = Vec::new();
            // Garbage, sometimes huge, salted with the prefixes this scanner acts on.
            let n = (rnd() % 6000) as usize;
            let mut junk = Vec::with_capacity(n + 64);
            while junk.len() < n {
                let r = rnd();
                match r % 13 {
                    0 => junk.extend_from_slice(prefixes[(r >> 8) as usize % prefixes.len()]),
                    1..=4 => junk.push(specials[(r >> 8) as usize % specials.len()]),
                    _ => junk.push((r >> 16) as u8),
                }
            }
            let (seq, want) = &valid[rnd() as usize % valid.len()];
            let mut data = junk;
            data.extend_from_slice(b"\x18\x18\x1b\\\x07");
            data.extend_from_slice(seq);
            let mut rest: &[u8] = &data;
            let mut fed = 0;
            while !rest.is_empty() {
                let k = ((rnd() % 700) as usize + 1).min(rest.len());
                let before = out.len();
                s.feed_events(&rest[..k], &mut out);
                assert!(s.buf.len() <= MAX_PAYLOAD);
                assert!(out.len() - before <= k);
                for (end, e) in &out[before..] {
                    assert!((1..=k).contains(end));
                    if let ScanEvent::Notice(n) = e {
                        assert!(n.body.chars().count() <= MAX_NOTICE_CHARS);
                        assert!(!n.body.chars().any(char::is_control));
                        if let Some(t) = &n.title {
                            assert!(t.chars().count() <= MAX_NOTICE_CHARS);
                            assert!(!t.chars().any(char::is_control));
                        }
                    }
                    if let ScanEvent::Progress(
                        Progress94::Set(p) | Progress94::Paused(p) | Progress94::Error(Some(p)),
                    ) = e
                    {
                        assert!(*p <= 100);
                    }
                }
                fed += k;
                rest = &rest[k..];
            }
            assert_eq!(fed, data.len());
            assert_eq!(out.last().map(|(_, e)| e), Some(want));
        }
    }
}

//! Side scanner for OSC 7 / 133 / 9;9, which alacritty_terminal ignores, and the shell state
//! derived from those marks. Pure code: no I/O.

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
                if code.is_some() {
                    self.last_exit = *code;
                }
            }
        }
        self.integrated = true;
    }
}

const MAX_PAYLOAD: usize = 4096;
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
        }
    }

    pub fn feed(&mut self, bytes: &[u8], out: &mut Vec<ShellMark>) {
        for &b in bytes {
            self.st = match (self.st, b) {
                (St::Ground | St::Esc, ESC) => St::Esc,
                (St::Esc, b']') => {
                    self.buf.clear();
                    St::Osc
                }
                (St::Ground | St::Esc, _) => St::Ground,

                (St::Osc, BEL) => self.finish(out),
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
                (St::OscEsc, b'\\') => self.finish(out),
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
                (St::Overflow, _) => St::Overflow,
                (St::OverflowEsc, b'\\') => St::Ground,
                (St::OverflowEsc, b']') => {
                    self.buf.clear();
                    St::Osc
                }
                (St::OverflowEsc, ESC) => St::OverflowEsc,
                (St::OverflowEsc, _) => St::Overflow,
            };
        }
    }

    fn finish(&mut self, out: &mut Vec<ShellMark>) -> St {
        if let Some(m) = parse_payload(&self.buf) {
            out.push(m);
        }
        self.buf.clear();
        St::Ground
    }
}

fn parse_payload(p: &[u8]) -> Option<ShellMark> {
    let s = std::str::from_utf8(p).ok()?;
    let (ps, rest) = s.split_once(';')?;
    match ps {
        "7" => parse_osc7(rest).map(ShellMark::Cwd),
        "9" => {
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
                "D" => Some(ShellMark::CommandFinished(
                    it.next().and_then(|c| c.trim().parse().ok()),
                )),
                _ => None,
            }
        }
        _ => None,
    }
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

    #[test]
    fn osc9_9_quoted_and_unquoted() {
        assert_eq!(
            scan(&[b"\x1b]9;9;\"C:\\Users\\x y\"\x07"]),
            vec![ShellMark::Cwd(r"C:\Users\x y".into())]
        );
        assert_eq!(
            scan(&[b"\x1b]9;9;C:\\a\x07"]),
            vec![ShellMark::Cwd(r"C:\a".into())]
        );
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
        let data = b"ab\x1b]7;file://h/C:/a\x1b\\cd\x1b]133;D;2\x07";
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
        let mut data = b"\x1b]7;file://h/".to_vec();
        data.extend(std::iter::repeat_n(b'a', 5000));
        data.extend_from_slice(b"\x07\x1b]133;A\x07");
        assert_eq!(scan(&[&data]), vec![ShellMark::PromptStart]);
        // Exactly at the cap still works.
        let mut ok = b"\x1b]7;file://h/".to_vec();
        ok.extend(std::iter::repeat_n(b'a', MAX_PAYLOAD - 11));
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
        s.apply(&ShellMark::CommandFinished(None));
        assert_eq!(s.last_exit, Some(1));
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
}

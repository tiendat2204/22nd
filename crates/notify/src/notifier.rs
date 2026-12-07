//! Delivery of a [`Notification`]. Only a short sanitized title/label ever leaves the app.

use crate::policy::Notification;
use std::io;
#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};
use std::sync::Mutex;
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

/// Delivery may block (osascript takes ~100 ms, up to the 5 s kill timeout): call it from a
/// background task, never the UI thread.
pub trait Notifier {
    fn notify(&self, n: &Notification) -> io::Result<()>;

    /// Short stable name of the delivery backend (tests and diagnostics).
    fn name(&self) -> &'static str {
        "custom"
    }
}

/// Max chars of any text handed to the OS.
pub const MAX_TEXT: usize = 80;

fn is_format_char(c: char) -> bool {
    matches!(c,
        '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}' | '\u{8E2}'
        | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}' | '\u{2029}'
        | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}'
        | '\u{FFF9}'..='\u{FFFB}' | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
}

/// Combining marks and variation selectors that must stay attached to their base char.
fn is_extender(c: char) -> bool {
    matches!(c,
        '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}'
        | '\u{20D0}'..='\u{20FF}' | '\u{FE00}'..='\u{FE0F}' | '\u{FE20}'..='\u{FE2F}'
        | '\u{3099}' | '\u{309A}' | '\u{E0100}'..='\u{E01EF}')
}

/// Strip control and Unicode format characters (bidi overrides, zero-width, BOM, ...) and
/// truncate to [`MAX_TEXT`] chars with an ellipsis, never cutting before a combining mark.
pub fn sanitize(s: &str) -> String {
    let chars: Vec<char> = s
        .chars()
        .filter(|c| !c.is_control() && !is_format_char(*c))
        .collect();
    let s: String = chars.iter().collect();
    let chars: Vec<char> = s.trim().chars().collect();
    if chars.len() <= MAX_TEXT {
        return chars.into_iter().collect();
    }
    let mut cut = MAX_TEXT - 1;
    while cut > 0 && is_extender(chars[cut]) {
        cut -= 1;
    }
    let mut t: String = chars[..cut].iter().collect();
    t.push('\u{2026}');
    t
}

/// Escape for the inside of an AppleScript double-quoted string literal.
pub fn escape_applescript(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            c if c.is_control() => {}
            c => o.push(c),
        }
    }
    o
}

/// The AppleScript source for a notification (text sanitized and escaped).
pub fn script(n: &Notification) -> String {
    format!(
        "display notification \"{}\" with title \"{}\"",
        escape_applescript(&sanitize(&n.body)),
        escape_applescript(&sanitize(&n.title)),
    )
}

/// Kill osascript if it has not finished after this long.
#[cfg(target_os = "macos")]
pub const OSASCRIPT_TIMEOUT: Duration = Duration::from_secs(5);

/// The system `osascript`, by absolute path so `PATH` cannot substitute another program.
#[cfg(target_os = "macos")]
pub const OSASCRIPT: &str = "/usr/bin/osascript";

/// The `osascript -e <script>` command for `n`, without a shell.
#[cfg(target_os = "macos")]
pub fn command(n: &Notification) -> Command {
    let mut c = Command::new(OSASCRIPT);
    c.arg("-e")
        .arg(script(n))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

/// Posts via `osascript -e`; no shell is involved. Blocks up to [`OSASCRIPT_TIMEOUT`].
///
/// macOS attributes a `display notification` banner to the process that ran the script, so
/// it shows (and a click on it opens) Script Editor, not 22nd. Avoiding that needs the
/// UserNotifications framework from 22nd's own signed app bundle, which this crate does not
/// do; a click on a banner therefore opens Script Editor.
#[cfg(target_os = "macos")]
pub struct OsascriptNotifier;

#[cfg(target_os = "macos")]
impl Notifier for OsascriptNotifier {
    fn name(&self) -> &'static str {
        "osascript"
    }

    fn notify(&self, n: &Notification) -> io::Result<()> {
        let mut child = command(n).spawn()?;
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(io::Error::other("osascript failed"))
                };
            }
            if start.elapsed() >= OSASCRIPT_TIMEOUT {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "osascript timed out",
                ));
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

/// Posts nothing. The Windows stand-in until the WinRT toast notifier (W4), and the inert
/// default elsewhere.
pub struct NullNotifier;

impl Notifier for NullNotifier {
    fn notify(&self, _: &Notification) -> io::Result<()> {
        Ok(())
    }

    fn name(&self) -> &'static str {
        "null"
    }
}

/// The platform's delivery: `osascript` on macOS, [`NullNotifier`] elsewhere.
pub fn default_notifier() -> Box<dyn Notifier + Send> {
    #[cfg(target_os = "macos")]
    return Box::new(OsascriptNotifier);
    #[cfg(not(target_os = "macos"))]
    return Box::new(NullNotifier);
}

/// Records notifications instead of posting them.
#[derive(Default)]
pub struct FakeNotifier {
    pub sent: Mutex<Vec<Notification>>,
}

impl Notifier for FakeNotifier {
    fn notify(&self, n: &Notification) -> io::Result<()> {
        self.sent.lock().unwrap().push(n.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::Reason;

    fn n(title: &str, body: &str) -> Notification {
        Notification {
            session: 1,
            worktree: "/w".into(),
            title: title.into(),
            body: body.into(),
            reason: Reason::Waiting,
            banner: true,
        }
    }

    /// Final review S15: osascript runs by absolute path, with the script as one argument.
    #[cfg(target_os = "macos")]
    #[test]
    fn runs_the_system_osascript_by_path() {
        let c = command(&n("t", "b"));
        assert_eq!(c.get_program(), "/usr/bin/osascript");
        let args: Vec<_> = c.get_args().collect();
        assert_eq!(args.len(), 2);
        assert_eq!(args[0], "-e");
        assert_eq!(args[1].to_str().unwrap(), script(&n("t", "b")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn default_notifier_is_osascript_on_mac() {
        assert_eq!(default_notifier().name(), "osascript");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn default_notifier_is_null_off_mac() {
        assert_eq!(default_notifier().name(), "null");
    }

    #[test]
    fn null_notifier_does_nothing() {
        assert!(NullNotifier.notify(&n("t", "b")).is_ok());
    }

    #[test]
    fn escapes_quotes_and_backslashes() {
        assert_eq!(escape_applescript(r#"a"b\c"#), r#"a\"b\\c"#);
        assert_eq!(escape_applescript("x\ny\u{7}"), "xy");
    }

    #[test]
    fn injection_stays_inside_literal() {
        let s = script(&n("t", r#"" & (do shell script "rm -rf ~") & ""#));
        assert_eq!(
            s,
            r#"display notification "\" & (do shell script \"rm -rf ~\") & \"" with title "t""#
        );
    }

    #[test]
    fn sanitize_truncates_and_strips() {
        let long = "a".repeat(200);
        let t = sanitize(&long);
        assert_eq!(t.chars().count(), MAX_TEXT);
        assert!(t.ends_with('\u{2026}'));
        assert_eq!(sanitize("a\u{1b}[31mb\r\n"), "a[31mb");
    }

    #[test]
    fn strips_format_chars() {
        let evil = "a\u{202E}b\u{2066}c\u{200B}d\u{FEFF}e\u{2028}f";
        assert_eq!(sanitize(evil), "abcdef");
    }

    #[test]
    fn truncation_keeps_combining_marks_attached() {
        // 78 'a' then 'e' + combining acute straddling the cut at index 79.
        let s = format!("{}e\u{301}tail", "a".repeat(78));
        let t = sanitize(&s);
        assert!(t.ends_with('\u{2026}'));
        assert!(!t.contains('\u{301}') || t.chars().filter(|c| *c == 'e').count() == 1);
        assert!(!t.trim_end_matches('\u{2026}').ends_with('\u{301}') || t.contains("e\u{301}"));
        assert!(t.chars().count() <= MAX_TEXT);
        // a mark right at the cut is not left dangling at the start of the dropped part
        let s = format!("{}\u{301}{}", "a".repeat(79), "b".repeat(10));
        let t = sanitize(&s);
        assert!(!t.contains('\u{301}'));
    }

    #[test]
    fn fake_records() {
        let f = FakeNotifier::default();
        f.notify(&n("a", "b")).unwrap();
        assert_eq!(f.sent.lock().unwrap().len(), 1);
    }
}

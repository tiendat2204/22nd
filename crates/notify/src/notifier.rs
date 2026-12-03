//! Delivery of a [`Notification`]. Only a short sanitized title/label ever leaves the app.

use crate::policy::Notification;
use std::io;
use std::process::{Command, Stdio};
use std::sync::Mutex;

pub trait Notifier {
    fn notify(&self, n: &Notification) -> io::Result<()>;
}

/// Max chars of any text handed to the OS.
pub const MAX_TEXT: usize = 80;

/// Strip control characters and truncate to [`MAX_TEXT`] chars (with an ellipsis).
pub fn sanitize(s: &str) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control()).collect();
    let clean = clean.trim();
    if clean.chars().count() <= MAX_TEXT {
        clean.to_string()
    } else {
        let mut t: String = clean.chars().take(MAX_TEXT - 1).collect();
        t.push('\u{2026}');
        t
    }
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

/// Posts via `osascript -e`; no shell is involved.
pub struct OsascriptNotifier;

impl Notifier for OsascriptNotifier {
    fn notify(&self, n: &Notification) -> io::Result<()> {
        let status = Command::new("osascript")
            .arg("-e")
            .arg(script(n))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other("osascript failed"))
        }
    }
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
        }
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
    fn fake_records() {
        let f = FakeNotifier::default();
        f.notify(&n("a", "b")).unwrap();
        assert_eq!(f.sent.lock().unwrap().len(), 1);
    }
}

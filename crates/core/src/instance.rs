//! One frontend at a time (design decision 7): the egui `22nd` and the gpui `22nd-gpui` share the
//! data root and the daemon, so each takes `<root>/app.lock` before it opens a window and refuses
//! to start while the other holds it.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Which frontend holds (or wants) the lock; written into the lock file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frontend {
    Egui,
    Gpui,
}

impl Frontend {
    pub fn name(self) -> &'static str {
        match self {
            Frontend::Egui => "egui",
            Frontend::Gpui => "gpui",
        }
    }
}

/// The held lock: released when dropped (or when the process exits).
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

#[derive(Debug)]
pub enum Acquired {
    Held(InstanceLock),
    /// Another frontend holds it; `holder` is its `"<pid> <egui|gpui>"` line when readable.
    Busy {
        holder: Option<String>,
    },
}

/// The lock file under the data root.
pub fn lock_path(root: &Path) -> std::path::PathBuf {
    root.join("app.lock")
}

/// Take `<root>/app.lock` for `me` and write `"<pid> <egui|gpui>\n"` into it, or report who
/// holds it. The file is never truncated before the lock is ours, so a holder's line survives
/// a refused attempt.
pub fn acquire(root: &Path, me: Frontend) -> io::Result<Acquired> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path(root))?;
    match file.try_lock() {
        Ok(()) => {
            file.set_len(0)?;
            file.seek(SeekFrom::Start(0))?;
            writeln!(file, "{} {}", std::process::id(), me.name())?;
            file.flush()?;
            Ok(Acquired::Held(InstanceLock { _file: file }))
        }
        Err(TryLockError::WouldBlock) => {
            let mut text = String::new();
            let holder = match file.read_to_string(&mut text) {
                Ok(_) if !text.trim().is_empty() => Some(text.trim().to_owned()),
                _ => None,
            };
            Ok(Acquired::Busy { holder })
        }
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// The egui app installed before the lock existed never takes it: a process named exactly
/// `22nd` of this user counts as a running frontend. `list` gives this user's process names
/// (`pgrep -x -u $UID 22nd` in production). Used by the gpui frontend only.
pub fn legacy_running(list: &dyn Fn() -> Vec<String>) -> bool {
    list().iter().any(|name| name == "22nd")
}

/// One line naming the frontend that holds the lock, from its `"<pid> <egui|gpui>"` line
/// (`None`: a pre-lock egui app found by [`legacy_running`], or an unreadable lock file).
pub fn busy_message(holder: Option<&str>) -> String {
    let parsed = holder.and_then(|h| {
        let (pid, kind) = h.split_once(' ')?;
        let app = match kind.trim() {
            "egui" => "22nd",
            "gpui" => "22nd-gpui",
            _ => return None,
        };
        Some(format!("{app} (pid {pid})"))
    });
    match parsed {
        Some(app) => format!("Another 22nd window is open: {app}. Quit it first."),
        None => "Another 22nd window is open: 22nd. Quit it first.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_refuses_second_holder() {
        let dir = crate::test_env::tempdir();
        let first = acquire(dir.path(), Frontend::Egui).unwrap();
        assert!(matches!(first, Acquired::Held(_)));
        match acquire(dir.path(), Frontend::Gpui).unwrap() {
            Acquired::Busy { holder } => {
                assert_eq!(holder, Some(format!("{} egui", std::process::id())));
            }
            Acquired::Held(_) => panic!("second holder got the lock"),
        }
        drop(first);
        assert!(matches!(
            acquire(dir.path(), Frontend::Gpui).unwrap(),
            Acquired::Held(_)
        ));
        let text = std::fs::read_to_string(lock_path(dir.path())).unwrap();
        assert_eq!(text, format!("{} gpui\n", std::process::id()));
    }

    #[test]
    fn legacy_running_matches_exact_name() {
        let names = |v: &'static [&'static str]| move || v.iter().map(|s| s.to_string()).collect();
        assert!(!legacy_running(&names(&["22nd-daemon", "zsh"])));
        assert!(legacy_running(&names(&["22nd"])));
        assert!(!legacy_running(&names(&[])));
    }

    #[test]
    fn busy_message_names_the_other_app() {
        assert_eq!(
            busy_message(Some("42 gpui")),
            "Another 22nd window is open: 22nd-gpui (pid 42). Quit it first."
        );
        assert!(busy_message(Some("7 egui")).contains("22nd (pid 7)"));
        assert!(busy_message(None).contains(": 22nd."));
        assert!(busy_message(Some("garbage")).contains(": 22nd."));
    }
}

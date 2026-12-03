//! The single-daemon lock: `flock(LOCK_EX | LOCK_NB)` on `daemon.lock`.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Held for the daemon's lifetime; the kernel releases it when the process exits.
#[derive(Debug)]
pub struct DaemonLock {
    _file: File,
}

impl AsFd for DaemonLock {
    /// The lock file's descriptor. The `flock` belongs to its open file description, so a
    /// copy passed to another process (upgrade takeover) keeps the lock held after this
    /// process exits.
    fn as_fd(&self) -> BorrowedFd<'_> {
        self._file.as_fd()
    }
}

/// Take the lock at `path` (created with mode 0600). `Ok(None)` when another process holds it.
pub fn try_lock(path: &Path) -> io::Result<Option<DaemonLock>> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    // SAFETY: plain syscall on a descriptor we own.
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        let err = io::Error::last_os_error();
        return match err.raw_os_error() {
            Some(libc::EWOULDBLOCK) => Ok(None),
            _ => Err(err),
        };
    }
    // Record the holder's pid for humans; the lock itself is what matters.
    file.set_len(0)?;
    writeln!(file, "{}", std::process::id())?;
    Ok(Some(DaemonLock { _file: file }))
}

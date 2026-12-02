//! Identity of a daemon build, used to detect that the app ships a newer daemon.

use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// `"{CARGO_PKG_VERSION}-{len}-{mtime_secs}"` of the file at `exe`.
pub fn build_id(exe: &Path) -> io::Result<String> {
    let meta = std::fs::metadata(exe)?;
    let mtime = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok(format!(
        "{}-{}-{}",
        env!("CARGO_PKG_VERSION"),
        meta.len(),
        mtime
    ))
}

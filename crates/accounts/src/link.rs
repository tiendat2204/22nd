//! Owned by Track L (shared config links, re-link).
//!
//! An account dir shares the owner's `~/.claude` / `~/.codex` by holding one
//! absolute symlink per non-private entry. Only `read_dir` and
//! `symlink_metadata` ever touch the shared dir; every write happens inside
//! the account dir.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;

use crate::model::{AccountError, Tool};

const CLAUDE_PRIVATE_NAMES: &[&str] = &[
    ".claude.json",
    ".claude.json.backup",
    ".credentials.json",
    ".anthropic",
    "config.json",
    "backups",
    "cache",
    "daemon",
    "daemon.log",
    "downloads",
    "ide",
    "sessions",
    "state",
    "statsig",
    "telemetry",
    "mcp-needs-auth-cache.json",
    "stats-cache.json",
    ".last-cleanup",
    ".last-update-result.json",
    ".DS_Store",
];
const CLAUDE_PRIVATE_PREFIXES: &[&str] = &["policy-limits.json", "remote-settings.json"];
const CLAUDE_PRIVATE_SUFFIXES: &[&str] = &[".lock"];

const CODEX_PRIVATE_NAMES: &[&str] = &[
    "auth.json",
    "installation_id",
    "models_cache.json",
    "version.json",
    "log",
    "tmp",
    ".tmp",
    "app-server-control",
    "app-server-daemon",
    "ipc",
    "session_index.jsonl",
    ".personality_migration",
    ".sandbox_migration",
    "chrome-native-hosts-v2.json",
    ".DS_Store",
];
const CODEX_PRIVATE_PREFIXES: &[&str] = &[".codex-global-state.json"];
const CODEX_PRIVATE_SUFFIXES: &[&str] = &[".sqlite", ".sqlite-wal", ".sqlite-shm", ".lock"];

/// Whether `name` (one entry of `~/.claude` / `~/.codex`) stays per account
/// and is never linked.
pub fn is_private(tool: Tool, name: &str) -> bool {
    let (names, prefixes, suffixes) = match tool {
        Tool::Claude => (
            CLAUDE_PRIVATE_NAMES,
            CLAUDE_PRIVATE_PREFIXES,
            CLAUDE_PRIVATE_SUFFIXES,
        ),
        Tool::Codex => (
            CODEX_PRIVATE_NAMES,
            CODEX_PRIVATE_PREFIXES,
            CODEX_PRIVATE_SUFFIXES,
        ),
    };
    names.contains(&name)
        || prefixes.iter().any(|p| name.starts_with(p))
        || suffixes.iter().any(|s| name.ends_with(s))
        || name.contains(".tmp")
}

/// What one `sync_links` run did. Names are entry names in the account dir.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Links created or re-pointed.
    pub linked: Vec<String>,
    /// Links already pointing at the right shared entry.
    pub unchanged: usize,
    /// Links into the shared dir whose target no longer exists, removed.
    pub pruned: Vec<String>,
    /// Entries that should be links but are something else (regular file,
    /// real dir, foreign symlink). Left as they are.
    pub diverged: Vec<String>,
    /// The shared dir is not a directory; nothing was changed.
    pub shared_missing: bool,
}

/// Make `account_dir` hold one symlink per non-private entry of `shared`.
pub fn sync_links(
    tool: Tool,
    shared: &Path,
    account_dir: &Path,
) -> Result<SyncReport, AccountError> {
    let mut report = SyncReport::default();
    if !is_real_dir(shared) {
        report.shared_missing = true;
        return Ok(report);
    }
    ensure_account_dir(account_dir)?;

    for name in sorted_names(shared)? {
        let name_str = name.to_string_lossy().into_owned();
        if is_private(tool, &name_str) {
            continue;
        }
        let target = shared.join(&name);
        let link = account_dir.join(&name);
        match fs::symlink_metadata(&link) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                symlink(&target, &link)?;
                report.linked.push(name_str);
            }
            Err(e) => return Err(e.into()),
            Ok(meta) if meta.file_type().is_symlink() => {
                let current = fs::read_link(&link)?;
                if current == target {
                    report.unchanged += 1;
                } else if current.starts_with(shared) {
                    // Points at another shared entry: re-point (removes the
                    // link only, never its target).
                    fs::remove_file(&link)?;
                    symlink(&target, &link)?;
                    report.linked.push(name_str);
                } else {
                    report.diverged.push(name_str);
                }
            }
            Ok(_) => report.diverged.push(name_str),
        }
    }

    for name in sorted_names(account_dir)? {
        let link = account_dir.join(&name);
        let meta = fs::symlink_metadata(&link)?;
        if !meta.file_type().is_symlink() {
            continue;
        }
        let current = fs::read_link(&link)?;
        if current.starts_with(shared) && fs::symlink_metadata(&current).is_err() {
            fs::remove_file(&link)?;
            report.pruned.push(name.to_string_lossy().into_owned());
        }
    }
    Ok(report)
}

/// A directory (following symlinks: `~/.claude` itself may be a link).
fn is_real_dir(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

/// The account dir must be a real directory, never a symlink (which could
/// redirect writes into the shared tree).
fn ensure_account_dir(account_dir: &Path) -> Result<(), AccountError> {
    match fs::symlink_metadata(account_dir) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(AccountError::UnsafePath(account_dir.to_path_buf())),
        Err(e) => Err(e.into()),
    }
}

fn sorted_names(dir: &Path) -> Result<Vec<OsString>, AccountError> {
    let mut names = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.file_name()))
        .collect::<Result<Vec<_>, _>>()?;
    names.sort();
    Ok(names)
}

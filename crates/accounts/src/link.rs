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
use std::path::{Path, PathBuf};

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
    // APFS is case-insensitive by default: `Auth.json` is the private `auth.json`.
    let lower = name.to_ascii_lowercase();
    names.iter().any(|n| n.eq_ignore_ascii_case(name))
        || prefixes
            .iter()
            .any(|p| lower.starts_with(&p.to_ascii_lowercase()))
        || suffixes
            .iter()
            .any(|s| lower.ends_with(&s.to_ascii_lowercase()))
        || lower.contains(".tmp")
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

/// Replace the account's diverged entry `name` by a link to `shared/name`,
/// keeping the account's copy as `<name>.22nd-<now_unix>.bak` (returned).
///
/// `name` must be one path component present in `shared` and not private for
/// `tool` (`is_private`); otherwise `UnsafePath(name)` and nothing changes.
/// Callers normally pass names from `SyncReport::diverged`.
pub fn relink(
    tool: Tool,
    shared: &Path,
    account_dir: &Path,
    name: &str,
    now_unix: u64,
) -> Result<PathBuf, AccountError> {
    // A private entry (credentials, `.claude.json`, ...) must never be swapped
    // for a link to the owner's copy: that would sign the account in as the
    // owner.
    if !is_single_component(name) || is_private(tool, name) {
        return Err(AccountError::UnsafePath(PathBuf::from(name)));
    }
    let target = shared.join(name);
    if !is_real_dir(shared) || !has_exact_entry(shared, name)? {
        return Err(AccountError::Io(format!(
            "{name} is not in the shared config dir"
        )));
    }
    ensure_account_dir(account_dir)?;
    if !has_exact_entry(account_dir, name)? {
        return Err(AccountError::Io(format!(
            "{name} is not in the account dir, nothing to re-link"
        )));
    }
    let entry = account_dir.join(name);
    let meta = match fs::symlink_metadata(&entry) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(AccountError::Io(format!(
                "{name} is not in the account dir, nothing to re-link"
            )));
        }
        Err(e) => return Err(e.into()),
    };
    if meta.file_type().is_symlink() && fs::read_link(&entry)? == target {
        return Err(AccountError::Io(format!("{name} is already linked")));
    }
    let backup = account_dir.join(format!("{name}.22nd-{now_unix}.bak"));
    if fs::symlink_metadata(&backup).is_ok() {
        return Err(AccountError::Io(format!(
            "backup {} already exists",
            backup.display()
        )));
    }
    fs::rename(&entry, &backup)?;
    if let Err(e) = symlink(&target, &entry) {
        // Put the account's copy back rather than leave the name empty.
        let _ = fs::rename(&backup, &entry);
        return Err(e.into());
    }
    Ok(backup)
}

/// Whether `dir` lists an entry whose name equals `name` byte for byte. Path lookups on
/// case-insensitive or normalizing filesystems accept aliases (`auth.jſon`); `read_dir`
/// reports the real names.
fn has_exact_entry(dir: &Path, name: &str) -> io::Result<bool> {
    let want = OsString::from(name);
    for entry in fs::read_dir(dir)? {
        if entry?.file_name() == want {
            return Ok(true);
        }
    }
    Ok(false)
}

fn is_single_component(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\0')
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

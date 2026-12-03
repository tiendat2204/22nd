//! Owned by Track P (registry, selection files, account dirs).

use crate::{Account, AccountError, AccountId, Layout, Selection, Tool};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registry {
    pub version: u32,
    pub accounts: Vec<Account>,
}

impl Default for Registry {
    fn default() -> Self {
        Registry {
            version: 1,
            accounts: Vec::new(),
        }
    }
}

fn mkdir_private(dir: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

fn tmp_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".tmp{}", std::process::id()));
    target.with_file_name(name)
}

/// Write `data` to a temp file (mode `mode`) next to `target`, then rename over it.
fn write_atomic(target: &Path, data: &[u8], mode: u32) -> Result<(), AccountError> {
    let tmp = tmp_path(target);
    let _ = std::fs::remove_file(&tmp);
    let res = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        std::fs::rename(&tmp, target)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res.map_err(Into::into)
}

/// Id reserved for the owner's own login; never a real account.
const RESERVED_ID: &str = "system";

/// Only a missing file is an empty registry. Any other read error propagates so a
/// caller that modifies the registry never saves over entries it could not read.
/// Content that is not valid UTF-8 / JSON / version 1 is moved to `accounts.json.bad`.
pub fn load_registry(layout: &Layout) -> Result<Registry, AccountError> {
    let path = layout.registry_file();
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Registry::default()),
        Err(e) => return Err(e.into()),
    };
    match serde_json::from_slice::<Registry>(&bytes) {
        Ok(mut r) if r.version == 1 => {
            r.accounts.retain(|a| a.id.as_str() != RESERVED_ID);
            Ok(r)
        }
        _ => {
            // Keep the corrupt file; if it cannot be moved, refuse rather than overwrite it.
            std::fs::rename(&path, layout.accounts_dir().join("accounts.json.bad"))?;
            Ok(Registry::default())
        }
    }
}
pub fn save_registry(layout: &Layout, reg: &Registry) -> Result<(), AccountError> {
    mkdir_private(&layout.accounts_dir())?;
    let json = serde_json::to_vec_pretty(reg).map_err(|e| AccountError::Io(e.to_string()))?;
    write_atomic(&layout.registry_file(), &json, 0o600)
}

pub fn validate_label(label: &str) -> Result<String, AccountError> {
    let t = label.trim();
    if t.is_empty() {
        return Err(AccountError::InvalidLabel("empty"));
    }
    if t.chars().count() > 40 {
        return Err(AccountError::InvalidLabel("longer than 40 characters"));
    }
    if t.chars().any(|c| c.is_control()) {
        return Err(AccountError::InvalidLabel("control characters"));
    }
    Ok(t.to_string())
}

pub fn make_id(label: &str, existing: &[Account]) -> AccountId {
    let mut base = String::new();
    let mut pending_dash = false;
    for c in label.chars() {
        if c.is_ascii_alphanumeric() {
            if pending_dash && !base.is_empty() {
                base.push('-');
            }
            pending_dash = false;
            base.push(c.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    base.truncate(24);
    while base.ends_with('-') {
        base.pop();
    }
    if base.is_empty() {
        base = "account".into();
    }
    let taken = |s: &str| s == "system" || existing.iter().any(|a| a.id.as_str() == s);
    let mut candidate = base.clone();
    let mut n = 2u32;
    while taken(&candidate) {
        candidate = format!("{base}-{n}");
        n += 1;
    }
    AccountId::parse(&candidate).expect("generated id is valid")
}

pub fn read_selection(layout: &Layout, tool: Tool) -> Selection {
    let Ok(text) = std::fs::read_to_string(layout.selected_file(tool)) else {
        return Selection::System;
    };
    match AccountId::parse(text.trim()) {
        Ok(id) if id.as_str() != RESERVED_ID => Selection::Account(id),
        Ok(_) => Selection::System,
        Err(_) => Selection::System,
    }
}

pub fn write_selection(layout: &Layout, tool: Tool, sel: &Selection) -> Result<(), AccountError> {
    mkdir_private(&layout.accounts_dir())?;
    let content = match sel {
        Selection::System => String::new(),
        Selection::Account(id) if id.as_str() == RESERVED_ID => {
            return Err(AccountError::InvalidId(id.to_string()));
        }
        Selection::Account(id) => format!("{id}\n"),
    };
    write_atomic(&layout.selected_file(tool), content.as_bytes(), 0o600)
}

pub fn create_account_dir(
    layout: &Layout,
    tool: Tool,
    id: &AccountId,
) -> Result<PathBuf, AccountError> {
    mkdir_private(&layout.tool_dir(tool))?;
    let dir = layout.account_dir(tool, id);
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => Ok(dir),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(AccountError::Io("exists".into()))
        }
        Err(e) => Err(e.into()),
    }
}

fn is_real_dir(p: &Path) -> std::io::Result<bool> {
    Ok(std::fs::symlink_metadata(p)?.file_type().is_dir())
}

/// Unlink files and symlinks, recurse into real directories. Never follows a link.
fn remove_tree(dir: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if std::fs::symlink_metadata(&path)?.file_type().is_dir() {
            remove_tree(&path)?;
        } else {
            std::fs::remove_file(&path)?;
        }
    }
    std::fs::remove_dir(dir)
}

pub fn remove_account_dir(layout: &Layout, tool: Tool, id: &AccountId) -> Result<(), AccountError> {
    let path = layout.account_dir(tool, id);
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
        Ok(m) if !m.file_type().is_dir() => return Err(AccountError::UnsafePath(path)),
        Ok(_) => {}
    }
    let tool_dir = layout.tool_dir(tool);
    // The tool dir and accounts dir must themselves be real directories, not links.
    if !is_real_dir(&tool_dir)? || !is_real_dir(&layout.accounts_dir())? {
        return Err(AccountError::UnsafePath(path));
    }
    let parent = path
        .parent()
        .and_then(|p| std::fs::canonicalize(p).ok())
        .ok_or_else(|| AccountError::UnsafePath(path.clone()))?;
    if parent != std::fs::canonicalize(&tool_dir)? {
        return Err(AccountError::UnsafePath(path));
    }
    remove_tree(&path).map_err(Into::into)
}

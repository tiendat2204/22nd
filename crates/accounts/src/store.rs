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

pub fn load_registry(layout: &Layout) -> Registry {
    let path = layout.registry_file();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Registry::default();
    };
    match serde_json::from_str::<Registry>(&text) {
        Ok(r) if r.version == 1 => r,
        _ => {
            let _ = std::fs::rename(&path, layout.accounts_dir().join("accounts.json.bad"));
            Registry::default()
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
        Ok(id) => Selection::Account(id),
        Err(_) => Selection::System,
    }
}

pub fn write_selection(layout: &Layout, tool: Tool, sel: &Selection) -> Result<(), AccountError> {
    mkdir_private(&layout.accounts_dir())?;
    let content = match sel {
        Selection::System => String::new(),
        Selection::Account(id) => format!("{id}\n"),
    };
    write_atomic(&layout.selected_file(tool), content.as_bytes(), 0o600)
}

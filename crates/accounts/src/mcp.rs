//! Owned by Track L (copy `mcpServers` from `~/.claude.json`).
//!
//! `~/.claude.json` mixes user-scope MCP servers with per-login data, so it is
//! never linked. Only its top-level `mcpServers` value is copied into each
//! account's `.claude.json`; no other key is read out of it or written, and no
//! value is ever logged or put in an error message.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use serde_json::{Map, Value};

use crate::model::AccountError;

const KEY: &str = "mcpServers";

/// Make the account's `.claude.json` carry exactly the owner's top-level
/// `mcpServers` value (or none when the owner has none). Returns whether the
/// account file changed. Every other key of the account file is kept.
pub fn sync_mcp_servers(
    home_claude_json: &Path,
    account_claude_json: &Path,
) -> Result<bool, AccountError> {
    let wanted = home_servers(home_claude_json)?;

    let mut account = match fs::read(account_claude_json) {
        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(map)) => Some(map),
            _ => {
                return Err(AccountError::Io(format!(
                    "{} is not a valid JSON object",
                    account_claude_json.display()
                )))
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };

    let current = account.as_ref().and_then(|m| m.get(KEY));
    if current == wanted.as_ref() {
        return Ok(false);
    }
    let map = account.get_or_insert_with(Map::new);
    match wanted {
        Some(servers) => {
            map.insert(KEY.to_string(), servers);
        }
        None => {
            map.remove(KEY);
        }
    }
    write_private(account_claude_json, &Value::Object(map.clone()))?;
    Ok(true)
}

/// The owner's `mcpServers` value; `None` when the file or key is absent.
fn home_servers(path: &Path) -> Result<Option<Value>, AccountError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(mut map)) => Ok(map.remove(KEY)),
        _ => Err(AccountError::Io("~/.claude.json is not valid JSON".into())),
    }
}

/// Write `value` to `path` through a 0600 temp file in the same dir + rename.
fn write_private(path: &Path, value: &Value) -> Result<(), AccountError> {
    let dir = path
        .parent()
        .ok_or_else(|| AccountError::UnsafePath(path.to_path_buf()))?;
    let name = path
        .file_name()
        .ok_or_else(|| AccountError::UnsafePath(path.to_path_buf()))?;
    let mut tmp_name = name.to_os_string();
    tmp_name.push(format!(".22nd-tmp.{}", std::process::id()));
    let tmp = dir.join(tmp_name);

    let text = serde_json::to_string_pretty(value)
        .map_err(|_| AccountError::Io("could not encode .claude.json".into()))?;
    let result = (|| -> io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

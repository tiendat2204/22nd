//! Notification and keep-awake settings, stored as `notify.json` under the app data root.

use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use twenty2nd_proto::AgentKind;

/// Missing keys fall back to defaults (notifications on, keep-awake on).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotifyConfig {
    pub notifications_enabled: bool,
    pub notify_claude: bool,
    pub notify_codex: bool,
    pub keep_awake: bool,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        NotifyConfig {
            notifications_enabled: true,
            notify_claude: true,
            notify_codex: true,
            keep_awake: true,
        }
    }
}

impl NotifyConfig {
    pub fn kind_enabled(&self, kind: AgentKind) -> bool {
        match kind {
            AgentKind::Claude => self.notify_claude,
            AgentKind::Codex => self.notify_codex,
        }
    }

    pub fn path(root: &Path) -> PathBuf {
        root.join("notify.json")
    }

    /// Parsed per field: a missing or wrongly typed field falls back to its default without
    /// resetting the others. A missing or unparseable file yields all defaults.
    pub fn load(root: &Path) -> NotifyConfig {
        let d = NotifyConfig::default();
        let Some(serde_json::Value::Object(m)) = std::fs::read(Self::path(root))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
        else {
            return d;
        };
        let get = |k: &str, def: bool| m.get(k).and_then(|v| v.as_bool()).unwrap_or(def);
        NotifyConfig {
            notifications_enabled: get("notifications_enabled", d.notifications_enabled),
            notify_claude: get("notify_claude", d.notify_claude),
            notify_codex: get("notify_codex", d.notify_codex),
            keep_awake: get("keep_awake", d.keep_awake),
        }
    }

    /// Atomic write: unique temp file, fsync, rename; the temp file is removed on failure. An
    /// existing corrupt `notify.json` is first moved to `notify.json.corrupt-<unix ts>`.
    pub fn save(&self, root: &Path) -> io::Result<()> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        std::fs::create_dir_all(root)?;
        let path = Self::path(root);
        if let Ok(bytes) = std::fs::read(&path) {
            let ok = matches!(
                serde_json::from_slice::<serde_json::Value>(&bytes),
                Ok(serde_json::Value::Object(_))
            );
            if !ok {
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let _ = std::fs::rename(&path, root.join(format!("notify.json.corrupt-{ts}")));
            }
        }
        let tmp = root.join(format!(
            "notify.json.tmp-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let write = || -> io::Result<()> {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&serde_json::to_vec_pretty(self).map_err(io::Error::other)?)?;
            f.sync_all()?;
            std::fs::rename(&tmp, &path)
        };
        let r = write();
        if r.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_on() {
        let c = NotifyConfig::default();
        assert!(c.notifications_enabled && c.keep_awake);
        assert!(c.kind_enabled(AgentKind::Claude) && c.kind_enabled(AgentKind::Codex));
    }

    #[test]
    fn roundtrip_and_partial_and_corrupt() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(NotifyConfig::load(d.path()), NotifyConfig::default());
        let c = NotifyConfig {
            notify_codex: false,
            keep_awake: false,
            ..Default::default()
        };
        c.save(d.path()).unwrap();
        assert_eq!(NotifyConfig::load(d.path()), c);
        std::fs::write(NotifyConfig::path(d.path()), r#"{"notify_claude":false}"#).unwrap();
        let p = NotifyConfig::load(d.path());
        assert!(!p.notify_claude && p.notify_codex && p.keep_awake);
        std::fs::write(NotifyConfig::path(d.path()), "garbage").unwrap();
        assert_eq!(NotifyConfig::load(d.path()), NotifyConfig::default());
    }

    #[test]
    fn bad_field_does_not_reset_others() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            NotifyConfig::path(d.path()),
            r#"{"notify_claude":"yes","notify_codex":false,"keep_awake":false}"#,
        )
        .unwrap();
        let c = NotifyConfig::load(d.path());
        assert!(c.notify_claude && !c.notify_codex && !c.keep_awake);
    }

    #[test]
    fn corrupt_file_quarantined_on_save_and_no_tmp_left() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(NotifyConfig::path(d.path()), "garbage").unwrap();
        NotifyConfig::default().save(d.path()).unwrap();
        let names: Vec<String> = std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().any(|n| n.starts_with("notify.json.corrupt-")));
        assert!(!names.iter().any(|n| n.contains(".tmp")));
        assert_eq!(NotifyConfig::load(d.path()), NotifyConfig::default());
    }

    #[test]
    fn failed_save_removes_tmp() {
        let d = tempfile::tempdir().unwrap();
        // A directory at the destination makes the rename fail.
        std::fs::create_dir(NotifyConfig::path(d.path())).unwrap();
        assert!(NotifyConfig::default().save(d.path()).is_err());
        let left = std::fs::read_dir(d.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains(".tmp")
            })
            .count();
        assert_eq!(left, 0);
    }
}

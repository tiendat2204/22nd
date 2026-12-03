//! Notification and keep-awake settings, stored as `notify.json` under the app data root.

use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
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

    /// Missing or unreadable/corrupt file yields defaults.
    pub fn load(root: &Path) -> NotifyConfig {
        std::fs::read(Self::path(root))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Atomic write (temp file + rename).
    pub fn save(&self, root: &Path) -> io::Result<()> {
        std::fs::create_dir_all(root)?;
        let tmp = root.join("notify.json.tmp");
        std::fs::write(
            &tmp,
            serde_json::to_vec_pretty(self).map_err(io::Error::other)?,
        )?;
        std::fs::rename(tmp, Self::path(root))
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
}

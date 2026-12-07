//! Notification and keep-awake settings, stored as `notify.json` under the app data root.

use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use twenty2nd_proto::AgentKind;

/// Where one program phase is announced (gpui only, with `Features::program_status`).
/// `Default` is everything off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Channels {
    /// The tab's status mark.
    pub tab: bool,
    /// A system notification.
    pub notify: bool,
    /// Counted in the Dock badge.
    pub badge: bool,
    /// A system sound.
    pub sound: bool,
}

impl Channels {
    const TAB: Channels = Channels {
        tab: true,
        notify: false,
        badge: false,
        sound: false,
    };
    const LOUD: Channels = Channels {
        tab: true,
        notify: true,
        badge: true,
        sound: false,
    };

    /// Each switch from `v` (an object), its default where missing or wrongly typed.
    fn from_value(v: Option<&serde_json::Value>, d: Channels) -> Channels {
        let get = |k: &str, def: bool| {
            v.and_then(|v| v.get(k))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(def)
        };
        Channels {
            tab: get("tab", d.tab),
            notify: get("notify", d.notify),
            badge: get("badge", d.badge),
            sound: get("sound", d.sound),
        }
    }
}

/// Per program phase, where it is announced (N1 applies it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StateMatrix {
    pub working: Channels,
    pub blocked: Channels,
    pub error: Channels,
    pub done: Channels,
}

impl Default for StateMatrix {
    /// Working shows on the tab only; Blocked, Error and Done also notify and count in the
    /// badge. No sounds.
    fn default() -> Self {
        StateMatrix {
            working: Channels::TAB,
            blocked: Channels::LOUD,
            error: Channels::LOUD,
            done: Channels::LOUD,
        }
    }
}

impl StateMatrix {
    /// Each phase from `v` (an object), per switch.
    fn from_value(v: Option<&serde_json::Value>) -> StateMatrix {
        let d = StateMatrix::default();
        let row = |k: &str, def| Channels::from_value(v.and_then(|v| v.get(k)), def);
        StateMatrix {
            working: row("working", d.working),
            blocked: row("blocked", d.blocked),
            error: row("error", d.error),
            done: row("done", d.done),
        }
    }
}

/// Which tabs' terminal notifications (OSC 9 / 777) become system notifications.
/// Defaults to `All`, like Rex: any program's OSC 9 / 777 is an explicit "notify me".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OscNotify {
    Off,
    /// Tabs running an agent.
    Agents,
    /// Every tab (the default).
    #[default]
    All,
}

/// Missing keys fall back to defaults (notifications on, keep-awake on).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotifyConfig {
    pub notifications_enabled: bool,
    pub notify_claude: bool,
    pub notify_codex: bool,
    pub keep_awake: bool,
    /// Per program phase, where it is announced (gpui only).
    pub matrix: StateMatrix,
    /// Which tabs' terminal notifications are shown (gpui only).
    pub osc_notify: OscNotify,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        NotifyConfig {
            notifications_enabled: true,
            notify_claude: true,
            notify_codex: true,
            keep_awake: true,
            matrix: StateMatrix::default(),
            osc_notify: OscNotify::default(),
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
            matrix: StateMatrix::from_value(m.get("matrix")),
            osc_notify: m
                .get("osc_notify")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or(d.osc_notify),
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
    fn notify_matrix_defaults() {
        let c = NotifyConfig::default();
        let tab = Channels {
            tab: true,
            ..Channels::default()
        };
        let loud = Channels {
            tab: true,
            notify: true,
            badge: true,
            sound: false,
        };
        assert_eq!(c.matrix.working, tab);
        assert_eq!(c.matrix.blocked, loud);
        assert_eq!(c.matrix.error, loud);
        assert_eq!(c.matrix.done, loud);
        assert_eq!(c.osc_notify, OscNotify::All);
    }

    /// Rex parity: any program's OSC 9 / 777 notifies unless the user picks otherwise.
    #[test]
    fn osc_notify_defaults_to_all() {
        assert_eq!(NotifyConfig::default().osc_notify, OscNotify::All);
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            NotifyConfig::path(d.path()),
            r#"{"notify_claude":false,"keep_awake":false}"#,
        )
        .unwrap();
        assert_eq!(NotifyConfig::load(d.path()).osc_notify, OscNotify::All);
        // A file that already says "agents" keeps it.
        std::fs::write(NotifyConfig::path(d.path()), r#"{"osc_notify":"agents"}"#).unwrap();
        assert_eq!(NotifyConfig::load(d.path()).osc_notify, OscNotify::Agents);
    }

    #[test]
    fn notify_matrix_loads_per_field() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            NotifyConfig::path(d.path()),
            r#"{"matrix":{"blocked":{"sound":"loud","notify":false},"done":7,"working":{"badge":true}},"osc_notify":"all","keep_awake":false}"#,
        )
        .unwrap();
        let c = NotifyConfig::load(d.path());
        let m = c.matrix;
        assert!(!m.blocked.sound, "a wrong-typed switch keeps its default");
        assert!(!m.blocked.notify && m.blocked.tab && m.blocked.badge);
        assert_eq!(
            m.done,
            StateMatrix::default().done,
            "a wrong-typed row: defaults"
        );
        assert!(m.working.badge && m.working.tab && !m.working.notify);
        assert_eq!(m.error, StateMatrix::default().error);
        assert_eq!(c.osc_notify, OscNotify::All);
        assert!(!c.keep_awake && c.notifications_enabled);
        std::fs::write(
            NotifyConfig::path(d.path()),
            r#"{"osc_notify":"sometimes","matrix":[]}"#,
        )
        .unwrap();
        let c = NotifyConfig::load(d.path());
        assert_eq!(
            c.osc_notify,
            OscNotify::All,
            "an unknown value: the default"
        );
        assert_eq!(c.matrix, StateMatrix::default());
    }

    #[test]
    fn old_notify_json_round_trips() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            NotifyConfig::path(d.path()),
            r#"{"notifications_enabled":true,"notify_claude":false,"notify_codex":true,"keep_awake":false}"#,
        )
        .unwrap();
        let c = NotifyConfig::load(d.path());
        assert!(!c.notify_claude && !c.keep_awake);
        assert_eq!(c.matrix, StateMatrix::default());
        assert_eq!(c.osc_notify, OscNotify::All);
        c.save(d.path()).unwrap();
        let text = std::fs::read_to_string(NotifyConfig::path(d.path())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        for k in [
            "notifications_enabled",
            "notify_claude",
            "notify_codex",
            "keep_awake",
            "matrix",
            "osc_notify",
        ] {
            assert!(v.get(k).is_some(), "{k} missing: {text}");
        }
        assert_eq!(v["osc_notify"], "all");
        assert_eq!(v["matrix"]["done"]["badge"], true);
        assert_eq!(NotifyConfig::load(d.path()), c);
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

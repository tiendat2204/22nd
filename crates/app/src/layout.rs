//! Tabs and splits per worktree, saved to `layout.json` and matched to live sessions at start.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use twenty2nd_proto::SessionInfo;

use crate::panes::{PaneId, Tab};

pub const LAYOUT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WorktreeTabs {
    pub active: usize,
    pub tabs: Vec<Tab>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutFile {
    pub version: u32,
    pub selected: Option<PathBuf>,
    pub collapsed: Vec<PathBuf>,
    pub worktrees: BTreeMap<PathBuf, WorktreeTabs>,
    pub next_pane: u64,
    /// Daemon epoch the session ids in `worktrees` belong to; `None` in files written before
    /// it was saved (then the ids are not trusted).
    pub epoch: Option<u64>,
}

impl Default for LayoutFile {
    fn default() -> Self {
        LayoutFile {
            version: LAYOUT_VERSION,
            selected: None,
            collapsed: Vec::new(),
            worktrees: BTreeMap::new(),
            next_pane: 1,
            epoch: None,
        }
    }
}

impl LayoutFile {
    /// A fresh pane id.
    pub fn alloc_pane(&mut self) -> PaneId {
        let id = PaneId(self.next_pane.max(1));
        self.next_pane = id.0 + 1;
        id
    }
}

/// The layout at `path`; default when missing. A file that cannot be parsed is moved aside to
/// `<path>.bad` and a fresh layout is returned.
pub fn load(path: &Path) -> LayoutFile {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(_) => return LayoutFile::default(),
    };
    match serde_json::from_slice::<LayoutFile>(&bytes) {
        Ok(layout) => layout,
        Err(e) => {
            let mut bad = path.as_os_str().to_owned();
            bad.push(".bad");
            eprintln!("22nd: layout unreadable ({e}); starting fresh");
            let _ = std::fs::rename(path, PathBuf::from(bad));
            LayoutFile::default()
        }
    }
}

/// Write atomically (temp file + rename).
pub fn save(path: &Path, layout: &LayoutFile) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(layout).map_err(io::Error::other)?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

/// Match the layout to the sessions that are alive: drop panes whose session is gone, adopt
/// sessions no pane shows as new tabs under their tag, and forget worktrees without tabs.
pub fn reconcile(layout: &mut LayoutFile, sessions: &[SessionInfo]) {
    reconcile_keeping(layout, sessions, &BTreeSet::new());
}

/// `reconcile`, but panes showing a session in `keep` (e.g. a shell still starting) stay.
pub fn reconcile_keeping(layout: &mut LayoutFile, sessions: &[SessionInfo], keep: &BTreeSet<u64>) {
    let mut alive: BTreeSet<u64> = sessions.iter().map(|s| s.id).collect();
    alive.extend(keep);
    let mut shown = BTreeSet::new();
    let mut max_pane = 0;
    for wt in layout.worktrees.values_mut() {
        wt.tabs.retain_mut(|tab| {
            for (pane, session) in tab.leaves() {
                if !alive.contains(&session) {
                    if tab.close(pane).is_some_and(|c| c.tab_now_empty) {
                        return false;
                    }
                } else {
                    shown.insert(session);
                    max_pane = max_pane.max(pane.0);
                }
            }
            true
        });
        wt.active = wt.active.min(wt.tabs.len().saturating_sub(1));
    }
    layout.next_pane = layout.next_pane.max(max_pane + 1);
    for s in sessions.iter().filter(|s| !shown.contains(&s.id)) {
        let pane = layout.alloc_pane();
        layout
            .worktrees
            .entry(PathBuf::from(&s.tag))
            .or_default()
            .tabs
            .push(Tab::new(pane, s.id));
    }
    layout.worktrees.retain(|_, wt| !wt.tabs.is_empty());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::Dir;
    use eframe::egui;
    use twenty2nd_proto::AgentStatus;
    use twenty2nd_term::Size;

    fn info(id: u64, tag: &str) -> SessionInfo {
        SessionInfo {
            id,
            tag: tag.into(),
            title: None,
            size: Size { cols: 80, rows: 24 },
            exit: None,
            status: AgentStatus::default(),
        }
    }

    fn area() -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0))
    }

    /// `/a`: tab 1 = panes 1|2 (sessions 1, 2), tab 2 = pane 3 (session 3). `/b`: pane 4 (4).
    fn sample() -> LayoutFile {
        let mut l = LayoutFile::default();
        let mut t1 = Tab::new(l.alloc_pane(), 1);
        let p2 = l.alloc_pane();
        assert!(t1.split(Dir::Right, p2, 2, area(), egui::vec2(10.0, 10.0)));
        let t2 = Tab::new(l.alloc_pane(), 3);
        l.worktrees.insert(
            "/a".into(),
            WorktreeTabs {
                active: 1,
                tabs: vec![t1, t2],
            },
        );
        let t3 = Tab::new(l.alloc_pane(), 4);
        l.worktrees.insert(
            "/b".into(),
            WorktreeTabs {
                active: 0,
                tabs: vec![t3],
            },
        );
        l.selected = Some("/a".into());
        l.collapsed = vec!["/r".into()];
        l.epoch = Some(0xfeed);
        l
    }

    #[test]
    fn layout_round_trip() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let path = dir.path().join("layout.json");
        let l = sample();
        save(&path, &l).unwrap();
        assert_eq!(load(&path), l);
    }

    #[test]
    fn layout_without_epoch_loads_with_none() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let path = dir.path().join("layout.json");
        std::fs::write(&path, br#"{"version":1,"next_pane":3}"#).unwrap();
        let l = load(&path);
        assert_eq!((l.epoch, l.next_pane), (None, 3));
    }

    #[test]
    fn missing_layout_is_default() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        assert_eq!(load(&dir.path().join("layout.json")), LayoutFile::default());
    }

    #[test]
    fn corrupt_layout_starts_fresh() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let path = dir.path().join("layout.json");
        std::fs::write(&path, b"{ not json").unwrap();
        assert_eq!(load(&path), LayoutFile::default());
        assert!(!path.exists());
        assert_eq!(
            std::fs::read(dir.path().join("layout.json.bad")).unwrap(),
            b"{ not json"
        );
    }

    #[test]
    fn reconcile_drops_dead_sessions() {
        let mut l = sample();
        // Session 2 (right half of /a tab 1) and 3 (/a tab 2) and 4 (/b) are gone.
        reconcile(&mut l, &[info(1, "/a")]);
        let a = &l.worktrees[Path::new("/a")];
        assert_eq!(a.tabs.len(), 1);
        assert_eq!(a.active, 0);
        assert_eq!(a.tabs[0].leaves(), vec![(PaneId(1), 1)]);
        assert_eq!(a.tabs[0].focused, PaneId(1));
        assert!(!l.worktrees.contains_key(Path::new("/b")));
    }

    #[test]
    fn reconcile_adopts_orphan_sessions_as_tabs() {
        let mut l = LayoutFile::default();
        reconcile(&mut l, &[info(7, "/w"), info(8, "/w")]);
        let w = &l.worktrees[Path::new("/w")];
        assert_eq!(w.tabs.len(), 2);
        assert_eq!(w.tabs[0].leaves()[0].1, 7);
        assert_eq!(w.tabs[1].leaves()[0].1, 8);
        assert_ne!(w.tabs[0].leaves()[0].0, w.tabs[1].leaves()[0].0);
        assert!(l.next_pane > w.tabs[1].leaves()[0].0 .0);
    }

    #[test]
    fn reconcile_keeps_live_layout_unchanged() {
        let mut l = sample();
        let before = l.clone();
        reconcile(
            &mut l,
            &[info(1, "/a"), info(2, "/a"), info(3, "/a"), info(4, "/b")],
        );
        assert_eq!(l, before);
    }
}

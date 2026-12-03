//! Tabs and splits per worktree, saved to `layout.json` and matched to live sessions at start.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use twenty2nd_proto::SessionInfo;

pub use crate::groups::WorktreeTabs;
use crate::panes::{PaneId, Tab};

/// 1: one tab list per worktree (`{"active", "tabs"}`). 2: a group tree per worktree
/// (`{"groups", "focused"}`, see `groups`); version-1 entries load as one group.
pub const LAYOUT_VERSION: u32 = 2;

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
        Ok(mut layout) => {
            if layout.version > LAYOUT_VERSION {
                eprintln!(
                    "22nd: layout version {} is newer than {LAYOUT_VERSION}; reading what it knows",
                    layout.version
                );
            }
            // Older entries were migrated while parsing; the next save writes this version.
            layout.version = LAYOUT_VERSION;
            layout
        }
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
        wt.retain_tabs(|tab| {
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
    }
    layout.next_pane = layout.next_pane.max(max_pane + 1);
    for s in sessions.iter().filter(|s| !shown.contains(&s.id)) {
        let pane = layout.alloc_pane();
        layout
            .worktrees
            .entry(PathBuf::from(&s.tag))
            .or_default()
            .push_tab(Tab::new(pane, s.id));
    }
    layout.worktrees.retain(|_, wt| !wt.is_empty());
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
        l.worktrees
            .insert("/a".into(), WorktreeTabs::single(vec![t1, t2], 1));
        let t3 = Tab::new(l.alloc_pane(), 4);
        l.worktrees
            .insert("/b".into(), WorktreeTabs::single(vec![t3], 0));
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

    /// `sample()` with `/a` split into two groups: tab 1 left, tab 2 (session 3) right.
    fn grouped() -> LayoutFile {
        let mut l = sample();
        let a = l.worktrees.get_mut(Path::new("/a")).unwrap();
        let g = a.focused;
        assert!(a
            .move_tab_to_new_group(
                g,
                1,
                g,
                crate::groups::Side::Right,
                area(),
                egui::vec2(100.0, 100.0)
            )
            .is_some());
        l
    }

    #[test]
    fn grouped_layout_round_trip() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let path = dir.path().join("layout.json");
        let l = grouped();
        save(&path, &l).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"version\": 2"), "{text}");
        assert!(text.contains("\"groups\""), "{text}");
        let back = load(&path);
        assert_eq!(back, l);
        assert_eq!(back.worktrees[Path::new("/a")].group_count(), 2);
    }

    /// A version-1 file (written by M4) loads with each worktree as one group, keeps its
    /// session ids and epoch (so sessions reattach), and saves as version 2.
    #[test]
    fn v1_layout_migrates_to_one_group() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let path = dir.path().join("layout.json");
        let v1 = r#"{
          "version": 1,
          "selected": "/a",
          "collapsed": [],
          "worktrees": {
            "/a": {"active": 1, "tabs": [
              {"root": {"Leaf": {"pane": 1, "session": 11}}, "focused": 1},
              {"root": {"Split": {"dir": "Right", "ratio": 0.5,
                 "a": {"Leaf": {"pane": 2, "session": 12}},
                 "b": {"Leaf": {"pane": 3, "session": 13}}}}, "focused": 3}
            ]}
          },
          "next_pane": 4,
          "epoch": 77
        }"#;
        std::fs::write(&path, v1).unwrap();
        let l = load(&path);
        assert_eq!(l.version, LAYOUT_VERSION);
        assert_eq!(l.epoch, Some(77));
        let a = &l.worktrees[Path::new("/a")];
        assert_eq!(a.group_count(), 1);
        assert_eq!(a.focused_group().active, 1);
        let sessions: Vec<u64> = a
            .tabs()
            .flat_map(|t| t.leaves().into_iter().map(|(_, s)| s))
            .collect();
        assert_eq!(sessions, vec![11, 12, 13]);
        assert_eq!(a.active_tab().unwrap().focused, PaneId(3));
        // Bound to the same daemon, every session is still shown (reattach after a restart).
        let mut bound = l.clone();
        reconcile(
            &mut bound,
            &[info(11, "/a"), info(12, "/a"), info(13, "/a")],
        );
        assert_eq!(bound, l);
        save(&path, &l).unwrap();
        assert_eq!(load(&path), l);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("\"groups\""));
    }

    #[test]
    fn reconcile_collapses_a_group_whose_sessions_died() {
        let mut l = grouped();
        // Session 3 (the right group's only tab) is gone.
        reconcile(&mut l, &[info(1, "/a"), info(2, "/a"), info(4, "/b")]);
        let a = &l.worktrees[Path::new("/a")];
        assert_eq!(a.group_count(), 1);
        assert_eq!(a.tabs().count(), 1);
        // Orphans are adopted into the focused group.
        let mut l = grouped();
        reconcile(
            &mut l,
            &[
                info(1, "/a"),
                info(2, "/a"),
                info(3, "/a"),
                info(4, "/b"),
                info(9, "/a"),
            ],
        );
        let a = &l.worktrees[Path::new("/a")];
        assert_eq!(a.group_count(), 2);
        assert_eq!(a.focused_group().tabs.len(), 2);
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
        let tabs: Vec<&Tab> = a.tabs().collect();
        assert_eq!(tabs.len(), 1);
        assert_eq!(a.focused_group().active, 0);
        assert_eq!(tabs[0].leaves(), vec![(PaneId(1), 1)]);
        assert_eq!(tabs[0].focused, PaneId(1));
        assert!(!l.worktrees.contains_key(Path::new("/b")));
    }

    #[test]
    fn reconcile_adopts_orphan_sessions_as_tabs() {
        let mut l = LayoutFile::default();
        reconcile(&mut l, &[info(7, "/w"), info(8, "/w")]);
        let w = &l.worktrees[Path::new("/w")];
        let tabs: Vec<&Tab> = w.tabs().collect();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].leaves()[0].1, 7);
        assert_eq!(tabs[1].leaves()[0].1, 8);
        assert_ne!(tabs[0].leaves()[0].0, tabs[1].leaves()[0].0);
        assert!(l.next_pane > tabs[1].leaves()[0].0 .0);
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

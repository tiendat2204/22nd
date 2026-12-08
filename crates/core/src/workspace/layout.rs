//! Tabs and splits per worktree, saved to `layout.json` and matched to live sessions at start.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use twenty2nd_proto::SessionInfo;

pub use crate::workspace::groups::WorktreeTabs;
use crate::workspace::panes::{PaneId, Tab};
use crate::workspace::resume::PaneResume;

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
    /// The sidebar is hidden (the toggle-sidebar command); `false` in older files.
    pub sidebar_hidden: bool,
    /// Pane id → the pane's last OSC 7 directory (gpui only, with `Features::program_status`):
    /// where a rebuilt layout starts each shell. Absent in older files and never written
    /// empty, so older builds ignore it and the egui app's files are unchanged. A malformed
    /// value loads as an empty map (`lenient_pane_cwd`), never failing the whole layout.
    /// S8 prunes it to live leaf ids.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "lenient_pane_cwd"
    )]
    pub pane_cwd: BTreeMap<u64, PathBuf>,
    /// Pane id → the agent conversation it ran (F1 program resume, gpui only, with
    /// `Settings::resume_agents`): what a rebuilt layout resumes, once. Absent in older files
    /// and never written empty, like `pane_cwd`. An entry that does not parse (a bad id,
    /// account or agent) is dropped alone (`lenient_pane_resume`). Pruned to live leaf ids.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "lenient_pane_resume"
    )]
    pub pane_resume: BTreeMap<u64, PaneResume>,
    /// Worktree headers collapsed with their chevron (gpui Rex sidebar). Never written
    /// empty, so older builds and the egui app's files are unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collapsed_worktrees: Vec<PathBuf>,
    /// Worktree path → the header's display label (gpui Rename Worktree…; the branch is
    /// untouched). Never written empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub worktree_labels: BTreeMap<PathBuf, String>,
    /// The file on disk is from a newer 22nd and could not be backed up: never write over it.
    #[serde(skip)]
    pub keep_newer_file: bool,
}

/// `pane_cwd` as saved, or empty when it is not a map of pane ids to paths: losing the
/// directories only costs a rebuild its starting dirs, while a parse error would drop the
/// whole layout.
fn lenient_pane_cwd<'de, D>(d: D) -> Result<BTreeMap<u64, PathBuf>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// `pane_resume` as saved, keeping each entry that parses (pane id and record, whose id is
/// checked to be a canonical uuid); anything else loads as empty.
fn lenient_pane_resume<'de, D>(d: D) -> Result<BTreeMap<u64, PaneResume>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(d)?;
    let serde_json::Value::Object(map) = value else {
        return Ok(BTreeMap::new());
    };
    Ok(map
        .into_iter()
        .filter_map(|(k, v)| Some((k.parse().ok()?, serde_json::from_value(v).ok()?)))
        .collect())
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
            sidebar_hidden: false,
            pane_cwd: BTreeMap::new(),
            pane_resume: BTreeMap::new(),
            collapsed_worktrees: Vec::new(),
            worktree_labels: BTreeMap::new(),
            keep_newer_file: false,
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

    /// Every pane id and every session shown once across all worktrees (see
    /// `WorktreeTabs::dedupe`); worktrees left without tabs go, and `next_pane` moves past
    /// every id in use.
    pub fn dedupe(&mut self) -> bool {
        let used = self
            .worktrees
            .values()
            .flat_map(|w| w.tabs().flat_map(|t| t.leaves()))
            .map(|(p, _)| p.0)
            .max()
            .unwrap_or(0);
        let mut next = self.next_pane.max(used + 1).max(1);
        let mut panes = BTreeSet::new();
        let mut sessions = BTreeSet::new();
        let mut changed = false;
        for wt in self.worktrees.values_mut() {
            changed |= wt.dedupe(&mut panes, &mut sessions, &mut || {
                next += 1;
                PaneId(next - 1)
            });
        }
        self.next_pane = next;
        self.worktrees.retain(|_, w| !w.is_empty());
        changed
    }
}

/// `<path>.v<version>.bak`.
fn backup_path(path: &Path, version: u32) -> PathBuf {
    let mut bak = path.as_os_str().to_owned();
    bak.push(format!(".v{version}.bak"));
    PathBuf::from(bak)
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
                // A newer 22nd wrote it: keep a copy before this version writes over it.
                let bak = backup_path(path, layout.version);
                let kept = bak.exists() || std::fs::copy(path, &bak).is_ok();
                eprintln!(
                    "22nd: layout version {} is newer than {LAYOUT_VERSION}; reading what it \
                     knows; {}",
                    layout.version,
                    if kept {
                        format!("the original is kept as {}", bak.display())
                    } else {
                        "it could not be backed up, so it will not be overwritten".to_owned()
                    }
                );
                layout.keep_newer_file = !kept;
            }
            // Older entries were migrated while parsing; the next save writes this version.
            layout.version = LAYOUT_VERSION;
            layout.dedupe();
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

/// The layout to start with. With `reopen` off the saved tabs are not read (`worktrees`
/// cleared; `selected`, `collapsed`, `sidebar_hidden` stay), but `reconcile` still adopts every
/// terminal alive in the daemon as a tab: the setting never kills or hides running terminals.
pub fn load_for_launch(path: &Path, reopen: bool) -> LayoutFile {
    let mut layout = load(path);
    if !reopen {
        layout.worktrees.clear();
    }
    layout
}

/// Write atomically (temp file + rename).
pub fn save(path: &Path, layout: &LayoutFile) -> io::Result<()> {
    if layout.keep_newer_file {
        return Err(io::Error::other(
            "the layout file is from a newer 22nd and has no backup; not overwriting it",
        ));
    }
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
    use crate::geom;
    use crate::workspace::panes::Dir;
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

    fn area() -> geom::Rect {
        geom::Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(800.0, 600.0))
    }

    /// `/a`: tab 1 = panes 1|2 (sessions 1, 2), tab 2 = pane 3 (session 3). `/b`: pane 4 (4).
    fn sample() -> LayoutFile {
        let mut l = LayoutFile::default();
        let mut t1 = Tab::new(l.alloc_pane(), 1);
        let p2 = l.alloc_pane();
        assert!(t1.split(Dir::Right, p2, 2, area(), geom::vec2(10.0, 10.0)));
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

    /// Review Focus 1: a `layout.json` written by the pre-move build (two worktrees, two
    /// groups split right at 0.4, a down split) loads and saves back byte for byte.
    #[test]
    fn layout_fixture_round_trips_bytes() {
        let fixture = include_bytes!("../../tests/fixtures/layout-v2.json");
        let dir = crate::test_env::tempdir();
        let path = dir.path().join("layout.json");
        std::fs::write(&path, fixture).unwrap();
        let l = load(&path);
        assert_eq!(l.version, 2);
        assert_eq!(l.worktrees.len(), 2);
        assert_eq!(l.worktrees[Path::new("/a")].group_count(), 2);
        assert_eq!(l.epoch, Some(0xfeed));
        assert!(l.sidebar_hidden);
        save(&path, &l).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), fixture);
    }

    /// G6: the v2 fixture (no labels) loads unlabeled and saves back unchanged (line endings
    /// normalized, so this runs on a CRLF checkout too); labels set on a tab and a pane are
    /// written and read back.
    #[test]
    fn labels_are_optional_in_the_layout() {
        let fixture =
            String::from_utf8(include_bytes!("../../tests/fixtures/layout-v2.json").to_vec())
                .unwrap()
                .replace("\r\n", "\n");
        assert!(!fixture.contains("label"));
        let dir = crate::test_env::tempdir();
        let path = dir.path().join("layout.json");
        std::fs::write(&path, &fixture).unwrap();
        let mut l = load(&path);
        for tab in l.worktrees.values().flat_map(|w| w.tabs()) {
            assert_eq!(tab.label, None);
            assert!(tab
                .leaves()
                .iter()
                .all(|(p, _)| tab.pane_label(*p).is_none()));
        }
        save(&path, &l).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), fixture);
        let wt = l.worktrees.get_mut(Path::new("/b")).unwrap();
        let tab = wt.tabs_mut().next().unwrap();
        tab.label = Some("auth".into());
        assert!(tab.set_pane_label(PaneId(4), Some("server".into())));
        save(&path, &l).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"label\": \"auth\"") && text.contains("\"label\": \"server\""));
        assert_eq!(load(&path), l);
    }

    /// G8: a divider's drag mark is saved in `layout.json` and read back; a file written
    /// before it (the v2 fixture, parsed: its bytes are checked elsewhere) loads unmarked and
    /// saves without the key.
    #[test]
    fn layout_drag_marks_are_optional() {
        let dir = crate::test_env::tempdir();
        let path = dir.path().join("layout.json");
        let fixture = include_bytes!("../../tests/fixtures/layout-v2.json");
        assert!(!std::str::from_utf8(fixture).unwrap().contains("user_sized"));
        std::fs::write(&path, fixture).unwrap();
        let l = load(&path);
        assert_eq!(l.worktrees.len(), 2);
        save(&path, &l).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("user_sized"), "{text}");
        assert_eq!(load(&path), l);
        // A dragged divider in `/a`'s first tab is written and read back.
        let mut l = sample();
        let wt = l.worktrees.get_mut(Path::new("/a")).unwrap();
        wt.tabs_mut().next().unwrap().drag_ratio(&[], 0.3);
        save(&path, &l).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("\"user_sized\": true").count(), 1, "{text}");
        assert_eq!(load(&path), l);
    }

    #[test]
    fn layout_pane_cwd_is_optional() {
        let dir = crate::test_env::tempdir();
        let path = dir.path().join("layout.json");
        // A v2 file without the key loads with an empty map and is not given one on save.
        let fixture = include_bytes!("../../tests/fixtures/layout-v2.json");
        assert!(!std::str::from_utf8(fixture).unwrap().contains("pane_cwd"));
        std::fs::write(&path, fixture).unwrap();
        let l = load(&path);
        assert!(l.pane_cwd.is_empty());
        save(&path, &l).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), fixture);
        // A filled map is written and read back.
        let mut l = sample();
        l.pane_cwd.insert(1, "/a/src".into());
        save(&path, &l).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("pane_cwd"), "{text}");
        assert_eq!(load(&path).pane_cwd, l.pane_cwd);
    }

    /// A malformed `pane_cwd` (wrong type, a non-numeric key, a non-path value) loads as an
    /// empty map; the rest of the layout is kept.
    #[test]
    fn malformed_pane_cwd_loads_empty_and_keeps_layout() {
        let dir = crate::test_env::tempdir();
        let path = dir.path().join("layout.json");
        let good = serde_json::to_value(sample()).unwrap();
        for bad in [
            serde_json::json!(5),
            serde_json::json!("x"),
            serde_json::json!([1, 2]),
            serde_json::json!({"one": "/a"}),
            serde_json::json!({"1": 7}),
        ] {
            let mut v = good.clone();
            v["pane_cwd"] = bad.clone();
            std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
            let l = load(&path);
            assert!(l.pane_cwd.is_empty(), "{bad}");
            assert_eq!(l.worktrees, sample().worktrees, "{bad}");
            assert_eq!(l.epoch, Some(0xfeed), "{bad}");
        }
    }

    /// F1: `pane_resume` is optional (older files load, an empty map is not written), round
    /// trips, and an entry with a bad id, agent or account is dropped alone.
    #[test]
    fn layout_pane_resume_round_trips_and_drops_bad_entries() {
        use crate::workspace::resume::{PaneResume, ResumeAccount};
        use twenty2nd_accounts::AccountId;
        use twenty2nd_proto::{AgentKind, ResumeId};
        const ID: &str = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";
        let dir = crate::test_env::tempdir();
        let path = dir.path().join("layout.json");
        let fixture = include_bytes!("../../tests/fixtures/layout-v2.json");
        assert!(!std::str::from_utf8(fixture)
            .unwrap()
            .contains("pane_resume"));
        std::fs::write(&path, fixture).unwrap();
        let l = load(&path);
        assert!(l.pane_resume.is_empty());
        save(&path, &l).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("pane_resume"), "not written empty");

        let mut l = sample();
        let rec = PaneResume {
            agent: AgentKind::Codex,
            id: ResumeId::parse(ID).unwrap(),
            cwd: "/a/src".into(),
            account: Some(ResumeAccount::Account(AccountId::parse("work").unwrap())),
        };
        l.pane_resume.insert(1, rec.clone());
        save(&path, &l).unwrap();
        assert_eq!(load(&path).pane_resume, l.pane_resume);

        let mut v = serde_json::to_value(&l).unwrap();
        let good = v["pane_resume"]["1"].clone();
        let mut bad_id = good.clone();
        bad_id["id"] = serde_json::json!("$(reboot)");
        let mut bad_agent = good.clone();
        bad_agent["agent"] = serde_json::json!("Vim");
        let mut bad_account = good.clone();
        bad_account["account"] = serde_json::json!({"account": "x'y"});
        v["pane_resume"] = serde_json::json!({
            "1": good, "2": bad_id, "3": bad_agent, "4": bad_account, "five": good,
        });
        std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
        let back = load(&path);
        assert_eq!(
            back.pane_resume.into_iter().collect::<Vec<_>>(),
            vec![(1, rec)]
        );
        for bad in [serde_json::json!(5), serde_json::json!([1])] {
            v["pane_resume"] = bad;
            std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
            let l = load(&path);
            assert!(l.pane_resume.is_empty());
            assert_eq!(l.worktrees, sample().worktrees);
        }
    }

    #[test]
    fn layout_round_trip() {
        let dir = crate::test_env::tempdir();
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
                crate::workspace::groups::Side::Right,
                area(),
                geom::vec2(100.0, 100.0)
            )
            .is_some());
        l
    }

    #[test]
    fn grouped_layout_round_trip() {
        let dir = crate::test_env::tempdir();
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
        let dir = crate::test_env::tempdir();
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
    fn reopen_off_starts_without_saved_tabs() {
        let dir = crate::test_env::tempdir();
        let path = dir.path().join("layout.json");
        let mut l = sample();
        l.sidebar_hidden = true;
        save(&path, &l).unwrap();
        let on = load_for_launch(&path, true);
        assert_eq!(on.worktrees.len(), 2);
        let off = load_for_launch(&path, false);
        assert!(off.worktrees.is_empty());
        assert!(off.sidebar_hidden);
        assert_eq!(off.selected, Some("/a".into()));
        assert_eq!(off.collapsed, vec![PathBuf::from("/r")]);
    }

    #[test]
    fn reopen_off_still_adopts_live_sessions() {
        let dir = crate::test_env::tempdir();
        let path = dir.path().join("layout.json");
        save(&path, &sample()).unwrap();
        let mut off = load_for_launch(&path, false);
        reconcile(&mut off, &[info(2, "/a"), info(7, "/c")]);
        assert_eq!(off.worktrees.len(), 2);
        let sessions: Vec<u64> = off
            .worktrees
            .values()
            .flat_map(|w| w.tabs().flat_map(|t| t.leaves()))
            .map(|(_, s)| s)
            .collect();
        assert_eq!(sessions.len(), 2);
        assert!(sessions.contains(&2) && sessions.contains(&7));
        assert!(off.next_pane > 4, "pane ids never collide with saved ones");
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

    /// A file from a newer 22nd: kept as `layout.json.v3.bak` before anything is written
    /// over it, byte for byte.
    #[test]
    fn newer_layout_is_backed_up_before_it_is_overwritten() {
        let dir = crate::test_env::tempdir();
        let path = dir.path().join("layout.json");
        let newer = br#"{"version":3,"next_pane":5,"selected":"/a","future_field":{"x":1}}"#;
        std::fs::write(&path, newer).unwrap();
        let l = load(&path);
        assert_eq!(l.selected.as_deref(), Some(Path::new("/a")));
        let bak = dir.path().join("layout.json.v3.bak");
        assert_eq!(std::fs::read(&bak).unwrap(), newer);
        save(&path, &l).unwrap();
        assert_eq!(
            std::fs::read(&bak).unwrap(),
            newer,
            "the backup is never rewritten"
        );
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("\"version\": 2"));
        // A read-only directory is a Unix permission (Windows has no mode bits).
        #[cfg(unix)]
        {
            // A backup that cannot be made: the newer file is left alone.
            let ro = dir.path().join("ro");
            std::fs::create_dir(&ro).unwrap();
            let path = ro.join("layout.json");
            std::fs::write(&path, newer).unwrap();
            let mut perms = std::fs::metadata(&ro).unwrap().permissions();
            std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o500);
            std::fs::set_permissions(&ro, perms.clone()).unwrap();
            let l = load(&path);
            assert!(save(&path, &l).is_err());
            std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o700);
            std::fs::set_permissions(&ro, perms).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), newer);
            assert!(l.keep_newer_file);
        }
    }

    /// Even where it could write, a layout marked `keep_newer_file` refuses to save, and the
    /// file on disk is left as it was. Needs no permission tricks (the marking is set directly
    /// instead of by a failed backup), so it runs on every platform.
    #[test]
    fn keep_newer_file_refuses_even_where_it_could_write() {
        let dir = crate::test_env::tempdir();
        let newer = br#"{"version":3,"next_pane":5,"selected":"/a","future_field":{"x":1}}"#;
        let path = dir.path().join("layout.json");
        std::fs::write(&path, newer).unwrap();
        let l = LayoutFile {
            keep_newer_file: true,
            ..sample()
        };
        assert!(save(&path, &l).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), newer);
        let fresh = dir.path().join("fresh.json");
        assert!(save(&fresh, &l).is_err());
        assert!(!fresh.exists());
    }

    /// Two worktrees that share a pane id and a session (a hand-edited file): after loading
    /// every pane id and every session is shown once, and new panes get fresh ids.
    #[test]
    fn load_makes_panes_and_sessions_unique() {
        let dir = crate::test_env::tempdir();
        let path = dir.path().join("layout.json");
        let mut l = LayoutFile::default();
        l.worktrees.insert(
            "/a".into(),
            WorktreeTabs::single(vec![Tab::new(PaneId(1), 5), Tab::new(PaneId(2), 6)], 0),
        );
        l.worktrees.insert(
            "/b".into(),
            WorktreeTabs::single(vec![Tab::new(PaneId(1), 7), Tab::new(PaneId(3), 5)], 0),
        );
        l.worktrees.insert(
            "/c".into(),
            WorktreeTabs::single(vec![Tab::new(PaneId(9), 6)], 0),
        );
        l.next_pane = 2;
        save(&path, &l).unwrap();
        let l = load(&path);
        let mut panes = Vec::new();
        let mut sessions = Vec::new();
        for wt in l.worktrees.values() {
            for t in wt.tabs() {
                for (p, s) in t.leaves() {
                    panes.push(p);
                    sessions.push(s);
                }
            }
        }
        let (np, ns) = (panes.len(), sessions.len());
        panes.sort();
        panes.dedup();
        sessions.sort();
        sessions.dedup();
        assert_eq!((panes.len(), sessions.len()), (np, ns));
        assert_eq!(sessions, vec![5, 6, 7]);
        // `/c` showed only a repeated session: it is gone.
        assert!(!l.worktrees.contains_key(Path::new("/c")));
        assert!(l.next_pane > panes.last().unwrap().0);
    }

    #[test]
    fn layout_without_epoch_loads_with_none() {
        let dir = crate::test_env::tempdir();
        let path = dir.path().join("layout.json");
        std::fs::write(&path, br#"{"version":1,"next_pane":3}"#).unwrap();
        let l = load(&path);
        assert_eq!((l.epoch, l.next_pane), (None, 3));
    }

    #[test]
    fn missing_layout_is_default() {
        let dir = crate::test_env::tempdir();
        assert_eq!(load(&dir.path().join("layout.json")), LayoutFile::default());
    }

    #[test]
    fn corrupt_layout_starts_fresh() {
        let dir = crate::test_env::tempdir();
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

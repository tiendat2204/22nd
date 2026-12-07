//! Layout rebuild (R2 plan, R6 flow): after a daemon restart or a reboot the saved layout is
//! kept and each pane gets a fresh shell in its last directory (`LayoutFile::pane_cwd`). Off
//! (`Features::rebuild_layout`): today's code path.
//!
//! Scaffold (A0): empty; R2 / R6 fill it.

use std::path::{Path, PathBuf};

use twenty2nd_proto::SessionId;

use crate::workspace::layout::LayoutFile;
use crate::workspace::panes::PaneId;

/// Most panes rebuilt at once; the rest are dropped (and counted) so a huge saved layout
/// cannot start hundreds of shells.
pub const REBUILD_CAP: usize = 32;

/// One shell to start for a saved pane: `old` is the dead session the pane showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Respawn {
    pub worktree: PathBuf,
    pub pane: PaneId,
    pub old: SessionId,
    pub cwd: PathBuf,
}

/// The shells to start after a restart: every leaf of every saved worktree whose directory
/// still exists (`is_dir`), worktrees in layout (sorted path) order, then tab order, then
/// reading order. The cwd is the pane's saved directory when absolute and still a directory,
/// else the worktree. Leaves past `cap` are dropped; the second value counts them.
pub fn rebuild_plan(
    layout: &LayoutFile,
    is_dir: &dyn Fn(&Path) -> bool,
    cap: usize,
) -> (Vec<Respawn>, usize) {
    let mut plan = Vec::new();
    let mut dropped = 0;
    for (worktree, tabs) in &layout.worktrees {
        if !is_dir(worktree) {
            continue;
        }
        for (pane, old) in tabs.tabs().flat_map(|t| t.leaves()) {
            if plan.len() >= cap {
                dropped += 1;
                continue;
            }
            let cwd = match layout.pane_cwd.get(&pane.0) {
                Some(p) if p.is_absolute() && is_dir(p) => p.clone(),
                _ => worktree.clone(),
            };
            plan.push(Respawn {
                worktree: worktree.clone(),
                pane,
                old,
                cwd,
            });
        }
    }
    (plan, dropped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom;
    use crate::workspace::groups::WorktreeTabs;
    use crate::workspace::panes::{Dir, Tab};

    fn area() -> geom::Rect {
        geom::Rect::from_min_size(geom::pos2(0.0, 0.0), geom::vec2(1000.0, 800.0))
    }

    /// `/a`: tab 1 = panes 1|2 (sessions 1, 2), tab 2 = pane 3 (3). `/b`: pane 4 (4).
    fn sample() -> LayoutFile {
        let mut l = LayoutFile::default();
        let mut t1 = Tab::new(l.alloc_pane(), 1);
        let p2 = l.alloc_pane();
        assert!(t1.split(Dir::Right, p2, 2, area(), geom::vec2(10.0, 10.0)));
        let t2 = Tab::new(l.alloc_pane(), 3);
        l.worktrees
            .insert("/a".into(), WorktreeTabs::single(vec![t1, t2], 0));
        let t3 = Tab::new(l.alloc_pane(), 4);
        l.worktrees
            .insert("/b".into(), WorktreeTabs::single(vec![t3], 0));
        l
    }

    fn all(_: &Path) -> bool {
        true
    }

    #[test]
    fn plan_covers_every_leaf_in_order() {
        let mut l = sample();
        l.pane_cwd.insert(2, "/a/sub".into());
        let (plan, dropped) = rebuild_plan(&l, &all, REBUILD_CAP);
        assert_eq!(dropped, 0);
        let got: Vec<_> = plan
            .iter()
            .map(|r| {
                (
                    r.worktree.to_str().unwrap(),
                    r.pane.0,
                    r.old,
                    r.cwd.to_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("/a", 1, 1, "/a"),
                ("/a", 2, 2, "/a/sub"),
                ("/a", 3, 3, "/a"),
                ("/b", 4, 4, "/b"),
            ]
        );
    }

    #[test]
    fn missing_cwd_falls_back_to_worktree() {
        let mut l = sample();
        l.pane_cwd.insert(1, "/gone".into());
        let (plan, _) = rebuild_plan(&l, &|p| p != Path::new("/gone"), REBUILD_CAP);
        assert_eq!(plan[0].cwd, PathBuf::from("/a"));
    }

    #[test]
    fn relative_or_missing_cwd_rejected() {
        let mut l = sample();
        l.pane_cwd.insert(1, "rel/dir".into());
        let (plan, _) = rebuild_plan(&l, &all, REBUILD_CAP);
        assert_eq!(plan[0].cwd, PathBuf::from("/a"));
        // pane 3 has no entry at all
        assert_eq!(plan[2].cwd, PathBuf::from("/a"));
    }

    #[test]
    fn missing_worktree_skipped() {
        let l = sample();
        let (plan, dropped) = rebuild_plan(&l, &|p| p != Path::new("/a"), REBUILD_CAP);
        assert_eq!(dropped, 0);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].worktree, PathBuf::from("/b"));
    }

    #[test]
    fn cap_drops_rest_and_counts() {
        let l = sample();
        let (plan, dropped) = rebuild_plan(&l, &all, 3);
        assert_eq!(plan.len(), 3);
        assert_eq!(dropped, 1);
        assert_eq!(plan[2].pane.0, 3);
        let (none, d) = rebuild_plan(&l, &all, 0);
        assert!(none.is_empty());
        assert_eq!(d, 4);
        assert_eq!(REBUILD_CAP, 32);
    }
}

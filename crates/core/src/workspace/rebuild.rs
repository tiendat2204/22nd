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

/// What to do after a restart (see `rebuild_plan`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RebuildPlan {
    /// Shells to start, in priority order.
    pub respawn: Vec<Respawn>,
    /// Panes of tabs that did not fit under the cap, as `(worktree, pane)`. R6 closes them
    /// through the normal close path, so no split is left half built.
    pub dropped: Vec<(PathBuf, PaneId)>,
    /// Panes of worktrees whose directory is gone: R6 removes them or marks them exited.
    pub skipped: Vec<(PathBuf, PaneId)>,
}

impl RebuildPlan {
    /// Count of dropped panes (the old `dropped` number).
    pub fn dropped_count(&self) -> usize {
        self.dropped.len()
    }
}

/// The shells to start after a restart.
///
/// Worktrees are taken in `order` (R6 passes `layout.selected`, then
/// `WorkspaceCore::worktree_order()`); layout keys missing from `order` follow in sorted path
/// order and names in `order` that are not in the layout are ignored. Inside a worktree the
/// active tab comes first, then the others in tab order; panes in reading order.
///
/// Whole tabs are taken while `respawn.len() + tab_leaves <= cap`; the first tab is always
/// taken. The first tab that does not fit, and everything after it, goes to `dropped`.
/// Panes of a worktree that fails `is_dir` go to `skipped` (not counted against the cap).
///
/// A pane's cwd is its saved directory when absolute and `is_dir`, else the worktree.
/// `is_dir` does not prove the directory can be entered: if a spawn with the saved cwd
/// fails, R6 should retry once with the worktree root.
pub fn rebuild_plan(
    layout: &LayoutFile,
    order: &[PathBuf],
    is_dir: &dyn Fn(&Path) -> bool,
    cap: usize,
) -> RebuildPlan {
    let mut keys: Vec<&PathBuf> = Vec::new();
    for p in order {
        if let Some((k, _)) = layout.worktrees.get_key_value(p) {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    for k in layout.worktrees.keys() {
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    let mut out = RebuildPlan::default();
    let mut full = false;
    for worktree in keys {
        let tabs = &layout.worktrees[worktree];
        if !is_dir(worktree) {
            for (pane, _) in tabs.tabs().flat_map(|t| t.leaves()) {
                out.skipped.push((worktree.clone(), pane));
            }
            continue;
        }
        let active = tabs.active_tab();
        let ordered = active.into_iter().chain(
            tabs.tabs()
                .filter(|t| !active.is_some_and(|a| std::ptr::eq(a, *t))),
        );
        for tab in ordered {
            let leaves = tab.leaves();
            if !full && (out.respawn.is_empty() || out.respawn.len() + leaves.len() <= cap) {
                for (pane, old) in leaves {
                    let cwd = match layout.pane_cwd.get(&pane.0) {
                        Some(p) if p.is_absolute() && is_dir(p) => p.clone(),
                        _ => worktree.clone(),
                    };
                    out.respawn.push(Respawn {
                        worktree: worktree.clone(),
                        pane,
                        old,
                        cwd,
                    });
                }
            } else {
                full = true;
                out.dropped
                    .extend(leaves.into_iter().map(|(p, _)| (worktree.clone(), p)));
            }
        }
    }
    out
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

    fn plan(l: &LayoutFile, order: &[&str], cap: usize) -> RebuildPlan {
        let order: Vec<PathBuf> = order.iter().map(PathBuf::from).collect();
        rebuild_plan(l, &order, &all, cap)
    }

    fn panes(p: &RebuildPlan) -> Vec<u64> {
        p.respawn.iter().map(|r| r.pane.0).collect()
    }

    #[test]
    fn plan_covers_every_leaf_in_order() {
        let mut l = sample();
        l.pane_cwd.insert(2, "/a/sub".into());
        let p = plan(&l, &[], REBUILD_CAP);
        assert!(p.dropped.is_empty() && p.skipped.is_empty());
        let got: Vec<_> = p
            .respawn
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
        // /a's active tab is index 0 here (panes 1|2), then tab 2.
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
        let p = rebuild_plan(&l, &[], &|p| p != Path::new("/gone"), REBUILD_CAP);
        assert_eq!(p.respawn[0].cwd, PathBuf::from("/a"));
    }

    #[test]
    fn relative_or_missing_cwd_rejected() {
        let mut l = sample();
        l.pane_cwd.insert(1, "rel/dir".into());
        let p = plan(&l, &[], REBUILD_CAP);
        assert_eq!(p.respawn[0].cwd, PathBuf::from("/a"));
        assert_eq!(p.respawn[2].cwd, PathBuf::from("/a"));
    }

    #[test]
    fn pane_cwd_for_a_pane_not_in_the_tree_is_ignored() {
        let mut l = sample();
        l.pane_cwd.insert(99, "/zzz".into());
        let p = plan(&l, &[], REBUILD_CAP);
        assert_eq!(p.respawn.len(), 4);
        assert!(p.respawn.iter().all(|r| r.cwd != Path::new("/zzz")));
    }

    #[test]
    fn missing_worktree_skipped_and_listed() {
        let l = sample();
        let p = rebuild_plan(&l, &[], &|p| p != Path::new("/a"), REBUILD_CAP);
        assert!(p.dropped.is_empty());
        assert_eq!(panes(&p), vec![4]);
        assert_eq!(
            p.skipped,
            vec![
                (PathBuf::from("/a"), PaneId(1)),
                (PathBuf::from("/a"), PaneId(2)),
                (PathBuf::from("/a"), PaneId(3)),
            ]
        );
    }

    #[test]
    fn empty_worktree_tabs_yield_nothing() {
        let mut l = sample();
        l.worktrees
            .insert("/c".into(), WorktreeTabs::single(vec![], 0));
        let p = plan(&l, &[], REBUILD_CAP);
        assert_eq!(p.respawn.len(), 4);
        assert!(p.dropped.is_empty() && p.skipped.is_empty());
    }

    #[test]
    fn cap_drops_whole_tabs_and_lists_them() {
        let l = sample();
        // cap 2: tab (1|2) fits exactly; tab 3 and /b's pane 4 are dropped.
        let p = plan(&l, &[], 2);
        assert_eq!(panes(&p), vec![1, 2]);
        assert_eq!(
            p.dropped,
            vec![
                (PathBuf::from("/a"), PaneId(3)),
                (PathBuf::from("/b"), PaneId(4))
            ]
        );
        assert_eq!(p.dropped_count(), 2);
    }

    #[test]
    fn cap_landing_mid_tab_drops_that_whole_tab() {
        let l = sample();
        // /b first: pane 4 fits (1 of 2).
        let p = plan(&l, &["/b"], 2);
        assert_eq!(panes(&p), vec![4]);
        // tab 1|2 would make 3 > 2: dropped whole, and so is everything after it.
        assert_eq!(
            p.dropped,
            vec![
                (PathBuf::from("/a"), PaneId(1)),
                (PathBuf::from("/a"), PaneId(2)),
                (PathBuf::from("/a"), PaneId(3)),
            ]
        );
    }

    #[test]
    fn first_tab_is_always_taken() {
        let l = sample();
        let p = plan(&l, &[], 0);
        assert_eq!(panes(&p), vec![1, 2]);
        assert_eq!(p.dropped.len(), 2);
    }

    #[test]
    fn order_overrides_path_order_when_the_cap_bites() {
        let l = sample();
        let p = plan(&l, &["/b", "/a"], 3);
        assert_eq!(panes(&p), vec![4, 1, 2]);
        assert_eq!(p.dropped, vec![(PathBuf::from("/a"), PaneId(3))]);
        // Unlisted keys are appended sorted; unknown names ignored.
        let p = plan(&l, &["/nope"], REBUILD_CAP);
        assert_eq!(panes(&p), vec![1, 2, 3, 4]);
    }

    #[test]
    fn cap_spanning_two_worktrees_with_order() {
        let l = sample();
        let p = plan(&l, &["/b", "/a"], 4);
        assert_eq!(panes(&p), vec![4, 1, 2, 3]);
        assert!(p.dropped.is_empty());
    }

    #[test]
    fn active_tab_comes_first() {
        let mut l = sample();
        l.worktrees
            .get_mut(Path::new("/a"))
            .unwrap()
            .focused_group_mut()
            .active = 1;
        let p = plan(&l, &[], REBUILD_CAP);
        assert_eq!(panes(&p), vec![3, 1, 2, 4]);
        let p = plan(&l, &[], 1);
        assert_eq!(panes(&p), vec![3]);
    }
}

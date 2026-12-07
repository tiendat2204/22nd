//! Layout rebuild (R2 plan, R6 flow): after a daemon restart or a reboot the saved layout is
//! kept and each pane gets a fresh shell in its last directory (`LayoutFile::pane_cwd`). Off
//! (`Features::rebuild_layout`): today's code path.
//!
//! R6 wires it into `on_new_epoch` (a daemon restart while the app runs) and a launch-time
//! `bind_layout` with a foreign epoch (a reboot, or a restart while the app was closed): the
//! saved tree stays, each planned leaf gets a placeholder id and a shell (shim env as
//! `new_tab`), and the rest close as an ordinary pane close does. Shells start only once
//! `maybe_start`'s gate is open (snapshot, epoch, account shims settled); until then and
//! until they resolve, `layout.json` is not written. A pane that ran Claude Code or Codex
//! resumes its conversation in its shell (F1, `resume.rs`), once.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use twenty2nd_proto::{SessionId, SessionInfo, SpawnSpec};

use crate::workspace::core::{WorkspaceCore, SPAWN_SIZE};
use crate::workspace::groups::WorktreeTabs;
use crate::workspace::layout::{self, LayoutFile};
use crate::workspace::panes::PaneId;
use crate::workspace::resume::{resume_for, PaneResume};
use crate::workspace::snapshot::tag_of;
use crate::workspace::spawn::{Spawned, Typed};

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
    /// The conversation to resume in it (F1): the pane's saved record, only when its
    /// directory is this `cwd` and exists (`resume::resume_for`).
    pub resume: Option<PaneResume>,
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
/// A pane's cwd is its saved directory when absolute and `is_dir`, else the worktree. Its
/// saved conversation (`pane_resume`) comes along only when recorded in that very directory.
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
                    let resume = resume_for(layout.pane_resume.get(&pane.0), &cwd, is_dir);
                    out.respawn.push(Respawn {
                        worktree: worktree.clone(),
                        pane,
                        old,
                        cwd,
                        resume,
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

/// Run `spawn` in `cwd`; when that fails and `cwd` is not `root`, once more in `root` (a saved
/// directory can pass `is_dir` and still not be enterable).
pub fn spawn_with_fallback<T>(
    cwd: &Path,
    root: &Path,
    mut spawn: impl FnMut(&Path) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    match spawn(cwd) {
        Err(_) if cwd != root => spawn(root),
        r => r,
    }
}

/// The status line after a rebuild: how many terminals came back, how many were closed (over
/// the cap, or with their worktree gone), and how many agents are being resumed (`resumed`),
/// else that agents need starting again.
pub fn rebuild_message(plan: &RebuildPlan, cap: usize, resumed: usize) -> String {
    let n = plan.respawn.len();
    let mut msg = format!(
        "The daemon restarted: rebuilt {n} terminal{}",
        if n == 1 { "" } else { "s" }
    );
    let dropped = plan.dropped_count();
    if dropped > 0 {
        msg.push_str(&format!(", closed {dropped} over the limit of {cap}"));
    }
    let skipped = plan.skipped.len();
    if skipped > 0 {
        msg.push_str(&format!(", closed {skipped} whose worktree is gone"));
    }
    if resumed > 0 {
        msg.push_str(&format!(
            " (resuming {resumed} agent{})",
            if resumed == 1 { "" } else { "s" }
        ));
    } else {
        msg.push_str(" (agents need restarting)");
    }
    msg
}

/// A rebuild in progress: a saved layout waiting for the start gate, then the placeholders of
/// the shells it started. Lives in [`WorkspaceCore::rebuild`]; empty with the flag off.
#[derive(Debug, Default)]
pub struct RebuildState {
    /// The saved layout (old ids and all) waiting for the snapshot, the epoch and the account
    /// shims (`run_due_rebuild`); the view shows today's reconciled layout meanwhile.
    due: Option<LayoutFile>,
    /// `due` was set by a daemon restart (not at launch): if nothing is left to rebuild when
    /// the gate opens, today's restart fallback runs (message and a fresh tab).
    due_restart: bool,
    /// Placeholders of rebuilt shells still starting.
    pending: BTreeSet<SessionId>,
    /// Rebuilt shells that failed to start (both tries), counted on the job threads.
    failed: Arc<AtomicUsize>,
    /// The status line once every shell has started (or failed).
    summary: String,
}

impl RebuildState {
    /// A rebuild is waiting or its shells are still starting: `layout.json` keeps the saved
    /// tree on disk until they resolve (nothing provisional or half rebuilt is written).
    pub fn holds_save(&self) -> bool {
        self.due.is_some() || !self.pending.is_empty()
    }

    /// A saved layout is waiting for the start gate.
    pub fn is_due(&self) -> bool {
        self.due.is_some()
    }
}

/// The rebuild summary once every shell has resolved, naming any that failed to start (a
/// failed spawn's own message would otherwise replace the summary).
pub fn with_failures(mut summary: String, failed: usize) -> String {
    if failed > 0 {
        summary.push_str(&format!("; {failed} failed to start"));
    }
    summary
}

impl WorkspaceCore {
    /// What a rebuild needs before its shells start: the sidebar order (snapshot), the epoch,
    /// and the account shims installed (`maybe_start`'s gate).
    fn rebuild_gate_open(&self) -> bool {
        self.snapshot.loaded && !self.epoch_pending && self.accounts.settled()
    }

    /// `on_new_epoch`'s rebuild (`Features::rebuild_layout`), after the old lineage's state is
    /// cleared: keep the saved tree and give each planned pane a fresh shell, now or (gate
    /// closed) from `run_due_rebuild`. False (today's path runs) with the flag off or nothing
    /// to rebuild.
    pub(crate) fn rebuild_on_new_epoch(&mut self) -> bool {
        if !self.features.rebuild_layout {
            return false;
        }
        self.rebuild.pending.clear();
        if self.rebuild_gate_open() {
            // A launch rebuild still waiting (the epoch went away meanwhile) is planned from
            // its saved tree, not from the interim layout whose shells would be discarded.
            let interim = self.restore_due();
            let Some(plan) = self.plan_rebuild() else {
                if let Some(interim) = interim {
                    self.layout.worktrees = interim;
                }
                return false;
            };
            self.start_rebuild(&plan, &[]);
        } else {
            if self.rebuild.due.is_none() {
                if self.plan_rebuild().is_none() {
                    return false;
                }
                self.rebuild.due = Some(self.layout.clone());
                self.rebuild.due_restart = true;
            }
            layout::reconcile(&mut self.layout, &[]);
            self.message = Some("The daemon restarted: rebuilding terminals".to_owned());
        }
        self.layout.epoch = self.epoch;
        self.mark_changed();
        self.infos_at = None;
        true
    }

    /// `bind_layout` at launch when the layout was saved under another (or no) epoch: keep the
    /// saved layout aside for `run_due_rebuild` and let today's bind run (old ids are never
    /// bound; live sessions are adopted).
    pub(crate) fn rebuild_on_bind(&mut self, e: u64) {
        if self.features.rebuild_layout
            && self.layout.epoch != Some(e)
            && self.rebuild.due.is_none()
            && self.plan_rebuild().is_some()
        {
            self.rebuild.due = Some(self.layout.clone());
            self.rebuild.due_restart = false;
        }
    }

    /// Put a waiting saved layout back in place of the interim one (whose worktrees are
    /// returned). Its adopted tabs come back through the caller's reconcile; every saved leaf
    /// is planned, so no old id survives.
    fn restore_due(&mut self) -> Option<std::collections::BTreeMap<PathBuf, WorktreeTabs>> {
        let saved = self.rebuild.due.take()?;
        let interim = std::mem::replace(&mut self.layout.worktrees, saved.worktrees);
        self.layout.pane_cwd = saved.pane_cwd;
        self.layout.pane_resume = saved.pane_resume;
        self.layout.next_pane = self.layout.next_pane.max(saved.next_pane);
        Some(interim)
    }

    /// From `maybe_start`, every tick (`Features::rebuild_layout` only): once the gate opens,
    /// rebuild a waiting saved layout (before the first selection, so the plain start opens no
    /// shell of its own beside it); once the rebuilt shells have all resolved, show the
    /// summary with any failures and let the layout be saved.
    pub(crate) fn run_due_rebuild(&mut self) {
        if !self.rebuild.pending.is_empty() {
            let starting: BTreeSet<SessionId> =
                self.pending_spawns.iter().map(|p| p.placeholder).collect();
            self.rebuild.pending.retain(|id| starting.contains(id));
            if self.rebuild.pending.is_empty() {
                let failed = self.rebuild.failed.load(Ordering::Relaxed);
                let summary = std::mem::take(&mut self.rebuild.summary);
                self.message = Some(with_failures(summary, failed));
                self.mark_changed();
            }
        }
        if self.rebuild.due.is_none() || !self.rebuild_gate_open() {
            return;
        }
        // The saved tree replaces the interim one. A tab the user opened in the interim
        // (before the shims settled) is replaced too: its pane goes, and its shell is stopped
        // when it comes up (`poll_spawns` finds no pane for it).
        let Some(interim) = self.restore_due() else {
            return;
        };
        match self.plan_rebuild() {
            Some(plan) => {
                let sessions: Vec<SessionInfo> = self.infos.values().cloned().collect();
                self.start_rebuild(&plan, &sessions);
            }
            None => {
                self.layout.worktrees = interim;
                self.mark_changed();
                // Nothing left to rebuild (the dirs went meanwhile): after a restart, today's
                // fallback; at launch, today's start (the first selection) follows anyway.
                if std::mem::take(&mut self.rebuild.due_restart) {
                    self.message =
                        Some("the daemon restarted: earlier terminals are gone".to_owned());
                    if let Some(sel) = self.layout.selected.clone() {
                        if self.snapshot.find(&sel).is_some() {
                            self.new_tab();
                        }
                    }
                }
            }
        }
    }

    /// Spawn the plan's shells, close the rest, reconcile with `sessions` (keeping the
    /// placeholders) and say what happened.
    fn start_rebuild(&mut self, plan: &RebuildPlan, sessions: &[SessionInfo]) {
        self.rebuild.failed = Arc::new(AtomicUsize::new(0));
        let (keep, resumed) = self.apply_rebuild(plan);
        layout::reconcile_keeping(&mut self.layout, sessions, &keep);
        self.rebuild.pending = keep;
        self.rebuild.summary = rebuild_message(plan, REBUILD_CAP, resumed);
        self.message = Some(self.rebuild.summary.clone());
        self.mark_changed();
    }

    /// The plan for the current layout: the selected worktree first, then sidebar order, then
    /// any other layout key. `None` when no pane would get a shell.
    fn plan_rebuild(&self) -> Option<RebuildPlan> {
        let mut order: Vec<PathBuf> = self.layout.selected.iter().cloned().collect();
        order.extend(self.worktree_order());
        let plan = rebuild_plan(&self.layout, &order, &|p: &Path| p.is_dir(), REBUILD_CAP);
        (!plan.respawn.is_empty()).then_some(plan)
    }

    /// Point each planned pane at a placeholder whose shell is starting, and close the
    /// dropped and skipped panes as a pane close does (their sibling takes the space, an
    /// emptied tab goes). Every saved conversation of those panes is consumed here, whatever
    /// comes of its resume (one attempt, F1). Returns the placeholders (to keep through a
    /// reconcile) and how many panes resume an agent.
    fn apply_rebuild(&mut self, plan: &RebuildPlan) -> (BTreeSet<SessionId>, usize) {
        let mut keep = BTreeSet::new();
        let mut resumed = 0;
        for r in &plan.respawn {
            self.layout.pane_resume.remove(&r.pane.0);
            let typed = r.resume.as_ref().and_then(|rec| self.resume_typed(rec));
            resumed += usize::from(typed.is_some());
            let id = self.spawn_rebuilt(&r.worktree, &r.cwd, typed);
            keep.insert(id);
            if let Some(tabs) = self.layout.worktrees.get_mut(&r.worktree) {
                tabs.tabs_mut().any(|t| t.set_session(r.pane, id));
            }
        }
        for (wt, pane) in plan.dropped.iter().chain(&plan.skipped) {
            if let Some(tabs) = self.layout.worktrees.get_mut(wt) {
                tabs.retain_tabs(|tab| {
                    if tab.leaves().iter().any(|(p, _)| p == pane) {
                        !tab.close(*pane).is_some_and(|c| c.tab_now_empty)
                    } else {
                        true
                    }
                });
            }
            self.layout.pane_cwd.remove(&pane.0);
            self.layout.pane_resume.remove(&pane.0);
        }
        self.layout.worktrees.retain(|_, w| !w.is_empty());
        (keep, resumed)
    }

    /// A shell for a rebuilt pane of `worktree`, started in `cwd` (once more in the worktree
    /// root if that fails or is no longer a directory), with the env `new_tab` gives
    /// (`feature_env`, `codex_hook_env`). `resume` (F1) is typed into it once its prompt
    /// shows, only when the shell started in `cwd` itself (the recorded directory): a shell
    /// that fell back to the root gets nothing typed. Returns its placeholder id.
    fn spawn_rebuilt(&mut self, worktree: &Path, cwd: &Path, resume: Option<Typed>) -> SessionId {
        let source = self.accounts.source().clone();
        let mut feature_env = self.feature_env();
        feature_env.extend(self.codex_hook_env());
        let (cwd, root) = (cwd.to_owned(), worktree.to_owned());
        let tag = tag_of(worktree);
        let failed = Arc::clone(&self.rebuild.failed);
        self.spawn_session(tag.clone(), move |backend| {
            let mut started_in = PathBuf::new();
            let id = spawn_with_fallback(&cwd, &root, |dir| {
                started_in = dir.to_owned();
                // portable-pty starts the shell in `$HOME` when the cwd is not a directory
                // (`CommandBuilder::as_command`): fail instead, so the root is tried.
                if !dir.is_dir() {
                    anyhow::bail!("{} is not a directory", dir.display());
                }
                let mut command = source.spec(dir);
                command.env.extend(feature_env.iter().cloned());
                let spec = SpawnSpec {
                    command,
                    tag: tag.clone(),
                };
                backend.spawn(spec, SPAWN_SIZE)
            })
            .inspect_err(|_| {
                failed.fetch_add(1, Ordering::Relaxed);
            })?;
            Ok(match resume.filter(|_| started_in == cwd) {
                Some((line, tool, launched)) => Spawned {
                    id,
                    type_when_ready: Some(line),
                    launch: Some((tool, launched)),
                    resume_cwd: Some(cwd),
                },
                None => Spawned {
                    id,
                    type_when_ready: None,
                    launch: None,
                    resume_cwd: None,
                },
            })
        })
    }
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

    #[test]
    fn a_failed_spawn_retries_once_in_the_worktree() {
        let mut tried = Vec::new();
        let r = spawn_with_fallback(Path::new("/a/sub"), Path::new("/a"), |d| {
            tried.push(d.to_owned());
            if d == Path::new("/a") {
                Ok(7)
            } else {
                Err(anyhow::anyhow!("no such dir"))
            }
        });
        assert_eq!(r.unwrap(), 7);
        assert_eq!(tried, vec![PathBuf::from("/a/sub"), PathBuf::from("/a")]);
        // Already the worktree, or a first success: one try only.
        let mut n = 0;
        let r: anyhow::Result<u8> = spawn_with_fallback(Path::new("/a"), Path::new("/a"), |_| {
            n += 1;
            Err(anyhow::anyhow!("x"))
        });
        assert!(r.is_err() && n == 1);
        let mut n = 0;
        let _ = spawn_with_fallback(Path::new("/a/sub"), Path::new("/a"), |_| {
            n += 1;
            Ok(())
        });
        assert_eq!(n, 1);
    }

    #[test]
    fn message_names_rebuilt_dropped_and_skipped() {
        let l = sample();
        assert_eq!(
            rebuild_message(&plan(&l, &[], 1), 1, 0),
            "The daemon restarted: rebuilt 2 terminals, closed 2 over the limit of 1 \
             (agents need restarting)"
        );
        let p = rebuild_plan(&l, &[], &|p| p != Path::new("/a"), REBUILD_CAP);
        assert_eq!(
            rebuild_message(&p, REBUILD_CAP, 0),
            "The daemon restarted: rebuilt 1 terminal, closed 3 whose worktree is gone \
             (agents need restarting)"
        );
    }

    #[test]
    fn failures_are_appended_to_the_summary() {
        assert_eq!(with_failures("rebuilt 3".into(), 0), "rebuilt 3");
        assert_eq!(
            with_failures("rebuilt 3".into(), 2),
            "rebuilt 3; 2 failed to start"
        );
    }
}

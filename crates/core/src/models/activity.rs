//! The Activity list (V1 rows, G7 mode): ⌘. swaps the sidebar list for the panes that need
//! you, blocked first. Off (`Features::activity`): the command does nothing.
//!
//! V1: the pure rows ([`activity_rows`]). G7: the mode ([`WorkspaceCore::toggle_activity`]),
//! the items gathered from every worktree's panes ([`WorkspaceCore::activity_items`]: status
//! and `since` from `attention`, so a Done is listed only while unseen), the highlight
//! (↑ ↓) and Enter / click, which focus the pane and keep the mode on.

use std::path::PathBuf;

use twenty2nd_proto::SessionId;

use crate::models::clock::age_short;
use crate::models::tabs::tab_label;
use crate::workspace::core::WorkspaceCore;
use crate::workspace::pane_status::PaneStatus;
use crate::workspace::panes::PaneId;
use crate::workspace::snapshot::tag_of;
use crate::workspace::spawn::is_provisional;

/// One pane that may need the user, as the shell gathers it from every worktree. `status` is
/// the pane's folded state (the program view already surfaces a descendant blocked / error).
#[derive(Debug, Clone, PartialEq)]
pub struct ActivityItem {
    pub worktree: PathBuf,
    pub worktree_label: String,
    pub tab_label: String,
    pub pane: PaneId,
    pub session: SessionId,
    pub status: PaneStatus,
    pub msg: Option<String>,
    /// When the pane entered this state (same clock as `now` in [`activity_rows`]), seconds.
    pub since: Option<f64>,
}

/// An [`ActivityItem`] with its age text.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivityRow {
    pub item: ActivityItem,
    pub age: String,
}

/// 0 blocked, 1 error, 2 done, 3 working; `None` for states the list leaves out.
fn rank(status: PaneStatus) -> Option<u8> {
    match status {
        PaneStatus::Waiting => Some(0),
        PaneStatus::Error => Some(1),
        PaneStatus::Done => Some(2),
        PaneStatus::Running => Some(3),
        PaneStatus::Idle | PaneStatus::None => None,
    }
}

/// The Activity rows: blocked, error, done, working; idle and no-agent panes left out. Oldest
/// `since` first within a state (unknown last), then worktree path, then `pane.0`, so the order
/// never depends on the input order. The list is flat: G7 shows `worktree_label` on each row.
/// Every Done item is listed; the caller (G7) drops items already seen before calling.
pub fn activity_rows(items: Vec<ActivityItem>, now: f64) -> Vec<ActivityRow> {
    let mut kept: Vec<(u8, ActivityItem)> = items
        .into_iter()
        .filter_map(|i| rank(i.status).map(|r| (r, i)))
        .collect();
    kept.sort_by(|(ra, a), (rb, b)| {
        ra.cmp(rb)
            .then_with(|| match (a.since, b.since) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            })
            .then_with(|| a.worktree.cmp(&b.worktree))
            .then_with(|| a.pane.0.cmp(&b.pane.0))
    });
    kept.into_iter()
        .map(|(_, item)| ActivityRow {
            age: item.since.map_or_else(String::new, |t| age_short(now - t)),
            item,
        })
        .collect()
}

/// What the Activity mode keeps: whether it is on and the highlighted row (by session, with
/// its last index for when that row leaves the list).
#[derive(Debug, Default)]
pub struct ActivityState {
    on: bool,
    highlight: Option<SessionId>,
    index: usize,
}

impl WorkspaceCore {
    /// ⌘.: enter or leave Activity mode (only with `Features::activity`). Entering shows a
    /// hidden sidebar (the list lives there) and highlights the top row.
    pub fn toggle_activity(&mut self) {
        if !self.features.activity {
            return;
        }
        if self.activity.on {
            self.leave_activity();
            return;
        }
        self.activity = ActivityState {
            on: true,
            highlight: None,
            index: 0,
        };
        if self.layout.sidebar_hidden {
            self.layout.sidebar_hidden = false;
            self.mark_changed();
        }
    }

    /// The sidebar shows the Activity list.
    pub fn activity_mode(&self) -> bool {
        self.features.activity && self.activity.on
    }

    /// Esc: back to the worktree list.
    pub fn leave_activity(&mut self) {
        self.activity = ActivityState::default();
    }

    /// Every pane of every worktree with its status, blocked message and when it entered
    /// that status (unordered; [`activity_rows`] orders and filters them). Provisional panes
    /// (a shell still starting) are left out.
    pub fn activity_items(&self) -> Vec<ActivityItem> {
        let mut out = Vec::new();
        for (path, wt) in &self.layout.worktrees {
            let label = self.worktree_label(&tag_of(path));
            for (i, tab) in wt.tabs().enumerate() {
                for (pane, session) in tab.leaves() {
                    if is_provisional(session) {
                        continue;
                    }
                    let Some(att) = self.attention(session) else {
                        continue;
                    };
                    out.push(ActivityItem {
                        worktree: path.clone(),
                        worktree_label: label.clone(),
                        tab_label: tab_label(i, &self.name_of(session), false),
                        pane,
                        session,
                        status: att.status,
                        msg: att.msg.filter(|m| !m.is_empty()),
                        since: att.since,
                    });
                }
            }
        }
        out
    }

    /// The Activity rows at `now` (the run clock, [`WorkspaceCore::clock`]).
    pub fn activity_list(&self, now: f64) -> Vec<ActivityRow> {
        activity_rows(self.activity_items(), now)
    }

    /// The highlighted row's index in `rows` (the list as just drawn): its session's row,
    /// else the row now at its last place (clamped); `None` for an empty list.
    pub fn activity_highlight_in(&self, rows: &[ActivityRow]) -> Option<usize> {
        if rows.is_empty() {
            return None;
        }
        let by_session = self
            .activity
            .highlight
            .and_then(|h| rows.iter().position(|r| r.item.session == h));
        Some(by_session.unwrap_or_else(|| self.activity.index.min(rows.len() - 1)))
    }

    /// The highlighted row's session.
    pub fn activity_highlight(&self) -> Option<SessionId> {
        let rows = self.activity_list(0.0);
        self.activity_highlight_in(&rows)
            .map(|i| rows[i].item.session)
    }

    /// ↑ (`-1`) / ↓ (`1`): move the highlight, clamped to the list.
    pub fn activity_move(&mut self, dir: i8) {
        let rows = self.activity_list(0.0);
        let Some(at) = self.activity_highlight_in(&rows) else {
            return;
        };
        let next = if dir < 0 {
            at.saturating_sub(1)
        } else {
            (at + 1).min(rows.len() - 1)
        };
        self.activity.highlight = Some(rows[next].item.session);
        self.activity.index = next;
    }

    /// Enter: focus the highlighted row's pane (Activity mode stays on).
    pub fn activity_enter(&mut self) -> bool {
        match self.activity_highlight() {
            Some(s) => self.activity_open(s),
            None => false,
        }
    }

    /// A click on (or Enter at) session `id`'s row: select its worktree, group, tab and pane,
    /// and highlight the row. Activity mode stays on. False for a session no pane shows.
    pub fn activity_open(&mut self, id: SessionId) -> bool {
        if !self.focus_session_pane(id) {
            return false;
        }
        let rows = self.activity_list(0.0);
        if let Some(i) = rows.iter().position(|r| r.item.session == id) {
            self.activity.index = i;
        }
        self.activity.highlight = Some(id);
        true
    }

    /// Focus the pane showing session `id`, in whatever worktree.
    // TODO(N2): replace with `focus_session` (the one entry point) once N2 merges.
    fn focus_session_pane(&mut self, id: SessionId) -> bool {
        if is_provisional(id) {
            return false;
        }
        let found = self.layout.worktrees.iter().find_map(|(path, wt)| {
            wt.groups().into_iter().find_map(|g| {
                g.tabs.iter().enumerate().find_map(|(i, t)| {
                    t.leaves()
                        .into_iter()
                        .find(|(_, s)| *s == id)
                        .map(|(pane, _)| (path.clone(), g.id, i, pane))
                })
            })
        });
        let Some((path, group, tab, pane)) = found else {
            return false;
        };
        if self.changes.is_some() {
            self.close_changes();
        }
        self.select(&path);
        if let Some(wt) = self.layout.worktrees.get_mut(&path) {
            wt.focused = group;
            if let Some(g) = wt.group_mut(group) {
                g.active = tab;
            }
        }
        self.focus_pane(group, pane);
        self.mark_changed();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: u64, status: PaneStatus, since: Option<f64>) -> ActivityItem {
        ActivityItem {
            worktree: PathBuf::from("/w"),
            worktree_label: "w".into(),
            tab_label: format!("t{n}"),
            pane: PaneId(n),
            session: n,
            status,
            msg: None,
            since,
        }
    }

    fn panes(rows: &[ActivityRow]) -> Vec<u64> {
        rows.iter().map(|r| r.item.pane.0).collect()
    }

    #[test]
    fn orders_blocked_error_done_working() {
        let rows = activity_rows(
            vec![
                item(1, PaneStatus::Running, Some(1.0)),
                item(2, PaneStatus::Done, Some(1.0)),
                item(3, PaneStatus::Error, Some(1.0)),
                item(4, PaneStatus::Waiting, Some(1.0)),
            ],
            10.0,
        );
        assert_eq!(panes(&rows), [4, 3, 2, 1]);
    }

    #[test]
    fn idle_and_none_excluded() {
        let rows = activity_rows(
            vec![
                item(1, PaneStatus::Idle, Some(1.0)),
                item(2, PaneStatus::None, None),
                item(3, PaneStatus::Running, None),
            ],
            10.0,
        );
        assert_eq!(panes(&rows), [3]);
    }

    #[test]
    fn oldest_first_within_state() {
        let rows = activity_rows(
            vec![
                item(1, PaneStatus::Waiting, Some(50.0)),
                item(2, PaneStatus::Waiting, None),
                item(3, PaneStatus::Waiting, Some(20.0)),
                item(4, PaneStatus::Error, Some(90.0)),
            ],
            100.0,
        );
        assert_eq!(panes(&rows), [3, 1, 2, 4]);
    }

    #[test]
    fn age_boundaries_through_rows() {
        let age = |secs: f64| {
            let rows = activity_rows(
                vec![item(1, PaneStatus::Running, Some(1000.0))],
                1000.0 + secs,
            );
            rows[0].age.clone()
        };
        assert_eq!(age(0.0), "now");
        assert_eq!(age(4.0), "now");
        assert_eq!(age(5.0), "5s");
        assert_eq!(age(45.0), "45s");
        assert_eq!(age(59.0), "59s");
        assert_eq!(age(60.0), "1m");
        assert_eq!(age(240.0), "4m");
        assert_eq!(age(3599.0), "59m");
        assert_eq!(age(3600.0), "1h");
        assert_eq!(age(7300.0), "2h");
        assert_eq!(age(86_399.0), "23h");
        assert_eq!(age(86_400.0), "1d");
        assert_eq!(age(3.0 * 86_400.0 + 5.0), "3d");
    }

    #[test]
    fn row_age_empty_without_since_and_future_or_nan_is_now() {
        let rows = activity_rows(
            vec![
                item(1, PaneStatus::Waiting, None),
                item(2, PaneStatus::Waiting, Some(500.0)),
                item(3, PaneStatus::Waiting, Some(f64::NAN)),
            ],
            100.0,
        );
        let age = |n: u64| {
            rows.iter()
                .find(|r| r.item.pane.0 == n)
                .unwrap()
                .age
                .clone()
        };
        assert_eq!(age(1), "");
        assert_eq!(age(2), "now");
        assert_eq!(age(3), "now");
        let rows = activity_rows(
            vec![
                item(4, PaneStatus::Done, Some(10.0)),
                item(5, PaneStatus::Done, Some(f64::NAN)),
            ],
            f64::NAN,
        );
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn ties_sort_by_worktree_then_pane_whatever_the_input_order() {
        let mk = |wt: &str, n: u64| ActivityItem {
            worktree: PathBuf::from(wt),
            ..item(n, PaneStatus::Waiting, Some(5.0))
        };
        let want = [("/a", 2), ("/a", 7), ("/b", 1)];
        for input in [
            vec![mk("/b", 1), mk("/a", 7), mk("/a", 2)],
            vec![mk("/a", 2), mk("/b", 1), mk("/a", 7)],
        ] {
            let got: Vec<_> = activity_rows(input, 10.0)
                .iter()
                .map(|r| (r.item.worktree.to_str().unwrap().to_string(), r.item.pane.0))
                .collect();
            assert_eq!(got, want.map(|(w, n)| (w.to_string(), n)));
        }
    }

    #[test]
    fn empty_input_is_empty() {
        assert!(activity_rows(Vec::new(), 1.0).is_empty());
    }
}

//! The Activity list (V1 rows, G7 mode): ⌘. swaps the sidebar list for the panes that need
//! you, blocked first. Off (`Features::activity`): the command does nothing.
//!
//! Scaffold (A0): the mode switch, a no-op; V1 / G7 fill it (acting only with the flag on).

use std::path::PathBuf;

use twenty2nd_proto::SessionId;

use crate::workspace::core::WorkspaceCore;
use crate::workspace::pane_status::PaneStatus;
use crate::workspace::panes::PaneId;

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

/// `now`, `45s`, `4m`, `2h`, `3d`; empty when the start is unknown.
fn age_text(since: Option<f64>, now: f64) -> String {
    let Some(since) = since else {
        return String::new();
    };
    let s = (now - since).max(0.0) as u64;
    match s {
        0..=4 => "now".into(),
        5..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        3600..=86_399 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86_400),
    }
}

/// The Activity rows: blocked, error, done, working; idle and no-agent panes left out. Oldest
/// `since` first within a state (unknown last); the sort is stable so ties keep input order.
pub fn activity_rows(items: Vec<ActivityItem>, now: f64) -> Vec<ActivityRow> {
    let mut kept: Vec<(u8, ActivityItem)> = items
        .into_iter()
        .filter_map(|i| rank(i.status).map(|r| (r, i)))
        .collect();
    kept.sort_by(|(ra, a), (rb, b)| {
        ra.cmp(rb).then_with(|| match (a.since, b.since) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        })
    });
    kept.into_iter()
        .map(|(_, item)| ActivityRow {
            age: age_text(item.since, now),
            item,
        })
        .collect()
}

/// What the Activity mode keeps (G7 fills it).
#[derive(Debug, Default)]
pub struct ActivityState {}

impl WorkspaceCore {
    /// ⌘.: enter or leave Activity mode.
    pub fn toggle_activity(&mut self) {}

    /// The sidebar shows the Activity list.
    pub fn activity_mode(&self) -> bool {
        false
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
    fn age_text_short_forms() {
        let at = |secs: f64| age_text(Some(1000.0), 1000.0 + secs);
        assert_eq!(at(0.0), "now");
        assert_eq!(at(4.0), "now");
        assert_eq!(at(45.0), "45s");
        assert_eq!(at(240.0), "4m");
        assert_eq!(at(7300.0), "2h");
        assert_eq!(at(-5.0), "now");
        assert_eq!(age_text(None, 5.0), "");
    }
}

//! The Activity list (V1 rows, G7 mode): ⌘. swaps the sidebar list for the panes that need
//! you, blocked first. Off (`Features::activity`): the command does nothing.
//!
//! Scaffold (A0): the mode switch, a no-op; V1 / G7 fill it (acting only with the flag on).

use std::path::PathBuf;

use twenty2nd_proto::SessionId;

use crate::models::clock::age_short;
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

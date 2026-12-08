//! Program status on the tab capsules, the pane headers and the sidebar row tooltips (G1):
//! the blocked message as a Waiting tab's title, the Error mark, the progress pie, and a still
//! mark for the pane being watched. Read from core's [`WorkspaceCore::attention`] (S8) inside
//! the shell's layout step, so it follows the SharedCore rule like the rest of the layout.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use twenty2nd_core::models::sidebar::TabRow;
use twenty2nd_core::workspace::pane_status::PaneStatus;
use twenty2nd_core::workspace::panes::Tab;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;
use twenty2nd_proto::SessionId;

/// What a tab's capsule shows beyond core's `TabInfo`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TabStatus {
    /// The blocked message that replaces the title (the tab is Waiting on a program that
    /// said why).
    pub msg: Option<String>,
    /// A Running tab's progress (0–100): its mark is the pie.
    pub progress: Option<u8>,
    /// The tab holds the pane being watched (any of its leaves, not only its focused one):
    /// its mark stands still. A tab of several panes whose watched pane is quiet while another
    /// leaf runs also stands still: the user is looking at that tab.
    pub still: bool,
    /// The tab is muted (E2 Mute Tab): a small struck bell before its title.
    pub muted: bool,
}

/// The tab's sessions, its focused one first.
fn sessions(tab: &Tab) -> Vec<SessionId> {
    let mut out: Vec<SessionId> = tab.focused_session().into_iter().collect();
    for (_, s) in tab.leaves() {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// A blocked program's message for session `id` (Waiting, non-empty).
fn blocked_msg(core: &WorkspaceCore, id: SessionId) -> Option<String> {
    core.attention(id)
        .filter(|a| a.status == PaneStatus::Waiting)
        .and_then(|a| a.msg)
        .filter(|m| !m.trim().is_empty())
}

/// Tab `tab`'s status extras for its (most urgent) `status`; `watched` is the session being
/// watched ([`WorkspaceCore::focused_session_now`]).
pub fn tab_status(
    core: &WorkspaceCore,
    tab: &Tab,
    status: PaneStatus,
    watched: Option<SessionId>,
) -> TabStatus {
    let ids = sessions(tab);
    let msg = match status {
        PaneStatus::Waiting => ids.iter().find_map(|s| blocked_msg(core, *s)),
        _ => None,
    };
    let progress = match status {
        PaneStatus::Running => ids
            .iter()
            .filter_map(|s| core.attention(*s))
            .find(|a| a.status == PaneStatus::Running)
            .and_then(|a| a.progress),
        _ => None,
    };
    TabStatus {
        msg,
        progress,
        still: watched.is_some_and(|w| ids.contains(&w)),
        muted: core.tab_muted(tab),
    }
}

/// A pane's header status: the blocked message (only while the pane is not focused) and the
/// progress of a Running program.
pub fn pane_extras(
    core: &WorkspaceCore,
    session: SessionId,
    focused: bool,
) -> (Option<String>, Option<u8>) {
    let msg = (!focused).then(|| blocked_msg(core, session)).flatten();
    let progress = core
        .attention(session)
        .filter(|a| a.status == PaneStatus::Running)
        .and_then(|a| a.progress);
    (msg, progress)
}

/// Every worktree's blocked messages (its sidebar row's tooltip), in tab order.
pub fn blocked_messages(core: &WorkspaceCore) -> BTreeMap<PathBuf, Vec<String>> {
    core.layout
        .worktrees
        .iter()
        .map(|(path, wt)| {
            let msgs = wt
                .tabs()
                .flat_map(|t| t.leaves())
                .filter_map(|(_, s)| blocked_msg(core, s))
                .collect();
            (path.clone(), msgs)
        })
        .filter(|(_, v): &(PathBuf, Vec<String>)| !v.is_empty())
        .collect()
}

/// The sidebar's tab rows' extras (F2), in `rows` order: what each tab's capsule shows beyond
/// core's row (the progress pie, the still mark, the blocked message), by the same
/// [`tab_status`]. A row whose tab is gone gets none.
pub fn side_tabs(core: &WorkspaceCore, rows: &[TabRow]) -> Vec<TabStatus> {
    let Some(wt) = core
        .layout
        .selected
        .as_ref()
        .and_then(|s| core.layout.worktrees.get(s))
    else {
        return vec![TabStatus::default(); rows.len()];
    };
    let watched = core.focused_session_now();
    rows.iter()
        .map(|row| {
            wt.tabs()
                .find(|t| t.leaves().first().map(|l| l.0) == Some(row.pane))
                .map(|t| tab_status(core, t, core.tab_info(t).status, watched))
                .unwrap_or_default()
        })
        .collect()
}

/// The longest line of a worktree row's tooltip, in characters (a message is up to 2048).
pub const TIP_LINE_MAX: usize = 100;

/// Which sidebar marks stand still: those whose every Running session is the watched one
/// (the same rule as the tabs; nothing spins for the pane being looked at).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SideStill {
    /// The Running count's mark.
    pub counts: bool,
    /// The worktree rows whose mark is still.
    pub rows: BTreeSet<PathBuf>,
}

/// Whether the Running sessions `running` are all the watched one (and there is one).
fn only_watched(running: &[SessionId], watched: Option<SessionId>) -> bool {
    watched.is_some_and(|w| !running.is_empty() && running.iter().all(|s| *s == w))
}

/// The sidebar's still marks for the session being watched ([`WorkspaceCore::focused_session_now`]).
pub fn side_still(core: &WorkspaceCore) -> SideStill {
    let watched = core.focused_session_now();
    let running = |s: &SessionId| core.pane_statuses.get(s) == Some(&PaneStatus::Running);
    let all: Vec<SessionId> = core
        .pane_statuses
        .keys()
        .copied()
        .filter(|s| running(s))
        .collect();
    let rows = core
        .layout
        .worktrees
        .iter()
        .filter(|(_, wt)| {
            let ids: Vec<SessionId> = wt
                .tabs()
                .flat_map(|t| t.leaves())
                .map(|(_, s)| s)
                .filter(|s| running(s))
                .collect();
            only_watched(&ids, watched)
        })
        .map(|(p, _)| p.clone())
        .collect();
    SideStill {
        counts: only_watched(&all, watched),
        rows,
    }
}

/// The tooltip of a worktree row with blocked `msgs`: one per line, each cut to
/// [`TIP_LINE_MAX`] characters.
pub fn tooltip_text(msgs: &[String]) -> String {
    msgs.iter()
        .map(|m| {
            if m.chars().count() > TIP_LINE_MAX {
                let cut: String = m.chars().take(TIP_LINE_MAX - 1).collect();
                format!("{}…", cut.trim_end())
            } else {
                m.clone()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// G1's text/background pairs for `palette::contrast_pairs`: the blocked message on the
/// capsules (active on `card`, inactive on `surface`, hovered `fg`), on an unfocused pane's
/// header, and A0's Error pairs (the header's "error" on both pane fills, the ERR badge).
pub fn contrast_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    vec![
        ("tab blocked message", theme.dim, theme.card),
        ("tab blocked message inactive", theme.dim, theme.surface),
        ("tab blocked message hovered", theme.fg, theme.surface),
        (
            "pane header blocked message",
            theme.dim,
            theme.pane_inactive,
        ),
        ("pane header error", theme.error, theme.pane),
        (
            "pane header error unfocused",
            theme.error,
            theme.pane_inactive,
        ),
        ("badge on error", theme.ink_on(theme.error), theme.error),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::{contrast, dark, light};

    #[test]
    fn tooltip_cuts_long_lines() {
        let long = "x".repeat(300);
        let tip = tooltip_text(&["a".to_owned(), long]);
        let lines: Vec<&str> = tip.lines().collect();
        assert_eq!(lines[0], "a");
        assert_eq!(lines[1].chars().count(), TIP_LINE_MAX);
        assert!(lines[1].ends_with('…'));
    }

    #[test]
    fn tab_status_pairs_meet_4_5() {
        for theme in [dark(), light()] {
            let pairs = contrast_pairs(theme);
            for name in [
                "tab blocked message",
                "pane header blocked message",
                "pane header error",
                "badge on error",
            ] {
                assert!(pairs.iter().any(|p| p.0 == name), "{name}");
            }
            for (name, text, bg) in pairs {
                let ratio = contrast(text, bg);
                assert!(ratio >= 4.5, "{} {name}: {ratio:.2}", theme.name);
            }
        }
    }
}

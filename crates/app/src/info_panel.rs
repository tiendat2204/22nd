//! The agent info column beside a pane (`context-a` `.info`): key/value rows with badges, then
//! hatch. Only facts the app has are shown; a row without data is left out.

use std::borrow::Cow;

use eframe::egui::{self, pos2, vec2, Rect, Sense};
use twenty2nd_client::workspace::DiffStat;
use twenty2nd_client::WorktreeStatus;
use twenty2nd_proto::{AgentKind, AgentStatus};
use twenty2nd_ui::badge::{badge, BadgeKind};
use twenty2nd_ui::fonts;
use twenty2nd_ui::paint::{hatch_clipped, hline, vline};
use twenty2nd_ui::tokens::{BADGE_SPACING, LAYOUT_INFO_MIN_PANE_WIDTH};

use crate::controls;
use crate::theme::{BG, DIM, FAINT, HAIRLINE};

/// Process facts for a pane from the daemon's `Detail` call.
///
/// SLOT: Track P1 adds `Backend::detail` (pid, start time, foreground program) on branch
/// `m4-pb`. Until it is merged nothing fills this, and the `pid` / `uptime` rows stay hidden.
/// Wire it in `WorkspaceView::panes` (fetch on `Jobs`, at most once a second per visible
/// pane, only while focused) and pass it to [`rows`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcFacts {
    pub pid: Option<u32>,
    pub started_unix: Option<u64>,
}

/// One value cell.
#[derive(Debug, Clone, PartialEq)]
pub enum Value<'a> {
    Badges(Vec<BadgeKind<'a>>),
    Text(Cow<'a, str>),
}

/// Key column width (context-a `.kv b`).
const KEY_W: f32 = 70.0;
const ROW_H: f32 = 24.0;
const PAD_X: f32 = 14.0;
const PAD_Y: f32 = 10.0;

/// `HH:MM:SS` since `started`; hours may pass 99; a start in the future reads `00:00:00`.
pub fn uptime(started_unix: u64, now_unix: u64) -> String {
    let s = now_unix.saturating_sub(started_unix);
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// The info column shows only when the pane is at least `LAYOUT_INFO_MIN_PANE_WIDTH` wide.
pub fn show_info_column(pane_width: f32) -> bool {
    pane_width >= LAYOUT_INFO_MIN_PANE_WIDTH
}

/// `+48 −0 · 3 files`.
pub fn diff_text(d: &DiffStat) -> String {
    format!(
        "+{} −{} · {} file{}",
        d.insertions,
        d.deletions,
        d.files,
        if d.files == 1 { "" } else { "s" }
    )
}

/// What the app knows about one pane's agent.
pub struct Facts<'a> {
    pub status: &'a AgentStatus,
    /// Selected account label for the agent's tool (`None` for the system login).
    pub account: Option<&'a str>,
    pub worktree: Option<&'a WorktreeStatus>,
    pub diff: Option<DiffStat>,
    pub detail: Option<&'a ProcFacts>,
    pub now_unix: u64,
}

/// The rows, in order: agent, state, account, branch, diff, sync, pid, uptime. Rows without
/// data are omitted; no agent → no rows.
pub fn rows<'a>(f: &Facts<'a>) -> Vec<(&'static str, Value<'a>)> {
    let Some(agent) = f.status.agent else {
        return Vec::new();
    };
    let name = match agent {
        AgentKind::Claude => "claude",
        AgentKind::Codex => "codex",
    };
    let mut out = vec![
        ("agent", Value::Badges(vec![BadgeKind::AgentName(name)])),
        (
            "state",
            Value::Badges(vec![BadgeKind::Agent(controls::agent_state(
                f.status.state,
                f.status.attention,
            ))]),
        ),
        (
            "account",
            Value::Badges(vec![match f.account {
                Some(label) => BadgeKind::AccountSelected(label),
                None => BadgeKind::System,
            }]),
        ),
    ];
    if let Some(wt) = f.worktree {
        if let Some(b) = &wt.branch {
            out.push(("branch", Value::Badges(vec![BadgeKind::Branch(b)])));
        }
        match f.diff {
            Some(d) => out.push(("diff", Value::Text(diff_text(&d).into()))),
            None => out.push((
                "files",
                Value::Text(format!("{} changed", wt.dirty_files).into()),
            )),
        }
        let sync = controls::sync_badges(wt.has_upstream, wt.ahead, wt.behind);
        if !sync.is_empty() {
            out.push(("sync", Value::Badges(sync)));
        }
    }
    if let Some(d) = f.detail {
        if let Some(pid) = d.pid {
            out.push(("pid", Value::Text(pid.to_string().into())));
        }
        if let Some(start) = d.started_unix {
            out.push(("uptime", Value::Text(uptime(start, f.now_unix).into())));
        }
    }
    out
}

/// Draw the column into `rect`: rows (or nothing without an agent) then hatch.
pub fn show(ui: &mut egui::Ui, rect: Rect, rows: &[(&'static str, Value<'_>)]) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, BG);
    vline(&painter, rect.min.x + 0.5, rect.y_range(), HAIRLINE);
    let inner = Rect::from_min_max(pos2(rect.min.x + 1.0, rect.min.y), rect.max);
    if rows.is_empty() {
        hatch_clipped(&painter, inner);
        return;
    }
    let mut y = inner.min.y + PAD_Y;
    for (key, value) in rows {
        let row = Rect::from_min_size(
            pos2(inner.min.x + PAD_X, y),
            vec2(inner.width() - 2.0 * PAD_X, ROW_H),
        );
        if row.max.y > inner.max.y {
            break;
        }
        painter.text(
            pos2(row.min.x, row.center().y),
            egui::Align2::LEFT_CENTER,
            *key,
            fonts::body(),
            FAINT,
        );
        let cell = Rect::from_min_max(pos2(row.min.x + KEY_W, row.min.y), row.max);
        controls::in_rect(ui, cell, false, |ui| {
            ui.spacing_mut().item_spacing.x = BADGE_SPACING;
            match value {
                Value::Badges(kinds) => {
                    for k in kinds {
                        badge(ui, *k);
                    }
                }
                Value::Text(t) => {
                    let g = ui
                        .painter()
                        .layout_no_wrap(t.to_string(), fonts::body(), DIM);
                    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                    ui.painter().galley(r.min, g, DIM);
                }
            }
        });
        y += ROW_H;
    }
    let y = (y + PAD_Y).min(inner.max.y);
    hline(&painter, y + 0.5, inner.x_range(), HAIRLINE);
    hatch_clipped(
        &painter,
        Rect::from_min_max(pos2(inner.min.x, y + 1.0), inner.max),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_proto::AgentState;
    use twenty2nd_ui::badge::AgentState as Badge;

    fn claude_running() -> AgentStatus {
        AgentStatus {
            agent: Some(AgentKind::Claude),
            state: AgentState::Running,
            attention: false,
        }
    }

    fn keys(rows: &[(&'static str, Value)]) -> Vec<&'static str> {
        rows.iter().map(|(k, _)| *k).collect()
    }

    #[test]
    fn uptime_formats() {
        assert_eq!(uptime(0, 0), "00:00:00");
        assert_eq!(uptime(1000, 1000 + 761), "00:12:41");
        assert_eq!(uptime(0, 3600 * 100 + 1), "100:00:01");
        assert_eq!(uptime(50, 10), "00:00:00");
    }

    #[test]
    fn show_info_column_threshold() {
        assert!(!show_info_column(759.0));
        assert!(show_info_column(760.0));
    }

    #[test]
    fn info_rows_mockup() {
        let status = claude_running();
        let wt = WorktreeStatus {
            branch: Some("feat/rate-limit".into()),
            dirty_files: 3,
            ahead: 2,
            behind: 0,
            has_upstream: true,
            ..Default::default()
        };
        let detail = ProcFacts {
            pid: Some(48213),
            started_unix: Some(1000),
        };
        let facts = Facts {
            status: &status,
            account: Some("work"),
            worktree: Some(&wt),
            diff: Some(DiffStat {
                files: 3,
                insertions: 48,
                deletions: 0,
            }),
            detail: Some(&detail),
            now_unix: 1761,
        };
        let rows = rows(&facts);
        assert_eq!(
            keys(&rows),
            ["agent", "state", "account", "branch", "diff", "sync", "pid", "uptime"]
        );
        assert_eq!(
            rows[0].1,
            Value::Badges(vec![BadgeKind::AgentName("claude")])
        );
        assert_eq!(rows[1].1, Value::Badges(vec![BadgeKind::Agent(Badge::Run)]));
        assert_eq!(
            rows[2].1,
            Value::Badges(vec![BadgeKind::AccountSelected("work")])
        );
        assert_eq!(
            rows[3].1,
            Value::Badges(vec![BadgeKind::Branch("feat/rate-limit")])
        );
        assert_eq!(rows[4].1, Value::Text("+48 −0 · 3 files".into()));
        assert_eq!(rows[5].1, Value::Badges(vec![BadgeKind::Ahead(2)]));
        assert_eq!(rows[6].1, Value::Text("48213".into()));
        assert_eq!(rows[7].1, Value::Text("00:12:41".into()));
    }

    /// Without `Detail` (not merged yet) the pid and uptime slot is hidden, behind 0 is not
    /// shown, and without a diff stat the dirty count stands in.
    #[test]
    fn info_rows_omit_missing() {
        let status = claude_running();
        let wt = WorktreeStatus {
            branch: Some("x".into()),
            dirty_files: 2,
            has_upstream: true,
            ..Default::default()
        };
        let rows = rows(&Facts {
            status: &status,
            account: None,
            worktree: Some(&wt),
            diff: None,
            detail: None,
            now_unix: 0,
        });
        assert_eq!(
            keys(&rows),
            ["agent", "state", "account", "branch", "files", "sync"]
        );
        assert_eq!(rows[2].1, Value::Badges(vec![BadgeKind::System]));
        assert_eq!(rows[5].1, Value::Badges(vec![BadgeKind::Ahead(0)]));
    }

    #[test]
    fn info_panel_hidden_without_agent() {
        let status = AgentStatus::default();
        let rows = rows(&Facts {
            status: &status,
            account: None,
            worktree: None,
            diff: None,
            detail: None,
            now_unix: 0,
        });
        assert!(rows.is_empty());
        // The column is hatch only: no text.
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            show(
                ui,
                Rect::from_min_size(pos2(500.0, 40.0), vec2(230.0, 400.0)),
                &rows,
            );
        });
        out.textures_delta.clear();
        assert!(!out
            .shapes
            .iter()
            .any(|s| matches!(s.shape, egui::Shape::Text(_))));
        twenty2nd_ui::audit::assert_portfolio_shapes(&out.shapes);
    }
}

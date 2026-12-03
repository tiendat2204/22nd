//! Repo → worktree sidebar ("spec sheet" direction): pure status helpers and drawing.

use std::path::PathBuf;

use eframe::egui::{self, Align2, Color32, CursorIcon, Painter, Pos2, Rect, Sense, Stroke};
use twenty2nd_client::WorktreeStatus;
use twenty2nd_proto::{AgentState, AgentStatus};

use crate::draw::{self, bold, caps, hatch, mono, UI};
use crate::theme::{BG, DIM, FAINT, FG, GREEN, HAIRLINE, RULE2, SEL, SURFACE, YELLOW};

/// Sidebar width in points.
pub const WIDTH: f32 = 300.0;
/// Horizontal padding inside the sidebar.
pub const PAD: f32 = 14.0;
const INDENT: f32 = 26.0;
const HEAD_H: f32 = 70.0;
const COLS_H: f32 = 24.0;
const REPO_H: f32 = 28.0;
const ROW_H: f32 = 24.0;
const FOOT_ROW_H: f32 = 24.0;
/// Width of the AGENT column (Δ is right-aligned against it).
const AGENT_W: f32 = 58.0;

/// Short git status: `~dirty ↑ahead ↓behind`, each part only when non-zero; clean → `""`.
pub fn status_text(s: &WorktreeStatus) -> String {
    let mut parts = Vec::new();
    if s.dirty_files > 0 {
        parts.push(format!("~{}", s.dirty_files));
    }
    if s.ahead > 0 {
        parts.push(format!("↑{}", s.ahead));
    }
    if s.behind > 0 {
        parts.push(format!("↓{}", s.behind));
    }
    parts.join(" ")
}

/// Worktree-level agent state from its sessions: Waiting beats Running beats NoAgent;
/// attention when any session wants it.
pub fn worktree_agent_state<'a>(it: impl Iterator<Item = &'a AgentStatus>) -> (AgentState, bool) {
    let mut state = AgentState::NoAgent;
    let mut attention = false;
    for s in it {
        attention |= s.attention;
        state = match (state, s.state) {
            (AgentState::Waiting, _) | (_, AgentState::Waiting) => AgentState::Waiting,
            (AgentState::Running, _) | (_, AgentState::Running) => AgentState::Running,
            _ => AgentState::NoAgent,
        };
    }
    (state, attention)
}

/// Badge colour: Running → green, Waiting or attention → yellow, nothing for no agent.
pub fn badge_color(state: AgentState, attention: bool) -> Option<Color32> {
    match (state, attention) {
        (AgentState::Waiting, _) | (_, true) => Some(YELLOW),
        (AgentState::Running, false) => Some(GREEN),
        (AgentState::NoAgent, false) => None,
    }
}

/// One worktree row.
#[derive(Debug, Clone, PartialEq)]
pub struct WorktreeRow {
    pub path: PathBuf,
    /// Branch, or the directory name when detached or not git.
    pub label: String,
    /// Uncommitted files; `None` when unknown (folder, not yet loaded).
    pub dirty: Option<u32>,
    pub state: AgentState,
    pub attention: bool,
    pub selected: bool,
    /// Main worktrees and folders cannot be deleted from the sidebar.
    pub deletable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RepoRow {
    pub name: String,
    pub root: PathBuf,
    pub collapsed: bool,
    /// Git repos can get child worktrees; folders cannot.
    pub can_branch: bool,
    /// Why the worktree list could not be read, if it could not.
    pub error: Option<String>,
    pub worktrees: Vec<WorktreeRow>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SidebarModel {
    pub repos: Vec<RepoRow>,
    /// Layout entries outside every known repo.
    pub other: Vec<WorktreeRow>,
    /// Common parent of the repos, `~`-shortened.
    pub root_label: Option<String>,
    /// Scroll the selected row into view (selection moved by keyboard).
    pub reveal_selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Totals {
    pub repos: usize,
    pub trees: usize,
    pub running: usize,
    pub waiting: usize,
    pub idle: usize,
    pub dirty: u32,
}

impl SidebarModel {
    pub fn totals(&self) -> Totals {
        let mut t = Totals {
            repos: self.repos.len(),
            ..Totals::default()
        };
        let rows = self
            .repos
            .iter()
            .flat_map(|r| &r.worktrees)
            .chain(&self.other);
        for w in rows {
            t.trees += 1;
            t.dirty += w.dirty.unwrap_or(0);
            match (w.state, w.attention) {
                (AgentState::Waiting, _) | (_, true) => t.waiting += 1,
                (AgentState::Running, false) => t.running += 1,
                (AgentState::NoAgent, false) => t.idle += 1,
            }
        }
        t
    }
}

/// What the user did in the sidebar this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarAction {
    Select(PathBuf),
    ToggleCollapse(PathBuf),
    NewWorktree(PathBuf),
    DeleteWorktree { repo: PathBuf, worktree: PathBuf },
    RemoveRepo(PathBuf),
    AddRepo,
}

/// `RUN` / `WAIT` / `IDLE` and the colour of its word and square.
pub fn agent_label(state: AgentState, attention: bool) -> (&'static str, Color32, Color32) {
    match badge_color(state, attention) {
        Some(c) if c == GREEN => ("RUN", GREEN, GREEN),
        Some(c) => ("WAIT", c, c),
        None => ("IDLE", FAINT, SURFACE),
    }
}

/// Two-digit, zero-padded count (`03`, `12`, `128`).
pub fn two_digits(n: usize) -> String {
    format!("{n:02}")
}

/// Draw the sidebar into `rect` and report clicks. The bottom `bottom_h` points are left
/// to the caller (the accounts section).
pub fn show(
    ui: &mut egui::Ui,
    rect: Rect,
    model: &SidebarModel,
    bottom_h: f32,
) -> Vec<SidebarAction> {
    let mut actions = Vec::new();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, BG);
    draw::right_rule(&painter, rect, HAIRLINE);
    let inner = Rect::from_min_max(rect.min, egui::pos2(rect.max.x - 1.0, rect.max.y));
    let totals = model.totals();

    // Header: title, counts and the common root.
    let head = draw::rect_at(inner.min, inner.width(), HEAD_H);
    // TODO(M4): swap in Doto for the title once the font is bundled.
    painter.text(
        head.min + egui::vec2(PAD, 14.0),
        Align2::LEFT_TOP,
        "WORKTREES",
        bold(24.0),
        FG,
    );
    let meta_y = head.min.y + 52.0;
    let counts = caps(
        &painter,
        egui::pos2(head.min.x + PAD, meta_y),
        Align2::LEFT_CENTER,
        &format!(
            "{} repos · {} trees",
            two_digits(totals.repos),
            two_digits(totals.trees)
        ),
        FAINT,
    );
    if let Some(root) = &model.root_label {
        let room = head.max.x - PAD - counts.max.x - 16.0;
        let label = draw::fit_caps_left(&painter, root, room);
        caps(
            &painter,
            egui::pos2(head.max.x - PAD, meta_y),
            Align2::RIGHT_CENTER,
            &label,
            FAINT,
        );
    }
    draw::bottom_rule(&painter, head, HAIRLINE);

    // Column captions.
    let cols = draw::rect_at(egui::pos2(inner.min.x, head.max.y), inner.width(), COLS_H);
    let (delta_x, agent_x) = (cols.max.x - PAD - AGENT_W, cols.max.x - PAD);
    caps(
        &painter,
        egui::pos2(cols.min.x + PAD, cols.center().y),
        Align2::LEFT_CENTER,
        "Branch",
        FAINT,
    );
    caps(
        &painter,
        egui::pos2(delta_x, cols.center().y),
        Align2::RIGHT_CENTER,
        "Δ",
        FAINT,
    );
    caps(
        &painter,
        egui::pos2(agent_x, cols.center().y),
        Align2::RIGHT_CENTER,
        "Agent",
        FAINT,
    );
    draw::bottom_rule(&painter, cols, HAIRLINE);

    let foot_h = FOOT_ROW_H * 4.0;
    let foot_bottom = inner.max.y - bottom_h;
    let list_bottom = foot_bottom - foot_h;
    let list_rect = Rect::from_min_max(
        egui::pos2(inner.min.x, cols.max.y),
        egui::pos2(inner.max.x, list_bottom),
    );
    let content_h = list_height(model);
    let mut list_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(list_rect)
            .id_salt("22nd-sidebar-list"),
    );
    egui::ScrollArea::vertical()
        .id_salt("22nd-sidebar-scroll")
        .auto_shrink([false, false])
        .show(&mut list_ui, |ui| {
            let (content, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), content_h), Sense::hover());
            let painter = ui.painter().clone();
            list_rows(ui, &painter, content, model, &mut actions);
        });

    // Hatched spacer between the list and the footer.
    if list_rect.min.y + content_h < list_bottom {
        hatch(
            &painter,
            Rect::from_min_max(
                egui::pos2(inner.min.x, list_rect.min.y + content_h),
                egui::pos2(inner.max.x, list_bottom),
            ),
        );
    }

    // Footer summary table.
    let foot = Rect::from_min_max(
        egui::pos2(inner.min.x, list_bottom),
        egui::pos2(inner.max.x, foot_bottom),
    );
    painter.rect_filled(foot, 0.0, BG);
    painter.hline(foot.x_range(), foot.min.y + 0.5, Stroke::new(1.0, HAIRLINE));
    let rows: [(&str, usize, Color32); 4] = [
        ("Agents running", totals.running, GREEN),
        ("Waiting on you", totals.waiting, YELLOW),
        ("Idle", totals.idle, DIM),
        ("Dirty files", totals.dirty as usize, DIM),
    ];
    for (i, (label, n, color)) in rows.into_iter().enumerate() {
        let r = draw::rect_at(
            egui::pos2(foot.min.x, foot.min.y + i as f32 * FOOT_ROW_H),
            foot.width(),
            FOOT_ROW_H,
        );
        caps(
            &painter,
            egui::pos2(r.min.x + PAD, r.center().y),
            Align2::LEFT_CENTER,
            label,
            FAINT,
        );
        painter.text(
            egui::pos2(r.max.x - PAD, r.center().y),
            Align2::RIGHT_CENTER,
            two_digits(n),
            mono(UI),
            color,
        );
        if i < 3 {
            draw::bottom_rule(&painter, r, RULE2);
        }
    }
    actions
}

/// Height of the scrollable list: repo rows, their worktrees (unless collapsed), the `other`
/// group and the add-repo row.
fn list_height(model: &SidebarModel) -> f32 {
    let mut h = ROW_H;
    for r in &model.repos {
        h += REPO_H;
        if !r.collapsed {
            h += ROW_H * (r.worktrees.len() + usize::from(r.error.is_some())) as f32;
        }
    }
    if !model.other.is_empty() {
        h += REPO_H + ROW_H * model.other.len() as f32;
    }
    h
}

/// The list rows, laid out from the top of `content` (inside the scroll area).
fn list_rows(
    ui: &mut egui::Ui,
    painter: &Painter,
    content: Rect,
    model: &SidebarModel,
    actions: &mut Vec<SidebarAction>,
) {
    let mut y = content.min.y;
    for repo in &model.repos {
        let row = draw::rect_at(egui::pos2(content.min.x, y), content.width(), REPO_H);
        y += REPO_H;
        repo_row(ui, painter, row, repo, actions);
        if !repo.collapsed {
            if let Some(err) = &repo.error {
                let r = draw::rect_at(egui::pos2(content.min.x, y), content.width(), ROW_H);
                y += ROW_H;
                painter.text(
                    egui::pos2(r.min.x + INDENT, r.center().y),
                    Align2::LEFT_CENTER,
                    draw::ellipsize(err, 34),
                    mono(11.0),
                    YELLOW,
                );
                draw::bottom_rule(painter, r, RULE2);
            }
            for wt in &repo.worktrees {
                let r = draw::rect_at(egui::pos2(content.min.x, y), content.width(), ROW_H);
                y += ROW_H;
                if wt.selected && model.reveal_selected {
                    ui.scroll_to_rect(r, None);
                }
                worktree_row(ui, painter, r, wt, Some(repo), actions);
            }
        }
        painter.hline(content.x_range(), y - 0.5, Stroke::new(1.0, HAIRLINE));
    }
    if !model.other.is_empty() {
        let row = draw::rect_at(egui::pos2(content.min.x, y), content.width(), REPO_H);
        y += REPO_H;
        painter.text(
            egui::pos2(row.min.x + PAD, row.center().y),
            Align2::LEFT_CENTER,
            "other",
            bold(UI),
            DIM,
        );
        draw::bottom_rule(painter, row, RULE2);
        for wt in &model.other {
            let r = draw::rect_at(egui::pos2(content.min.x, y), content.width(), ROW_H);
            y += ROW_H;
            worktree_row(ui, painter, r, wt, None, actions);
        }
        painter.hline(content.x_range(), y - 0.5, Stroke::new(1.0, HAIRLINE));
    }
    // Add repo.
    let add = draw::rect_at(egui::pos2(content.min.x, y), content.width(), ROW_H);
    let resp = ui.interact(
        add.intersect(painter.clip_rect()),
        egui::Id::unique("22nd-sidebar-add-repo"),
        Sense::click(),
    );
    let color = if resp.hovered() { FG } else { FAINT };
    caps(
        painter,
        egui::pos2(add.min.x + PAD, add.center().y),
        Align2::LEFT_CENTER,
        "+ add repo",
        color,
    );
    caps(
        painter,
        egui::pos2(add.max.x - PAD, add.center().y),
        Align2::RIGHT_CENTER,
        "⌘O",
        FAINT,
    );
    draw::bottom_rule(painter, add, HAIRLINE);
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        actions.push(SidebarAction::AddRepo);
    }
}

fn repo_row(
    ui: &mut egui::Ui,
    painter: &Painter,
    row: Rect,
    repo: &RepoRow,
    actions: &mut Vec<SidebarAction>,
) {
    let visible = row.intersect(painter.clip_rect());
    let resp = ui.interact(
        visible,
        egui::Id::unique(("22nd-sidebar-repo", &repo.root)),
        Sense::click(),
    );
    // Collapse marker: a small square outline when collapsed, filled when open.
    let mark = Rect::from_center_size(
        egui::pos2(row.min.x + PAD + 3.0, row.center().y),
        egui::vec2(6.0, 6.0),
    );
    if repo.collapsed {
        painter.rect_stroke(mark, 0.0, Stroke::new(1.0, FAINT), egui::StrokeKind::Inside);
    } else {
        painter.rect_filled(mark, 0.0, FAINT);
    }
    painter.text(
        egui::pos2(row.min.x + PAD + 14.0, row.center().y),
        Align2::LEFT_CENTER,
        draw::ellipsize(&repo.name, 26),
        bold(UI),
        FG,
    );
    let mut plus_clicked = false;
    if repo.can_branch {
        let plus = Rect::from_center_size(
            egui::pos2(row.max.x - PAD - 6.0, row.center().y),
            egui::vec2(20.0, row.height()),
        );
        let p = ui.interact(
            plus.intersect(painter.clip_rect()),
            egui::Id::unique(("22nd-sidebar-repo-plus", &repo.root)),
            Sense::click(),
        );
        let color = if p.hovered() { FG } else { FAINT };
        painter.text(plus.center(), Align2::CENTER_CENTER, "+", mono(14.0), color);
        if p.on_hover_text("New worktree (⌘N)").clicked() {
            plus_clicked = true;
            actions.push(SidebarAction::NewWorktree(repo.root.clone()));
        }
    }
    draw::bottom_rule(painter, row, RULE2);
    if resp.clicked() && !plus_clicked {
        actions.push(SidebarAction::ToggleCollapse(repo.root.clone()));
    }
    resp.context_menu(|ui| {
        if repo.can_branch && ui.button("New worktree…").clicked() {
            actions.push(SidebarAction::NewWorktree(repo.root.clone()));
            ui.close();
        }
        if ui.button("Remove repo from sidebar").clicked() {
            actions.push(SidebarAction::RemoveRepo(repo.root.clone()));
            ui.close();
        }
    });
}

fn worktree_row(
    ui: &mut egui::Ui,
    painter: &Painter,
    row: Rect,
    wt: &WorktreeRow,
    repo: Option<&RepoRow>,
    actions: &mut Vec<SidebarAction>,
) {
    let resp = ui.interact(
        row.intersect(painter.clip_rect()),
        egui::Id::unique(("22nd-sidebar-wt", &wt.path)),
        Sense::click(),
    );
    if wt.selected {
        painter.rect_filled(row, 0.0, SEL);
        painter.rect_filled(
            Rect::from_min_size(row.min, egui::vec2(2.0, row.height())),
            0.0,
            FG,
        );
    } else if resp.hovered() {
        painter.rect_filled(row, 0.0, SEL);
    }
    let text_color = if wt.selected { FG } else { DIM };
    let delta_x = row.max.x - PAD - AGENT_W;
    painter.text(
        egui::pos2(row.min.x + INDENT, row.center().y),
        Align2::LEFT_CENTER,
        draw::ellipsize(&wt.label, 24),
        mono(UI),
        text_color,
    );
    let (delta, delta_color) = match wt.dirty {
        Some(0) => ("0".to_owned(), FAINT),
        Some(n) => (format!("+{n}"), text_color),
        None => ("–".to_owned(), FAINT),
    };
    painter.text(
        egui::pos2(delta_x, row.center().y),
        Align2::RIGHT_CENTER,
        delta,
        mono(UI),
        delta_color,
    );
    let (word, word_color, square) = agent_label(wt.state, wt.attention);
    let sq = Rect::from_center_size(
        egui::pos2(row.max.x - PAD - 3.0, row.center().y),
        egui::vec2(6.0, 6.0),
    );
    painter.rect_filled(sq, 0.0, square);
    draw::caps_sized(
        painter,
        Pos2::new(sq.min.x - 6.0, row.center().y),
        Align2::RIGHT_CENTER,
        word,
        word_color,
        10.0,
        0.8,
    );
    draw::bottom_rule(painter, row, RULE2);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        actions.push(SidebarAction::Select(wt.path.clone()));
    }
    if let Some(repo) = repo {
        resp.context_menu(|ui| {
            if repo.can_branch && ui.button("New worktree…").clicked() {
                actions.push(SidebarAction::NewWorktree(repo.root.clone()));
                ui.close();
            }
            if wt.deletable && ui.button("Delete worktree…").clicked() {
                actions.push(SidebarAction::DeleteWorktree {
                    repo: repo.root.clone(),
                    worktree: wt.path.clone(),
                });
                ui.close();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_proto::AgentKind;

    #[test]
    fn status_text_formats() {
        assert_eq!(status_text(&WorktreeStatus::default()), "");
        let s = WorktreeStatus {
            dirty_files: 3,
            ahead: 1,
            behind: 2,
            ..Default::default()
        };
        assert_eq!(status_text(&s), "~3 ↑1 ↓2");
        let s = WorktreeStatus {
            dirty_files: 3,
            ..Default::default()
        };
        assert_eq!(status_text(&s), "~3");
        let s = WorktreeStatus {
            behind: 4,
            ..Default::default()
        };
        assert_eq!(status_text(&s), "↓4");
    }

    fn st(state: AgentState, attention: bool) -> AgentStatus {
        AgentStatus {
            agent: (state != AgentState::NoAgent).then_some(AgentKind::Claude),
            state,
            attention,
        }
    }

    #[test]
    fn worktree_agent_state_prioritizes_waiting() {
        let none: [AgentStatus; 0] = [];
        assert_eq!(
            worktree_agent_state(none.iter()),
            (AgentState::NoAgent, false)
        );
        let v = [
            st(AgentState::Running, false),
            st(AgentState::NoAgent, false),
        ];
        assert_eq!(worktree_agent_state(v.iter()), (AgentState::Running, false));
        let v = [
            st(AgentState::Running, false),
            st(AgentState::Waiting, false),
            st(AgentState::Running, true),
        ];
        assert_eq!(worktree_agent_state(v.iter()), (AgentState::Waiting, true));
        let v = [st(AgentState::NoAgent, true)];
        assert_eq!(worktree_agent_state(v.iter()), (AgentState::NoAgent, true));
    }

    #[test]
    fn totals_count_rows_by_state() {
        let row = |state, attention, dirty| WorktreeRow {
            path: "/x".into(),
            label: "x".into(),
            dirty,
            state,
            attention,
            selected: false,
            deletable: true,
        };
        let model = SidebarModel {
            repos: vec![RepoRow {
                name: "r".into(),
                root: "/r".into(),
                collapsed: false,
                can_branch: true,
                error: None,
                worktrees: vec![
                    row(AgentState::Running, false, Some(3)),
                    row(AgentState::Running, true, Some(1)),
                    row(AgentState::NoAgent, false, None),
                ],
            }],
            other: vec![row(AgentState::Waiting, false, Some(0))],
            root_label: None,
            reveal_selected: false,
        };
        assert_eq!(
            model.totals(),
            Totals {
                repos: 1,
                trees: 4,
                running: 1,
                waiting: 2,
                idle: 1,
                dirty: 4
            }
        );
        assert_eq!(two_digits(3), "03");
        assert_eq!(agent_label(AgentState::Running, false).0, "RUN");
        assert_eq!(agent_label(AgentState::NoAgent, true).0, "WAIT");
        assert_eq!(agent_label(AgentState::NoAgent, false).0, "IDLE");
    }

    #[test]
    fn badge_colors() {
        assert_eq!(badge_color(AgentState::Running, false), Some(GREEN));
        assert_eq!(badge_color(AgentState::Waiting, false), Some(YELLOW));
        assert_eq!(badge_color(AgentState::Running, true), Some(YELLOW));
        assert_eq!(badge_color(AgentState::NoAgent, true), Some(YELLOW));
        assert_eq!(badge_color(AgentState::NoAgent, false), None);
    }
}

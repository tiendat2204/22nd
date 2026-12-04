//! Repo → worktree sidebar ("spec sheet" direction with direction-A badges): pure status
//! helpers, layout math and drawing.

use std::path::{Path, PathBuf};

use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Painter, Rangef, Rect, Sense};
use twenty2nd_proto::{AgentState, AgentStatus};
use twenty2nd_ui::badge::{badge, BadgeKind};
use twenty2nd_ui::fonts::{self, cap_text, tracked};
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::{hatch_clipped, hline, vline};
use twenty2nd_ui::tokens::{
    COLOR_G5, FONT_CAP_SIZE, FONT_CAP_TRACKING, FONT_SIDE_TITLE_TRACKING, LAYOUT_SIDE_COLS_HEIGHT,
    LAYOUT_SIDE_DELTA_WIDTH, LAYOUT_SIDE_FOOT_ROW_HEIGHT, LAYOUT_SIDE_HEAD_HEIGHT, LAYOUT_SIDE_PAD,
    LAYOUT_SIDE_REPO_HEIGHT, LAYOUT_SIDE_ROW_HEIGHT, LAYOUT_SIDE_ROW_INDENT,
    LAYOUT_SIDE_SELECT_BAR,
};

use crate::controls::{self, Action};
use crate::draw::{self, mono};
use crate::theme::t;

/// Horizontal padding inside the sidebar.
pub const PAD: f32 = LAYOUT_SIDE_PAD;
const INDENT: f32 = LAYOUT_SIDE_ROW_INDENT;
const HEAD_H: f32 = LAYOUT_SIDE_HEAD_HEIGHT;
const COLS_H: f32 = LAYOUT_SIDE_COLS_HEIGHT;
const REPO_H: f32 = LAYOUT_SIDE_REPO_HEIGHT;
const ROW_H: f32 = LAYOUT_SIDE_ROW_HEIGHT;
/// The add-repo row (context-a `.addrow`).
const ADD_H: f32 = 30.0;
const FOOT_ROW_H: f32 = LAYOUT_SIDE_FOOT_ROW_HEIGHT;
/// Height of the totals table at the bottom.
pub const FOOT_H: f32 = FOOT_ROW_H * 4.0;
/// Δ column (right-aligned badge).
const DELTA_W: f32 = LAYOUT_SIDE_DELTA_WIDTH;
/// AGENT column: context-a widens the spec sheet's 58 to fit the 18 px `IDLE` plate.
pub const AGENT_W: f32 = 72.0;
/// Gap between the branch text and the Δ column.
const NAME_GAP: f32 = 6.0;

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
    /// Unread notifications for this worktree: a dot beside the label.
    pub unread: bool,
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
    /// Main language from marker files (`rust`, `ts`, …), shown faint on the right.
    pub lang: Option<&'static str>,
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
    DeleteWorktree {
        repo: PathBuf,
        worktree: PathBuf,
    },
    RemoveRepo(PathBuf),
    /// The Δ count of a worktree was clicked: open its changes.
    OpenChanges(PathBuf),
    AddRepo,
    /// Re-read the repos now (head refresh button).
    Refresh,
}

/// Two-digit, zero-padded count (`03`, `12`, `128`).
pub fn two_digits(n: usize) -> String {
    format!("{n:02}")
}

/// `05 REPOS · 12 TREES`.
pub fn counts_line(repos: usize, trees: usize) -> String {
    format!("{} REPOS · {} TREES", two_digits(repos), two_digits(trees))
}

/// The four totals rows: label, two-digit value, value colour.
pub fn totals_rows(totals: &Totals) -> [(&'static str, String, Color32); 4] {
    let theme = t();
    [
        ("AGENTS RUNNING", two_digits(totals.running), theme.running),
        ("WAITING ON YOU", two_digits(totals.waiting), theme.waiting),
        ("IDLE", two_digits(totals.idle), theme.dim),
        ("DIRTY FILES", two_digits(totals.dirty as usize), theme.dim),
    ]
}

/// Main language of the repo at `root` from marker files, first match in this order:
/// Cargo.toml rust, package.json/tsconfig.json ts, Package.swift or *.xcodeproj swift, *.tf
/// hcl, go.mod go, pyproject.toml/requirements.txt py, pubspec.yaml dart.
pub fn repo_language(root: &Path) -> Option<&'static str> {
    let has = |name: &str| root.join(name).exists();
    let has_ext = |ext: &str| {
        std::fs::read_dir(root).ok().is_some_and(|dir| {
            dir.flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == ext))
        })
    };
    if has("Cargo.toml") {
        Some("rust")
    } else if has("package.json") || has("tsconfig.json") {
        Some("ts")
    } else if has("Package.swift") || has_ext("xcodeproj") {
        Some("swift")
    } else if has_ext("tf") {
        Some("hcl")
    } else if has("go.mod") {
        Some("go")
    } else if has("pyproject.toml") || has("requirements.txt") {
        Some("py")
    } else if has("pubspec.yaml") {
        Some("dart")
    } else {
        None
    }
}

/// The sidebar's fixed regions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SideRegions {
    pub head: Rect,
    pub cols: Rect,
    /// Scrolling list; the hatch spacer fills what the rows leave.
    pub list: Rect,
    /// Accounts section (its height is what it took last frame).
    pub accounts: Rect,
    /// Totals table, four rows at the bottom.
    pub totals: Rect,
}

/// Split the sidebar `area` (rule column excluded by the caller) into its regions. When the
/// accounts and totals do not fit, the list gets zero height (never a negative rect).
pub fn side_regions(area: Rect, accounts_h: f32) -> SideRegions {
    let x = area.x_range();
    let band = |top: f32, bottom: f32| Rect::from_x_y_ranges(x, Rangef::new(top, bottom.max(top)));
    let head_bottom = (area.min.y + HEAD_H).min(area.max.y);
    let cols_bottom = (head_bottom + COLS_H).min(area.max.y);
    let totals_top = (area.max.y - FOOT_H).max(cols_bottom);
    let accounts_top = (totals_top - accounts_h.max(0.0)).max(cols_bottom);
    SideRegions {
        head: band(area.min.y, head_bottom),
        cols: band(head_bottom, cols_bottom),
        list: band(cols_bottom, accounts_top),
        accounts: band(accounts_top, totals_top),
        totals: band(totals_top, area.max.y),
    }
}

/// A row of the scrolling list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListRow {
    Repo(usize),
    /// The repo's worktree list could not be read.
    RepoError(usize),
    Worktree(usize, usize),
    OtherHead,
    Other(usize),
    AddRepo,
}

/// The list rows from `top`, each with its y range: per repo a 28 pt row then (unless
/// collapsed) its error and 24 pt worktree rows, the `other` group, then the add-repo row.
pub fn list_layout(top: f32, model: &SidebarModel) -> Vec<(ListRow, Rangef)> {
    let mut out = Vec::new();
    let mut y = top;
    let mut push = |row, h: f32| {
        out.push((row, Rangef::new(y, y + h)));
        y += h;
    };
    for (i, repo) in model.repos.iter().enumerate() {
        push(ListRow::Repo(i), REPO_H);
        if !repo.collapsed {
            if repo.error.is_some() {
                push(ListRow::RepoError(i), ROW_H);
            }
            for j in 0..repo.worktrees.len() {
                push(ListRow::Worktree(i, j), ROW_H);
            }
        }
    }
    if !model.other.is_empty() {
        push(ListRow::OtherHead, REPO_H);
        for j in 0..model.other.len() {
            push(ListRow::Other(j), ROW_H);
        }
    }
    push(ListRow::AddRepo, ADD_H);
    out
}

/// Right edge of a worktree row's branch text (the Δ and AGENT columns come after it).
pub fn branch_max_x(row: Rect) -> f32 {
    row.max.x - PAD - AGENT_W - DELTA_W - NAME_GAP
}

/// Caption text in `cap` size with the caption tracking.
fn caption(painter: &Painter, pos: egui::Pos2, align: Align2, text: &str, color: Color32) -> Rect {
    let galley = painter.layout_job(tracked(
        &cap_text(text),
        mono(FONT_CAP_SIZE),
        color,
        FONT_CAP_TRACKING,
    ));
    let rect = align.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// Draw the sidebar into `rect` and report clicks. `accounts_h` points above the totals are
/// left to the caller (the accounts section).
pub fn show(
    ui: &mut egui::Ui,
    rect: Rect,
    model: &SidebarModel,
    accounts_h: f32,
) -> Vec<SidebarAction> {
    let mut actions = Vec::new();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, t().bg);
    vline(&painter, rect.max.x - 0.5, rect.y_range(), t().rule);
    let inner = Rect::from_min_max(rect.min, pos2(rect.max.x - 1.0, rect.max.y));
    let regions = side_regions(inner, accounts_h);
    let totals = model.totals();

    head(ui, &painter, regions.head, model, &totals, &mut actions);

    // Column captions.
    let cols = regions.cols;
    let agent_right = cols.max.x - PAD;
    caption(
        &painter,
        pos2(cols.min.x + PAD, cols.center().y),
        Align2::LEFT_CENTER,
        "Branch",
        t().faint,
    );
    caption(
        &painter,
        pos2(agent_right - AGENT_W, cols.center().y),
        Align2::RIGHT_CENTER,
        "Δ",
        t().faint,
    );
    caption(
        &painter,
        pos2(agent_right, cols.center().y),
        Align2::RIGHT_CENTER,
        "Agent",
        t().faint,
    );
    hline(&painter, cols.max.y - 0.5, cols.x_range(), t().rule);

    let list_rect = regions.list;
    let rows = list_layout(0.0, model);
    let content_h = rows.last().map_or(0.0, |(_, y)| y.max);
    if list_rect.height() > 0.0 {
        let mut list_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(list_rect)
                .id_salt("22nd-sidebar-list"),
        );
        list_ui.set_clip_rect(list_rect.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical()
            .id_salt("22nd-sidebar-scroll")
            .auto_shrink([false, false])
            .show(&mut list_ui, |ui| {
                let (content, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), content_h), Sense::hover());
                let painter = ui.painter().clone();
                list_rows(ui, &painter, content, &rows, model, &mut actions);
            });
        // Hatched spacer between the list and the accounts.
        if list_rect.min.y + content_h < list_rect.max.y {
            hatch_clipped(
                &painter,
                Rect::from_min_max(
                    pos2(inner.min.x, list_rect.min.y + content_h),
                    list_rect.max,
                ),
            );
        }
    }

    // Rule on top of the accounts + totals block.
    hline(
        &painter,
        regions.accounts.min.y + 0.5,
        inner.x_range(),
        t().rule,
    );
    // Totals table.
    let foot = regions.totals;
    painter.rect_filled(foot, 0.0, t().bg);
    hline(&painter, foot.min.y + 0.5, foot.x_range(), t().rule);
    for (i, (label, value, color)) in totals_rows(&totals).into_iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(foot.min.x, foot.min.y + i as f32 * FOOT_ROW_H),
            vec2(foot.width(), FOOT_ROW_H),
        );
        caption(
            &painter,
            pos2(r.min.x + PAD, r.center().y),
            Align2::LEFT_CENTER,
            label,
            t().faint,
        );
        painter.text(
            pos2(r.max.x - PAD, r.center().y),
            Align2::RIGHT_CENTER,
            value,
            fonts::side(),
            color,
        );
        if i < 3 {
            hline(&painter, r.max.y - 0.5, r.x_range(), t().rule2);
        }
    }
    actions
}

fn head(
    ui: &mut egui::Ui,
    painter: &Painter,
    head: Rect,
    model: &SidebarModel,
    totals: &Totals,
    actions: &mut Vec<SidebarAction>,
) {
    let title = painter.layout_job(tracked(
        "WORKTREES",
        fonts::side_title(),
        t().fg,
        FONT_SIDE_TITLE_TRACKING,
    ));
    painter.galley(head.min + vec2(PAD, 14.0), title, t().fg);
    let meta_y = head.max.y - 18.0;
    let counts = counts_line(totals.repos, totals.trees);
    let refresh_w = 22.0 + 4.0;
    let meta = match &model.root_label {
        Some(root) => {
            let room = head.width() - 2.0 * PAD - refresh_w;
            let with_root = format!("{counts} · {}", cap_text(root));
            if draw::caps_width(painter, &with_root) <= room {
                with_root
            } else {
                let rest = room - draw::caps_width(painter, &format!("{counts} · "));
                format!(
                    "{counts} · {}",
                    draw::fit_caps_left(painter, root, rest.max(0.0))
                )
            }
        }
        None => counts,
    };
    caption(
        painter,
        pos2(head.min.x + PAD, meta_y),
        Align2::LEFT_CENTER,
        &meta,
        t().faint,
    );
    let button = Rect::from_center_size(pos2(head.max.x - PAD - 11.0, meta_y), vec2(22.0, 22.0));
    let resp = controls::in_rect(ui, button, true, |ui| {
        controls::button(ui, Action::RefreshIcon, true)
    });
    if resp.on_hover_text("Refresh repos").clicked() {
        actions.push(SidebarAction::Refresh);
    }
    hline(painter, head.max.y - 0.5, head.x_range(), t().rule);
}

/// The list rows inside the scroll area.
fn list_rows(
    ui: &mut egui::Ui,
    painter: &Painter,
    content: Rect,
    rows: &[(ListRow, Rangef)],
    model: &SidebarModel,
    actions: &mut Vec<SidebarAction>,
) {
    let at = |y: Rangef| {
        Rect::from_x_y_ranges(
            content.x_range(),
            Rangef::new(y.min + content.min.y, y.max + content.min.y),
        )
    };
    for &(row, y) in rows {
        let r = at(y);
        if !ui.is_rect_visible(r) {
            continue;
        }
        match row {
            ListRow::Repo(i) => repo_row(ui, painter, r, &model.repos[i], actions),
            ListRow::RepoError(i) => {
                let err = model.repos[i].error.as_deref().unwrap_or("");
                painter.text(
                    pos2(r.min.x + INDENT, r.center().y),
                    Align2::LEFT_CENTER,
                    draw::ellipsize(err, 34),
                    mono(11.0),
                    t().waiting,
                );
                hline(painter, r.max.y - 0.5, r.x_range(), t().rule2);
            }
            ListRow::Worktree(i, j) => {
                let repo = &model.repos[i];
                let wt = &repo.worktrees[j];
                if wt.selected && model.reveal_selected {
                    ui.scroll_to_rect(r, None);
                }
                worktree_row(ui, painter, r, wt, Some(repo), actions);
                if j + 1 == repo.worktrees.len() {
                    hline(painter, r.max.y - 0.5, r.x_range(), t().rule);
                }
            }
            ListRow::OtherHead => {
                let galley = painter.layout_no_wrap(
                    "other".to_owned(),
                    fonts::strong(fonts::side().size),
                    t().dim,
                );
                painter.galley(
                    pos2(r.min.x + PAD, r.center().y - galley.size().y / 2.0),
                    galley,
                    t().dim,
                );
                hline(painter, r.max.y - 0.5, r.x_range(), t().rule);
            }
            ListRow::Other(j) => {
                let wt = &model.other[j];
                worktree_row(ui, painter, r, wt, None, actions);
                if j + 1 == model.other.len() {
                    hline(painter, r.max.y - 0.5, r.x_range(), t().rule);
                }
            }
            ListRow::AddRepo => add_repo_row(ui, painter, r, actions),
        }
    }
}

fn add_repo_row(ui: &mut egui::Ui, painter: &Painter, r: Rect, actions: &mut Vec<SidebarAction>) {
    let button = Rect::from_min_max(pos2(r.min.x + 8.0, r.min.y), pos2(r.max.x - 40.0, r.max.y));
    let clicked = controls::in_rect(ui, button, false, |ui| {
        controls::button(ui, Action::AddRepoRow, true).clicked()
    });
    painter.text(
        pos2(r.max.x - PAD, r.center().y),
        Align2::RIGHT_CENTER,
        "⌘O",
        mono(11.0),
        t().faint,
    );
    hline(painter, r.max.y - 0.5, r.x_range(), t().rule);
    if clicked {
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
    hline(painter, row.min.y + 0.5, row.x_range(), t().rule);
    // Folder icon: open repos show the git folder, collapsed ones a chevron.
    let icon = match (repo.collapsed, repo.can_branch) {
        (true, _) => Icon::ChevronRight,
        (false, true) => Icon::FolderGit2,
        (false, false) => Icon::Folder,
    };
    let icon_g = painter.layout_no_wrap(icon.to_string(), fonts::icon(13.0), t().faint);
    let icon_x = row.min.x + PAD;
    painter.galley(
        pos2(icon_x, row.center().y - icon_g.size().y / 2.0),
        icon_g,
        t().faint,
    );
    let name_x = icon_x + 13.0 + 7.0;
    let mut right = row.max.x - PAD;
    let mut plus_clicked = false;
    if repo.can_branch && resp.contains_pointer() {
        let b = Rect::from_min_max(pos2(right - 22.0, row.min.y), pos2(right, row.max.y));
        let p = controls::in_rect(ui, b, true, |ui| {
            controls::button(ui, Action::NewWorktreeRow, true)
        });
        if p.on_hover_text("New worktree (⌘N)").clicked() {
            plus_clicked = true;
            actions.push(SidebarAction::NewWorktree(repo.root.clone()));
        }
        right -= 22.0 + 6.0;
    }
    if let Some(lang) = repo.lang {
        let r = painter.text(
            pos2(right, row.center().y),
            Align2::RIGHT_CENTER,
            lang,
            mono(11.0),
            t().faint,
        );
        right = r.min.x - 8.0;
    }
    let name = fit(
        painter,
        &repo.name,
        fonts::strong(fonts::side().size),
        right - name_x,
    );
    let galley = painter.layout_no_wrap(name, fonts::strong(fonts::side().size), t().fg);
    painter.galley(
        pos2(name_x, row.center().y - galley.size().y / 2.0),
        galley,
        t().fg,
    );
    hline(painter, row.max.y - 0.5, row.x_range(), t().rule);
    if resp.clicked() && !plus_clicked {
        actions.push(SidebarAction::ToggleCollapse(repo.root.clone()));
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .context_menu(|ui| {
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

/// `text` cut with a trailing `…` until it fits `max_w` in `font`.
pub fn fit(painter: &Painter, text: &str, font: egui::FontId, max_w: f32) -> String {
    if draw::width(painter, text, font.clone()) <= max_w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for n in (0..chars.len()).rev() {
        let s: String = chars[..n]
            .iter()
            .copied()
            .chain(std::iter::once('…'))
            .collect();
        if draw::width(painter, &s, font.clone()) <= max_w {
            return s;
        }
    }
    String::new()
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
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &wt.label));
    let hovered = resp.contains_pointer();
    if wt.selected {
        painter.rect_filled(row, 0.0, t().selection);
        painter.rect_filled(
            Rect::from_min_size(row.min, vec2(LAYOUT_SIDE_SELECT_BAR, row.height())),
            0.0,
            t().fg,
        );
    } else if hovered {
        painter.rect_filled(row, 0.0, t().surface);
    }
    let text_color = if wt.selected { t().fg } else { t().dim };
    let font = fonts::side();
    let label = fit(
        painter,
        &wt.label,
        font.clone(),
        branch_max_x(row) - (row.min.x + INDENT),
    );
    let galley = painter.layout_no_wrap(label, font, text_color);
    painter.galley(
        pos2(row.min.x + INDENT, row.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );

    if wt.unread {
        let c = pos2(row.min.x + INDENT * 0.5, row.center().y);
        painter.rect_filled(Rect::from_center_size(c, vec2(5.0, 5.0)), 0.0, t().waiting);
    }

    let agent_right = row.max.x - PAD;
    let delta = Rect::from_min_max(
        pos2(agent_right - AGENT_W - DELTA_W, row.min.y),
        pos2(agent_right - AGENT_W, row.max.y),
    );
    let agent = Rect::from_min_max(
        pos2(agent_right - AGENT_W, row.min.y),
        pos2(agent_right, row.max.y),
    );
    let mut delete_clicked = false;
    let mut changes_clicked = false;
    let can_delete = wt.deletable && repo.is_some_and(|r| r.can_branch);
    // Δ keeps its own cell: the trash plate takes the AGENT cell (far right) under the pointer.
    match controls::dirty_badge(wt.dirty) {
        Some(kind) => {
            controls::in_rect(ui, delta, true, |ui| badge(ui, kind));
            if wt.dirty.is_some_and(|d| d > 0) {
                let r = ui.interact(
                    delta.intersect(painter.clip_rect()),
                    egui::Id::unique(("22nd-sidebar-wt-changes", &wt.path)),
                    Sense::click(),
                );
                changes_clicked = r
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Show changes")
                    .clicked();
            }
        }
        None => {
            painter.text(
                pos2(delta.max.x - 6.0, row.center().y),
                Align2::RIGHT_CENTER,
                "–",
                mono(11.0),
                COLOR_G5,
            );
        }
    }
    if can_delete && hovered {
        let p = controls::in_rect(ui, agent, true, |ui| {
            controls::button(ui, Action::DeleteWorktreeRow, true)
        });
        if p.on_hover_text("Delete worktree…").clicked() {
            delete_clicked = true;
        }
    } else {
        if can_delete {
            // The trash plate only shows under the pointer; assistive tech can still reach it.
            let r = ui.interact(
                agent.intersect(painter.clip_rect()),
                egui::Id::unique(("22nd-sidebar-wt-delete", &wt.path)),
                Sense::click(),
            );
            r.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    format!("delete worktree {}", wt.label),
                )
            });
            delete_clicked |= r.clicked();
        }
        controls::in_rect(ui, agent, true, |ui| {
            badge(
                ui,
                BadgeKind::Agent(controls::agent_state(wt.state, wt.attention)),
            )
        });
    }
    hline(painter, row.max.y - 0.5, row.x_range(), t().rule2);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if let (true, Some(repo)) = (delete_clicked, repo) {
        actions.push(SidebarAction::DeleteWorktree {
            repo: repo.root.clone(),
            worktree: wt.path.clone(),
        });
    } else if changes_clicked {
        actions.push(SidebarAction::OpenChanges(wt.path.clone()));
    } else if resp.clicked() {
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
            unread: false,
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
                lang: None,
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
    }

    fn wt_row(label: &str, selected: bool, state: AgentState, dirty: Option<u32>) -> WorktreeRow {
        WorktreeRow {
            path: format!("/w/{label}").into(),
            label: label.into(),
            dirty,
            state,
            attention: false,
            selected,
            unread: false,
            deletable: true,
        }
    }

    fn demo_model(groups: &[usize]) -> SidebarModel {
        SidebarModel {
            repos: groups
                .iter()
                .enumerate()
                .map(|(i, &n)| RepoRow {
                    name: format!("repo-{i}"),
                    root: format!("/r/{i}").into(),
                    collapsed: false,
                    can_branch: true,
                    error: None,
                    worktrees: (0..n)
                        .map(|j| {
                            wt_row(
                                &format!("b{i}-{j}"),
                                i == 0 && j == 1,
                                [
                                    AgentState::Running,
                                    AgentState::Waiting,
                                    AgentState::NoAgent,
                                ][j % 3],
                                Some(j as u32),
                            )
                        })
                        .collect(),
                    lang: Some("rust"),
                })
                .collect(),
            other: Vec::new(),
            root_label: Some("~/code".into()),
            reveal_selected: false,
        }
    }

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    #[test]
    fn sidebar_layout_mockup() {
        let g = side_regions(r(0.0, 36.0, 300.0, 876.0), 48.0);
        assert_eq!(g.head, r(0.0, 36.0, 300.0, 114.0));
        assert_eq!(g.cols, r(0.0, 114.0, 300.0, 138.0));
        assert_eq!(g.list, r(0.0, 138.0, 300.0, 732.0));
        assert_eq!(g.accounts, r(0.0, 732.0, 300.0, 780.0));
        assert_eq!(g.totals, r(0.0, 780.0, 300.0, 876.0));
        let rows = list_layout(138.0, &demo_model(&[3, 3, 2, 2, 1]));
        assert_eq!(rows[0], (ListRow::Repo(0), Rangef::new(138.0, 166.0)));
        assert_eq!(
            rows[1],
            (ListRow::Worktree(0, 0), Rangef::new(166.0, 190.0))
        );
        assert_eq!(
            rows[2],
            (ListRow::Worktree(0, 1), Rangef::new(190.0, 214.0))
        );
        assert_eq!(
            rows[3],
            (ListRow::Worktree(0, 2), Rangef::new(214.0, 238.0))
        );
        assert_eq!(rows.last().unwrap().0, ListRow::AddRepo);
    }

    #[test]
    fn sidebar_layout_overflow() {
        // More than fits: the list gets no room, totals stay at the bottom, nothing negative.
        let g = side_regions(r(0.0, 36.0, 300.0, 300.0), 400.0);
        assert_eq!(g.list.height(), 0.0);
        assert_eq!(g.totals.max.y, 300.0);
        for rect in [g.head, g.cols, g.list, g.accounts, g.totals] {
            assert!(rect.height() >= 0.0, "{rect:?}");
        }
        assert!(g.accounts.max.y <= g.totals.min.y);
    }

    #[test]
    fn totals_zero_pad() {
        let totals = Totals {
            running: 3,
            waiting: 3,
            idle: 6,
            dirty: 28,
            ..Totals::default()
        };
        let rows = totals_rows(&totals);
        let values: Vec<&str> = rows.iter().map(|r| r.1.as_str()).collect();
        assert_eq!(values, ["03", "03", "06", "28"]);
        assert_eq!(rows[0].0, "AGENTS RUNNING");
        assert_eq!(rows[0].2, t().running);
        assert_eq!(rows[1].2, t().waiting);
        let big = Totals {
            dirty: 120,
            ..Totals::default()
        };
        assert_eq!(totals_rows(&big)[3].1, "120");
    }

    #[test]
    fn counts_line_mockup() {
        assert_eq!(counts_line(5, 12), "05 REPOS · 12 TREES");
    }

    #[test]
    fn repo_language_markers() {
        let cases: [(&str, Option<&str>); 9] = [
            ("Cargo.toml", Some("rust")),
            ("package.json", Some("ts")),
            ("tsconfig.json", Some("ts")),
            ("Package.swift", Some("swift")),
            ("main.tf", Some("hcl")),
            ("go.mod", Some("go")),
            ("pyproject.toml", Some("py")),
            ("pubspec.yaml", Some("dart")),
            ("README.md", None),
        ];
        for (marker, lang) in cases {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join(marker), "").unwrap();
            assert_eq!(repo_language(dir.path()), lang, "{marker}");
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("App.xcodeproj")).unwrap();
        assert_eq!(repo_language(dir.path()), Some("swift"));
        // First match wins.
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        assert_eq!(repo_language(dir.path()), Some("rust"));
    }

    fn render(model: &SidebarModel, ppp: f32, hover: Option<egui::Pos2>) -> egui::FullOutput {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::install_style(&ctx);
        ctx.set_pixels_per_point(ppp);
        let mut out = None;
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(r(0.0, 0.0, 1440.0, 900.0)),
                events: hover.map(egui::Event::PointerMoved).into_iter().collect(),
                ..Default::default()
            };
            let mut o = ctx.run_ui(input, |ui| {
                show(ui, r(0.0, 36.0, 300.0, 876.0), model, 48.0);
            });
            o.textures_delta.clear();
            out = Some(o);
        }
        out.unwrap()
    }

    fn texts(out: &egui::FullOutput) -> Vec<(String, Rect)> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect()
    }

    /// Move to `pos`, press and release; every action the sidebar reported.
    fn click(model: &SidebarModel, pos: egui::Pos2) -> Vec<SidebarAction> {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::install_style(&ctx);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut actions = Vec::new();
        for events in [
            vec![egui::Event::PointerMoved(pos)],
            vec![egui::Event::PointerMoved(pos)],
            vec![button(true)],
            vec![button(false)],
            vec![],
        ] {
            let input = egui::RawInput {
                screen_rect: Some(r(0.0, 0.0, 1440.0, 900.0)),
                events,
                ..Default::default()
            };
            let mut o = ctx.run_ui(input, |ui| {
                actions.extend(show(ui, r(0.0, 36.0, 300.0, 876.0), model, 48.0));
            });
            o.textures_delta.clear();
        }
        actions
    }

    #[test]
    fn delta_and_trash_have_separate_hit_areas() {
        let model = demo_model(&[3]);
        let inner = r(0.0, 36.0, 299.0, 876.0);
        let regions = side_regions(inner, 48.0);
        let rows = list_layout(0.0, &model);
        let (_, y) = rows
            .iter()
            .find(|(row, _)| matches!(row, ListRow::Worktree(0, 2)))
            .unwrap();
        let cy = regions.list.min.y + y.center();
        let agent_right = regions.list.max.x - PAD;
        let delta = pos2(agent_right - AGENT_W - DELTA_W / 2.0, cy);
        let trash = pos2(agent_right - 11.0, cy);
        let path = model.repos[0].worktrees[2].path.clone();
        assert_eq!(click(&model, delta), vec![SidebarAction::OpenChanges(path)]);
        let got = click(&model, trash);
        assert!(
            matches!(got.as_slice(), [SidebarAction::DeleteWorktree { .. }]),
            "{got:?}"
        );
    }

    #[test]
    fn long_names_truncate_before_columns() {
        let long = "feat/".to_owned() + &"x".repeat(55);
        let mut model = demo_model(&[1]);
        model.repos[0].name = "Dự án 1".into();
        model.repos[0].worktrees[0].label = long.clone();
        let out = render(&model, 1.0, None);
        let t = texts(&out);
        let (text, rect) = t
            .iter()
            .find(|(s, _)| s.starts_with("feat/x"))
            .expect("branch drawn");
        assert!(text.ends_with('…'), "{text}");
        assert!(rect.max.x <= 300.0 - 14.0 - AGENT_W - DELTA_W, "{rect:?}");
        let repo = t
            .iter()
            .find(|(s, _)| s.contains("Dự án"))
            .expect("repo drawn");
        assert!(!repo.0.contains('\u{fffd}'));
        // Every glyph exists in the fonts (no tofu).
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut o = ctx.run_ui(egui::RawInput::default(), |_| {});
        o.textures_delta.clear();
        let font = fonts::strong(fonts::side().size);
        assert!("Dự án 1"
            .chars()
            .all(|c| ctx.fonts_mut(|f| f.has_glyph(&font, c))));
    }

    #[test]
    fn selected_row_has_bar_and_fill() {
        let out = render(&demo_model(&[3]), 1.0, None);
        let fills: Vec<(Rect, Color32)> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(rs) => Some((rs.rect, rs.fill)),
                _ => None,
            })
            .collect();
        let row = fills
            .iter()
            .find(|(rect, c)| *c == t().selection && rect.width() >= 298.0)
            .expect("selected fill spans the row");
        assert!(fills.iter().any(|(rect, c)| *c == t().fg
            && rect.width() == LAYOUT_SIDE_SELECT_BAR
            && rect.min == row.0.min));
    }

    #[test]
    fn sidebar_passes_audit() {
        let model = demo_model(&[3, 3, 2, 2, 1]);
        for ppp in [1.0, 1.5, 2.0] {
            // Pointer over the third row of the first repo: hover fill and the trash plate.
            let out = render(&model, ppp, Some(pos2(100.0, 226.0)));
            twenty2nd_ui::audit::assert_portfolio_shapes(&out.shapes);
        }
    }
}

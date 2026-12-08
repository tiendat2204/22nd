//! The repo → worktree sidebar's model (mockup v5): its rows, the status counts, the repo
//! colour and language, and the layout maths (regions, list rows, cells, footer). Frontends
//! paint it and report clicks as [`SidebarAction`]s.

use std::path::{Path, PathBuf};

use twenty2nd_accounts::Tool;
use twenty2nd_design::icons::Icon;
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::{t, Theme};
use twenty2nd_design::tokens::{
    FONT_SIDE_LINE, LAYOUT_SIDE_COLS_HEIGHT, LAYOUT_SIDE_DELTA_WIDTH, LAYOUT_SIDE_HEAD_HEIGHT,
    LAYOUT_SIDE_PAD,
};
use twenty2nd_design::Rgba;

use crate::accounts::quota::ProviderUsage;
use crate::geom::{pos2, vec2, Rect, Vec2};
use crate::workspace::panes::PaneId;

/// Horizontal padding inside the sidebar.
pub const PAD: f32 = LAYOUT_SIDE_PAD;
/// The narrowest the sidebar is laid out for: the footer still fits ⚙, ? and two (cut) names.
pub const MIN_W: f32 = 200.0;
pub const HEAD_H: f32 = LAYOUT_SIDE_HEAD_HEIGHT;
pub const COLS_H: f32 = LAYOUT_SIDE_COLS_HEIGHT;
/// Repo row (mockup `.repo`: 9 + 22 px square + 6).
pub const REPO_H: f32 = 36.0;
/// Worktree row: a 13 px line plus the `.wt` padding.
pub const ROW_H: f32 = 30.0;
// Rows grow with the text tokens: a worktree row holds a line with room to spare, a repo row
// its colour square.
const _: () = assert!(ROW_H >= FONT_SIDE_LINE + 8.0);
const _: () = assert!(REPO_H >= SQUARE + 8.0);
/// The add-repo row (context-a `.addrow`).
pub const ADD_H: f32 = 30.0;
/// Worktree rows are inset from the sidebar edges (`.wt` margin) for their rounded fill.
pub const ROW_INSET_X: f32 = 8.0;
pub const ROW_INSET_Y: f32 = 1.0;
/// Inside the row fill: left padding before the branch glyph, right padding after the mark.
pub const ROW_PAD_L: f32 = 14.0;
pub const ROW_PAD_R: f32 = 8.0;
/// Corner radius of row fills, repo squares and footer buttons.
pub const RADIUS: f32 = 6.0;
/// Repo colour square (`.fi`).
pub const SQUARE: f32 = 22.0;
/// Glyph size inside squares and before branch names.
pub const GLYPH: f32 = 13.0;
/// Status mark cell at the right of a worktree row (also the hover trash plate).
pub const MARK_W: f32 = 22.0;
/// Δ cell, right-aligned before the mark.
pub const DELTA_W: f32 = LAYOUT_SIDE_DELTA_WIDTH;
/// Gap between cells.
pub const GAP: f32 = 8.0;
/// Gap between the branch text and the Δ column.
pub const NAME_GAP: f32 = 6.0;
/// One line of the counts block.
pub const COUNT_ROW_H: f32 = 24.0;
/// Counts block: three lines and 4 px padding above and below.
pub const COUNTS_H: f32 = COUNT_ROW_H * 3.0 + 8.0;
/// Footer: 28 px buttons with 6 px padding.
pub const FOOT_H: f32 = 40.0;
/// Footer button (`.ib`).
pub const FOOT_BTN: Vec2 = vec2(30.0, 28.0);
/// Footer padding left and right (`.foot` padding 8, `.acct` padding-right 4 more).
pub const FOOT_PAD: f32 = 8.0;
/// Logo + name of one footer account, and the gap between accounts.
pub const ACCT_LOGO: f32 = 13.0;
pub const ACCT_LOGO_GAP: f32 = 5.0;
pub const ACCT_GAP: f32 = 10.0;
/// A tab row (F2) is a worktree row's height, on the same grid.
pub const TAB_H: f32 = ROW_H;
/// A tab row's fill starts this much further in than a worktree row's, so its glyph sits under
/// the branch text.
pub const TAB_INDENT: f32 = GLYPH + GAP;

/// One worktree row.
#[derive(Debug, Clone, PartialEq)]
pub struct WorktreeRow {
    pub path: PathBuf,
    /// Branch, or the directory name when detached or not git.
    pub label: String,
    /// Uncommitted files; `None` when unknown (folder, not yet loaded).
    pub dirty: Option<u32>,
    /// The most urgent status mark of the worktree's sessions; `None` without an agent.
    pub mark: Option<MarkKind>,
    pub selected: bool,
    /// Unread notifications for this worktree: a dot beside the label.
    pub unread: bool,
    /// Main worktrees and folders cannot be deleted from the sidebar.
    pub deletable: bool,
}

/// One tab of the selected worktree, listed under its row (F2, Rex B2; gpui with the
/// `sidebar_tabs` setting).
#[derive(Debug, Clone, PartialEq)]
pub struct TabRow {
    /// The tab's first pane: a click focuses the tab through it.
    pub pane: PaneId,
    /// The capsule's title (`TabInfo::title`).
    pub label: String,
    /// A bot for an agent, a terminal otherwise (`tabs::tab_icon`).
    pub icon: Icon,
    /// The capsule's status mark (`tabs::capsule_mark`).
    pub mark: Option<MarkKind>,
    /// The focused group's active tab.
    pub selected: bool,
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

/// Sessions per status mark, across every session (the counts block).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StatusCounts {
    pub running: usize,
    pub waiting: usize,
    pub done: usize,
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
    pub counts: StatusCounts,
    /// The active account label per installed provider (`system` for the system login).
    pub footer_accounts: Vec<(Tool, String)>,
    /// The ⚙ button shows its attention dot.
    pub gear_badge: bool,
    /// The selected accounts' usage, read once per frame for the gear badge, the status line
    /// and the ⚙ popover.
    pub quota: Vec<ProviderUsage>,
    /// The selected worktree's tabs, listed under its row (F2); empty unless the gpui app has
    /// `sidebar_tabs` on (egui never does).
    pub tabs: Vec<TabRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Totals {
    pub repos: usize,
    pub trees: usize,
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
        }
        t
    }
}

/// What the user did in the sidebar this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarAction {
    Select(PathBuf),
    /// A tab row was clicked (F2): select its worktree and focus the tab holding `pane`.
    SelectTab {
        worktree: PathBuf,
        pane: PaneId,
    },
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
    /// The footer ⚙ button: accounts and quota.
    OpenSettingsPopover,
    /// The footer ? button.
    Help,
}

/// Two-digit, zero-padded count (`03`, `12`, `128`).
pub fn two_digits(n: usize) -> String {
    format!("{n:02}")
}

/// `05 REPOS · 12 TREES`.
pub fn counts_line(repos: usize, trees: usize) -> String {
    format!("{} REPOS · {} TREES", two_digits(repos), two_digits(trees))
}

/// 64-bit FNV-1a.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The repo's colour: one of the theme's repo hues, picked by a hash of its path, so it stays
/// the same across runs.
pub fn repo_hue(path: &Path) -> Rgba {
    let hues = &t().repo_hues;
    hues[(fnv1a(path.as_os_str().as_encoded_bytes()) % hues.len() as u64) as usize]
}

/// Colour of a worktree's Δ text: `waiting` when it has uncommitted files, `faint` otherwise.
pub fn delta_color(dirty: Option<u32>, theme: &Theme) -> Rgba {
    if dirty.is_some_and(|d| d > 0) {
        theme.waiting
    } else {
        theme.faint
    }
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

/// The sidebar's fixed regions, in core [`Rect`]s or (through [`SideRegions::map`]) the
/// frontend's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SideRegions<R = Rect> {
    pub head: R,
    pub cols: R,
    /// Scrolling list; it runs down to the counts.
    pub list: R,
    /// Running / Waiting / Done counts.
    pub counts: R,
    /// ⚙, ? and the active accounts.
    pub foot: R,
}

impl<R> SideRegions<R> {
    /// Every region through `f`.
    pub fn map<S>(self, f: impl Fn(R) -> S) -> SideRegions<S> {
        SideRegions {
            head: f(self.head),
            cols: f(self.cols),
            list: f(self.list),
            counts: f(self.counts),
            foot: f(self.foot),
        }
    }
}

/// `area`'s x range from `top` to `bottom`.
fn band(area: Rect, top: f32, bottom: f32) -> Rect {
    Rect::from_min_max(pos2(area.min.x, top), pos2(area.max.x, bottom))
}

/// Split the sidebar `area` into its regions. When the counts and footer do not fit, the
/// list gets zero height (never a negative rect).
pub fn side_regions(area: Rect) -> SideRegions {
    side_regions_with(area, HEAD_H)
}

/// The calm head (gpui, UX1 after Rex): a small `Worktrees` label over one small line of the
/// counts and the root.
pub const CALM_HEAD_H: f32 = 50.0;

/// [`side_regions`] with a head `head_h` tall.
pub fn side_regions_with(area: Rect, head_h: f32) -> SideRegions {
    let band = |top: f32, bottom: f32| band(area, top, bottom.max(top));
    let head_bottom = (area.min.y + head_h).min(area.max.y);
    let cols_bottom = (head_bottom + COLS_H).min(area.max.y);
    let foot_top = (area.max.y - FOOT_H).max(cols_bottom);
    let counts_top = (foot_top - COUNTS_H).max(cols_bottom);
    SideRegions {
        head: band(area.min.y, head_bottom),
        cols: band(head_bottom, cols_bottom),
        list: band(cols_bottom, counts_top),
        counts: band(counts_top, foot_top),
        foot: band(foot_top, area.max.y),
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
    /// `SidebarModel::tabs[k]`, under the selected worktree's row (F2).
    Tab(usize),
}

/// The list rows from `top`, each with its y range `(top, bottom)`: per repo a repo row then
/// (unless collapsed) its error and worktree rows, the `other` group, then the add-repo row.
/// The selected worktree's row is followed by its tab rows (F2: none while `model.tabs` is
/// empty, as in egui).
pub fn list_layout(top: f32, model: &SidebarModel) -> Vec<(ListRow, (f32, f32))> {
    let mut out = Vec::new();
    let mut y = top;
    let mut push = |row, h: f32| {
        out.push((row, (y, y + h)));
        y += h;
    };
    let tabs = model.tabs.len();
    for (i, repo) in model.repos.iter().enumerate() {
        push(ListRow::Repo(i), REPO_H);
        if !repo.collapsed {
            if repo.error.is_some() {
                push(ListRow::RepoError(i), ROW_H);
            }
            for (j, wt) in repo.worktrees.iter().enumerate() {
                push(ListRow::Worktree(i, j), ROW_H);
                if wt.selected {
                    (0..tabs).for_each(|k| push(ListRow::Tab(k), TAB_H));
                }
            }
        }
    }
    if !model.other.is_empty() {
        push(ListRow::OtherHead, REPO_H);
        for (j, wt) in model.other.iter().enumerate() {
            push(ListRow::Other(j), ROW_H);
            if wt.selected {
                (0..tabs).for_each(|k| push(ListRow::Tab(k), TAB_H));
            }
        }
    }
    push(ListRow::AddRepo, ADD_H);
    out
}

/// The worktree the tab rows belong to: the selected row's path, when it is in the list (not
/// inside a collapsed repo).
pub fn tabs_worktree(model: &SidebarModel) -> Option<&Path> {
    model
        .repos
        .iter()
        .filter(|r| !r.collapsed)
        .flat_map(|r| &r.worktrees)
        .chain(&model.other)
        .find(|w| w.selected)
        .map(|w| w.path.as_path())
}

/// A tab row's rounded fill (selected or hovered): a worktree row's, [`TAB_INDENT`] further in.
pub fn tab_fill(row: Rect) -> Rect {
    let fill = row_fill(row);
    Rect::from_min_max(pos2(fill.min.x + TAB_INDENT, fill.min.y), fill.max)
}

/// A tab row's cells: its program glyph (under the worktree's branch text), its label (up to
/// the mark) and its status mark (the worktree marks' column).
pub fn tab_cells(row: Rect) -> (Rect, Rect, Rect) {
    let fill = tab_fill(row);
    let gx = fill.min.x + ROW_PAD_L;
    let glyph = Rect::from_min_max(pos2(gx, row.min.y), pos2(gx + GLYPH, row.max.y));
    let mark = worktree_cells(row).1;
    let label = Rect::from_min_max(
        pos2(glyph.max.x + GAP, row.min.y),
        pos2((mark.min.x - NAME_GAP).max(glyph.max.x + GAP), row.max.y),
    );
    (glyph, label, mark)
}

/// A worktree row's rounded fill (selected or hovered).
pub fn row_fill(row: Rect) -> Rect {
    row.shrink2(vec2(ROW_INSET_X, ROW_INSET_Y))
}

/// A worktree row's Δ cell and status-mark cell, right to left.
pub fn worktree_cells(row: Rect) -> (Rect, Rect) {
    let fill = row_fill(row);
    let mark_right = fill.max.x - ROW_PAD_R;
    let mark = Rect::from_min_max(
        pos2(mark_right - MARK_W, row.min.y),
        pos2(mark_right, row.max.y),
    );
    let delta_right = mark.min.x - GAP;
    let delta = Rect::from_min_max(
        pos2(delta_right - DELTA_W, row.min.y),
        pos2(delta_right, row.max.y),
    );
    (delta, mark)
}

/// Right edge of a worktree row's branch text (the Δ and mark cells come after it).
pub fn branch_max_x(row: Rect) -> f32 {
    worktree_cells(row).0.min.x - NAME_GAP
}

/// The footer's ⚙ and ? buttons.
pub fn footer_buttons(foot: Rect) -> (Rect, Rect) {
    let y = foot.center().y - FOOT_BTN.y / 2.0;
    let gear = Rect::from_min_size(pos2(foot.min.x + FOOT_PAD, y), FOOT_BTN);
    let help = Rect::from_min_size(pos2(gear.max.x + 2.0, y), FOOT_BTN);
    (gear, help)
}

/// Widths for entries of `natural` widths sharing `room`: all of them when they fit,
/// otherwise the narrow ones keep theirs and the rest split what is left evenly.
pub fn fit_widths(natural: &[f32], room: f32) -> Vec<f32> {
    if natural.iter().sum::<f32>() <= room {
        return natural.to_vec();
    }
    let mut order: Vec<usize> = (0..natural.len()).collect();
    order.sort_by(|a, b| natural[*a].total_cmp(&natural[*b]));
    let mut out = vec![0.0; natural.len()];
    let mut left = room.max(0.0);
    for (k, &i) in order.iter().enumerate() {
        let share = left / (natural.len() - k) as f32;
        out[i] = natural[i].min(share);
        left -= out[i];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::{contrast, dark, light};

    #[test]
    fn totals_count_rows() {
        let row = |dirty| WorktreeRow {
            path: "/x".into(),
            label: "x".into(),
            dirty,
            mark: None,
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
                worktrees: vec![row(Some(3)), row(Some(1)), row(None)],
                lang: None,
            }],
            other: vec![row(Some(0))],
            ..SidebarModel::default()
        };
        assert_eq!(
            model.totals(),
            Totals {
                repos: 1,
                trees: 4,
                dirty: 4
            }
        );
        assert_eq!(two_digits(3), "03");
    }

    fn wt_row(
        label: &str,
        selected: bool,
        mark: Option<MarkKind>,
        dirty: Option<u32>,
    ) -> WorktreeRow {
        WorktreeRow {
            path: format!("/w/{label}").into(),
            label: label.into(),
            dirty,
            mark,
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
                                    Some(MarkKind::Running),
                                    Some(MarkKind::Waiting),
                                    Some(MarkKind::Done),
                                    None,
                                ][j % 4],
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
            counts: StatusCounts {
                running: 1,
                waiting: 1,
                done: 1,
            },
            footer_accounts: vec![
                (Tool::Claude, "system".into()),
                (Tool::Codex, "work".into()),
            ],
            gear_badge: false,
            quota: Vec::new(),
            tabs: Vec::new(),
        }
    }

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    #[test]
    fn regions_have_no_accounts_block() {
        let g = side_regions(r(0.0, 36.0, 300.0, 876.0));
        assert_eq!(g.head, r(0.0, 36.0, 300.0, 36.0 + HEAD_H));
        assert_eq!(g.cols.min.y, g.head.max.y);
        assert_eq!(g.list.min.y, g.cols.max.y);
        // The list runs straight down to the counts: nothing is reserved between them.
        assert_eq!(g.list.max.y, g.counts.min.y);
        assert_eq!(g.counts.height(), COUNTS_H);
        assert_eq!(g.counts.max.y, g.foot.min.y);
        assert_eq!(g.foot, r(0.0, 876.0 - FOOT_H, 300.0, 876.0));
        // Too short: the list gets no room, the footer stays at the bottom, nothing negative.
        let g = side_regions(r(0.0, 36.0, 300.0, 200.0));
        assert_eq!(g.list.height(), 0.0);
        assert_eq!(g.foot.max.y, 200.0);
        for rect in [g.head, g.cols, g.list, g.counts, g.foot] {
            assert!(rect.height() >= 0.0, "{rect:?}");
        }
    }

    #[test]
    fn list_rows_fit_13_px_text() {
        let rows = list_layout(0.0, &demo_model(&[3, 2]));
        assert_eq!(rows[0], (ListRow::Repo(0), (0.0, REPO_H)));
        assert_eq!(rows[1], (ListRow::Worktree(0, 0), (REPO_H, REPO_H + ROW_H)));
        assert_eq!(rows.last().unwrap().0, ListRow::AddRepo);
        // A worktree row holds a 13 px line with room to spare.
    }

    fn tab_row(k: u64, selected: bool) -> TabRow {
        TabRow {
            pane: PaneId(k),
            label: format!("tab-{k}"),
            icon: Icon::SquareTerminal,
            mark: None,
            selected,
        }
    }

    #[test]
    fn tab_rows_follow_the_selected_worktree() {
        let plain = demo_model(&[3, 2]);
        let before = list_layout(0.0, &plain);
        // No tabs (egui, or the setting off): the rows are exactly today's.
        assert!(!before.iter().any(|(r, _)| matches!(r, ListRow::Tab(_))));
        let mut m = plain.clone();
        m.tabs = vec![tab_row(1, false), tab_row(4, true)];
        let rows = list_layout(0.0, &m);
        let kinds: Vec<ListRow> = rows.iter().map(|(r, _)| *r).collect();
        assert_eq!(
            kinds[..6],
            [
                ListRow::Repo(0),
                ListRow::Worktree(0, 0),
                ListRow::Worktree(0, 1),
                ListRow::Tab(0),
                ListRow::Tab(1),
                ListRow::Worktree(0, 2),
            ]
        );
        assert_eq!(rows.len(), before.len() + 2);
        // On the worktree grid, and everything below moves down by two rows.
        assert_eq!(rows[3].1, (REPO_H + 2.0 * ROW_H, REPO_H + 3.0 * ROW_H));
        assert_eq!(TAB_H, ROW_H);
        let end = |r: &[(ListRow, (f32, f32))]| r.last().unwrap().1 .1;
        assert_eq!(end(&rows), end(&before) + 2.0 * TAB_H);
        assert_eq!(tabs_worktree(&m), Some(Path::new("/w/b0-1")));
        // A collapsed repo hides its worktrees and so their tabs.
        m.repos[0].collapsed = true;
        let rows = list_layout(0.0, &m);
        assert!(!rows.iter().any(|(r, _)| matches!(r, ListRow::Tab(_))));
        assert_eq!(tabs_worktree(&m), None);
        // A selected `other` entry gets them too.
        m.repos[0].worktrees[1].selected = false;
        m.repos[0].collapsed = false;
        m.other = vec![wt_row("loose", true, None, None)];
        let rows = list_layout(0.0, &m);
        let n = rows.len();
        assert_eq!(rows[n - 4].0, ListRow::Other(0));
        assert_eq!(rows[n - 3].0, ListRow::Tab(0));
        assert_eq!(rows[n - 2].0, ListRow::Tab(1));
        assert_eq!(rows[n - 1].0, ListRow::AddRepo);
        assert_eq!(tabs_worktree(&m), Some(Path::new("/w/loose")));
        // Nothing selected: no tab rows.
        m.other[0].selected = false;
        assert!(!list_layout(0.0, &m)
            .iter()
            .any(|(r, _)| matches!(r, ListRow::Tab(_))));
    }

    #[test]
    fn tab_cells_sit_under_the_branch_text() {
        let row = r(0.0, 100.0, 280.0, 100.0 + TAB_H);
        let (glyph, label, mark) = tab_cells(row);
        let branch_x = row_fill(row).min.x + ROW_PAD_L + GLYPH + GAP;
        assert_eq!(glyph.min.x, branch_x);
        assert_eq!(glyph.width(), GLYPH);
        assert_eq!(label.min.x, glyph.max.x + GAP);
        assert_eq!(label.max.x, mark.min.x - NAME_GAP);
        // The mark is the worktree marks' column.
        assert_eq!(mark, worktree_cells(row).1);
        assert_eq!(tab_fill(row).min.x, row_fill(row).min.x + TAB_INDENT);
        assert_eq!(tab_fill(row).max, row_fill(row).max);
        for c in [glyph, label, mark] {
            assert_eq!((c.min.y, c.max.y), (row.min.y, row.max.y));
        }
        // Too narrow: the label never runs backwards.
        let (_, label, _) = tab_cells(r(0.0, 0.0, 60.0, TAB_H));
        assert!(label.width() >= 0.0);
    }

    #[test]
    fn repo_hue_is_stable_and_in_palette() {
        // FNV-1a 64 of "a".
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        let a = repo_hue(Path::new("/Users/me/code/22nd"));
        assert_eq!(a, repo_hue(Path::new("/Users/me/code/22nd")));
        assert!(t().repo_hues.contains(&a));
        let all: std::collections::HashSet<_> = (0..64)
            .map(|i| repo_hue(Path::new(&format!("/r/repo-{i}"))))
            .collect();
        assert!(all.len() > 4, "hues spread over the palette: {}", all.len());
        assert!(all.iter().all(|c| t().repo_hues.contains(c)));
    }

    #[test]
    fn fit_widths_shares_the_room() {
        assert_eq!(fit_widths(&[40.0, 50.0], 100.0), vec![40.0, 50.0]);
        // The short entry keeps its width, the long one gets what is left.
        assert_eq!(fit_widths(&[20.0, 200.0], 100.0), vec![20.0, 80.0]);
        assert_eq!(fit_widths(&[200.0, 200.0], 100.0), vec![50.0, 50.0]);
        assert_eq!(fit_widths(&[200.0], -5.0), vec![0.0]);
    }

    #[test]
    fn delta_text_reads_on_selected_and_hovered_rows() {
        for theme in [dark(), light()] {
            for fill in [theme.selection, theme.surface, theme.bg] {
                for dirty in [None, Some(0), Some(7)] {
                    let c = delta_color(dirty, theme);
                    let ratio = contrast(c, fill);
                    assert!(
                        ratio >= 4.5,
                        "{} Δ {dirty:?} on {fill:?}: {ratio:.2}",
                        theme.name
                    );
                }
            }
        }
        assert_eq!(delta_color(Some(0), dark()), dark().faint);
        assert_eq!(delta_color(Some(3), dark()), dark().waiting);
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
}

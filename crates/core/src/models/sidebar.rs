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
    /// Rex tabs: close every tab of a worktree (Rex's session "Close"); the worktree stays.
    CloseWorktreeTabs(PathBuf),
    /// Rex sidebar (G5, Codex #2): a click on a worktree header selects that worktree, even
    /// one with no tab (no shell opens: the title row's `+` opens one there).
    SelectWorktree(PathBuf),
    /// The header menu's "New Tab in Worktree" (Rex's "New Tab in Session") and the header's
    /// hover ⊕: select the worktree and open a tab in it.
    NewTabIn(PathBuf),
    /// The header menu's "Rename Worktree…": the top-centre prompt sets the header's display
    /// label (`LayoutFile::worktree_labels`), never the git branch.
    RenameWorktree(PathBuf),
    /// The header's collapse chevron and its menu's Collapse / Expand (saved in
    /// `LayoutFile::collapsed_worktrees`).
    ToggleWorktreeCollapse(PathBuf),
    /// A tab row's menu entry or its hover ×: `op` on the tab holding `pane` of `worktree`.
    Tab {
        worktree: PathBuf,
        pane: PaneId,
        op: TabOp,
    },
    /// G7: the row of the tab holding `pane` was dropped at row `at` of `worktree`'s list
    /// (counted before the move; past the end appends): a reorder within its own worktree, a
    /// move to another one's. The moved tab becomes selected.
    MoveTab {
        pane: PaneId,
        worktree: PathBuf,
        at: usize,
    },
}

/// What a sidebar tab row's menu (Rex's tab menu, spec §3.2, G6) does to its tab. None of
/// them needs the tab to be selected first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabOp {
    /// "Rename Tab…": the top-centre prompt for this tab's label.
    Rename,
    /// "Mute Tab" / "Unmute Tab".
    Mute,
    /// "Mark as Unread".
    MarkUnread,
    /// "Move Tab Up" / "Move Tab Down": one place within its list.
    MoveUp,
    MoveDown,
    /// "Move into Current Tab": its panes join the selected tab as a split at the right.
    MoveIntoCurrent,
    /// "Move to Worktree ›": to the end of that worktree's tab list.
    MoveTo(PathBuf),
    /// "Close Tab" and the row's hover ×: the close flow (asks while an agent runs, parks
    /// for ⇧⌘T Undo Close).
    Close,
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

/// One tab as a row of the Rex-style sidebar (gpui, G4): its title, the cwd after it, the
/// program kind for the icon tile, how many panes it holds and its status mark.
#[derive(Debug, Clone, PartialEq)]
pub struct SideTab {
    /// The tab's first pane: a click selects the worktree and focuses the tab through it.
    pub pane: PaneId,
    /// The primary text: the program (`zsh`), or the whole title of a labelled or agent tab.
    pub title: String,
    /// The focused pane's directory, `~`-shortened, drawn dim after the title; `None` when
    /// the title is a label or an agent's own title.
    pub cwd: Option<String>,
    /// The focused pane runs an agent: its tile is the agent tile.
    pub agent: bool,
    /// The tab's panes (the tile's stack: one tile per pane, up to [`TILE_STACK_MAX`]).
    pub panes: usize,
    /// The tab's status mark (`tabs::capsule_mark`, so the rows and the capsules agree).
    pub mark: Option<MarkKind>,
    /// The selected worktree's active tab (of its focused group).
    pub selected: bool,
}

impl SideTab {
    /// The row's whole text, for the filter and tooltips: `title cwd`.
    pub fn text(&self) -> String {
        match &self.cwd {
            Some(cwd) => format!("{} {cwd}", self.title),
            None => self.title.clone(),
        }
    }
}

/// One worktree (or loose folder) of the Rex-style sidebar: its header and its tab rows,
/// every tab group flattened in reading order (owner answer 2).
#[derive(Debug, Clone, PartialEq)]
pub struct SideSection {
    pub path: PathBuf,
    /// The branch; the directory name when detached or not git; `~/path` for a loose folder.
    pub label: String,
    /// The repo's name, only while the sidebar holds more than one repo (`branch · repo`).
    pub repo: Option<String>,
    /// Uncommitted changes: a faint dot after the label (owner answer 3).
    pub dirty: bool,
    /// The repo it belongs to (`None`: a loose folder), and whether that repo can branch
    /// (git) and this worktree can be deleted (not a main worktree): the header's menu.
    pub repo_root: Option<PathBuf>,
    pub can_branch: bool,
    pub deletable: bool,
    /// Collapsed with its chevron (Rex): the header stays, its rows are not listed.
    pub collapsed: bool,
    pub rows: Vec<SideTab>,
}

/// The Rex-style sidebar's list (gpui, G3): a header per worktree, a row per tab. Nothing
/// else: no head, counts, captions or add-repo row.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SideList {
    pub sections: Vec<SideSection>,
    /// Scroll the selected row into view (the selection moved by keyboard).
    pub reveal_selected: bool,
    /// The repo the footer's New worktree branches from: the selected worktree's, else the
    /// first git repo; `None` without a git repo.
    pub new_worktree: Option<PathBuf>,
}

/// The Rex-style sidebar's geometry (spec §3.1), in points from the sidebar's left edge.
/// A worktree header's height and a tab row's pitch.
pub const SIDE_HEAD_H: f32 = 32.0;
pub const SIDE_ROW_H: f32 = 32.0;
/// The header label's x and size (semibold).
pub const SIDE_HEAD_X: f32 = 20.0;
pub const SIDE_HEAD_SIZE: f32 = 11.0;
/// The selected row's capsule: 30 tall, 10 in from both edges, fully round.
pub const SIDE_CAPSULE_H: f32 = 30.0;
pub const SIDE_CAPSULE_INSET: f32 = 10.0;
/// The icon tile: 22 square at x 19.
pub const SIDE_TILE: f32 = 22.0;
pub const SIDE_TILE_X: f32 = 19.0;
/// A stacked tile peeks out this far above the one in front of it, and is this much
/// narrower on each side.
pub const SIDE_STACK_STEP: f32 = 2.0;
/// The title's x (Rex: 47).
pub const SIDE_TITLE_X: f32 = 47.0;
/// The trailing cell (working dots), ending this far inside the capsule's right end.
pub const SIDE_TRAIL_W: f32 = 22.0;
pub const SIDE_TRAIL_PAD: f32 = 8.0;
/// The fade over a title's last points (Rex fades, never an ellipsis).
pub const SIDE_FADE_W: f32 = 24.0;
/// The status dot on the tile's top-right corner, and the ring that cuts it out.
pub const SIDE_DOT: f32 = 7.0;
pub const SIDE_DOT_RING: f32 = 1.5;
/// The footer: its height, its buttons, and their centres from the left edge (filter) and
/// from the right edge (Add repo, then New worktree; Rex x 25 | 185, 215 in 232).
pub const SIDE_FOOT_H: f32 = 44.0;
pub const SIDE_FOOT_BTN: f32 = 26.0;
pub const SIDE_FOOT_LEFT: f32 = 25.0;
pub const SIDE_FOOT_RIGHT: f32 = 17.0;
pub const SIDE_FOOT_PITCH: f32 = 30.0;
/// The filter field, open: as wide as this (Rex: about 160), never past the buttons.
pub const SIDE_FILTER_W: f32 = 160.0;

/// A row of the Rex-style list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideRow {
    /// `sections[i]`'s header.
    Head(usize),
    /// `sections[i].rows[j]`.
    Tab(usize, usize),
}

/// The list's rows from `top`, each with its y range: per section its header, then its tab
/// rows.
pub fn side_layout(top: f32, list: &SideList) -> Vec<(SideRow, (f32, f32))> {
    let mut out = Vec::new();
    let mut y = top;
    for (i, s) in list.sections.iter().enumerate() {
        out.push((SideRow::Head(i), (y, y + SIDE_HEAD_H)));
        y += SIDE_HEAD_H;
        if s.collapsed {
            continue;
        }
        for j in 0..s.rows.len() {
            out.push((SideRow::Tab(i, j), (y, y + SIDE_ROW_H)));
            y += SIDE_ROW_H;
        }
    }
    out
}

/// A tab row's parts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SideCells {
    /// The selected capsule (and the hover fill).
    pub capsule: Rect,
    /// The icon tile in front (the stack peeks out above it).
    pub tile: Rect,
    /// The title and cwd, up to the trailing cell.
    pub title: Rect,
    /// The working dots.
    pub trail: Rect,
}

/// The parts of tab row `row` (the sidebar's width, one [`SIDE_ROW_H`] tall).
pub fn side_cells(row: Rect) -> SideCells {
    let cy = row.center().y;
    let capsule = Rect::from_min_max(
        pos2(row.min.x + SIDE_CAPSULE_INSET, cy - SIDE_CAPSULE_H / 2.0),
        pos2(
            (row.max.x - SIDE_CAPSULE_INSET).max(row.min.x + SIDE_CAPSULE_INSET),
            cy + SIDE_CAPSULE_H / 2.0,
        ),
    );
    let tile = Rect::from_min_size(
        pos2(row.min.x + SIDE_TILE_X, cy - SIDE_TILE / 2.0),
        vec2(SIDE_TILE, SIDE_TILE),
    );
    let trail_right = capsule.max.x - SIDE_TRAIL_PAD;
    let trail = Rect::from_min_max(
        pos2(trail_right - SIDE_TRAIL_W, row.min.y),
        pos2(trail_right, row.max.y),
    );
    let title_x = row.min.x + SIDE_TITLE_X;
    let title = Rect::from_min_max(
        pos2(title_x, row.min.y),
        pos2(trail.min.x.max(title_x), row.max.y),
    );
    SideCells {
        capsule,
        tile,
        title,
        trail,
    }
}

/// The footer's buttons in `foot`: the filter (left), New worktree and Add repo (right).
pub fn side_footer(foot: Rect) -> (Rect, Rect, Rect) {
    let cy = foot.center().y;
    let at = |cx: f32| {
        Rect::from_min_size(
            pos2(cx - SIDE_FOOT_BTN / 2.0, cy - SIDE_FOOT_BTN / 2.0),
            vec2(SIDE_FOOT_BTN, SIDE_FOOT_BTN),
        )
    };
    let add = at(foot.max.x - SIDE_FOOT_RIGHT);
    let new = at(foot.max.x - SIDE_FOOT_RIGHT - SIDE_FOOT_PITCH);
    let filter = at(foot.min.x + SIDE_FOOT_LEFT);
    (filter, new, add)
}

/// The open filter field: a capsule from the filter button's left edge, [`SIDE_FILTER_W`]
/// wide, stopping short of New worktree.
pub fn side_filter_field(foot: Rect) -> Rect {
    let (filter, new, _) = side_footer(foot);
    let right = (filter.min.x + SIDE_FILTER_W).min(new.min.x - 4.0);
    Rect::from_min_max(filter.min, pos2(right.max(filter.max.x), filter.max.y))
}

/// The most tiles a row's stack shows (Rex: "up to 3 in vertical tabs").
pub const TILE_STACK_MAX: usize = 3;

/// The tiles a tab of `panes` panes stacks: one per pane, at least one, at most
/// [`TILE_STACK_MAX`].
pub fn tile_stack(panes: usize) -> usize {
    panes.clamp(1, TILE_STACK_MAX)
}

impl SideList {
    /// No worktree and no folder yet (the empty state takes the list's place).
    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    /// The list with only the rows whose text holds `query` (case-insensitive); a section
    /// whose header matches keeps every row. Sections left without rows go, unless their
    /// header matched. An empty query keeps everything.
    pub fn filtered(&self, query: &str) -> SideList {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.clone();
        }
        let hit = |s: &str| s.to_lowercase().contains(&q);
        let sections = self
            .sections
            .iter()
            .filter_map(|s| {
                let head = hit(&s.label) || s.repo.as_deref().is_some_and(hit);
                let rows: Vec<SideTab> = if head {
                    s.rows.clone()
                } else {
                    s.rows.iter().filter(|r| hit(&r.text())).cloned().collect()
                };
                (head || !rows.is_empty()).then(|| SideSection { rows, ..s.clone() })
            })
            .collect();
        SideList {
            sections,
            reveal_selected: self.reveal_selected,
            new_worktree: self.new_worktree.clone(),
        }
    }

    /// The selected row as (section, row), if it is in the list.
    pub fn selected(&self) -> Option<(usize, usize)> {
        self.sections
            .iter()
            .enumerate()
            .find_map(|(i, s)| s.rows.iter().position(|r| r.selected).map(|j| (i, j)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::{contrast, dark, light};

    fn side_tab(pane: u64, title: &str, cwd: Option<&str>) -> SideTab {
        SideTab {
            pane: PaneId(pane),
            title: title.into(),
            cwd: cwd.map(Into::into),
            agent: false,
            panes: 1,
            mark: None,
            selected: false,
        }
    }

    fn side_list() -> SideList {
        let section = |label: &str, rows| SideSection {
            path: format!("/r/{label}").into(),
            label: label.into(),
            repo: None,
            dirty: false,
            repo_root: None,
            can_branch: false,
            deletable: false,
            collapsed: false,
            rows,
        };
        SideList {
            sections: vec![
                section(
                    "main",
                    vec![
                        side_tab(1, "zsh", Some("~/code/22nd")),
                        side_tab(2, "Claude Code", None),
                    ],
                ),
                section("feat/rex", vec![side_tab(3, "cargo", Some("~/code/app"))]),
                section("empty", vec![]),
            ],
            reveal_selected: false,
            new_worktree: None,
        }
    }

    #[test]
    fn side_tab_text_is_title_then_cwd() {
        assert_eq!(side_tab(1, "zsh", Some("~")).text(), "zsh ~");
        assert_eq!(side_tab(1, "Claude Code", None).text(), "Claude Code");
    }

    #[test]
    fn tile_stack_counts_panes_up_to_three() {
        assert_eq!(
            [0, 1, 2, 3, 7].map(tile_stack),
            [1, 1, 2, 3, TILE_STACK_MAX]
        );
    }

    #[test]
    fn filter_keeps_matching_rows_and_matching_headers() {
        let list = side_list();
        assert_eq!(list.filtered(""), list);
        assert_eq!(list.filtered("  "), list);
        // A row match (in the cwd, any case) keeps that row and its header only.
        let f = list.filtered("APP");
        assert_eq!(f.sections.len(), 1);
        assert_eq!(f.sections[0].label, "feat/rex");
        assert_eq!(f.sections[0].rows.len(), 1);
        let f = list.filtered("claude");
        assert_eq!(f.sections.len(), 1);
        assert_eq!(f.sections[0].rows[0].title, "Claude Code");
        // A header match keeps all of its rows, even none.
        let f = list.filtered("mai");
        assert_eq!(f.sections[0].rows.len(), 2);
        let f = list.filtered("empty");
        assert_eq!(f.sections.len(), 1);
        assert!(f.sections[0].rows.is_empty());
        assert!(list.filtered("nothing-like-it").is_empty());
    }

    #[test]
    fn side_layout_puts_rows_under_their_header_on_a_32_pt_pitch() {
        let list = side_list();
        let rows = side_layout(10.0, &list);
        let kinds: Vec<SideRow> = rows.iter().map(|r| r.0).collect();
        assert_eq!(
            kinds,
            [
                SideRow::Head(0),
                SideRow::Tab(0, 0),
                SideRow::Tab(0, 1),
                SideRow::Head(1),
                SideRow::Tab(1, 0),
                SideRow::Head(2),
            ]
        );
        for (k, (_, (a, b))) in rows.iter().enumerate() {
            assert_eq!(*a, 10.0 + 32.0 * k as f32);
            assert_eq!(b - a, 32.0);
        }
    }

    #[test]
    fn side_cells_follow_rex() {
        let row = r(0.0, 100.0, 232.0, 132.0);
        let c = side_cells(row);
        // The capsule: 30 tall, centred, x 10..222 (10 in from both edges).
        assert_eq!(c.capsule, r(10.0, 101.0, 222.0, 131.0));
        assert_eq!(c.capsule.height() / 2.0, 15.0, "fully round");
        // The tile: 22 at x 19..41, centred; the title from x 47 to the trail.
        assert_eq!(c.tile, r(19.0, 105.0, 41.0, 127.0));
        assert_eq!(c.title.min.x, 47.0);
        assert_eq!(c.title.max.x, c.trail.min.x);
        assert_eq!(c.trail.max.x, c.capsule.max.x - SIDE_TRAIL_PAD);
        // Too narrow: nothing runs backwards.
        let c = side_cells(r(0.0, 0.0, 30.0, 32.0));
        assert!(c.capsule.width() >= 0.0 && c.title.width() >= 0.0);
    }

    #[test]
    fn side_footer_buttons_sit_at_rex_positions() {
        let foot = r(0.0, 900.0, 232.0, 944.0);
        let (filter, new, add) = side_footer(foot);
        assert_eq!(filter.center().x, 25.0);
        assert_eq!(new.center().x, 185.0);
        assert_eq!(add.center().x, 215.0);
        for b in [filter, new, add] {
            assert_eq!(b.center().y, foot.center().y);
            assert_eq!(b.width(), SIDE_FOOT_BTN);
        }
        let field = side_filter_field(foot);
        assert_eq!(field.min.x, filter.min.x);
        assert!(field.max.x <= new.min.x, "{field:?} runs into {new:?}");
    }

    #[test]
    fn selected_finds_the_selected_row() {
        let mut list = side_list();
        assert_eq!(list.selected(), None);
        list.sections[1].rows[0].selected = true;
        assert_eq!(list.selected(), Some((1, 0)));
    }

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

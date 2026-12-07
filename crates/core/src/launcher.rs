//! The quick-open launcher's model (Orca's `+` menu and Cmd+K in one): the fuzzy scorer, the
//! rows, the state of the open popup and what each key does to it. One search field filters,
//! across every worktree, the open tabs, the worktrees and the app commands; above them sits
//! the quick-open list (Terminal, and Claude / Codex when installed) whose `›` opens a submenu
//! to pick the account to run with.
//!
//! Drawing is each frontend's business; [`Launcher::key`] only reports [`Outcome`]s.

use std::path::PathBuf;

use twenty2nd_accounts::{Selection, Tool};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::status::AgentState;

use crate::accounts::view::{picker_rows, selected_label, ToolState};
use crate::commands::{hint, Command, Platform, LISTED};
use crate::geom::Rect;
use crate::prefs::actions::SettingAction;
use crate::workspace::panes::PaneId;

/// Popup width.
pub const WIDTH: f32 = 400.0;
/// Rows per section while searching.
pub const PER_SECTION: usize = 6;
/// Quick-open rows rank a little under an open tab or worktree of the same name, so typing
/// `claude` jumps to the open Claude tab rather than starting another.
pub const QUICK_PENALTY: i32 = 4;

/// What a quick-open row starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quick {
    Terminal,
    Agent(Tool),
}

/// What a row stands for.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Quick(Quick),
    /// An open tab: its worktree and its first pane (pane ids are unique).
    Tab {
        worktree: PathBuf,
        pane: PaneId,
    },
    Worktree(PathBuf),
    Command(Command),
    /// A setting change (the full palette's SETTINGS rows; P1 adds the actions).
    Setting(SettingAction),
}

/// What the view should do about a pick.
#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    Target(Target),
    /// Run `tool` with exactly this account.
    Account(Tool, Selection),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Pick(Pick),
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    QuickOpen,
    Tabs,
    Worktrees,
    Commands,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Section::QuickOpen => "QUICK OPEN",
            Section::Tabs => "TABS",
            Section::Worktrees => "WORKTREES",
            Section::Commands => "COMMANDS",
        }
    }
}

/// One candidate (a tab, a worktree) as the view describes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub target: Target,
    pub icon: Icon,
    pub label: String,
    /// Second line of text, searched too (`repo:branch`, the account in use).
    pub detail: String,
    /// The shortcut, when it has one.
    pub hint: String,
    /// A tab with an agent: its state badge.
    pub state: Option<AgentState>,
}

/// What the launcher searches, rebuilt by the view while it is open.
#[derive(Debug, Clone, Default)]
pub struct Input {
    pub tabs: Vec<Entry>,
    pub worktrees: Vec<Entry>,
    /// Every tool with its accounts; only the installed ones are offered.
    pub tools: Vec<ToolState>,
}

/// One visible row.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub section: Section,
    pub entry: Entry,
    pub score: i32,
    /// A quick-open agent: the row has an account submenu.
    pub tool: Option<Tool>,
}

/// Fuzzy score of `query` (one word) in `text`: `None` unless its characters occur in `text`
/// in order, ignoring case. A match is worth more at the start of the text and of words
/// (after a non-letter or a lower-to-upper step), in a run, and with small gaps; a text equal
/// to or starting with the query earns a bonus on top.
pub fn score(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query.chars().map(lower).collect();
    if q.is_empty() {
        return Some(0);
    }
    let orig: Vec<char> = text.chars().collect();
    let t: Vec<char> = orig.iter().copied().map(lower).collect();
    if q.len() > t.len() {
        return None;
    }
    let boundary = |i: usize| {
        i == 0 || {
            let (p, c) = (orig[i - 1], orig[i]);
            !p.is_alphanumeric() || (p.is_lowercase() && c.is_uppercase())
        }
    };
    const NONE: i32 = i32::MIN / 2;
    // `prev[i]`: the best score with the query so far matched and its last character at `i`.
    let mut prev = vec![NONE; t.len()];
    for (j, &qc) in q.iter().enumerate() {
        let mut cur = vec![NONE; t.len()];
        for i in j..t.len() {
            if t[i] != qc {
                continue;
            }
            let bonus = 1 + if boundary(i) { 8 } else { 0 } + if i == 0 { 6 } else { 0 };
            let before = if j == 0 {
                Some(-(i.min(8) as i32))
            } else {
                (j - 1..i)
                    .filter(|&k| prev[k] > NONE)
                    .map(|k| {
                        prev[k]
                            + if k + 1 == i {
                                6
                            } else {
                                -((i - k - 1).min(4) as i32)
                            }
                    })
                    .max()
            };
            if let Some(b) = before {
                cur[i] = b + bonus;
            }
        }
        prev = cur;
    }
    let mut best = prev.into_iter().max().filter(|&s| s > NONE)?;
    let (q, t): (String, String) = (q.iter().collect(), t.iter().collect());
    if t == q {
        best += 40;
    } else if t.starts_with(&q) {
        best += 20;
    }
    Some(best)
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Score of a query of several words: every word must match the label or the detail (a
/// detail match counts a little less); the words' scores add up.
pub fn score_entry(query: &str, label: &str, detail: &str) -> Option<i32> {
    let mut total = 0;
    for word in query.split_whitespace() {
        let in_label = score(word, label);
        let in_detail = score(word, detail).map(|s| s - 6);
        total += in_label.into_iter().chain(in_detail).max()?;
    }
    Some(total)
}

fn command_icon(c: Command) -> Icon {
    match c {
        Command::NewTab => Icon::SquareTerminal,
        Command::CloseTab | Command::ClosePane => Icon::X,
        Command::SplitRight | Command::SplitGroupRight => Icon::Columns2,
        Command::SplitDown | Command::SplitGroupDown => Icon::Rows2,
        Command::AddRepo => Icon::FolderPlus,
        Command::NewWorktree => Icon::GitBranchPlus,
        Command::NextWorktree | Command::PrevWorktree => Icon::GitBranch,
        Command::OpenSettings => Icon::Settings,
        Command::TermFontBigger | Command::TermFontSmaller => Icon::Terminal,
        _ => Icon::ChevronRight,
    }
}

/// Every app command as a launcher entry.
pub fn command_entries() -> Vec<Entry> {
    LISTED
        .iter()
        .map(|&(c, label)| Entry {
            target: Target::Command(c),
            icon: command_icon(c),
            label: label.to_owned(),
            detail: String::new(),
            hint: hint(Platform::CURRENT, c).to_owned(),
            state: None,
        })
        .collect()
}

/// The quick-open list: Terminal, then each installed tool with the account it would use.
pub fn quick_entries(input: &Input) -> Vec<Entry> {
    let mut out = vec![Entry {
        target: Target::Quick(Quick::Terminal),
        icon: Icon::SquareTerminal,
        label: "Terminal".to_owned(),
        detail: "new shell".to_owned(),
        hint: String::new(),
        state: None,
    }];
    for state in input.tools.iter().filter(|s| s.installed) {
        let (label, hint) = match state.tool {
            Tool::Claude => ("Claude", "⌘⌥T"),
            Tool::Codex => ("Codex", "⌘⌥C"),
        };
        out.push(Entry {
            target: Target::Quick(Quick::Agent(state.tool)),
            icon: Icon::Bot,
            label: label.to_owned(),
            detail: selected_label(state),
            hint: hint.to_owned(),
            state: None,
        });
    }
    out
}

/// The rows for `query`. Empty: the quick-open list alone. Otherwise each section's best
/// matches, best first, in the order QUICK OPEN, TABS, WORKTREES, COMMANDS.
pub fn rows(query: &str, input: &Input) -> Vec<Row> {
    let query = query.trim();
    let tool_of = |e: &Entry| match e.target {
        Target::Quick(Quick::Agent(t)) => Some(t),
        _ => None,
    };
    let mut out = Vec::new();
    if query.is_empty() {
        for entry in quick_entries(input) {
            out.push(Row {
                section: Section::QuickOpen,
                tool: tool_of(&entry),
                score: 0,
                entry,
            });
        }
        return out;
    }
    let mut section = |s: Section, entries: Vec<Entry>, penalty: i32| {
        let mut hits: Vec<Row> = entries
            .into_iter()
            .filter_map(|e| {
                let score = score_entry(query, &e.label, &e.detail)? - penalty;
                Some(Row {
                    section: s,
                    tool: tool_of(&e),
                    score,
                    entry: e,
                })
            })
            .collect();
        hits.sort_by_key(|r| std::cmp::Reverse(r.score));
        out.extend(hits.into_iter().take(PER_SECTION));
    };
    section(Section::QuickOpen, quick_entries(input), QUICK_PENALTY);
    section(Section::Tabs, input.tabs.clone(), 0);
    section(Section::Worktrees, input.worktrees.clone(), 0);
    section(Section::Commands, command_entries(), 0);
    out
}

/// The row Enter would run: the highest score, the first on a tie.
pub fn best(rows: &[Row]) -> usize {
    let mut best = 0;
    for (i, r) in rows.iter().enumerate() {
        if r.score > rows[best].score {
            best = i;
        }
    }
    best
}

pub fn pick_of(row: &Row) -> Pick {
    Pick::Target(row.entry.target.clone())
}

/// An open account submenu.
#[derive(Debug, Clone, Copy)]
struct Sub {
    /// The quick-open row it belongs to.
    row: usize,
    tool: Tool,
    sel: usize,
}

/// The keys the launcher takes before its search field sees them (the field would move its
/// caret on the arrows and give up its focus on Enter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherKey {
    Escape,
    Tab,
    Up,
    Down,
    Left,
    Right,
}

/// The launcher's state while open.
pub struct Launcher {
    query: String,
    sel: usize,
    sub: Option<Sub>,
    /// The `+` it hangs under (a press on it is the button's own toggle, not "outside").
    anchor: Rect,
    /// The query the selection was last chosen for.
    ranked_for: String,
    /// The selection moved by key: scroll it into view.
    reveal: bool,
    /// Last frame's rectangles, for outside clicks and the submenu's hover.
    popup: Rect,
    sub_rect: Rect,
}

impl Launcher {
    pub fn new(anchor: Rect) -> Self {
        Launcher {
            query: String::new(),
            sel: 0,
            sub: None,
            anchor,
            ranked_for: String::new(),
            reveal: false,
            popup: Rect::NOTHING,
            sub_rect: Rect::NOTHING,
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, q: &str) {
        q.clone_into(&mut self.query);
    }

    pub fn selected(&self) -> usize {
        self.sel
    }

    pub fn submenu_open(&self) -> bool {
        self.sub.is_some()
    }

    pub fn anchor(&self) -> Rect {
        self.anchor
    }

    /// Whether the selection moved by key since the last call (scroll it into view); clears it.
    pub fn reveal_take(&mut self) -> bool {
        std::mem::take(&mut self.reveal)
    }

    /// Record last frame's popup and submenu rectangles.
    pub fn set_rects(&mut self, popup: Rect, sub: Rect) {
        self.popup = popup;
        self.sub_rect = sub;
    }

    pub fn popup(&self) -> Rect {
        self.popup
    }

    pub fn sub_rect(&self) -> Rect {
        self.sub_rect
    }

    /// The open submenu's tool and highlighted choice.
    pub fn sub_selected(&self) -> Option<(Tool, usize)> {
        self.sub.map(|s| (s.tool, s.sel))
    }

    /// The row the open submenu hangs from.
    pub fn sub_row(&self) -> Option<usize> {
        self.sub.map(|s| s.row)
    }

    /// Select row `i` (the pointer is over it, or it was clicked).
    pub fn select(&mut self, i: usize) {
        self.sel = i;
    }

    pub fn close_sub(&mut self) {
        self.sub = None;
    }

    /// Highlight choice `i` of the open submenu (the pointer is over it).
    pub fn set_sub_selected(&mut self, i: usize) {
        if let Some(sub) = &mut self.sub {
            sub.sel = i;
        }
    }

    /// Choose the selection for the current query: when the query changed since the last
    /// call, the best row (and the submenu closes); always clamped to the rows listed.
    pub fn rank(&mut self, rows: &[Row]) {
        if self.ranked_for != self.query {
            self.ranked_for.clone_from(&self.query);
            self.sel = best(rows);
            self.sub = None;
            self.reveal = true;
        }
        self.sel = self.sel.min(rows.len().saturating_sub(1));
    }

    /// What Enter does now: the submenu's highlighted account, else the selected row.
    pub fn accept(&self, rows: &[Row], input: &Input) -> Option<Pick> {
        match self.sub {
            Some(sub) => self.sub_choice(sub, input),
            None => rows.get(self.sel).map(pick_of),
        }
    }

    /// Run choice `i` of the open submenu (a click on it).
    pub fn pick_sub(&self, i: usize, input: &Input) -> Option<Pick> {
        let sub = self.sub?;
        self.sub_choice(Sub { sel: i, ..sub }, input)
    }

    /// Open the account submenu of quick-open row `row`, on the picker's current choice.
    pub fn open_sub(&mut self, row: usize, rows: &[Row], input: &Input) {
        let Some(tool) = rows.get(row).and_then(|r| r.tool) else {
            return;
        };
        let Some(state) = input.tools.iter().find(|s| s.tool == tool) else {
            return;
        };
        let sel = picker_rows(state)
            .iter()
            .position(|r| r.selected)
            .unwrap_or(0);
        self.sub = Some(Sub { row, tool, sel });
    }

    fn sub_choice(&self, sub: Sub, input: &Input) -> Option<Pick> {
        let state = input.tools.iter().find(|s| s.tool == sub.tool)?;
        let rows = picker_rows(state);
        let row = rows.get(sub.sel)?;
        Some(Pick::Account(sub.tool, row.select.clone()))
    }

    /// One key, taken before the field sees it. `caret_at_end`: the caret sits after the last
    /// character (so `→` opens the submenu instead of moving it). Per frame, callers forward
    /// Escape, then Tab, then at most one of Down/Up (Down wins when both are pressed), then
    /// (submenu open) Left and Right, or (closed) Right. Call [`Launcher::rank`] after
    /// [`Launcher::set_query`] and before `key` or `accept`.
    pub fn key(
        &mut self,
        k: LauncherKey,
        caret_at_end: bool,
        rows: &[Row],
        input: &Input,
    ) -> Option<Outcome> {
        let step = |at: usize, len: usize| -> usize {
            if len == 0 {
                0
            } else if k == LauncherKey::Down {
                (at + 1) % len
            } else {
                (at + len - 1) % len
            }
        };
        match k {
            LauncherKey::Escape => return Some(Outcome::Close),
            LauncherKey::Tab => {}
            LauncherKey::Down | LauncherKey::Up => {
                if let Some(sub) = self.sub {
                    let n = input
                        .tools
                        .iter()
                        .find(|s| s.tool == sub.tool)
                        .map_or(0, |s| picker_rows(s).len());
                    self.sub = Some(Sub {
                        sel: step(sub.sel, n),
                        ..sub
                    });
                } else {
                    self.sel = step(self.sel, rows.len());
                    self.reveal = true;
                }
            }
            LauncherKey::Left => self.sub = None,
            LauncherKey::Right => {
                let opens = rows.get(self.sel).is_some_and(|r| r.tool.is_some());
                if self.sub.is_none() && opens && caret_at_end {
                    self.open_sub(self.sel, rows, input);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsequence_in_order_only() {
        assert!(score("cld", "Claude").is_some());
        assert!(score("clx", "Claude").is_none());
        assert!(score("dlc", "Claude").is_none());
        assert_eq!(score("", "anything"), Some(0));
        assert!(score("toolong", "ab").is_none());
    }

    #[test]
    fn case_is_ignored() {
        assert_eq!(score("CLAUDE", "claude"), score("claude", "CLAUDE"));
        assert!(score("Split", "split pane").is_some());
    }

    #[test]
    fn prefix_beats_scattered() {
        let prefix = score("spl", "Split pane right").unwrap();
        let scattered = score("spl", "Close pane, keep layout").unwrap();
        assert!(prefix > scattered, "{prefix} vs {scattered}");
        assert!(
            score("terminal", "Terminal").unwrap() > score("terminal", "Terminal tab").unwrap()
        );
    }

    #[test]
    fn word_boundary_beats_mid_word() {
        // `w` starts a word in "new worktree" and sits mid-word in "show".
        let boundary = score("w", "new worktree").unwrap();
        let mid = score("w", "show").unwrap();
        assert!(boundary > mid, "{boundary} vs {mid}");
        // Camel humps count as boundaries.
        assert!(score("ct", "closeTab").unwrap() > score("ct", "octet").unwrap());
    }

    #[test]
    fn runs_beat_gaps() {
        let run = score("pane", "pane").unwrap();
        let gap = score("pane", "p_a_n_e").unwrap();
        assert!(run > gap);
        assert!(score("abc", "abc xyz").unwrap() > score("abc", "a-b-c xyz").unwrap());
    }

    #[test]
    fn multiword_needs_every_word() {
        assert!(score_entry("new term", "New terminal tab", "").is_some());
        assert!(score_entry("new zzz", "New terminal tab", "").is_none());
        // A word may match the detail instead of the label.
        assert!(score_entry("claude main", "claude", "app:main").is_some());
        let label = score_entry("main", "main", "app").unwrap();
        let detail = score_entry("main", "x", "main").unwrap();
        assert!(label > detail);
    }

    fn entry(target: Target, label: &str, detail: &str) -> Entry {
        Entry {
            target,
            icon: Icon::SquareTerminal,
            label: label.to_owned(),
            detail: detail.to_owned(),
            hint: String::new(),
            state: None,
        }
    }

    fn input() -> Input {
        Input {
            tabs: vec![
                entry(
                    Target::Tab {
                        worktree: "/r/app".into(),
                        pane: PaneId(1),
                    },
                    "zsh",
                    "app:main",
                ),
                entry(
                    Target::Tab {
                        worktree: "/r/app-x".into(),
                        pane: PaneId(2),
                    },
                    "claude",
                    "app:feature-x",
                ),
            ],
            worktrees: vec![
                entry(Target::Worktree("/r/app".into()), "main", "app"),
                entry(Target::Worktree("/r/app-x".into()), "feature-x", "app"),
            ],
            tools: Vec::new(),
        }
    }

    #[test]
    fn empty_query_lists_quick_open_only() {
        let r = rows("", &input());
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].entry.target, Target::Quick(Quick::Terminal));
        assert_eq!(r[0].section, Section::QuickOpen);
        assert_eq!(best(&r), 0);
    }

    #[test]
    fn sections_are_ordered_and_ranked() {
        let r = rows("x", &input());
        let sections: Vec<Section> = r.iter().map(|r| r.section).collect();
        let mut sorted = sections.clone();
        sorted.sort_by_key(|s| match s {
            Section::QuickOpen => 0,
            Section::Tabs => 1,
            Section::Worktrees => 2,
            Section::Commands => 3,
        });
        assert_eq!(sections, sorted);
        // Within TABS the better match comes first.
        let tabs: Vec<&str> = r
            .iter()
            .filter(|r| r.section == Section::Tabs)
            .map(|r| r.entry.label.as_str())
            .collect();
        assert_eq!(tabs.first(), Some(&"claude"));
    }

    #[test]
    fn best_match_is_preselected() {
        let r = rows("feature", &input());
        let i = best(&r);
        assert_eq!(r[i].entry.target, Target::Worktree("/r/app-x".into()));
        // `main` finds the worktree before the command that merely contains the letters.
        let r = rows("main", &input());
        assert!(matches!(r[best(&r)].entry.target, Target::Worktree(_)));
    }

    #[test]
    fn commands_come_from_the_shortcut_list() {
        let r = rows("split group", &input());
        assert!(r
            .iter()
            .any(|r| r.entry.target == Target::Command(Command::SplitGroupRight)));
        let r = rows("settings", &input());
        assert!(r
            .iter()
            .any(|r| r.entry.target == Target::Command(Command::OpenSettings)));
        let r = rows("terminal text", &input());
        for c in [Command::TermFontBigger, Command::TermFontSmaller] {
            assert!(
                r.iter().any(|r| r.entry.target == Target::Command(c)),
                "{c:?}"
            );
        }
        assert_eq!(command_entries().len(), LISTED.len());
    }

    #[test]
    fn no_match_is_empty() {
        assert!(rows("qqqqzzzz", &input()).is_empty());
    }

    // Twins of the egui `launcher_tests`: the same assertions on the model, key by key.

    fn tools_input() -> Input {
        let account = |id: &str, label: &str| twenty2nd_accounts::Account {
            id: twenty2nd_accounts::AccountId::parse(id).unwrap(),
            tool: Tool::Claude,
            label: label.to_owned(),
            created_unix: 0,
        };
        let state = |tool, accounts: Vec<_>, selection| ToolState {
            tool,
            accounts,
            selection,
            statuses: Default::default(),
            diverged: Default::default(),
            installed: true,
        };
        let side = account("side", "Side");
        Input {
            tools: vec![
                state(
                    Tool::Claude,
                    vec![account("work", "Work"), side.clone()],
                    Selection::Account(side.id),
                ),
                state(Tool::Codex, Vec::new(), Selection::System),
            ],
            ..input()
        }
    }

    fn press(l: &mut Launcher, k: LauncherKey, input: &Input) -> Option<Outcome> {
        let rows = rows(l.query(), input);
        l.key(k, true, &rows, input)
    }

    #[test]
    fn cmd_t_cmd_k_and_plus_open_it_and_esc_closes_it() {
        let input = input();
        let mut l = Launcher::new(Rect::NOTHING);
        assert_eq!(l.anchor(), Rect::NOTHING);
        assert_eq!(
            press(&mut l, LauncherKey::Escape, &input),
            Some(Outcome::Close)
        );
        assert_eq!(press(&mut l, LauncherKey::Tab, &input), None);
        assert_eq!((l.selected(), l.submenu_open()), (0, false));
    }

    #[test]
    fn arrows_wrap_and_follow_the_rows() {
        let input = tools_input();
        let mut l = Launcher::new(Rect::NOTHING);
        let labels: Vec<String> = rows("", &input)
            .iter()
            .map(|r| r.entry.label.clone())
            .collect();
        assert_eq!(labels, ["Terminal", "Claude", "Codex"]);
        assert_eq!(press(&mut l, LauncherKey::Down, &input), None);
        assert_eq!(l.selected(), 1);
        assert!(l.reveal_take());
        assert!(!l.reveal_take());
        press(&mut l, LauncherKey::Down, &input);
        press(&mut l, LauncherKey::Down, &input);
        assert_eq!(l.selected(), 0, "wraps past the last row");
        press(&mut l, LauncherKey::Up, &input);
        assert_eq!(l.selected(), 2, "wraps above the first row");
        let rows = rows("", &input);
        assert_eq!(
            rows[l.selected()].entry.target,
            Target::Quick(Quick::Agent(Tool::Codex))
        );
    }

    #[test]
    fn right_opens_the_submenu_only_at_the_caret_end_and_left_closes_it() {
        let input = tools_input();
        let mut l = Launcher::new(Rect::NOTHING);
        let r = rows("", &input);
        // Terminal has no submenu.
        l.key(LauncherKey::Right, true, &r, &input);
        assert!(!l.submenu_open());
        l.key(LauncherKey::Down, true, &r, &input);
        // The caret is not at the end: `→` is the field's.
        l.key(LauncherKey::Right, false, &r, &input);
        assert!(!l.submenu_open());
        l.key(LauncherKey::Right, true, &r, &input);
        assert!(l.submenu_open());
        assert_eq!(l.sub_row(), Some(1));
        // system, work, side: it starts on the picker's choice (`side`).
        assert_eq!(l.sub_selected(), Some((Tool::Claude, 2)));
        // Right is swallowed inside it; Esc still closes the whole launcher.
        assert_eq!(l.key(LauncherKey::Right, true, &r, &input), None);
        assert!(l.submenu_open());
        l.key(LauncherKey::Up, true, &r, &input);
        assert_eq!(l.sub_selected(), Some((Tool::Claude, 1)));
        assert_eq!(
            l.selected(),
            1,
            "the arrows moved the submenu, not the list"
        );
        match l.accept(&r, &input) {
            Some(Pick::Account(Tool::Claude, Selection::Account(id))) => {
                assert_eq!(id.to_string(), "work");
            }
            other => panic!("{other:?}"),
        }
        l.key(LauncherKey::Left, true, &r, &input);
        assert!(!l.submenu_open());
        assert_eq!(
            l.key(LauncherKey::Escape, true, &r, &input),
            Some(Outcome::Close)
        );
    }

    #[test]
    fn enter_runs_the_selected_row_and_the_query_reranks() {
        let input = input();
        let mut l = Launcher::new(Rect::NOTHING);
        l.set_query("feature");
        let r = rows(l.query(), &input);
        l.rank(&r);
        assert_eq!(
            l.accept(&r, &input),
            Some(Pick::Target(Target::Worktree("/r/app-x".into())))
        );
        l.set_query("qqqqzzzz");
        l.rank(&rows(l.query(), &input));
        assert_eq!(l.selected(), 0);
        assert_eq!(l.accept(&[], &input), None);
    }
}

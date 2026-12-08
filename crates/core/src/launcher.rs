//! The quick-open launcher's model (Orca's `+` menu and Cmd+K in one): the fuzzy scorer, the
//! rows, the state of the open popup and what each key does to it. One search field filters,
//! across every worktree, the open tabs, the worktrees and the app commands; above them sits
//! the quick-open list (Terminal, and Claude / Codex when installed) whose `›` opens a submenu
//! to pick the account to run with.
//!
//! Picker mode (Rex's ⌘K Change Session…, G15: [`Launcher::picker`]): the same popup lists
//! the worktrees in sidebar order, each followed by its tabs, the current worktree marked ✓,
//! and New worktree last ([`worktree_picker_rows`]).
//!
//! Drawing is each frontend's business; [`Launcher::key`] only reports [`Outcome`]s.

use std::path::PathBuf;
use std::sync::Arc;

use twenty2nd_accounts::{Selection, Tool};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::status::AgentState;

use crate::accounts::view::{picker_rows, selected_label, ToolState};
use crate::commands::{hint, Command, Platform, LISTED};
use crate::geom::Rect;
use crate::keybindings::Keymap;
use crate::prefs::actions::SettingAction;
use crate::workspace::panes::PaneId;

/// Popup width.
pub const WIDTH: f32 = 400.0;
/// Rows per section while searching.
pub const PER_SECTION: usize = 6;
/// Quick-open rows rank a little under an open tab or worktree of the same name, so typing
/// `claude` jumps to the open Claude tab rather than starting another.
pub const QUICK_PENALTY: i32 = 4;
/// Theme rows (G7) rank a little under the other settings of the same score, so a one-word
/// `light` / `dark` picks "Colour scheme: …" even against an imported theme named "Light…".
pub const THEME_PENALTY: i32 = 2;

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

/// What Enter does with a prompt's text (G6). Tabs and panes are named by pane ids (unique
/// across worktrees, never reused); one that is gone by then is left alone.
#[derive(Debug, Clone, PartialEq)]
pub enum Confirm {
    /// Label the tab holding any of `panes` (every pane it had when the prompt opened, so a
    /// pane closing meanwhile does not lose the tab).
    RenameTab {
        worktree: PathBuf,
        panes: Vec<PaneId>,
    },
    /// Label pane `pane`.
    RenamePane { worktree: PathBuf, pane: PaneId },
    /// Set worktree `worktree`'s header label (gpui Rex sidebar; empty restores the branch).
    RenameWorktree { worktree: PathBuf },
}

/// The launcher as a one-line text prompt (G6, Rex's `rex.ui.input`): the search field becomes
/// a text field prefilled with `value`, `placeholder` shows while it is empty, Enter answers
/// with its text (empty included) and Esc cancels. No rows are listed.
#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    /// The caption over the field ("Rename tab").
    pub title: String,
    /// The text the field starts with (the current label).
    pub value: String,
    /// What shows while the field is empty (what an empty answer leaves: the automatic title).
    pub placeholder: String,
    pub confirm: Confirm,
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
    /// The full palette's setting actions (after COMMANDS).
    Settings,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Section::QuickOpen => "QUICK OPEN",
            Section::Tabs => "TABS",
            Section::Worktrees => "WORKTREES",
            Section::Commands => "COMMANDS",
            Section::Settings => "SETTINGS",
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
    /// Searched as the label is, never shown (empty: none): a renamed tab's session name
    /// (G6), so `claude` still finds the Claude tab named "auth".
    pub alias: String,
}

/// What the launcher searches, rebuilt by the view while it is open.
#[derive(Debug, Clone, Default)]
pub struct Input {
    pub tabs: Vec<Entry>,
    pub worktrees: Vec<Entry>,
    /// Every tool with its accounts; only the installed ones are offered.
    pub tools: Vec<ToolState>,
    /// The selected worktree (the picker marks it ✓ and starts on it).
    pub current: Option<PathBuf>,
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
    command_entries_of(LISTED)
}

/// The commands of `list` (labels as given) as launcher entries.
pub fn command_entries_of(list: &[(Command, &str)]) -> Vec<Entry> {
    command_entries_with(list, None)
}

/// [`command_entries_of`] with each hint from `keymap` (F4: the effective chord), or from the
/// fixed table without one.
pub fn command_entries_with(list: &[(Command, &str)], keymap: Option<&Keymap>) -> Vec<Entry> {
    list.iter()
        .map(|&(c, label)| Entry {
            target: Target::Command(c),
            icon: command_icon(c),
            label: label.to_owned(),
            detail: String::new(),
            hint: match keymap {
                Some(k) => k.hint(Platform::CURRENT, c),
                None => hint(Platform::CURRENT, c).to_owned(),
            },
            state: None,
            alias: String::new(),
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
        alias: String::new(),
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
            alias: String::new(),
        });
    }
    out
}

/// What the launcher lists beyond today's quick-open launcher (the full palette).
#[derive(Debug, Clone)]
pub struct RowsOptions {
    /// The COMMANDS section's commands ([`LISTED`]; the full palette: `PALETTE`).
    pub commands: &'static [(Command, &'static str)],
    /// The SETTINGS section's entries (`prefs::actions::setting_entries`; empty: no section).
    pub settings: Vec<Entry>,
    /// Tabs that need the owner come first: an empty query lists them under QUICK OPEN, and a
    /// query breaks score ties by status (Wait, Error, Done, the rest).
    pub status_first: bool,
    /// F4: the effective shortcuts the COMMANDS hints show (`None`: the fixed table).
    pub keymap: Option<Arc<Keymap>>,
    /// Commands shown under another label than their list's (the state of a toggle:
    /// "Unmute tab" while the focused tab is muted).
    pub relabel: Vec<(Command, &'static str)>,
    /// The worktree picker (⌘K, G15): [`worktree_picker_rows`] instead of the sections.
    pub picker: bool,
}

impl Default for RowsOptions {
    /// Today's launcher.
    fn default() -> Self {
        RowsOptions {
            commands: LISTED,
            settings: Vec::new(),
            status_first: false,
            keymap: None,
            relabel: Vec::new(),
            picker: false,
        }
    }
}

/// The picker's mark on the current worktree (its hint column).
pub const CURRENT_MARK: &str = "✓";
/// The picker's last row.
pub const NEW_WORKTREE_LABEL: &str = "New worktree";

/// The worktree picker's rows (Rex's Change Session…, G15): each worktree (section
/// WORKTREES, the current one marked [`CURRENT_MARK`]) followed by its tabs (section TABS),
/// in `input`'s order; then New worktree (section COMMANDS, with its hint from `o.keymap`).
/// A query keeps the order and lists what matches (a tab by its label, its name or its
/// place); New worktree always stays, so a query nothing matches leaves it to Enter ("Filter
/// or create…"). Empty query: the current worktree scores 1 (Enter stays where you are).
pub fn worktree_picker_rows(query: &str, input: &Input, o: &RowsOptions) -> Vec<Row> {
    let query = query.trim();
    let hit = |e: &Entry| -> Option<i32> {
        if query.is_empty() {
            return Some(0);
        }
        let by_alias = (!e.alias.is_empty())
            .then(|| score_entry(query, &e.alias, &e.detail))
            .flatten();
        score_entry(query, &e.label, &e.detail).max(by_alias)
    };
    let mut out = Vec::new();
    for wt in &input.worktrees {
        let Target::Worktree(path) = &wt.target else {
            continue;
        };
        let current = input.current.as_ref() == Some(path);
        if let Some(score) = hit(wt) {
            let mut entry = wt.clone();
            if current {
                CURRENT_MARK.clone_into(&mut entry.hint);
            }
            out.push(Row {
                section: Section::Worktrees,
                score: score + i32::from(current && query.is_empty()),
                tool: None,
                entry,
            });
        }
        for tab in input
            .tabs
            .iter()
            .filter(|t| matches!(&t.target, Target::Tab { worktree, .. } if worktree == path))
        {
            if let Some(score) = hit(tab) {
                out.push(Row {
                    section: Section::Tabs,
                    score,
                    tool: None,
                    entry: tab.clone(),
                });
            }
        }
    }
    let new = command_entries_with(
        &[(Command::NewWorktree, NEW_WORKTREE_LABEL)],
        o.keymap.as_deref(),
    );
    out.extend(new.into_iter().map(|entry| Row {
        section: Section::Commands,
        // Under every match: Enter takes it only when nothing else is listed.
        score: i32::MIN / 4,
        tool: None,
        entry,
    }));
    out
}

/// Where a tab's state sorts when tabs needing the owner come first: Wait, Error, Done, then
/// the rest (`None`: it does not need the owner).
fn needs_you(state: Option<AgentState>) -> Option<u8> {
    match state? {
        AgentState::Wait => Some(0),
        AgentState::Error => Some(1),
        AgentState::Done => Some(2),
        AgentState::Run | AgentState::Idle | AgentState::Unknown => None,
    }
}

/// The rows for `query` in today's launcher: [`rows_with`] and [`RowsOptions::default`].
pub fn rows(query: &str, input: &Input) -> Vec<Row> {
    rows_with(query, input, &RowsOptions::default())
}

/// The rows for `query`. Empty: the quick-open list, then (`status_first`) up to
/// [`PER_SECTION`] tabs in state Wait, Error or Done, in that order. Otherwise each section's
/// best matches, best first (`status_first`: a tie goes to the tab needing the owner more), in
/// the order QUICK OPEN, TABS, WORKTREES, COMMANDS, SETTINGS.
pub fn rows_with(query: &str, input: &Input, o: &RowsOptions) -> Vec<Row> {
    if o.picker {
        return worktree_picker_rows(query, input, o);
    }
    let query = query.trim();
    let tool_of = |e: &Entry| match e.target {
        Target::Quick(Quick::Agent(t)) => Some(t),
        _ => None,
    };
    let rank = |e: &Entry| {
        if o.status_first {
            needs_you(e.state).unwrap_or(u8::MAX)
        } else {
            0
        }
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
        if o.status_first {
            let mut tabs: Vec<(u8, &Entry)> = input
                .tabs
                .iter()
                .filter_map(|e| Some((needs_you(e.state)?, e)))
                .collect();
            tabs.sort_by_key(|&(r, _)| r);
            out.extend(tabs.into_iter().take(PER_SECTION).map(|(_, e)| Row {
                section: Section::Tabs,
                tool: None,
                score: 0,
                entry: e.clone(),
            }));
        }
        return out;
    }
    let mut section = |s: Section, entries: Vec<Entry>, penalty: i32| {
        let mut hits: Vec<Row> = entries
            .into_iter()
            .filter_map(|e| {
                let theme = matches!(e.target, Target::Setting(SettingAction::Theme { .. }));
                let by_alias = (!e.alias.is_empty())
                    .then(|| score_entry(query, &e.alias, &e.detail))
                    .flatten();
                let score = score_entry(query, &e.label, &e.detail).max(by_alias)?
                    - penalty
                    - if theme { THEME_PENALTY } else { 0 };
                Some(Row {
                    section: s,
                    tool: tool_of(&e),
                    score,
                    entry: e,
                })
            })
            .collect();
        hits.sort_by_key(|r| (std::cmp::Reverse(r.score), rank(&r.entry)));
        out.extend(hits.into_iter().take(PER_SECTION));
    };
    section(Section::QuickOpen, quick_entries(input), QUICK_PENALTY);
    section(Section::Tabs, input.tabs.clone(), 0);
    section(Section::Worktrees, input.worktrees.clone(), 0);
    let mut commands = command_entries_with(o.commands, o.keymap.as_deref());
    for e in &mut commands {
        if let Some(&(_, label)) = o
            .relabel
            .iter()
            .find(|(c, _)| e.target == Target::Command(*c))
        {
            e.label = label.to_owned();
        }
    }
    section(Section::Commands, commands, 0);
    section(Section::Settings, o.settings.clone(), 0);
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
    /// The search query, or a prompt's text.
    query: String,
    /// The worktree picker (⌘K, G15) instead of the full launcher.
    picker: bool,
    /// Open as a text prompt (G6) instead of the search launcher.
    prompt: Option<Prompt>,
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
            picker: false,
            prompt: None,
            sel: 0,
            sub: None,
            anchor,
            ranked_for: String::new(),
            reveal: false,
            popup: Rect::NOTHING,
            sub_rect: Rect::NOTHING,
        }
    }

    /// The launcher as the worktree picker (⌘K, Rex's Change Session…, G15).
    pub fn picker(anchor: Rect) -> Self {
        Launcher {
            picker: true,
            ..Launcher::new(anchor)
        }
    }

    /// Open as the worktree picker.
    pub fn is_picker(&self) -> bool {
        self.picker
    }

    /// The launcher as a text prompt (G6), its text prefilled with `prompt.value`.
    pub fn with_prompt(anchor: Rect, prompt: Prompt) -> Self {
        let mut l = Launcher::new(anchor);
        l.query.clone_from(&prompt.value);
        l.ranked_for.clone_from(&prompt.value);
        l.prompt = Some(prompt);
        l
    }

    /// The prompt it shows, when open as one.
    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
    }

    /// What Enter answers in a prompt: its confirm and the text as typed (`None`: no prompt).
    pub fn answer(&self) -> Option<(Confirm, String)> {
        let p = self.prompt.as_ref()?;
        Some((p.confirm.clone(), self.query.clone()))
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
        if self.prompt.is_some() {
            // A prompt is one text field: only Esc (cancel) is the launcher's.
            return (k == LauncherKey::Escape).then_some(Outcome::Close);
        }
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
            alias: String::new(),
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
            current: None,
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
            Section::Settings => 4,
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

    // Full palette (P1).

    /// Today's `rows`, frozen before `rows_with` existed: the default options must equal it.
    fn rows_today(query: &str, input: &Input) -> Vec<Row> {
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

    #[test]
    fn rows_default_equals_today() {
        let o = RowsOptions::default();
        assert!(o.settings.is_empty() && !o.status_first);
        assert_eq!(o.commands, LISTED);
        let mut with_states = tools_input();
        with_states.tabs[0].state = Some(AgentState::Done);
        with_states.tabs[1].state = Some(AgentState::Wait);
        let queries = [
            "",
            " ",
            "x",
            "feature",
            "main",
            "split group",
            "settings",
            "terminal text",
            "qqqqzzzz",
            "claude",
            "c",
            "new",
            "app",
            "codex",
            "undo",
            "pane header",
        ];
        for input in [input(), tools_input(), with_states] {
            for q in queries {
                assert_eq!(rows_with(q, &input, &o), rows_today(q, &input), "{q:?}");
                assert_eq!(rows(q, &input), rows_today(q, &input), "{q:?}");
            }
        }
        // Every test above runs through `rows`, which is `rows_with` with the defaults; no
        // GPUI-only command, setting or status-first tab shows.
        for q in ["undo close", "activity", "prompt", "navigate", "toggle"] {
            assert!(rows(q, &input()).iter().all(|r| !matches!(
                r.entry.target,
                Target::Setting(_)
            ) && !matches!(
                r.entry.target,
                Target::Command(c) if crate::commands::GPUI_ONLY.contains(&c)
            )));
        }
    }

    fn tab(pane: u64, label: &str, state: Option<AgentState>) -> Entry {
        Entry {
            state,
            alias: String::new(),
            ..entry(
                Target::Tab {
                    worktree: "/r/app".into(),
                    pane: PaneId(pane),
                },
                label,
                "app:main",
            )
        }
    }

    fn status_input() -> Input {
        Input {
            tabs: vec![
                tab(1, "agent", Some(AgentState::Done)),
                tab(2, "agent", Some(AgentState::Run)),
                tab(3, "agent", Some(AgentState::Error)),
                tab(4, "agent", None),
                tab(5, "agent", Some(AgentState::Wait)),
                tab(6, "agent", Some(AgentState::Idle)),
            ],
            worktrees: Vec::new(),
            tools: Vec::new(),
            current: None,
        }
    }

    fn panes(rows: &[Row]) -> Vec<u64> {
        rows.iter()
            .filter_map(|r| match r.entry.target {
                Target::Tab { pane, .. } => Some(pane.0),
                _ => None,
            })
            .collect()
    }

    fn palette() -> RowsOptions {
        RowsOptions {
            commands: crate::commands::PALETTE,
            settings: crate::prefs::actions::setting_entries(&Default::default()),
            status_first: true,
            keymap: None,
            relabel: Vec::new(),
            picker: false,
        }
    }

    /// F4: the palette shows each command's effective chord; without a keymap, the table's.
    #[test]
    fn palette_hints_follow_the_keymap() {
        let km = Keymap::from_json(
            r#"[{ "command": "split_right", "keys": "cmd-shift-y" },
                { "command": "toggle_sidebar", "keys": null }]"#,
        );
        let hint_of = |o: &RowsOptions, label: &str| {
            rows_with(label, &Input::default(), o)
                .into_iter()
                .find(|r| r.entry.label == label)
                .map(|r| r.entry.hint)
                .unwrap()
        };
        let with = RowsOptions {
            keymap: Some(Arc::new(km)),
            ..palette()
        };
        let p = Platform::CURRENT;
        let (right, sidebar) = (Command::SplitRight, Command::ToggleSidebar);
        // The keymap is the macOS table: a changed chord reads as macOS shows it.
        assert_eq!(hint_of(&with, "Split pane right"), "⇧⌘Y");
        assert_eq!(hint_of(&with, "Show or hide sidebar"), "");
        assert_eq!(
            hint_of(&with, "Split pane down"),
            hint(p, Command::SplitDown)
        );
        assert_eq!(hint_of(&palette(), "Split pane right"), hint(p, right));
        assert_eq!(
            hint_of(&palette(), "Show or hide sidebar"),
            hint(p, sidebar)
        );
        assert_eq!(hint_of(&with, "Reload keybindings"), "");
    }

    /// E2: a toggle's palette row can say its state (found under the new label).
    #[test]
    fn relabel_replaces_a_commands_label() {
        let mute = |r: &[Row]| -> Vec<String> {
            r.iter()
                .filter(|r| r.entry.target == Target::Command(Command::MuteTab))
                .map(|r| r.entry.label.clone())
                .collect()
        };
        assert_eq!(mute(&rows_with("mute", &input(), &palette())), ["Mute tab"]);
        let o = RowsOptions {
            relabel: vec![(Command::MuteTab, crate::commands::UNMUTE_TAB)],
            ..palette()
        };
        assert_eq!(mute(&rows_with("unmute", &input(), &o)), ["Unmute tab"]);
    }

    #[test]
    fn empty_query_lists_needs_you_tabs_first() {
        let r = rows_with("", &status_input(), &palette());
        assert_eq!(r[0].entry.target, Target::Quick(Quick::Terminal));
        assert_eq!(r[0].section, Section::QuickOpen);
        // Wait, then Error, then Done; running, idle and plain tabs are not listed.
        assert_eq!(panes(&r), [5, 3, 1]);
        assert!(r[1..].iter().all(|r| r.section == Section::Tabs));
        assert_eq!(best(&r), 0, "Enter still opens a terminal");
        // At most PER_SECTION, the most urgent kept.
        let many = Input {
            tabs: (0..10)
                .map(|i| {
                    let s = if i < 3 {
                        AgentState::Done
                    } else {
                        AgentState::Wait
                    };
                    tab(i, "agent", Some(s))
                })
                .collect(),
            ..Input::default()
        };
        let r = rows_with("", &many, &palette());
        assert_eq!(panes(&r), [3, 4, 5, 6, 7, 8]);
        // Without status_first, the empty query is today's.
        let o = RowsOptions {
            status_first: false,
            ..palette()
        };
        assert!(panes(&rows_with("", &status_input(), &o)).is_empty());
    }

    #[test]
    fn ties_break_by_status() {
        // Six tabs with the same label: equal scores.
        let r = rows_with("agent", &status_input(), &palette());
        assert_eq!(panes(&r), [5, 3, 1, 2, 4, 6]);
        assert_eq!(r[best(&r)].entry.target, r[0].entry.target);
        // A better match still wins over a needing tab.
        let mut input = status_input();
        input.tabs[1].label = "agent-x".to_owned();
        input.tabs[3].label = "agents".to_owned();
        input.tabs[0].label = "the agent".to_owned();
        let r = rows_with("agent", &input, &palette());
        let order = panes(&r);
        assert_eq!(
            &order[..3],
            [5, 3, 6],
            "equal labels: Wait, Error, then the rest"
        );
        // Off: ties keep the input order.
        let o = RowsOptions {
            status_first: false,
            ..palette()
        };
        assert_eq!(
            panes(&rows_with("agent", &status_input(), &o)),
            [1, 2, 3, 4, 5, 6]
        );
    }

    #[test]
    fn palette_lists_gpui_only_commands() {
        let o = palette();
        for &c in crate::commands::GPUI_ONLY {
            let label = crate::commands::PALETTE
                .iter()
                .find(|(p, _)| *p == c)
                .map(|(_, l)| *l)
                .unwrap();
            let r = rows_with(label, &input(), &o);
            assert!(
                r.iter().any(|r| r.section == Section::Commands
                    && r.entry.target == Target::Command(c)),
                "{c:?} ({label})"
            );
        }
        assert_eq!(
            command_entries_of(crate::commands::PALETTE).len(),
            crate::commands::PALETTE.len()
        );
    }

    #[test]
    fn settings_section_comes_last() {
        assert_eq!(Section::Settings.title(), "SETTINGS");
        let r = rows_with("pane header", &input(), &palette());
        let settings: Vec<&str> = r
            .iter()
            .filter(|r| r.section == Section::Settings)
            .map(|r| r.entry.label.as_str())
            .collect();
        assert!(settings.contains(&"Pane header: On hover"), "{settings:?}");
        let last_other = r.iter().rposition(|r| r.section != Section::Settings);
        let first_setting = r.iter().position(|r| r.section == Section::Settings);
        assert!(last_other < first_setting);
        // Toggle rows are found by the setting's name.
        let r = rows_with("status on tabs", &input(), &palette());
        assert!(r.iter().any(|r| r.entry.label == "Toggle status on tabs"));
    }

    fn rename_prompt() -> Prompt {
        Prompt {
            title: "Rename tab".into(),
            value: "auth".into(),
            placeholder: "zsh".into(),
            confirm: Confirm::RenameTab {
                worktree: "/r/app".into(),
                panes: vec![PaneId(1)],
            },
        }
    }

    /// G6: a prompt is one text field: prefilled, no rows, Enter answers with the text, Esc
    /// closes, the list keys do nothing.
    #[test]
    fn prompt_mode_answers_with_the_text() {
        let mut l = Launcher::with_prompt(Rect::NOTHING, rename_prompt());
        assert_eq!(l.query(), "auth", "prefilled");
        assert_eq!(l.prompt(), Some(&rename_prompt()));
        assert_eq!(
            l.answer(),
            Some((rename_prompt().confirm, "auth".to_owned()))
        );
        l.set_query("tests");
        assert_eq!(l.answer().unwrap().1, "tests");
        l.set_query("");
        assert_eq!(
            l.answer().unwrap().1,
            "",
            "an empty answer is an answer (it clears)"
        );
        for k in [
            LauncherKey::Up,
            LauncherKey::Down,
            LauncherKey::Tab,
            LauncherKey::Left,
            LauncherKey::Right,
        ] {
            assert_eq!(l.key(k, true, &[], &Input::default()), None, "{k:?}");
            assert!(!l.submenu_open());
        }
        assert_eq!(
            l.key(LauncherKey::Escape, true, &[], &Input::default()),
            Some(Outcome::Close)
        );
        // The search launcher is no prompt and has no answer.
        let l = Launcher::new(Rect::NOTHING);
        assert_eq!(l.prompt(), None);
        assert_eq!(l.answer(), None);
    }
}

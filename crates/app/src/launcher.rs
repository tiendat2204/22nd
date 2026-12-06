//! The quick-open launcher (Orca's `+` menu and Cmd+K in one): a square popup hung under a
//! group's `+` button. One search field filters, across every worktree, the open tabs, the
//! worktrees and the app commands; above them sits the quick-open list (Terminal, and Claude /
//! Codex when installed) whose `›` opens a submenu to pick the account to run with.
//!
//! This module is the model (the fuzzy scorer, the rows) and the drawing. What a pick does is
//! the view's business: [`Launcher::ui`] only reports [`Outcome`]s.

use std::path::PathBuf;

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Event, Id, Key, Modifiers, Order, Rect, Sense, Shape, Ui,
    UiBuilder,
};
use twenty2nd_accounts::{Selection, Tool};
use twenty2nd_ui::badge::{badge, badge_width, AgentState as BadgeAgent, BadgeKind};
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::{hline, vline};
use twenty2nd_ui::tokens::FONT_CAP_TRACKING;
use twenty2nd_ui::widgets;

use crate::accounts_view::{picker_rows, selected_label, ToolState};
use crate::draw;
use crate::panes::PaneId;
use crate::shortcuts::{hint, Command, Platform, LISTED};
use crate::theme::t;

/// Popup width.
pub const WIDTH: f32 = 400.0;
/// Submenu width.
const SUB_WIDTH: f32 = 248.0;
const PAD: f32 = 12.0;
const ROW_H: f32 = 26.0;
const HEAD_H: f32 = 24.0;
/// The list scrolls past this height.
const LIST_MAX_H: f32 = 312.0;
/// Rows per section while searching.
const PER_SECTION: usize = 6;
/// Quick-open rows rank a little under an open tab or worktree of the same name, so typing
/// `claude` jumps to the open Claude tab rather than starting another.
const QUICK_PENALTY: i32 = 4;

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
    fn title(self) -> &'static str {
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
    pub state: Option<BadgeAgent>,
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
fn quick_entries(input: &Input) -> Vec<Entry> {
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

fn pick_of(row: &Row) -> Pick {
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

    #[cfg(test)]
    pub fn query(&self) -> &str {
        &self.query
    }

    #[cfg(test)]
    pub fn selected(&self) -> usize {
        self.sel
    }

    #[cfg(test)]
    #[cfg_attr(
        windows,
        allow(dead_code, reason = "used by the Unix-only account tests")
    )]
    pub fn submenu_open(&self) -> bool {
        self.sub.is_some()
    }

    fn field_id() -> Id {
        Id::unique("22nd-launcher-field-id")
    }

    /// The caret sits after the last character (so `→` opens the submenu instead of moving it).
    fn caret_at_end(&self, ctx: &egui::Context) -> bool {
        let Some(id) = ctx.data(|d| d.get_temp::<Id>(Self::field_id())) else {
            return true;
        };
        egui::TextEdit::load_state(ctx, id)
            .and_then(|s| s.cursor.char_range())
            .is_none_or(|r| r.primary.index.0 >= self.query.chars().count())
    }

    fn open_sub(&mut self, row: usize, rows: &[Row], input: &Input) {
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

    /// Keys, before the field sees them (it would move its caret on the arrows and give up
    /// its focus on Enter).
    fn keys(&mut self, ctx: &egui::Context, rows: &[Row], input: &Input) -> Option<Outcome> {
        let take = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if take(Key::Escape) {
            return Some(Outcome::Close);
        }
        take(Key::Tab);
        let (down, up) = (take(Key::ArrowDown), take(Key::ArrowUp));
        let step = |at: usize, len: usize| -> usize {
            if len == 0 {
                0
            } else if down {
                (at + 1) % len
            } else if up {
                (at + len - 1) % len
            } else {
                at
            }
        };
        if let Some(sub) = self.sub {
            let n = input
                .tools
                .iter()
                .find(|s| s.tool == sub.tool)
                .map_or(0, |s| picker_rows(s).len());
            if down || up {
                self.sub = Some(Sub {
                    sel: step(sub.sel, n),
                    ..sub
                });
            }
            if take(Key::ArrowLeft) {
                self.sub = None;
            }
            take(Key::ArrowRight);
            return None;
        }
        if down || up {
            self.sel = step(self.sel, rows.len());
            self.reveal = true;
        }
        let opens = rows.get(self.sel).is_some_and(|r| r.tool.is_some());
        if opens && self.caret_at_end(ctx) && take(Key::ArrowRight) {
            self.open_sub(self.sel, rows, input);
        }
        None
    }

    /// Draw the launcher and run its keys. `Some` when a row was picked or it should close.
    pub fn ui(&mut self, ctx: &egui::Context, input: &Input) -> Option<Outcome> {
        let mut rows = rows(&self.query, input);
        if let Some(out) = self.keys(ctx, &rows, input) {
            return Some(out);
        }
        let screen = ctx.content_rect();
        let width = WIDTH.min(screen.width() - 16.0);
        let x = self
            .anchor
            .min
            .x
            .min(screen.max.x - width - 8.0)
            .max(screen.min.x + 8.0);
        let pos = pos2(x, self.anchor.max.y + 2.0);
        let list_h = LIST_MAX_H.min((screen.max.y - pos.y - 110.0).max(ROW_H * 3.0));

        let mut changed = false;
        let mut clicked: Option<usize> = None;
        let mut chevron: Option<usize> = None;
        let mut hovered: Option<usize> = None;
        let mut enter: Option<Pick> = None;
        let mut row_rects: Vec<Rect> = Vec::new();
        let moved = ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO);

        let area = egui::Area::new(Id::unique("22nd-launcher"))
            .order(Order::Foreground)
            .fixed_pos(pos)
            .constrain(true)
            .show(ctx, |ui| {
                ui.set_width(width);
                let back = ui.painter().add(Shape::Noop);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui.add_space(PAD);
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    ui.vertical(|ui| {
                        ui.spacing_mut().text_edit_width = width - 2.0 * PAD;
                        let r =
                            widgets::field(ui, &mut self.query, "Search tabs, worktrees, commands");
                        ui.ctx().data_mut(|d| d.insert_temp(Self::field_id(), r.id));
                        // Typing never leaves the field while the launcher is open.
                        if !r.has_focus() && ui.input(|i| i.focused) {
                            r.request_focus();
                        }
                        changed = r.changed();
                    });
                });
                ui.add_space(PAD - 2.0);
                let rule_y = ui.cursor().min.y;
                ui.add_space(1.0);
                if changed {
                    rows = self::rows(&self.query, input);
                }
                if self.ranked_for != self.query {
                    self.ranked_for = self.query.clone();
                    self.sel = best(&rows);
                    self.sub = None;
                    self.reveal = true;
                }
                self.sel = self.sel.min(rows.len().saturating_sub(1));
                // Enter acts on what is listed now: the same frame's typing is already in
                // the query and the rows are ranked for it.
                if ui
                    .ctx()
                    .input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
                {
                    enter = match self.sub {
                        Some(sub) => self.sub_choice(sub, input),
                        None => rows.get(self.sel).map(pick_of),
                    };
                }
                egui::ScrollArea::vertical()
                    .max_height(list_h)
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let mut last = None;
                        for (i, row) in rows.iter().enumerate() {
                            if last != Some(row.section) {
                                last = Some(row.section);
                                header(ui, row.section, width);
                            }
                            let active = self.sel == i || self.sub.is_some_and(|s| s.row == i);
                            let (rect, hit) = row_ui(ui, row, width, active);
                            row_rects.push(rect);
                            if self.reveal && self.sel == i && self.sub.is_none() {
                                ui.scroll_to_rect(rect, None);
                            }
                            if hit.hovered() && moved {
                                hovered = Some(i);
                            }
                            if hit.clicked() {
                                // A click on the `›` opens the submenu; elsewhere it runs.
                                let on_chevron = row.tool.is_some()
                                    && hit
                                        .interact_pointer_pos()
                                        .is_some_and(|p| p.x > rect.max.x - 36.0);
                                if on_chevron {
                                    chevron = Some(i);
                                } else {
                                    clicked = Some(i);
                                }
                            }
                        }
                        if rows.is_empty() {
                            let (r, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
                            ui.painter().text(
                                pos2(r.min.x + PAD, r.center().y),
                                Align2::LEFT_CENTER,
                                "No match",
                                fonts::body(),
                                t().faint,
                            );
                        }
                    });
                let foot_y = ui.cursor().min.y;
                footer(ui, width, self.sub.is_some());
                let rect = Rect::from_min_max(
                    pos2(ui.min_rect().min.x, ui.min_rect().min.y),
                    pos2(ui.min_rect().min.x + width, ui.cursor().min.y),
                );
                ui.painter()
                    .set(back, Shape::rect_filled(rect, 0.0, t().card));
                let p = ui.painter();
                hline(p, rule_y, rect.x_range(), t().rule);
                hline(p, foot_y, rect.x_range(), t().rule);
                hline(p, rect.min.y, rect.x_range(), t().rule);
                hline(p, rect.max.y - 0.5, rect.x_range(), t().rule);
                vline(p, rect.min.x, rect.y_range(), t().rule);
                vline(p, rect.max.x - 0.5, rect.y_range(), t().rule);
                rect
            });
        self.popup = area.inner;
        self.reveal = false;
        if let Some(pick) = enter {
            return Some(Outcome::Pick(pick));
        }

        // Pointer: hover follows the mouse (and opens an agent row's submenu), `›` opens it.
        if let Some(i) = hovered {
            self.sel = i;
            match rows.get(i).and_then(|r| r.tool) {
                Some(_) => {
                    if self.sub.is_none_or(|s| s.row != i) {
                        self.open_sub(i, &rows, input);
                    }
                }
                None => {
                    let inside = ctx
                        .input(|i| i.pointer.latest_pos())
                        .is_some_and(|p| self.sub_rect.contains(p));
                    if !inside {
                        self.sub = None;
                    }
                }
            }
        }
        if let Some(i) = chevron {
            self.sel = i;
            self.open_sub(i, &rows, input);
        }
        if let Some(i) = clicked {
            return rows.get(i).map(|r| Outcome::Pick(pick_of(r)));
        }
        if let Some(out) = self.sub_ui(ctx, input, &row_rects, pos.y) {
            return Some(out);
        }
        // Outside click or the window losing focus closes it; a press on the `+` is its own
        // toggle (the button decides).
        let outside = ctx.input(|i| {
            i.events.iter().any(|e| match e {
                Event::PointerButton {
                    pos, pressed: true, ..
                } => {
                    !self.popup.contains(*pos)
                        && !self.sub_rect.contains(*pos)
                        && !self.anchor.contains(*pos)
                }
                Event::WindowFocused(false) => true,
                _ => false,
            })
        });
        outside.then_some(Outcome::Close)
    }

    /// The account submenu, beside the popup at its row's height.
    fn sub_ui(
        &mut self,
        ctx: &egui::Context,
        input: &Input,
        row_rects: &[Rect],
        fallback_y: f32,
    ) -> Option<Outcome> {
        let Some(sub) = self.sub else {
            self.sub_rect = Rect::NOTHING;
            return None;
        };
        let state = input.tools.iter().find(|s| s.tool == sub.tool)?;
        let choices = picker_rows(state);
        let screen = ctx.content_rect();
        let y = row_rects.get(sub.row).map_or(fallback_y, |r| r.min.y - 1.0);
        let right = self.popup.max.x + 2.0;
        let x = if right + SUB_WIDTH <= screen.max.x - 4.0 {
            right
        } else {
            (self.popup.min.x - 2.0 - SUB_WIDTH).max(screen.min.x + 4.0)
        };
        let y = y
            .min(screen.max.y - (HEAD_H + ROW_H * choices.len() as f32) - 4.0)
            .max(screen.min.y + 4.0);
        let mut picked: Option<usize> = None;
        let mut hovered: Option<usize> = None;
        let moved = ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        let tool_name = match sub.tool {
            Tool::Claude => "CLAUDE ACCOUNT",
            Tool::Codex => "CODEX ACCOUNT",
        };
        let area = egui::Area::new(Id::unique("22nd-launcher-sub"))
            .order(Order::Foreground)
            .fixed_pos(pos2(x, y))
            .constrain(true)
            .show(ctx, |ui| {
                ui.set_width(SUB_WIDTH);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let back = ui.painter().add(Shape::Noop);
                caption(ui, tool_name, SUB_WIDTH);
                for (i, choice) in choices.iter().enumerate() {
                    let (rect, hit) =
                        ui.allocate_exact_size(vec2(SUB_WIDTH, ROW_H), Sense::click());
                    hit.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, choice.text.as_str())
                    });
                    let active = sub.sel == i || hit.hovered();
                    paint_row_bg(ui, rect, active);
                    let mid = rect.center().y;
                    if choice.selected {
                        ui.painter().text(
                            pos2(rect.min.x + PAD, mid),
                            Align2::LEFT_CENTER,
                            Icon::Check.to_string(),
                            fonts::icon(13.0),
                            t().fg,
                        );
                    }
                    let label_x = rect.min.x + PAD + 22.0;
                    let detail = draw::fit_width(
                        ui.painter(),
                        &choice.detail,
                        fonts::body(),
                        SUB_WIDTH * 0.4,
                    );
                    let detail_w = draw::width(ui.painter(), &detail, fonts::body());
                    ui.painter().text(
                        pos2(rect.max.x - PAD, mid),
                        Align2::RIGHT_CENTER,
                        &detail,
                        fonts::body(),
                        twenty2nd_ui::color::c32(choice.detail_color),
                    );
                    let name = draw::fit_width(
                        ui.painter(),
                        &choice.text,
                        fonts::body(),
                        rect.max.x - PAD - detail_w - 10.0 - label_x,
                    );
                    ui.painter().text(
                        pos2(label_x, mid),
                        Align2::LEFT_CENTER,
                        name,
                        fonts::body(),
                        t().fg,
                    );
                    if hit.hovered() && moved {
                        hovered = Some(i);
                    }
                    if hit.clicked() {
                        picked = Some(i);
                    }
                }
                let rect = ui.min_rect();
                ui.painter()
                    .set(back, Shape::rect_filled(rect, 0.0, t().card));
                let p = ui.painter();
                hline(p, rect.min.y, rect.x_range(), t().rule);
                hline(p, rect.max.y - 0.5, rect.x_range(), t().rule);
                vline(p, rect.min.x, rect.y_range(), t().rule);
                vline(p, rect.max.x - 0.5, rect.y_range(), t().rule);
                rect
            });
        self.sub_rect = area.inner;
        if let Some(i) = hovered {
            self.sub = Some(Sub { sel: i, ..sub });
        }
        if let Some(i) = picked {
            return self
                .sub_choice(Sub { sel: i, ..sub }, input)
                .map(Outcome::Pick);
        }
        None
    }
}

fn caption(ui: &mut Ui, text: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEAD_H), Sense::hover());
    let galley = ui.painter().layout_job(fonts::tracked(
        &fonts::cap_text(text),
        fonts::cap(),
        t().dim,
        FONT_CAP_TRACKING,
    ));
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter()
        .galley(pos2(rect.min.x + PAD, y), galley, t().dim);
}

fn header(ui: &mut Ui, section: Section, width: f32) {
    caption(ui, section.title(), width);
}

fn paint_row_bg(ui: &Ui, rect: Rect, active: bool) {
    if active {
        ui.painter().rect_filled(rect, 0.0, t().selection);
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, vec2(2.0, rect.height())),
            0.0,
            t().fg,
        );
    }
}

/// One list row; returns its rect and its hit.
fn row_ui(ui: &mut Ui, row: &Row, width: f32, active: bool) -> (Rect, egui::Response) {
    let (rect, hit) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
    hit.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, row.entry.label.as_str())
    });
    if hit.hovered() && !active {
        ui.painter().rect_filled(rect, 0.0, t().surface);
    }
    paint_row_bg(ui, rect, active);
    let mid = rect.center().y;
    let painter = ui.painter().clone();
    painter.text(
        pos2(rect.min.x + PAD, mid),
        Align2::LEFT_CENTER,
        row.entry.icon.to_string(),
        fonts::icon(13.0),
        if active { t().fg } else { t().dim },
    );
    let label_x = rect.min.x + PAD + 24.0;
    let mut right = rect.max.x - PAD;
    if row.tool.is_some() {
        painter.text(
            pos2(right, mid),
            Align2::RIGHT_CENTER,
            Icon::ChevronRight.to_string(),
            fonts::icon(13.0),
            if active { t().fg } else { t().dim },
        );
        right -= 13.0 + 8.0;
    }
    if !row.entry.hint.is_empty() {
        let w = draw::width(&painter, &row.entry.hint, fonts::body());
        painter.text(
            pos2(right, mid),
            Align2::RIGHT_CENTER,
            &row.entry.hint,
            fonts::body(),
            t().faint,
        );
        right -= w + 10.0;
    }
    if let Some(state) = row.entry.state {
        let kind = BadgeKind::Agent(state);
        let w = badge_width(&painter, &kind);
        let at = Rect::from_min_size(pos2(right - w, mid - 9.0), vec2(w, 18.0));
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(at)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        badge(&mut child, kind);
        right -= w + 10.0;
    }
    if !row.entry.detail.is_empty() {
        let text = draw::fit_width(
            &painter,
            &row.entry.detail,
            fonts::body(),
            (right - label_x) * 0.45,
        );
        let w = draw::width(&painter, &text, fonts::body());
        painter.text(
            pos2(right, mid),
            Align2::RIGHT_CENTER,
            &text,
            fonts::body(),
            t().faint,
        );
        right -= w + 12.0;
    }
    let label = draw::fit_width(&painter, &row.entry.label, fonts::body(), right - label_x);
    painter.text(
        pos2(label_x, mid),
        Align2::LEFT_CENTER,
        label,
        fonts::body(),
        t().fg,
    );
    (rect, hit)
}

/// The key hints under the list.
fn footer(ui: &mut Ui, width: f32, submenu: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let text = if submenu {
        "↑↓ move   ↵ run with account   ← back   esc close"
    } else {
        "↑↓ move   ↵ open   → account   esc close"
    };
    let font = fonts::cap();
    let text = draw::fit_width(ui.painter(), text, font.clone(), width - 2.0 * PAD);
    ui.painter().text(
        pos2(rect.min.x + PAD, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        font,
        t().faint,
    );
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
}

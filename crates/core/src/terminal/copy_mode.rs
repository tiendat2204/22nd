//! Copy mode (F3, Rex's Copy Mode): a keyboard cursor over a terminal's screen and scrollback
//! with vim motions, a character or line selection, and a yank to the clipboard. Engine-neutral:
//! it sees a session only through what both engines give a frontend, the viewport [`Screen`]
//! and the rows-scrolled count (`Backend::scrolled_rows`, BR1), and moves the viewport only
//! through `Backend::scroll` / `Backend::scroll_to` ([`ViewScroll`]).
//!
//! Coordinates: the cursor and the selection live on absolute lines. With the count at `c` and
//! the screen scrolled back `d` rows, viewport row `r` is line `c + r - d`; a line keeps its
//! number while output pushes rows into history (BR1: live-relative lines are `L - (c' - c)`),
//! so the cursor stays on its text. Without a count (a backend that has none) `c` stays 0 and
//! the cursor moves with the screen.
//!
//! The frontend feeds every frame it draws to [`CopyMode::observe`] and every key to
//! [`CopyMode::key`], and does what the [`CopyOut`] asks: scroll the viewport, put the yank on
//! the clipboard, open the find bar, leave copy mode. Keys never reach the session.
//!
//! The scrollback's top is not known up front: a move above the rows seen so far is
//! provisional. It asks the viewport to scroll there; the next key starts from the topmost row
//! actually seen, so the cursor never rests on a line that does not exist. A yank whose
//! selection covers rows never shown (`g` then `G`) scrolls through them first, and gives up
//! after [`COLLECT_TIMEOUT`] without a new row (they read as empty lines).

use std::collections::BTreeMap;

use twenty2nd_term::{Cell, Screen, Size};

use super::selection::{lines_text, Point, Pos};

/// A yank waiting for rows it has not seen gives up after this long without a new one.
pub const COLLECT_TIMEOUT: f64 = 1.0;
/// While a yank waits for rows, frames come at least this often (seconds).
pub const COLLECT_RETRY: f64 = 0.1;
/// How far a move to the top of the scrollback asks the viewport to go: past any history, and
/// still far from `i32`'s ends.
const FAR: i64 = 1 << 30;

/// A key copy mode understands (any other is swallowed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyKey {
    /// A typed character (`G` and `$` as typed, Shift applied).
    Char(char),
    /// Control and a letter (`Ctrl('u')`).
    Ctrl(char),
    Escape,
    Enter,
    Left,
    Right,
    Up,
    Down,
}

/// A viewport move copy mode asks of the backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewScroll {
    /// `Backend::scroll`: rows up (positive) or down.
    By(i32),
    /// `Backend::scroll_to(line, history)`: show `line`, live-relative when the count was
    /// `history` (centred when it was not shown).
    To { line: i32, history: u32 },
}

/// What a frame or a key asks of the frontend.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CopyOut {
    /// Leave copy mode (after the rest).
    pub exit: bool,
    /// Put this on the clipboard.
    pub yank: Option<String>,
    /// Open the find bar with its field focused (`/`, `?`).
    pub find: bool,
    pub scroll: Option<ViewScroll>,
    /// Draw another frame after this many seconds even if nothing changes.
    pub repaint_after: Option<f64>,
}

/// One frame of the session, as the frontend draws it.
#[derive(Debug, Clone, Copy)]
pub struct CopyFrame<'a> {
    pub screen: &'a Screen,
    /// `Backend::scrolled_rows`, taken with `screen` (`None`: unknown).
    pub scrolled: Option<u32>,
    /// The session's process has ended.
    pub ended: bool,
    /// The frontend's monotonic seconds.
    pub now: f64,
}

/// What `v` / `V` select.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectMode {
    /// Characters, in reading order.
    Char,
    /// Whole lines.
    Line,
}

/// A row as last seen: its cells (trailing blanks dropped unless it soft-wraps) and whether
/// it soft-wraps into the next one.
#[derive(Debug, Clone)]
struct Row {
    cells: Vec<Cell>,
    wrapped: bool,
}

/// The viewport of the last frame.
#[derive(Debug, Clone, Copy)]
struct View {
    size: Size,
    alt: bool,
    /// Rows scrolled into history, unwrapped from the backend's `u32` (0 without a count).
    count: i64,
    scrolled: Option<u32>,
    offset: i64,
}

impl View {
    fn rows(&self) -> i64 {
        i64::from(self.size.rows)
    }

    /// The line on row 0.
    fn top(&self) -> i64 {
        self.count - self.offset
    }

    /// The live screen's last line: nothing lies below it.
    fn bottom(&self) -> i64 {
        self.count + self.rows() - 1
    }

    fn shows(&self, line: i64) -> bool {
        (self.top()..self.top() + self.rows()).contains(&line)
    }

    /// The scroll that brings `line` into view.
    fn scroll_to(&self, line: i64) -> ViewScroll {
        match self.scrolled {
            Some(history) => ViewScroll::To {
                line: (line - self.count).clamp(-FAR, FAR) as i32,
                history,
            },
            None => {
                let by = if line < self.top() {
                    self.top() - line
                } else {
                    -(line - (self.top() + self.rows() - 1)).max(0)
                };
                ViewScroll::By(by.clamp(-FAR, FAR) as i32)
            }
        }
    }
}

/// A yank waiting for rows.
#[derive(Debug, Clone, Copy)]
struct Collect {
    deadline: f64,
    have: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Blank,
    Word,
    Punct,
}

/// One pane's copy mode (`TerminalState::copy`).
#[derive(Debug, Clone, Default)]
pub struct CopyMode {
    /// `None` until the first frame.
    view: Option<View>,
    /// `(col, line)`; the line may be provisional (above `seen_top`).
    cursor: Pos,
    /// The column `j` / `k` aim for (`u16::MAX`: each line's end, after `$`).
    want: u16,
    select: Option<(SelectMode, Pos)>,
    rows: BTreeMap<i64, Row>,
    /// The topmost line any frame showed: lines above it may not exist.
    seen_top: i64,
    /// The line last asked to be scrolled into view (asked once).
    asked: Option<i64>,
    /// The user moved the viewport (the wheel): it is not pulled back to the cursor.
    user_view: bool,
    collect: Option<Collect>,
    now: f64,
}

fn blank_cell(c: &Cell) -> bool {
    c.ch == ' ' && c.zerowidth.is_empty() && !c.wide_spacer
}

impl CopyMode {
    /// Copy mode before its first frame: the cursor starts at the terminal cursor then.
    pub fn new() -> Self {
        Self::default()
    }

    /// Take the frame the frontend draws: on the first one, start at the terminal cursor;
    /// then follow output and scrolling, keep the cursor in view, and finish a waiting yank.
    /// A resize, a switch between the primary and alternate screens, or the session's end
    /// leaves copy mode.
    pub fn observe(&mut self, f: CopyFrame) -> CopyOut {
        let s = f.screen;
        self.now = f.now;
        let mut out = CopyOut::default();
        if f.ended {
            out.exit = true;
            return out;
        }
        let view = match self.view {
            None => {
                let view = View {
                    size: s.size,
                    alt: s.alt_screen,
                    count: f.scrolled.map_or(0, i64::from),
                    scrolled: f.scrolled,
                    offset: s.display_offset as i64,
                };
                self.view = Some(view);
                self.seen_top = view.top();
                self.remember(s, view);
                let cols = s.size.cols.max(1);
                let (col, row) = s.cursor;
                self.cursor = (col.min(cols - 1), view.top() + i64::from(row));
                self.cursor.0 = self.snap(self.cursor);
                self.want = self.cursor.0;
                return out;
            }
            Some(prev) => {
                if s.size != prev.size || s.alt_screen != prev.alt {
                    out.exit = true;
                    return out;
                }
                let mut count = prev.count;
                if let (Some(a), Some(b)) = (prev.scrolled, f.scrolled) {
                    count += i64::from(b.wrapping_sub(a) as i32);
                }
                View {
                    count,
                    scrolled: f.scrolled.or(prev.scrolled),
                    offset: s.display_offset as i64,
                    ..prev
                }
            }
        };
        self.view = Some(view);
        self.seen_top = self.seen_top.min(view.top());
        self.remember(s, view);
        if let Some(c) = self.collect {
            return self.collect_step(c, view);
        }
        let line = self.shown_line(view);
        if view.shows(line) {
            self.asked = None;
        } else if !self.user_view && self.asked != Some(line) {
            self.asked = Some(line);
            out.scroll = Some(view.scroll_to(line));
        }
        out
    }

    /// One key. Keys before the first frame only leave.
    pub fn key(&mut self, k: CopyKey) -> CopyOut {
        use CopyKey::{Char, Ctrl};
        let mut out = CopyOut::default();
        let leave = matches!(k, CopyKey::Escape | Char('q') | Ctrl('c'));
        let Some(view) = self.view else {
            out.exit = leave;
            return out;
        };
        if leave {
            out.exit = true;
            return out;
        }
        if self.collect.is_some() {
            return out;
        }
        // Start from what is shown: a provisional line above the scrollback snaps back, and
        // after the wheel the cursor comes to the nearest row in view.
        let mut line = self.shown_line(view);
        if std::mem::take(&mut self.user_view) {
            line = line.clamp(view.top(), view.top() + view.rows() - 1);
        }
        self.cursor.1 = line;
        let cols = view.size.cols.max(1);
        let half = (view.rows() / 2).max(1);
        let (col, line) = self.cursor;
        match k {
            Char('/') | Char('?') => {
                out.find = true;
                out.exit = true;
                return out;
            }
            Char('y') | CopyKey::Enter => return self.yank(view),
            Char('v') => {
                self.select = match self.select {
                    Some((SelectMode::Char, _)) => None,
                    Some((SelectMode::Line, a)) => Some((SelectMode::Char, a)),
                    None => Some((SelectMode::Char, self.cursor)),
                };
                return out;
            }
            Char('V') => {
                self.select = match self.select {
                    Some((SelectMode::Line, _)) => None,
                    Some((SelectMode::Char, a)) => Some((SelectMode::Line, a)),
                    None => Some((SelectMode::Line, self.cursor)),
                };
                return out;
            }
            Char('h') | CopyKey::Left => self.set_col(self.left((col, line))),
            Char('l') | CopyKey::Right => self.set_col(self.right((col, line), cols)),
            Char('0') => self.set_col(0),
            Char('$') => {
                self.cursor.0 = self.end_col(line, cols);
                self.want = u16::MAX;
            }
            Char('j') | CopyKey::Down => self.go_to_line((line + 1).min(view.bottom()), cols),
            Char('k') | CopyKey::Up => self.go_to_line(line - 1, cols),
            Ctrl('u') => {
                self.go_to_line(line - half, cols);
                out.scroll = Some(ViewScroll::By(half as i32));
            }
            Ctrl('d') => {
                self.go_to_line((line + half).min(view.bottom()), cols);
                out.scroll = Some(ViewScroll::By(-half as i32));
            }
            Char('w') | Char('b') | Char('e') => {
                let to = match k {
                    Char('w') => self.word_forward(self.cursor, view),
                    Char('b') => self.word_back(self.cursor),
                    _ => self.word_end(self.cursor, view),
                };
                if let Some(p) = to {
                    self.cursor = p;
                    self.want = p.0;
                }
            }
            Char('g') => self.jump(0, -FAR),
            Char('G') => self.jump(0, view.bottom()),
            Char('H') => self.jump(0, view.top()),
            Char('M') => self.jump(0, view.top() + (view.rows() - 1) / 2),
            Char('L') => self.jump(0, view.top() + view.rows() - 1),
            _ => return out,
        }
        self.cursor.0 = self.snap(self.cursor);
        if out.scroll.is_none() && !view.shows(self.cursor.1) {
            self.asked = Some(self.cursor.1);
            out.scroll = Some(view.scroll_to(self.cursor.1));
        }
        out
    }

    /// The user scrolled the viewport (the wheel): leave it there; the next key brings the
    /// cursor into it.
    pub fn user_scrolled(&mut self) {
        self.user_view = true;
    }

    /// The cursor as `(col, absolute line)`, as shown (a provisional line above the rows seen
    /// shows on the topmost one).
    pub fn cursor(&self) -> Pos {
        match self.view {
            Some(v) => (self.cursor.0, self.shown_line(v)),
            None => self.cursor,
        }
    }

    /// The cursor's viewport cell, when in view.
    pub fn cursor_point(&self) -> Option<Point> {
        let v = self.view?;
        let (col, line) = self.cursor();
        v.shows(line).then(|| (col, (line - v.top()) as u16))
    }

    /// The selection's part in view, as viewport points in reading order (both inclusive; a
    /// wide character at the end is covered whole).
    pub fn selection_points(&self) -> Option<(Point, Point)> {
        let v = self.view?;
        let (start, mut end) = self.span()?;
        if self.wide_at(end) {
            end.0 += 1;
        }
        let rows = v.rows();
        let (first, last) = (start.1 - v.top(), end.1 - v.top());
        if last < 0 || first >= rows || rows == 0 {
            return None;
        }
        let s = if first < 0 {
            (0, 0)
        } else {
            (start.0, first as u16)
        };
        let e = if last >= rows {
            (v.size.cols.saturating_sub(1), (rows - 1) as u16)
        } else {
            (end.0.min(v.size.cols.saturating_sub(1)), last as u16)
        };
        Some((s, e))
    }

    /// What `v` / `V` select now, if anything.
    pub fn selecting(&self) -> Option<SelectMode> {
        self.select.map(|(m, _)| m)
    }

    /// The cursor's line as shown: never above the rows seen, never below the screen.
    fn shown_line(&self, v: View) -> i64 {
        self.cursor.1.max(self.seen_top).min(v.bottom())
    }

    /// Keep `screen`'s rows, and only those still needed: in view, under the selection, and
    /// around the cursor.
    fn remember(&mut self, screen: &Screen, v: View) {
        let cols = screen.size.cols.max(1) as usize;
        for (r, cells) in screen.cells.chunks(cols).enumerate() {
            let wrapped = screen.wrapped.get(r).copied().unwrap_or(false);
            let mut cells = cells.to_vec();
            if !wrapped {
                let keep = cells
                    .iter()
                    .rposition(|c| !blank_cell(c))
                    .map_or(0, |i| i + 1);
                cells.truncate(keep);
            }
            self.rows.insert(v.top() + r as i64, Row { cells, wrapped });
        }
        let (top, bottom) = (v.top(), v.top() + v.rows() - 1);
        let around = (self.cursor.1 - 1, self.cursor.1 + 1);
        let span = self.span().map(|(s, e)| (s.1, e.1));
        self.rows.retain(|&l, _| {
            (top..=bottom).contains(&l)
                || (around.0..=around.1).contains(&l)
                || span.is_some_and(|(s, e)| (s..=e).contains(&l))
        });
    }

    /// The selection's ends in reading order (line mode: whole lines).
    fn span(&self) -> Option<(Pos, Pos)> {
        let (mode, anchor) = self.select?;
        let cursor = match self.view {
            Some(v) => (self.cursor.0, self.shown_line(v)),
            None => self.cursor,
        };
        let (a, b) = if (anchor.1, anchor.0) <= (cursor.1, cursor.0) {
            (anchor, cursor)
        } else {
            (cursor, anchor)
        };
        Some(match mode {
            SelectMode::Char => (a, b),
            SelectMode::Line => {
                let last = self
                    .view
                    .map_or(u16::MAX, |v| v.size.cols.saturating_sub(1));
                ((0, a.1), (last, b.1))
            }
        })
    }

    /// `y` / Enter: the selection's text and leave, once every row under it was seen; else
    /// scroll to fetch them first. Nothing selected: leave without copying.
    fn yank(&mut self, v: View) -> CopyOut {
        let mut out = CopyOut::default();
        let Some((start, end)) = self.span() else {
            out.exit = true;
            return out;
        };
        let have = (start.1..=end.1)
            .filter(|l| self.rows.contains_key(l))
            .count();
        let c = Collect {
            deadline: self.now + COLLECT_TIMEOUT,
            have,
        };
        if have as i64 == end.1 - start.1 + 1 {
            out.yank = Some(self.text(start, end));
            out.exit = true;
            return out;
        }
        self.collect = Some(c);
        self.collect_step(c, v)
    }

    /// A frame while a yank waits for rows.
    fn collect_step(&mut self, mut c: Collect, v: View) -> CopyOut {
        let mut out = CopyOut::default();
        let Some((start, end)) = self.span() else {
            self.collect = None;
            out.exit = true;
            return out;
        };
        let missing: Vec<i64> = (start.1..=end.1)
            .filter(|l| !self.rows.contains_key(l))
            .take(1)
            .collect();
        let have = (start.1..=end.1)
            .filter(|l| self.rows.contains_key(l))
            .count();
        if have > c.have {
            c = Collect {
                deadline: self.now + COLLECT_TIMEOUT,
                have,
            };
        }
        match missing.first() {
            Some(&line) if self.now < c.deadline => {
                self.collect = Some(c);
                // Centre the row half a screen below the missing one when that is out of
                // view: the missing one then shows on the top row, a whole screen of new rows.
                let ahead = line + v.rows() / 2;
                let target = if !v.shows(ahead) && ahead <= v.bottom() {
                    ahead
                } else {
                    line
                };
                if self.asked != Some(target) {
                    self.asked = Some(target);
                    out.scroll = Some(v.scroll_to(target));
                }
                out.repaint_after = Some(COLLECT_RETRY);
            }
            _ => {
                self.collect = None;
                out.yank = Some(self.text(start, end));
                out.exit = true;
            }
        }
        out
    }

    fn text(&self, start: Pos, end: Pos) -> String {
        lines_text(start, end, |line| {
            self.rows
                .get(&line)
                .map(|r| (r.cells.as_slice(), r.wrapped))
        })
    }

    fn set_col(&mut self, col: u16) {
        self.cursor.0 = col;
        self.want = col;
    }

    fn jump(&mut self, col: u16, line: i64) {
        self.cursor = (col, line);
        self.want = col;
    }

    /// Go to `line`, at the wanted column.
    fn go_to_line(&mut self, line: i64, cols: u16) {
        self.cursor.1 = line;
        self.cursor.0 = if self.want == u16::MAX {
            self.end_col(line, cols)
        } else {
            self.want.min(cols - 1)
        };
    }

    fn cell(&self, (col, line): Pos) -> Option<&Cell> {
        self.rows.get(&line)?.cells.get(col as usize)
    }

    fn spacer(&self, p: Pos) -> bool {
        self.cell(p).is_some_and(|c| c.wide_spacer)
    }

    fn wide_at(&self, p: Pos) -> bool {
        self.cell(p).is_some_and(|c| c.wide)
    }

    /// `p`'s column, moved off a wide character's right half.
    fn snap(&self, p: Pos) -> u16 {
        if p.0 > 0 && self.spacer(p) {
            p.0 - 1
        } else {
            p.0
        }
    }

    fn left(&self, (col, line): Pos) -> u16 {
        if col == 0 {
            return 0;
        }
        self.snap((col - 1, line))
    }

    fn right(&self, (col, line): Pos, cols: u16) -> u16 {
        let mut c = col + 1;
        if c < cols && self.spacer((c, line)) {
            c += 1;
        }
        if c < cols {
            c
        } else {
            col
        }
    }

    /// The last character's column (a soft-wrapping row's last column; 0 on an empty row).
    fn end_col(&self, line: i64, cols: u16) -> u16 {
        let Some(row) = self.rows.get(&line) else {
            return 0;
        };
        if row.wrapped {
            return cols - 1;
        }
        let last = row
            .cells
            .iter()
            .rposition(|c| !(c.ch == ' ' && c.zerowidth.is_empty()));
        last.map_or(0, |i| (i as u16).min(cols - 1))
    }

    fn wrapped(&self, line: i64) -> bool {
        self.rows.get(&line).is_some_and(|r| r.wrapped)
    }

    fn row_is_empty(&self, line: i64) -> bool {
        self.rows.get(&line).is_some_and(|r| {
            r.cells
                .iter()
                .all(|c| c.ch == ' ' && c.zerowidth.is_empty())
        })
    }

    fn class(&self, p: Pos) -> Class {
        let p = (self.snap(p), p.1);
        match self.cell(p) {
            None => Class::Blank,
            Some(c) if matches!(c.ch, ' ' | '\t' | '\0') => Class::Blank,
            Some(c) if c.ch.is_alphanumeric() || c.ch == '_' => Class::Word,
            Some(_) => Class::Punct,
        }
    }

    /// The next character position, and whether it is past a hard line end.
    fn next_pos(&self, (col, line): Pos, v: View) -> Option<(Pos, bool)> {
        let cols = v.size.cols.max(1);
        let mut c = col + 1;
        if c < cols && self.spacer((c, line)) {
            c += 1;
        }
        if c < cols {
            return Some(((c, line), false));
        }
        let next = line + 1;
        if next > v.bottom() || !self.rows.contains_key(&next) {
            return None;
        }
        Some(((0, next), !self.wrapped(line)))
    }

    /// The previous character position, and whether it is before a hard line end.
    fn prev_pos(&self, (col, line): Pos) -> Option<(Pos, bool)> {
        if col > 0 {
            return Some(((self.snap((col - 1, line)), line), false));
        }
        let prev = line - 1;
        if !self.rows.contains_key(&prev) {
            return None;
        }
        let cols = self.view.map_or(1, |v| v.size.cols.max(1));
        let last = self.snap((cols - 1, prev));
        Some(((last, prev), !self.wrapped(prev)))
    }

    /// vim `w`: the next word's start; an empty line is a stop. `None`: no word follows.
    fn word_forward(&self, from: Pos, v: View) -> Option<Pos> {
        let class = self.class(from);
        let mut p = from;
        let mut broke = false;
        if class != Class::Blank {
            loop {
                let (n, hard) = self.next_pos(p, v)?;
                p = n;
                if hard {
                    broke = true;
                    break;
                }
                if self.class(p) != class {
                    break;
                }
            }
        }
        loop {
            if self.class(p) != Class::Blank {
                return Some(p);
            }
            if broke && p.0 == 0 && self.row_is_empty(p.1) {
                return Some(p);
            }
            let (n, hard) = self.next_pos(p, v)?;
            broke = hard;
            p = n;
        }
    }

    /// vim `e`: the end of this or the next word (empty lines skipped).
    fn word_end(&self, from: Pos, v: View) -> Option<Pos> {
        let (mut p, _) = self.next_pos(from, v)?;
        while self.class(p) == Class::Blank {
            p = self.next_pos(p, v)?.0;
        }
        let class = self.class(p);
        loop {
            match self.next_pos(p, v) {
                Some((n, false)) if self.class(n) == class => p = n,
                _ => return Some(p),
            }
        }
    }

    /// vim `b`: the start of this or the previous word; an empty line is a stop.
    fn word_back(&self, from: Pos) -> Option<Pos> {
        let (mut p, mut broke) = self.prev_pos(from)?;
        while self.class(p) == Class::Blank {
            if broke && self.row_is_empty(p.1) {
                return Some((0, p.1));
            }
            let (n, hard) = self.prev_pos(p)?;
            broke = hard;
            p = n;
        }
        let class = self.class(p);
        loop {
            match self.prev_pos(p) {
                Some((n, false)) if self.class(n) == class => p = n,
                _ => return Some(p),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::fixtures::plain;

    use CopyKey::{Char, Ctrl};

    /// `text` as a row of `cols` cells (`中` takes two), padded with spaces.
    fn row_cells(cols: u16, text: &str) -> Vec<Cell> {
        let mut row = Vec::new();
        for ch in text.chars() {
            if ch == '中' {
                row.push(Cell {
                    wide: true,
                    ..plain(ch)
                });
                row.push(Cell {
                    wide_spacer: true,
                    ..plain(' ')
                });
            } else {
                row.push(plain(ch));
            }
        }
        row.resize(cols as usize, plain(' '));
        row
    }

    /// A fake terminal: every line it ever showed, oldest first; the live screen is the last
    /// `rows` of them, so line `i` is absolute line `base + i` (rows pushed into history are
    /// counted from `base`, as the engines' `rows_scrolled`).
    struct Term {
        cols: u16,
        rows: u16,
        lines: Vec<(Vec<Cell>, bool)>,
        /// Rows scrolled back (the screen's `display_offset`).
        offset: usize,
        /// The cursor on the live screen.
        cursor: (u16, u16),
        base: u32,
        alt: bool,
        /// `false`: scroll requests do nothing.
        obeys: bool,
    }

    impl Term {
        fn new(cols: u16, rows: u16, text: &[&str]) -> Term {
            let mut lines: Vec<_> = text.iter().map(|t| (row_cells(cols, t), false)).collect();
            while lines.len() < rows as usize {
                lines.push((row_cells(cols, ""), false));
            }
            Term {
                cols,
                rows,
                lines,
                offset: 0,
                cursor: (0, rows - 1),
                base: 0,
                alt: false,
                obeys: true,
            }
        }

        /// `history` lines `h0`, `h1`, … above a live screen of `screen`.
        fn with_history(cols: u16, rows: u16, history: usize, screen: &[&str]) -> Term {
            let mut text: Vec<String> = (0..history).map(|i| format!("h{i}")).collect();
            text.extend(screen.iter().map(|s| s.to_string()));
            let text: Vec<&str> = text.iter().map(String::as_str).collect();
            Term::new(cols, rows, &text)
        }

        fn pushed(&self) -> usize {
            self.lines.len() - self.rows as usize
        }

        fn count(&self) -> u32 {
            self.base.wrapping_add(self.pushed() as u32)
        }

        /// Index of the line on viewport row 0.
        fn top(&self) -> usize {
            self.pushed() - self.offset
        }

        fn screen(&self) -> Screen {
            let top = self.top();
            let mut cells = Vec::new();
            let mut wrapped = Vec::new();
            for (c, w) in &self.lines[top..top + self.rows as usize] {
                cells.extend(c.iter().cloned());
                wrapped.push(*w);
            }
            let row = (self.cursor.1 as usize + self.offset).min(self.rows as usize - 1);
            Screen {
                size: Size {
                    cols: self.cols,
                    rows: self.rows,
                },
                cells,
                wrapped,
                cursor: (self.cursor.0, row as u16),
                cursor_visible: true,
                app_cursor: false,
                alt_screen: self.alt,
                bracketed_paste: false,
                display_offset: self.offset,
            }
        }

        /// A new line at the bottom; scrolled back, the viewport stays on its text (both
        /// engines do).
        fn output(&mut self, text: &str) {
            self.lines.push((row_cells(self.cols, text), false));
            if self.offset > 0 {
                self.offset += 1;
            }
        }

        fn wrap(&mut self, i: usize) {
            self.lines[i].1 = true;
        }

        /// As the engines' `scroll_display` / `scroll_term_to` (via the backend's
        /// `scroll_to`, which moves the line by the rows scrolled since `history`).
        fn apply(&mut self, s: ViewScroll) {
            if !self.obeys {
                return;
            }
            let history = self.pushed() as i64;
            match s {
                ViewScroll::By(d) => {
                    self.offset = (self.offset as i64 + i64::from(d)).clamp(0, history) as usize
                }
                ViewScroll::To { line, history: at } => {
                    let since = self.count().wrapping_sub(at) as i32;
                    let line = i64::from(line.saturating_sub(since));
                    let rows = i64::from(self.rows);
                    if (0..rows).contains(&(line + self.offset as i64)) {
                        return;
                    }
                    self.offset = (rows / 2 - line).clamp(0, history) as usize;
                }
            }
        }

        fn text(&self, i: usize) -> String {
            self.lines[i]
                .0
                .iter()
                .filter(|c| !c.wide_spacer)
                .map(|c| c.ch)
                .collect::<String>()
                .trim_end()
                .to_owned()
        }
    }

    /// Copy mode over a [`Term`], drawn as an in-process backend does: a scroll shows at once.
    struct Rig {
        t: Term,
        m: CopyMode,
        now: f64,
        /// Frames carry the rows-scrolled count.
        counted: bool,
        yanked: Option<String>,
        exited: bool,
        find: bool,
        /// Scroll requests not delivered yet (a daemon: they land with a later frame).
        queued: Vec<ViewScroll>,
        hold: bool,
        last: CopyOut,
    }

    impl Rig {
        fn new(t: Term) -> Rig {
            Rig::with(t, true)
        }

        fn with(t: Term, counted: bool) -> Rig {
            let mut r = Rig {
                t,
                m: CopyMode::new(),
                now: 0.0,
                counted,
                yanked: None,
                exited: false,
                find: false,
                queued: Vec::new(),
                hold: false,
                last: CopyOut::default(),
            };
            r.frame();
            r
        }

        fn take(&mut self, out: CopyOut) -> bool {
            self.last = out.clone();
            self.exited |= out.exit;
            if out.yank.is_some() {
                self.yanked = out.yank;
            }
            self.find |= out.find;
            match out.scroll {
                Some(s) if self.hold => {
                    self.queued.push(s);
                    false
                }
                Some(s) => {
                    self.t.apply(s);
                    true
                }
                None => false,
            }
        }

        fn observe(&mut self) -> CopyOut {
            let screen = self.t.screen();
            let scrolled = self.counted.then(|| self.t.count());
            self.m.observe(CopyFrame {
                screen: &screen,
                scrolled,
                ended: false,
                now: self.now,
            })
        }

        /// Frames until the mode asks for no more scrolling.
        fn frame(&mut self) {
            for _ in 0..10_000 {
                let out = self.observe();
                if !self.take(out) {
                    return;
                }
            }
            panic!("frames never settled");
        }

        /// Deliver the queued scrolls (a daemon's answer arriving), then draw.
        fn deliver(&mut self) {
            self.hold = false;
            for s in std::mem::take(&mut self.queued) {
                self.t.apply(s);
            }
            self.frame();
        }

        fn key(&mut self, k: CopyKey) {
            let out = self.m.key(k);
            self.take(out);
            if !self.hold {
                self.frame();
            }
        }

        fn keys(&mut self, s: &str) {
            for c in s.chars() {
                self.key(Char(c));
            }
        }

        /// The cursor as `(col, index into t.lines)`.
        fn at(&self) -> (u16, usize) {
            let (col, line) = self.m.cursor();
            (col, (line - i64::from(self.t.base)) as usize)
        }

        fn point(&self) -> Option<Point> {
            self.m.cursor_point()
        }

        /// The text of the cursor's line.
        fn line_text(&self) -> String {
            self.t.text(self.at().1)
        }
    }

    /// 10x4, three lines and a blank one, the cursor at `(col, row)`.
    fn small(lines: &[&str], cursor: (u16, u16)) -> Rig {
        let mut t = Term::new(10, 4, lines);
        t.cursor = cursor;
        Rig::new(t)
    }

    // --- entering ---

    #[test]
    fn enters_at_the_terminal_cursor() {
        let r = small(&["$ ls", "a b", "$ "], (2, 2));
        assert_eq!(r.at(), (2, 2));
        assert_eq!(r.point(), Some((2, 2)));
        assert!(!r.exited);
        assert_eq!(r.m.selecting(), None);
        assert_eq!(r.m.selection_points(), None);

        let mut t = Term::with_history(10, 4, 6, &["a", "b", "$ x", ""]);
        t.cursor = (3, 2);
        let r = Rig::new(t);
        assert_eq!(r.at(), (3, 8));
        assert_eq!(r.line_text(), "$ x");
        assert_eq!(r.point(), Some((3, 2)));
    }

    #[test]
    fn entering_scrolled_back_starts_on_the_viewport() {
        let mut t = Term::with_history(10, 4, 6, &["a", "b", "c", "$ "]);
        t.cursor = (2, 3);
        t.offset = 3;
        let r = Rig::new(t);
        // The live cursor is below the viewport: the cursor starts on its last row.
        assert_eq!(r.point(), Some((2, 3)));
        assert_eq!(r.line_text(), "a");
        assert_eq!(r.t.offset, 3, "entering does not scroll");
    }

    #[test]
    fn entering_on_a_wide_character_takes_its_first_cell() {
        let r = small(&["a中b"], (2, 0));
        assert_eq!(r.at(), (1, 0));
    }

    // --- h j k l ---

    #[test]
    fn h_and_l_move_one_character_within_the_row() {
        let mut r = small(&["ab中c"], (0, 0));
        r.key(Char('l'));
        assert_eq!(r.at(), (1, 0));
        r.key(Char('l'));
        assert_eq!(r.at(), (2, 0), "onto the wide character");
        r.key(Char('l'));
        assert_eq!(r.at(), (4, 0), "past both of its cells");
        r.key(Char('h'));
        assert_eq!(r.at(), (2, 0));
        r.key(CopyKey::Left);
        r.key(CopyKey::Left);
        assert_eq!(r.at(), (0, 0));
        r.key(Char('h'));
        assert_eq!(r.at(), (0, 0), "h stops at the first column");
        r.keys("llllllllllll");
        assert_eq!(r.at(), (9, 0), "l stops at the last column");
        r.key(CopyKey::Right);
        assert_eq!(r.at(), (9, 0));
    }

    #[test]
    fn j_and_k_keep_the_column() {
        let mut r = small(&["abcdef", "ab", "abcdef"], (4, 0));
        r.key(Char('j'));
        assert_eq!(r.at(), (4, 1), "the grid's column, past a short line's end");
        r.key(CopyKey::Down);
        assert_eq!(r.at(), (4, 2));
        r.key(Char('k'));
        r.key(CopyKey::Up);
        assert_eq!(r.at(), (4, 0));
        // `$` sticks to each line's end.
        r.key(Char('$'));
        assert_eq!(r.at(), (5, 0));
        r.key(Char('j'));
        assert_eq!(r.at(), (1, 1));
        r.key(Char('j'));
        assert_eq!(r.at(), (5, 2));
        // A horizontal move ends it.
        r.key(Char('h'));
        r.key(Char('k'));
        assert_eq!(r.at(), (4, 1));
    }

    #[test]
    fn j_onto_a_wide_character_takes_its_first_cell() {
        let mut r = small(&["abcd", "a中b"], (2, 0));
        r.key(Char('j'));
        assert_eq!(r.at(), (1, 1));
        r.key(Char('k'));
        assert_eq!(r.at(), (2, 0), "the wanted column stays");
    }

    #[test]
    fn j_stops_at_the_bottom_of_the_screen() {
        let mut r = small(&["a", "b", "c", "d"], (0, 2));
        r.keys("jjj");
        assert_eq!(r.at(), (0, 3));
        assert_eq!(r.point(), Some((0, 3)));
    }

    #[test]
    fn k_scrolls_into_the_history() {
        let mut t = Term::with_history(10, 4, 10, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        assert_eq!(r.line_text(), "s0");
        r.key(Char('k'));
        assert_eq!(r.line_text(), "h9");
        assert!(r.t.offset > 0, "the viewport followed the cursor");
        let (_, row) = r.point().expect("the cursor is shown");
        assert_eq!(r.t.top() + row as usize, 9);
        r.keys("kkkkkkkkk");
        assert_eq!(r.line_text(), "h0");
        assert_eq!(r.point(), Some((0, 0)));
        assert_eq!(r.t.offset, 10);
    }

    #[test]
    fn k_stops_at_the_top_of_the_history() {
        let mut r = small(&["a", "b", "c"], (0, 0));
        r.key(Char('k'));
        assert_eq!(r.point(), Some((0, 0)));
        r.keys("kkk");
        assert_eq!(r.point(), Some((0, 0)));
        r.key(Char('j'));
        assert_eq!(r.at(), (0, 1), "the cursor never went past the top");
        // Also above a scrollback.
        let mut t = Term::with_history(10, 4, 2, &["a", "b", "c", "d"]);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        r.keys("kkkkk");
        assert_eq!(r.line_text(), "h0");
        r.key(Char('j'));
        assert_eq!(r.line_text(), "h1");
    }

    #[test]
    fn j_below_the_viewport_scrolls_down() {
        let mut t = Term::with_history(10, 4, 10, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        r.key(Char('g'));
        assert_eq!(r.line_text(), "h0");
        r.keys("jjjjj");
        assert_eq!(r.line_text(), "h5");
        let (_, row) = r.point().expect("shown");
        assert_eq!(r.t.top() + row as usize, 5);
    }

    // --- words ---

    #[test]
    fn w_moves_to_the_next_word_and_stops_on_empty_lines() {
        let mut t = Term::new(14, 4, &["foo.bar  baz", "", "qux"]);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        r.key(Char('w'));
        assert_eq!(r.at(), (3, 0), "punctuation is a word of its own");
        r.key(Char('w'));
        assert_eq!(r.at(), (4, 0));
        r.key(Char('w'));
        assert_eq!(r.at(), (9, 0), "blanks skipped");
        r.key(Char('w'));
        assert_eq!(r.at(), (0, 1), "an empty line is a stop");
        r.key(Char('w'));
        assert_eq!(r.at(), (0, 2));
        r.key(Char('w'));
        assert_eq!(r.at(), (0, 3), "the blank last line is a stop too");
        r.key(Char('w'));
        assert_eq!(r.at(), (0, 3), "nothing further: no move");
    }

    #[test]
    fn e_moves_to_the_end_of_a_word_and_skips_empty_lines() {
        let mut t = Term::new(14, 4, &["foo.bar  baz", "", "qux"]);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        r.key(Char('e'));
        assert_eq!(r.at(), (2, 0));
        r.key(Char('e'));
        assert_eq!(r.at(), (3, 0));
        r.key(Char('e'));
        assert_eq!(r.at(), (6, 0));
        r.key(Char('e'));
        assert_eq!(r.at(), (11, 0));
        r.key(Char('e'));
        assert_eq!(r.at(), (2, 2));
        r.key(Char('e'));
        assert_eq!(r.at(), (2, 2), "no word after: no move");
    }

    #[test]
    fn b_moves_to_the_start_of_a_word_and_stops_on_empty_lines() {
        let mut t = Term::new(14, 4, &["foo.bar  baz", "", "qux"]);
        t.cursor = (2, 2);
        let mut r = Rig::new(t);
        r.key(Char('b'));
        assert_eq!(r.at(), (0, 2));
        r.key(Char('b'));
        assert_eq!(r.at(), (0, 1), "an empty line is a stop");
        r.key(Char('b'));
        assert_eq!(r.at(), (9, 0));
        r.key(Char('b'));
        assert_eq!(r.at(), (4, 0));
        r.key(Char('b'));
        assert_eq!(r.at(), (3, 0));
        r.key(Char('b'));
        assert_eq!(r.at(), (0, 0));
        r.key(Char('b'));
        assert_eq!(r.at(), (0, 0), "the first word: no move");
    }

    #[test]
    fn a_soft_wrap_does_not_split_a_word() {
        // "aaaa bbb cc" in 6 columns: "aaaa b" wraps into "bb cc".
        let mut t = Term::new(6, 4, &["aaaa b", "bb cc"]);
        t.wrap(0);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        r.key(Char('w'));
        assert_eq!(r.at(), (5, 0));
        r.key(Char('w'));
        assert_eq!(r.at(), (3, 1), "the wrapped word's rest is skipped");
        r.key(Char('b'));
        assert_eq!(r.at(), (5, 0), "back to the start of the wrapped word");
        r.key(Char('e'));
        assert_eq!(r.at(), (1, 1));
        // A hard line end does split it.
        let mut t = Term::new(6, 4, &["aaaaaa", "bb"]);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        r.key(Char('w'));
        assert_eq!(r.at(), (0, 1));
        r.key(Char('b'));
        assert_eq!(r.at(), (0, 0));
    }

    #[test]
    fn words_treat_a_wide_character_as_one_cell() {
        let mut r = small(&["中中 ab"], (0, 0));
        r.key(Char('e'));
        assert_eq!(r.at(), (2, 0), "the last wide character's first cell");
        r.key(Char('w'));
        assert_eq!(r.at(), (5, 0));
        r.key(Char('b'));
        assert_eq!(r.at(), (0, 0));
    }

    // --- 0 $ g G H M L ---

    #[test]
    fn zero_and_dollar() {
        let mut t = Term::new(6, 4, &["  ab  ", "abcdef", "ghij", "a中"]);
        t.wrap(1);
        t.cursor = (2, 0);
        let mut r = Rig::new(t);
        r.key(Char('$'));
        assert_eq!(
            r.at(),
            (3, 0),
            "the last character, not the trailing blanks"
        );
        r.key(Char('0'));
        assert_eq!(r.at(), (0, 0));
        r.key(Char('j'));
        r.key(Char('$'));
        assert_eq!(r.at(), (5, 1), "a wrapped row goes on: its last column");
        r.keys("jj");
        assert_eq!(r.at(), (1, 3), "a wide character's first cell");
        let mut r = small(&["x", ""], (0, 1));
        r.key(Char('$'));
        assert_eq!(r.at(), (0, 1), "an empty line: the first column");
    }

    #[test]
    fn g_and_shift_g_go_to_the_top_and_the_bottom() {
        let mut t = Term::with_history(10, 4, 20, &["s0", "s1", "s2", "s3"]);
        t.cursor = (1, 1);
        let mut r = Rig::new(t);
        r.key(Char('g'));
        assert_eq!(r.at(), (0, 0));
        assert_eq!(r.t.offset, 20);
        assert_eq!(r.point(), Some((0, 0)));
        r.key(Char('G'));
        assert_eq!(r.at(), (0, 23));
        assert_eq!(r.t.offset, 0);
        assert_eq!(r.point(), Some((0, 3)));
    }

    #[test]
    fn h_m_l_go_to_the_viewport_rows() {
        let mut t = Term::with_history(10, 5, 10, &["s0", "s1", "s2", "s3", "s4"]);
        t.cursor = (3, 4);
        t.offset = 4;
        let mut r = Rig::new(t);
        r.key(Char('H'));
        assert_eq!((r.point(), r.line_text().as_str()), (Some((0, 0)), "h6"));
        r.key(Char('M'));
        assert_eq!((r.point(), r.line_text().as_str()), (Some((0, 2)), "h8"));
        r.key(Char('L'));
        assert_eq!((r.point(), r.line_text().as_str()), (Some((0, 4)), "s0"));
        assert_eq!(r.t.offset, 4, "no scrolling");
    }

    #[test]
    fn ctrl_u_and_ctrl_d_move_and_scroll_half_a_screen() {
        let mut t = Term::with_history(10, 4, 10, &["s0", "s1", "s2", "s3"]);
        t.cursor = (1, 3);
        let mut r = Rig::new(t);
        r.key(Ctrl('u'));
        assert_eq!(r.at(), (1, 11));
        assert_eq!(r.t.offset, 2);
        assert_eq!(r.point(), Some((1, 3)), "the cursor's row stays");
        r.key(Ctrl('u'));
        assert_eq!((r.at(), r.t.offset), ((1, 9), 4));
        r.key(Ctrl('d'));
        assert_eq!((r.at(), r.t.offset), ((1, 11), 2));
        r.key(Ctrl('d'));
        r.key(Ctrl('d'));
        assert_eq!((r.at(), r.t.offset), ((1, 13), 0), "stops at the bottom");
        r.keys("gg");
        r.key(Ctrl('u'));
        r.key(Char('j'));
        assert_eq!(r.at(), (0, 1), "ctrl-u at the top went nowhere");
    }

    // --- selection and yank ---

    #[test]
    fn v_selects_characters_and_y_yanks_them() {
        let mut r = small(&["hello wor", "second"], (0, 0));
        r.key(Char('v'));
        assert_eq!(r.m.selecting(), Some(SelectMode::Char));
        r.key(Char('e'));
        assert_eq!(r.m.selection_points(), Some(((0, 0), (4, 0))));
        r.key(Char('y'));
        assert_eq!(r.yanked.as_deref(), Some("hello"));
        assert!(r.exited);
    }

    #[test]
    fn a_selection_made_backwards_reads_in_order() {
        let mut r = small(&["hello wor", "second"], (4, 0));
        r.keys("vb");
        assert_eq!(r.m.selection_points(), Some(((0, 0), (4, 0))));
        r.key(CopyKey::Enter);
        assert_eq!(r.yanked.as_deref(), Some("hello"));
        assert!(r.exited);
    }

    #[test]
    fn a_selection_across_lines() {
        let mut r = small(&["hello wor", "second"], (6, 0));
        r.keys("vj");
        assert_eq!(r.m.selection_points(), Some(((6, 0), (6, 1))));
        r.key(Char('y'));
        assert_eq!(r.yanked.as_deref(), Some("wor\nsecond"));
    }

    #[test]
    fn shift_v_selects_whole_lines() {
        let mut r = small(&["hello wor", "second", "third"], (3, 0));
        r.key(Char('V'));
        assert_eq!(r.m.selecting(), Some(SelectMode::Line));
        r.key(Char('j'));
        assert_eq!(r.m.selection_points(), Some(((0, 0), (9, 1))));
        r.key(Char('y'));
        assert_eq!(r.yanked.as_deref(), Some("hello wor\nsecond"));
    }

    #[test]
    fn v_and_shift_v_toggle_and_switch() {
        let mut r = small(&["hello wor", "second"], (2, 0));
        r.keys("vv");
        assert_eq!(r.m.selecting(), None);
        r.keys("Vl");
        r.key(Char('v'));
        assert_eq!(r.m.selecting(), Some(SelectMode::Char));
        assert_eq!(
            r.m.selection_points(),
            Some(((2, 0), (3, 0))),
            "the anchor stays"
        );
        r.key(Char('V'));
        assert_eq!(r.m.selecting(), Some(SelectMode::Line));
        r.key(Char('V'));
        assert_eq!(r.m.selecting(), None);
        r.key(Char('y'));
        assert_eq!(r.yanked, None, "nothing selected: nothing copied");
        assert!(r.exited);
    }

    #[test]
    fn the_yank_keeps_wide_characters_and_drops_concealed_ones() {
        let mut r = small(&["a中b", "pw:secret"], (0, 0));
        r.keys("v$y");
        assert_eq!(r.yanked.as_deref(), Some("a中b"));
        let mut t = Term::new(10, 4, &["a中b", "pw:secret"]);
        for c in &mut t.lines[1].0[3..9] {
            c.hidden = true;
        }
        t.cursor = (0, 1);
        let mut r = Rig::new(t);
        r.keys("V");
        r.key(Char('y'));
        assert_eq!(r.yanked.as_deref(), Some("pw:"));
    }

    #[test]
    fn a_selection_ending_on_a_wide_character_covers_both_cells() {
        let mut r = small(&["a中b"], (0, 0));
        r.keys("vl");
        assert_eq!(r.m.selection_points(), Some(((0, 0), (2, 0))));
    }

    #[test]
    fn the_yank_joins_soft_wrapped_rows() {
        let mut t = Term::new(10, 4, &["https://ex", "ample.com/", "a", "next"]);
        t.wrap(0);
        t.wrap(1);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        r.keys("Vjjy");
        assert_eq!(r.yanked.as_deref(), Some("https://example.com/a"));
    }

    #[test]
    fn the_yank_reads_rows_never_shown_by_scrolling_to_them() {
        let mut t = Term::with_history(10, 4, 30, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 3);
        let mut r = Rig::new(t);
        r.keys("gVG");
        assert!(r.yanked.is_none());
        r.key(Char('y'));
        let mut want: Vec<String> = (0..30).map(|i| format!("h{i}")).collect();
        want.extend(["s0", "s1", "s2", "s3"].map(String::from));
        assert_eq!(r.yanked, Some(want.join("\n")));
        assert!(r.exited);
    }

    #[test]
    fn the_yank_gives_up_on_rows_it_cannot_reach() {
        let mut t = Term::with_history(10, 4, 12, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 3);
        let mut r = Rig::new(t);
        r.keys("gVG");
        r.t.obeys = false;
        r.key(Char('y'));
        assert!(!r.exited, "still waiting for the rows");
        assert!(r.last.repaint_after.is_some(), "asks to be woken");
        // Keys wait too, but Escape leaves.
        let at = r.at();
        r.key(Char('k'));
        assert_eq!(r.at(), at);
        r.now += COLLECT_TIMEOUT + 0.01;
        r.frame();
        assert!(r.exited);
        let mut want: Vec<String> = (0..4).map(|i| format!("h{i}")).collect();
        want.extend((4..12).map(|_| String::new()));
        want.extend(["s0", "s1", "s2", "s3"].map(String::from));
        assert_eq!(r.yanked, Some(want.join("\n")), "missing rows read empty");
    }

    #[test]
    fn escape_while_waiting_for_rows_copies_nothing() {
        let mut t = Term::with_history(10, 4, 12, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 3);
        let mut r = Rig::new(t);
        r.keys("gVG");
        r.t.obeys = false;
        r.key(Char('y'));
        r.key(CopyKey::Escape);
        assert!(r.exited);
        assert_eq!(r.yanked, None);
    }

    // --- leaving ---

    #[test]
    fn escape_q_and_ctrl_c_leave() {
        for k in [CopyKey::Escape, Char('q'), Ctrl('c')] {
            let mut r = small(&["a"], (0, 0));
            r.keys("v");
            r.key(k);
            assert!(r.exited, "{k:?}");
            assert_eq!(r.yanked, None, "{k:?}");
            assert!(!r.find, "{k:?}");
        }
    }

    #[test]
    fn slash_and_question_mark_hand_over_to_find() {
        for c in ['/', '?'] {
            let mut r = small(&["a"], (0, 0));
            r.key(Char(c));
            assert!(r.find && r.exited, "{c}");
        }
    }

    #[test]
    fn other_keys_do_nothing() {
        let mut r = small(&["hello", "x"], (1, 0));
        for k in [Char('x'), Char('Z'), Char('i'), Ctrl('a'), Ctrl('v')] {
            r.key(k);
            assert_eq!(r.at(), (1, 0), "{k:?}");
            assert_eq!(r.last, CopyOut::default(), "{k:?}");
        }
        assert!(!r.exited);
    }

    #[test]
    fn a_resize_leaves() {
        let mut r = small(&["a"], (0, 0));
        r.t = Term::new(12, 4, &["a"]);
        let out = r.observe();
        assert!(out.exit);
        let mut r = small(&["a"], (0, 0));
        r.t = Term::new(10, 5, &["a"]);
        assert!(r.observe().exit);
    }

    #[test]
    fn switching_screens_leaves() {
        let mut r = small(&["a"], (0, 0));
        r.t.alt = true;
        assert!(r.observe().exit);
    }

    #[test]
    fn the_session_ending_leaves() {
        let mut r = small(&["a"], (0, 0));
        let screen = r.t.screen();
        let out = r.m.observe(CopyFrame {
            screen: &screen,
            scrolled: Some(0),
            ended: true,
            now: 0.0,
        });
        assert!(out.exit);
        // Also when it had ended before the first frame.
        let mut m = CopyMode::new();
        let out = m.observe(CopyFrame {
            screen: &screen,
            scrolled: Some(0),
            ended: true,
            now: 0.0,
        });
        assert!(out.exit);
    }

    #[test]
    fn keys_before_the_first_frame_only_leave() {
        let mut m = CopyMode::new();
        assert_eq!(m.key(Char('j')), CopyOut::default());
        assert!(m.key(CopyKey::Escape).exit);
        assert_eq!(m.cursor_point(), None);
    }

    // --- output and scrolling while in copy mode (BR1: lines are `L - (c' - c)`) ---

    #[test]
    fn output_keeps_the_cursor_on_its_line() {
        let mut r = small(&["a0", "a1", "a2", "$ "], (2, 3));
        r.keys("kk");
        assert_eq!((r.line_text().as_str(), r.point()), ("a1", Some((2, 1))));
        r.t.output("o1");
        r.frame();
        assert_eq!((r.line_text().as_str(), r.point()), ("a1", Some((2, 0))));
        // Pushed off the top: the viewport scrolls back to it.
        r.t.output("o2");
        r.t.output("o3");
        r.frame();
        assert_eq!(r.line_text(), "a1");
        let (_, row) = r.point().expect("still shown");
        assert_eq!(r.t.top() + row as usize, 1);
        assert!(r.t.offset > 0);
        // Scrolled back now: more output leaves the viewport alone.
        let before = (r.t.top(), r.point());
        r.t.output("o4");
        r.frame();
        assert_eq!((r.t.top(), r.point()), before);
        r.keys("Vy");
        assert_eq!(r.yanked.as_deref(), Some("a1"));
    }

    #[test]
    fn output_keeps_the_selection_on_its_text() {
        let mut r = small(&["a0", "a1", "a2", "$ "], (0, 3));
        r.keys("kkvj");
        assert_eq!(r.m.selection_points(), Some(((0, 1), (0, 2))));
        r.t.output("o1");
        r.frame();
        assert_eq!(r.m.selection_points(), Some(((0, 0), (0, 1))));
        r.key(Char('$'));
        r.key(Char('y'));
        assert_eq!(r.yanked.as_deref(), Some("a1\na2"));
    }

    #[test]
    fn output_between_a_key_and_its_frame_moves_nothing() {
        let mut t = Term::with_history(10, 4, 10, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        r.hold = true;
        r.key(Char('k'));
        r.t.output("o1");
        r.deliver();
        assert_eq!(r.line_text(), "h9");
        let (_, row) = r.point().expect("shown");
        assert_eq!(r.t.top() + row as usize, 9);
    }

    #[test]
    fn keys_faster_than_frames_never_lose_the_cursor() {
        let mut t = Term::with_history(10, 4, 10, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        r.hold = true;
        // Two k's before the daemon's answer: the second one starts from what is shown.
        r.keys("kk");
        r.deliver();
        assert_eq!(r.line_text(), "h9");
        assert!(r.point().is_some());
        r.key(Char('k'));
        assert_eq!(r.line_text(), "h8");
    }

    #[test]
    fn the_rows_scrolled_count_may_wrap() {
        let mut t = Term::new(10, 4, &["a0", "a1", "a2", "$ "]);
        t.base = u32::MAX - 1;
        t.cursor = (0, 3);
        let mut r = Rig::new(t);
        r.keys("kk");
        for i in 0..5 {
            r.t.output(&format!("o{i}"));
            r.frame();
        }
        assert_eq!(r.line_text(), "a1");
        assert!(r.point().is_some());
        r.keys("Vy");
        assert_eq!(r.yanked.as_deref(), Some("a1"));
    }

    #[test]
    fn without_a_count_the_viewport_still_follows() {
        let mut t = Term::with_history(10, 4, 10, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 0);
        let mut r = Rig::with(t, false);
        r.keys("kk");
        assert_eq!(r.t.offset, 2);
        assert_eq!(r.point(), Some((0, 0)));
        r.keys("Vjy");
        assert_eq!(r.yanked.as_deref(), Some("h8\nh9"));
    }

    #[test]
    fn the_wheel_leaves_the_cursor_until_a_key() {
        let mut t = Term::with_history(10, 4, 10, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 3);
        let mut r = Rig::new(t);
        r.m.user_scrolled();
        r.t.apply(ViewScroll::By(6));
        r.frame();
        assert_eq!(r.t.offset, 6, "not pulled back to the cursor");
        assert_eq!(r.point(), None, "the cursor is out of view");
        // The next key starts from the viewport's nearest row.
        r.key(Char('l'));
        assert_eq!(r.point(), Some((1, 3)));
        assert_eq!(r.line_text(), "h7");
        assert_eq!(r.t.offset, 6);
    }

    #[test]
    fn a_selection_partly_out_of_view_is_clipped() {
        let mut t = Term::with_history(10, 4, 10, &["s0", "s1", "s2", "s3"]);
        t.cursor = (1, 3);
        let mut r = Rig::new(t);
        r.keys("vkkkk");
        // The anchor is below the viewport now.
        assert_eq!(r.point(), Some((1, 2)));
        assert_eq!(r.m.selection_points(), Some(((1, 2), (9, 3))));
        r.key(CopyKey::Escape);
        assert!(r.exited);
    }
}

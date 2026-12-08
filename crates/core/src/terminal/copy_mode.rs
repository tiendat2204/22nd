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
//! provisional. It asks the viewport to scroll there; the cursor then stands on the topmost row
//! actually seen, so it never rests on a line that does not exist. Until a frame settles where
//! such a move lands (the line shows, or the view is at the history's top), the keys after it
//! wait in a queue ([`MAX_QUEUED`]) and are replayed in order: a `V` or `y` typed ahead never
//! acts on a stale top (`g V G y` before `g`'s frame). If the view never moves for
//! [`COLLECT_TIMEOUT`], the queue is dropped (a yank in it is cancelled, with a warning); Esc,
//! `q` and Ctrl-c always leave at once. History full at its
//! limit drops its oldest lines as output comes (alacritty one at a time, Ghostty a page at a
//! time): a scroll that leaves its line above the view for [`COLLECT_TIMEOUT`] marks the view's
//! top as the history's top and its offset as the history's size. A frame scrolled back exactly
//! that far shows the history's top again; one scrolled back further proves it wrong, and it is
//! forgotten (found again the same way when needed). Nothing is extrapolated from the count: a
//! page-trimming history grows between trims.
//!
//! A yank whose selection covers rows never shown (`g` then `G`) scrolls through them first.
//! Its wait starts with the first frame after the key and restarts whenever the first unread
//! line is read. It is cancelled ([`CopyOut::cancelled`], for the frontend to warn; nothing is
//! yanked, as a partial clipboard is worse than none) when a frame showing the history's top
//! has the first unread line above it, after [`COLLECT_TIMEOUT`] without progress, when a
//! resize, a screen switch or the session's end comes first, and at once when the selection
//! spans more than [`MAX_YANK_LINES`] lines.

use std::collections::{BTreeMap, VecDeque};

use twenty2nd_term::{Cell, Screen, Size};

use super::selection::{lines_text, Point, Pos};

/// A yank waiting for rows it has not seen gives up after this long without a new one.
pub const COLLECT_TIMEOUT: f64 = 1.0;
/// While a yank waits for rows, frames come at least this often (seconds).
pub const COLLECT_RETRY: f64 = 0.1;
/// How far a move to the top of the scrollback asks the viewport to go: past any history, and
/// still far from `i32`'s ends.
const FAR: i64 = 1 << 30;
/// The most keys that wait for a provisional move to land (more are dropped; a dropped yank
/// cancels).
pub const MAX_QUEUED: usize = 32;
/// The most lines a yank copies (more is refused). It bounds the rows held for it too: a
/// selection longer than this keeps none beyond the view.
pub const MAX_YANK_LINES: i64 = 10_000;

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
    /// A yank was cancelled: nothing is yanked; the frontend warns ([`cancel_notice`]).
    pub cancelled: Option<Cancelled>,
}

/// Why a yank copied nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cancelled {
    /// This many unread lines under the selection were dropped from the history (a frame
    /// showing the history's top had them above it).
    Gone(usize),
    /// The lines under the selection did not show: [`COLLECT_TIMEOUT`] without progress.
    NotShown,
    /// A resize, a switch of screens or the session's end came while the yank waited; or the
    /// yank was typed after a move whose target never showed (or past [`MAX_QUEUED`] keys).
    Interrupted,
    /// The selection spans more than [`MAX_YANK_LINES`] lines.
    TooLarge,
}

/// The Warning for a cancelled yank.
pub fn cancel_notice(c: Cancelled) -> String {
    match c {
        Cancelled::Gone(1) => "Copy cancelled: 1 line was not available".to_owned(),
        Cancelled::Gone(n) => format!("Copy cancelled: {n} lines were not available"),
        Cancelled::NotShown => "Copy cancelled: the selected lines could not be read".to_owned(),
        Cancelled::Interrupted => "Copy cancelled".to_owned(),
        Cancelled::TooLarge => {
            format!("Copy cancelled: a copy takes at most {MAX_YANK_LINES} lines")
        }
    }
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
    /// The first line under the selection not read yet.
    first: i64,
    /// Give up at this time without reading `first` (`None`: set by the next frame, whose
    /// clock is the frontend's; a key carries none).
    deadline: Option<f64>,
}

/// A line copy mode asked the viewport to show.
#[derive(Debug, Clone, Copy)]
struct Asked {
    line: i64,
    /// When a frame first showed it still above the view (`None`: not yet).
    since: Option<f64>,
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
    asked: Option<Asked>,
    /// The history's size, once its top was found trimmed: a view scrolled back this far
    /// shows the history's top.
    cap: Option<i64>,
    /// The last frame showed the history's top (by `cap`).
    top_shown: bool,
    /// The user moved the viewport (the wheel): it is not pulled back to the cursor.
    user_view: bool,
    collect: Option<Collect>,
    /// A key moved the cursor above the rows seen, to where a frame has yet to show.
    pending: Option<Pending>,
    /// The session had already ended at the first frame: its last screen stays readable, and
    /// only a live session ending leaves.
    ended: bool,
    /// The keys typed meanwhile, to replay once it lands.
    queue: VecDeque<CopyKey>,
}

/// A provisional move waiting for its frame.
#[derive(Debug, Clone, Copy)]
struct Pending {
    /// The view's top when the key came.
    top: i64,
    /// The first frame after the key (`None`: none yet).
    since: Option<f64>,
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
    /// while copy mode is on leaves copy mode. A session that had ended before the first
    /// frame does not: its final screen can be copied (a scroll may go unanswered there; a
    /// yank waiting on one is cancelled by the usual wait).
    pub fn observe(&mut self, f: CopyFrame) -> CopyOut {
        let s = f.screen;
        let mut out = CopyOut::default();
        if self.view.is_none() {
            self.ended = f.ended;
        } else if f.ended && !self.ended {
            return self.interrupted();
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
                    return self.interrupted();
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
        let moved_up = self.view.is_some_and(|prev| view.top() < prev.top());
        self.view = Some(view);
        self.seen_top = self.seen_top.min(view.top());
        self.top_shown = false;
        match self.cap {
            // Scrolled back as far as the history goes: its top is the view's.
            Some(cap) if view.offset == cap => {
                self.top_shown = true;
                self.seen_top = view.top();
            }
            // Further back than that: the history is larger (it grows between page trims, or
            // a slow answer was taken for its end). Forget it.
            Some(cap) if view.offset > cap => self.cap = None,
            _ => {}
        }
        self.find_trimmed_top(view, moved_up, f.now);
        self.remember(s, view);
        if self.collect.is_some() {
            return self.collect_step(view, Some(f.now));
        }
        let replaying = self.pending.is_some() || !self.queue.is_empty();
        if replaying {
            if self.pending.is_none() {
                // Replay went on hold for a scroll: resume.
                self.pending = Some(Pending {
                    top: view.top(),
                    since: Some(f.now),
                });
            }
            if let Some(out) = self.pending_step(view, f.now) {
                return out;
            }
        }
        let line = self.shown_line(view);
        if view.shows(line) {
            self.asked = None;
        } else if !self.user_view {
            out.scroll = self.ask(view, line);
        }
        if self.asked.is_some_and(|a| a.line < view.top()) {
            // Come back to see whether the history ends here.
            out.repaint_after = Some(COLLECT_RETRY);
        }
        out
    }

    /// Leave: a waiting yank was cut short.
    fn interrupted(&mut self) -> CopyOut {
        CopyOut {
            exit: true,
            cancelled: self.collect.take().map(|_| Cancelled::Interrupted),
            ..CopyOut::default()
        }
    }

    /// The frontend's clock while it draws no frame for copy mode (it skipped one): a yank's
    /// wait still runs out.
    pub fn tick(&mut self, now: f64) -> CopyOut {
        let Some(c) = &mut self.collect else {
            return CopyOut::default();
        };
        match c.deadline {
            None => c.deadline = Some(now + COLLECT_TIMEOUT),
            Some(at) if now >= at => return self.cancel(Cancelled::NotShown),
            Some(_) => {}
        }
        CopyOut {
            repaint_after: Some(COLLECT_RETRY),
            ..CopyOut::default()
        }
    }

    /// A line asked for still above the view, with no frame moving the view up for
    /// [`COLLECT_TIMEOUT`]: the history starts at the view's top (its oldest lines were
    /// dropped at its limit). The view's offset is then the history's size.
    fn find_trimmed_top(&mut self, v: View, moved_up: bool, now: f64) {
        let Some(a) = &mut self.asked else {
            return;
        };
        if a.line >= v.top() {
            a.since = None;
            return;
        }
        match a.since {
            Some(since) if !moved_up => {
                if now - since >= COLLECT_TIMEOUT {
                    self.seen_top = v.top();
                    self.cap = Some(v.offset);
                    self.top_shown = true;
                    self.asked = None;
                }
            }
            _ => a.since = Some(now),
        }
    }

    /// Ask the viewport to show `line`, once.
    fn ask(&mut self, v: View, line: i64) -> Option<ViewScroll> {
        if self.asked.is_some_and(|a| a.line == line) {
            return None;
        }
        self.asked = Some(Asked { line, since: None });
        Some(v.scroll_to(line))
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
        if self.pending.is_some() || !self.queue.is_empty() {
            if self.queue.len() < MAX_QUEUED {
                self.queue.push_back(k);
            } else if matches!(k, Char('y') | CopyKey::Enter) {
                // The yank cannot be kept: say so rather than drop it unseen.
                return self.drop_queue(true);
            }
            return out;
        }
        self.act(k, view)
    }

    /// One key, in order (not queued).
    fn act(&mut self, k: CopyKey, view: View) -> CopyOut {
        use CopyKey::{Char, Ctrl};
        let mut out = CopyOut::default();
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
            self.asked = None;
            out.scroll = self.ask(view, self.cursor.1);
        }
        // Above the rows seen, short of the history's top: where it lands is for a frame to
        // say. (Without a count lines move with the screen: nothing to wait for.)
        if self.cursor.1 < self.seen_top && view.scrolled.is_some() && !self.at_history_top(view) {
            self.pending = Some(Pending {
                top: view.top(),
                since: None,
            });
        }
        out
    }

    /// `v` shows the history's top: the alternate screen has none above it, the view is
    /// scrolled back over every row ever counted, or it is at the top found trimmed.
    fn at_history_top(&self, v: View) -> bool {
        v.alt || self.top_shown || (v.scrolled.is_some() && v.offset >= v.count)
    }

    /// Drop the queued keys (their move never landed). A yank among them (or `yank`, the key
    /// that overflowed) is cancelled: leave, and say so.
    fn drop_queue(&mut self, yank: bool) -> CopyOut {
        self.pending = None;
        let queued = std::mem::take(&mut self.queue)
            .into_iter()
            .any(|k| matches!(k, CopyKey::Char('y') | CopyKey::Enter));
        if !(yank || queued) {
            return CopyOut::default();
        }
        CopyOut {
            exit: true,
            cancelled: Some(Cancelled::Interrupted),
            ..CopyOut::default()
        }
    }

    /// A frame while a provisional move waits: settle it and replay the queue, keep waiting,
    /// or give up. `None`: settled with nothing queued (the frame goes on as usual).
    fn pending_step(&mut self, v: View, now: f64) -> Option<CopyOut> {
        let p = self.pending.as_mut()?;
        let since = *p.since.get_or_insert(now);
        let moved_up = v.top() < p.top;
        // A top found trimmed counts only once the view answered (moved up): found while it
        // never moved, it may be a slow answer, and the queue is dropped instead.
        let settled = self.cursor.1 >= self.seen_top
            || v.alt
            || (v.scrolled.is_some() && v.offset >= v.count)
            || (moved_up && self.top_shown);
        if !settled {
            if !moved_up && now - since >= COLLECT_TIMEOUT {
                return Some(self.drop_queue(false));
            }
            return Some(CopyOut {
                repaint_after: Some(COLLECT_RETRY),
                ..CopyOut::default()
            });
        }
        self.pending = None;
        // Replay up to a key that scrolls or leaves (its frame comes first), or one that is
        // provisional again.
        while let Some(k) = self.queue.pop_front() {
            let out = self.act(k, v);
            if out.exit || self.collect.is_some() {
                self.queue.clear();
                self.pending = None;
                return Some(out);
            }
            if out.scroll.is_some() || self.pending.is_some() {
                return Some(out);
            }
        }
        None
    }

    /// The user scrolled the viewport (the wheel): leave it there; the next key brings the
    /// cursor into it.
    pub fn user_scrolled(&mut self) {
        self.user_view = true;
        // A line asked for earlier is not the history's end for being left above the view.
        self.asked = None;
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
        let span = self
            .span()
            .map(|(s, e)| (s.1, e.1))
            .filter(|(s, e)| e - s < MAX_YANK_LINES);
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

    /// `y` / Enter: the selection's text and leave, once every row under it was read; else
    /// scroll to read them first. Nothing selected: leave without copying.
    fn yank(&mut self, v: View) -> CopyOut {
        let Some((start, end)) = self.span() else {
            return CopyOut {
                exit: true,
                ..CopyOut::default()
            };
        };
        if end.1 - start.1 >= MAX_YANK_LINES {
            return self.cancel(Cancelled::TooLarge);
        }
        self.collect = Some(Collect {
            first: start.1,
            deadline: None,
        });
        // No clock here: the wait starts with the next frame.
        self.collect_step(v, None)
    }

    /// A yank waiting for rows, at a key (`now: None`) or a frame.
    fn collect_step(&mut self, v: View, now: Option<f64>) -> CopyOut {
        let mut out = CopyOut::default();
        let (Some(mut c), Some((start, end))) = (self.collect, self.span()) else {
            self.collect = None;
            out.exit = true;
            return out;
        };
        let Some(first) = (start.1..=end.1).find(|l| !self.rows.contains_key(l)) else {
            self.collect = None;
            out.yank = Some(self.text(start, end));
            out.exit = true;
            return out;
        };
        if self.top_shown && first < v.top() {
            // This frame shows the history's top below the line: it was dropped.
            let gone = (first..v.top().min(end.1 + 1))
                .filter(|l| !self.rows.contains_key(l))
                .count();
            return self.cancel(Cancelled::Gone(gone));
        }
        if first != c.first {
            c = Collect {
                first,
                deadline: None,
            };
        }
        if let Some(now) = now {
            match c.deadline {
                None => c.deadline = Some(now + COLLECT_TIMEOUT),
                Some(at) if now >= at => return self.cancel(Cancelled::NotShown),
                Some(_) => {}
            }
        }
        self.collect = Some(c);
        // Centre the row half a screen below the unread one when that is out of view: the
        // unread one then shows on the top row, a whole screen of new rows.
        let ahead = first + v.rows() / 2;
        let target = if !v.shows(ahead) && ahead <= v.bottom() {
            ahead
        } else {
            first
        };
        out.scroll = self.ask(v, target);
        out.repaint_after = Some(COLLECT_RETRY);
        out
    }

    /// Leave without yanking.
    fn cancel(&mut self, why: Cancelled) -> CopyOut {
        self.collect = None;
        CopyOut {
            exit: true,
            cancelled: Some(why),
            ..CopyOut::default()
        }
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
        /// The most lines history keeps: past it, output drops the oldest (`base` counts on,
        /// as the engines' count does).
        cap: Option<usize>,
        /// How many lines it drops at once (alacritty 1; Ghostty a page).
        page: usize,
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
                cap: None,
                page: 1,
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
            if self.cap.is_some_and(|cap| self.pushed() > cap) {
                let n = self.page.min(self.pushed());
                self.lines.drain(..n);
                self.base = self.base.wrapping_add(n as u32);
                self.offset = self.offset.min(self.pushed());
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
        /// Why the yank was cancelled.
        cancelled: Option<Cancelled>,
        /// The session's process has ended.
        ended: bool,
        /// Scroll requests not delivered yet (a daemon: they land with a later frame).
        queued: Vec<ViewScroll>,
        hold: bool,
        last: CopyOut,
    }

    impl Rig {
        fn new(t: Term) -> Rig {
            Rig::with(t, true)
        }

        /// Copy mode entered on a session that had already ended.
        fn with_ended(t: Term) -> Rig {
            let mut r = Rig::with(t, true);
            r.ended = true;
            r.m = CopyMode::new();
            r.frame();
            r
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
                cancelled: None,
                ended: false,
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
            if out.cancelled.is_some() {
                self.cancelled = out.cancelled;
            }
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
                ended: self.ended,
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

        /// The cursor's absolute line (also once history dropped it).
        fn line(&self) -> i64 {
            self.m.cursor().1
        }

        /// The daemon answers the queued scrolls and one frame is drawn; later scrolls queue
        /// again.
        fn answer(&mut self) {
            for s in std::mem::take(&mut self.queued) {
                self.t.apply(s);
            }
            let out = self.observe();
            self.take(out);
        }

        /// One frame drawn `dt` seconds on, without answering the queued scrolls.
        fn later(&mut self, dt: f64) {
            self.now += dt;
            let out = self.observe();
            self.take(out);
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
    fn the_yank_gives_up_on_rows_it_cannot_reach_and_copies_nothing() {
        // Scrolled to the top, and the backend stops answering: `G` and the yank's scrolls go
        // down, unanswered.
        let mut t = Term::with_history(10, 4, 12, &["s0", "s1", "s2", "s3"]);
        t.offset = 12;
        let mut r = Rig::new(t);
        r.t.obeys = false;
        r.keys("VG");
        r.key(Char('y'));
        assert!(!r.exited, "still waiting for the rows");
        assert!(r.last.repaint_after.is_some(), "asks to be woken");
        // Keys wait too, but Escape leaves.
        let at = r.at();
        r.key(Char('k'));
        assert_eq!(r.at(), at);
        r.later(COLLECT_TIMEOUT - 0.1);
        assert!(!r.exited, "the wait began with the first frame after y");
        r.later(0.11);
        assert!(r.exited);
        assert_eq!(r.yanked, None, "no partial text on the clipboard");
        assert_eq!(
            r.cancelled,
            Some(Cancelled::NotShown),
            "not known to be gone"
        );
    }

    #[test]
    fn an_idle_pause_before_y_does_not_use_up_the_wait() {
        let mut t = Term::with_history(10, 4, 30, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 3);
        let mut r = Rig::new(t);
        r.keys("gVG");
        // The pane sat idle (no frames) for a while before `y`.
        r.now += 5.0;
        r.hold = true;
        r.key(Char('y'));
        assert!(!r.exited);
        // The frame `y` asks for comes before the daemon's answer.
        r.later(0.016);
        assert!(
            !r.exited,
            "the wait starts now, not at the last frame before y"
        );
        assert_eq!(r.yanked, None);
        r.now += 0.05;
        r.deliver();
        let mut want: Vec<String> = (0..30).map(|i| format!("h{i}")).collect();
        want.extend(["s0", "s1", "s2", "s3"].map(String::from));
        assert_eq!(r.yanked, Some(want.join("\n")));
        assert_eq!(r.cancelled, None);
    }

    #[test]
    fn a_slow_daemon_still_gives_the_whole_text() {
        let mut t = Term::with_history(10, 4, 30, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 3);
        let mut r = Rig::new(t);
        r.keys("gVG");
        r.hold = true;
        r.key(Char('y'));
        // Each answer takes 0.9 s, with a stale frame between: in all, far past one wait.
        for _ in 0..40 {
            if r.exited {
                break;
            }
            r.later(0.45);
            assert!(!r.exited, "a stale frame never ends the wait");
            r.now += 0.45;
            r.answer();
        }
        assert!(r.exited);
        assert!(r.now > 3.0 * COLLECT_TIMEOUT, "the yank outlived one wait");
        let mut want: Vec<String> = (0..30).map(|i| format!("h{i}")).collect();
        want.extend(["s0", "s1", "s2", "s3"].map(String::from));
        assert_eq!(r.yanked, Some(want.join("\n")));
    }

    // --- history trimmed at its cap ---

    /// `history` lines over a 10x4 screen, history capped there, the cursor on the screen's
    /// first row.
    fn capped(history: usize) -> Rig {
        let mut t = Term::with_history(10, 4, history, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 0);
        t.cap = Some(history);
        Rig::new(t)
    }

    #[test]
    fn the_cursor_follows_the_top_of_trimmed_history() {
        let mut r = capped(10);
        r.key(Char('g'));
        assert_eq!(r.line(), 0);
        assert_eq!(r.point(), Some((0, 0)));
        // Output drops h0..h2: the viewport, at the top already, moves down past the cursor.
        for i in 0..3 {
            r.t.output(&format!("o{i}"));
        }
        r.frame();
        assert_eq!(r.t.offset, 10);
        assert!(
            r.last.repaint_after.is_some(),
            "a frame comes back to look again"
        );
        r.later(COLLECT_TIMEOUT + 0.01);
        assert_eq!(r.line(), 3, "on the topmost line left");
        assert_eq!(r.point(), Some((0, 0)), "and drawn");
        // The history's size is known now: more output moves the cursor at once.
        r.t.output("o3");
        r.t.output("o4");
        r.frame();
        assert_eq!(r.line(), 5);
        assert_eq!(r.point(), Some((0, 0)));
        // Motions start from there.
        r.key(Char('j'));
        assert_eq!(r.line(), 6);
        assert_eq!(r.line_text(), "h6");
        assert_eq!(r.point(), Some((0, 1)));
        r.key(Char('k'));
        r.key(Char('k'));
        assert_eq!(r.line(), 5, "never above the history");
    }

    #[test]
    fn a_selection_from_trimmed_lines_yanks_what_it_still_holds() {
        // The rows under the selection were all seen: dropped from history or not, their text
        // is the selection's.
        let mut r = capped(4);
        r.keys("gVjjj");
        r.t.output("o0");
        r.t.output("o1");
        r.t.output("o2");
        r.frame();
        assert_eq!(r.point(), Some((0, 0)), "h3 is the top line left");
        r.key(Char('y'));
        assert!(r.exited);
        assert_eq!(r.yanked.as_deref(), Some("h0\nh1\nh2\nh3"));
    }

    #[test]
    fn a_yank_over_lines_trimmed_before_they_were_read_copies_nothing() {
        let mut r = capped(30);
        r.keys("gV");
        // h4, h5 drop out before anything showed them.
        for i in 0..6 {
            r.t.output(&format!("o{i}"));
        }
        r.frame();
        r.key(Char('G'));
        r.key(Char('y'));
        // Output keeps coming while the yank waits: new rows show, but the gap never fills.
        let mut frames = 0;
        while !r.exited && frames < 100 {
            r.t.output("more");
            r.later(0.05);
            frames += 1;
            assert_eq!(r.yanked, None);
        }
        assert!(r.exited, "the wait ends while output still flows");
        assert!(
            frames as f64 * 0.05 <= 2.0 * COLLECT_TIMEOUT + 0.1,
            "within a wait or two ({frames} frames)"
        );
        assert_eq!(r.yanked, None, "no partial text on the clipboard");
        // h4, h5, and h2, h3 (not held: the selection did not reach them yet when they left
        // the view; h1 was, beside the cursor), and nothing below the history's top.
        assert_eq!(r.cancelled, Some(Cancelled::Gone(4)));
    }

    #[test]
    fn once_the_top_is_known_trimmed_a_yank_over_it_stops_at_once() {
        let mut r = capped(30);
        r.keys("gV");
        for i in 0..6 {
            r.t.output(&format!("o{i}"));
        }
        r.frame();
        r.later(COLLECT_TIMEOUT + 0.01);
        r.key(Char('G'));
        r.key(Char('y'));
        assert!(r.exited);
        assert_eq!(r.yanked, None);
        assert_eq!(r.cancelled, Some(Cancelled::Gone(4)));
    }

    #[test]
    fn a_history_trimmed_a_page_at_a_time_still_yanks_in_full() {
        // Ghostty: a full history drops a page of rows at once, then grows until the next.
        let mut t = Term::with_history(10, 4, 30, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 0);
        t.cap = Some(30);
        t.page = 8;
        let mut r = Rig::new(t);
        r.key(Char('g'));
        r.t.output("o0");
        r.frame();
        r.later(COLLECT_TIMEOUT + 0.01);
        assert_eq!(r.line(), 8, "a page went: h8 is the top");
        r.keys("VG");
        // More than a screen of output, less than a page: nothing more is dropped.
        for i in 1..7 {
            r.t.output(&format!("o{i}"));
            r.frame();
        }
        r.key(Char('y'));
        assert!(r.exited);
        assert_eq!(r.cancelled, None);
        let want: Vec<String> = (0..=26).map(|i| r.t.text(i)).collect();
        assert_eq!(want[0], "h8");
        assert_eq!(want[26], "o0");
        assert_eq!(r.yanked, Some(want.join("\n")));
    }

    #[test]
    fn a_wrongly_found_top_is_forgotten_when_the_view_goes_above_it() {
        let mut t = Term::with_history(10, 4, 10, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        // From h0 (read), to s0.
        r.keys("gVGH");
        assert_eq!(r.line_text(), "s0");
        // The daemon takes over a second to answer `k`: taken for the history's end.
        r.hold = true;
        r.key(Char('k'));
        r.later(0.5);
        r.later(COLLECT_TIMEOUT + 0.1);
        assert_eq!(r.line(), 10, "held at the view's top meanwhile");
        // The answer lands: the view is above that "top", so it is forgotten, and a frame
        // scrolled back as far is not taken for the history's top either.
        r.now += 0.1;
        r.deliver();
        r.later(0.016);
        assert_eq!(r.line(), 9);
        assert_eq!(r.line_text(), "h9");
        // h4.. were never read and lie above the view: the yank reads them, not refuses.
        r.key(Char('y'));
        let want: Vec<String> = (0..10).map(|i| format!("h{i}")).collect();
        assert_eq!(r.cancelled, None);
        assert_eq!(r.yanked, Some(want.join("\n")));
    }

    #[test]
    fn the_wheel_keeps_an_unanswered_scroll_from_finding_the_top() {
        let mut t = Term::with_history(10, 4, 10, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 0);
        let mut r = Rig::new(t);
        // h0.. were seen: the cursor may stand on h9 above the view.
        r.keys("gGH");
        assert_eq!(r.line_text(), "s0");
        r.hold = true;
        r.key(Char('k'));
        r.queued.clear();
        // The user takes the viewport over: the line asked for is no longer awaited.
        r.m.user_scrolled();
        r.later(0.5);
        r.later(COLLECT_TIMEOUT + 0.1);
        assert_eq!(r.line(), 9, "still on h9: no top was found at the view's");
        // The next key starts from the view, which goes up as asked.
        r.hold = false;
        r.key(Char('k'));
        assert_eq!(r.line_text(), "h9");
        assert!(r.point().is_some());
    }

    #[test]
    fn a_yank_cut_short_by_a_resize_a_screen_switch_or_the_end_warns() {
        for cut in 0..3 {
            let mut t = Term::with_history(10, 4, 12, &["s0", "s1", "s2", "s3"]);
            t.offset = 12;
            let mut r = Rig::new(t);
            r.t.obeys = false;
            r.keys("VGy");
            assert!(!r.exited);
            let mut screen = r.t.screen();
            match cut {
                0 => screen.size.rows = 5,
                1 => screen.alt_screen = true,
                _ => {}
            }
            let out = r.m.observe(CopyFrame {
                screen: &screen,
                scrolled: Some(r.t.count()),
                ended: cut == 2,
                now: 0.1,
            });
            assert!(out.exit, "{cut}");
            assert_eq!(out.yank, None, "{cut}");
            assert_eq!(out.cancelled, Some(Cancelled::Interrupted), "{cut}");
        }
        // Not waiting: a plain exit.
        let mut r = small(&["a"], (0, 0));
        let mut screen = r.t.screen();
        screen.alt_screen = true;
        let out = r.m.observe(CopyFrame {
            screen: &screen,
            scrolled: Some(0),
            ended: false,
            now: 0.0,
        });
        assert!(out.exit);
        assert_eq!(out.cancelled, None);
        r.key(CopyKey::Escape);
    }

    #[test]
    fn the_wait_runs_out_on_ticks_when_frames_are_skipped() {
        let mut t = Term::with_history(10, 4, 12, &["s0", "s1", "s2", "s3"]);
        t.offset = 12;
        let mut r = Rig::new(t);
        r.t.obeys = false;
        r.keys("VG");
        r.hold = true;
        r.key(Char('y'));
        // Every frame skipped (the count kept moving): only the clock comes.
        assert_eq!(r.m.tick(0.2).repaint_after, Some(COLLECT_RETRY));
        assert!(r.m.tick(0.2 + COLLECT_TIMEOUT - 0.01).cancelled.is_none());
        let out = r.m.tick(0.2 + COLLECT_TIMEOUT);
        assert!(out.exit);
        assert_eq!(out.cancelled, Some(Cancelled::NotShown));
        assert_eq!(out.yank, None);
        // Not waiting: nothing.
        let mut r = small(&["a"], (0, 0));
        assert_eq!(r.m.tick(5.0), CopyOut::default());
        r.key(CopyKey::Escape);
    }

    #[test]
    fn a_selection_over_the_yank_limit_is_refused_at_once() {
        let limit = MAX_YANK_LINES as usize;
        // h0 .. h9999 and s0, the screen the last 50: `g V G k` selects h0 .. h9999, the limit.
        let term = || {
            let mut t = Term::with_history(10, 50, limit, &["s0"]);
            t.cursor = (0, 0);
            t
        };
        let mut r = Rig::new(term());
        r.keys("gVGk");
        assert_eq!(r.line_text(), format!("h{}", limit - 1));
        r.key(Char('y'));
        assert_eq!(r.cancelled, None);
        assert_eq!(r.yanked.as_ref().map(|y| y.lines().count()), Some(limit));
        // One more line: refused, nothing copied, and the rows under it were not kept.
        let mut r = Rig::new(term());
        r.keys("gVG");
        assert!(r.m.rows.len() <= 60, "held: {}", r.m.rows.len());
        r.key(Char('y'));
        assert!(r.exited);
        assert_eq!(r.yanked, None);
        assert_eq!(r.cancelled, Some(Cancelled::TooLarge));
    }

    #[test]
    fn the_notices() {
        let n = cancel_notice;
        assert_eq!(
            n(Cancelled::Gone(1)),
            "Copy cancelled: 1 line was not available"
        );
        assert_eq!(
            n(Cancelled::Gone(12)),
            "Copy cancelled: 12 lines were not available"
        );
        assert_eq!(
            n(Cancelled::NotShown),
            "Copy cancelled: the selected lines could not be read"
        );
        assert_eq!(n(Cancelled::Interrupted), "Copy cancelled");
        assert_eq!(
            n(Cancelled::TooLarge),
            "Copy cancelled: a copy takes at most 10000 lines"
        );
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
        assert_eq!(out.cancelled, None, "no yank was waiting");
    }

    #[test]
    fn an_ended_session_can_be_copied() {
        // A build logs and exits, then copy mode: the final screen stays readable.
        let mut t = Term::with_history(10, 4, 3, &["$ make", "log one", "log two", "[exited]"]);
        t.cursor = (0, 3);
        let mut r = Rig::with_ended(t);
        assert!(!r.exited, "entering on an ended pane stays");
        assert_eq!(r.point(), Some((0, 3)));
        r.keys("kk");
        assert_eq!(r.line_text(), "log one");
        r.keys("Vjy");
        assert!(r.exited);
        assert_eq!(r.cancelled, None);
        assert_eq!(r.yanked.as_deref(), Some("log one\nlog two"));
        // Rows above the screen: the scroll may go unanswered (the session is gone); the
        // wait then cancels the yank, never copying part of it.
        let mut t = Term::with_history(10, 4, 3, &["$ make", "log one", "log two", "[exited]"]);
        t.cursor = (0, 3);
        let mut r = Rig::with_ended(t);
        r.t.obeys = false;
        r.keys("Vkkkkk");
        r.key(Char('y'));
        assert!(!r.exited);
        r.later(0.5);
        r.later(COLLECT_TIMEOUT);
        assert!(r.exited);
        assert_eq!(r.yanked, None);
        assert!(r.cancelled.is_some());
    }

    #[test]
    fn a_session_ending_while_a_yank_waits_warns() {
        let mut t = Term::with_history(10, 4, 12, &["s0", "s1", "s2", "s3"]);
        t.offset = 12;
        let mut r = Rig::new(t);
        r.t.obeys = false;
        r.keys("VGy");
        assert!(!r.exited, "waiting for rows");
        r.ended = true;
        r.later(0.05);
        assert!(r.exited);
        assert_eq!(r.yanked, None);
        assert_eq!(r.cancelled, Some(Cancelled::Interrupted));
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
        // Two k's before the daemon's answer: the second waits for the first's frame, then
        // moves on from there.
        r.keys("kk");
        r.deliver();
        assert_eq!(r.line_text(), "h8");
        assert!(r.point().is_some());
        r.key(Char('k'));
        assert_eq!(r.line_text(), "h7");
    }

    // --- keys typed before a provisional move's frame (Codex review) ---

    /// 100 lines of history over `s0..s3`, the cursor on the screen's last row.
    fn hundred() -> Rig {
        let mut t = Term::with_history(10, 4, 100, &["s0", "s1", "s2", "s3"]);
        t.cursor = (0, 3);
        Rig::new(t)
    }

    fn hundred_text() -> String {
        let mut want: Vec<String> = (0..100).map(|i| format!("h{i}")).collect();
        want.extend(["s0", "s1", "s2", "s3"].map(String::from));
        want.join("\n")
    }

    #[test]
    fn g_v_shift_g_y_typed_before_gs_frame_yanks_everything() {
        let mut r = hundred();
        r.hold = true;
        r.keys("gVGy");
        assert!(!r.exited, "V, G and y wait for g's frame");
        assert_eq!(r.yanked, None);
        r.deliver();
        assert!(r.exited);
        assert_eq!(r.cancelled, None);
        assert_eq!(r.yanked, Some(hundred_text()));
    }

    #[test]
    fn typed_ahead_over_a_slow_daemon_still_yanks_everything() {
        let mut r = hundred();
        r.hold = true;
        r.keys("gVGy");
        for _ in 0..400 {
            if r.exited {
                break;
            }
            r.later(0.05);
            r.now += 0.05;
            r.answer();
        }
        assert!(r.exited);
        assert_eq!(r.cancelled, None);
        assert_eq!(r.yanked, Some(hundred_text()));
    }

    #[test]
    fn a_move_whose_frame_never_comes_drops_the_queue_and_a_yank_warns() {
        let mut r = hundred();
        r.hold = true;
        r.keys("gVGy");
        r.queued.clear();
        r.later(0.5);
        assert!(!r.exited, "still waiting");
        r.later(COLLECT_TIMEOUT);
        assert!(r.exited);
        assert_eq!(r.yanked, None, "never a shorter text");
        assert_eq!(r.cancelled, Some(Cancelled::Interrupted));
        // Without a yank queued: the keys go, copy mode stays.
        let mut r = hundred();
        r.hold = true;
        r.keys("gVj");
        r.queued.clear();
        r.later(0.5);
        r.later(COLLECT_TIMEOUT);
        assert!(!r.exited);
        assert_eq!(r.cancelled, None);
        assert_eq!(r.m.selecting(), None, "V was dropped");
        r.hold = false;
        r.keys("Vy");
        assert!(r.exited);
        assert_eq!(r.cancelled, None);
    }

    #[test]
    fn escape_leaves_at_once_while_keys_wait() {
        let mut r = hundred();
        r.hold = true;
        r.keys("gVG");
        r.key(CopyKey::Escape);
        assert!(r.exited);
        assert_eq!(r.yanked, None);
        assert_eq!(r.cancelled, None);
    }

    #[test]
    fn the_queue_holds_a_bounded_number_of_keys() {
        let mut r = hundred();
        r.hold = true;
        r.key(Char('g'));
        for _ in 0..MAX_QUEUED + 8 {
            r.key(Char('j'));
        }
        r.deliver();
        assert_eq!(
            r.line(),
            MAX_QUEUED as i64,
            "the keys past the bound were dropped"
        );
        assert!(!r.exited);
        // A yank past the bound cannot be kept: it cancels with a warning.
        let mut r = hundred();
        r.hold = true;
        r.keys("gV");
        for _ in 0..MAX_QUEUED - 1 {
            r.key(Char('j'));
        }
        r.key(Char('y'));
        assert!(r.exited);
        assert_eq!(r.yanked, None);
        assert_eq!(r.cancelled, Some(Cancelled::Interrupted));
    }

    #[test]
    fn typed_ahead_over_a_trimmed_history_waits_for_its_top_then_yanks_everything() {
        let mut r = capped(30);
        for i in 0..5 {
            r.t.output(&format!("o{i}"));
        }
        r.frame();
        r.hold = true;
        r.keys("gVGy");
        // g's frame lands, but the view at the top is short of the count (rows were
        // dropped): the top is found by the 1 s rule, then the keys replay.
        r.deliver();
        assert!(!r.exited);
        r.later(COLLECT_TIMEOUT + 0.01);
        r.frame();
        assert!(r.exited);
        assert_eq!(r.cancelled, None);
        let want: Vec<String> = (0..r.t.lines.len()).map(|i| r.t.text(i)).collect();
        assert_eq!(want[0], "h5");
        assert_eq!(r.yanked, Some(want.join("\n")));
    }

    #[test]
    fn at_the_history_top_nothing_waits() {
        let mut t = Term::with_history(10, 4, 10, &["s0", "s1", "s2", "s3"]);
        t.offset = 10;
        let mut r = Rig::new(t);
        r.hold = true;
        r.keys("gVjy");
        assert!(r.exited);
        assert_eq!(
            r.yanked.as_deref(),
            Some(
                "h0
h1"
            )
        );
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

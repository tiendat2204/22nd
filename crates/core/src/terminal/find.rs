//! Cmd+F find in the terminal, without the bar's drawing: the debounced search against the
//! backend, the matches and the current one, and the highlight spans. A frontend draws the bar
//! and feeds each frame's inputs in a [`FindFrame`]; [`FindBar::update`] answers with what the
//! terminal view should do and when the next frame is due.
//!
//! Search goes through `Backend::search` (the whole scrollback when the backend owns the
//! session) and falls back to [`search_screen`] over the mirrored visible screen when it
//! cannot see the scrollback (the daemon mirror). Match lines are relative to the live screen
//! and stale after output, so the search is re-run (debounced) whenever the screen changes
//! while the bar is open; it never scrolls on such a re-run, only when the user asks (typing,
//! next/prev, case toggle).

use std::hash::{Hash, Hasher};
use std::time::Duration;

use twenty2nd_client::{Backend, SearchPoll, SearchResult};
use twenty2nd_proto::SessionId;
use twenty2nd_term::{Match, Screen, SearchOpts};

use crate::commands::Platform;

/// Quiet time after a query change or new output before searching again, in seconds.
pub const DEBOUNCE: f64 = 0.15;
/// Under continuous output the debounce would never fire: search at least this often, in
/// seconds.
pub const MAX_WAIT: f64 = 1.0;
/// The backend returns at most this many matches; hitting it shows "1000+".
pub const CAP: usize = 1000;

/// A search that comes back lost is asked again this long after, at most `LOST_RETRIES`
/// times in a row (a backend that stays away is not hammered).
pub const LOST_RETRY: f64 = 1.0;
pub const LOST_RETRIES: u8 = 5;

/// The shortest frame a bar asks for. The clock is `f64` seconds, so a frame a rounding error
/// short of a deadline would ask for a zero wait and find the deadline still ahead, again and
/// again (a busy loop; forever on a test clock that does not move by itself).
pub const MIN_WAIT: Duration = Duration::from_millis(1);

/// What a frame of the bar asks the terminal view to do.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// Close the bar and give the terminal the keyboard.
    pub close: bool,
    /// The viewport was scrolled: fetch the screen again.
    pub scrolled: bool,
    /// The bar was pressed on this frame (a pane that does not have the focus should take it).
    pub pressed: bool,
}

/// One frame's inputs, read by the frontend before the terminal handles its input.
///
/// Contract for a frontend: build one per frame the bar is drawn and pass it to
/// [`FindBar::update`] before the terminal handles that frame's input. Frames the bar is not
/// drawn in are not reported through here: call [`FindBar::hidden`] instead.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct FindFrame {
    /// The frame's time: the frontend's monotonic seconds (any origin, never going back; the
    /// same clock across frames and bars).
    pub now: f64,
    /// This pane has the keyboard.
    pub focused: bool,
    /// Next (`true`) or previous (`false`) match was asked for on this frame.
    pub nav: Option<bool>,
    /// Escape: close the bar.
    pub close: bool,
    /// The frame carries input of the user's (keys, text, wheel, pointer) left after the bar
    /// took its own keys: a move of the scrollback right after it is not output.
    pub user_input: bool,
}

/// What [`FindBar::update`] asks of the frontend.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FindUpdate {
    pub outcome: Outcome,
    /// Draw another frame after this long (a pending debounced search, a lost search's retry).
    pub repaint_after: Option<Duration>,
}

/// A search the backend is still answering.
struct Inflight {
    ticket: u64,
    /// The query changed: select the match nearest the live screen and scroll to it.
    fresh: bool,
}

pub struct FindBar {
    query: String,
    case_sensitive: bool,
    matches: Vec<Match>,
    current: Option<usize>,
    /// Scrollback rows when `matches` were found (0 for the visible-only fallback).
    history: u32,
    /// Query and case flag last sent to the backend.
    requested: (String, bool),
    inflight: Option<Inflight>,
    /// The backend cannot search the scrollback: `matches` cover the visible screen only.
    visible_only: bool,
    /// Hash of the screen last frame (see [`fingerprint`]).
    seen: (String, bool, Option<u64>),
    /// Hash of the screen the current `matches` were found on.
    fingerprint: Option<u64>,
    /// When the pending re-search first / most recently became due (the frontend's seconds).
    pending_first: Option<f64>,
    pending_last: f64,
    /// The field should take focus on its next draw.
    want_focus: bool,
    /// The user clicked the terminal: it types into the PTY again while the bar stays open.
    terminal_typing: bool,
    /// This pane had the keyboard last frame (false after [`FindBar::hidden`]).
    was_focused: bool,
    /// The pane lost the keyboard while the field had it: give the field back on return.
    restore_field: bool,
    /// Scrollback position last frame, and frames to go before a move of it counts as output
    /// rather than the user's own scrolling.
    last_offset: u32,
    /// The backend's count of rows scrolled into history at the last frame, when it has one.
    last_scrolled: Option<u32>,
    /// Hash of the cells shown while scrolled back (the fallback without that count).
    last_view: Option<u64>,
    recent_input: u8,
    /// Output seen while scrolled back (the viewport stays on its text, so the fingerprint
    /// cannot see it), and the count the current matches were found at.
    output_rev: u64,
    searched_rev: u64,
    /// The last search was lost (reconnect, takeover): the old matches stay, shown as `…`,
    /// until the retry answers. When it was lost (NaN: not stamped yet) and how many times
    /// in a row.
    lost_at: Option<f64>,
    lost: u8,
    /// Whose find-next / find-previous keys apply.
    platform: Platform,
}

impl Default for FindBar {
    fn default() -> Self {
        Self::new()
    }
}

impl FindBar {
    pub fn new() -> Self {
        Self::on(Platform::CURRENT)
    }

    /// A bar that takes `p`'s find-next / find-previous keys.
    pub fn on(platform: Platform) -> Self {
        Self {
            platform,
            query: String::new(),
            case_sensitive: false,
            matches: Vec::new(),
            current: None,
            history: 0,
            requested: (String::new(), false),
            inflight: None,
            visible_only: false,
            seen: (String::new(), false, None),
            fingerprint: None,
            pending_first: None,
            pending_last: 0.0,
            want_focus: true,
            terminal_typing: false,
            was_focused: true,
            restore_field: false,
            last_offset: 0,
            last_scrolled: None,
            last_view: None,
            recent_input: 0,
            output_rev: 0,
            searched_rev: 0,
            lost_at: None,
            lost: 0,
        }
    }

    pub fn matches(&self) -> &[Match] {
        &self.matches
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// Cmd+F again: put the cursor back in the field.
    pub fn focus_field(&mut self) {
        self.want_focus = true;
        self.terminal_typing = false;
    }

    /// The terminal was clicked: keys go to the PTY, the bar stays.
    pub fn terminal_clicked(&mut self) {
        self.terminal_typing = true;
        self.want_focus = false;
    }

    /// True while keys belong to the terminal (the field does not have them).
    pub fn terminal_has_keys(&self) -> bool {
        self.terminal_typing
    }

    /// The query field's text, for the frontend's text field.
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn query_mut(&mut self) -> &mut String {
        &mut self.query
    }

    /// The match-case toggle.
    pub fn case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    pub fn case_sensitive_mut(&mut self) -> &mut bool {
        &mut self.case_sensitive
    }

    /// The matches cover the visible screen only (the backend cannot search the scrollback).
    pub fn visible_only(&self) -> bool {
        self.visible_only
    }

    /// The field should take the keyboard on this draw; true once.
    pub fn want_focus_take(&mut self) -> bool {
        std::mem::take(&mut self.want_focus)
    }

    /// The field took the keyboard: keys no longer go to the terminal.
    pub fn field_gained_focus(&mut self) {
        self.terminal_typing = false;
    }

    /// The last search found nothing for a non-empty query (the counter shows faint).
    pub fn found_nothing(&self) -> bool {
        self.matches.is_empty() && !self.requested.0.is_empty()
    }

    /// Whose find-next / find-previous keys apply.
    pub fn platform(&self) -> Platform {
        self.platform
    }

    /// The user moved the scrollback from outside the view (G5's scroll chords): the next
    /// frames' offset change is theirs, not output, as for the wheel's
    /// [`FindFrame::user_input`].
    pub fn note_user_input(&mut self) {
        self.recent_input = 3;
    }

    /// Frames left before a scrollback move counts as output again.
    #[cfg(test)]
    pub(crate) fn recent_input(&self) -> u8 {
        self.recent_input
    }

    /// Output seen while scrolled back, for other crates' tests that fake it.
    #[cfg(any(test, feature = "test-util"))]
    pub fn output_rev_mut(&mut self) -> &mut u64 {
        &mut self.output_rev
    }

    /// "3/41", "0 results", "1000+" (capped), "…" while the first answer is awaited; nothing
    /// for an empty query. A trailing `*` marks a visible-screen-only search.
    pub fn counter(&self) -> String {
        if self.query.is_empty() {
            return String::new();
        }
        if self.inflight.as_ref().is_some_and(|i| i.fresh) || self.lost_at.is_some() {
            return "…".to_owned();
        }
        let text = counter_text(&self.requested.0, self.matches.len(), self.current);
        if self.visible_only && !self.matches.is_empty() {
            format!("{text}*")
        } else {
            text
        }
    }

    /// The query or case flag differs from what was last searched.
    fn query_stale(&self) -> bool {
        self.requested != (self.query.clone(), self.case_sensitive)
    }

    /// Position of the current match that output does not move.
    fn anchor(&self) -> Option<i64> {
        let m = self.matches.get(self.current?)?;
        Some(i64::from(m.line) + i64::from(self.history))
    }

    fn step(&mut self, forward: bool) {
        let n = self.matches.len();
        if n == 0 {
            return;
        }
        let c = self.current.unwrap_or(n - 1);
        self.current = Some(if forward {
            (c + 1) % n
        } else {
            (c + n - 1) % n
        });
    }

    /// Scroll to the current match; `true` when the viewport was asked to move.
    fn scroll_to_current(&self, backend: &dyn Backend, id: SessionId) -> bool {
        self.current
            .and_then(|c| self.matches.get(c))
            .is_some_and(|m| backend.scroll_to(id, m.line, self.history))
    }

    /// Ask for a search of the current query. `fresh`: the query changed. The answer is
    /// applied now (visible-only fallback, in-process) or by a later `update`.
    fn begin_search(&mut self, backend: &dyn Backend, id: SessionId, screen: &Screen, fresh: bool) {
        let opts = SearchOpts {
            case_sensitive: self.case_sensitive,
        };
        self.requested = (self.query.clone(), self.case_sensitive);
        self.pending_first = None;
        self.inflight = None;
        self.lost_at = None;
        if fresh {
            self.lost = 0;
        }
        self.searched_rev = self.output_rev;
        if self.query.is_empty() {
            self.apply(SearchResult::default(), true, None);
            self.fingerprint = fingerprint(screen, self.visible_only);
            return;
        }
        match backend.search_start(id, &self.query, opts) {
            Some(ticket) => {
                self.visible_only = false;
                self.fingerprint = fingerprint(screen, false);
                self.inflight = Some(Inflight { ticket, fresh });
            }
            None => {
                self.visible_only = true;
                let result = SearchResult {
                    matches: search_screen(screen, &self.query, opts),
                    history: 0,
                };
                self.fingerprint = fingerprint(screen, true);
                self.apply(result, fresh, None);
            }
        }
    }

    /// Take a search result. A fresh one selects the match nearest the live screen; a refresh
    /// keeps the selection on the same text (its absolute position) however much output moved
    /// the live-relative lines.
    ///
    /// `scrolled`: the backend's count of rows scrolled into history now (the count the screen
    /// being shown was taken at). The answer's lines are relative to the count it was found at,
    /// which may be older (in-process: rows landed since the scan) or newer (the daemon scans
    /// rows its mirrored screen has not shown yet): move them to `scrolled`, and track output
    /// from there, so that no row is counted twice or missed.
    fn apply(&mut self, mut result: SearchResult, fresh: bool, scrolled: Option<u32>) {
        if let Some(now) = scrolled.filter(|_| !self.visible_only) {
            let ahead = result.history.wrapping_sub(now) as i32;
            for m in &mut result.matches {
                m.line = m.line.saturating_add(ahead);
                m.end_line = m.end_line.saturating_add(ahead);
            }
            result.history = now;
            self.last_scrolled = Some(now);
        }
        let anchor = if fresh { None } else { self.anchor() };
        self.matches = result.matches;
        self.history = result.history;
        let n = self.matches.len();
        self.current = match (n, anchor) {
            (0, _) => None,
            (_, Some(a)) => (0..n).min_by_key(|&i| {
                let abs = i64::from(self.matches[i].line) + i64::from(self.history);
                (abs - a).abs()
            }),
            _ => Some(n - 1),
        };
    }

    /// Collect the backend's answer to the search in flight. Returns whether the viewport
    /// scrolled (a fresh search scrolls to its first match).
    fn poll(&mut self, backend: &dyn Backend, id: SessionId) -> bool {
        let Some(inflight) = &self.inflight else {
            return false;
        };
        let (ticket, fresh) = (inflight.ticket, inflight.fresh);
        let result = match backend.search_poll(id, ticket) {
            SearchPoll::Pending => return false,
            SearchPoll::Ready(r) => r,
            // Replaced or lost (a reconnect, a daemon takeover): keep what was found, show it
            // as pending and ask again shortly, rather than claiming "0 results".
            SearchPoll::Lost => {
                self.inflight = None;
                if fresh {
                    // Another query's hits must not stay highlighted.
                    self.matches.clear();
                    self.current = None;
                }
                self.lost += 1;
                if self.lost <= LOST_RETRIES {
                    self.lost_at = Some(f64::NAN);
                }
                return false;
            }
        };
        self.lost = 0;
        self.inflight = None;
        self.apply(result, fresh, backend.scrolled_rows(id));
        fresh && self.scroll_to_current(backend, id)
    }

    /// Next/previous match. While the typed query has not been searched yet this starts that
    /// search (which then selects its first match) instead.
    pub fn navigate(
        &mut self,
        forward: bool,
        backend: &dyn Backend,
        id: SessionId,
        screen: &Screen,
    ) -> bool {
        if self.query_stale() {
            self.begin_search(backend, id, screen, true);
            return self.poll(backend, id);
        }
        self.step(forward);
        self.scroll_to_current(backend, id)
    }

    /// The bar stopped being drawn: its pane unmounted, its tab, group or worktree was switched
    /// away, or the frontend skipped drawing it for a frame or more. It counts as not focused
    /// meanwhile, so if its field had the keys, the field gets them back once the pane is drawn
    /// focused again. Idempotent, and it makes no difference on a bar that has not had its
    /// first [`FindBar::update`] yet.
    ///
    /// Contract for a frontend: call it when the bar's pane goes out of view, at the latest
    /// before the next [`FindBar::update`] after the gap. A frontend with a frame counter (egui's
    /// `cumulative_pass_nr`) calls it when the counter skipped since the bar's last update; a
    /// retained-mode one (gpui) calls it when the pane unmounts or its tab is switched away,
    /// not merely because a cached view was not re-rendered while still on screen.
    pub fn hidden(&mut self) {
        if self.was_focused && !self.terminal_typing {
            self.restore_field = true;
        }
        self.was_focused = false;
    }

    /// Which pane has the keyboard changes with groups, tabs and worktrees. A pane that lost it
    /// while its field had the keys gets the field back on return (also after not being drawn
    /// at all meanwhile, e.g. on another tab: see [`Self::hidden`]).
    fn track_focus(&mut self, focused: bool) {
        if self.was_focused && !focused && !self.terminal_typing {
            self.restore_field = true;
        }
        if focused && !self.was_focused && self.restore_field {
            self.restore_field = false;
            self.want_focus = true;
        }
        self.was_focused = focused;
    }

    /// Output arriving while the view is scrolled back leaves the viewport on its text (the
    /// fingerprint of a scrolled view is `None`). With a backend that counts the rows ever
    /// scrolled into history, a rise of that count is output, also once the scrollback is full
    /// and the display offset stops growing: rebase the hits (every live-relative line moves up
    /// by the rows added) and search again, which drops what was evicted. In-process and the
    /// daemon mirror (protocol 6) both have it. A row rewritten in place adds no row to history:
    /// while scrolled back with the count unmoved, a change of the shown cells (their
    /// fingerprint) searches again too. Without the count (a mirror before its first
    /// update), output is a rise of the offset, or a change of the shown cells,
    /// that no input of the user's explains: search again on it and let the history each
    /// result carries rebase the selection. `user_input`: the frame carries input of the
    /// user's (see [`FindFrame::user_input`]).
    fn track_output(
        &mut self,
        user_input: bool,
        backend: &dyn Backend,
        id: SessionId,
        screen: &Screen,
    ) {
        if user_input {
            self.recent_input = 3;
        }
        let quiet = self.recent_input == 0;
        self.recent_input = self.recent_input.saturating_sub(1);
        let offset = u32::try_from(screen.display_offset).unwrap_or(u32::MAX);
        let scrolled = backend.scrolled_rows(id);
        if let Some(now) = scrolled {
            // Signed: a takeover restarts the daemon's count lower.
            let rows = self
                .last_scrolled
                .map_or(0, |last| now.wrapping_sub(last) as i32);
            if rows > 0 && !self.visible_only {
                self.rebase(rows as u32);
                if offset > 0 {
                    self.output_rev += 1;
                }
            } else if rows < 0 {
                // The count restarted (the session moved to a new daemon), not the rows: the
                // lines stay, their anchor moves to the new count. Search again to be sure.
                self.history = self.history.wrapping_add(rows as u32);
                self.output_rev += 1;
            }
            self.last_scrolled = Some(now);
            // The count only sees rows going into history: a row rewritten in place on the
            // screen shown (a progress bar, a full-screen redraw) leaves it still. While
            // scrolled back, a change of the shown cells with the count unmoved is that.
            let view = (quiet && offset > 0 && !self.visible_only).then(|| view_hash(screen));
            if rows == 0 && view.is_some() && self.last_view.is_some() && view != self.last_view {
                self.output_rev += 1;
            }
            self.last_view = view;
        } else if quiet && !self.visible_only {
            if self.last_offset > 0 && offset > self.last_offset {
                self.rebase(offset - self.last_offset);
                self.output_rev += 1;
            }
            let view = (offset > 0).then(|| view_hash(screen));
            if view.is_some() && self.last_view.is_some() && view != self.last_view {
                self.output_rev += 1;
            }
            self.last_view = view;
        } else {
            self.last_view = None;
        }
        self.last_offset = offset;
    }

    /// `rows` more rows went into history: the same texts sit that many lines higher.
    fn rebase(&mut self, rows: u32) {
        let rows = i32::try_from(rows).unwrap_or(i32::MAX);
        for m in &mut self.matches {
            m.line = m.line.saturating_sub(rows);
            m.end_line = m.end_line.saturating_sub(rows);
        }
        self.history = self.history.wrapping_add(rows as u32);
    }

    /// Debounce and search for this frame; runs before the terminal handles input. Returns
    /// the [`Outcome`] (whether the viewport scrolled, or the bar closes) and when the next
    /// frame is due.
    pub fn update(
        &mut self,
        frame: FindFrame,
        backend: &dyn Backend,
        id: SessionId,
        screen: &Screen,
    ) -> FindUpdate {
        let now = frame.now;
        let mut out = Outcome::default();
        let mut repaint_after: Option<Duration> = None;
        let mut repaint = |d: Duration| {
            let d = d.max(MIN_WAIT);
            repaint_after = Some(repaint_after.map_or(d, |r| r.min(d)));
        };
        self.track_focus(frame.focused);
        if frame.close {
            out.close = true;
            return FindUpdate {
                outcome: out,
                repaint_after: None,
            };
        }
        let nav = frame.nav;

        // Output first: Enter steps through (and scrolls to) lines that already account for
        // the rows that landed since the last frame.
        self.track_output(frame.user_input, backend, id, screen);
        out.scrolled |= self.poll(backend, id);
        if let Some(forward) = nav {
            out.scrolled |= self.navigate(forward, backend, id, screen);
        }
        if self.lost_at.is_some_and(f64::is_nan) {
            self.lost_at = Some(now);
        }

        // Real debounce: every change (typing, output) restarts the quiet period, but a search
        // never waits longer than MAX_WAIT since the first unsearched change.
        let fp = fingerprint(screen, self.visible_only).or(self.fingerprint);
        let sig = (
            self.query.clone(),
            self.case_sensitive,
            fp.map(|f| f ^ self.output_rev),
        );
        if sig != self.seen {
            self.seen = sig;
            self.pending_last = now;
            self.pending_first.get_or_insert(now);
        }
        let lost_due = self.lost_at.is_some_and(|t| now - t >= LOST_RETRY);
        if let Some(t) = self.lost_at.filter(|_| !lost_due) {
            repaint(Duration::from_secs_f64((LOST_RETRY - (now - t)).max(0.0)));
        }
        let dirty = self.query_stale()
            || fp != self.fingerprint
            || self.output_rev != self.searched_rev
            || lost_due;
        if dirty {
            let first = *self.pending_first.get_or_insert(now);
            if now - self.pending_last >= DEBOUNCE || now - first >= MAX_WAIT {
                let fresh = self.query_stale();
                self.begin_search(backend, id, screen, fresh);
                out.scrolled |= self.poll(backend, id);
            } else {
                let wait = (DEBOUNCE - (now - self.pending_last)).min(MAX_WAIT - (now - first));
                repaint(Duration::from_secs_f64(wait.max(0.0)));
            }
        } else {
            self.pending_first = None;
        }
        if out.scrolled {
            // Our own scroll moves the offset: not output.
            self.recent_input = 3;
            // The scrolled screen is what the matches were found on.
            if let Some(s) = backend.screen(id) {
                self.fingerprint = fingerprint(&s, self.visible_only);
                self.seen.2 = self.fingerprint;
            }
        }
        FindUpdate {
            outcome: out,
            repaint_after,
        }
    }
}

/// "3/41", "0 results" or "1000+" (capped); empty for an empty query.
pub fn counter_text(query: &str, n: usize, current: Option<usize>) -> String {
    if query.is_empty() {
        String::new()
    } else if n == 0 {
        "0 results".to_owned()
    } else if n >= CAP {
        format!("{CAP}+")
    } else {
        format!("{}/{n}", current.map_or(1, |c| c + 1))
    }
}

/// Hash of what shows on `screen`, to notice output while the bar is open. A full-buffer
/// search keeps its lines valid while the user scrolls, so scrolling must not look like
/// output: the offset is not hashed, and a scrolled-back view reports `None` (unchanged until
/// it is back at the live screen). The visible-only fallback searches what is shown, so there
/// the offset counts.
pub fn fingerprint(screen: &Screen, visible_only: bool) -> Option<u64> {
    if !visible_only && screen.display_offset > 0 {
        return None;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    if visible_only {
        screen.display_offset.hash(&mut h);
    }
    screen.size.cols.hash(&mut h);
    screen.size.rows.hash(&mut h);
    for c in &screen.cells {
        c.ch.hash(&mut h);
        c.zerowidth.hash(&mut h);
    }
    Some(h.finish())
}

/// Hash of the cells shown, whatever the offset.
pub fn view_hash(screen: &Screen) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for c in &screen.cells {
        c.ch.hash(&mut h);
        c.zerowidth.hash(&mut h);
    }
    h.finish()
}

/// A run of highlighted cells on one viewport row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub row: u16,
    pub col_start: u16,
    /// Exclusive.
    pub col_end: u16,
    pub current: bool,
}

/// The viewport spans of `matches` (live-screen lines) when the view is scrolled back
/// `display_offset` rows; a match across a soft wrap gives one span per row. Rows outside the
/// viewport are dropped.
pub fn spans(
    matches: &[Match],
    current: Option<usize>,
    display_offset: usize,
    rows: u16,
    cols: u16,
) -> Vec<Span> {
    let mut out = Vec::new();
    for (i, m) in matches.iter().enumerate() {
        for line in m.line..=m.end_line {
            let row = line + display_offset as i32;
            if row < 0 || row >= i32::from(rows) {
                continue;
            }
            let col_start = if line == m.line { m.col_start } else { 0 };
            let col_end = if line == m.end_line { m.col_end } else { cols };
            if col_start < col_end {
                out.push(Span {
                    row: row as u16,
                    col_start,
                    col_end,
                    current: current == Some(i),
                });
            }
        }
    }
    out
}

/// A folded character and the cell it came from.
struct Ch {
    c: char,
    row: u16,
    col: u16,
    width: u16,
    first: bool,
}

pub fn fold(c: char, case_sensitive: bool, out: &mut Vec<char>) {
    use unicode_normalization::UnicodeNormalization;
    for d in std::iter::once(c).nfd() {
        if case_sensitive {
            out.push(d);
        } else {
            out.extend(d.to_lowercase());
        }
    }
}

/// Search only the visible `screen` (backends that cannot see the scrollback). Same semantics
/// as `Session::search`: lines relative to the live screen, soft-wrapped rows joined,
/// NFD-folded, non-overlapping, newest [`CAP`] matches, top to bottom.
pub fn search_screen(screen: &Screen, query: &str, opts: SearchOpts) -> Vec<Match> {
    let mut needle = Vec::new();
    for c in query.chars() {
        fold(c, opts.case_sensitive, &mut needle);
    }
    if needle.is_empty() {
        return Vec::new();
    }
    let cols = (screen.size.cols as usize).max(1);
    let rows = screen.cells.len() / cols;
    let mut found = Vec::new();
    let mut row = 0;
    while row < rows {
        let mut hay: Vec<Ch> = Vec::new();
        let mut last = row;
        loop {
            for (col, cell) in screen.cells[last * cols..(last + 1) * cols]
                .iter()
                .enumerate()
            {
                if cell.wide_spacer {
                    continue;
                }
                let mut chars = Vec::new();
                for c in std::iter::once(cell.ch).chain(cell.zerowidth.iter().copied()) {
                    fold(c, opts.case_sensitive, &mut chars);
                }
                for (k, c) in chars.into_iter().enumerate() {
                    hay.push(Ch {
                        c,
                        row: last as u16,
                        col: col as u16,
                        width: if cell.wide { 2 } else { 1 },
                        first: k == 0,
                    });
                }
            }
            let wraps = screen.wrapped.get(last).copied().unwrap_or(false);
            if wraps && last + 1 < rows {
                last += 1;
            } else {
                break;
            }
        }
        while hay.last().is_some_and(|c| c.c == ' ') {
            hay.pop();
        }
        let offset = screen.display_offset as i32;
        let mut i = 0;
        while i + needle.len() <= hay.len() {
            let hit = hay[i].first
                && hay[i..i + needle.len()]
                    .iter()
                    .zip(&needle)
                    .all(|(h, n)| h.c == *n);
            if hit {
                let (a, z) = (&hay[i], &hay[i + needle.len() - 1]);
                found.push(Match {
                    line: i32::from(a.row) - offset,
                    col_start: a.col,
                    col_end: z.col + z.width,
                    end_line: i32::from(z.row) - offset,
                });
                i += needle.len();
            } else {
                i += 1;
            }
        }
        row = last + 1;
    }
    if found.len() > CAP {
        found.drain(..found.len() - CAP);
    }
    found
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::sync::Mutex;

    use twenty2nd_client::{ConnectionState, SearchPoll, SearchResult, Wakeup};
    use twenty2nd_proto::{SessionDetail, SessionInfo, SpawnSpec};
    use twenty2nd_term::Size;

    use super::*;
    use crate::fake_backend::{blank_screen, lock, FakeBackend};

    const SESSION: SessionId = 7;

    /// The fake plus an async `search_start`/`search_poll` (canned `scrollback` matches, or
    /// the visible screen's), counted, and a log of `scroll_to`. `plain` makes it a backend
    /// that cannot search the scrollback.
    struct Probe {
        inner: Arc<FakeBackend>,
        searches: AtomicUsize,
        scrollback: Mutex<Option<Vec<Match>>>,
        history: AtomicU32,
        plain: bool,
        /// While set, `search_poll` stays pending.
        hold: AtomicBool,
        ticket: AtomicU64,
        ready: Mutex<Option<(u64, SearchResult)>>,
        scrolled_to: Mutex<Vec<i32>>,
        /// While set, a search's answer is lost (a reconnect).
        lose: AtomicBool,
        /// What `scrolled_rows` reports (`None`: a backend without the count). In-process it
        /// moves with `history`; a daemon mirror's lags the daemon's own count.
        scrolled: Mutex<Option<u32>>,
    }

    impl Probe {
        /// In-process: `rows` scrolled so far, seen by the counter and by the next search.
        fn count(&self, rows: u32) {
            self.history.store(rows, Ordering::SeqCst);
            *lock(&self.scrolled) = Some(rows);
        }
    }

    impl twenty2nd_client::Backend for Probe {
        fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
            self.inner.spawn(spec, size)
        }
        fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>> {
            self.inner.sessions()
        }
        fn attach(&self, id: SessionId) -> anyhow::Result<()> {
            self.inner.attach(id)
        }
        fn detach(&self, id: SessionId) {
            self.inner.detach(id)
        }
        fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()> {
            self.inner.write(id, bytes)
        }
        fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()> {
            self.inner.resize(id, size)
        }
        fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
            self.inner.scroll(id, lines)
        }
        fn kill(&self, id: SessionId) -> anyhow::Result<()> {
            self.inner.kill(id)
        }
        fn search_start(&self, id: SessionId, q: &str, opts: SearchOpts) -> Option<u64> {
            if self.plain {
                return None;
            }
            self.searches.fetch_add(1, Ordering::SeqCst);
            let matches = lock(&self.scrollback)
                .clone()
                .unwrap_or_else(|| search_screen(&self.inner.screen(id).unwrap(), q, opts));
            let ticket = self.ticket.fetch_add(1, Ordering::SeqCst) + 1;
            let history = self.history.load(Ordering::SeqCst);
            *lock(&self.ready) = Some((ticket, SearchResult { matches, history }));
            Some(ticket)
        }
        fn search_poll(&self, _: SessionId, ticket: u64) -> SearchPoll {
            if self.hold.load(Ordering::SeqCst) {
                return SearchPoll::Pending;
            }
            if self.lose.load(Ordering::SeqCst) {
                *lock(&self.ready) = None;
                return SearchPoll::Lost;
            }
            let mut ready = lock(&self.ready);
            match ready.take() {
                Some((t, r)) if t == ticket => SearchPoll::Ready(r),
                other => {
                    *ready = other;
                    SearchPoll::Lost
                }
            }
        }
        /// Logs the live line it lands on: `line` moved by the rows counted since `history`.
        fn scroll_to(&self, _: SessionId, line: i32, history: u32) -> bool {
            let now = self.history.load(Ordering::SeqCst);
            lock(&self.scrolled_to).push(line - now.wrapping_sub(history) as i32);
            true
        }
        fn scrolled_rows(&self, _: SessionId) -> Option<u32> {
            *lock(&self.scrolled)
        }
        fn screen(&self, id: SessionId) -> Option<Screen> {
            self.inner.screen(id)
        }
        fn info(&self, id: SessionId) -> Option<SessionInfo> {
            self.inner.info(id)
        }
        fn detail(&self, id: SessionId) -> Option<SessionDetail> {
            self.inner.detail(id)
        }
        fn connection(&self) -> ConnectionState {
            ConnectionState::Connected
        }
        fn set_wakeup(&self, _: Wakeup) {}
    }

    /// One frame's events, as the app adapter reads them into a [`FindFrame`].
    #[derive(Default, Clone, Copy)]
    struct Ev {
        nav: Option<bool>,
        close: bool,
        user_input: bool,
    }

    const INPUT: Ev = Ev {
        nav: None,
        close: false,
        user_input: true,
    };

    /// Drives a [`FindBar`] frame by frame the way the egui terminal view does: 20 ms per
    /// frame, the screen read from the backend at the start of the frame.
    struct Rig {
        probe: Arc<Probe>,
        bar: FindBar,
        time: f64,
        /// Whether the pane has the keyboard (groups and tabs move it).
        focused: bool,
    }

    fn put(backend: &FakeBackend, rows: &[&str]) {
        let mut s = blank_screen(Size { cols: 80, rows: 24 });
        for (r, text) in rows.iter().enumerate() {
            for (c, ch) in text.chars().enumerate() {
                s.cells[r * 80 + c].ch = ch;
            }
        }
        lock(&backend.screens).insert(SESSION, s);
    }

    fn rig(rows: &[&str], scrollback: Option<Vec<Match>>) -> Rig {
        rig_with(rows, scrollback, false)
    }

    fn rig_with(rows: &[&str], scrollback: Option<Vec<Match>>, plain: bool) -> Rig {
        let inner = Arc::new(FakeBackend::default());
        put(&inner, rows);
        let probe = Arc::new(Probe {
            inner,
            searches: AtomicUsize::new(0),
            scrollback: Mutex::new(scrollback),
            history: AtomicU32::new(0),
            plain,
            hold: AtomicBool::new(false),
            ticket: AtomicU64::new(0),
            ready: Mutex::new(None),
            scrolled_to: Default::default(),
            lose: AtomicBool::new(false),
            scrolled: Mutex::new(None),
        });
        Rig {
            probe,
            // The egui rig presses Mac chords; the bar is opened by `cmd_f`.
            bar: FindBar::on(Platform::Mac),
            // The egui rig's first frame (before the bar opens).
            time: 1.02,
            focused: true,
        }
    }

    impl Rig {
        fn frame_at(&mut self, now: f64, ev: Ev) -> FindUpdate {
            self.time = now;
            let screen = self.probe.screen(SESSION).expect("screen");
            let frame = FindFrame {
                now,
                focused: self.focused,
                nav: ev.nav,
                close: ev.close,
                user_input: ev.user_input,
            };
            self.bar
                .update(frame, self.probe.as_ref(), SESSION, &screen)
        }

        fn frame(&mut self, ev: Ev) -> FindUpdate {
            self.frame_at(self.time + 0.02, ev)
        }

        /// Advance time by `secs` in a few frames.
        fn wait(&mut self, secs: f64) {
            let end = self.time + secs;
            while self.time < end {
                self.frame(Ev::default());
            }
        }

        /// A key the bar takes (Enter, Shift+Enter, ⌘G, ⇧⌘G): it is not user input.
        fn nav(&mut self, forward: bool) {
            self.frame(Ev {
                nav: Some(forward),
                ..Ev::default()
            });
            self.frame(Ev::default());
        }

        /// A key the bar leaves alone (to the terminal or the field).
        fn press(&mut self) {
            self.frame(INPUT);
            self.frame(Ev::default());
        }

        /// ⌘F: the view opens the bar and puts the cursor in its field.
        fn cmd_f(&mut self) {
            self.bar = FindBar::on(Platform::Mac);
            self.bar.focus_field();
            self.frame(Ev::default());
            self.frame(Ev::default());
        }

        /// Text typed into the field: the frame's update sees it as input, the field (drawn
        /// after) takes it.
        fn text(&mut self, text: &str) {
            self.frame(INPUT);
            self.bar.query_mut().push_str(text);
        }

        fn type_query(&mut self, text: &str) {
            self.text(text);
            self.wait(0.3);
        }

        fn counter(&self) -> String {
            self.bar.counter()
        }

        fn searches(&self) -> usize {
            self.probe.searches.load(Ordering::SeqCst)
        }
    }

    const GRID: &[&str] = &["foo bar foo", "nothing here", "Foo baz"];

    fn set_offset(r: &Rig, n: usize) {
        if let Some(s) = lock(&r.probe.inner.screens).get_mut(&SESSION) {
            s.display_offset = n;
        }
    }

    fn hit(line: i32) -> Match {
        Match {
            line,
            col_start: 0,
            col_end: 3,
            end_line: line,
        }
    }

    fn secs(d: Option<Duration>) -> f64 {
        d.expect("a repaint is asked for").as_secs_f64()
    }

    #[test]
    fn debounce_reports_repaint_after() {
        let mut r = rig(GRID, Some(Vec::new()));
        r.cmd_f();
        r.wait(0.3);
        assert_eq!(
            r.frame(Ev::default()).repaint_after,
            None,
            "idle: no repaint"
        );
        r.bar.query_mut().push_str("foo");
        let up = r.frame_at(10.0, INPUT);
        assert!((secs(up.repaint_after) - DEBOUNCE).abs() < 1e-9, "{up:?}");
        assert_eq!(r.searches(), 0, "still debouncing");
        let up = r.frame_at(10.1, Ev::default());
        assert!((secs(up.repaint_after) - 0.05).abs() < 1e-9, "{up:?}");
        assert_eq!(r.searches(), 0);
        let up = r.frame_at(10.2, Ev::default());
        assert_eq!(
            r.searches(),
            1,
            "the search starts once the quiet period has passed"
        );
        assert_eq!(up.repaint_after, None, "answered: nothing left to wait for");
    }

    /// A frame a float hair before the debounce ends asks for a real wait, never a zero one
    /// (which would come back to the same frame without the clock moving).
    #[test]
    fn a_frame_just_short_of_the_debounce_never_asks_for_a_zero_wait() {
        let mut r = rig(GRID, Some(Vec::new()));
        r.cmd_f();
        r.wait(0.3);
        r.bar.query_mut().push_str("foo");
        r.frame_at(10.0, INPUT);
        let up = r.frame_at(10.0 + DEBOUNCE - 1e-12, Ev::default());
        assert_eq!(r.searches(), 0, "still debouncing");
        assert!(up.repaint_after.unwrap() >= MIN_WAIT, "{up:?}");
    }

    #[test]
    fn repaint_after_is_the_nearer_of_the_debounce_and_the_lost_retry() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.counter(), "3/3");
        r.probe.lose.store(true, Ordering::SeqCst);
        r.bar.output_rev += 1;
        r.frame_at(20.0, Ev::default());
        // The search runs and is lost; the next frame stamps when.
        r.frame_at(20.2, Ev::default());
        let up = r.frame_at(20.3, Ev::default());
        assert!((secs(up.repaint_after) - LOST_RETRY).abs() < 1e-9, "{up:?}");
        // A query change wants a frame sooner than the retry.
        r.bar.query_mut().push('x');
        let up = r.frame_at(20.5, INPUT);
        assert!((secs(up.repaint_after) - DEBOUNCE).abs() < 1e-9, "{up:?}");
    }

    #[test]
    fn output_while_scrolled_back_rebases_the_hits_and_searches_again() {
        let mut r = rig(GRID, Some(vec![hit(-5)]));
        r.probe.history.store(100, Ordering::SeqCst);
        set_offset(&r, 5);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.bar.matches()[0].line, -5);
        let searches = r.searches();
        // Three rows of output arrive; the view stays on its text, so only the offset grows.
        *lock(&r.probe.scrollback) = Some(vec![hit(-8)]);
        r.probe.history.store(103, Ordering::SeqCst);
        set_offset(&r, 8);
        r.frame(Ev::default());
        assert_eq!(
            r.bar.matches()[0].line,
            -8,
            "rebased at once, not left on the old rows"
        );
        // The re-search follows once the debounce passes.
        r.wait(0.5);
        assert!(r.searches() > searches);
        assert_eq!(r.bar.matches()[0].line, -8);
        // The user's own scrolling is not output.
        let searches = r.searches();
        r.press();
        set_offset(&r, 11);
        r.frame(Ev::default());
        r.wait(0.5);
        assert_eq!(r.bar.matches()[0].line, -8);
        assert_eq!(r.searches(), searches);
    }

    /// In-process, Enter on a changed query searches at once, relative to the rows scrolled
    /// by then: a row that landed since the last frame must not shift those hits once more.
    #[test]
    fn enter_right_after_output_does_not_shift_a_fresh_search() {
        let mut r = rig(GRID, Some(vec![hit(-5)]));
        r.probe.count(100);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.bar.matches()[0].line, -5);
        // A changed query, still inside the debounce.
        r.text("x");
        // One row lands before the Enter press; no frame sees it first.
        *lock(&r.probe.scrollback) = Some(vec![hit(-6)]);
        r.probe.count(101);
        r.nav(true);
        assert_eq!(r.bar.query(), "foox");
        assert_eq!(r.bar.matches()[0].line, -6, "the hit stays on its text");
        assert_eq!(lock(&r.probe.scrolled_to).last(), Some(&-6));
    }

    /// In-process, Enter on the same query steps and scrolls with lines found before the rows
    /// that landed since the last frame: the scroll must aim where the match is now.
    #[test]
    fn enter_right_after_output_scrolls_to_where_the_match_is_now() {
        let mut r = rig(GRID, Some(vec![hit(-20), hit(-5)]));
        r.probe.count(100);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.counter(), "2/2");
        r.probe.count(101);
        r.nav(true);
        assert_eq!(r.counter(), "1/2");
        assert_eq!(
            lock(&r.probe.scrolled_to).last(),
            Some(&-21),
            "aimed at the row the match moved to"
        );
        assert_eq!(r.bar.matches()[0].line, -21);
    }

    /// Daemon mode: the daemon answers from rows the mirrored screen has not shown yet. The
    /// hits line up with the screen shown, and follow it when its frame arrives.
    #[test]
    fn a_search_answer_ahead_of_the_mirrored_screen_lines_up_with_it() {
        let mut r = rig(GRID, Some(vec![hit(-5)]));
        r.probe.count(100);
        set_offset(&r, 10);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.bar.matches()[0].line, -5);
        // The daemon's session scrolled two rows; its answer counts them, the mirror does not yet.
        *lock(&r.probe.scrollback) = Some(vec![hit(-7)]);
        r.probe.history.store(102, Ordering::SeqCst);
        r.bar.output_rev += 1;
        r.wait(0.4);
        assert_eq!(r.bar.matches()[0].line, -5, "relative to the screen shown");
        // The frame with those rows arrives.
        *lock(&r.probe.scrolled) = Some(102);
        set_offset(&r, 12);
        r.frame(Ev::default());
        assert_eq!(r.bar.matches()[0].line, -7);
        r.wait(0.4);
        assert_eq!(r.bar.matches()[0].line, -7);
        assert_eq!(r.counter(), "1/1");
    }

    /// Daemon mode, scrolled back over identical rows: output lands off-screen, so neither the
    /// cells nor (at the scrollback cap) the offset change. The mirrored counter still rises,
    /// which re-runs the search.
    #[test]
    fn off_screen_output_while_scrolled_back_searches_again_by_the_counter() {
        let rows = ["AAA"; 24];
        let mut r = rig(&rows, Some(Vec::new()));
        r.probe.count(5000);
        set_offset(&r, 5000);
        r.cmd_f();
        r.type_query("BBB");
        assert_eq!(r.counter(), "0 results");
        let searches = r.searches();
        // "BBB" and more rows land below; the screen shown is byte for byte the same.
        *lock(&r.probe.scrollback) = Some(vec![hit(-3)]);
        r.probe.count(5010);
        r.frame(Ev::default());
        r.wait(0.4);
        assert!(r.searches() > searches);
        assert_eq!(r.counter(), "1/1");
        assert_eq!(r.bar.matches()[0].line, -3);
    }

    /// Daemon mode (protocol 6, with the counter), scrolled back: a program rewrites a row
    /// on screen in place. No row goes into history, so the counter stays; the shown cells
    /// changed, and the search runs again.
    #[test]
    fn in_place_rewrite_while_scrolled_back_searches_again_with_the_counter() {
        let mut r = rig(GRID, None);
        r.probe.count(100);
        set_offset(&r, 5);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.counter(), "3/3");
        let searches = r.searches();
        put(&r.probe.inner, &["foo bar foo", "foo here", "Foo baz"]);
        set_offset(&r, 5);
        r.frame(Ev::default());
        r.wait(0.5);
        assert!(
            r.searches() > searches,
            "an in-place rewrite left the results stale"
        );
        assert!(r.counter().ends_with("/4"), "{}", r.counter());
    }

    /// A takeover restarts the daemon's count lower (the new daemon counts from its history):
    /// the hits do not move, and stay anchored for the next answer.
    #[test]
    fn a_counter_that_restarts_lower_leaves_the_hits_in_place() {
        let mut r = rig(GRID, Some(vec![hit(-20), hit(-5)]));
        r.probe.count(900);
        set_offset(&r, 10);
        r.cmd_f();
        r.type_query("foo");
        r.nav(false);
        assert_eq!(r.counter(), "1/2");
        r.probe.count(300);
        r.frame(Ev::default());
        let bar = &r.bar;
        assert_eq!(bar.matches()[0].line, -20);
        assert_eq!(bar.matches()[1].line, -5);
        r.wait(0.4);
        assert_eq!(r.counter(), "1/2", "the selection kept its text");
    }

    #[test]
    fn a_lost_search_keeps_the_hits_and_is_asked_again() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.counter(), "3/3");
        let searches = r.searches();
        // The daemon is upgraded: the next answer is lost.
        r.probe.lose.store(true, Ordering::SeqCst);
        r.text("");
        r.bar.output_rev += 1;
        r.wait(0.4);
        assert_eq!(r.bar.matches().len(), 3, "old hits kept");
        assert_eq!(r.counter(), "…", "shown as pending, not 0 results");
        // The new daemon answers: the retry (after a second) restores the counter.
        r.probe.lose.store(false, Ordering::SeqCst);
        r.wait(1.5);
        assert!(r.searches() > searches + 1);
        assert_eq!(r.counter(), "3/3");
    }

    #[test]
    fn counter_text_forms() {
        assert_eq!(counter_text("", 0, None), "");
        assert_eq!(counter_text("x", 0, None), "0 results");
        assert_eq!(counter_text("x", 41, Some(2)), "3/41");
        assert_eq!(counter_text("x", CAP, Some(2)), "1000+");
    }

    #[test]
    fn counter_follows_the_query() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        assert_eq!(r.counter(), "");
        r.type_query("foo");
        // Case-insensitive: two on row 0 and "Foo" on row 2; the nearest the live screen first.
        assert_eq!(r.counter(), "3/3");
        r.type_query("x");
        assert_eq!(r.counter(), "0 results");
    }

    #[test]
    fn next_and_prev_wrap_around() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.counter(), "3/3");
        // Enter, Shift+Enter, then ⌘G, ⇧⌘G: the adapter reads each as `nav`.
        r.nav(true);
        assert_eq!(r.counter(), "1/3", "next wraps to the first");
        r.nav(false);
        assert_eq!(r.counter(), "3/3", "prev wraps to the last");
        r.nav(true);
        assert_eq!(r.counter(), "1/3");
        r.nav(false);
        assert_eq!(r.counter(), "3/3");
    }

    #[test]
    fn matching_case_narrows_the_results() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.type_query("foo");
        *r.bar.case_sensitive_mut() = true;
        r.wait(0.3);
        assert_eq!(r.counter(), "2/2");
    }

    #[test]
    fn escape_closes_and_the_terminal_types_again() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.bar.query_mut().push_str("foo");
        let up = r.frame(Ev {
            close: true,
            ..Ev::default()
        });
        assert!(up.outcome.close);
        assert!(!up.outcome.scrolled);
        assert_eq!(up.repaint_after, None);
        assert_eq!(r.searches(), 0, "a closing frame does not search");
    }

    #[test]
    fn search_is_debounced_and_not_repeated_while_idle() {
        let mut r = rig(GRID, Some(Vec::new()));
        r.cmd_f();
        r.text("f");
        r.wait(0.05);
        assert_eq!(r.searches(), 0, "still debouncing");
        r.wait(0.2);
        assert_eq!(r.searches(), 1);
        r.wait(1.0);
        assert_eq!(r.searches(), 1, "idle frames do not search");
        // New output while the bar is open searches again, once.
        put(&r.probe.inner, &["foo", "foo"]);
        r.wait(0.4);
        assert_eq!(r.searches(), 2);
    }

    #[test]
    fn output_while_open_updates_the_counter() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.type_query("bar");
        assert_eq!(r.counter(), "1/1");
        put(&r.probe.inner, &["bar bar", "bar"]);
        r.wait(0.4);
        assert_eq!(
            r.counter(),
            "1/3",
            "3 matches now; the selection keeps its match"
        );
    }

    #[test]
    fn navigating_scrolls_to_the_scrollback_match() {
        let mut r = rig(GRID, Some(vec![hit(-40), hit(-10), hit(2)]));
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.counter(), "3/3");
        assert_eq!(*lock(&r.probe.scrolled_to), vec![2]);
        r.nav(false);
        assert_eq!(r.counter(), "2/3");
        assert_eq!(lock(&r.probe.scrolled_to).last(), Some(&-10));
    }

    #[test]
    fn fallback_search_covers_the_visible_screen() {
        let screen = {
            let r = rig(GRID, None);
            r.probe.inner.screen(SESSION).unwrap()
        };
        let m = search_screen(&screen, "foo", SearchOpts::default());
        let cells: Vec<_> = m.iter().map(|m| (m.line, m.col_start, m.col_end)).collect();
        assert_eq!(cells, vec![(0, 0, 3), (0, 8, 11), (2, 0, 3)]);
        let m = search_screen(
            &screen,
            "FOO",
            SearchOpts {
                case_sensitive: true,
            },
        );
        assert!(m.is_empty());
        // NFC query against NFD cells.
        let mut s = blank_screen(Size { cols: 10, rows: 1 });
        s.cells[0].ch = 'e';
        s.cells[0].zerowidth = vec!['\u{302}', '\u{301}'];
        assert_eq!(
            search_screen(&s, "\u{1ebf}", SearchOpts::default()).len(),
            1
        );
    }

    #[test]
    fn spans_for_a_known_grid() {
        let m = |line, a, z, end_line| Match {
            line,
            col_start: a,
            col_end: z,
            end_line,
        };
        // Scrolled back 2: live line 0 is viewport row 2; line -3 is off the top.
        let all = [m(-3, 0, 3, -3), m(0, 4, 7, 0), m(1, 78, 2, 2)];
        let s = spans(&all, Some(1), 2, 24, 80);
        assert_eq!(
            s,
            vec![
                Span {
                    row: 2,
                    col_start: 4,
                    col_end: 7,
                    current: true
                },
                Span {
                    row: 3,
                    col_start: 78,
                    col_end: 80,
                    current: false
                },
                Span {
                    row: 4,
                    col_start: 0,
                    col_end: 2,
                    current: false
                },
            ]
        );
    }

    #[test]
    fn counter_shows_an_ellipsis_until_the_reply_arrives() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.probe.hold.store(true, Ordering::SeqCst);
        r.type_query("foo");
        assert_eq!(r.counter(), "…");
        r.probe.hold.store(false, Ordering::SeqCst);
        r.wait(0.1);
        assert_eq!(r.counter(), "3/3");
    }

    #[test]
    fn a_visible_only_backend_is_marked() {
        let mut r = rig_with(GRID, None, true);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.counter(), "3/3*");
    }

    #[test]
    fn continuous_output_searches_at_most_once_per_max_wait() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.type_query("foo");
        let before = r.searches();
        let start = r.time;
        let mut n = 0;
        while r.time - start < 2.5 {
            n += 1;
            let row = format!("foo {n}");
            put(&r.probe.inner, &[row.as_str()]);
            r.frame(Ev::default());
        }
        let during = r.searches() - before;
        assert!(
            (1..=3).contains(&during),
            "{during} searches in 2.5 s of output"
        );
    }

    #[test]
    fn scrolling_does_not_search_again() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.type_query("foo");
        let before = r.searches();
        let mut s = r.probe.inner.screen(SESSION).unwrap();
        s.display_offset = 5;
        s.cells[0].ch = 'z';
        lock(&r.probe.inner.screens).insert(SESSION, s);
        r.wait(0.5);
        assert_eq!(r.searches(), before);
    }

    #[test]
    fn the_current_match_stays_on_its_text_as_output_scrolls_it() {
        let mut r = rig(GRID, Some(vec![hit(-40), hit(-10), hit(2)]));
        r.probe.history.store(100, Ordering::SeqCst);
        r.cmd_f();
        r.type_query("foo");
        r.nav(false);
        assert_eq!(r.counter(), "2/3");
        // Five lines of output: the same texts, five lines higher, history five rows longer.
        *lock(&r.probe.scrollback) = Some(vec![hit(-45), hit(-15), hit(-3)]);
        r.probe.history.store(105, Ordering::SeqCst);
        put(&r.probe.inner, &["foo", "new output"]);
        r.wait(0.4);
        assert_eq!(r.counter(), "2/3", "selection followed its text");
        // The first match fell off the scrollback limit: the selection keeps its text.
        *lock(&r.probe.scrollback) = Some(vec![hit(-16), hit(-4)]);
        put(&r.probe.inner, &["foo", "more output"]);
        r.wait(0.4);
        assert_eq!(r.counter(), "1/2");
    }

    #[test]
    fn scroll_reports_whether_it_moved() {
        struct Still;
        impl twenty2nd_client::Backend for Still {
            fn spawn(&self, _: SpawnSpec, _: Size) -> anyhow::Result<SessionId> {
                unreachable!()
            }
            fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>> {
                unreachable!()
            }
            fn attach(&self, _: SessionId) -> anyhow::Result<()> {
                unreachable!()
            }
            fn detach(&self, _: SessionId) {}
            fn write(&self, _: SessionId, _: &[u8]) -> anyhow::Result<()> {
                unreachable!()
            }
            fn resize(&self, _: SessionId, _: Size) -> anyhow::Result<()> {
                unreachable!()
            }
            fn scroll(&self, _: SessionId, _: i32) -> anyhow::Result<()> {
                unreachable!()
            }
            fn kill(&self, _: SessionId) -> anyhow::Result<()> {
                unreachable!()
            }
            fn screen(&self, _: SessionId) -> Option<Screen> {
                None
            }
            fn info(&self, _: SessionId) -> Option<SessionInfo> {
                None
            }
            fn connection(&self) -> ConnectionState {
                ConnectionState::Connected
            }
            fn set_wakeup(&self, _: Wakeup) {}
        }
        let mut bar = FindBar::new();
        bar.matches = vec![hit(-3)];
        bar.current = Some(0);
        assert!(
            !bar.scroll_to_current(&Still, SESSION),
            "default backend cannot scroll"
        );
    }

    /// The pane loses the keyboard while the field has it, or is not drawn for a while: the
    /// field asks for the keyboard again when the pane gets it back.
    #[test]
    fn a_pane_that_loses_the_keyboard_lets_go_of_the_field_and_gets_it_back() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        assert!(r.bar.want_focus_take());
        r.focused = false;
        r.frame(Ev::default());
        assert!(!r.bar.want_focus_take());
        r.focused = true;
        r.frame(Ev::default());
        assert!(r.bar.want_focus_take(), "the field gets the keyboard back");
        // Not drawn for a while (another tab): the same on return.
        r.bar.hidden();
        r.frame(Ev::default());
        assert!(r.bar.want_focus_take());
        // Keys that went to the terminal stay there.
        r.bar.terminal_clicked();
        r.focused = false;
        r.frame(Ev::default());
        r.focused = true;
        r.frame(Ev::default());
        assert!(!r.bar.want_focus_take());
    }

    /// A frontend may report a fresh bar hidden before its first frame (egui's adapter sees a
    /// gap in its pass counter then): that bar behaves like one that was not.
    #[test]
    fn hidden_before_the_first_frame_makes_no_difference() {
        for focused in [true, false] {
            for typing in [false, true] {
                let run = |hide: bool| {
                    let mut r = rig(GRID, None);
                    r.bar = FindBar::on(Platform::Mac);
                    r.bar.focus_field();
                    if typing {
                        r.bar.terminal_clicked();
                    }
                    if hide {
                        r.bar.hidden();
                    }
                    r.focused = focused;
                    r.frame(Ev::default());
                    let first = r.bar.want_focus_take();
                    r.focused = true;
                    r.frame(Ev::default());
                    (first, r.bar.want_focus_take())
                };
                assert_eq!(run(true), run(false), "focused {focused}, typing {typing}");
            }
        }
    }
}

//! Cmd+F find in the terminal: the bar (docked top-right of a pane), the debounced search
//! against the backend and the highlight spans.
//!
//! Search goes through `Backend::search` (the whole scrollback when the backend owns the
//! session) and falls back to [`search_screen`] over the mirrored visible screen when it
//! cannot see the scrollback (the daemon mirror). Match lines are relative to the live screen
//! and stale after output, so the search is re-run (debounced) whenever the screen changes
//! while the bar is open; it never scrolls on such a re-run, only when the user asks (typing,
//! next/prev, case toggle).

use std::hash::{Hash, Hasher};

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Key, Layout, Modifiers, Rect, Sense, Ui, UiBuilder,
};
use twenty2nd_client::{Backend, SearchPoll, SearchResult};
use twenty2nd_proto::SessionId;
use twenty2nd_term::{Match, Screen, SearchOpts};
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::{hline, vline};
use twenty2nd_ui::plate::{PlateButton, Variant};

use crate::shortcuts::{consume_view_key, Platform, ViewKey};
use crate::theme::t;

/// Quiet time after a query change or new output before searching again, in seconds.
pub const DEBOUNCE: f64 = 0.15;
/// Under continuous output the debounce would never fire: search at least this often, in
/// seconds.
pub const MAX_WAIT: f64 = 1.0;
/// The backend returns at most this many matches; hitting it shows "1000+".
pub const CAP: usize = 1000;

const BAR_W: f32 = 400.0;
const BAR_H: f32 = 42.0;
const BAR_MARGIN: f32 = 8.0;
const BAR_PAD: f32 = 12.0;
const GAP: f32 = 6.0;
const CELL_H: f32 = 22.0;
const TOGGLE_W: f32 = 26.0;
const COUNTER_W: f32 = 72.0;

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

/// A search that comes back lost is asked again this long after, at most `LOST_RETRIES`
/// times in a row (a backend that stays away is not hammered).
const LOST_RETRY: f64 = 1.0;
const LOST_RETRIES: u8 = 5;

/// A search the backend is still answering.
struct Inflight {
    ticket: u64,
    /// The query changed: select the match nearest the live screen and scroll to it.
    fresh: bool,
}

pub struct FindBar {
    pub query: String,
    pub case_sensitive: bool,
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
    /// When the pending re-search first / most recently became due (egui seconds).
    pending_first: Option<f64>,
    pending_last: f64,
    /// The field should take focus on its next draw.
    want_focus: bool,
    /// The user clicked the terminal: it types into the PTY again while the bar stays open.
    terminal_typing: bool,
    /// This pane had the keyboard last frame, and the pass it was last updated in.
    was_focused: bool,
    last_pass: u64,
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
            last_pass: 0,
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
    fn navigate(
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

    /// Which pane has the keyboard changes with groups, tabs and worktrees. A pane that lost it
    /// while its field had the keys gets the field back on return (also after not being drawn
    /// at all meanwhile, e.g. on another tab).
    fn track_focus(&mut self, ui: &Ui, focused: bool) {
        let pass = ui.ctx().cumulative_pass_nr();
        if pass > self.last_pass + 1 {
            // Not drawn for a while: it was not focused then.
            if self.was_focused && !self.terminal_typing {
                self.restore_field = true;
            }
            self.was_focused = false;
        }
        self.last_pass = pass;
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
    /// result carries rebase the selection.
    fn track_output(&mut self, ui: &Ui, backend: &dyn Backend, id: SessionId, screen: &Screen) {
        let user = ui.input(|i| {
            i.smooth_scroll_delta != egui::Vec2::ZERO
                || i.pointer.any_down()
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key { .. }
                            | egui::Event::MouseWheel { .. }
                            | egui::Event::Text(_)
                            | egui::Event::Paste(_)
                            | egui::Event::Ime(_)
                            | egui::Event::PointerButton { .. }
                    )
                })
        });
        if user {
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

    /// Keys, debounce and search for this frame; runs before the terminal handles input.
    /// `focused`: this pane has the keyboard. Returns whether the viewport scrolled.
    pub fn update(
        &mut self,
        ui: &Ui,
        backend: &dyn Backend,
        id: SessionId,
        screen: &Screen,
        focused: bool,
    ) -> Outcome {
        let now = ui.input(|i| i.time);
        let mut out = Outcome::default();
        let mut nav: Option<bool> = None;
        self.track_focus(ui, focused);
        if focused {
            let (shift, none) = (Modifiers::SHIFT, Modifiers::NONE);
            let p = self.platform;
            ui.input_mut(|i| {
                // Shifted form first: on the Mac `consume_key` ignores extra Shift on the event.
                if consume_view_key(i, p, ViewKey::FindPrev) {
                    nav = Some(false);
                } else if consume_view_key(i, p, ViewKey::FindNext) {
                    nav = Some(true);
                }
                if !self.terminal_typing {
                    if i.consume_key(shift, Key::Enter) {
                        nav = Some(false);
                    } else if i.consume_key(none, Key::Enter) {
                        nav = Some(true);
                    }
                    if i.consume_key(none, Key::Escape) {
                        out.close = true;
                    }
                }
            });
        }
        if out.close {
            return out;
        }

        // Output first: Enter steps through (and scrolls to) lines that already account for
        // the rows that landed since the last frame.
        self.track_output(ui, backend, id, screen);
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
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (LOST_RETRY - (now - t)).max(0.0),
                ));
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
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.0)));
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
        out
    }

    /// Draw the bar docked at the top-right of `pane` and apply its buttons.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        pane: Rect,
        backend: &dyn Backend,
        id: SessionId,
        screen: &Screen,
        focused: bool,
    ) -> Outcome {
        let mut out = Outcome::default();
        let w = BAR_W.min((pane.width() - 2.0 * BAR_MARGIN).max(0.0));
        let bar = Rect::from_min_size(
            pos2(pane.max.x - w - BAR_MARGIN, pane.min.y + BAR_MARGIN),
            vec2(w, BAR_H),
        );
        // A press on the bar of a pane without the keyboard takes it (the pane focuses, the
        // field gets the cursor); clicks between the controls never reach the terminal.
        out.pressed = ui.input(|i| {
            i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|p| bar.contains(p))
        });
        if out.pressed && !focused {
            self.want_focus = true;
            self.terminal_typing = false;
        }
        ui.interact(
            bar,
            egui::Id::unique(("22nd-find-bar", id)),
            Sense::click_and_drag(),
        );
        let painter = ui.painter();
        painter.rect_filled(bar, 0.0, t().card);
        hline(painter, bar.bottom(), bar.x_range(), t().rule);
        hline(painter, bar.top(), bar.x_range(), t().rule);
        vline(painter, bar.left(), bar.y_range(), t().rule);

        let inner = bar.shrink2(vec2(BAR_PAD, (BAR_H - CELL_H) / 2.0));
        let mut row = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::left_to_right(Align::Center)),
        );
        row.spacing_mut().item_spacing = vec2(GAP, 0.0);
        let fixed = TOGGLE_W + COUNTER_W + 3.0 * CELL_H + 5.0 * GAP;
        row.spacing_mut().text_edit_width = (inner.width() - fixed).max(40.0);
        let before = self.query.clone();
        let field = twenty2nd_ui::widgets::field(&mut row, &mut self.query, "find");
        if !focused {
            // Another pane has the keyboard: this field must not keep egui's focus.
            if field.has_focus() {
                field.surrender_focus();
            }
        } else if self.want_focus {
            field.request_focus();
            self.want_focus = false;
        }
        if field.gained_focus() {
            self.terminal_typing = false;
        }
        let mut repaint = self.query != before;

        let (rect, toggle) = row.allocate_exact_size(vec2(TOGGLE_W, CELL_H), Sense::click());
        toggle.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::CheckBox,
                true,
                self.case_sensitive,
                "match case",
            )
        });
        let (fill, ink) = if self.case_sensitive {
            (t().fg, t().bg)
        } else if toggle.hovered() {
            (t().surface, t().fg)
        } else {
            (egui::Color32::TRANSPARENT, t().dim)
        };
        row.painter().rect_filled(rect, 0.0, fill);
        row.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Aa",
            fonts::strong(11.0),
            ink,
        );
        if toggle.clicked() {
            self.case_sensitive = !self.case_sensitive;
            repaint = true;
        }

        let counter = self.counter();
        let (rect, _) = row.allocate_exact_size(vec2(COUNTER_W, CELL_H), Sense::hover());
        let color = if self.matches.is_empty() && !self.requested.0.is_empty() {
            t().faint
        } else {
            t().dim
        };
        row.painter().text(
            rect.right_center(),
            Align2::RIGHT_CENTER,
            counter,
            fonts::status(),
            color,
        );

        let icon = |ui: &mut Ui, icon: Icon, label: &str| {
            PlateButton::new(Variant::IconOnly, label)
                .icon(icon)
                .small()
                .show(ui)
                .clicked()
        };
        let prev = icon(&mut row, Icon::ArrowUp, "previous match");
        let next = icon(&mut row, Icon::ArrowDown, "next match");
        out.close = icon(&mut row, Icon::X, "close find");
        if prev || next {
            out.scrolled = self.navigate(next, backend, id, screen);
        }
        if repaint || out.scrolled {
            // The next frame schedules the debounced search / draws the scrolled screen.
            ui.ctx().request_repaint();
        }
        out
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
fn fingerprint(screen: &Screen, visible_only: bool) -> Option<u64> {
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
fn view_hash(screen: &Screen) -> u64 {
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

fn fold(c: char, case_sensitive: bool, out: &mut Vec<char>) {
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
#[path = "../../ui/examples/gallery/raster.rs"]
#[allow(dead_code, reason = "shared screenshot renderer; only part is used")]
mod raster;

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use std::sync::Arc;

    use eframe::egui::{Event, ImeEvent, Shape};
    use std::sync::Mutex;
    use twenty2nd_client::{ConnectionState, SearchPoll, SearchResult, Wakeup};
    use twenty2nd_proto::{SessionDetail, SessionInfo, SpawnSpec};
    use twenty2nd_term::Size;

    use super::*;
    use crate::fake_backend::{blank_screen, lock, Call, FakeBackend};
    use crate::terminal_view::TerminalView;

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

    struct Rig {
        ctx: egui::Context,
        probe: Arc<Probe>,
        view: TerminalView,
        time: f64,
        textures: raster::Textures,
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

    /// A rig whose view runs over `backend` (a real session) instead of the fake.
    #[cfg(unix)]
    fn rig_over(backend: Arc<dyn twenty2nd_client::Backend>, id: SessionId) -> Rig {
        let mut r = rig(GRID, None);
        r.view = TerminalView::new(backend, id);
        r.view.set_platform(twenty2nd_os::Platform::Mac);
        r.frame(vec![]);
        r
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
        // The rig presses Mac chords (⌘F, ⌘G): pin the Mac whatever the host.
        let mut view = TerminalView::new(probe.clone(), SESSION);
        view.set_platform(twenty2nd_os::Platform::Mac);
        let mut r = Rig {
            ctx: egui::Context::default(),
            probe,
            view,
            time: 1.0,
            textures: raster::Textures::default(),
            focused: true,
        };
        r.frame(vec![]);
        r
    }

    impl Rig {
        fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
            self.time += 0.02;
            let input = egui::RawInput {
                events,
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 700.0),
                )),
                ..Default::default()
            };
            let view = &mut self.view;
            let focused = self.focused;
            let mut out = self.ctx.run_ui(input, |ui| {
                let rect = ui.max_rect();
                view.ui(ui, rect, focused);
            });
            self.textures.apply(&out.textures_delta);
            out.textures_delta.clear();
            out
        }

        /// Advance time by `secs` in a few frames.
        fn wait(&mut self, secs: f64) {
            let end = self.time + secs;
            while self.time < end {
                self.frame(vec![]);
            }
        }

        fn press(&mut self, k: egui::Key, m: Modifiers) {
            self.frame(vec![Event::Key {
                key: k,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: m,
            }]);
            self.frame(vec![]);
        }

        fn cmd_f(&mut self) {
            let m = Modifiers {
                mac_cmd: true,
                command: true,
                ..Modifiers::NONE
            };
            self.press(egui::Key::F, m);
        }

        fn type_query(&mut self, text: &str) {
            self.frame(vec![Event::Text(text.to_owned())]);
            self.wait(0.3);
        }

        fn counter(&self) -> String {
            self.view.find().expect("bar open").counter()
        }

        fn writes(&self) -> Vec<Call> {
            self.probe
                .inner
                .calls()
                .into_iter()
                .filter(|c| matches!(c, Call::Write(..)))
                .collect()
        }
    }

    const GRID: &[&str] = &["foo bar foo", "nothing here", "Foo baz"];

    fn set_offset(r: &Rig, n: usize) {
        if let Some(s) = lock(&r.probe.inner.screens).get_mut(&SESSION) {
            s.display_offset = n;
        }
    }

    #[test]
    fn a_pane_that_loses_the_keyboard_lets_go_of_the_field_and_gets_it_back() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        assert!(r.ctx.memory(|m| m.focused()).is_some());
        // Focus moves to another pane.
        r.focused = false;
        r.frame(vec![]);
        r.frame(vec![]);
        assert!(
            r.ctx.memory(|m| m.focused()).is_none(),
            "egui focus released"
        );
        r.frame(vec![Event::Text("zz".into())]);
        r.press(egui::Key::Enter, Modifiers::NONE);
        assert_eq!(r.view.find().unwrap().query, "", "no key reached the field");
        assert!(r.writes().is_empty(), "nor the PTY");
        // And back: the field has the keys again.
        r.focused = true;
        r.frame(vec![]);
        r.frame(vec![]);
        assert!(r.ctx.memory(|m| m.focused()).is_some());
        r.frame(vec![Event::Text("ab".into())]);
        assert_eq!(r.view.find().unwrap().query, "ab");
        assert!(r.writes().is_empty());
    }

    #[test]
    fn a_pane_that_was_not_drawn_meanwhile_also_gets_the_field_back() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        // Other tab: this view is not drawn for a while.
        for _ in 0..5 {
            r.ctx
                .run_ui(
                    egui::RawInput {
                        time: Some(r.time),
                        ..Default::default()
                    },
                    |_| {},
                )
                .textures_delta
                .clear();
        }
        // Not yet drawn again: somebody else took egui's focus.
        r.ctx
            .memory_mut(|m| m.request_focus(egui::Id::unique("elsewhere")));
        r.frame(vec![]);
        r.frame(vec![]);
        r.frame(vec![Event::Text("ok".into())]);
        assert_eq!(r.view.find().unwrap().query, "ok");
    }

    #[test]
    fn pressing_the_bar_of_an_unfocused_pane_asks_for_the_focus_and_the_field() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.focused = false;
        r.frame(vec![]);
        let at = egui::pos2(430.0, 29.0);
        r.frame(vec![Event::PointerMoved(at)]);
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        r.frame(vec![button(true)]);
        assert!(r.view.bar_pressed(), "the workspace focuses this pane");
        r.frame(vec![button(false)]);
        // The workspace gave it the focus.
        r.focused = true;
        r.frame(vec![]);
        r.frame(vec![]);
        assert!(r.ctx.memory(|m| m.focused()).is_some());
        r.frame(vec![Event::Text("q".into())]);
        assert_eq!(r.view.find().unwrap().query, "q");
        // A press elsewhere (not the bar) is not a bar press.
        r.frame(vec![Event::PointerMoved(egui::pos2(100.0, 300.0))]);
        r.frame(vec![Event::PointerButton {
            pos: egui::pos2(100.0, 300.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        assert!(!r.view.bar_pressed());
    }

    #[test]
    fn output_while_scrolled_back_rebases_the_hits_and_searches_again() {
        let mut r = rig(GRID, Some(vec![hit(-5)]));
        r.probe.history.store(100, Ordering::SeqCst);
        set_offset(&r, 5);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.view.find().unwrap().matches()[0].line, -5);
        let searches = r.probe.searches.load(Ordering::SeqCst);
        // Three rows of output arrive; the view stays on its text, so only the offset grows.
        *lock(&r.probe.scrollback) = Some(vec![hit(-8)]);
        r.probe.history.store(103, Ordering::SeqCst);
        set_offset(&r, 8);
        r.frame(vec![]);
        assert_eq!(
            r.view.find().unwrap().matches()[0].line,
            -8,
            "rebased at once, not left on the old rows"
        );
        // The re-search follows once the debounce passes.
        r.wait(0.5);
        assert!(r.probe.searches.load(Ordering::SeqCst) > searches);
        assert_eq!(r.view.find().unwrap().matches()[0].line, -8);
        // The user's own scrolling is not output.
        let searches = r.probe.searches.load(Ordering::SeqCst);
        r.press(egui::Key::PageUp, Modifiers::SHIFT);
        set_offset(&r, 11);
        r.frame(vec![]);
        r.wait(0.5);
        assert_eq!(r.view.find().unwrap().matches()[0].line, -8);
        assert_eq!(r.probe.searches.load(Ordering::SeqCst), searches);
    }

    /// In-process, Enter on a changed query searches at once, relative to the rows scrolled
    /// by then: a row that landed since the last frame must not shift those hits once more.
    #[test]
    fn enter_right_after_output_does_not_shift_a_fresh_search() {
        let mut r = rig(GRID, Some(vec![hit(-5)]));
        r.probe.count(100);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.view.find().unwrap().matches()[0].line, -5);
        // A changed query, still inside the debounce.
        r.frame(vec![Event::Text("x".into())]);
        // One row lands before the Enter press; no frame sees it first.
        *lock(&r.probe.scrollback) = Some(vec![hit(-6)]);
        r.probe.count(101);
        r.press(egui::Key::Enter, Modifiers::NONE);
        assert_eq!(r.view.find().unwrap().query, "foox");
        assert_eq!(
            r.view.find().unwrap().matches()[0].line,
            -6,
            "the hit stays on its text"
        );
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
        r.press(egui::Key::Enter, Modifiers::NONE);
        assert_eq!(r.counter(), "1/2");
        assert_eq!(
            lock(&r.probe.scrolled_to).last(),
            Some(&-21),
            "aimed at the row the match moved to"
        );
        assert_eq!(r.view.find().unwrap().matches()[0].line, -21);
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
        assert_eq!(r.view.find().unwrap().matches()[0].line, -5);
        // The daemon's session scrolled two rows; its answer counts them, the mirror does not yet.
        *lock(&r.probe.scrollback) = Some(vec![hit(-7)]);
        r.probe.history.store(102, Ordering::SeqCst);
        r.view.find_mut().unwrap().output_rev += 1;
        r.wait(0.4);
        assert_eq!(
            r.view.find().unwrap().matches()[0].line,
            -5,
            "relative to the screen shown"
        );
        // The frame with those rows arrives.
        *lock(&r.probe.scrolled) = Some(102);
        set_offset(&r, 12);
        r.frame(vec![]);
        assert_eq!(r.view.find().unwrap().matches()[0].line, -7);
        r.wait(0.4);
        assert_eq!(r.view.find().unwrap().matches()[0].line, -7);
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
        let searches = r.probe.searches.load(Ordering::SeqCst);
        // "BBB" and more rows land below; the screen shown is byte for byte the same.
        *lock(&r.probe.scrollback) = Some(vec![hit(-3)]);
        r.probe.count(5010);
        r.frame(vec![]);
        r.wait(0.4);
        assert!(r.probe.searches.load(Ordering::SeqCst) > searches);
        assert_eq!(r.counter(), "1/1");
        assert_eq!(r.view.find().unwrap().matches()[0].line, -3);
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
        let searches = r.probe.searches.load(Ordering::SeqCst);
        put(&r.probe.inner, &["foo bar foo", "foo here", "Foo baz"]);
        set_offset(&r, 5);
        r.frame(vec![]);
        r.wait(0.5);
        assert!(
            r.probe.searches.load(Ordering::SeqCst) > searches,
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
        r.press(egui::Key::Enter, Modifiers::SHIFT);
        assert_eq!(r.counter(), "1/2");
        r.probe.count(300);
        r.frame(vec![]);
        let bar = r.view.find().unwrap();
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
        let searches = r.probe.searches.load(Ordering::SeqCst);
        // The daemon is upgraded: the next answer is lost.
        r.probe.lose.store(true, Ordering::SeqCst);
        r.frame(vec![Event::Text(String::new())]);
        r.view.find_mut().unwrap().output_rev += 1;
        r.wait(0.4);
        assert_eq!(r.view.find().unwrap().matches().len(), 3, "old hits kept");
        assert_eq!(r.counter(), "…", "shown as pending, not 0 results");
        // The new daemon answers: the retry (after a second) restores the counter.
        r.probe.lose.store(false, Ordering::SeqCst);
        r.wait(1.5);
        assert!(r.probe.searches.load(Ordering::SeqCst) > searches + 1);
        assert_eq!(r.counter(), "3/3");
    }

    #[test]
    fn cmd_f_opens_and_focuses_the_field() {
        let mut r = rig(GRID, None);
        assert!(r.view.find().is_none());
        r.cmd_f();
        assert!(r.view.find().is_some());
        assert!(r.ctx.memory(|m| m.focused()).is_some(), "field has focus");
        r.type_query("foo");
        assert_eq!(r.view.find().unwrap().query, "foo");
        assert!(r.writes().is_empty(), "nothing reached the PTY");
    }

    #[test]
    fn typing_and_keys_in_the_bar_never_reach_the_pty() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.frame(vec![Event::Text("fo".into())]);
        r.press(egui::Key::ArrowUp, Modifiers::NONE);
        r.press(egui::Key::Backspace, Modifiers::NONE);
        r.press(egui::Key::Enter, Modifiers::NONE);
        r.press(egui::Key::Enter, Modifiers::SHIFT);
        r.frame(vec![Event::Paste("pasted".into())]);
        assert!(r.writes().is_empty(), "{:?}", r.writes());
        assert_eq!(r.view.find().unwrap().query, "pastedfo");
    }

    #[test]
    fn ime_composition_works_in_the_field() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.frame(vec![Event::Ime(ImeEvent::Preedit {
            text: "e".into(),
            active_range_chars: None,
        })]);
        r.frame(vec![Event::Ime(ImeEvent::Commit("ệ".into()))]);
        r.frame(vec![]);
        assert_eq!(r.view.find().unwrap().query, "ệ");
        assert!(r.writes().is_empty());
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
    fn find_keys_per_platform() {
        use twenty2nd_os::Platform;
        let cmd = Modifiers {
            mac_cmd: true,
            command: true,
            ..Modifiers::NONE
        };
        let ctrl_shift = Modifiers {
            ctrl: true,
            command: true,
            shift: true,
            ..Modifiers::NONE
        };
        let shifted = |m: Modifiers| Modifiers { shift: true, ..m };
        let cases = [
            (
                Platform::Mac,
                (egui::Key::F, cmd),
                (egui::Key::G, cmd),
                (egui::Key::G, shifted(cmd)),
            ),
            (
                Platform::Windows,
                (egui::Key::F, ctrl_shift),
                (egui::Key::F3, Modifiers::NONE),
                (egui::Key::F3, Modifiers::SHIFT),
            ),
        ];
        for (p, find, next, prev) in cases {
            let mut r = rig(GRID, None);
            r.view.set_platform(p);
            r.press(find.0, find.1);
            assert!(r.view.find().is_some(), "{p:?}: find opens the bar");
            r.type_query("foo");
            assert_eq!(r.counter(), "3/3", "{p:?}");
            r.press(next.0, next.1);
            assert_eq!(r.counter(), "1/3", "{p:?}: next wraps to the first");
            r.press(prev.0, prev.1);
            assert_eq!(r.counter(), "3/3", "{p:?}: prev wraps to the last");
            assert!(r.writes().is_empty(), "{p:?}: no find key is typed");
        }
        // Plain Ctrl+F stays the shell's on Windows (^F); it does not open the bar.
        let mut r = rig(GRID, None);
        r.view.set_platform(Platform::Windows);
        r.press(egui::Key::F, Modifiers::CTRL);
        assert!(r.view.find().is_none());
        assert_eq!(r.writes(), vec![Call::Write(SESSION, vec![0x06])]);
    }

    #[test]
    fn next_and_prev_wrap_around() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.counter(), "3/3");
        r.press(egui::Key::Enter, Modifiers::NONE);
        assert_eq!(r.counter(), "1/3", "next wraps to the first");
        r.press(egui::Key::Enter, Modifiers::SHIFT);
        assert_eq!(r.counter(), "3/3", "prev wraps to the last");
        let cmd_g = Modifiers {
            mac_cmd: true,
            command: true,
            ..Modifiers::NONE
        };
        r.press(egui::Key::G, cmd_g);
        assert_eq!(r.counter(), "1/3");
        r.press(
            egui::Key::G,
            Modifiers {
                shift: true,
                ..cmd_g
            },
        );
        assert_eq!(r.counter(), "3/3");
        assert!(r.writes().is_empty());
    }

    #[test]
    fn matching_case_narrows_the_results() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.type_query("foo");
        r.view.find_mut().unwrap().case_sensitive = true;
        r.wait(0.3);
        assert_eq!(r.counter(), "2/2");
    }

    #[test]
    fn escape_closes_and_the_terminal_types_again() {
        let mut r = rig(GRID, None);
        r.cmd_f();
        r.press(egui::Key::Escape, Modifiers::NONE);
        assert!(r.view.find().is_none());
        assert!(r.writes().is_empty(), "Esc was the bar's, not the PTY's");
        r.frame(vec![Event::Text("a".into())]);
        assert_eq!(r.writes(), vec![Call::Write(SESSION, b"a".to_vec())]);
    }

    #[test]
    fn search_is_debounced_and_not_repeated_while_idle() {
        let mut r = rig(GRID, Some(Vec::new()));
        r.cmd_f();
        r.frame(vec![Event::Text("f".into())]);
        r.wait(0.05);
        assert_eq!(
            r.probe.searches.load(Ordering::SeqCst),
            0,
            "still debouncing"
        );
        r.wait(0.2);
        assert_eq!(r.probe.searches.load(Ordering::SeqCst), 1);
        r.wait(1.0);
        assert_eq!(
            r.probe.searches.load(Ordering::SeqCst),
            1,
            "idle frames do not search"
        );
        // New output while the bar is open searches again, once.
        put(&r.probe.inner, &["foo", "foo"]);
        r.wait(0.4);
        assert_eq!(r.probe.searches.load(Ordering::SeqCst), 2);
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
        let hit = |line| Match {
            line,
            col_start: 0,
            col_end: 3,
            end_line: line,
        };
        let mut r = rig(GRID, Some(vec![hit(-40), hit(-10), hit(2)]));
        r.cmd_f();
        r.type_query("foo");
        assert_eq!(r.counter(), "3/3");
        assert_eq!(*lock(&r.probe.scrolled_to), vec![2]);
        r.press(egui::Key::Enter, Modifiers::SHIFT);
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
    fn highlights_are_painted_with_the_token_colour() {
        // Pin Dark (also the default) so the expected colours are Dark's whatever else runs.
        twenty2nd_ui::theme::set_for_test(twenty2nd_ui::theme::dark());
        let mut r = rig(GRID, None);
        // The cursor sits on the current match ("Foo", row 2): its fill must not hide the outline.
        if let Some(sc) = lock(&r.probe.inner.screens).get_mut(&SESSION) {
            sc.cursor = (0, 2);
        }
        r.cmd_f();
        r.type_query("foo");
        let out = r.frame(vec![]);
        let mut rects = Vec::new();
        fn walk(s: &Shape, out: &mut Vec<egui::epaint::RectShape>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                Shape::Rect(r) => out.push(r.clone()),
                _ => {}
            }
        }
        for c in &out.shapes {
            walk(&c.shape, &mut rects);
        }
        // Find marks follow the current theme, pinned to Dark above.
        let waiting = twenty2nd_ui::theme::dark().waiting;
        let solid: Vec<_> = rects.iter().filter(|r| r.fill == waiting).collect();
        let tint: Vec<_> = rects
            .iter()
            .filter(|r| r.fill == waiting.gamma_multiply(0.3))
            .collect();
        assert_eq!(solid.len(), 1, "the current match");
        // The outline marks the current match above every opaque fill (selection, cursor).
        let outline = rects
            .iter()
            .rposition(|r| r.stroke.color == waiting && r.stroke.width > 1.0)
            .expect("current match outline");
        let m = rects[outline].rect;
        assert!(
            rects[outline..]
                .iter()
                .all(|r| r.fill == egui::Color32::TRANSPARENT || !r.rect.intersects(m)),
            "no fill is painted over the outlined match"
        );
        assert_eq!(tint.len(), 2, "the other matches");
        // Current match is the last (row 2, col 0..3); the others are on row 0.
        let cw = solid[0].rect.width() / 3.0;
        let ch = solid[0].rect.height();
        assert!(tint
            .iter()
            .all(|t| (t.rect.width() - 3.0 * cw).abs() < 0.01));
        assert!((tint[0].rect.min.y - solid[0].rect.min.y + 2.0 * ch).abs() < 0.01);
        assert!((tint[1].rect.min.x - tint[0].rect.min.x - 8.0 * cw).abs() < 0.01);
        assert_eq!(
            rects
                .iter()
                .filter(|r| r.corner_radius != Default::default())
                .count(),
            0
        );
    }

    use super::raster;

    fn hit(line: i32) -> Match {
        Match {
            line,
            col_start: 0,
            col_end: 3,
            end_line: line,
        }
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
        let before = r.probe.searches.load(Ordering::SeqCst);
        let start = r.time;
        let mut n = 0;
        while r.time - start < 2.5 {
            n += 1;
            let row = format!("foo {n}");
            put(&r.probe.inner, &[row.as_str()]);
            r.frame(vec![]);
        }
        let during = r.probe.searches.load(Ordering::SeqCst) - before;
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
        let before = r.probe.searches.load(Ordering::SeqCst);
        let mut s = r.probe.inner.screen(SESSION).unwrap();
        s.display_offset = 5;
        s.cells[0].ch = 'z';
        lock(&r.probe.inner.screens).insert(SESSION, s);
        r.wait(0.5);
        assert_eq!(r.probe.searches.load(Ordering::SeqCst), before);
    }

    #[test]
    fn the_current_match_stays_on_its_text_as_output_scrolls_it() {
        let mut r = rig(GRID, Some(vec![hit(-40), hit(-10), hit(2)]));
        r.probe.history.store(100, Ordering::SeqCst);
        r.cmd_f();
        r.type_query("foo");
        r.press(egui::Key::Enter, Modifiers::SHIFT);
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

    /// Writes `find-*.png` into `$FIND_SCREENSHOT_DIR` (skipped when unset).
    #[test]
    fn screenshots() {
        let Some(dir) = std::env::var_os("FIND_SCREENSHOT_DIR") else {
            return;
        };
        let size = egui::vec2(720.0, 300.0);
        let mut r = rig(
            &[
                "~/22nd % cargo test",
                "running 3 tests: foo_bar ok, Foo_baz ok",
                "test result: ok. 3 passed; 0 failed; foo done",
                "",
                "~/22nd % ",
            ],
            None,
        );
        crate::theme::install_fonts(&r.ctx);
        crate::theme::install_style(&r.ctx);
        r.cmd_f();
        r.type_query("foo");
        r.ctx.set_pixels_per_point(2.0);
        let shot = |r: &mut Rig, name: &str| {
            let mut last = None;
            for _ in 0..3 {
                r.time += 0.02;
                let input = egui::RawInput {
                    time: Some(r.time),
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                };
                let view = &mut r.view;
                let mut out = r.ctx.run_ui(input, |ui| {
                    let rect = ui.max_rect();
                    view.ui(ui, rect, true);
                });
                r.textures.apply(&out.textures_delta);
                out.textures_delta.clear();
                last = Some(out);
            }
            let out = last.unwrap();
            let prims = r.ctx.tessellate(out.shapes, 2.0);
            let px = [(size.x * 2.0) as usize, (size.y * 2.0) as usize];
            let fb = raster::render(&prims, &r.textures, px, 2.0, t().bg);
            std::fs::write(std::path::Path::new(&dir).join(name), raster::png(&fb, px)).unwrap();
        };
        shot(&mut r, "find-matches.png");
        r.press(egui::Key::Enter, Modifiers::NONE);
        shot(&mut r, "find-next.png");
        r.type_query("zzz");
        shot(&mut r, "find-no-results.png");
    }

    #[cfg(unix)]
    fn row_text(s: &Screen, row: usize) -> String {
        let cols = usize::from(s.size.cols);
        s.cells[row * cols..(row + 1) * cols]
            .iter()
            .map(|c| c.ch)
            .collect::<String>()
            .trim_end()
            .to_owned()
    }

    #[cfg(unix)]
    fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !f() {
            assert!(std::time::Instant::now() < end, "timed out: {what}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// Once the 5000-row scrollback is full the display offset stops growing while old rows
    /// are evicted; the hits must still follow their text (or go when it is evicted).
    #[cfg(unix)]
    #[test]
    fn highlights_stay_on_their_text_at_the_scrollback_cap() {
        use twenty2nd_client::{Backend as _, InProcessBackend};
        use twenty2nd_term::CommandSpec;
        let backend = Arc::new(InProcessBackend::new());
        let id = backend
            .spawn(
                SpawnSpec {
                    command: CommandSpec {
                        program: "/bin/sh".into(),
                        args: vec!["-c".into(), "stty -echo; echo ready; exec cat".into()],
                        cwd: None,
                        env: Vec::new(),
                        env_remove: Vec::new(),
                    },
                    tag: "/w".into(),
                },
                Size { cols: 80, rows: 24 },
            )
            .unwrap();
        let shows = |needle: &str| {
            backend
                .screen(id)
                .is_some_and(|s| (0..24).any(|r| row_text(&s, r).contains(needle)))
        };
        wait_until("shell ready", || shows("ready"));
        let feed = |from: u32, to: u32| {
            let text: String = (from..to).map(|n| format!("row {n:05}\n")).collect();
            let base = backend.scrolled_rows(id).unwrap();
            backend.write(id, text.as_bytes()).unwrap();
            // The view may be scrolled back: wait on the rows that went into history.
            wait_until("output echoed", || {
                backend.scrolled_rows(id).unwrap().wrapping_sub(base) + 24 > to - from
            });
        };
        feed(0, 5400);
        // Scrolled to the oldest rows kept: pick a row near the top.
        // then ten rows down, so output first grows the offset and then hits the cap.
        backend.scroll(id, 100_000).unwrap();
        backend.scroll(id, -10).unwrap();
        let top = backend.screen(id).unwrap();
        assert!(top.display_offset > 4980, "{}", top.display_offset);
        let target = row_text(&top, 10);
        assert!(target.starts_with("row "), "{target}");

        let mut r = rig_over(backend.clone(), id);
        r.cmd_f();
        r.type_query(&target);
        assert_eq!(r.counter(), "1/1");
        let on_text = |r: &Rig| {
            let bar = r.view.find().unwrap();
            let s = backend.screen(id).unwrap();
            spans(&bar.matches, bar.current, s.display_offset, 24, 80)
                .iter()
                .map(|sp| {
                    row_text(&s, usize::from(sp.row))
                        .chars()
                        .skip(usize::from(sp.col_start))
                        .take(usize::from(sp.col_end - sp.col_start))
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(on_text(&r), std::slice::from_ref(&target));

        // Five rows: the offset grows (the view keeps its text).
        feed(6000, 6005);
        r.wait(0.6);
        assert_eq!(on_text(&r), std::slice::from_ref(&target));
        // Twenty more: the offset reaches the cap, then ten old rows are evicted while it stays.
        feed(6005, 6025);
        r.wait(0.6);
        let off = backend.screen(id).unwrap().display_offset;
        assert!(off >= 4999, "{off}");
        assert_eq!(r.counter(), "1/1", "the match is still there");
        assert_eq!(
            on_text(&r),
            std::slice::from_ref(&target),
            "highlight on the same text"
        );

        // Enough more that the match is evicted: it goes, no stray highlight is left.
        feed(7000, 7040);
        r.wait(0.6);
        assert_eq!(r.counter(), "0 results");
        assert!(on_text(&r).is_empty());
        backend.kill(id).unwrap();
    }
}

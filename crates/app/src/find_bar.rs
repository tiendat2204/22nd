//! Cmd+F find in the terminal, egui side: the bar (docked top-right of a pane) and the adapter
//! that reads a frame's keys into a [`FindFrame`] for the model in
//! `twenty2nd_core::terminal::find` (debounced search, matches, highlight spans).

use eframe::egui::{
    self, pos2, vec2, Align, Align2, InputState, Key, Layout, Modifiers, Rect, Sense, Ui, UiBuilder,
};
use twenty2nd_client::Backend;
use twenty2nd_proto::SessionId;
use twenty2nd_term::Screen;
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::{hline, vline};
use twenty2nd_ui::plate::{PlateButton, Variant};

pub use twenty2nd_core::terminal::find::*;

use crate::shortcuts::{consume_view_key, ViewKey};
use crate::theme::t;

const BAR_W: f32 = 400.0;
const BAR_H: f32 = 42.0;
const BAR_MARGIN: f32 = 8.0;
const BAR_PAD: f32 = 12.0;
const GAP: f32 = 6.0;
const CELL_H: f32 = 22.0;
const TOGGLE_W: f32 = 26.0;
const COUNTER_W: f32 = 72.0;

/// Read this frame's inputs for `bar`, in this order: the find-next / find-previous keys, then
/// (while the field has the keys) Shift+Enter, Enter and Escape, all taken out of the input;
/// then whether input of the user's is left over; then the time.
fn read_frame(ctx: &egui::Context, bar: &FindBar, focused: bool) -> FindFrame {
    let mut nav: Option<bool> = None;
    let mut close = false;
    if focused {
        let (shift, none) = (Modifiers::SHIFT, Modifiers::NONE);
        let p = bar.platform();
        let field_keys = !bar.terminal_has_keys();
        ctx.input_mut(|i| {
            // Shifted form first: on the Mac `consume_key` ignores extra Shift on the event.
            if consume_view_key(i, p, ViewKey::FindPrev) {
                nav = Some(false);
            } else if consume_view_key(i, p, ViewKey::FindNext) {
                nav = Some(true);
            }
            if field_keys {
                if i.consume_key(shift, Key::Enter) {
                    nav = Some(false);
                } else if i.consume_key(none, Key::Enter) {
                    nav = Some(true);
                }
                if i.consume_key(none, Key::Escape) {
                    close = true;
                }
            }
        });
    }
    let user_input = ctx.input(has_user_input);
    FindFrame {
        now: ctx.input(|i| i.time),
        focused,
        nav,
        close,
        user_input,
    }
}

/// The frame carries input of the user's (what the bar took is gone from it by now).
fn has_user_input(i: &InputState) -> bool {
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
}

/// Whether `id`'s bar was not updated in the previous pass (egui's `cumulative_pass_nr` moved
/// on by more than one since its last update): it was not drawn meanwhile (another tab, group
/// or worktree), which core hears of through [`FindBar::hidden`]. A session's first update
/// counts from pass 0, as a fresh bar's did; a stale count left by an earlier bar of the
/// session only matters to a fresh bar, where `hidden` makes no difference.
fn skipped_passes(ctx: &egui::Context, id: SessionId) -> bool {
    let pass = ctx.cumulative_pass_nr();
    let key = egui::Id::unique(("22nd-find-bar-pass", id));
    let last = ctx.data_mut(|d| {
        let last = d.get_temp::<u64>(key).unwrap_or(0);
        d.insert_temp(key, pass);
        last
    });
    pass > last + 1
}

/// Keys, debounce and search for this frame; runs before the terminal handles input.
/// `focused`: this pane has the keyboard. Returns whether the viewport scrolled.
pub fn update(
    bar: &mut FindBar,
    ui: &Ui,
    backend: &dyn Backend,
    id: SessionId,
    screen: &Screen,
    focused: bool,
) -> Outcome {
    if skipped_passes(ui.ctx(), id) {
        bar.hidden();
    }
    let frame = read_frame(ui.ctx(), bar, focused);
    let up = bar.update(frame, backend, id, screen);
    if let Some(d) = up.repaint_after {
        ui.ctx().request_repaint_after(d);
    }
    up.outcome
}

/// Draw the bar docked at the top-right of `pane` and apply its buttons.
pub fn show(
    find: &mut FindBar,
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
        find.focus_field();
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
    let before = find.query().to_owned();
    let field = twenty2nd_ui::widgets::field(&mut row, find.query_mut(), "find");
    if !focused {
        // Another pane has the keyboard: this field must not keep egui's focus.
        if field.has_focus() {
            field.surrender_focus();
        }
    } else if find.want_focus_take() {
        field.request_focus();
    }
    if field.gained_focus() {
        find.field_gained_focus();
    }
    let mut repaint = find.query() != before;

    let (rect, toggle) = row.allocate_exact_size(vec2(TOGGLE_W, CELL_H), Sense::click());
    toggle.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::CheckBox,
            true,
            find.case_sensitive(),
            "match case",
        )
    });
    let (fill, ink) = if find.case_sensitive() {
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
        let case = find.case_sensitive_mut();
        *case = !*case;
        repaint = true;
    }

    let counter = find.counter();
    let (rect, _) = row.allocate_exact_size(vec2(COUNTER_W, CELL_H), Sense::hover());
    let color = if find.found_nothing() {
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
        out.scrolled = find.navigate(next, backend, id, screen);
    }
    if repaint || out.scrolled {
        // The next frame schedules the debounced search / draws the scrolled screen.
        ui.ctx().request_repaint();
    }
    out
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
    use twenty2nd_term::{Match, SearchOpts, Size};

    use super::*;
    use crate::fake_backend::{blank_screen, lock, Call, FakeBackend};
    use crate::terminal_view::OwnedView;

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
        view: OwnedView,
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
        r.view = OwnedView::new(backend, id);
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
        let mut view = OwnedView::new(probe.clone(), SESSION);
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
        assert_eq!(
            r.view.find().unwrap().query(),
            "",
            "no key reached the field"
        );
        assert!(r.writes().is_empty(), "nor the PTY");
        // And back: the field has the keys again.
        r.focused = true;
        r.frame(vec![]);
        r.frame(vec![]);
        assert!(r.ctx.memory(|m| m.focused()).is_some());
        r.frame(vec![Event::Text("ab".into())]);
        assert_eq!(r.view.find().unwrap().query(), "ab");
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
        assert_eq!(r.view.find().unwrap().query(), "ok");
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
        assert_eq!(r.view.find().unwrap().query(), "q");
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
        assert_eq!(r.view.find().unwrap().query(), "foox");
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
        *r.view.find_mut().unwrap().output_rev_mut() += 1;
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
        *r.view.find_mut().unwrap().output_rev_mut() += 1;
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
        assert_eq!(r.view.find().unwrap().query(), "foo");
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
        assert_eq!(r.view.find().unwrap().query(), "pastedfo");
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
        assert_eq!(r.view.find().unwrap().query(), "ệ");
        assert!(r.writes().is_empty());
    }

    /// An Enter the bar takes for navigation is gone from the frame by the time input of the
    /// user's is looked for: alone, it does not mark the frame as the user's.
    #[test]
    fn consumed_keys_do_not_count_as_user_input() {
        let ctx = egui::Context::default();
        let enter = || Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let read = |bar: &FindBar| {
            let input = egui::RawInput {
                events: vec![enter()],
                ..Default::default()
            };
            let mut frame = None;
            ctx.run_ui(input, |ui| frame = Some(read_frame(ui.ctx(), bar, true)))
                .textures_delta
                .clear();
            frame.expect("frame read")
        };
        let mut bar = FindBar::on(twenty2nd_os::Platform::Mac);
        let frame = read(&bar);
        assert_eq!(frame.nav, Some(true), "the bar's Enter");
        assert!(!frame.user_input, "a consumed key is not the user's input");
        // Keys that belong to the terminal are left alone: that Enter is the user's.
        bar.terminal_clicked();
        let frame = read(&bar);
        assert_eq!(frame.nav, None);
        assert!(frame.user_input);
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
        *r.view.find_mut().unwrap().case_sensitive_mut() = true;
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
            spans(bar.matches(), bar.current(), s.display_offset, 24, 80)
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

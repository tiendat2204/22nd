//! ⌘F find in a terminal pane: the bar, its field and its keys, over a probe backend that
//! counts searches. Twins of egui's `find_bar.rs` / `terminal_view.rs` / `fix_tests.rs` find
//! tests (same names). Time is the Harness's fake clock (`advance`); assertions are on the
//! model (`TerminalState::find`), the field and the backend's write log.

mod support;

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{AppContext as _, Entity, Focusable as _};
use support::{sel, Harness};
use twenty2nd_client::{Backend, ConnectionState, SearchPoll, SearchResult, Wakeup};
use twenty2nd_core::commands::{Command, Platform};
use twenty2nd_core::fake_backend::{blank_screen, lock, Call, FakeBackend};
use twenty2nd_core::terminal::find::search_screen;
use twenty2nd_gpui::kit::text_field::TextField;
use twenty2nd_gpui::terminal::view::TerminalView;
use twenty2nd_proto::{SessionDetail, SessionId, SessionInfo, SpawnSpec};
use twenty2nd_term::{Match, Screen, SearchOpts, Size};

/// The fake plus an async `search_start` / `search_poll` (canned `scrollback` matches, or the
/// visible screen's), counted. `plain`: a backend that cannot search the scrollback.
struct Probe {
    inner: Arc<FakeBackend>,
    searches: AtomicUsize,
    scrollback: Mutex<Option<Vec<Match>>>,
    plain: bool,
    /// While set, `search_poll` stays pending.
    hold: AtomicBool,
    ticket: AtomicU64,
    ready: Mutex<Option<(u64, SearchResult)>>,
}

impl Backend for Probe {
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
        *lock(&self.ready) = Some((
            ticket,
            SearchResult {
                matches,
                history: 0,
            },
        ));
        Some(ticket)
    }
    fn search_poll(&self, _: SessionId, ticket: u64) -> SearchPoll {
        if self.hold.load(Ordering::SeqCst) {
            return SearchPoll::Pending;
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
    fn scroll_to(&self, _: SessionId, _: i32, _: u32) -> bool {
        true
    }
    fn scrolled_rows(&self, _: SessionId) -> Option<u32> {
        Some(0)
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

const GRID: &[&str] = &["foo bar foo", "nothing here", "Foo baz"];

struct Rig {
    h: Harness,
    probe: Arc<Probe>,
    view: Entity<TerminalView>,
    id: SessionId,
}

fn grid(rows: &[&str]) -> Screen {
    let mut s = blank_screen(Size { cols: 80, rows: 24 });
    for (r, text) in rows.iter().enumerate() {
        for (c, ch) in text.chars().enumerate() {
            s.cells[r * 80 + c].ch = ch;
        }
    }
    s.cursor = (0, rows.len() as u16);
    s
}

fn rig_with(scrollback: Option<Vec<Match>>, plain: bool) -> Rig {
    let mut h = Harness::new();
    let id = h.add_session();
    let inner = h.backend();
    lock(&inner.screens).insert(id, grid(GRID));
    let probe = Arc::new(Probe {
        inner,
        searches: AtomicUsize::new(0),
        scrollback: Mutex::new(scrollback),
        plain,
        hold: AtomicBool::new(false),
        ticket: AtomicU64::new(0),
        ready: Mutex::new(None),
    });
    let backend: Arc<dyn Backend> = probe.clone();
    let view = h.mount(move |_, cx| cx.new(|cx| TerminalView::new(backend, id, Platform::Mac, cx)));
    h.set_window_active(true);
    let handle = h.with_window(|_, cx| view.read(cx).focus_handle(cx));
    h.focus(&handle);
    h.update_in(&view, |v, cx| v.set_focused(true, cx));
    Rig { h, probe, view, id }
}

fn rig() -> Rig {
    rig_with(None, false)
}

impl Rig {
    fn cmd_f(&mut self) {
        self.h.keys("cmd-f");
    }

    /// Type into whatever has the keyboard, then let the debounce run out.
    fn type_query(&mut self, text: &str) {
        self.h.type_text(text);
        self.h.advance(Duration::from_millis(300));
    }

    fn open(&mut self) -> bool {
        self.h.read_entity(&self.view, |v| v.has_find())
    }

    fn query(&mut self) -> String {
        self.h.read_entity(&self.view, |v| {
            v.state()
                .find
                .as_ref()
                .expect("bar open")
                .query()
                .to_owned()
        })
    }

    fn counter(&mut self) -> String {
        self.h.read_entity(&self.view, |v| {
            v.state().find.as_ref().expect("bar open").counter()
        })
    }

    fn field(&mut self) -> Entity<TextField> {
        self.h
            .read_entity(&self.view, |v| v.find_field())
            .expect("the bar's field")
    }

    fn field_focused(&mut self) -> bool {
        let field = self.field();
        self.h
            .with_window(|window, cx| field.read(cx).focus_handle().is_focused(window))
    }

    fn writes(&self) -> Vec<Call> {
        self.probe
            .inner
            .calls()
            .into_iter()
            .filter(|c| matches!(c, Call::Write(..)))
            .collect()
    }

    fn searches(&self) -> usize {
        self.probe.searches.load(Ordering::SeqCst)
    }

    /// The backend's wakeup (output, a search answer): the view draws again.
    fn wake(&mut self) {
        self.h.read_entity(&self.view, |v| v.waker()).wake();
        self.h.run_until_idle();
    }
}

#[test]
fn cmd_f_opens_and_focuses_the_field() {
    let mut r = rig();
    assert!(!r.open());
    r.cmd_f();
    assert!(r.open());
    assert!(r.field_focused(), "field has focus");
    r.type_query("foo");
    assert_eq!(r.query(), "foo");
    assert!(r.writes().is_empty(), "nothing reached the PTY");
}

#[test]
fn typing_and_keys_in_the_bar_never_reach_the_pty() {
    let mut r = rig();
    r.cmd_f();
    r.h.type_text("fo");
    r.h.keys("up down backspace enter shift-enter ctrl-c pageup tab");
    r.h.set_clipboard("pasted");
    r.h.keys("cmd-v");
    r.h.advance(Duration::from_millis(300));
    assert!(r.writes().is_empty(), "{:?}", r.writes());
    assert_eq!(r.query(), "fpasted");
}

#[test]
fn ime_composition_works_in_the_field() {
    let mut r = rig();
    r.cmd_f();
    r.h.ime(&["e"], "ệ");
    assert_eq!(r.query(), "ệ");
    assert!(r.writes().is_empty());
}

#[test]
fn next_and_prev_wrap_around() {
    let mut r = rig();
    r.cmd_f();
    r.type_query("foo");
    // Case-insensitive: two on row 0 and "Foo" on row 2; the nearest the live screen first.
    assert_eq!(r.counter(), "3/3");
    r.h.keys("enter");
    assert_eq!(r.counter(), "1/3", "next wraps to the first");
    r.h.keys("shift-enter");
    assert_eq!(r.counter(), "3/3", "prev wraps to the last");
    r.h.keys("cmd-g");
    assert_eq!(r.counter(), "1/3");
    r.h.keys("cmd-shift-g");
    assert_eq!(r.counter(), "3/3");
    // The bar's arrows step too.
    let id = r.id;
    r.h.click_on(sel(format!("find-next-{id}")));
    assert_eq!(r.counter(), "1/3");
    r.h.click_on(sel(format!("find-prev-{id}")));
    assert_eq!(r.counter(), "3/3");
    assert!(r.writes().is_empty());
}

#[test]
fn matching_case_narrows_the_results() {
    let mut r = rig();
    r.cmd_f();
    r.type_query("foo");
    let id = r.id;
    r.h.click_on(sel(format!("find-case-{id}")));
    r.h.advance(Duration::from_millis(300));
    assert_eq!(r.counter(), "2/2");
    let case = r.h.read_entity(&r.view, |v| {
        v.state().find.as_ref().unwrap().case_sensitive()
    });
    assert!(case);
}

#[test]
fn escape_closes_and_the_terminal_types_again() {
    let mut r = rig();
    r.cmd_f();
    r.h.keys("escape");
    assert!(!r.open());
    assert!(r.writes().is_empty(), "Esc was the bar's, not the PTY's");
    r.h.type_text("a");
    assert_eq!(r.writes(), vec![Call::Write(r.id, b"a".to_vec())]);
    // The × closes it too.
    r.cmd_f();
    let id = r.id;
    r.h.click_on(sel(format!("find-close-{id}")));
    assert!(!r.open());
    r.h.type_text("b");
    assert_eq!(r.writes().last(), Some(&Call::Write(r.id, b"b".to_vec())));
}

#[test]
fn search_is_debounced_and_not_repeated_while_idle() {
    let mut r = rig_with(Some(Vec::new()), false);
    r.cmd_f();
    r.h.type_text("f");
    r.h.advance(Duration::from_millis(50));
    assert_eq!(r.searches(), 0, "still debouncing");
    r.h.advance(Duration::from_millis(150));
    assert_eq!(r.searches(), 1);
    r.h.advance(Duration::from_secs(1));
    assert_eq!(r.searches(), 1, "idle frames do not search");
    // New output while the bar is open searches again, once.
    let id = r.id;
    r.probe.inner.show_text(id, "fresh output");
    r.wake();
    r.h.advance(Duration::from_millis(50));
    assert_eq!(r.searches(), 1, "output debounces too");
    r.h.advance(Duration::from_millis(150));
    assert_eq!(r.searches(), 2);
    r.h.advance(Duration::from_secs(1));
    assert_eq!(r.searches(), 2);
}

#[test]
fn counter_shows_an_ellipsis_until_the_reply_arrives() {
    let mut r = rig();
    r.cmd_f();
    r.probe.hold.store(true, Ordering::SeqCst);
    r.type_query("foo");
    assert_eq!(r.counter(), "…");
    r.probe.hold.store(false, Ordering::SeqCst);
    // The answer lands: the backend wakes the view.
    r.wake();
    assert_eq!(r.counter(), "3/3");
}

#[test]
fn a_visible_only_backend_is_marked() {
    let mut r = rig_with(None, true);
    r.cmd_f();
    r.type_query("foo");
    assert_eq!(r.counter(), "3/3*");
}

#[test]
fn a_pane_that_loses_the_keyboard_lets_go_of_the_field_and_gets_it_back() {
    let mut r = rig();
    r.cmd_f();
    assert!(r.field_focused());
    let view = r.view.clone();
    r.h.update_in(&view, |v, cx| v.set_focused(false, cx));
    assert!(!r.field_focused(), "the field let go of the keyboard");
    r.h.type_text("zz");
    assert_eq!(r.query(), "", "no key reached the field");
    assert!(r.writes().is_empty(), "nor the PTY");
    r.h.update_in(&view, |v, cx| v.set_focused(true, cx));
    assert!(r.field_focused(), "and has it back");
    r.h.type_text("ab");
    assert_eq!(r.query(), "ab");
    assert!(r.writes().is_empty());
}

#[test]
fn text_committed_as_the_find_bar_closes_stays_out_of_the_shell() {
    let mut r = rig();
    r.cmd_f();
    assert!(r.open(), "Cmd+F opened the bar");
    // A composition still open in the field when Esc closes the bar: it is committed in the
    // field, never into the shell.
    r.h.ime_marks(&["fi", "fix"]);
    r.h.keys("escape");
    assert!(!r.open(), "Escape closed the bar");
    assert!(r.writes().is_empty(), "nothing reached the shell");
    // The next typing is the terminal's again, and only its own.
    r.h.type_text("a");
    assert_eq!(r.writes(), vec![Call::Write(r.id, b"a".to_vec())]);
    // A commit that lands just before the Esc stays in the field too.
    r.cmd_f();
    r.h.ime(&["fi"], "fix");
    r.h.keys("escape");
    assert!(!r.open());
    assert_eq!(r.writes(), vec![Call::Write(r.id, b"a".to_vec())]);
}

/// The workspace: ⌘F in the right group, the focus moves to the left group, then the right
/// pane's find field is clicked. That pane takes the focus and its field the keys.
#[test]
fn clicking_the_find_field_of_an_unfocused_pane_focuses_that_pane() {
    // Two groups: Above (Left keeps one tab list, Rex tabs G20).
    let mut h = Harness::with_bars();
    h.open_rig();
    h.command(Command::SplitGroupRight);
    h.wait_core("the second group's shell", |c| c.pending_spawns.is_empty());
    h.settle();
    let focused = |h: &mut Harness| {
        h.core(|c| {
            let sel = c.layout.selected.clone().unwrap();
            c.layout.worktrees[&sel].focused
        })
    };
    let right = focused(&mut h);
    let session = h
        .frame()
        .panes
        .iter()
        .find(|p| p.group == right)
        .map(|p| p.session)
        .expect("the right pane");
    h.keys("cmd-f");
    let open = h.core(|c| c.terminal(session).and_then(|s| s.find.as_ref()).is_some());
    assert!(open, "⌘F opened the right pane's bar");
    h.command(Command::FocusPrevGroup);
    let left = focused(&mut h);
    assert_ne!(left, right);
    let mark = h.backend().calls().len();
    h.click_on(sel(format!("find-field-{session}")));
    assert_eq!(
        focused(&mut h),
        right,
        "the pane of the clicked bar took the focus"
    );
    // Its field has the keys: typing lands in the query, not in a PTY.
    h.type_text("zq");
    let query = h.core(|c| {
        c.terminal(session)
            .and_then(|s| s.find.as_ref())
            .map(|f| f.query().to_owned())
    });
    assert_eq!(query.as_deref(), Some("zq"));
    assert!(!h.backend().calls()[mark..]
        .iter()
        .any(|c| matches!(c, Call::Write(..))));
}

/// The field's ↑ / ↓ go to its start / end (egui's one-line field).
#[test]
fn up_and_down_in_the_field_go_to_its_start_and_end() {
    let mut r = rig();
    r.cmd_f();
    r.h.type_text("ab");
    r.h.keys("up");
    r.h.type_text("x");
    assert_eq!(r.query(), "xab");
    r.h.keys("down");
    r.h.type_text("y");
    assert_eq!(r.query(), "xaby");
    assert!(r.writes().is_empty());
}

fn shell_focused_group(h: &mut Harness) -> twenty2nd_core::workspace::groups::GroupId {
    h.core(|c| {
        let sel = c.layout.selected.clone().unwrap();
        c.layout.worktrees[&sel].focused
    })
}

fn shell_field_focused(h: &mut Harness, session: SessionId) -> bool {
    let shell = h.shell();
    let view = h.read_entity(&shell, |s| s.views[&session].clone());
    let Some(field) = h.read_entity(&view, |v| v.find_field()) else {
        return false;
    };
    h.with_window(|window, cx| field.read(cx).focus_handle().is_focused(window))
}

fn shell_query(h: &mut Harness, session: SessionId) -> Option<String> {
    h.core(|c| {
        c.terminal(session)
            .and_then(|s| s.find.as_ref())
            .map(|f| f.query().to_owned())
    })
}

/// FW1's `FindBar::hidden` contract in the shell: ⌘F in tab A, another tab, back to A. The
/// pane was not drawn meanwhile, so its bar heard of the gap and its field has the keys again.
#[test]
fn a_bar_on_a_tab_switched_away_and_back_gets_its_field_back() {
    let mut h = Harness::new();
    h.open_rig();
    let a = h.frame().panes[0].session;
    h.keys("cmd-f");
    assert!(shell_field_focused(&mut h, a), "⌘F gave the field the keys");
    h.command(Command::NewTab);
    h.wait_core("the second tab's shell", |c| c.pending_spawns.is_empty());
    h.settle();
    assert!(
        h.frame().panes.iter().all(|p| p.session != a),
        "tab A is not drawn"
    );
    h.command(Command::SelectTab(0));
    assert!(h.frame().panes.iter().any(|p| p.session == a), "back on A");
    assert!(
        shell_field_focused(&mut h, a),
        "the field has the keys again"
    );
    let mark = h.backend().calls().len();
    h.type_text("zq");
    assert_eq!(shell_query(&mut h, a).as_deref(), Some("zq"));
    assert!(!h.backend().calls()[mark..]
        .iter()
        .any(|c| matches!(c, Call::Write(..))));
}

/// A click on `Aa` (or ↑ ↓ ×) of an unfocused pane's bar focuses that pane and its field,
/// as a click on its field does.
#[test]
fn clicking_a_button_on_an_unfocused_panes_bar_focuses_that_pane() {
    // Two groups: Above (Left keeps one tab list, Rex tabs G20).
    let mut h = Harness::with_bars();
    h.open_rig();
    h.command(Command::SplitGroupRight);
    h.wait_core("the second group's shell", |c| c.pending_spawns.is_empty());
    h.settle();
    let right = shell_focused_group(&mut h);
    let session = h
        .frame()
        .panes
        .iter()
        .find(|p| p.group == right)
        .map(|p| p.session)
        .unwrap();
    h.keys("cmd-f");
    h.command(Command::FocusPrevGroup);
    assert_ne!(shell_focused_group(&mut h,), right);
    h.click_on(sel(format!("find-case-{session}")));
    assert_eq!(
        shell_focused_group(&mut h),
        right,
        "the pane took the focus"
    );
    assert!(
        shell_field_focused(&mut h, session),
        "and its field the keys"
    );
    let case = h.core(|c| {
        c.terminal(session)
            .unwrap()
            .find
            .as_ref()
            .unwrap()
            .case_sensitive()
    });
    assert!(case, "the click still toggled");
    // ↓ on the bar does the same.
    h.command(Command::FocusPrevGroup);
    h.click_on(sel(format!("find-next-{session}")));
    assert_eq!(shell_focused_group(&mut h), right);
    assert!(shell_field_focused(&mut h, session));
}

//! The terminal view over the fake backend: resizes, the placeholder, the exit line and the
//! cursor blink's frames. View state and backend calls only, never pixels.

mod support;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext as _, Entity};
use support::{FakeBackend, Harness};
use twenty2nd_client::Backend;
use twenty2nd_core::commands::Platform;
use twenty2nd_core::fake_backend::{blank_screen, lock, Call};
use twenty2nd_core::terminal::colors::TermLook;
use twenty2nd_core::terminal::PADDING_X;
use twenty2nd_gpui::terminal::view::{TerminalView, PLACEHOLDER};
use twenty2nd_proto::SessionId;
use twenty2nd_term::{Exit, Size};

const W: f32 = 1280.;
const H: f32 = 800.;

/// A session with a blank 80x24 screen, unless `screen` is false.
fn session(h: &Harness, screen: bool) -> SessionId {
    let id = h.add_session();
    if screen {
        lock(&h.backend().screens).insert(id, blank_screen(Size { cols: 80, rows: 24 }));
    }
    id
}

fn mount(h: &mut Harness, id: SessionId) -> Entity<TerminalView> {
    let backend: Arc<dyn Backend> = h.backend();
    h.mount(move |_, cx| cx.new(|cx| TerminalView::new(backend, id, Platform::Mac, cx)))
}

fn resizes(backend: &FakeBackend) -> Vec<Size> {
    backend
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Resize(_, s) => Some(s),
            _ => None,
        })
        .collect()
}

/// Columns the grid gets in a window `w` wide with cells `cell_w` wide.
fn cols_for(w: f32, cell_w: f32) -> u16 {
    (((w - 2.0 * PADDING_X) / cell_w).floor() as u16).max(2)
}

#[test]
fn resize_sent_once_per_change() {
    let mut h = Harness::new();
    let id = session(&h, true);
    let view = mount(&mut h, id);
    let cell = h.read_entity(&view, |v| v.cell()).expect("measured");
    let first = resizes(&h.backend());
    assert_eq!(first.len(), 1, "the first frame sends the grid once");
    assert_eq!(first[0].cols, cols_for(W, cell.w));

    // 40 steps of 3 px: one resize per distinct column count, none for the same grid.
    let widths: Vec<f32> = (0..40).map(|i| 600. + 3. * i as f32).collect();
    for &w in &widths {
        h.resize(w, H);
    }
    let sent = resizes(&h.backend());
    let distinct: BTreeSet<u16> = widths.iter().map(|&w| cols_for(w, cell.w)).collect();
    assert_eq!(sent.len() - 1, distinct.len(), "{sent:?}");
    let mut cols: Vec<u16> = sent[1..].iter().map(|s| s.cols).collect();
    cols.dedup();
    assert_eq!(cols.len(), sent.len() - 1, "no repeats");
    assert_eq!(
        h.read_entity(&view, |v| v.state().last_size()),
        sent.last().copied()
    );

    // Redrawing at the same size sends nothing.
    h.update_entity(&view, |_, cx| cx.notify());
    assert_eq!(resizes(&h.backend()).len(), sent.len());
}

#[test]
fn font_size_changes_cell_and_resizes_once() {
    let mut h = Harness::new();
    let id = session(&h, true);
    let view = mount(&mut h, id);
    let before = h.read_entity(&view, |v| v.cell()).unwrap();
    let n = resizes(&h.backend()).len();
    h.update_entity(&view, |v, cx| {
        v.set_font_size(20.0);
        cx.notify();
    });
    let after = h.read_entity(&view, |v| v.cell()).unwrap();
    assert!(
        after.w > before.w && after.h > before.h,
        "{before:?} {after:?}"
    );
    let sent = resizes(&h.backend());
    assert_eq!(sent.len(), n + 1);
    assert_eq!(sent[n].cols, cols_for(W, after.w));
    h.update_entity(&view, |_, cx| cx.notify());
    assert_eq!(resizes(&h.backend()).len(), n + 1);
    // Clamped to the settings' range.
    h.update_entity(&view, |v, cx| {
        v.set_font_size(400.0);
        cx.notify();
    });
    assert_eq!(
        h.read_entity(&view, |v| v.state().look.font_size),
        twenty2nd_core::prefs::settings::FONT_MAX
    );
}

#[test]
fn missing_screen_draws_placeholder() {
    let mut h = Harness::new();
    let id = session(&h, false);
    let view = mount(&mut h, id);
    assert!(h.read_entity(&view, |v| v.frame().placeholder));
    assert_eq!(PLACEHOLDER, "connecting…");

    // The screen arrives, then the session vanishes while drawing (daemon restart).
    lock(&h.backend().screens).insert(id, blank_screen(Size { cols: 80, rows: 24 }));
    h.update_entity(&view, |_, cx| cx.notify());
    assert!(!h.read_entity(&view, |v| v.frame().placeholder));
    assert!(h.read_entity(&view, |v| v.frame().cursor));
    h.backend().restart_daemon();
    h.update_entity(&view, |_, cx| cx.notify());
    assert!(h.read_entity(&view, |v| v.frame().placeholder));
}

#[test]
fn exit_message_shown_on_exit() {
    let mut h = Harness::new();
    let id = session(&h, true);
    let view = mount(&mut h, id);
    assert_eq!(h.read_entity(&view, |v| v.frame().exit.clone()), None);
    lock(&h.backend().infos).get_mut(&id).unwrap().exit = Some(Exit { code: Some(130) });
    h.update_entity(&view, |_, cx| cx.notify());
    assert_eq!(
        h.read_entity(&view, |v| v.frame().exit.clone()),
        Some("process exited (code 130)".to_owned())
    );
}

fn renders(h: &mut Harness, view: &Entity<TerminalView>) -> u64 {
    h.read_entity(view, |v| v.render_count())
}

#[test]
fn blink_off_requests_no_frames() {
    let mut h = Harness::new();
    let id = session(&h, true);
    let view = mount(&mut h, id);
    h.set_window_active(true);
    h.update_entity(&view, |v, cx| v.set_focused(true, cx));
    let n = renders(&mut h, &view);
    h.advance(Duration::from_secs(2));
    assert_eq!(renders(&mut h, &view), n, "idle: no frames");
    assert!(h.read_entity(&view, |v| v.frame().cursor));
}

#[test]
fn blink_on_frames_only_while_focused() {
    let mut h = Harness::new();
    let id = session(&h, true);
    let view = mount(&mut h, id);
    let blink = TermLook {
        blink: true,
        ..TermLook::default()
    };
    h.update_entity(&view, |v, cx| {
        v.set_look(blink);
        cx.notify();
    });
    // Unfocused: no timer, the cursor stays (hollow) and nothing repaints.
    let n = renders(&mut h, &view);
    h.advance(Duration::from_secs(2));
    assert_eq!(renders(&mut h, &view), n, "unfocused: flat");

    // Focused: one frame per phase (500 ms), the cursor on and off.
    // (The test window opens inactive.)
    h.set_window_active(true);
    h.update_entity(&view, |v, cx| v.set_focused(true, cx));
    let n = renders(&mut h, &view);
    let mut seen = BTreeSet::new();
    for _ in 0..4 {
        h.advance(Duration::from_millis(500));
        seen.insert(h.read_entity(&view, |v| v.frame().cursor));
    }
    let frames = renders(&mut h, &view) - n;
    assert!((4..=5).contains(&frames), "{frames} frames in 2 s");
    assert_eq!(seen.len(), 2, "on and off");

    // Unfocused again: flat, and the cursor shows.
    h.update_entity(&view, |v, cx| v.set_focused(false, cx));
    let n = renders(&mut h, &view);
    h.advance(Duration::from_secs(2));
    assert_eq!(renders(&mut h, &view), n, "unfocused again: flat");
    assert!(h.read_entity(&view, |v| v.frame().cursor));

    // Focused in an inactive window: flat too.
    h.update_entity(&view, |v, cx| v.set_focused(true, cx));
    h.set_window_active(false);
    let n = renders(&mut h, &view);
    h.advance(Duration::from_secs(2));
    assert_eq!(renders(&mut h, &view), n, "inactive window: flat");
}

/// The fake, counting `set_wakeup` calls (the fake itself ignores them).
struct CountingWakeups {
    inner: Arc<FakeBackend>,
    wakeups: std::sync::atomic::AtomicUsize,
}

impl Backend for CountingWakeups {
    fn spawn(&self, spec: twenty2nd_proto::SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        self.inner.spawn(spec, size)
    }
    fn sessions(&self) -> anyhow::Result<Vec<twenty2nd_proto::SessionInfo>> {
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
    fn screen(&self, id: SessionId) -> Option<twenty2nd_term::Screen> {
        self.inner.screen(id)
    }
    fn info(&self, id: SessionId) -> Option<twenty2nd_proto::SessionInfo> {
        self.inner.info(id)
    }
    fn connection(&self) -> twenty2nd_client::ConnectionState {
        self.inner.connection()
    }
    fn set_wakeup(&self, f: twenty2nd_client::Wakeup) {
        self.wakeups
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.set_wakeup(f)
    }
}

#[test]
fn view_leaves_the_backend_wakeup_alone() {
    let mut h = Harness::new();
    let id = session(&h, true);
    let counting = Arc::new(CountingWakeups {
        inner: h.backend(),
        wakeups: Default::default(),
    });
    let backend: Arc<dyn Backend> = counting.clone();
    let view = h.mount(move |_, cx| cx.new(|cx| TerminalView::new(backend, id, Platform::Mac, cx)));
    h.update_entity(&view, |v, cx| v.set_focused(true, cx));
    assert_eq!(
        counting.wakeups.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "the backend's one wakeup slot is the owner's"
    );
    // The owner routes changes to the view's waker, which repaints it.
    let waker = h.read_entity(&view, |v| v.waker());
    let n = h.read_entity(&view, |v| v.render_count());
    waker.wake();
    h.run_until_idle();
    assert!(h.read_entity(&view, |v| v.render_count()) > n);
}

#[test]
fn blink_frames_land_on_phase_changes() {
    let mut h = Harness::new();
    let id = session(&h, true);
    let view = mount(&mut h, id);
    let blink = TermLook {
        blink: true,
        ..TermLook::default()
    };
    h.set_window_active(true);
    h.update_entity(&view, |v, cx| {
        v.set_look(blink);
        v.set_focused(true, cx);
        cx.notify();
    });
    for _ in 0..3 {
        let n = renders(&mut h, &view);
        h.advance(Duration::from_millis(499));
        assert_eq!(renders(&mut h, &view), n, "no frame inside a phase");
        h.advance(Duration::from_millis(1));
        assert_eq!(
            renders(&mut h, &view),
            n + 1,
            "one frame at the phase change"
        );
    }
}

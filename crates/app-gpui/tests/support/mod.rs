//! The Harness: the only way view tests drive app-gpui. It runs on gpui's `TestAppContext` /
//! `VisualTestContext` (`test-support`, proven to build at the pin with Command Line Tools), over
//! a temp data root and a fake backend. Tests assert core state and view state, never pixels.
//!
//! Harnesses run one at a time (a process-wide lock): `design::theme::t()` is a process global
//! that every window's render sets.

#![allow(dead_code, reason = "each test binary uses part of the Harness")]

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use gpui::{
    point, px, AnyWindowHandle, App, Bounds, Entity, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, TestAppContext, VisualTestContext, Window,
    WindowHandle,
};
use twenty2nd_client::{Backend, MemoryWorkspace, Workspace};
use twenty2nd_core::daemon::gate::{ConnectFn, DaemonGate};
use twenty2nd_core::daemon::scope::identity_scope;
use twenty2nd_core::daemon::wiring::{Args, DaemonFailure, FailureKind, Wiring};
pub use twenty2nd_core::fake_backend::FakeBackend;
use twenty2nd_gpui::app::{self, Boot, MainWindow, Quitting, Refused};
use twenty2nd_gpui::ime_probe::{self, ImeStep};
use twenty2nd_gpui::shell::ShellServices;
use twenty2nd_gpui::stage::{Begin, Root};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{SessionId, SessionInfo};
use twenty2nd_term::Size;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One Harness at a time per test process.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub struct Harness {
    cx: TestAppContext,
    window: Option<VisualTestContext>,
    root: Option<WindowHandle<Root>>,
    backend: Arc<FakeBackend>,
    paths: Paths,
    /// This user's process names the startup sees (`["22nd"]`: a pre-lock egui app runs).
    pub processes: Vec<String>,
    /// Whether the data root counts as the default one (the legacy-process check runs only
    /// there). The temp root is not, so `false` unless a test says otherwise.
    pub default_root: bool,
    _dir: tempfile::TempDir,
    _serial: MutexGuard<'static, ()>,
}

impl Harness {
    /// A temp data root and a fake backend; no window yet.
    pub fn new() -> Harness {
        Harness::with_cx(TestAppContext::single)
    }

    /// Like [`Harness::new`] in the Above layout: the tab bars in the title row. The gpui
    /// default is the sidebar layout (Left, no bars; Rex UI G1), so tests of the bars start
    /// here: `settings.json` says Above with the Rex layout already adopted.
    pub fn with_bars() -> Harness {
        let h = Harness::new();
        std::fs::write(
            h.paths.root.join("settings.json"),
            r#"{"version":1,"tab_bar_position":"above","rex_layout":true}"#,
        )
        .expect("write settings.json");
        h
    }

    /// Like [`Harness::new`] over the real macOS text system (CoreText) with the bundled fonts
    /// registered, for tests that measure text (the test platform's text system is a no-op).
    pub fn with_real_text() -> Harness {
        let h = Harness::with_cx(|| {
            let text = Arc::new(gpui_apple::AppleTextSystem::new());
            TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, text)
        });
        h.cx.update(|cx| twenty2nd_gpui::fonts::register(cx).expect("fonts register"));
        h
    }

    fn with_cx(make: impl FnOnce() -> TestAppContext) -> Harness {
        let serial = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        twenty2nd_core::test_env::isolate_git();
        let dir = twenty2nd_core::test_env::tempdir();
        let paths = Paths {
            root: dir.path().to_path_buf(),
        };
        let cx = make();
        Harness {
            cx,
            window: None,
            root: None,
            backend: Arc::new(FakeBackend::default()),
            paths,
            processes: Vec::new(),
            default_root: false,
            _dir: dir,
            _serial: serial,
        }
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    /// A wiring on the fake backend: the daemon's (`in_process` false) or the app's.
    pub fn wiring(&self, in_process: bool) -> Wiring {
        let backend: Arc<dyn Backend> = self.backend.clone();
        let ws: Arc<dyn Workspace> = Arc::new(MemoryWorkspace::new(Vec::new()));
        Wiring {
            scope: identity_scope(Arc::clone(&backend)),
            backend,
            ws,
            epoch: Arc::new(|| Some(1)),
            banner: in_process
                .then(|| twenty2nd_core::daemon::wiring::IN_PROCESS_BANNER.to_owned()),
            in_process,
        }
    }

    /// The whole app (`Root`) on the fake backend through the daemon.
    pub fn open(&mut self) {
        let wiring = self.wiring(false);
        self.open_with(Begin::Ready(wiring));
    }

    /// The whole app with terminals in the app process (`--in-process`).
    pub fn open_in_process(&mut self) {
        let wiring = self.wiring(true);
        self.open_with(Begin::Ready(wiring));
    }

    /// The whole app behind the daemon gate; a retry calls `retry`.
    pub fn open_gate(&mut self, kind: FailureKind, retry: ConnectFn) {
        let ws: Arc<dyn Workspace> = Arc::new(MemoryWorkspace::new(Vec::new()));
        let failure = DaemonFailure {
            kind,
            message: "daemon down (test)".into(),
        };
        let gate = DaemonGate::with_connect(self.paths.clone(), ws, failure, retry);
        self.open_with(Begin::Gate(gate));
    }

    /// The whole app, through `app::start`, starting on `begin`.
    pub fn open_with(&mut self, begin: Begin) {
        let processes = self.processes.clone();
        let boot = Boot {
            paths: self.paths.clone(),
            args: Args::default(),
            processes: Box::new(move || processes.clone()),
            default_root: self.default_root,
            begin: Box::new(move |_, _| begin),
        };
        // Nothing leaves the process: no accounts (they would read `$HOME`), no update
        // source, inert notifications (a test may set its own services first).
        self.cx.update(|cx| {
            if !cx.has_global::<ShellServices>() {
                cx.set_global(ShellServices::offline());
            }
            app::start(boot, cx)
        });
        self.cx.run_until_parked();
        let main = self
            .cx
            .read(|cx| cx.try_global::<MainWindow>().map(|m| m.0));
        if let Some(main) = main {
            self.root = Some(main);
            self.window = Some(VisualTestContext::from_window(main.into(), &self.cx));
        } else if let Some(&any) = self.cx.read(|cx| cx.windows()).first() {
            self.window = Some(VisualTestContext::from_window(any, &self.cx));
        }
        self.run_until_idle();
    }

    /// One view alone in a window (standalone view tests).
    pub fn mount<V: Render + 'static>(
        &mut self,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) -> Entity<V> {
        self.cx.update(twenty2nd_gpui::keymap::install);
        let size = gpui::size(px(1280.), px(800.));
        let window = self.cx.update(|cx| {
            let options = gpui::WindowOptions {
                window_bounds: Some(gpui::WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size,
                })),
                ..Default::default()
            };
            cx.open_window(options, build)
        });
        let opened = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot = opened.clone();
        self.cx
            .foreground_executor()
            .spawn(async move { *slot.borrow_mut() = Some(window.await) })
            .detach();
        self.cx.run_until_parked();
        let handle = opened
            .borrow_mut()
            .take()
            .expect("window opened")
            .expect("window");
        let entity = self.cx.read(|cx| handle.entity(cx)).expect("root view");
        self.window = Some(VisualTestContext::from_window(handle.into(), &self.cx));
        self.run_until_idle();
        entity
    }

    fn vcx(&mut self) -> &mut VisualTestContext {
        self.window.as_mut().expect("open() or mount() first")
    }

    /// Space separated, gpui syntax: `"cmd-t escape"`.
    pub fn keys(&mut self, keystrokes: &str) {
        self.vcx().simulate_keystrokes(keystrokes);
        self.run_until_idle();
    }

    pub fn type_text(&mut self, s: &str) {
        self.vcx().simulate_input(s);
        self.run_until_idle();
    }

    /// Compose like an input method: each marked step, then the commit (empty: unmark only).
    /// Drives the input registered with `ime_probe::register`.
    pub fn ime(&mut self, marked_steps: &[&str], commit: &str) {
        let mut steps: Vec<ImeStep> = marked_steps
            .iter()
            .map(|s| ImeStep::Mark((*s).to_owned()))
            .collect();
        steps.push(if commit.is_empty() {
            ImeStep::Unmark
        } else {
            ImeStep::Commit(commit.to_owned())
        });
        for step in steps {
            let driven = self
                .vcx()
                .update(|window, cx| ime_probe::drive(step, window, cx));
            assert!(driven, "no input registered with ime_probe::register");
            self.run_until_idle();
        }
    }

    /// Only the marked steps of a composition (no commit, no unmark): the input is left
    /// composing.
    pub fn ime_marks(&mut self, marked_steps: &[&str]) {
        for s in marked_steps {
            let step = ImeStep::Mark((*s).to_owned());
            let driven = self
                .vcx()
                .update(|window, cx| ime_probe::drive(step, window, cx));
            assert!(driven, "no input registered with ime_probe::register");
            self.run_until_idle();
        }
    }

    /// The test platform's clipboard text.
    pub fn clipboard_text(&self) -> Option<String> {
        self.cx.read_from_clipboard().and_then(|item| item.text())
    }

    pub fn set_clipboard(&mut self, text: &str) {
        self.cx
            .write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
    }

    /// An image alone on the clipboard, as a screenshot copied with ⌃⇧⌘4 (G2).
    pub fn set_clipboard_png(&mut self, bytes: &[u8]) {
        let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes.to_vec());
        self.cx
            .write_to_clipboard(gpui::ClipboardItem::new_image(&image));
    }

    /// A Finder copy of `paths`, as gpui's macOS pasteboard reads it (G2): the paths, then
    /// the pasteboard string (their names, one per line).
    pub fn set_clipboard_files(&mut self, paths: &[&str]) {
        let names: Vec<&str> = paths
            .iter()
            .map(|p| p.rsplit('/').next().unwrap_or(p))
            .collect();
        let entries = vec![
            gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
                paths.iter().map(std::path::PathBuf::from).collect(),
            )),
            gpui::ClipboardEntry::String(gpui::ClipboardString::new(names.join("\n"))),
        ];
        self.cx.write_to_clipboard(gpui::ClipboardItem { entries });
    }

    /// Move the keyboard focus to `handle` in the window.
    pub fn focus(&mut self, handle: &gpui::FocusHandle) {
        let handle = handle.clone();
        self.vcx().update(|window, cx| window.focus(&handle, cx));
        self.run_until_idle();
    }

    /// The window loses / regains its active (key) status.
    pub fn deactivate_window(&mut self) {
        self.vcx().deactivate_window();
        self.run_until_idle();
    }

    pub fn activate_window(&mut self) {
        self.vcx().update(|window, _| window.activate_window());
        self.run_until_idle();
    }

    /// Run `f` with the window (e.g. to measure text with it).
    pub fn with_window<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.vcx().update(f)
    }

    /// Update a mounted view with its window.
    pub fn update_entity<V: 'static, R>(
        &mut self,
        e: &Entity<V>,
        f: impl FnOnce(&mut V, &mut Window, &mut gpui::Context<V>) -> R,
    ) -> R {
        let e = e.clone();
        let r = self
            .vcx()
            .update(|window, cx| e.update(cx, |v, cx| f(v, window, cx)));
        self.run_until_idle();
        r
    }

    /// Read a global (default when unset).
    pub fn read_global<G: gpui::Global + Default, R>(&mut self, f: impl FnOnce(&G) -> R) -> R {
        self.cx.update(|cx| f(cx.default_global::<G>()))
    }

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    pub fn click(&mut self, x: f32, y: f32) {
        self.vcx()
            .simulate_click(Self::at(x, y), Modifiers::default());
        self.run_until_idle();
    }

    /// Click the centre of the element with this debug selector.
    pub fn click_on(&mut self, selector: &'static str) {
        let b = self.bounds_of(selector);
        let c = b.center();
        self.click(f32::from(c.x), f32::from(c.y));
    }

    /// Bounds of the element with this debug selector, from the last frame.
    pub fn bounds_of(&mut self, selector: &'static str) -> Bounds<Pixels> {
        self.vcx()
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("no element {selector:?} in the last frame"))
    }

    pub fn has_element(&mut self, selector: &'static str) -> bool {
        self.vcx().debug_bounds(selector).is_some()
    }

    /// Press at `from`, move in steps to `to`, release there.
    pub fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.drag_after_clicks(from, to, 1);
    }

    /// `clicks` left clicks at (x, y), as the platform counts a double- or triple-click: the
    /// n-th press and release carry `click_count` n.
    pub fn multi_click(&mut self, x: f32, y: f32, clicks: usize) {
        let position = Self::at(x, y);
        let vcx = self.vcx();
        vcx.simulate_mouse_move(position, None, Modifiers::default());
        for n in 1..=clicks {
            vcx.simulate_event(MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: n,
                first_mouse: false,
            });
            vcx.simulate_event(MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: n,
            });
        }
        self.run_until_idle();
    }

    /// The left button goes down at (x, y) as the `clicks`-th click (the pointer moves there
    /// first); [`move_pressed`](Self::move_pressed) and [`release`](Self::release) go on.
    pub fn press(&mut self, x: f32, y: f32, clicks: usize) {
        let position = Self::at(x, y);
        let vcx = self.vcx();
        vcx.simulate_mouse_move(position, None, Modifiers::default());
        vcx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count: clicks,
            first_mouse: false,
        });
        self.run_until_idle();
    }

    /// The pointer moves to (x, y) with the left button down.
    pub fn move_pressed(&mut self, x: f32, y: f32) {
        self.vcx().simulate_event(MouseMoveEvent {
            position: Self::at(x, y),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        });
        self.run_until_idle();
    }

    /// The left button goes up at (x, y), ending the `clicks`-th click.
    pub fn release(&mut self, x: f32, y: f32, clicks: usize) {
        self.vcx().simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: Self::at(x, y),
            modifiers: Modifiers::default(),
            click_count: clicks,
        });
        self.run_until_idle();
    }

    /// A drag whose press is the `clicks`-th click at `from` (2: a double-click drag): the
    /// earlier clicks press and release there first.
    pub fn drag_after_clicks(&mut self, from: (f32, f32), to: (f32, f32), clicks: usize) {
        if clicks > 1 {
            self.multi_click(from.0, from.1, clicks - 1);
        }
        let left = Some(MouseButton::Left);
        let start = Self::at(from.0, from.1);
        let vcx = self.vcx();
        vcx.simulate_mouse_move(start, None, Modifiers::default());
        vcx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: start,
            modifiers: Modifiers::default(),
            click_count: clicks,
            first_mouse: false,
        });
        const STEPS: usize = 8;
        for i in 1..=STEPS {
            let f = i as f32 / STEPS as f32;
            let p = Self::at(from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f);
            vcx.simulate_event(MouseMoveEvent {
                position: p,
                pressed_button: left,
                modifiers: Modifiers::default(),
            });
        }
        vcx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: Self::at(to.0, to.1),
            modifiers: Modifiers::default(),
            click_count: clicks,
        });
        self.run_until_idle();
    }

    /// The pointer moves to (x, y) with no button down (hover).
    pub fn hover(&mut self, x: f32, y: f32) {
        self.vcx()
            .simulate_mouse_move(Self::at(x, y), None, Modifiers::default());
        self.run_until_idle();
    }

    /// G3: the pointer moves to (x, y) with `modifiers` held (⌘: `Modifiers::command()`).
    pub fn hover_with(&mut self, x: f32, y: f32, modifiers: Modifiers) {
        self.vcx()
            .simulate_mouse_move(Self::at(x, y), None, modifiers);
        self.run_until_idle();
    }

    /// G3: the modifiers change (⌘ pressed or released) with the pointer still.
    pub fn modifiers_change(&mut self, modifiers: Modifiers) {
        self.vcx().simulate_modifiers_change(modifiers);
        self.run_until_idle();
    }

    /// G3: the pointer moves to (x, y) and clicks there with `modifiers` held, as the
    /// `clicks`-th click (1: a single click).
    pub fn click_with(&mut self, x: f32, y: f32, modifiers: Modifiers, clicks: usize) {
        let position = Self::at(x, y);
        let vcx = self.vcx();
        vcx.simulate_mouse_move(position, None, modifiers);
        vcx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: clicks,
            first_mouse: false,
        });
        vcx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: clicks,
        });
        self.run_until_idle();
    }

    /// G3: a left press and release at (x, y) with `modifiers` held, with no pointer move
    /// first (the pointer is already there).
    pub fn press_release_here(&mut self, x: f32, y: f32, modifiers: Modifiers) {
        let position = Self::at(x, y);
        let vcx = self.vcx();
        vcx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        });
        vcx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
        });
        self.run_until_idle();
    }

    /// G3: the last URL the app asked the platform to open (`cx.open_url`).
    pub fn opened_url(&mut self) -> Option<String> {
        self.test_cx().opened_url()
    }

    /// A right click (secondary button) at (x, y).
    pub fn right_click(&mut self, x: f32, y: f32) {
        let position = Self::at(x, y);
        let vcx = self.vcx();
        vcx.simulate_mouse_move(position, None, Modifiers::default());
        vcx.simulate_event(MouseDownEvent {
            button: MouseButton::Right,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        });
        vcx.simulate_event(MouseUpEvent {
            button: MouseButton::Right,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
        });
        self.run_until_idle();
    }

    /// One wheel step of `dy` points at (x, y) (negative scrolls the content up, towards
    /// its end).
    pub fn scroll_wheel(&mut self, x: f32, y: f32, dy: f32) {
        let position = Self::at(x, y);
        let vcx = self.vcx();
        vcx.simulate_mouse_move(position, None, Modifiers::default());
        vcx.simulate_event(gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(dy))),
            ..Default::default()
        });
        self.run_until_idle();
    }

    /// The button comes up outside the window (a drag dropped off it).
    pub fn release_outside(&mut self) {
        let outside = Self::at(-50., -50.);
        let vcx = self.vcx();
        vcx.simulate_event(MouseMoveEvent {
            position: outside,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        });
        vcx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: outside,
            modifiers: Modifiers::default(),
            click_count: 1,
        });
        self.run_until_idle();
    }

    /// Run every ready foreground and background task, and draw.
    pub fn run_until_idle(&mut self) {
        self.cx.run_until_parked();
        if let Some(w) = self.window.as_mut() {
            w.run_until_parked();
        }
    }

    /// Wait (real time, up to 5 s) for work on real threads (a daemon retry) to land.
    pub fn wait_until(&mut self, what: &str, f: impl Fn(&Root, &App) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            self.run_until_idle();
            if self.read(&f) {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Move the fake clock forward (timers), then run what became ready.
    pub fn advance(&mut self, d: Duration) {
        self.cx.executor().advance_clock(d);
        self.run_until_idle();
    }

    /// [`Self::advance`] by `d` past the real clock: the fake clock first catches up with
    /// the real time that went by (the core stamps changes with `Instant::now()`, the shell's
    /// pump runs on the executor's clock), so what the core made due `d` from now is due.
    pub fn advance_synced(&mut self, d: Duration) {
        let fake = self.cx.executor().now();
        let lag = std::time::Instant::now().saturating_duration_since(fake);
        self.advance(d + lag);
    }

    /// Frames the root view rendered.
    pub fn render_count(&self) -> u64 {
        let root = self.root.expect("open() first");
        self.cx
            .read(|cx| root.read(cx).map(|r| r.render_count()).unwrap_or(0))
    }

    pub fn read<R>(&mut self, f: impl FnOnce(&Root, &App) -> R) -> R {
        let root = self.root.expect("open() first");
        self.cx.read(|cx| f(root.read(cx).expect("root"), cx))
    }

    /// Run `f` on the root view with its window (e.g. the appearance hook).
    pub fn update_root<R>(
        &mut self,
        f: impl FnOnce(&mut Root, &mut Window, &mut gpui::Context<Root>) -> R,
    ) -> R {
        let root = self.root.expect("open() first");
        let r = self
            .cx
            .update(|cx| root.update(cx, f))
            .expect("root window");
        self.run_until_idle();
        r
    }

    /// Read a mounted view.
    pub fn read_entity<V: 'static, R>(&mut self, e: &Entity<V>, f: impl FnOnce(&V) -> R) -> R {
        self.cx.read(|cx| f(e.read(cx)))
    }

    /// Change a mounted view, then run what became ready (and draw).
    /// Like [`Self::update_entity`] without the window: `f` gets the entity and its context.
    pub fn update_in<V: 'static, R>(
        &mut self,
        e: &Entity<V>,
        f: impl FnOnce(&mut V, &mut gpui::Context<V>) -> R,
    ) -> R {
        let r = self.cx.update(|cx| e.update(cx, f));
        self.run_until_idle();
        r
    }

    /// Resize the window's content to `w` x `h` and draw.
    pub fn resize(&mut self, w: f32, h: f32) {
        self.vcx().simulate_resize(gpui::size(px(w), px(h)));
        self.run_until_idle();
    }

    /// Make the window the key window, or not.
    pub fn set_window_active(&mut self, active: bool) {
        let vcx = self.vcx();
        if active {
            vcx.update(|window, _| window.activate_window());
        } else {
            vcx.deactivate_window();
        }
        self.run_until_idle();
    }

    /// A session on the fake backend, as if spawned earlier; returns its id.
    pub fn add_session(&self) -> SessionId {
        let id = {
            let mut next = lock(&self.backend.next);
            *next += 1;
            *next
        };
        self.backend.add_session(SessionInfo {
            id,
            tag: format!("t{id}"),
            title: None,
            size: Size { cols: 80, rows: 24 },
            exit: None,
            status: Default::default(),
        });
        id
    }

    pub fn backend(&self) -> Arc<FakeBackend> {
        Arc::clone(&self.backend)
    }

    /// The main window opened.
    pub fn has_main_window(&self) -> bool {
        self.root.is_some()
    }

    pub fn windows(&self) -> Vec<AnyWindowHandle> {
        self.cx.read(|cx| cx.windows())
    }

    /// The app asked to quit.
    pub fn quit_requested(&self) -> bool {
        self.cx
            .read(|cx| cx.try_global::<Quitting>().is_some_and(|q| q.0))
    }

    /// The startup refusal (message, detail), if startup refused.
    pub fn refused(&self) -> Option<(String, String)> {
        self.cx.read(|cx| {
            cx.try_global::<Refused>()
                .map(|r| (r.0.clone(), r.1.clone()))
        })
    }

    /// The prompt showing, as (message, detail).
    pub fn prompt(&self) -> Option<(String, String)> {
        self.cx.pending_prompt()
    }

    /// Answer the prompt showing with the button labelled `button`.
    pub fn answer_prompt(&mut self, button: &str) {
        self.cx.simulate_prompt_answer(button);
        self.run_until_idle();
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.window = None;
        self.cx.quit();
    }
}

/// G9a: driving a second window (Settings) and the app.
impl Harness {
    /// Send keys, text and clicks to `window` from now on (made the active window).
    pub fn use_window(&mut self, window: AnyWindowHandle) {
        self.window = Some(VisualTestContext::from_window(window, &self.cx));
        self.activate_window();
    }

    /// The main window, once open.
    pub fn main_handle(&self) -> Option<AnyWindowHandle> {
        self.root.map(Into::into)
    }

    /// Run `f` on the app, then run what became ready (and draw).
    pub fn app<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        let r = self.cx.update(f);
        self.run_until_idle();
        r
    }

    /// The window the platform has as active (key).
    pub fn active_window(&self) -> Option<AnyWindowHandle> {
        self.cx.read(|cx| cx.active_window())
    }

    /// G3: the test platform itself (its system notifications: the identity it posts under,
    /// what it delivered, a simulated click).
    pub fn test_cx(&mut self) -> &mut TestAppContext {
        &mut self.cx
    }
}

/// G5a: the workspace shell over a memory workspace and the fake daemon.
impl Harness {
    /// The rig's workspace: repo `app` at `/r/app` (main) and `/r/app-x` (branch `x`).
    pub fn memory_ws() -> Arc<twenty2nd_client::MemoryWorkspace> {
        use twenty2nd_client::{Repo, RepoKind, Worktree};
        let wt = |path: &str, branch: &str, is_main: bool| Worktree {
            path: path.into(),
            branch: Some(branch.into()),
            head: "0".into(),
            is_main,
            locked: false,
            prunable: false,
        };
        Arc::new(MemoryWorkspace::new(vec![(
            Repo {
                name: "app".into(),
                root: "/r/app".into(),
                kind: RepoKind::Git,
            },
            vec![wt("/r/app", "main", true), wt("/r/app-x", "x", false)],
        )]))
    }

    /// A wiring on the fake daemon over `ws`: the epoch is the fake's (epoch 1 unless the test
    /// set one), commands scoped to it.
    pub fn wiring_on(&self, ws: Arc<dyn Workspace>) -> Wiring {
        use twenty2nd_core::fake_backend::ScopedFake;
        if lock(&self.backend.epoch).is_none() {
            self.backend.set_epoch(Some(1));
        }
        let backend: Arc<dyn Backend> = self.backend.clone();
        let epoch_of = Arc::clone(&self.backend);
        let scope_of = Arc::clone(&self.backend);
        Wiring {
            backend,
            ws,
            epoch: Arc::new(move || *lock(&epoch_of.epoch)),
            scope: Arc::new(move |epoch| {
                Arc::new(ScopedFake {
                    inner: Arc::clone(&scope_of),
                    epoch,
                }) as Arc<dyn Backend>
            }),
            banner: None,
            in_process: false,
        }
    }

    /// The whole app over `ws`, made the key window, waiting (real time) for the core to
    /// start and select its first worktree.
    pub fn open_workspace(&mut self, ws: Arc<dyn Workspace>) {
        let wiring = self.wiring_on(ws);
        self.open_with(Begin::Ready(wiring));
        self.set_window_active(true);
        self.wait_core("the workspace starts", |c| c.started);
    }

    /// [`Self::open_workspace`] on [`Self::memory_ws`], with its first shell in.
    pub fn open_rig(&mut self) {
        self.open_workspace(Self::memory_ws());
        self.wait_core("the first shell", |c| {
            c.pending_spawns.is_empty() && !c.infos.is_empty()
        });
        self.settle();
    }

    pub fn shell(&mut self) -> Entity<twenty2nd_gpui::shell::Shell> {
        self.read(|root, _| root.shell()).expect("the shell runs")
    }

    /// Read the core.
    pub fn core<R>(&mut self, f: impl FnOnce(&twenty2nd_core::workspace::WorkspaceCore) -> R) -> R {
        let shell = self.shell();
        self.cx.read(|cx| f(&shell.read(cx).core()))
    }

    /// Change the core, then let the shell draw.
    pub fn core_mut<R>(
        &mut self,
        f: impl FnOnce(&mut twenty2nd_core::workspace::WorkspaceCore) -> R,
    ) -> R {
        let shell = self.shell();
        let r = self.cx.update(|cx| {
            let r = f(&mut shell.read(cx).core_mut());
            shell.update(cx, |_, cx| cx.notify());
            r
        });
        self.run_until_idle();
        r
    }

    /// What the shell's last frame drew.
    pub fn frame(&mut self) -> twenty2nd_gpui::shell::ShellFrame {
        let shell = self.shell();
        self.cx.read(|cx| shell.read(cx).last_frame().clone())
    }

    /// Let the core's jobs land (real time) and the pump run (both clocks), up to 15 s.
    pub fn wait_core(
        &mut self,
        what: &str,
        f: impl Fn(&twenty2nd_core::workspace::WorkspaceCore) -> bool,
    ) {
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            self.advance_synced(Duration::from_millis(5));
            if self.core(&f) {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Let in-flight jobs finish and the pump settle (≈ 300 ms real time).
    pub fn settle(&mut self) {
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(10));
            self.advance_synced(Duration::from_millis(1));
        }
    }

    /// The selected worktree's group ids, focused group, and each group's active tab's panes.
    pub fn groups(&mut self) -> Vec<(twenty2nd_core::workspace::groups::GroupId, usize)> {
        self.core(|c| {
            let wt = c
                .layout
                .selected
                .as_ref()
                .and_then(|s| c.layout.worktrees.get(s));
            wt.map(|w| w.groups().iter().map(|g| (g.id, g.tabs.len())).collect())
                .unwrap_or_default()
        })
    }

    /// Bounds of a button the last frame recorded, by name.
    pub fn button(&mut self, name: &str) -> twenty2nd_core::geom::Rect {
        self.frame()
            .button(name)
            .unwrap_or_else(|| panic!("no button {name:?}"))
            .1
    }

    /// Click the centre of a core rect.
    pub fn click_rect(&mut self, r: twenty2nd_core::geom::Rect) {
        let c = r.center();
        self.click(c.x, c.y);
    }
}

/// A `&'static str` for a debug selector made at run time (tests only).
pub fn sel(s: impl Into<String>) -> &'static str {
    Box::leak(s.into().into_boxed_str())
}

/// G5a: commands and drawing.
impl Harness {
    /// Dispatch `command`'s action to the focused element (as its key chord would).
    pub fn command(&mut self, command: twenty2nd_core::commands::Command) {
        let action = twenty2nd_gpui::keymap::action_for(command);
        self.vcx()
            .update(|window, cx| window.dispatch_action(action, cx));
        self.run_until_idle();
    }

    /// From now on the app draws nothing (a hidden, occluded or minimised window): only
    /// wakes and timers run.
    pub fn stop_drawing(&mut self) {
        self.cx.skip_drawing();
    }

    /// Frames the shell rendered.
    pub fn shell_renders(&mut self) -> u64 {
        let shell = self.shell();
        self.cx.read(|cx| shell.read(cx).render_count())
    }
}

/// G5a: settings and geometry.
impl Harness {
    /// Change the settings (as the Settings window does), then draw.
    pub fn set_settings(&mut self, f: impl FnOnce(&mut twenty2nd_core::prefs::settings::Settings)) {
        self.app(|cx| {
            let store = twenty2nd_gpui::settings_store::SettingsStore::global(cx);
            store.update(cx, |s, cx| s.update(cx, f));
        });
        self.run_until_idle();
    }

    /// The last frame's layout.
    pub fn layout(&mut self) -> twenty2nd_gpui::shell::groups::Layout {
        self.frame().layout.expect("a frame was drawn")
    }

    /// Drag with the left button from one core point to another.
    pub fn drag_pos(&mut self, from: twenty2nd_core::geom::Pos2, to: twenty2nd_core::geom::Pos2) {
        self.drag((from.x, from.y), (to.x, to.y));
    }
}

/// G5b: a drag held between moves (tab drag and drop).
impl Harness {
    /// Press at `from` and move in steps to `to`, the button still down.
    pub fn drag_hold(&mut self, from: twenty2nd_core::geom::Pos2, to: twenty2nd_core::geom::Pos2) {
        let start = Self::at(from.x, from.y);
        let vcx = self.vcx();
        vcx.simulate_mouse_move(start, None, Modifiers::default());
        vcx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: start,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        });
        const STEPS: usize = 8;
        for i in 1..=STEPS {
            let f = i as f32 / STEPS as f32;
            let p = from + (to - from) * f;
            vcx.simulate_event(MouseMoveEvent {
                position: Self::at(p.x, p.y),
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            });
        }
        self.run_until_idle();
    }

    /// The held button moves the pointer to `to`.
    pub fn drag_move(&mut self, to: twenty2nd_core::geom::Pos2) {
        self.vcx().simulate_event(MouseMoveEvent {
            position: Self::at(to.x, to.y),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        });
        self.run_until_idle();
    }

    /// The held button comes up at `at`.
    pub fn release_at(&mut self, at: twenty2nd_core::geom::Pos2) {
        self.vcx().simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: Self::at(at.x, at.y),
            modifiers: Modifiers::default(),
            click_count: 1,
        });
        self.run_until_idle();
    }
}

/// G5a fix round 1.
impl Harness {
    /// Quit the app now (its quit handlers run, as on ⌘Q). The test keeps the Harness for
    /// reading files; nothing else should be driven afterwards.
    pub fn shutdown(&mut self) {
        self.window = None;
        self.cx.quit();
    }

    /// Open the whole app behind the daemon gate; a retry hands over `wiring`.
    pub fn open_gate_then(&mut self, wiring: Wiring) {
        let slot = Arc::new(Mutex::new(Some(wiring)));
        let retry: ConnectFn = Arc::new(move |_, _| {
            lock(&slot).take().ok_or_else(|| DaemonFailure {
                kind: FailureKind::Unreachable,
                message: "one retry only".into(),
            })
        });
        self.open_gate(FailureKind::Unreachable, retry);
    }
}

/// G7: held keys and the main window's raw keys.
impl Harness {
    /// A key held down: its press, `repeats` auto-repeats (`is_held`), then the release.
    pub fn hold(&mut self, keystroke: &'static str, repeats: usize) {
        let ks = gpui::Keystroke::parse(keystroke).expect("keystroke");
        let vcx = self.vcx();
        for i in 0..=repeats {
            vcx.simulate_event(gpui::KeyDownEvent {
                keystroke: ks.clone(),
                is_held: i > 0,
                prefer_character_input: false,
            });
        }
        vcx.simulate_event(gpui::KeyUpEvent {
            keystroke: ks.clone(),
        });
        self.run_until_idle();
    }
}

/// G9b: file prompts and file drops (the Themes page's import).
impl Harness {
    /// Answer the pending "Open" prompt with `paths` (`None`: cancelled); the prompt's options,
    /// or `None` when nothing asked.
    pub fn answer_path_prompt(
        &mut self,
        paths: Option<Vec<std::path::PathBuf>>,
    ) -> Option<gpui::PathPromptOptions> {
        if !self.cx.did_prompt_for_paths() {
            return None;
        }
        let mut seen = None;
        self.cx.simulate_path_prompt_response(|o| {
            seen = Some(o.clone());
            paths
        });
        self.run_until_idle();
        seen
    }

    /// Files dragged from the desktop and dropped at (x, y) in the current window.
    pub fn drop_files(&mut self, x: f32, y: f32, paths: Vec<std::path::PathBuf>) {
        let position = Self::at(x, y);
        let vcx = self.vcx();
        // A real drag reaches the window with the pointer: gpui's hover test ignores hitboxes
        // while the last input was the keyboard, and a FileDrop event does not reset that.
        vcx.simulate_mouse_move(position, None, gpui::Modifiers::none());
        vcx.simulate_event(gpui::FileDropEvent::Entered {
            position,
            paths: gpui::ExternalPaths(paths.into()),
        });
        vcx.simulate_event(gpui::FileDropEvent::Submit { position });
        self.run_until_idle();
    }
}

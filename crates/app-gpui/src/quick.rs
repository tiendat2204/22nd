//! F5: the Quick Terminal's window (Rex `docs/reference/mac-settings`, Quick Terminal) and the
//! platform's global hotkeys. The session is the core's (`workspace::quick`); the shell owns
//! the window and the toggles (`shell::quick`).
//!
//! **The window** is a gpui `WindowKind::PopUp` with no title bar: on macOS an `NSPanel` that
//! gpui makes non-activating, at the pop-up level, on every Space and over full-screen apps.
//! It is opened once, on the first show, and then only hidden and shown again
//! (`quick_mac::NativeWindow`), so the terminal keeps its scroll and selection. Each show
//! pins it to the top of the screen under the mouse: full width, 40 % of the usable height.
//! It holds one [`TerminalView`] of the core's quick session (state in `core.terminal(id)` like
//! any pane's), focused while shown; "starting…" until the shell is up. It hides itself when it
//! loses the key focus (another app or window clicked) and tells the core.
//!
//! **The hotkey** goes through [`Hotkeys`]: Carbon on macOS ([`CarbonHotkeys`]), a recorder in
//! tests ([`FakeHotkeys`], whose `press` fires it).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use futures::channel::mpsc::UnboundedSender;
use gpui::{
    div, point, px, size, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Subscription,
    Window, WindowBounds, WindowKind, WindowOptions,
};
use twenty2nd_core::commands::Platform;
use twenty2nd_core::quick_terminal::HEIGHT_FRACTION;
use twenty2nd_core::terminal::colors::TermLook;
use twenty2nd_core::workspace::models::pane_metrics;
use twenty2nd_design::theme::t;
use twenty2nd_proto::SessionId;

use crate::color::hsla;
use crate::shared_core::SharedCore;
use crate::terminal::view::TerminalView;

/// Shown while the quick shell starts.
pub const STARTING: &str = "starting…";

/// The platform's global hotkeys (one at a time).
pub trait Hotkeys {
    /// Send each press to `tx` from now on.
    fn listen(&self, tx: UnboundedSender<()>) -> Result<(), String>;
    /// Register `key` (Carbon key code and modifiers) in place of the current one; `None`
    /// unregisters. On an error none is registered.
    fn set(&self, key: Option<(u32, u32)>) -> Result<(), String>;
}

/// Records registrations instead (tests): [`FakeHotkeys::press`] fires the hotkey.
#[derive(Default)]
pub struct FakeHotkeys {
    /// Every `set`, in order.
    pub sets: RefCell<Vec<Option<(u32, u32)>>>,
    /// The next `set` of a key fails with this (taken by another app).
    pub refuse: RefCell<Option<String>>,
    tx: RefCell<Option<UnboundedSender<()>>>,
}

impl FakeHotkeys {
    /// The registered key, if any.
    pub fn current(&self) -> Option<(u32, u32)> {
        self.sets.borrow().last().copied().flatten()
    }

    /// Press the hotkey: true when one is registered and someone listens.
    pub fn press(&self) -> bool {
        self.current().is_some()
            && self
                .tx
                .borrow()
                .as_ref()
                .is_some_and(|tx| tx.unbounded_send(()).is_ok())
    }
}

impl Hotkeys for FakeHotkeys {
    fn listen(&self, tx: UnboundedSender<()>) -> Result<(), String> {
        *self.tx.borrow_mut() = Some(tx);
        Ok(())
    }

    fn set(&self, key: Option<(u32, u32)>) -> Result<(), String> {
        if key.is_some() {
            if let Some(e) = self.refuse.borrow_mut().take() {
                self.sets.borrow_mut().push(None);
                return Err(e);
            }
        }
        self.sets.borrow_mut().push(key);
        Ok(())
    }
}

/// Carbon's `RegisterEventHotKey` (`quick_mac`).
#[cfg(target_os = "macos")]
#[derive(Default)]
pub struct CarbonHotkeys(RefCell<Option<crate::quick_mac::HotKey>>);

#[cfg(target_os = "macos")]
impl Hotkeys for CarbonHotkeys {
    fn listen(&self, tx: UnboundedSender<()>) -> Result<(), String> {
        crate::quick_mac::listen(tx)
    }

    fn set(&self, key: Option<(u32, u32)>) -> Result<(), String> {
        // The old one goes first (dropping it unregisters), so the same chord again never
        // collides with itself.
        self.0.borrow_mut().take();
        if let Some((code, mods)) = key {
            *self.0.borrow_mut() = Some(crate::quick_mac::register(code, mods)?);
        }
        Ok(())
    }
}

/// The app's hotkeys: Carbon on macOS (a recorder elsewhere, which never fires).
pub fn production_hotkeys() -> Rc<dyn Hotkeys> {
    #[cfg(target_os = "macos")]
    {
        Rc::new(CarbonHotkeys::default())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Rc::new(FakeHotkeys::default())
    }
}

/// The window: a borderless pop-up (a non-activating panel on macOS) on the primary display,
/// opened hidden; [`QuickView::present`] places and shows it.
pub fn window_options(cx: &App) -> WindowOptions {
    let display = cx.primary_display();
    let screen = display
        .as_ref()
        .map(|d| d.bounds().size)
        .unwrap_or(size(px(1280.), px(800.)));
    let height = px((f32::from(screen.height) * HEIGHT_FRACTION as f32).round());
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(screen.width, height),
        ))),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: display.map(|d| d.id()),
        ..Default::default()
    }
}

/// The Quick Terminal window's root view.
pub struct QuickView {
    core: SharedCore,
    /// The view of the session it draws, and that session.
    term: Option<(SessionId, Entity<TerminalView>)>,
    focus: FocusHandle,
    /// On screen as far as this view knows (the test platform cannot hide a window).
    visible: bool,
    _activation: Subscription,
}

impl QuickView {
    pub fn new(core: SharedCore, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Focus loss hides it (Rex): another app or window took the keys.
        let activation = cx.observe_window_activation(window, |v: &mut QuickView, window, cx| {
            if !window.is_window_active() && v.visible {
                v.dismiss(window, cx);
                v.core.with_mut(|c| c.quick_hidden());
            }
        });
        QuickView {
            core,
            term: None,
            focus: cx.focus_handle(),
            visible: false,
            _activation: activation,
        }
    }

    /// Place it at the top of the screen under the mouse, show it, and give the terminal the
    /// keys. The AppKit part runs from a task after this update (`quick_mac::NativeWindow`),
    /// so gpui learns the new size; if the panel is not on screen after all, the core hears
    /// it is hidden (the next press shows it again).
    pub fn present(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visible = true;
        self.sync(window, cx);
        #[cfg(target_os = "macos")]
        match crate::quick_mac::native(window) {
            Some(native) => cx
                .spawn(async move |this, cx| {
                    if !native.present() {
                        // Not left ordered in while the core says hidden.
                        native.hide();
                        this.update(cx, |v, cx| {
                            v.visible = false;
                            v.core.with_mut(|c| c.quick_hidden());
                            cx.notify();
                        })
                        .ok();
                    }
                })
                .detach(),
            None => window.activate_window(),
        }
        #[cfg(not(target_os = "macos"))]
        window.activate_window();
        self.focus_terminal(window, cx);
        cx.notify();
    }

    /// Take it off screen (its session lives on), from a task after this update.
    pub fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visible = false;
        #[cfg(target_os = "macos")]
        if let Some(native) = crate::quick_mac::native(window) {
            cx.foreground_executor()
                .spawn(async move { native.hide() })
                .detach();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = window;
        if let Some((_, t)) = &self.term {
            t.update(cx, |t, cx| t.set_focused(false, cx));
        }
        cx.notify();
    }

    /// On screen (as far as this view knows).
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// The session it draws.
    pub fn session(&self) -> Option<SessionId> {
        self.term.as_ref().map(|(id, _)| *id)
    }

    /// The terminal view it draws.
    pub fn terminal(&self) -> Option<&Entity<TerminalView>> {
        self.term.as_ref().map(|(_, t)| t)
    }

    /// Output or a session change: draw again.
    pub fn wake(&self, cx: &mut Context<Self>) {
        if let Some((_, t)) = &self.term {
            t.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    /// Follow the core's quick session: its state gets the pane look, and a new session gets
    /// a new view (the old one goes).
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let platform = Platform::CURRENT;
        let want = self.core.with_mut(|c| {
            let id = c.quick_session().filter(|_| !c.epoch_pending)?;
            // A state and its view are made together (as the shell's panes): a state the core
            // dropped (a new daemon lineage, where the same id may come back) never meets the
            // older view, which holds the old lineage's backend.
            let fresh = c.terminal(id).is_none();
            let prefs = c.prefs;
            let look = TermLook {
                font_size: prefs.font_size,
                improve_contrast: prefs.improve_contrast,
                cursor: prefs.cursor_style,
                blink: prefs.cursor_blink,
            };
            let state = c.terminal_or_insert(id, platform);
            state.set_pane(t().pane, 1.0, pane_metrics(prefs.pane_style).pad);
            state.set_look(look);
            state.copy_on_select = prefs.copy_on_select;
            state.links_open_apps = prefs.links_open_apps;
            Some((id, Arc::clone(&c.scoped), fresh))
        });
        match want {
            None => self.term = None,
            Some((id, _, false)) if self.session() == Some(id) => {}
            Some((id, backend, _)) => {
                let core = self.core.clone();
                let view = cx.new(|cx| TerminalView::in_core(core, backend, id, cx));
                self.term = Some((id, view));
                if self.visible {
                    self.focus_terminal(window, cx);
                }
            }
        }
    }

    fn focus_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let visible = self.visible;
        match &self.term {
            Some((_, view)) => {
                view.update(cx, |v, cx| v.set_focused(visible, cx));
                let handle = view.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
            None => window.focus(&self.focus, cx),
        }
    }
}

impl Focusable for QuickView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for QuickView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(window, cx);
        let theme = t();
        let root = div()
            .id("quick-terminal")
            .track_focus(&self.focus)
            .size_full()
            .bg(hsla(theme.pane));
        match &self.term {
            Some((_, view)) => root.child(view.clone()),
            None => {
                // A failed start says why (the next show tries again).
                let error = self.core.with(|c| c.quick_error().map(str::to_owned));
                root.flex()
                    .items_center()
                    .justify_center()
                    .text_color(hsla(theme.dim))
                    .child(error.unwrap_or_else(|| STARTING.to_owned()))
            }
        }
    }
}

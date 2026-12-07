//! The main window's root view: the startup stage (the daemon gate, then the running app), the
//! quit guard, and the theme (from the settings store and the window's appearance, resolved
//! before the first frame and on every change).

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, PromptLevel, Render, Styled as _, Subscription, Window, WindowAppearance,
};
use twenty2nd_core::daemon::gate::{DaemonGate, GateAction};
use twenty2nd_core::daemon::quit::{quit_message, QuitGuard};
use twenty2nd_core::daemon::stage::Stage;
use twenty2nd_core::daemon::wiring::{Startup, Wiring};
use twenty2nd_core::waker::Waker;
use twenty2nd_design::theme::{resolve_with, set_current, Theme};
use twenty2nd_proto::paths::Paths;

use crate::color::hsla;
use crate::fonts::MONO;
use crate::keymap::{Quit, WORKSPACE};
use crate::running::{self, Running};
use crate::settings_store::SettingsStore;
use crate::waker::waker_in;

/// What the window starts on.
pub enum Begin {
    Ready(Wiring),
    Gate(DaemonGate),
}

impl Begin {
    /// From `core::daemon::wiring::make`'s result.
    pub fn from_startup(startup: Startup, paths: &Paths) -> Begin {
        match startup {
            Startup::Ready(w) => Begin::Ready(w),
            Startup::Failed { ws, failure } => {
                Begin::Gate(DaemonGate::new(paths.clone(), ws, failure))
            }
        }
    }
}

/// Whether the window's (the system's) appearance is dark.
pub fn appearance_is_dark(a: WindowAppearance) -> bool {
    matches!(a, WindowAppearance::Dark | WindowAppearance::VibrantDark)
}

pub struct Root {
    stage: Stage<Running>,
    quit: QuitGuard,
    in_process: bool,
    paths: Paths,
    settings: Entity<SettingsStore>,
    focus: FocusHandle,
    system_dark: bool,
    gate_waker: Waker,
    renders: Arc<AtomicU64>,
    _subs: Vec<Subscription>,
}

impl Root {
    pub fn new(begin: Begin, paths: Paths, window: &mut Window, cx: &mut Context<Self>) -> Root {
        let settings = SettingsStore::global(cx);
        let subs = vec![
            cx.observe(&settings, |this: &mut Root, _, cx| {
                this.apply_theme(cx);
                cx.notify();
            }),
            cx.observe_window_appearance(window, |this, window, cx| {
                this.set_system_dark(appearance_is_dark(window.appearance()), cx);
            }),
        ];
        // The window's close button goes through the quit guard too.
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |root, cx| root.close_requested(window, cx))
                .unwrap_or(true)
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let gate_waker = waker_in(window, cx, Root::poll_gate);
        let (stage, in_process) = match begin {
            Begin::Ready(wiring) => {
                let in_process = wiring.in_process;
                let running = running::start(wiring, &paths, window, cx);
                (Stage::Running(Box::new(running)), in_process)
            }
            Begin::Gate(gate) => (Stage::Gate(gate), false),
        };
        let root = Root {
            stage,
            quit: QuitGuard::new(in_process),
            in_process,
            paths,
            settings,
            focus,
            system_dark: appearance_is_dark(window.appearance()),
            gate_waker,
            renders: Arc::default(),
            _subs: subs,
        };
        // Themes resolve before the first frame.
        root.apply_theme(cx);
        root
    }

    /// The theme for the settings and the system appearance.
    pub fn theme(&self, cx: &App) -> &'static Theme {
        let prefs = self.settings.read(cx).prefs();
        resolve_with(prefs.scheme, prefs.themes, self.system_dark)
    }

    fn apply_theme(&self, cx: &App) -> &'static Theme {
        let theme = self.theme(cx);
        set_current(theme);
        theme
    }

    /// The window's appearance changed (also the test hook: gpui's test window cannot flip its
    /// appearance from outside gpui).
    pub fn set_system_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.system_dark = dark;
        self.apply_theme(cx);
        cx.notify();
    }

    fn start(&mut self, wiring: Wiring, window: &mut Window, cx: &mut Context<Self>) {
        self.quit = QuitGuard::new(wiring.in_process);
        self.in_process = wiring.in_process;
        let running = running::start(wiring, &self.paths, window, cx);
        self.stage = Stage::Running(Box::new(running));
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// A gate button was pressed.
    pub fn gate_act(&mut self, action: GateAction, window: &mut Window, cx: &mut Context<Self>) {
        let Stage::Gate(gate) = &mut self.stage else {
            return;
        };
        if let Some(wiring) = gate.act(action, Some(&self.gate_waker)) {
            self.start(wiring, window, cx);
        }
        cx.notify();
    }

    /// A retry finished (its waker).
    fn poll_gate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Stage::Gate(gate) = &mut self.stage else {
            return;
        };
        if let Some(wiring) = gate.poll() {
            self.start(wiring, window, cx);
        }
        cx.notify();
    }

    /// Quit (⌘Q, the menu) or the window's close button: `true` when the app may close now.
    /// With in-process terminals the confirmation shows instead, and quits on "Quit".
    pub fn close_requested(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.quit.asking().is_some() {
            return false;
        }
        let terminals = match &self.stage {
            Stage::Running(r) => (r.terminal_count)(cx),
            Stage::Gate(_) => 0,
        };
        if !self.quit.on_close_requested(terminals) {
            return true;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            "Quit 22nd?",
            Some(&quit_message(terminals)),
            &["Quit", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let quit = matches!(answer.await, Ok(0));
            this.update(cx, |this, cx| {
                if quit {
                    this.quit.confirm();
                    crate::app::quit_app(cx);
                } else {
                    this.quit.cancel();
                }
            })
            .ok();
        })
        .detach();
        false
    }

    pub fn is_gate(&self) -> bool {
        matches!(self.stage, Stage::Gate(_))
    }

    pub fn is_running(&self) -> bool {
        matches!(self.stage, Stage::Running(_))
    }

    /// The workspace shell, once running.
    pub fn shell(&self) -> Option<gpui::Entity<crate::shell::Shell>> {
        match &self.stage {
            Stage::Running(r) => Some(r.shell.clone()),
            Stage::Gate(_) => None,
        }
    }

    pub fn gate(&self) -> Option<&DaemonGate> {
        match &self.stage {
            Stage::Gate(g) => Some(g),
            Stage::Running(_) => None,
        }
    }

    /// Terminals run in the app process (the quit guard asks).
    pub fn in_process(&self) -> bool {
        self.in_process
    }

    pub fn quit_guard(&self) -> &QuitGuard {
        &self.quit
    }

    pub fn system_dark(&self) -> bool {
        self.system_dark
    }

    /// Frames rendered (flat while idle: no repaint loop).
    pub fn render_count(&self) -> u64 {
        self.renders.load(Ordering::Relaxed)
    }
}

impl Focusable for Root {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders.fetch_add(1, Ordering::Relaxed);
        crate::probe::count(crate::probe::Site::Root);
        // The frame boundary for the status marks' spinner (frames only while one animates).
        crate::kit::spinner::drive(cx);
        let theme = self.apply_theme(cx);
        let body = match &self.stage {
            Stage::Gate(gate) => {
                let this = cx.entity().downgrade();
                let on: crate::gate_view::OnAction = Rc::new(move |action, window, cx| {
                    this.update(cx, |root, cx| root.gate_act(action, window, cx))
                        .ok();
                });
                crate::gate_view::render(gate, theme, on).into_any_element()
            }
            Stage::Running(running) => running.view.clone().into_any_element(),
        };
        div()
            .key_context(WORKSPACE)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                if this.close_requested(window, cx) {
                    crate::app::quit_app(cx);
                }
            }))
            .size_full()
            // The running shell paints the whole window itself (and, under Glass, leaves the
            // chrome see-through); only the gate needs this fill.
            .when(matches!(self.stage, Stage::Gate(_)), |d| {
                d.bg(hsla(theme.bg))
            })
            .text_color(hsla(theme.fg))
            .font_family(MONO)
            .child(body)
    }
}

//! The running app on a wiring. In G1 a placeholder: the title row (traffic lights, drag area)
//! and an empty main area, plus the wiring's banner. G5a replaces the body with the workspace
//! shell over `WorkspaceCore`.

use std::sync::Arc;

use gpui::{
    div, px, AnyView, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _,
    Render, Styled as _, Window,
};
use twenty2nd_client::Backend;
use twenty2nd_core::commands::Platform;
use twenty2nd_core::daemon::wiring::{shell_spec, Wiring};
use twenty2nd_design::theme::t;
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::SpawnSpec;
use twenty2nd_term::Size;

use crate::color::hsla;
use crate::terminal::view::TerminalView;
use crate::title_drag::drag_area;

/// Height of the title row; the traffic lights sit centred in it at (14, 16).
pub const TITLE_ROW: f32 = 46.0;
/// Left inset of the title row's content, clear of the traffic lights.
pub const TRAFFIC_LIGHTS_INSET: f32 = 84.0;

pub struct Running {
    pub view: AnyView,
    /// Terminals the app would close on quit (asked about only when they run in-process).
    pub terminal_count: Box<dyn Fn(&App) -> usize>,
}

struct Placeholder {
    banner: Option<String>,
    terminal: Option<Entity<TerminalView>>,
    /// The demo terminal took the keyboard on the first frame (G3 hand checks).
    focused_demo: bool,
}

impl Render for Placeholder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused_demo {
            if let Some(term) = &self.terminal {
                let handle = gpui::Focusable::focus_handle(term.read(cx), cx);
                window.focus(&handle, cx);
                self.focused_demo = true;
            }
        }
        let theme = t();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                drag_area(div())
                    .h(px(TITLE_ROW))
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl(px(TRAFFIC_LIGHTS_INSET))
                    .bg(hsla(theme.window))
                    .text_color(hsla(theme.dim))
                    .text_size(px(12.))
                    .child("22nd"),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .bg(hsla(theme.bg))
                    .children(self.terminal.clone()),
            )
            .children(self.banner.clone().map(|b| {
                div()
                    .flex_none()
                    .h(px(26.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .bg(hsla(theme.window))
                    .text_color(hsla(theme.waiting))
                    .text_size(px(11.5))
                    .child(b)
            }))
    }
}

/// Developer hook until G5a mounts terminals in the shell: with `TWENTY2ND_GPUI_DEMO` set, the
/// main area shows one terminal on a login shell in the home directory, and the variable's
/// value (when not empty) is typed into it once, as the hand checks need (there is no keyboard
/// input before G3). Only with in-process terminals (`--in-process`): a demo session must not
/// outlive the app in the real daemon. The demo view gets the backend's wakeup (one slot).
pub const DEMO_ENV: &str = "TWENTY2ND_GPUI_DEMO";

fn demo_terminal(
    backend: &Arc<dyn Backend>,
    in_process: bool,
    cx: &mut App,
) -> Option<Entity<TerminalView>> {
    let run = std::env::var(DEMO_ENV).ok()?;
    if !in_process {
        eprintln!("22nd-gpui: {DEMO_ENV} needs --in-process; ignored");
        return None;
    }
    let home = std::env::var_os("HOME").map_or_else(|| "/".into(), std::path::PathBuf::from);
    let spec = SpawnSpec {
        command: shell_spec(&home, None, None),
        tag: home.display().to_string(),
    };
    let id = backend
        .spawn(spec, Size { cols: 80, rows: 24 })
        .map_err(|e| eprintln!("22nd-gpui: demo terminal: {e:#}"))
        .ok()?;
    let _ = backend.attach(id);
    if !run.is_empty() {
        let _ = backend.write(id, format!("{run}\r").as_bytes());
    }
    let owner = Arc::clone(backend);
    let view = cx.new(|cx| {
        let mut view = TerminalView::new(owner, id, Platform::CURRENT, cx);
        view.set_focused(true, cx);
        view
    });
    let waker = view.read(cx).waker();
    backend.set_wakeup(Arc::new(move || waker.wake()));
    Some(view)
}

/// Start the app on `wiring`.
pub fn start(wiring: Wiring, paths: &Paths, _window: &mut Window, cx: &mut App) -> Running {
    let _ = paths;
    let backend: Arc<dyn Backend> = Arc::clone(&wiring.backend);
    let terminal = demo_terminal(&backend, wiring.in_process, cx);
    let view = cx.new(|_| Placeholder {
        banner: wiring.banner.clone(),
        terminal,
        focused_demo: false,
    });
    Running {
        view: view.into(),
        // Placeholder until G5a counts the workspace's sessions.
        terminal_count: Box::new(move |_| backend.sessions().map_or(0, |s| s.len())),
    }
}

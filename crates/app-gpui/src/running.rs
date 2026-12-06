//! The running app on a wiring. In G1 a placeholder: the title row (traffic lights, drag area)
//! and an empty main area, plus the wiring's banner. G5a replaces the body with the workspace
//! shell over `WorkspaceCore`.

use std::sync::Arc;

use gpui::{
    div, px, AnyView, App, AppContext as _, Context, IntoElement, ParentElement as _, Render,
    Styled as _, Window,
};
use twenty2nd_client::Backend;
use twenty2nd_core::daemon::wiring::Wiring;
use twenty2nd_design::theme::t;
use twenty2nd_proto::paths::Paths;

use crate::color::hsla;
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
}

impl Render for Placeholder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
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
            .child(div().flex_1().min_h_0().bg(hsla(theme.bg)))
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

/// Start the app on `wiring`.
pub fn start(wiring: Wiring, paths: &Paths, _window: &mut Window, cx: &mut App) -> Running {
    let _ = paths;
    let backend: Arc<dyn Backend> = Arc::clone(&wiring.backend);
    let view = cx.new(|_| Placeholder {
        banner: wiring.banner.clone(),
    });
    Running {
        view: view.into(),
        // Placeholder until G5a counts the workspace's sessions.
        terminal_count: Box::new(move |_| backend.sessions().map_or(0, |s| s.len())),
    }
}

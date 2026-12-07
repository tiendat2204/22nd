//! The running app on a wiring: the workspace shell ([`Shell`]) over `WorkspaceCore`. The
//! wiring's banner shows in the status line (`core.set_banner`).

use gpui::{AnyView, App, AppContext as _, Entity, Window};
use twenty2nd_core::daemon::wiring::Wiring;
use twenty2nd_proto::paths::Paths;

use crate::shell::Shell;

/// Height of the title row; the traffic lights sit centred in it at (14, 16).
pub const TITLE_ROW: f32 = 46.0;
/// Left inset of the title row's content, clear of the traffic lights.
pub const TRAFFIC_LIGHTS_INSET: f32 = 84.0;

pub struct Running {
    pub view: AnyView,
    pub shell: Entity<Shell>,
    /// Terminals the app would close on quit (asked about only when they run in-process).
    pub terminal_count: Box<dyn Fn(&App) -> usize>,
}

/// Start the app on `wiring`.
pub fn start(wiring: Wiring, paths: &Paths, window: &mut Window, cx: &mut App) -> Running {
    let shell = cx.new(|cx| Shell::new(wiring, paths, window, cx));
    let counted = shell.clone();
    Running {
        view: shell.clone().into(),
        shell,
        terminal_count: Box::new(move |cx| {
            counted.read(cx).shared_core().with(|c| c.terminal_count())
        }),
    }
}

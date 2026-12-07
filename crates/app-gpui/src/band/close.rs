//! The Close band: closing a tab or pane with agents running asks first. Enter stops and
//! closes (focus stays on the band, not on Cancel, as egui).

use twenty2nd_core::models::controls::Action;
use twenty2nd_core::workspace::dialogs;
use twenty2nd_core::workspace::dialogs_flow::{Dialog, DialogOutcome};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::Theme;

use super::{Body, Foot, Kind, Line};

pub fn body(d: &Dialog, theme: &Theme) -> Body {
    let Dialog::Close { tab, agents, .. } = d else {
        unreachable!("a close dialog")
    };
    Body {
        kind: Kind::Close,
        head: Vec::new(),
        lines: vec![Line::new(
            Icon::CircleStop,
            theme.error,
            dialogs::close_message(*agents),
            theme.error,
        )],
        foot: Foot {
            hint: "esc cancels · enter stops and closes",
            action: Action::StopAgentTerminal,
            label: Some(
                if *tab {
                    "stop & close tab"
                } else {
                    "stop & close pane"
                }
                .to_owned(),
            ),
            key: Some("↵"),
            enabled: true,
            busy: None,
            outcome: DialogOutcome::CloseConfirmed,
        },
        existing: None,
        branches: Vec::new(),
        cancellable: true,
    }
}

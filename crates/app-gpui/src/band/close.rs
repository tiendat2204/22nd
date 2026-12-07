//! The Close band: closing a tab or pane with agents running asks first. Enter stops (or,
//! with Undo Close on, parks) and closes (focus stays on the band, not on Cancel, as egui).

use twenty2nd_core::models::controls::Action;
use twenty2nd_core::workspace::dialogs;
use twenty2nd_core::workspace::dialogs_flow::{Dialog, DialogOutcome};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::Theme;

use super::{Body, Foot, Kind, Line};

pub fn body(d: &Dialog, theme: &Theme) -> Body {
    let Dialog::Close {
        tab,
        agents,
        undo_secs,
        ..
    } = d
    else {
        unreachable!("a close dialog")
    };
    // With Undo Close on the agents are parked, not stopped: core words it.
    let copy = dialogs::close_copy(*tab, *agents, *undo_secs);
    Body {
        kind: Kind::Close,
        head: Vec::new(),
        lines: vec![Line::new(
            Icon::CircleStop,
            theme.error,
            copy.message,
            theme.error,
        )],
        foot: Foot {
            hint: copy.hint,
            action: Action::StopAgentTerminal,
            label: Some(copy.label),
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

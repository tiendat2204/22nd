//! The Open link band (G3): ⌘-click on a `file://` or `mailto:` link with Links that open apps
//! at Ask (Rex's Settings > Terminal > Links) asks first. Enter opens it (the keyboard is on
//! the band, as the close band's), Esc cancels. Web links never ask.

use twenty2nd_core::models::controls::Action;
use twenty2nd_core::terminal::links::ask_message;
use twenty2nd_core::workspace::dialogs_flow::{Dialog, DialogOutcome};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::Theme;

use super::{Body, Foot, Kind, Line};

pub fn body(d: &Dialog, theme: &Theme) -> Body {
    let Dialog::OpenLink { url } = d else {
        unreachable!("an open link dialog")
    };
    Body {
        kind: Kind::OpenLink,
        head: Vec::new(),
        lines: vec![Line::new(
            Icon::Link2,
            theme.dim,
            ask_message(url),
            theme.fg,
        )],
        foot: Foot {
            hint: "esc cancels · enter opens",
            action: Action::OpenLink,
            label: None,
            key: Some("↵"),
            enabled: true,
            busy: None,
            outcome: DialogOutcome::OpenLinkConfirmed,
        },
        existing: None,
        branches: Vec::new(),
        cancellable: true,
    }
}

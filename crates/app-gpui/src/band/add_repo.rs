//! The Add repo by path… band (the palette; ⌘O opens the folder picker): a path to a git
//! repository or folder; `~` is the home directory (core expands it when it submits), and the
//! placeholder spells the home out. Tab completes the path against the folders on disk
//! (`dialogs::complete_dir`). Enter or the button on a non-empty path asks for
//! [`DialogOutcome::Submit`]. A folder the picker could not add opens this band with its
//! path and error.

use twenty2nd_core::models::controls::Action;
use twenty2nd_core::workspace::dialogs_flow::{Dialog, DialogOutcome};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::Theme;

use super::{Body, Foot, Kind, Line};

/// The path can be submitted: not empty, and no add runs.
pub fn ready(input: &str, busy: bool) -> bool {
    !busy && !input.trim().is_empty()
}

pub fn body(d: &Dialog, theme: &Theme) -> Body {
    let Dialog::AddRepo {
        input, error, busy, ..
    } = d
    else {
        unreachable!("an add repo dialog")
    };
    let busy = busy.is_some();
    Body {
        kind: Kind::AddRepo,
        head: vec![Line::new(
            Icon::Folder,
            theme.faint,
            "Path to a git repository or folder",
            theme.dim,
        )],
        lines: error.iter().map(|e| Line::warn(e.clone(), theme)).collect(),
        foot: Foot {
            hint: "tab completes · esc cancels · enter adds",
            action: Action::AddRepo,
            label: None,
            key: Some("↵"),
            enabled: ready(input, busy),
            busy: busy.then_some("adding…"),
            outcome: DialogOutcome::Submit,
        },
        existing: None,
        branches: Vec::new(),
        cancellable: !busy,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_path_or_a_running_add_is_not_ready() {
        assert!(ready("~/code/x", false));
        assert!(!ready("  ", false));
        assert!(!ready("~/code/x", true));
    }
}

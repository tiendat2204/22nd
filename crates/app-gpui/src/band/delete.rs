//! The Delete worktree band: what deleting loses (`dialogs::delete_message`), checked again
//! when Delete is pressed; terminals are stopped first, then git deletes. Destructive: the
//! keyboard starts on Cancel, so Enter cancels until the user moves to Delete (Tab).

use twenty2nd_core::models::controls::Action;
use twenty2nd_core::workspace::dialogs;
use twenty2nd_core::workspace::dialogs_flow::{Dialog, DialogOutcome};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;

use super::{Body, Foot, Kind, Line};

/// Icon and colours of line `index` of the preview (egui's `delete_line_style`).
pub fn line_style(index: usize, line: &str, theme: &Theme) -> (Icon, Rgba, Rgba) {
    if index == 0 {
        (Icon::Folder, theme.faint, theme.fg)
    } else if line.starts_with("Branch ") || line.starts_with("Detached") {
        (Icon::GitBranch, theme.faint, theme.dim)
    } else if line.contains("terminal") {
        (Icon::CircleStop, theme.error, theme.error)
    } else if line.contains("will be lost") {
        (Icon::TriangleAlert, theme.waiting, theme.waiting)
    } else {
        (Icon::Check, theme.faint, theme.dim)
    }
}

/// The action's label: it says how many terminals stop.
pub fn label(terminals: usize) -> Option<String> {
    (terminals > 0).then(|| {
        format!(
            "stop {terminals} terminal{} & delete",
            if terminals == 1 { "" } else { "s" }
        )
    })
}

pub fn body(d: &Dialog, theme: &Theme) -> Body {
    let Dialog::Delete {
        terminals,
        preview,
        loading,
        verifying,
        stopping,
        note,
        error,
        busy,
        ..
    } = d
    else {
        unreachable!("a delete dialog")
    };
    let mut lines = Vec::new();
    let ready = match preview {
        None => {
            lines.push(Line::new(
                Icon::LoaderCircle,
                theme.faint,
                "checking…",
                theme.faint,
            ));
            false
        }
        Some(Err(e)) => {
            lines.push(Line::warn(e.to_string(), theme));
            false
        }
        Some(Ok(p)) => {
            for (i, l) in dialogs::delete_message(p, *terminals).iter().enumerate() {
                let (icon, ic, c) = line_style(i, l, theme);
                lines.push(Line::new(icon, ic, l.clone(), c));
            }
            true
        }
    };
    lines.extend(note.iter().map(|n| Line::warn(n.clone(), theme)));
    lines.extend(error.iter().map(|e| Line::warn(e.clone(), theme)));
    let pending = verifying.is_some() || loading.is_some();
    let status = if stopping.is_some() {
        Some("stopping terminals…")
    } else if busy.is_some() {
        Some("deleting…")
    } else {
        None
    };
    Body {
        kind: Kind::Delete,
        head: Vec::new(),
        lines,
        foot: Foot {
            hint: "esc cancels · focus starts on cancel",
            action: Action::DeleteWorktree,
            label: label(*terminals),
            key: None,
            enabled: ready && !pending && status.is_none() && error.is_none(),
            busy: status,
            outcome: DialogOutcome::DeleteConfirmed,
        },
        existing: None,
        branches: Vec::new(),
        cancellable: status.is_none() && !d.busy(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_counts_the_terminals() {
        assert_eq!(label(0), None);
        assert_eq!(label(1).as_deref(), Some("stop 1 terminal & delete"));
        assert_eq!(label(3).as_deref(), Some("stop 3 terminals & delete"));
    }
}

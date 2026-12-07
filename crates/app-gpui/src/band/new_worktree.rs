//! The New worktree band (⌘N, the sidebar's `+`): a new branch (name, base) or an existing one
//! picked from the repo's branches (loaded off the UI thread). Enter or the button on a valid
//! name asks for [`DialogOutcome::Submit`]; the created worktree is then selected with a shell.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Div, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
};
use twenty2nd_core::models::controls::Action;
use twenty2nd_core::workspace::dialogs;
use twenty2nd_core::workspace::dialogs_flow::{Dialog, DialogOutcome};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::Theme;

use super::{field_row, BandFields, BandIntent, Body, Foot, Kind, Line, OnBand};
use crate::color::hsla;
use crate::kit::icon;
use crate::kit::radius::RADIUS_SM;

/// The branch list's height limit.
const LIST_MAX_H: f32 = 132.0;
/// A branch row.
const ROW_H: f32 = 22.0;

/// The name is a valid branch name and no create runs.
pub fn ready(name: &str, busy: bool) -> bool {
    !busy && dialogs::validate_branch_name(name).is_ok()
}

/// The branches whose name contains `filter` (any case), with the selected one marked.
pub fn rows(branches: &[String], filter: &str, name: &str) -> Vec<(String, bool)> {
    let needle = filter.to_lowercase();
    branches
        .iter()
        .filter(|b| b.to_lowercase().contains(&needle))
        .map(|b| (b.clone(), b == name))
        .collect()
}

pub fn body(d: &Dialog, theme: &Theme) -> Body {
    let Dialog::NewWorktree {
        existing,
        name,
        filter,
        branches,
        error,
        busy,
        ..
    } = d
    else {
        unreachable!("a new worktree dialog")
    };
    let busy = busy.is_some();
    let mut lines = Vec::new();
    let mut list = Vec::new();
    if *existing {
        match branches {
            None => lines.push(Line::new(
                Icon::LoaderCircle,
                theme.faint,
                "loading branches…",
                theme.faint,
            )),
            Some(Err(e)) => lines.push(Line::warn(e.to_string(), theme)),
            Some(Ok(all)) => list = rows(all, filter, name),
        }
    }
    if let (Err(why), false) = (dialogs::validate_branch_name(name), name.is_empty()) {
        lines.push(Line::warn(why, theme));
    }
    lines.extend(error.iter().map(|e| Line::warn(e.clone(), theme)));
    Body {
        kind: Kind::NewWorktree,
        head: Vec::new(),
        lines,
        foot: Foot {
            hint: "esc cancels · enter creates",
            action: Action::CreateWorktree,
            label: None,
            key: Some("↵"),
            enabled: ready(name, busy),
            busy: busy.then_some("creating…"),
            outcome: DialogOutcome::Submit,
        },
        existing: Some(*existing),
        branches: list,
        cancellable: !busy,
    }
}

/// The mode toggle, then the name and base fields, or the filter and the branch list.
pub fn fields(content: Div, b: &Body, fields: &BandFields, on: &OnBand, theme: &Theme) -> Div {
    let existing = b.existing.unwrap_or(false);
    let mut toggle = div().flex().gap(px(6.));
    for (mode, text, glyph, name) in [
        (false, "new branch", Icon::GitBranchPlus, "band-new-branch"),
        (
            true,
            "existing branch",
            Icon::GitBranch,
            "band-existing-branch",
        ),
    ] {
        let on = on.clone();
        let selected = existing == mode;
        let (fill, ink) = if selected {
            (theme.surface, theme.fg)
        } else {
            (theme.card, theme.dim)
        };
        let hover = hsla(theme.surface);
        toggle = toggle.child(
            div()
                .id(name)
                .debug_selector(move || name.to_owned())
                .h(px(24.))
                .px(px(10.))
                .rounded(px(RADIUS_SM))
                .flex()
                .items_center()
                .gap(px(6.))
                .bg(hsla(fill))
                .text_color(hsla(ink))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| on(BandIntent::Existing(mode), window, cx))
                .child(icon(glyph, 12.0, hsla(ink)))
                .child(text),
        );
    }
    let mut content = content.child(toggle);
    if existing {
        content = content.children(fields.filter.clone().map(field_row));
        if !b.branches.is_empty() {
            let mut list = div()
                .id("band-branches")
                .max_h(px(LIST_MAX_H))
                .overflow_y_scroll()
                .flex()
                .flex_col();
            for (branch, selected) in &b.branches {
                list = list.child(branch_row(branch, *selected, on, theme));
            }
            content = content.child(list);
        }
    } else {
        content = content
            .children(fields.name.clone().map(field_row))
            .children(fields.base.clone().map(field_row));
    }
    content
}

/// A branch of the existing-branch list: the selected one has the selection fill and bar.
fn branch_row(branch: &str, selected: bool, on: &OnBand, theme: &Theme) -> AnyElement {
    let on = on.clone();
    let name = branch.to_owned();
    let id = SharedString::from(format!("band-branch-{branch}"));
    let selector = id.to_string();
    let hover = hsla(theme.surface);
    div()
        .id(id)
        .debug_selector(move || selector)
        .flex_none()
        .h(px(ROW_H))
        .pl(px(10.))
        .flex()
        .items_center()
        .when_selected(selected, theme)
        .when(!selected, move |d| d.hover(move |s| s.bg(hover)))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| on(BandIntent::Branch(name.clone()), window, cx))
        .child(
            div()
                .text_color(hsla(if selected { theme.fg } else { theme.dim }))
                .child(SharedString::from(branch.to_owned())),
        )
        .into_any_element()
}

trait Selected: Sized {
    fn when_selected(self, selected: bool, theme: &Theme) -> Self;
}

impl Selected for gpui::Stateful<Div> {
    fn when_selected(self, selected: bool, theme: &Theme) -> Self {
        if selected {
            self.bg(hsla(theme.selection))
                .border_l_2()
                .border_color(hsla(theme.fg))
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_filter_by_any_case_and_mark_the_pick() {
        let all = vec!["main".to_owned(), "feat/Login".to_owned(), "x".to_owned()];
        assert_eq!(
            rows(&all, "LOG", "feat/Login"),
            vec![("feat/Login".to_owned(), true)]
        );
        assert_eq!(rows(&all, "", "").len(), 3);
    }

    #[test]
    fn a_valid_name_is_ready_unless_busy() {
        assert!(ready("feat/y", false));
        assert!(!ready("", false));
        assert!(!ready("feat/y", true));
    }
}

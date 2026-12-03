//! tmux-style tab bar: `1:claude*  2:zsh`, active tab inverted.

use eframe::egui::{self, Align2, Color32, CursorIcon, PointerButton, Rect, Sense};
use twenty2nd_proto::{AgentKind, SessionInfo};

use crate::draw::{self, bold, hatch, mono, UI};
use crate::theme::{BG, DIM, FAINT, FG, HAIRLINE};

pub const HEIGHT: f32 = 30.0;
const PAD: f32 = 14.0;
const NEW_W: f32 = 36.0;
const HINT: &str = "⌘T new  ⌘D split  ⌘W close";

/// `1:zsh*` for the active tab, `2:cargo` otherwise.
pub fn tab_label(index: usize, name: &str, active: bool) -> String {
    format!("{}:{}{}", index + 1, name, if active { "*" } else { "" })
}

/// Short name of what runs in a session: the agent, else the terminal title's last word or
/// path component, else `shell`.
pub fn session_name(info: Option<&SessionInfo>, shell: &str) -> String {
    let Some(info) = info else {
        return shell.to_owned();
    };
    match info.status.agent {
        Some(AgentKind::Claude) => return "claude".to_owned(),
        Some(AgentKind::Codex) => return "codex".to_owned(),
        None => {}
    }
    let title = info.title.as_deref().map(str::trim).unwrap_or("");
    if title.is_empty() {
        return shell.to_owned();
    }
    // Shells often title the window `user@host:~/path` or `~/path`: keep the last component.
    let last = title
        .rsplit(['/', ':', ' '])
        .find(|s| !s.is_empty())
        .unwrap_or(title);
    draw::ellipsize(last, 18)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAction {
    Select(usize),
    Close(usize),
    New,
}

/// Draw the tab bar for `names` with `active` highlighted; `marks` gives an optional status
/// colour per tab (agent running or waiting).
pub fn show(
    ui: &mut egui::Ui,
    rect: Rect,
    names: &[String],
    active: usize,
    marks: &[Option<Color32>],
    note: Option<&str>,
) -> Option<TabAction> {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, BG);
    let mut action = None;
    let mut x = rect.min.x;
    for (i, name) in names.iter().enumerate() {
        let is_active = i == active;
        let label = tab_label(i, name, is_active);
        let font = if is_active { bold(UI) } else { mono(UI) };
        let mark_w = if marks.get(i).copied().flatten().is_some() {
            12.0
        } else {
            0.0
        };
        let w = draw::width(&painter, &label, font.clone()) + 2.0 * PAD + mark_w;
        let tab = Rect::from_min_size(egui::pos2(x, rect.min.y), egui::vec2(w, rect.height()));
        x += w;
        let resp = ui
            .interact(tab, egui::Id::unique(("22nd-tab", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let (bg, fg) = if is_active {
            (FG, BG)
        } else if resp.hovered() {
            (BG, FG)
        } else {
            (BG, DIM)
        };
        painter.rect_filled(tab, 0.0, bg);
        painter.text(
            egui::pos2(tab.min.x + PAD, tab.center().y),
            Align2::LEFT_CENTER,
            &label,
            font,
            fg,
        );
        if let Some(c) = marks.get(i).copied().flatten() {
            let sq = Rect::from_center_size(
                egui::pos2(tab.max.x - PAD - 3.0, tab.center().y),
                egui::vec2(6.0, 6.0),
            );
            painter.rect_filled(sq, 0.0, c);
        }
        draw::right_rule(&painter, tab, HAIRLINE);
        if resp.clicked() {
            action = Some(TabAction::Select(i));
        }
        if resp.clicked_by(PointerButton::Secondary) || resp.clicked_by(PointerButton::Middle) {
            action = Some(TabAction::Close(i));
        }
    }
    let new = Rect::from_min_size(egui::pos2(x, rect.min.y), egui::vec2(NEW_W, rect.height()));
    let resp = ui
        .interact(new, egui::Id::unique("22nd-tab-new"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    painter.text(
        new.center(),
        Align2::CENTER_CENTER,
        "+",
        mono(15.0),
        if resp.hovered() { FG } else { FAINT },
    );
    draw::right_rule(&painter, new, HAIRLINE);
    if resp.on_hover_text("New tab (⌘T)").clicked() {
        action = Some(TabAction::New);
    }
    // A connection note (`reconnecting…`) takes the place of the shortcut hint.
    let hint_text = note.unwrap_or(HINT);
    let hint_w = draw::width(&painter, hint_text, mono(11.5)) + 2.0 * PAD;
    let hint = Rect::from_min_max(egui::pos2(rect.max.x - hint_w, rect.min.y), rect.max);
    let fill = Rect::from_min_max(
        egui::pos2(new.max.x, rect.min.y),
        egui::pos2(hint.min.x, rect.max.y),
    );
    if fill.width() > 0.0 {
        hatch(&painter, fill);
        painter.text(
            egui::pos2(hint.min.x + PAD, hint.center().y),
            Align2::LEFT_CENTER,
            hint_text,
            mono(11.5),
            FAINT,
        );
        painter.vline(
            hint.min.x + 0.5,
            hint.y_range(),
            egui::Stroke::new(1.0, HAIRLINE),
        );
    }
    draw::bottom_rule(&painter, rect, HAIRLINE);
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_proto::AgentStatus;
    use twenty2nd_term::Size;

    fn info(title: Option<&str>, agent: Option<AgentKind>) -> SessionInfo {
        SessionInfo {
            id: 1,
            tag: "/w".into(),
            title: title.map(Into::into),
            size: Size { cols: 80, rows: 24 },
            exit: None,
            status: AgentStatus {
                agent,
                ..Default::default()
            },
        }
    }

    #[test]
    fn labels_are_tmux_style() {
        assert_eq!(tab_label(0, "claude", true), "1:claude*");
        assert_eq!(tab_label(2, "zsh", false), "3:zsh");
    }

    #[test]
    fn session_names() {
        assert_eq!(session_name(None, "zsh"), "zsh");
        assert_eq!(session_name(Some(&info(None, None)), "zsh"), "zsh");
        assert_eq!(
            session_name(Some(&info(Some("x"), Some(AgentKind::Claude))), "zsh"),
            "claude"
        );
        assert_eq!(
            session_name(Some(&info(Some("me@mac:~/code/api"), None)), "zsh"),
            "api"
        );
        assert_eq!(session_name(Some(&info(Some("vim"), None)), "zsh"), "vim");
    }
}

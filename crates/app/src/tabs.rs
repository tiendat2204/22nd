//! tmux-style tab bar (`context-a`): `1:claude*` tabs with an icon and a close plate, the
//! active tab inverted, a new-tab plate, the hatched drag strip and the split plates.

use eframe::egui::{self, pos2, vec2, Align2, CursorIcon, PointerButton, Rect, Sense};
use twenty2nd_proto::{AgentKind, SessionInfo};
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::{hatch_clipped, hline, vline};
use twenty2nd_ui::tokens::{FONT_BODY_SIZE, LAYOUT_TAB_PAD, PLATE_ICON_ONLY, PLATE_SM_ICON_ONLY};

use crate::chrome;
use crate::controls::{self, Action};
use crate::draw;
use crate::theme::{BG, DIM, FAINT, FG, HAIRLINE, SURFACE};

const PAD: f32 = LAYOUT_TAB_PAD;
/// Gap between a tab's icon, label and close plate.
const GAP: f32 = 8.0;
/// Room right of the close plate.
const CLOSE_PAD: f32 = 6.0;
/// Padding either side of the new-tab plate and the tool plates.
const CELL_PAD: f32 = 5.0;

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

/// What one tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabInfo {
    pub name: String,
    /// An agent runs in one of the tab's panes (bot icon).
    pub agent: bool,
    /// Closing it stops a running agent: the close plate hovers red.
    pub agent_running: bool,
}

/// The tab's icon: a bot for an agent, a terminal otherwise.
pub fn tab_icon(info: &TabInfo) -> Icon {
    if info.agent {
        Icon::Bot
    } else {
        Icon::SquareTerminal
    }
}

/// The close plate's action: red hover when it would stop an agent.
pub fn close_action(info: &TabInfo) -> Action {
    if info.agent_running {
        Action::CloseTabWithAgent
    } else {
        Action::CloseTab
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAction {
    Select(usize),
    Close(usize),
    New,
    SplitRight,
    SplitDown,
}

/// Draw the tab bar for `tabs` with `active` highlighted. The hatched strip drags the window.
pub fn show(ui: &mut egui::Ui, rect: Rect, tabs: &[TabInfo], active: usize) -> Option<TabAction> {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, BG);
    let mut action = None;
    let mut x = rect.min.x;
    let icon_font = fonts::icon(13.0);
    for (i, info) in tabs.iter().enumerate() {
        let is_active = i == active;
        let label = tab_label(i, &info.name, is_active);
        let font = if is_active {
            fonts::strong(FONT_BODY_SIZE)
        } else {
            fonts::body()
        };
        let text_w = draw::width(&painter, &label, font.clone());
        let w = PAD + 13.0 + GAP + text_w + GAP + PLATE_SM_ICON_ONLY + CLOSE_PAD;
        let tab = Rect::from_min_size(pos2(x, rect.min.y), vec2(w, rect.height()));
        x += w;
        let resp = ui
            .interact(tab, egui::Id::unique(("22nd-tab", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let (bg, fg) = if is_active {
            (FG, BG)
        } else if resp.hovered() {
            (SURFACE, FG)
        } else {
            (BG, DIM)
        };
        painter.rect_filled(tab, 0.0, bg);
        let icon = painter.layout_no_wrap(tab_icon(info).to_string(), icon_font.clone(), fg);
        painter.galley(
            pos2(tab.min.x + PAD, tab.center().y - icon.size().y / 2.0),
            icon,
            fg,
        );
        painter.text(
            pos2(tab.min.x + PAD + 13.0 + GAP, tab.center().y),
            Align2::LEFT_CENTER,
            &label,
            font,
            fg,
        );
        let close = Rect::from_min_size(
            pos2(tab.max.x - CLOSE_PAD - PLATE_SM_ICON_ONLY, tab.min.y),
            vec2(PLATE_SM_ICON_ONLY, tab.height()),
        );
        let closed = controls::in_rect(ui, close, false, |ui| {
            controls::button(ui, close_action(info), true)
                .on_hover_text("Close tab (⌘⇧W)")
                .clicked()
        });
        vline(&painter, tab.max.x - 0.5, tab.y_range(), HAIRLINE);
        if closed {
            action = Some(TabAction::Close(i));
        } else if resp.clicked() {
            action = Some(TabAction::Select(i));
        }
        if resp.clicked_by(PointerButton::Secondary) || resp.clicked_by(PointerButton::Middle) {
            action = Some(TabAction::Close(i));
        }
    }
    let new = Rect::from_min_size(
        pos2(x, rect.min.y),
        vec2(PLATE_ICON_ONLY + 2.0 * CELL_PAD, rect.height()),
    );
    let clicked = controls::in_rect(ui, new.shrink2(vec2(CELL_PAD, 0.0)), false, |ui| {
        controls::button(ui, Action::NewTab, false)
            .on_hover_text("New tab (⌘T)")
            .clicked()
    });
    if clicked {
        action = Some(TabAction::New);
    }
    vline(&painter, new.max.x - 0.5, new.y_range(), HAIRLINE);

    // Tools on the right: split right / split down, each with its shortcut.
    let hint_font = egui::FontId::monospace(11.5);
    let tools: [(Action, &str, TabAction); 2] = [
        (Action::SplitRight, "⌘D", TabAction::SplitRight),
        (Action::SplitDown, "⌘⇧D", TabAction::SplitDown),
    ];
    let hints_w: f32 = tools
        .iter()
        .map(|(_, k, _)| draw::width(&painter, k, hint_font.clone()) + 4.0 + 10.0)
        .sum();
    let tools_w = 2.0 * 10.0 + tools.len() as f32 * PLATE_ICON_ONLY + hints_w;
    let tools_rect = Rect::from_min_max(pos2(rect.max.x - tools_w, rect.min.y), rect.max);
    let fill = Rect::from_min_max(
        pos2(new.max.x, rect.min.y),
        pos2(tools_rect.min.x, rect.max.y),
    );
    if fill.width() > 0.0 {
        hatch_clipped(&painter, fill.shrink2(vec2(0.0, 0.5)));
        chrome::drag_area(ui, fill, egui::Id::unique("22nd-tabbar-drag"));
    }
    if tools_rect.min.x >= new.max.x {
        vline(&painter, tools_rect.min.x + 0.5, rect.y_range(), HAIRLINE);
        let inner = tools_rect.shrink2(vec2(10.0, 0.0));
        controls::in_rect(ui, inner, false, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (act, key, out) in tools {
                if controls::button(ui, act, false).clicked() {
                    action = Some(out);
                }
                let g = ui
                    .painter()
                    .layout_no_wrap(key.to_owned(), hint_font.clone(), FAINT);
                let (r, _) =
                    ui.allocate_exact_size(vec2(g.size().x + 10.0, g.size().y), Sense::hover());
                ui.painter().galley(pos2(r.min.x + 2.0, r.min.y), g, FAINT);
            }
        });
    }
    hline(&painter, rect.max.y - 0.5, rect.x_range(), HAIRLINE);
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

    fn tab(name: &str, agent: bool, running: bool) -> TabInfo {
        TabInfo {
            name: name.into(),
            agent,
            agent_running: running,
        }
    }

    #[test]
    fn icons_and_close_follow_the_agent() {
        assert_eq!(tab_icon(&tab("claude", true, true)), Icon::Bot);
        assert_eq!(tab_icon(&tab("zsh", false, false)), Icon::SquareTerminal);
        assert_eq!(
            close_action(&tab("claude", true, true)),
            Action::CloseTabWithAgent
        );
        assert_eq!(close_action(&tab("zsh", false, false)), Action::CloseTab);
    }

    #[test]
    fn tabbar_passes_audit() {
        let tabs = [
            tab("claude", true, true),
            tab("cargo", false, false),
            tab("zsh", false, false),
        ];
        for ppp in [1.0, 1.5, 2.0] {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            crate::theme::install_style(&ctx);
            ctx.set_pixels_per_point(ppp);
            for hover in [None, Some(pos2(500.0, 18.0))] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0))),
                    events: hover.map(egui::Event::PointerMoved).into_iter().collect(),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let bar = Rect::from_min_max(pos2(300.0, 0.0), pos2(1440.0, 36.0));
                    assert_eq!(show(ui, bar, &tabs, 0), None);
                });
                out.textures_delta.clear();
                twenty2nd_ui::audit::assert_portfolio_shapes(&out.shapes);
            }
        }
    }
}

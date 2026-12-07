//! The Rex pane header, on the pane's own background: the program glyph and the title on the
//! left; the status text (`running · 4m`, `needs you`, `done`), its mark, then split right /
//! split down / maximize (restore; only in a tab of more than one pane) / close on the right.
//! A narrow pane drops buttons in that order before its title is cut (core's [`header_fit`]);
//! every button's tooltip names its shortcut ([`HeaderButton::spec`]). Placed right to left
//! with egui's metrics, so both frontends cut the same title at the same width.
//!
//! Program status (G1): an unfocused pane whose program is blocked reads its message in place
//! of `needs you` (in the subtitle colour `dim`, cut to [`MSG_MAX_W`] so the buttons stay); a
//! Running program's progress is a static pie; the focused pane's mark stands still.
//!
//! Ports chip (F6, Rex `terminal.ports_changed`): when the session's processes listen on TCP
//! ports (the daemon's `Ports`), a chip `:5173` (`+N` for more) sits left of the status text;
//! a click opens `http://localhost:<port>` in the browser. It is the first thing to go in a
//! narrow header: shown only while the title keeps its minimum width (core's
//! [`ports_chip_fits`]).
//!
//! Copy mode (F3): while the pane is in copy mode a small `COPY` mark sits left of the status
//! text (and of the ports chip), under the same rule: shown only while the title keeps its
//! minimum width.

use gpui::{
    div, px, AnyElement, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_core::commands::Command;
use twenty2nd_core::geom::{pos2, vec2, Rect};
use twenty2nd_core::models::measure::{fit_width, TextStyle};
use twenty2nd_core::models::tabs::Program;
use twenty2nd_core::workspace::groups::GroupId;
use twenty2nd_core::workspace::models::{
    header_fit, pane_header_right, port_url, ports_chip_fits, ports_chip_text, reserved_status,
    HeaderButton, HeaderFit, HEADER_BTN, HEADER_BTN_GAP, HEADER_BTN_LEAD, HEADER_CHIP_GAP,
    HEADER_CHIP_H, HEADER_CHIP_PAD_X, HEADER_ICON, HEADER_ICON_GAP, HEADER_ICON_GLYPH, HEADER_MARK,
    HEADER_MARK_GAP, HEADER_RIGHT_INSET, HEADER_STATUS_GAP, HEADER_STATUS_SIZE, HEADER_TITLE_SIZE,
};
use twenty2nd_core::workspace::panes::PaneId;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::t;
use twenty2nd_design::tokens::LAYOUT_PANE_PAD_X;
use twenty2nd_design::Rgba;
use twenty2nd_proto::SessionId;

use super::groups::LayoutInput;
use super::tab_bar::program_glyph;
use super::{place, Act, Intent, Recorder};
use crate::color::hsla;
use crate::fonts::MONO;
use crate::kit::measure::font_for;
use crate::kit::radius::RADIUS_SM;
use crate::kit::status_mark::still_mark;
use crate::kit::{icon, status_mark};
use crate::tab_status::pane_extras;

/// The copy-mode mark's text (F3).
pub const COPY_MARK: &str = "COPY";

/// The widest a blocked message may be in a header, in points, and as a share of the header.
pub const MSG_MAX_W: f32 = 260.0;
pub const MSG_MAX_SHARE: f32 = 0.4;

/// One header button as placed.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderBtn {
    pub button: HeaderButton,
    pub rect: Rect,
    pub icon: twenty2nd_design::icons::Icon,
    pub tip: String,
    pub command: Command,
}

/// The ports chip as placed.
#[derive(Debug, Clone, PartialEq)]
pub struct PortsChip {
    /// `:5173` or `:3000 +1`.
    pub text: String,
    pub rect: Rect,
    /// What a click opens (`http://localhost:<first port>`).
    pub url: String,
    /// Its tooltip: the URL, and every port when there are more.
    pub tip: String,
}

/// A header's plan.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderPlan {
    pub rect: Rect,
    pub fit: HeaderFit,
    pub program: Program,
    pub icon: Rect,
    /// The title as cut, where it starts, its colour (`fg` focused, `dim` otherwise).
    pub title: String,
    pub title_at: f32,
    pub title_color: Rgba,
    /// The status text, its colour and right edge.
    pub status: Option<(String, Rgba, f32)>,
    pub mark: Option<(MarkKind, Rect)>,
    /// A Running program's progress: the mark is the pie (G1).
    pub progress: Option<u8>,
    /// The mark stands still (the focused pane: no spinner frames).
    pub still: bool,
    pub buttons: Vec<HeaderBtn>,
    /// The ports chip, when the session listens on a port and the header has room.
    pub ports: Option<PortsChip>,
    /// The `COPY` mark, while the pane is in copy mode and the header has room (F3).
    pub copy: Option<Rect>,
}

/// Plan the header of `session`'s pane in `head`.
pub fn plan_header(
    core: &WorkspaceCore,
    head: Rect,
    session: SessionId,
    focused: bool,
    (zoomed, zoomable): (bool, bool),
    input: &LayoutInput,
) -> HeaderPlan {
    let m = input.measure;
    let theme = t();
    let info = core.infos.get(&session);
    let status = core.pane_header_status(session);
    let age = core.run_age(session, input.now, input.now_unix);
    let mark = Option::<MarkKind>::from(status).filter(|_| status.shows_mark());
    let title = core.pane_title(session);
    let title_style = TextStyle::Strong(HEADER_TITLE_SIZE);
    let status_style = TextStyle::Mono(HEADER_STATUS_SIZE);
    let (msg, progress) = pane_extras(core, session, focused);
    let status_text = match msg {
        Some(msg) => {
            let room = (head.width() * MSG_MAX_SHARE).clamp(0.0, MSG_MAX_W);
            Some((fit_width(m, &msg, status_style, room), theme.dim))
        }
        None => pane_header_right(status, age),
    };
    let title_w = m.width(&title, title_style);
    let status_w = status_text
        .as_ref()
        .map_or(0.0, |(s, _)| m.width(reserved_status(s), status_style));
    let fit = header_fit(head.width(), title_w, status_w, mark.is_some(), zoomable);
    let y = head.center().y;
    let mut x = head.max.x - HEADER_RIGHT_INSET;
    let mut buttons = Vec::new();
    for (i, b) in fit.buttons.iter().rev().enumerate() {
        if i > 0 {
            x -= HEADER_BTN_GAP;
        }
        let r = Rect::from_min_size(
            pos2(x - HEADER_BTN, y - HEADER_BTN / 2.0),
            vec2(HEADER_BTN, HEADER_BTN),
        );
        x = r.min.x;
        let (icon, tip, command) = b.spec(zoomed, input.platform);
        buttons.push(HeaderBtn {
            button: *b,
            rect: r,
            icon,
            tip,
            command,
        });
    }
    buttons.reverse();
    if !fit.buttons.is_empty() {
        x -= HEADER_BTN_LEAD;
    }
    let mark = mark.map(|kind| {
        let r = Rect::from_min_size(
            pos2(x - HEADER_MARK, y - HEADER_MARK / 2.0),
            vec2(HEADER_MARK, HEADER_MARK),
        );
        x -= HEADER_MARK + HEADER_MARK_GAP;
        (kind, r)
    });
    let mut status = None;
    if let (true, Some((text, color))) = (fit.status, status_text) {
        status = Some((text, color, x));
        x -= status_w.max(0.0);
    }
    x -= HEADER_STATUS_GAP;
    let left = head.min.x + LAYOUT_PANE_PAD_X;
    let icon = Rect::from_min_size(
        pos2(left, y - HEADER_ICON / 2.0),
        vec2(HEADER_ICON, HEADER_ICON),
    );
    let title_at = icon.max.x + HEADER_ICON_GAP;
    let ports = core.pane_ports(session);
    let ports = ports_chip_text(&ports).and_then(|text| {
        let chip_w = m.width(&text, status_style) + 2.0 * HEADER_CHIP_PAD_X;
        if !ports_chip_fits(x - title_at, chip_w, title_w) {
            return None;
        }
        let rect = Rect::from_min_size(
            pos2(x - chip_w, y - HEADER_CHIP_H / 2.0),
            vec2(chip_w, HEADER_CHIP_H),
        );
        x = rect.min.x - HEADER_CHIP_GAP;
        let url = port_url(ports[0]);
        let tip = if ports.len() > 1 {
            let all: Vec<String> = ports.iter().map(u16::to_string).collect();
            format!("Open {url} (listening on {})", all.join(", "))
        } else {
            format!("Open {url}")
        };
        Some(PortsChip {
            text,
            rect,
            url,
            tip,
        })
    });
    let copying = core.terminal(session).is_some_and(|t| t.copy.is_some());
    let copy = copying
        .then(|| m.width(COPY_MARK, status_style) + 2.0 * HEADER_CHIP_PAD_X)
        .filter(|&w| ports_chip_fits(x - title_at, w, title_w))
        .map(|w| {
            let rect =
                Rect::from_min_size(pos2(x - w, y - HEADER_CHIP_H / 2.0), vec2(w, HEADER_CHIP_H));
            x = rect.min.x - HEADER_CHIP_GAP;
            rect
        });
    let room = x - title_at;
    let shown = if room > 0.0 {
        fit_width(m, &title, title_style, room)
    } else {
        String::new()
    };
    HeaderPlan {
        rect: head,
        fit,
        program: Program::of(info.and_then(|i| i.status.agent)),
        icon,
        title: shown,
        title_at,
        title_color: if focused { theme.fg } else { theme.dim },
        status,
        mark,
        progress: progress.filter(|_| mark.is_some_and(|(k, _)| k == MarkKind::Running)),
        still: focused,
        buttons,
        ports,
        copy,
    }
}

/// A header button's short name in debug selectors.
pub fn button_name(b: HeaderButton) -> &'static str {
    match b {
        HeaderButton::SplitRight => "split-right",
        HeaderButton::SplitDown => "split-down",
        HeaderButton::Zoom => "zoom",
        HeaderButton::Close => "close",
    }
}

/// Draw `plan` (window coordinates) for pane `pane` of group `group`.
pub fn header_element(
    plan: &HeaderPlan,
    (group, pane): (GroupId, PaneId),
    act: &Act,
    window: &Window,
    rec: &mut Recorder,
) -> AnyElement {
    let theme = t();
    let h = plan.rect;
    let mut out: Vec<AnyElement> = Vec::new();
    out.push(
        place(h)
            .debug_selector(move || format!("hdr-{}", pane.0))
            .into_any_element(),
    );
    out.push(
        place(plan.icon)
            .flex()
            .items_center()
            .justify_center()
            .child(program_glyph(
                plan.program,
                HEADER_ICON,
                theme.faint,
                window,
            ))
            .into_any_element(),
    );
    let (title_font, title_size) = font_for(TextStyle::Strong(HEADER_TITLE_SIZE));
    if !plan.title.is_empty() {
        out.push(
            place(Rect::from_min_max(
                pos2(plan.title_at, h.min.y),
                pos2(h.max.x, h.max.y),
            ))
            .flex()
            .items_center()
            .whitespace_nowrap()
            .font(title_font)
            .text_size(px(title_size))
            .text_color(hsla(plan.title_color))
            .child(plan.title.clone())
            .into_any_element(),
        );
    }
    if let Some((text, color, right)) = &plan.status {
        out.push(
            div()
                .absolute()
                .right(px(rec.window_w - right))
                .top(px(h.min.y))
                .h(px(h.height()))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .font_family(MONO)
                .text_size(px(HEADER_STATUS_SIZE))
                .text_color(hsla(*color))
                .child(text.clone())
                .into_any_element(),
        );
    }
    if let Some((kind, r)) = plan.mark {
        out.push(
            place(r)
                .flex()
                .items_center()
                .justify_center()
                .child(if plan.still {
                    still_mark(kind, theme, plan.progress).into_any_element()
                } else {
                    status_mark(kind, theme, rec.phase, plan.progress).into_any_element()
                })
                .into_any_element(),
        );
    }
    if let Some(chip) = &plan.ports {
        let name = format!("hdr-{}-ports", pane.0);
        rec.button(&name, chip.rect, Some(&chip.tip));
        let url = chip.url.clone();
        let tip: SharedString = chip.tip.clone().into();
        let surface = hsla(theme.surface);
        out.push(
            place(chip.rect)
                .id(SharedString::from(name.clone()))
                .debug_selector(|| name.clone())
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(hsla(theme.rule))
                .flex()
                .items_center()
                .justify_center()
                .whitespace_nowrap()
                .font_family(MONO)
                .text_size(px(HEADER_STATUS_SIZE))
                .text_color(hsla(theme.dim))
                .hover(move |s| s.bg(surface))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    cx.open_url(&url);
                })
                .tooltip(move |_, cx| super::tip(tip.clone(), cx))
                .child(chip.text.clone())
                .into_any_element(),
        );
    }
    if let Some(r) = plan.copy {
        let name = format!("hdr-{}-copy", pane.0);
        out.push(
            place(r)
                .debug_selector(move || name.clone())
                .rounded(px(RADIUS_SM))
                .bg(hsla(theme.surface))
                .flex()
                .items_center()
                .justify_center()
                .whitespace_nowrap()
                .font_family(MONO)
                .text_size(px(HEADER_STATUS_SIZE))
                .text_color(hsla(theme.fg))
                .child(COPY_MARK)
                .into_any_element(),
        );
    }
    for b in &plan.buttons {
        let name = format!("hdr-{}-{}", pane.0, button_name(b.button));
        rec.button(&name, b.rect, Some(&b.tip));
        let act = act.clone();
        let cmd = b.command;
        let tip: SharedString = b.tip.clone().into();
        let surface = hsla(theme.surface);
        out.push(
            place(b.rect)
                .id(SharedString::from(name.clone()))
                .debug_selector(|| name.clone())
                .rounded(px(RADIUS_SM))
                .flex()
                .items_center()
                .justify_center()
                .hover(move |s| s.bg(surface))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    act(Intent::PaneClick(group, pane, Some(cmd)), window, cx);
                })
                .tooltip(move |_, cx| super::tip(tip.clone(), cx))
                .child(icon(b.icon, HEADER_ICON_GLYPH, hsla(theme.faint)))
                .into_any_element(),
        );
    }
    div()
        .absolute()
        .size_full()
        .children(out)
        .into_any_element()
}

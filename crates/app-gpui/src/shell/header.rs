//! The Rex pane header (spec §4, G13), on the pane's own fill with no rule under it: the
//! program glyph, the **program name** (system UI font, semibold) and the **cwd** (regular, a
//! tone dimmer) on the left; on the right, 12 pt glyphs on a 24 pt pitch: Split Right, Split
//! Down, Float, Zoom, Close, or only Restore (accent, selected) and Close while zoomed.
//!
//! - No status text and no status mark: a program's status lives in the sidebar tile.
//! - With one pane in the tab, Float, Zoom and Close are drawn disabled (greyed), never hidden.
//!   Float has no backing feature yet: always disabled, its tooltip says "Float (coming)".
//! - The buttons are faint on the focused pane and full while the pointer is over the header;
//!   on other panes they show only under the pointer ([`ButtonRest`]).
//! - A narrow pane drops buttons from the left (split right first) before its title is cut
//!   below [`HEADER_TITLE_MIN`]; close stays on a pane at least [`HEADER_CLOSE_MIN_W`] wide.
//!
//! Kept from the previous header, as small trailing items left of the buttons, each shown only
//! while the title keeps its minimum width (core's [`ports_chip_fits`]):
//! - an unfocused pane's blocked message (G1), `dim`, nearest the buttons;
//! - the ports chip (F6, `:5173`, `+N` for more; a click opens `http://localhost:<port>`);
//! - the `COPY` mark while the pane is in copy mode (F3).
//!
//! A user label (Rename Pane, G6) replaces the name and hides the cwd, as Rex's named tabs do.

use std::path::{Path, PathBuf};

use gpui::{
    div, px, AnyElement, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_core::commands::{hint, Command, Platform};
use twenty2nd_core::geom::{pos2, vec2, Pos2, Rect};
use twenty2nd_core::models::measure::{fit_width, TextStyle};
use twenty2nd_core::models::tabs::{display_title, Program};
use twenty2nd_core::workspace::groups::GroupId;
use twenty2nd_core::workspace::models::{
    port_url, ports_chip_fits, ports_chip_text, HEADER_CHIP_GAP, HEADER_CHIP_H, HEADER_CHIP_PAD_X,
    HEADER_CLOSE_MIN_W, HEADER_STATUS_SIZE, HEADER_TITLE_MIN,
};
use twenty2nd_core::workspace::panes::PaneId;
use twenty2nd_core::workspace::snapshot::tilde;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_design::fonts::{chrome_size, ui_text_size};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::{dim_toward, lift_contrast, t, Theme};
use twenty2nd_design::Rgba;
use twenty2nd_proto::SessionId;

use super::groups::LayoutInput;
use super::tab_bar::program_glyph;
use super::{place, Act, Intent, Recorder};
use crate::color::hsla;
use crate::fonts::MONO;
use crate::kit::icon;
use crate::kit::menu::Entry;
use crate::kit::radius::RADIUS_SM;
use crate::tab_status::pane_extras;

/// The copy-mode mark's text (F3).
pub const COPY_MARK: &str = "COPY";

/// The widest a blocked message may be in a header, in points, and as a share of the header.
pub const MSG_MAX_W: f32 = 260.0;
pub const MSG_MAX_SHARE: f32 = 0.4;

/// The system UI font (SF on macOS, Segoe UI on Windows), gpui's special family name.
pub const UI_FONT: &str = ".SystemUIFont";

/// Rex's header geometry (spec §4, measured at 1 pt = 1 px), from the pane's edges.
/// The program glyph: 12 pt, 12 pt in from the left edge, 6 pt before the name.
pub const HEADER_GLYPH_LEFT: f32 = 12.0;
pub const HEADER_GLYPH: f32 = 12.0;
pub const HEADER_GLYPH_GAP: f32 = 6.0;
/// The name and cwd: 13 pt (stepped by the interface text size), one space apart.
pub const HEADER_NAME_SIZE: f32 = 13.0;
/// The blocked message's size.
pub const HEADER_MSG_SIZE: f32 = 12.0;
/// Buttons: 12 pt glyphs on a 24 pt pitch, a 22 pt hover plate; the last slot ends 8 pt in
/// from the right edge (its centre 20 pt in).
pub const HEADER_BTN_PITCH: f32 = 24.0;
pub const HEADER_BTN_PLATE: f32 = 22.0;
pub const HEADER_BTN_GLYPH: f32 = 12.0;
pub const HEADER_BTN_RIGHT: f32 = 8.0;
/// Between the title's end and whatever is right of it.
pub const HEADER_TITLE_GAP: f32 = 12.0;
/// The Restore plate's accent tint over the pane fill.
pub const RESTORE_TINT: f32 = 0.18;

/// A pane header button, in the order they sit left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneButton {
    SplitRight,
    SplitDown,
    Float,
    Zoom,
    /// Only on a zoomed pane, in Zoom's place: accent, selected.
    Restore,
    Close,
}

impl PaneButton {
    /// The buttons of a header: Restore and Close while zoomed, else all five.
    pub fn set(zoomed: bool) -> &'static [PaneButton] {
        use PaneButton as B;
        if zoomed {
            &[B::Restore, B::Close]
        } else {
            &[B::SplitRight, B::SplitDown, B::Float, B::Zoom, B::Close]
        }
    }

    /// The short name in debug selectors (`hdr-<pane>-<name>`).
    pub fn name(self) -> &'static str {
        match self {
            PaneButton::SplitRight => "split-right",
            PaneButton::SplitDown => "split-down",
            PaneButton::Float => "float",
            PaneButton::Zoom => "zoom",
            PaneButton::Restore => "restore",
            PaneButton::Close => "close",
        }
    }

    /// Glyph (the closest Lucide one to Rex's; `None`: Float, drawn by [`float_glyph`] as the
    /// Lucide subset has no `copy` and egui's icon sheet must not change), tooltip (with the
    /// command's shortcut on `platform`) and command; Float has none yet.
    pub fn spec(self, platform: Platform) -> (Option<Icon>, String, Option<Command>) {
        let (icon, tip, cmd) = match self {
            PaneButton::SplitRight => (
                Some(Icon::Columns2),
                "Split right",
                Some(Command::SplitRight),
            ),
            PaneButton::SplitDown => (Some(Icon::Rows2), "Split down", Some(Command::SplitDown)),
            PaneButton::Float => (None, "Float (coming)", None),
            PaneButton::Zoom => (Some(Icon::Maximize2), "Zoom pane", Some(Command::ZoomPane)),
            PaneButton::Restore => (
                Some(Icon::Minimize2),
                "Restore pane",
                Some(Command::ZoomPane),
            ),
            PaneButton::Close => (Some(Icon::X), "Close pane", Some(Command::ClosePane)),
        };
        let key = cmd.map_or("", |c| hint(platform, c));
        let tip = if key.is_empty() {
            tip.to_owned()
        } else {
            format!("{tip} {key}")
        };
        (icon, tip, cmd)
    }

    /// Whether it acts in a tab of `multi` panes (more than one): splits always; Float never
    /// (not built yet); Zoom and Close only beside another pane; Restore whenever shown.
    pub fn enabled(self, multi: bool) -> bool {
        match self {
            PaneButton::SplitRight | PaneButton::SplitDown | PaneButton::Restore => true,
            PaneButton::Float => false,
            PaneButton::Zoom | PaneButton::Close => multi,
        }
    }
}

/// The buttons a header `width` wide keeps beside a title `title_w` wide: the full set while
/// the title keeps [`HEADER_TITLE_MIN`] (or its own width), else dropped from the left; close
/// stays on a pane at least [`HEADER_CLOSE_MIN_W`] wide.
pub fn fit_buttons(width: f32, title_w: f32, zoomed: bool) -> Vec<PaneButton> {
    let all = PaneButton::set(zoomed);
    let fixed = HEADER_GLYPH_LEFT + HEADER_GLYPH + HEADER_GLYPH_GAP + HEADER_TITLE_GAP;
    let want = title_w.min(HEADER_TITLE_MIN);
    let drop = (0..all.len())
        .find(|&d| {
            let n = (all.len() - d) as f32;
            width - fixed - n * HEADER_BTN_PITCH - HEADER_BTN_RIGHT >= want
        })
        .unwrap_or(all.len() - 1);
    let mut kept = all[drop..].to_vec();
    if width < HEADER_CLOSE_MIN_W {
        kept.retain(|b| *b != PaneButton::Close);
    }
    kept
}

/// How the buttons look while the pointer is elsewhere (under it they are always full).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonRest {
    /// The focused pane: faint.
    Faint,
    /// Any other pane: not drawn.
    Hidden,
}

/// One header button as placed.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderBtn {
    pub button: PaneButton,
    /// The hover plate (22 x 22, centred on its 24 pt slot).
    pub rect: Rect,
    /// The Lucide glyph; `None` for Float ([`float_glyph`]).
    pub icon: Option<Icon>,
    pub tip: String,
    /// What a click runs on this pane; `None` for Float.
    pub command: Option<Command>,
    /// Greyed and inert when false.
    pub enabled: bool,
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

/// The colours of a header on a focused or unfocused pane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeaderInk {
    /// The pane fill the header sits on.
    pub fill: Rgba,
    /// The program name (`fg` focused, `dim` otherwise) and the cwd a tone dimmer.
    pub name: Rgba,
    pub cwd: Rgba,
    /// A blocked message.
    pub message: Rgba,
    /// Button glyphs: faint at rest, full under the pointer, greyed when disabled.
    pub button_rest: Rgba,
    pub button_hover: Rgba,
    pub button_plate: Rgba,
    pub disabled: Rgba,
    /// The Restore button: an accent glyph on an accent-tinted plate.
    pub restore_plate: Rgba,
    pub restore: Rgba,
}

/// Every text colour of a header made to read at 4.5:1 on its fill (and the hover glyph on
/// its plate); Rex's tones where the theme already reads.
pub fn header_ink(theme: &Theme, focused: bool) -> HeaderInk {
    let fill = if focused {
        theme.pane
    } else {
        theme.pane_inactive
    };
    let read = |c: Rgba| lift_contrast(c, fill, 4.5);
    let (name, cwd) = if focused {
        (theme.fg, theme.dim)
    } else {
        (theme.dim, theme.faint)
    };
    let restore_plate = dim_toward(theme.accent, fill, RESTORE_TINT);
    HeaderInk {
        fill,
        name: read(name),
        cwd: read(cwd),
        message: read(theme.dim),
        button_rest: read(theme.faint),
        button_hover: lift_contrast(theme.fg, theme.surface, 4.5),
        button_plate: theme.surface,
        disabled: theme.disabled_text,
        restore_plate,
        restore: lift_contrast(theme.accent, restore_plate, 4.5),
    }
}

/// A header's plan.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderPlan {
    pub rect: Rect,
    pub program: Program,
    pub icon: Rect,
    /// The program name (or the user's label), whole: the view cuts it with the cwd.
    pub name: String,
    /// The cwd, `~`-shortened; `None` under a user label or while unknown.
    pub cwd: Option<String>,
    /// Where the title starts and the right edge it is cut at.
    pub title_at: f32,
    pub title_end: f32,
    pub focused: bool,
    pub ink: HeaderInk,
    /// An unfocused pane's blocked message (G1), cut to fit, and its right edge.
    pub message: Option<(String, f32)>,
    pub buttons: Vec<HeaderBtn>,
    pub rest: ButtonRest,
    /// The ports chip, when the session listens on a port and the header has room.
    pub ports: Option<PortsChip>,
    /// The `COPY` mark, while the pane is in copy mode and the header has room (F3).
    pub copy: Option<Rect>,
    /// The pane is zoomed, and its tab holds more than one pane (the menu's Zoom / Restore
    /// and Close follow the buttons' rules even when a narrow header drops them).
    pub zoomed: bool,
    pub multi: bool,
}

impl HeaderPlan {
    /// The title as one line, `name cwd` (tests and tooltips).
    pub fn title(&self) -> String {
        match &self.cwd {
            Some(cwd) => format!("{} {cwd}", self.name),
            None => self.name.clone(),
        }
    }

    pub fn button(&self, b: PaneButton) -> Option<&HeaderBtn> {
        self.buttons.iter().find(|x| x.button == b)
    }

    pub fn kinds(&self) -> Vec<PaneButton> {
        self.buttons.iter().map(|b| b.button).collect()
    }
}

/// The program name and cwd of `session`'s pane, as Rex's header splits them:
/// - a user label (G6): the label alone;
/// - else the program's 7501 title, or an agent's own title, or the foreground program
///   (`Backend::detail`), or the shell; then the pane's cwd (`layout.pane_cwd`, else its
///   worktree), `~`-shortened.
pub fn name_and_cwd(core: &WorkspaceCore, session: SessionId) -> (String, Option<String>) {
    if core.pane_label(session).is_some() {
        return (core.pane_title(session), None);
    }
    let info = core.infos.get(&session);
    let titled =
        core.program_title(session).is_some() || info.is_some_and(|i| i.status.agent.is_some());
    let name = if titled {
        display_title(None, info, core.program_title(session), &core.shell)
    } else {
        core.session_detail(session)
            .map(|d| d.fg_name.trim_start_matches('-').to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| program_basename(&core.shell))
    };
    let cwd = pane_cwd(core, session).map(|p| tilde(&p, core.home.as_deref()));
    (name, cwd)
}

/// `/bin/zsh` → `zsh`.
fn program_basename(shell: &str) -> String {
    let base = Path::new(shell)
        .file_name()
        .map_or(shell.to_owned(), |n| n.to_string_lossy().into_owned());
    if base.is_empty() {
        "shell".to_owned()
    } else {
        base
    }
}

/// The directory `session`'s pane is in: the one its shell last reported, else its
/// worktree's (the session's tag).
fn pane_cwd(core: &WorkspaceCore, session: SessionId) -> Option<PathBuf> {
    let pane = core
        .layout
        .worktrees
        .values()
        .flat_map(|w| w.tabs())
        .flat_map(|t| t.leaves())
        .find(|(_, s)| *s == session)
        .map(|(p, _)| p.0);
    if let Some(cwd) = pane.and_then(|p| core.layout.pane_cwd.get(&p)) {
        return Some(cwd.clone());
    }
    let tag = &core.infos.get(&session)?.tag;
    Path::new(tag).is_absolute().then(|| PathBuf::from(tag))
}

/// Plan the header of `session`'s pane in `head`. `zoomed`: this pane is zoomed; `multi`
/// (named `zoomable` by the layout): its tab has more than one pane.
pub fn plan_header(
    core: &WorkspaceCore,
    head: Rect,
    session: SessionId,
    focused: bool,
    (zoomed, multi): (bool, bool),
    input: &LayoutInput,
) -> HeaderPlan {
    let m = input.measure;
    let theme = t();
    let ink = header_ink(theme, focused);
    let info = core.infos.get(&session);
    let (name, cwd) = name_and_cwd(core, session);
    // The UI font is narrower than Plex Mono SemiBold: measuring with the latter keeps the
    // fit on the safe side (the view cuts the real text at `title_end`).
    let title_style = TextStyle::Strong(HEADER_NAME_SIZE);
    let title_w = m.width(
        &match &cwd {
            Some(c) => format!("{name} {c}"),
            None => name.clone(),
        },
        title_style,
    );
    let kinds = fit_buttons(head.width(), title_w, zoomed);
    let y = head.center().y;
    let last_right = head.max.x - HEADER_BTN_RIGHT;
    let n = kinds.len();
    let buttons: Vec<HeaderBtn> = kinds
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            let slot_right = last_right - (n - 1 - i) as f32 * HEADER_BTN_PITCH;
            let cx = slot_right - HEADER_BTN_PITCH / 2.0;
            let rect = Rect::from_min_size(
                pos2(cx - HEADER_BTN_PLATE / 2.0, y - HEADER_BTN_PLATE / 2.0),
                vec2(HEADER_BTN_PLATE, HEADER_BTN_PLATE),
            );
            let (icon, tip, command) = b.spec(input.platform);
            HeaderBtn {
                button: b,
                rect,
                icon,
                tip,
                command,
                enabled: b.enabled(multi || zoomed),
            }
        })
        .collect();
    let mut x = last_right - n as f32 * HEADER_BTN_PITCH - HEADER_TITLE_GAP;
    let icon = Rect::from_min_size(
        pos2(head.min.x + HEADER_GLYPH_LEFT, y - HEADER_GLYPH / 2.0),
        vec2(HEADER_GLYPH, HEADER_GLYPH),
    );
    let title_at = icon.max.x + HEADER_GLYPH_GAP;
    let small = TextStyle::Mono(HEADER_STATUS_SIZE);
    let (msg, _) = pane_extras(core, session, focused);
    let message = msg.and_then(|msg| {
        let cap = (head.width() * MSG_MAX_SHARE).clamp(0.0, MSG_MAX_W);
        let text = fit_width(m, &msg, TextStyle::Mono(HEADER_MSG_SIZE), cap);
        let w = m.width(&text, TextStyle::Mono(HEADER_MSG_SIZE));
        if text.is_empty() || !ports_chip_fits(x - title_at, w, title_w) {
            return None;
        }
        let right = x;
        x -= w + HEADER_CHIP_GAP;
        Some((text, right))
    });
    let ports = core.pane_ports(session);
    let ports = ports_chip_text(&ports).and_then(|text| {
        let chip_w = m.width(&text, small) + 2.0 * HEADER_CHIP_PAD_X;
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
        .then(|| m.width(COPY_MARK, small) + 2.0 * HEADER_CHIP_PAD_X)
        .filter(|&w| ports_chip_fits(x - title_at, w, title_w))
        .map(|w| {
            let rect =
                Rect::from_min_size(pos2(x - w, y - HEADER_CHIP_H / 2.0), vec2(w, HEADER_CHIP_H));
            x = rect.min.x - HEADER_CHIP_GAP;
            rect
        });
    HeaderPlan {
        rect: head,
        program: Program::of(info.and_then(|i| i.status.agent)),
        icon,
        name,
        cwd,
        title_at,
        title_end: x.max(title_at),
        focused,
        ink,
        message,
        buttons,
        rest: if focused {
            ButtonRest::Faint
        } else {
            ButtonRest::Hidden
        },
        ports,
        copy,
        zoomed,
        multi,
    }
}

/// `r` (window coordinates) placed inside a parent whose top-left is `origin`.
fn local(r: Rect, origin: Pos2) -> gpui::Div {
    place(Rect::from_min_size(
        pos2(r.min.x - origin.x, r.min.y - origin.y),
        r.size(),
    ))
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
    let ink = plan.ink;
    let h = plan.rect;
    let o = h.min;
    let hover_group = SharedString::from(format!("hdr-{}", pane.0));
    let mut out: Vec<AnyElement> = Vec::new();
    out.push(
        local(plan.icon, o)
            .flex()
            .items_center()
            .justify_center()
            .child(program_glyph(plan.program, HEADER_GLYPH, ink.name, window))
            .into_any_element(),
    );
    let size = chrome_size(HEADER_NAME_SIZE, ui_text_size());
    let title = Rect::from_min_max(pos2(plan.title_at, h.min.y), pos2(plan.title_end, h.max.y));
    if title.width() > 0.0 && !plan.name.is_empty() {
        let name = div()
            .font_family(UI_FONT)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(hsla(ink.name))
            .child(plan.name.clone());
        let name = if plan.cwd.is_some() {
            name.flex_none()
        } else {
            name.min_w_0().truncate()
        };
        let mut row = local(title, o)
            .flex()
            .items_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(px(size))
            .child(name);
        if let Some(cwd) = &plan.cwd {
            row = row.child(
                div()
                    .min_w_0()
                    .truncate()
                    .ml(px(size * 0.3))
                    .font_family(UI_FONT)
                    .font_weight(FontWeight::NORMAL)
                    .text_color(hsla(ink.cwd))
                    .child(cwd.clone()),
            );
        }
        out.push(row.into_any_element());
    }
    if let Some((text, right)) = &plan.message {
        out.push(
            div()
                .absolute()
                .right(px(h.max.x - right))
                .top(px(0.))
                .h(px(h.height()))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .font_family(UI_FONT)
                .text_size(px(HEADER_MSG_SIZE))
                .text_color(hsla(ink.message))
                .child(text.clone())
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
            local(chip.rect, o)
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
            local(r, o)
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
        out.push(button_element(
            plan,
            b,
            (group, pane),
            &hover_group,
            act,
            rec,
        ));
    }
    let entries = pane_menu(plan, group, pane);
    let open = act.clone();
    place(h)
        .group(hover_group.clone())
        .debug_selector(move || format!("hdr-{}", pane.0))
        .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
            cx.stop_propagation();
            open(Intent::PaneMenu(ev.position, entries.clone()), window, cx);
        })
        .children(out)
        .into_any_element()
}

/// The pane header's right-click menu (Rex, spec §4, G13): Rename Pane…, Reset Terminal ─
/// Split Right, Split Down ─ Float Pane, Zoom Pane (Restore Pane while zoomed) ─ Close Pane.
/// Each runs on this pane (focused first). Reset Terminal and Float Pane have no backing
/// feature yet and are greyed, as Float's button is; Zoom and Close follow the buttons.
pub fn pane_menu(plan: &HeaderPlan, group: GroupId, pane: PaneId) -> Vec<Entry<Intent>> {
    let run = |c: Command| Intent::PaneClick(group, pane, Some(c));
    let acts = plan.multi || plan.zoomed;
    vec![
        Entry::item("Rename Pane…", run(Command::RenamePane)),
        Entry::item_if("Reset Terminal", false, run(Command::ClosePane)),
        Entry::Separator,
        Entry::item("Split Right", run(Command::SplitRight)),
        Entry::item("Split Down", run(Command::SplitDown)),
        Entry::Separator,
        Entry::item_if("Float Pane", false, run(Command::ZoomPane)),
        Entry::item_if(
            if plan.zoomed {
                "Restore Pane"
            } else {
                "Zoom Pane"
            },
            acts,
            run(Command::ZoomPane),
        ),
        Entry::Separator,
        Entry::item_if("Close Pane", acts, run(Command::ClosePane)),
    ]
}

/// One header button, inside the header (whose hover group is `hover_group`).
fn button_element(
    plan: &HeaderPlan,
    b: &HeaderBtn,
    (group, pane): (GroupId, PaneId),
    hover_group: &SharedString,
    act: &Act,
    rec: &mut Recorder,
) -> AnyElement {
    let ink = plan.ink;
    let name = format!("hdr-{}-{}", pane.0, b.button.name());
    rec.button(&name, b.rect, Some(&b.tip));
    let tip: SharedString = b.tip.clone().into();
    let restore = b.button == PaneButton::Restore;
    let rest = if !b.enabled {
        ink.disabled
    } else if restore {
        ink.restore
    } else {
        ink.button_rest
    };
    let full = if restore {
        ink.restore
    } else {
        ink.button_hover
    };
    let glyph = match b.icon {
        Some(i) => {
            let mut glyph = icon(i, HEADER_BTN_GLYPH, hsla(rest));
            if b.enabled {
                let g = hover_group.clone();
                glyph = glyph.group_hover(g, move |s| s.text_color(hsla(full)));
            }
            glyph
        }
        // Float is never enabled yet: no hover colour.
        None => float_glyph(HEADER_BTN_GLYPH, rest, ink.fill),
    };
    let mut el = local(b.rect, plan.rect.min)
        .id(SharedString::from(name.clone()))
        .debug_selector(|| name.clone())
        .rounded(px(RADIUS_SM))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .tooltip(move |_, cx| super::tip(tip.clone(), cx))
        .child(glyph);
    if restore {
        el = el
            .bg(hsla(ink.restore_plate))
            // radius: pill (Rex's round Restore plate).
            .rounded(px(HEADER_BTN_PLATE / 2.0));
    }
    if plan.rest == ButtonRest::Hidden {
        el = el
            .opacity(0.)
            .group_hover(hover_group.clone(), |s| s.opacity(1.));
    }
    match (b.enabled, b.command) {
        (true, Some(cmd)) => {
            let act = act.clone();
            let plate = hsla(ink.button_plate);
            if !restore {
                el = el.hover(move |s| s.bg(plate));
            }
            el.on_click(move |_, window, cx| {
                cx.stop_propagation();
                act(Intent::PaneClick(group, pane, Some(cmd)), window, cx);
            })
            .into_any_element()
        }
        // Disabled: swallow the click so the pane under it does not take it as a focus press.
        _ => el
            .on_click(|_, _, cx| cx.stop_propagation())
            .into_any_element(),
    }
}

/// Float's glyph: Lucide `copy`'s geometry (two 14/24-em squares offset by 6/24 em, a 2/24-em
/// stroke; its 2/24-em corner rounding, a pixel at 12 pt, is left square) drawn as two outlined boxes at `size` points in `color`; the front one is
/// filled with `fill` so it hides the back one's corner, as Lucide's path does.
pub fn float_glyph(size: f32, color: Rgba, fill: Rgba) -> gpui::Div {
    let u = size / 24.0;
    let sq = 14.0 * u;
    let stroke = (2.0 * u).max(1.0);
    let c = hsla(color);
    let square = |at: f32| {
        div()
            .absolute()
            .left(px(at))
            .top(px(at))
            .size(px(sq))
            .border(px(stroke))
            .border_color(c)
    };
    div()
        .flex_none()
        .relative()
        .size(px(size))
        .child(square(2.0 * u))
        .child(square(8.0 * u).bg(hsla(fill)))
}

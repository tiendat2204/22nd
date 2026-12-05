//! Badges: the plates at 18 px (`sheet-a.html` `.tag`). A solid plate is a live fact, a
//! hatched one means unknown or absent; colour means one thing only (green live, yellow
//! waiting/degraded, red loses work, surface neutral, fg selected).

use egui::{pos2, vec2, Color32, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::fonts::{self, cap_text, tracked};
use crate::icons::Icon;
use crate::paint::{hair_width, hatch_clipped};
use crate::theme::{t, Theme};
use crate::tokens::*;

/// An agent's state as the sidebar and status line show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentState {
    Run,
    Wait,
    /// The agent finished while nobody watched its pane (green, like running).
    Done,
    Idle,
    Unknown,
}

/// What a badge reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BadgeKind<'a> {
    /// `RUN` / `WAIT` / `DONE` / `IDLE` / `UNKNOWN`.
    Agent(AgentState),
    /// Status-line count of agents in a state: icon + `n` on the state's plate.
    AgentCount(AgentState, u32),
    /// `Δn` changed files; `Δ0` has no plate.
    Dirty(u32),
    /// Commits ahead of upstream (`↑n`).
    Ahead(u32),
    /// Commits behind upstream (`↓n`).
    Behind(u32),
    /// A branch name, as given.
    Branch(&'a str),
    /// The selected account's name, as given.
    AccountSelected(&'a str),
    /// The agent running in a pane (`claude`), as the info panel's first row.
    AgentName(&'a str),
    /// `SIGNED IN` with a green square.
    SignedIn,
    /// `SIGNED OUT` (absent: hatched).
    SignedOut,
    /// Account state not known (hatched).
    AccountUnknown,
    /// The system login (`SYSTEM`).
    System,
    /// `upgrading…` daemon (busy: hatched).
    Upgrading,
    /// `reconnecting…` daemon (degraded: yellow).
    Reconnecting,
    /// An error, shown in CAPS (`ERROR`, `SPAWN FAILED`).
    Error(&'a str),
    /// The status line's session chip (`[22nd]`), as given.
    Session(&'a str),
}

/// A badge's block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BadgeFill {
    /// No block (`Δ0`).
    None,
    /// A solid flat block.
    Solid(Color32),
    /// The theme's `hatch_base` under the hatch, framed by the rule hairline: unknown or absent.
    Hatch,
}

/// A badge's type: weight, size, letter spacing and case.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BadgeFont {
    /// Plex SemiBold (600) rather than Regular.
    pub strong: bool,
    pub size: f32,
    pub tracking: f32,
    /// Shown in CAPS.
    pub caps: bool,
}

/// CAPS 10/600, +0.08em (`.tag`).
const CAPS: BadgeFont = BadgeFont {
    strong: true,
    size: BADGE_LABEL_SIZE,
    tracking: BADGE_TRACKING,
    caps: true,
};
/// Counts and busy text: 11/500, no tracking (`.t-num`, `.t-busy`).
const COUNT: BadgeFont = BadgeFont {
    strong: false,
    size: BADGE_NUM_SIZE,
    tracking: 0.0,
    caps: false,
};

/// How a badge paints.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BadgeLook {
    pub fill: BadgeFill,
    pub text: Color32,
    pub icon: Option<Icon>,
    /// A `BADGE_DOT` square after the icon (signed in).
    pub dot: Option<Color32>,
    pub font: BadgeFont,
}

fn agent(t: &Theme, state: AgentState) -> (BadgeFill, Color32, Icon) {
    match state {
        AgentState::Run => (
            BadgeFill::Solid(t.running),
            t.ink_on(t.running),
            Icon::Activity,
        ),
        AgentState::Wait => (
            BadgeFill::Solid(t.waiting),
            t.ink_on(t.waiting),
            Icon::BellDot,
        ),
        AgentState::Done => (
            BadgeFill::Solid(t.running),
            t.ink_on(t.running),
            Icon::CircleCheck,
        ),
        AgentState::Idle => (BadgeFill::Solid(t.surface), t.dim, Icon::CircleDashed),
        AgentState::Unknown => (BadgeFill::Hatch, t.faint, Icon::CircleHelp),
    }
}

/// The colours, icon and type of `kind` (the README's badge rows) in the current theme.
pub fn badge_look(kind: &BadgeKind) -> BadgeLook {
    badge_look_in(t(), kind)
}

/// The colours, icon and type of `kind` in `t`.
pub fn badge_look_in(t: &Theme, kind: &BadgeKind) -> BadgeLook {
    let look = |fill, text, icon, font| BadgeLook {
        fill,
        text,
        icon,
        dot: None,
        font,
    };
    let surface = BadgeFill::Solid(t.surface);
    let text = |size, strong| BadgeFont {
        strong,
        size,
        tracking: 0.0,
        caps: false,
    };
    match *kind {
        BadgeKind::Agent(state) => {
            let (fill, color, icon) = agent(t, state);
            look(fill, color, Some(icon), CAPS)
        }
        BadgeKind::AgentCount(state, _) => {
            let (fill, color, icon) = agent(t, state);
            look(fill, color, Some(icon), CAPS)
        }
        BadgeKind::Dirty(0) => look(BadgeFill::None, COLOR_G5, None, COUNT),
        BadgeKind::Dirty(_) => look(surface, t.fg, None, COUNT),
        BadgeKind::Ahead(_) => look(surface, t.fg, Some(Icon::ArrowUp), COUNT),
        BadgeKind::Behind(_) => look(surface, t.fg, Some(Icon::ArrowDown), COUNT),
        BadgeKind::Branch(_) => look(
            BadgeFill::Solid(t.rule2),
            t.fg,
            Some(Icon::GitBranch),
            text(BADGE_TEXT_SIZE, false),
        ),
        BadgeKind::AgentName(_) => look(
            BadgeFill::Solid(t.fg),
            t.bg,
            Some(Icon::Bot),
            text(BADGE_TEXT_SIZE, true),
        ),
        BadgeKind::AccountSelected(_) => look(
            BadgeFill::Solid(t.fg),
            t.bg,
            Some(Icon::Check),
            text(BADGE_TEXT_SIZE, true),
        ),
        BadgeKind::SignedIn => BadgeLook {
            dot: Some(t.running),
            ..look(surface, t.fg, Some(Icon::CircleCheck), CAPS)
        },
        BadgeKind::SignedOut => look(BadgeFill::Hatch, t.faint, Some(Icon::LogOut), CAPS),
        BadgeKind::AccountUnknown => look(BadgeFill::Hatch, t.faint, Some(Icon::CircleHelp), CAPS),
        BadgeKind::System => look(surface, t.dim, Some(Icon::Monitor), CAPS),
        BadgeKind::Upgrading => look(BadgeFill::Hatch, t.dim, Some(Icon::LoaderCircle), COUNT),
        BadgeKind::Reconnecting => look(
            BadgeFill::Solid(t.waiting),
            t.ink_on(t.waiting),
            Some(Icon::Unplug),
            text(BADGE_NUM_SIZE, true),
        ),
        BadgeKind::Error(_) => look(
            BadgeFill::Solid(COLOR_DESTRUCTIVE),
            COLOR_DESTRUCTIVE_FG,
            Some(Icon::OctagonX),
            CAPS,
        ),
        BadgeKind::Session(_) => look(
            BadgeFill::Solid(t.fg),
            t.bg,
            None,
            text(BADGE_SESSION_SIZE, true),
        ),
    }
}

/// The text `kind` shows, case applied.
pub fn badge_text(kind: &BadgeKind) -> String {
    let raw = match *kind {
        BadgeKind::Agent(AgentState::Run) => "run".to_owned(),
        BadgeKind::Agent(AgentState::Wait) => "wait".to_owned(),
        BadgeKind::Agent(AgentState::Done) => "done".to_owned(),
        BadgeKind::Agent(AgentState::Idle) => "idle".to_owned(),
        BadgeKind::Agent(AgentState::Unknown) | BadgeKind::AccountUnknown => "unknown".to_owned(),
        BadgeKind::AgentCount(_, n) | BadgeKind::Ahead(n) | BadgeKind::Behind(n) => n.to_string(),
        BadgeKind::Dirty(n) => format!("Δ{n}"),
        BadgeKind::Branch(s)
        | BadgeKind::AccountSelected(s)
        | BadgeKind::AgentName(s)
        | BadgeKind::Error(s)
        | BadgeKind::Session(s) => s.to_owned(),
        BadgeKind::SignedIn => "signed in".to_owned(),
        BadgeKind::SignedOut => "signed out".to_owned(),
        BadgeKind::System => "system".to_owned(),
        BadgeKind::Upgrading => "upgrading…".to_owned(),
        BadgeKind::Reconnecting => "reconnecting…".to_owned(),
    };
    if badge_look(kind).font.caps {
        cap_text(&raw)
    } else {
        raw
    }
}

type Galleys = (
    std::sync::Arc<egui::Galley>,
    Option<std::sync::Arc<egui::Galley>>,
);

fn badge_galleys(painter: &egui::Painter, kind: &BadgeKind, look: &BadgeLook) -> (Galleys, f32) {
    let font = if look.font.strong {
        fonts::strong(look.font.size)
    } else {
        egui::FontId::monospace(look.font.size)
    };
    let label = painter.layout_job(tracked(
        &badge_text(kind),
        font,
        Color32::PLACEHOLDER,
        look.font.tracking,
    ));
    let icon = look.icon.map(|icon| {
        painter.layout_no_wrap(
            icon.to_string(),
            fonts::icon(BADGE_ICON),
            Color32::PLACEHOLDER,
        )
    });
    // CSS letter spacing also follows the last letter.
    let mut width = BADGE_PAD * 2.0 + label.size().x + look.font.tracking;
    if let Some(icon) = &icon {
        width += icon.size().x + BADGE_GAP;
    }
    if look.dot.is_some() {
        width += BADGE_DOT + BADGE_GAP;
    }
    ((label, icon), width.round())
}

/// Width [`badge`] allocates for `kind` (for layouts that measure before drawing).
pub fn badge_width(painter: &egui::Painter, kind: &BadgeKind) -> f32 {
    badge_galleys(painter, kind, &badge_look(kind)).1
}

/// Paint one 18 px badge for `kind` and return its response (`Sense::hover`).
pub fn badge(ui: &mut Ui, kind: BadgeKind) -> Response {
    let look = badge_look(&kind);
    let ((label, icon), width) = badge_galleys(ui.painter(), &kind, &look);
    let (rect, response) =
        ui.allocate_exact_size(vec2(width.round(), BADGE_HEIGHT), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter();
    match look.fill {
        BadgeFill::None => {}
        BadgeFill::Solid(fill) => {
            painter.rect_filled(rect, 0.0, fill);
        }
        BadgeFill::Hatch => {
            let hair = hair_width(painter.pixels_per_point());
            painter.rect(
                rect,
                0.0,
                t().hatch_base,
                Stroke::new(hair, t().rule),
                StrokeKind::Inside,
            );
            hatch_clipped(painter, rect.shrink(hair));
        }
    }
    let centred = |x: f32, size: Vec2| pos2(x, rect.center().y - size.y / 2.0);
    let mut x = rect.min.x + BADGE_PAD;
    if let Some(icon) = icon {
        let size = icon.size();
        let mut at = centred(x, size);
        at.y -= ICON_BASELINE * size.y;
        painter.galley(at, icon, look.text);
        x += size.x + BADGE_GAP;
    }
    if let Some(dot) = look.dot {
        let square =
            Rect::from_min_size(centred(x, Vec2::splat(BADGE_DOT)), Vec2::splat(BADGE_DOT));
        painter.rect_filled(square, 0.0, dot);
        x += BADGE_DOT + BADGE_GAP;
    }
    painter.galley(centred(x, label.size()), label, look.text);
    response
}

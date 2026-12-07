//! Status kinds the chrome shows: the pane/tab status mark, an agent's badge state and what a
//! badge reports with its text.

/// The pane/tab status mark: spinner (running), halo dot (waiting) or dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Running,
    Waiting,
    Done,
    Idle,
    /// The program reported an error (gpui only: needs `Features::program_status`).
    Error,
}

/// An agent's state as the sidebar and status line show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentState {
    Run,
    Wait,
    /// The agent finished while nobody watched its pane (green, like running).
    Done,
    Idle,
    Unknown,
    /// The program reported an error (`ERR`; gpui only).
    Error,
}

/// What a badge reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BadgeKind<'a> {
    /// `RUN` / `WAIT` / `DONE` / `IDLE` / `UNKNOWN` / `ERR`.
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

impl BadgeKind<'_> {
    /// Shown in CAPS (the caption type, `.tag`); the rest show their text as given.
    pub fn caps(&self) -> bool {
        matches!(
            self,
            BadgeKind::Agent(_)
                | BadgeKind::AgentCount(..)
                | BadgeKind::SignedIn
                | BadgeKind::SignedOut
                | BadgeKind::AccountUnknown
                | BadgeKind::System
                | BadgeKind::Error(_)
        )
    }
}

/// The text `kind` shows, case applied.
pub fn badge_text(kind: &BadgeKind) -> String {
    let raw = match *kind {
        BadgeKind::Agent(AgentState::Run) => "run".to_owned(),
        BadgeKind::Agent(AgentState::Wait) => "wait".to_owned(),
        BadgeKind::Agent(AgentState::Done) => "done".to_owned(),
        BadgeKind::Agent(AgentState::Idle) => "idle".to_owned(),
        BadgeKind::Agent(AgentState::Error) => "err".to_owned(),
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
    if kind.caps() {
        crate::fonts::cap_text(&raw)
    } else {
        raw
    }
}

/// A badge's block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeFill {
    /// No block (`Δ0`).
    None,
    /// A solid flat block.
    Solid(crate::Rgba),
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
    size: crate::tokens::BADGE_LABEL_SIZE,
    tracking: crate::tokens::BADGE_TRACKING,
    caps: true,
};
/// Counts and busy text: 11/500, no tracking (`.t-num`, `.t-busy`).
const COUNT: BadgeFont = BadgeFont {
    strong: false,
    size: crate::tokens::BADGE_NUM_SIZE,
    tracking: 0.0,
    caps: false,
};

/// How a badge paints.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BadgeLook {
    pub fill: BadgeFill,
    pub text: crate::Rgba,
    pub icon: Option<crate::icons::Icon>,
    /// A `BADGE_DOT` square after the icon (signed in).
    pub dot: Option<crate::Rgba>,
    pub font: BadgeFont,
}

fn agent_look(
    t: &crate::theme::Theme,
    state: AgentState,
) -> (BadgeFill, crate::Rgba, crate::icons::Icon) {
    use crate::icons::Icon;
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
        AgentState::Error => (BadgeFill::Solid(t.error), t.ink_on(t.error), Icon::OctagonX),
    }
}

/// The colours, icon and type of `kind` (the README's badge rows) in `t`. Colour means one
/// thing only: green live, yellow waiting/degraded, red loses work, surface neutral, fg
/// selected.
pub fn badge_look_in(t: &crate::theme::Theme, kind: &BadgeKind) -> BadgeLook {
    use crate::icons::Icon;
    use crate::tokens::{
        BADGE_NUM_SIZE, BADGE_SESSION_SIZE, BADGE_TEXT_SIZE, COLOR_DESTRUCTIVE,
        COLOR_DESTRUCTIVE_FG, COLOR_G5,
    };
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
        BadgeKind::Agent(state) | BadgeKind::AgentCount(state, _) => {
            let (fill, color, icon) = agent_look(t, state);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_badge_reads_err() {
        assert_eq!(badge_text(&BadgeKind::Agent(AgentState::Error)), "ERR");
        let t = crate::theme::dark();
        let look = badge_look_in(t, &BadgeKind::Agent(AgentState::Error));
        assert_eq!(look.fill, BadgeFill::Solid(t.error));
        assert!(look.font.caps);
    }

    #[test]
    fn badge_caps_follow_their_font() {
        let t = crate::theme::dark();
        for kind in [
            BadgeKind::Agent(AgentState::Run),
            BadgeKind::AgentCount(AgentState::Wait, 3),
            BadgeKind::Branch("main"),
            BadgeKind::System,
            BadgeKind::Error("x"),
            BadgeKind::Session("[22nd]"),
        ] {
            assert_eq!(kind.caps(), badge_look_in(t, &kind).font.caps, "{kind:?}");
        }
        assert_eq!(
            badge_look_in(t, &BadgeKind::SignedIn).dot,
            Some(t.running),
            "signed in has the green square"
        );
    }
}

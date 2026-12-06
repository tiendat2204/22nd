//! Status kinds the chrome shows: the pane/tab status mark, an agent's badge state and what a
//! badge reports with its text.

/// The pane/tab status mark: spinner (running), halo dot (waiting) or dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Running,
    Waiting,
    Done,
    Idle,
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

//! Status kinds the chrome shows: the pane/tab status mark and an agent's badge state.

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

//! Default agent status probe for daemon sessions: Track E's tracker, which infers the
//! agent and its state only from PTY output, bell, title and process info.

pub use twenty2nd_agent::detector::tracker_factory;

//! The startup stage of the app: the daemon gate, then the running frontend `W`.

#[cfg(unix)]
use crate::daemon::gate::DaemonGate;

/// Before the daemon could be used: the error band. Then: the workspace.
pub enum Stage<W> {
    /// Only with a daemon (Unix): Windows runs in-process until W2.
    #[cfg(unix)]
    Gate(DaemonGate),
    Running(Box<W>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_holds_any_frontend() {
        let s = Stage::<u8>::Running(Box::new(7));
        assert!(matches!(s, Stage::Running(ref w) if **w == 7));
    }
}

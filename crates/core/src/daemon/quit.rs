//! The quit confirmation state: with terminals in the app process, quitting closes them.

/// With terminals in the app process, quitting (Cmd+Q or closing the window) closes them:
/// ask first while any exist.
#[derive(Debug, Default)]
pub struct QuitGuard {
    enabled: bool,
    /// Asking now, about this many terminals.
    asking: Option<usize>,
    confirmed: bool,
}

impl QuitGuard {
    pub fn new(in_process: bool) -> QuitGuard {
        QuitGuard {
            enabled: in_process,
            ..QuitGuard::default()
        }
    }

    /// The window was asked to close: `true` when the close must be cancelled (the
    /// confirmation is then showing).
    pub fn on_close_requested(&mut self, terminals: usize) -> bool {
        if !self.enabled || self.confirmed || terminals == 0 {
            return false;
        }
        self.asking = Some(terminals);
        true
    }

    pub fn asking(&self) -> Option<usize> {
        self.asking
    }

    /// Quit was confirmed: the next close goes through.
    pub fn confirm(&mut self) {
        self.confirmed = true;
        self.asking = None;
    }

    pub fn cancel(&mut self) {
        self.asking = None;
    }
}

/// Body of the quit confirmation.
pub fn quit_message(terminals: usize) -> String {
    match terminals {
        1 => "1 terminal runs inside the app (no daemon) and will close.".to_owned(),
        n => format!("{n} terminals run inside the app (no daemon) and will close."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quitting_in_process_asks_while_terminals_exist() {
        let mut q = QuitGuard::new(true);
        assert!(!q.on_close_requested(0), "nothing to lose: quit at once");
        assert!(q.on_close_requested(2), "close cancelled to ask");
        assert_eq!(q.asking(), Some(2));
        q.cancel();
        assert_eq!(q.asking(), None);
        assert!(q.on_close_requested(1));
        q.confirm();
        assert!(
            !q.on_close_requested(1),
            "confirmed: the close goes through"
        );
        assert_eq!(
            quit_message(1),
            "1 terminal runs inside the app (no daemon) and will close."
        );
    }

    #[test]
    fn quitting_with_the_daemon_never_asks() {
        let mut q = QuitGuard::new(false);
        assert!(!q.on_close_requested(5));
        assert_eq!(q.asking(), None);
    }
}

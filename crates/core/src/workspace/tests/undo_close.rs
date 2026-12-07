//! Undo Close through `WorkspaceCore` (R5): closing parks instead of killing, ⇧⌘T reopens
//! the newest item where it was, and every way it cannot (off, 0 s, refused, expired, a new
//! daemon, a deleted worktree) behaves.

use std::path::Path;
use std::time::{Duration, Instant};

use twenty2nd_proto::SessionId;
use twenty2nd_term::Exit;

use super::rig::Rig;
use crate::commands::Command;
use crate::fake_backend::{lock, Call};
use crate::features::Features;
use crate::workspace::commands::lock_settings;
use crate::workspace::dialogs_flow::Dialog;
use crate::workspace::panes::{Dir, Node};

const ON: Features = Features {
    undo_close: true,
    ..Features::NONE
};

/// Started (one shell in `/r/app`) with Undo Close on and the default 30 s.
fn rig() -> Rig {
    let mut r = Rig::new();
    r.core.set_features(ON);
    r
}

impl Rig {
    fn parks(&self) -> Vec<SessionId> {
        self.backend
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Park(id, _) => Some(id),
                _ => None,
            })
            .collect()
    }

    /// Close, then tick until every park or kill answered.
    fn close_and_wait(&mut self, close: impl FnOnce(&mut Rig)) {
        close(self);
        self.until(|c| !c.undo.busy() && c.closing.is_empty());
    }

    /// ⇧⌘T, then tick until the unpark answered and the layout settled.
    fn undo(&mut self) {
        self.run(Command::UndoClose);
        self.until(|c| !c.undo.busy());
        self.settle();
    }

    /// Tick for `d` (sessions polls come and go meanwhile).
    fn idle(&mut self, d: Duration) {
        let end = Instant::now() + d;
        while Instant::now() < end {
            self.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn message(&self) -> &str {
        self.core.message.as_deref().unwrap_or("")
    }
}

#[test]
fn close_parks_instead_of_kill_when_on() {
    let mut r = rig();
    r.command(Command::SplitRight);
    let [a, b] = r.tab_sessions()[..] else {
        panic!("two panes")
    };
    r.close_and_wait(|r| r.core.close_pane());
    assert!(r
        .backend
        .calls()
        .contains(&Call::Park(b, Duration::from_secs(30))));
    assert!(r.kills().is_empty(), "nothing killed");
    assert_eq!(r.tab_sessions(), vec![a], "the pane left once parked");
    assert_eq!(r.core.undo.len(), 1);
    assert!(
        r.message().starts_with("Closed ") && r.message().ends_with(" — ⇧⌘T to undo"),
        "{}",
        r.message()
    );
    // Later sessions polls do not bring the parked session back as a tab.
    r.idle(Duration::from_millis(700));
    assert_eq!(r.all_sessions(), vec![a]);
}

#[test]
fn close_kills_when_off_or_zero_secs() {
    // Off (the egui app): today's kill.
    let mut r = Rig::new();
    r.command(Command::SplitRight);
    let b = r.tab_sessions()[1];
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.kills(), vec![b]);
    assert!(r.parks().is_empty());
    // On, but `undo_close_secs` 0.
    let mut r = rig();
    lock_settings(&r.core.settings).undo_close_secs = 0;
    r.command(Command::SplitRight);
    let b = r.tab_sessions()[1];
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.kills(), vec![b]);
    assert!(r.parks().is_empty());
    assert_eq!(r.core.undo.len(), 0);
}

#[test]
fn exited_session_is_killed_not_parked() {
    let mut r = rig();
    r.command(Command::SplitRight);
    let b = r.tab_sessions()[1];
    let exit = Some(Exit { code: Some(0) });
    r.core.infos.get_mut(&b).unwrap().exit = exit;
    lock(&r.backend.infos).get_mut(&b).unwrap().exit = exit;
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.kills(), vec![b]);
    assert!(r.parks().is_empty());
}

#[test]
fn undo_restores_pane_beside_neighbour() {
    let mut r = rig();
    r.command(Command::SplitRight);
    let [a, b] = r.tab_sessions()[..] else {
        panic!("two panes")
    };
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.tab_sessions(), vec![a]);
    let mark = r.backend.calls().len();
    r.undo();
    let tab = r.tab();
    assert_eq!(
        r.tab_sessions(),
        vec![a, b],
        "back on the right of its neighbour"
    );
    assert!(matches!(
        tab.root,
        Node::Split {
            dir: Dir::Right,
            ..
        }
    ));
    assert_eq!(
        tab.focused_session(),
        Some(b),
        "the reopened pane has the focus"
    );
    let calls = r.backend.calls()[mark..].to_vec();
    let unpark = calls.iter().position(|c| *c == Call::Unpark(b));
    let attach = calls.iter().position(|c| *c == Call::Attach(b));
    assert!(unpark.is_some() && attach > unpark, "{calls:?}");
    assert!(r.kills().is_empty());
    assert_eq!(r.core.undo.len(), 0);
    // Not adopted a second time by the next polls.
    r.idle(Duration::from_millis(700));
    assert_eq!(r.all_sessions(), vec![a, b]);
}

#[test]
fn undo_restores_whole_tab() {
    let mut r = rig();
    r.command(Command::NewTab);
    r.command(Command::SplitDown);
    let closed = r.tab_sessions();
    assert_eq!(closed.len(), 2);
    let first = r.wt().focused_group().tabs[0].clone();
    r.close_and_wait(|r| r.core.close_tab(None));
    assert_eq!(r.wt().focused_group().tabs.len(), 1);
    assert_eq!(r.parks().len(), 2);
    assert_eq!(r.core.undo.len(), 1, "one item for the whole tab");
    r.undo();
    let g = r.wt().focused_group();
    assert_eq!(g.tabs.len(), 2);
    assert_eq!(g.active, 1, "back at its index, active");
    assert_eq!(g.tabs[0], first);
    assert_eq!(r.tab_sessions(), closed);
    assert!(matches!(r.tab().root, Node::Split { dir: Dir::Down, .. }));
    assert!(r.kills().is_empty());
}

#[test]
fn undo_twice_walks_back() {
    let mut r = rig();
    r.command(Command::NewTab);
    r.command(Command::NewTab);
    let tabs = |r: &Rig| r.group_sessions()[0].clone();
    let all = tabs(&r);
    assert_eq!(all.len(), 3);
    // Close the third tab, then the second.
    r.close_and_wait(|r| r.core.close_tab(Some(2)));
    r.close_and_wait(|r| r.core.close_tab(Some(1)));
    assert_eq!(tabs(&r), vec![all[0]]);
    assert_eq!(r.core.undo.len(), 2);
    r.undo();
    assert_eq!(tabs(&r), vec![all[0], all[1]], "the newest close first");
    r.undo();
    assert_eq!(tabs(&r), all);
    r.run(Command::UndoClose);
    assert_eq!(r.message(), "Nothing to undo");
}

#[test]
fn undo_after_ttl_reports_gone() {
    let mut r = rig();
    lock_settings(&r.core.settings).undo_close_secs = 1;
    r.command(Command::SplitRight);
    let a = r.tab_sessions()[0];
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.core.undo.len(), 1);
    // Past the deadline: `tick` forgets it, and ⇧⌘T says it is gone.
    let wait = r.core.expire_undo(Instant::now());
    assert!(wait.is_some_and(|w| w <= Duration::from_secs(1)));
    assert_eq!(
        r.core.expire_undo(Instant::now() + Duration::from_secs(2)),
        None
    );
    assert_eq!(r.core.undo.len(), 0);
    r.run(Command::UndoClose);
    assert!(r.message().ends_with(" is gone"), "{}", r.message());
    assert!(!r
        .backend
        .calls()
        .iter()
        .any(|c| matches!(c, Call::Unpark(_))));
    r.run(Command::UndoClose);
    assert_eq!(r.message(), "Nothing to undo");
    // The daemon reaped it first (its deadline, or its cap): the unpark says so.
    lock_settings(&r.core.settings).undo_close_secs = 30;
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    lock(&r.backend.parked).clear();
    r.undo();
    assert!(r.message().ends_with(" is gone"), "{}", r.message());
    assert_eq!(r.tab_sessions(), vec![a], "nothing came back");
}

#[test]
fn worktree_delete_never_parks() {
    let mut r = rig();
    r.select("/r/app-x");
    let ids = r.all_sessions();
    assert!(!ids.is_empty());
    // A frontend that draws the dialog: tick, then apply what its jobs finished.
    let frames_until = |r: &mut Rig, done: &dyn Fn(&Rig) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !done(r) && Instant::now() < deadline {
            r.tick();
            if let Some(out) = r.core.poll_dialog() {
                r.core.apply_dialog_outcome(out);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    r.core
        .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
    frames_until(&mut r, &|r| {
        matches!(
            &r.core.dialog,
            Some(Dialog::Delete {
                preview: Some(Ok(_)),
                verifying: None,
                loading: None,
                stopping: None,
                busy: None,
                ..
            })
        )
    });
    r.core.confirm_delete();
    frames_until(&mut r, &|r| r.core.dialog.is_none());
    assert!(r.core.dialog.is_none(), "the delete finished");
    for id in ids {
        assert!(r.kills().contains(&id));
    }
    assert!(r.parks().is_empty());
    assert_eq!(r.core.undo.len(), 0);
}

#[test]
fn park_failure_falls_back_to_kill() {
    let mut r = rig();
    r.command(Command::SplitRight);
    let [a, b] = r.tab_sessions()[..] else {
        panic!("two panes")
    };
    *lock(&r.backend.fail_park) = true;
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.parks(), vec![b]);
    assert_eq!(r.kills(), vec![b], "killed as today");
    assert_eq!(r.tab_sessions(), vec![a]);
    assert_eq!(r.core.undo.len(), 0);
    r.run(Command::UndoClose);
    assert_eq!(r.message(), "Nothing to undo");
}

#[test]
fn new_epoch_clears_undo() {
    let mut r = rig();
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.core.undo.len(), 1);
    r.backend.restart_daemon();
    r.backend.set_epoch(Some(2));
    r.until(|c| c.epoch == Some(2));
    assert_eq!(r.core.undo.len(), 0);
    r.settle();
    r.run(Command::UndoClose);
    assert_eq!(r.message(), "Nothing to undo");
    assert!(!r
        .backend
        .calls()
        .iter()
        .any(|c| matches!(c, Call::Unpark(_))));
}

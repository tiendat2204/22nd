//! Undo Close through `WorkspaceCore` (R5): closing parks instead of killing, ⇧⌘T reopens
//! the newest item where it was, and every way it cannot (off, 0 s, refused, expired, a new
//! daemon, a deleted worktree) behaves.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use twenty2nd_client::{Backend, ConnectionState, Wakeup};
use twenty2nd_proto::{SessionDetail, SessionId, SessionInfo, SpawnSpec};
use twenty2nd_term::{Exit, Screen, Size};

use super::rig::Rig;
use crate::commands::Command;
use crate::fake_backend::{lock, Call};
use crate::features::Features;
use crate::models::status::Notice;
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

    /// Give `id` the title `t` (in the view and on the daemon), so its label is `t`.
    fn name(&mut self, id: SessionId, t: &str) {
        self.core.infos.get_mut(&id).unwrap().title = Some(t.into());
        lock(&self.backend.infos).get_mut(&id).unwrap().title = Some(t.into());
    }

    /// Close `ids`' panes in order, none of their parks answered yet, then ⇧⌘T; tick until
    /// every park, kill and unpark answered.
    fn close_then_undo_while_parking(&mut self, ids: &[SessionId]) {
        for &id in ids {
            assert!(self.core.focus_session(id));
            self.core.close_pane();
        }
        assert!(self.core.undo.busy(), "the parks are still on their way");
        self.run(Command::UndoClose);
        self.until(|c| !c.undo.busy() && c.closing.is_empty());
        self.settle();
    }

    fn unparks(&self) -> Vec<SessionId> {
        self.backend
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Unpark(id) => Some(id),
                _ => None,
            })
            .collect()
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

/// G8: a pane Undo Close puts back beside its siblings is a pane opening: with Autobalance
/// Splits on, the tab is evened again (without it, the pane takes its old share of the
/// sibling's space: half, quarter, quarter).
#[test]
fn undo_close_autobalances_the_restored_pane() {
    for auto in [false, true] {
        let mut r = Rig::new();
        r.core.set_features(Features {
            undo_close: true,
            autobalance_splits: true,
            ..Features::NONE
        });
        lock_settings(&r.core.settings).autobalance_splits = auto;
        r.command(Command::SplitRight);
        r.command(Command::SplitRight);
        r.close_and_wait(|r| r.core.close_pane());
        assert_eq!(r.tab_sessions().len(), 2);
        r.undo();
        assert_eq!(r.tab_sessions().len(), 3);
        let w: Vec<f32> = r
            .tab()
            .rects(r.core.focused_body())
            .iter()
            .map(|(_, r)| r.width())
            .collect();
        let even = w
            .iter()
            .all(|x| (x - w[0]).abs() <= crate::workspace::panes::DIVIDER);
        assert_eq!(even, auto, "auto={auto}: {w:?}");
    }
}

/// Review R1: Undo Close wraps the closed pane's sibling subtree, which moves a dragged
/// divider inside it; autobalance pins it where it was before the undo. A | (B | C) with
/// B | C dragged: close A, ⇧⌘T, and C keeps its left edge.
#[test]
fn undo_close_keeps_a_dragged_divider_beside_the_restored_pane() {
    let mut r = Rig::new();
    r.core.set_features(Features {
        undo_close: true,
        autobalance_splits: true,
        ..Features::NONE
    });
    lock_settings(&r.core.settings).autobalance_splits = true;
    r.command(Command::SplitRight);
    r.command(Command::SplitRight);
    let group = r.wt().focused;
    r.core.drag_pane_divider(group, &[true], 0.3);
    let c = r.tab().leaves()[2].0;
    let left_of_c = |r: &Rig| {
        let body = r.core.focused_body();
        r.tab()
            .rects(body)
            .into_iter()
            .find(|(p, _)| *p == c)
            .map(|(_, rect)| rect.min.x)
            .unwrap()
    };
    let x = left_of_c(&r);
    let a = r.tab().leaves()[0].0;
    r.core.active_tab_mut().unwrap().focused = a;
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.tab_sessions().len(), 2);
    assert!((left_of_c(&r) - x).abs() < 1e-3, "after the close");
    r.undo();
    assert_eq!(r.tab_sessions().len(), 3);
    assert!(
        (left_of_c(&r) - x).abs() < 1e-3,
        "after the undo: {} vs {x}",
        left_of_c(&r)
    );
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

/// X1c: the undo notices ("Closed … — ⇧⌘T to undo", "Nothing to undo", "… is gone") are
/// neutral Info in the status line; any other message (here "attach failed") stays a Warning.
#[test]
fn undo_notices_are_info_and_other_messages_stay_warnings() {
    let mut r = rig();
    let notices = |r: &Rig| {
        let model = r.core.sidebar_model();
        r.core.status_model(&model).notices
    };
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    let closed = r.message().to_owned();
    assert!(closed.starts_with("Closed "), "{closed}");
    assert_eq!(notices(&r), vec![Notice::Info(closed)]);
    r.undo();
    r.run(Command::UndoClose);
    assert_eq!(notices(&r), vec![Notice::Info("Nothing to undo".into())]);
    // Any other writer of `message` replaces it, and is a Warning again.
    r.core.message = Some("attach failed: boom".into());
    assert_eq!(
        notices(&r),
        vec![Notice::Warning("attach failed: boom".into())]
    );
    // Expired: "… is gone" is Info too.
    lock_settings(&r.core.settings).undo_close_secs = 1;
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    r.core.expire_undo(Instant::now() + Duration::from_secs(2));
    r.run(Command::UndoClose);
    let gone = r.message().to_owned();
    assert!(gone.ends_with(" is gone"), "{gone}");
    assert_eq!(notices(&r), vec![Notice::Info(gone)]);
    // An undo the daemon refused ("could not reopen …") is a failure: a Warning.
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    let real = Arc::clone(&r.core.scoped);
    r.core.scoped = Arc::new(UnparkTimesOut(real));
    r.undo();
    let refused = r.message().to_owned();
    assert!(refused.starts_with("could not reopen "), "{refused}");
    assert_eq!(notices(&r), vec![Notice::Warning(refused)]);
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
    // A pane closed earlier is parked: the delete stops it too.
    r.command(Command::SplitRight);
    let closed = r.tab_sessions()[1];
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.parks(), vec![closed]);
    assert_eq!(r.core.undo.len(), 1);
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
    assert!(r.kills().contains(&closed), "the parked pane was stopped");
    assert_eq!(r.parks(), vec![closed], "nothing parked by the delete");
    assert_eq!(r.core.undo.len(), 0);
}

/// Open the delete dialog for `/r/app-x` and press Delete, ticking as a frontend that draws
/// it would until the dialog is done (closed, or showing an error).
fn delete_app_x(r: &mut Rig) {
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
    frames_until(r, &|r| {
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
    frames_until(r, &|r| {
        matches!(
            &r.core.dialog,
            None | Some(Dialog::Delete {
                error: Some(_),
                stopping: None,
                busy: None,
                ..
            })
        )
    });
}

/// A session of `/r/app-x` that an earlier app run parked and then quit: the daemon still
/// has it (hidden from `List`), and this run's undo stack knows nothing of it.
fn parked_by_an_earlier_run(r: &Rig) -> SessionId {
    let spec = SpawnSpec {
        command: twenty2nd_term::CommandSpec::login_shell(),
        tag: "/r/app-x".into(),
    };
    let id = r.backend.spawn(spec, Size { cols: 80, rows: 24 }).unwrap();
    r.backend.park(id, Duration::from_secs(600)).unwrap();
    id
}

fn app_x_exists(r: &Rig) -> bool {
    r.core
        .ws
        .worktrees(Path::new("/r/app"))
        .unwrap()
        .iter()
        .any(|w| w.path == Path::new("/r/app-x"))
}

/// The delete asks the backend for the worktree's parked sessions (an earlier run's too) and
/// stops them; git runs only once they are confirmed stopped: a parked session that cannot
/// be stopped keeps the worktree. egui (Undo Close off) does the same, for a gpui run's.
#[test]
fn worktree_delete_stops_sessions_an_earlier_run_parked() {
    for features in [ON, Features::NONE] {
        let mut r = Rig::new();
        r.core.set_features(features);
        r.select("/r/app-x");
        let live = r.all_sessions();
        let parked = parked_by_an_earlier_run(&r);
        // Another worktree's parked session is left alone.
        let other = {
            let spec = SpawnSpec {
                command: twenty2nd_term::CommandSpec::login_shell(),
                tag: "/r/app".into(),
            };
            let id = r.backend.spawn(spec, Size { cols: 80, rows: 24 }).unwrap();
            r.backend.park(id, Duration::from_secs(600)).unwrap();
            id
        };
        assert!(r.core.undo.is_empty(), "this run parked nothing");

        // The parked kill fails: nothing is deleted.
        *lock(&r.backend.fail_kill) = true;
        delete_app_x(&mut r);
        assert!(
            matches!(&r.core.dialog, Some(Dialog::Delete { error: Some(e), .. })
                if e.contains("nothing was deleted")),
            "{features:?}"
        );
        assert!(app_x_exists(&r), "git ran before every session stopped");
        r.core.dialog = None;

        *lock(&r.backend.fail_kill) = false;
        lock(&r.backend.log).clear();
        delete_app_x(&mut r);
        assert!(r.core.dialog.is_none(), "the delete finished");
        assert!(!app_x_exists(&r));
        let kills = r.kills();
        assert!(
            kills.contains(&parked),
            "the earlier run's parked session runs on"
        );
        for id in &live {
            assert!(kills.contains(id));
        }
        assert!(
            !kills.contains(&other),
            "another worktree's parked session was killed"
        );
        assert!(lock(&r.backend.tagged_asked)
            .iter()
            .all(|t| t == "/r/app-x"));
        assert_eq!(
            r.parks(),
            Vec::<SessionId>::new(),
            "nothing parked by the delete"
        );
    }
}

/// A daemon that cannot answer `ListTagged` (it answered `UNKNOWN_REQUEST`) never lets the
/// delete fall back to `List`: the delete stops with the update message, the worktree stays,
/// and the parked session is not killed blind.
#[test]
fn worktree_delete_stops_when_the_tagged_list_is_unsupported() {
    let mut r = rig();
    r.select("/r/app-x");
    let parked = parked_by_an_earlier_run(&r);
    *lock(&r.backend.tagged_unsupported) = true;
    delete_app_x(&mut r);
    assert!(
        matches!(&r.core.dialog, Some(Dialog::Delete { error: Some(e), .. })
            if e.starts_with(crate::workspace::dialogs::CANNOT_CHECK)),
        "{:?}",
        r.core.dialog.is_some()
    );
    assert!(app_x_exists(&r), "git ran without knowing every session");
    assert!(!r.kills().contains(&parked));
    assert_eq!(*lock(&r.backend.tagged_asked), vec!["/r/app-x".to_owned()]);
}

/// The tagged list is not answered (a timeout, or a dropped connection):
/// the delete stops with an error, the worktree stays, and the parked session is not
/// forgotten about; once the daemon answers, the delete stops it and goes ahead.
#[test]
fn worktree_delete_stops_when_the_sessions_cannot_be_checked() {
    let mut r = rig();
    r.select("/r/app-x");
    let parked = parked_by_an_earlier_run(&r);
    *lock(&r.backend.tagged_timeout) = true;
    delete_app_x(&mut r);
    assert!(
        matches!(&r.core.dialog, Some(Dialog::Delete { error: Some(e), .. })
            if e.starts_with(crate::workspace::dialogs::CANNOT_CHECK)),
        "{:?}",
        r.core.dialog.is_some()
    );
    assert!(app_x_exists(&r), "git ran without knowing every session");
    r.core.dialog = None;

    *lock(&r.backend.tagged_timeout) = false;
    delete_app_x(&mut r);
    assert!(r.core.dialog.is_none(), "the delete finished");
    assert!(!app_x_exists(&r));
    assert!(r.kills().contains(&parked));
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

#[test]
fn undo_twice_restores_split_order() {
    let mut r = rig();
    r.command(Command::SplitRight);
    r.command(Command::SplitRight);
    let before = r.tab();
    let [_, b, c] = r.tab_sessions()[..] else {
        panic!("a | b | c")
    };
    assert_eq!(before.focused_session(), Some(c));
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.tab().focused_session(), Some(b));
    r.close_and_wait(|r| r.core.close_pane());
    r.undo();
    r.undo();
    assert_eq!(
        r.tab().root,
        before.root,
        "a | b | c, same panes and ratios"
    );
}

#[test]
fn undo_restores_tab_closed_down_to_last_pane() {
    let mut r = rig();
    r.command(Command::NewTab);
    r.command(Command::SplitDown);
    let before = r.tab();
    let tabs = r.wt().focused_group().tabs.len();
    // The second pane, then the tab's last one (the tab goes with it).
    r.close_and_wait(|r| r.core.close_pane());
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.wt().focused_group().tabs.len(), tabs - 1);
    assert_eq!(r.core.undo.len(), 2);
    r.undo();
    r.undo();
    assert_eq!(r.wt().focused_group().tabs.len(), tabs);
    assert_eq!(r.tab().root, before.root);
    assert!(r.kills().is_empty());
}

#[test]
fn layout_only_worktree_comes_back() {
    let mut r = rig();
    // A worktree the snapshot does not know (only the layout does), whose directory exists.
    let dir = crate::test_env::tempdir();
    let path = dir.path().to_path_buf();
    r.core.select(&path);
    r.core.new_tab();
    r.settle();
    let [id] = r.tab_sessions()[..] else {
        panic!("one pane")
    };
    r.close_and_wait(|r| r.core.close_pane());
    assert!(
        !r.core.layout.worktrees.contains_key(&path),
        "its entry went with its last tab"
    );
    r.undo();
    assert!(r.kills().is_empty(), "{:?}", r.message());
    assert_eq!(r.core.layout.selected.as_deref(), Some(path.as_path()));
    assert_eq!(r.tab_sessions(), vec![id]);
}

#[test]
fn undo_while_parking_waits_for_the_park() {
    let mut r = rig();
    r.command(Command::SplitRight);
    let sessions = r.tab_sessions();
    r.core.close_pane();
    // ⇧⌘T before the park has answered.
    r.run(Command::UndoClose);
    assert_ne!(r.message(), "Nothing to undo");
    r.until(|c| !c.undo.busy());
    r.settle();
    assert_eq!(r.tab_sessions(), sessions);
    assert_eq!(r.core.undo.len(), 0);
}

#[test]
fn eviction_past_the_session_cap_kills() {
    let mut r = rig();
    // Nine two-pane tabs: 18 sessions, past `MAX_PARKED` (16).
    let mut closed = Vec::new();
    for _ in 0..9 {
        r.command(Command::NewTab);
        r.command(Command::SplitRight);
        closed.push(r.tab_sessions());
        let i = r.wt().focused_group().active;
        r.close_and_wait(|r| r.core.close_tab(Some(i)));
    }
    r.until(|c| c.closing.is_empty());
    assert_eq!(r.kills(), closed[0], "the oldest tab's sessions are killed");
    assert_eq!(r.core.undo.len(), 8);
}

/// The fake daemon, but `unpark` fails with a timeout (not "no such session").
struct UnparkTimesOut(Arc<dyn Backend>);

impl Backend for UnparkTimesOut {
    fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        self.0.spawn(spec, size)
    }
    fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>> {
        self.0.sessions()
    }
    fn attach(&self, id: SessionId) -> anyhow::Result<()> {
        self.0.attach(id)
    }
    fn detach(&self, id: SessionId) {
        self.0.detach(id)
    }
    fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()> {
        self.0.write(id, bytes)
    }
    fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()> {
        self.0.resize(id, size)
    }
    fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
        self.0.scroll(id, lines)
    }
    fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        self.0.kill(id)
    }
    fn screen(&self, id: SessionId) -> Option<Screen> {
        self.0.screen(id)
    }
    fn info(&self, id: SessionId) -> Option<SessionInfo> {
        self.0.info(id)
    }
    fn detail(&self, id: SessionId) -> Option<SessionDetail> {
        self.0.detail(id)
    }
    fn park(&self, id: SessionId, ttl: Duration) -> anyhow::Result<()> {
        self.0.park(id, ttl)
    }
    fn unpark(&self, _id: SessionId) -> anyhow::Result<()> {
        anyhow::bail!("the daemon did not answer in time")
    }
    fn connection(&self) -> ConnectionState {
        self.0.connection()
    }
    fn set_wakeup(&self, f: Wakeup) {
        self.0.set_wakeup(f)
    }
}

#[test]
fn unpark_error_keeps_the_item() {
    let mut r = rig();
    r.command(Command::SplitRight);
    let sessions = r.tab_sessions();
    r.close_and_wait(|r| r.core.close_pane());
    let real = Arc::clone(&r.core.scoped);
    r.core.scoped = Arc::new(UnparkTimesOut(Arc::clone(&real)));
    r.undo();
    assert!(
        r.message().starts_with("could not reopen "),
        "{}",
        r.message()
    );
    assert_eq!(r.core.undo.len(), 1, "back on the stack");
    assert_eq!(r.tab_sessions(), sessions[..1]);
    // The daemon answers again: ⇧⌘T reopens it.
    r.core.scoped = real;
    r.undo();
    assert_eq!(r.tab_sessions(), sessions);
}

#[test]
fn partial_tab_unpark_restores_what_came_back() {
    let mut r = rig();
    r.command(Command::NewTab);
    r.command(Command::SplitRight);
    let [a, b] = r.tab_sessions()[..] else {
        panic!("two panes")
    };
    r.close_and_wait(|r| r.core.close_tab(None));
    assert_eq!(r.core.undo.len(), 1);
    // The daemon reaped one of them meanwhile.
    lock(&r.backend.parked).remove(&a);
    r.undo();
    assert_eq!(r.tab_sessions(), vec![b]);
    assert!(!r.message().ends_with(" is gone"), "{}", r.message());
}

#[test]
fn close_band_says_closes_with_undo_on() {
    let mut r = rig();
    r.agent(r.tab_sessions()[0], twenty2nd_proto::AgentState::Running);
    r.core.request_close_pane();
    let Some(Dialog::Close { undo_secs, .. }) = r.core.dialog else {
        panic!("the band")
    };
    assert_eq!(undo_secs, 30);
    // Off (egui): the band says the agents stop.
    let mut r = Rig::new();
    r.agent(r.tab_sessions()[0], twenty2nd_proto::AgentState::Running);
    r.core.request_close_pane();
    let Some(Dialog::Close { undo_secs, .. }) = r.core.dialog else {
        panic!("the band")
    };
    assert_eq!(undo_secs, 0);
}

#[test]
fn undo_prefers_the_close_still_parking() {
    let mut r = rig();
    r.command(Command::SplitRight);
    r.command(Command::SplitRight);
    let [_, b, c] = r.tab_sessions()[..] else {
        panic!("a | b | c")
    };
    // c is parked and stacked; b's park is still on its way when ⇧⌘T comes.
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.core.undo.len(), 1);
    r.core.close_pane();
    r.run(Command::UndoClose);
    r.until(|c| !c.undo.busy());
    r.settle();
    let back = r.tab_sessions();
    assert!(back.contains(&b), "the newest close came back: {back:?}");
    assert!(!back.contains(&c));
    assert_eq!(r.core.undo.len(), 1, "the older one stays on the stack");
}

/// G33: the "⇧⌘T to undo" hint goes when the item it names expires; a newer item's hint and
/// any other message stay.
#[test]
fn undo_hint_goes_when_its_item_expires() {
    let mut r = rig();
    let notices = |r: &Rig| {
        let model = r.core.sidebar_model();
        r.core.status_model(&model).notices
    };
    lock_settings(&r.core.settings).undo_close_secs = 1;
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    assert!(r.message().ends_with(" — ⇧⌘T to undo"), "{}", r.message());
    // Before the deadline it stays.
    r.core.expire_undo(Instant::now());
    assert!(r.message().ends_with(" — ⇧⌘T to undo"), "{}", r.message());
    r.core.expire_undo(Instant::now() + Duration::from_secs(2));
    assert_eq!(r.core.message, None);
    assert_eq!(notices(&r), vec![]);
    // ⇧⌘T still says it is gone.
    r.run(Command::UndoClose);
    assert!(r.message().ends_with(" is gone"), "{}", r.message());
    // An older item expiring leaves the newer item's hint alone.
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    lock_settings(&r.core.settings).undo_close_secs = 30;
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    let hint = r.message().to_owned();
    assert!(hint.ends_with(" — ⇧⌘T to undo"), "{hint}");
    r.core.expire_undo(Instant::now() + Duration::from_secs(2));
    assert_eq!(r.core.undo.len(), 1);
    assert_eq!(r.message(), hint);
    // Another message is never cleared by an expiry.
    r.core.message = Some("attach failed: boom".into());
    r.core.expire_undo(Instant::now() + Duration::from_secs(60));
    assert_eq!(r.core.undo.len(), 0);
    assert_eq!(r.message(), "attach failed: boom");
}

/// G34: ⇧⌘T while a park is on its way, and that park is refused: the close is gone, and the
/// older item stays parked (it is not reopened in its place).
#[test]
fn undo_while_parking_a_refused_park_is_gone() {
    let mut r = rig();
    r.command(Command::SplitRight);
    r.command(Command::SplitRight);
    let [a, b, c] = r.tab_sessions()[..] else {
        panic!("a | b | c")
    };
    r.name(b, "bee");
    // c is parked and stacked; b's park is refused, and ⇧⌘T comes before it answers.
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.core.undo.len(), 1);
    *lock(&r.backend.fail_park) = true;
    r.core.close_pane();
    r.run(Command::UndoClose);
    r.until(|c| !c.undo.busy() && c.closing.is_empty());
    r.settle();
    assert!(r.kills().contains(&b), "the refused park was killed");
    assert!(
        !r.backend
            .calls()
            .iter()
            .any(|call| matches!(call, Call::Unpark(_))),
        "the older item was not reopened"
    );
    assert_eq!(r.tab_sessions(), vec![a]);
    assert!(!r.tab_sessions().contains(&c));
    assert_eq!(r.core.undo.len(), 1, "the older item stays on the stack");
    assert_eq!(r.message(), "bee is gone");
    assert_eq!(
        r.core.info_message.as_deref(),
        Some(r.message()),
        "Info, as the other undo notices"
    );
}

/// a | b | c with distinct names; returns the sessions.
fn three_named(r: &mut Rig) -> [SessionId; 3] {
    r.command(Command::SplitRight);
    r.command(Command::SplitRight);
    let [a, b, c] = r.tab_sessions()[..] else {
        panic!("a | b | c")
    };
    r.name(a, "ay");
    r.name(b, "bee");
    r.name(c, "sea");
    [a, b, c]
}

/// G34 (fix round 1): ⇧⌘T aims at the newest close. c then b close in one tab, both still
/// parking: c parks and b is refused, so b is gone and c is not reopened in its place.
#[test]
fn pending_undo_newest_refused_older_parked_one_tab() {
    let mut r = rig();
    let [a, b, c] = three_named(&mut r);
    lock(&r.backend.refuse_park).insert(b);
    r.close_then_undo_while_parking(&[c, b]);
    assert_eq!(r.message(), "bee is gone");
    assert!(r.unparks().is_empty(), "c was not reopened");
    assert_eq!(r.tab_sessions(), vec![a]);
    assert_eq!(r.core.undo.len(), 1, "c stays on the stack");
    assert!(r.kills().contains(&b));
    assert!(!r.kills().contains(&c));
}

/// Both refused: the newest close is named, nothing is reopened.
#[test]
fn pending_undo_both_refused_one_tab() {
    let mut r = rig();
    let [a, b, c] = three_named(&mut r);
    lock(&r.backend.refuse_park).extend([b, c]);
    r.close_then_undo_while_parking(&[c, b]);
    assert_eq!(r.message(), "bee is gone");
    assert!(r.unparks().is_empty());
    assert_eq!(r.tab_sessions(), vec![a]);
    assert_eq!(r.core.undo.len(), 0);
    assert!(r.kills().contains(&b) && r.kills().contains(&c));
}

/// Both park: the newest close (b) comes back, not c (which sits after b in the tab).
#[test]
fn pending_undo_both_parked_reopens_the_newest_one_tab() {
    let mut r = rig();
    let [a, b, c] = three_named(&mut r);
    r.close_then_undo_while_parking(&[c, b]);
    assert_eq!(r.unparks(), vec![b]);
    // b's place was taken from a | b | c (its sibling c is closed too): wherever it lands,
    // it is back and c is not.
    let all = r.all_sessions();
    assert!(
        all.contains(&a) && all.contains(&b) && !all.contains(&c),
        "{all:?}"
    );
    assert_eq!(r.core.undo.len(), 1, "c stays on the stack");
}

/// Two tabs: a pane closed in each, both parking; the newest (d) is refused, so d is gone and
/// c (the other tab's close) is not reopened.
#[test]
fn pending_undo_newest_refused_two_tabs() {
    let mut r = rig();
    r.command(Command::SplitRight);
    let c = r.tab_sessions()[1];
    r.command(Command::NewTab);
    r.command(Command::SplitRight);
    let d = r.tab_sessions()[1];
    r.name(c, "sea");
    r.name(d, "dee");
    lock(&r.backend.refuse_park).insert(d);
    r.close_then_undo_while_parking(&[c, d]);
    assert_eq!(r.message(), "dee is gone");
    assert!(r.unparks().is_empty(), "c was not reopened");
    assert_eq!(r.core.undo.len(), 1, "c stays on the stack");
    assert!(r.kills().contains(&d));
    // Both park: d comes back.
    lock(&r.backend.refuse_park).clear();
    let mut r = rig();
    r.command(Command::SplitRight);
    let c = r.tab_sessions()[1];
    r.command(Command::NewTab);
    r.command(Command::SplitRight);
    let d = r.tab_sessions()[1];
    r.close_then_undo_while_parking(&[c, d]);
    assert_eq!(r.unparks(), vec![d]);
    assert_eq!(r.core.undo.len(), 1, "c stays on the stack");
}

/// G33 (fix round 1): the hint goes when its item goes another way: a new daemon, or the
/// delete of its worktree (an item of another worktree left on the stack or not).
#[test]
fn undo_hint_goes_with_a_new_epoch_or_its_worktree() {
    let mut r = rig();
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    assert!(r.message().ends_with(" — ⇧⌘T to undo"), "{}", r.message());
    r.backend.restart_daemon();
    r.backend.set_epoch(Some(2));
    r.until(|c| c.epoch == Some(2));
    assert_eq!(r.core.undo.len(), 0);
    assert!(!r.message().ends_with(" — ⇧⌘T to undo"), "{}", r.message());
    // With `rebuild_layout` (gpui) `on_new_epoch` sets no message of its own: the reset alone
    // must take the hint.
    let mut r = rig();
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    assert!(r.message().ends_with(" — ⇧⌘T to undo"), "{}", r.message());
    r.core.undo_on_new_epoch();
    assert_eq!(r.core.message, None);
    // A worktree delete: an older item of /r/app-x stays, the hint for /r/app's goes.
    let mut r = rig();
    r.select("/r/app-x");
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    r.select("/r/app");
    r.command(Command::SplitRight);
    r.close_and_wait(|r| r.core.close_pane());
    assert_eq!(r.core.undo.len(), 2);
    assert!(r.message().ends_with(" — ⇧⌘T to undo"), "{}", r.message());
    r.core.undo_forget_worktree(Path::new("/r/app"));
    assert_eq!(r.core.undo.len(), 1);
    assert_eq!(r.core.message, None);
    // Another message is left alone.
    r.core.message = Some("attach failed: boom".into());
    r.core.undo_forget_worktree(Path::new("/r/app-x"));
    assert_eq!(r.core.undo.len(), 0);
    r.core.expire_undo(Instant::now());
    assert_eq!(r.message(), "attach failed: boom");
}

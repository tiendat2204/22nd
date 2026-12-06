//! Sessions, epoch, spawns, typing, kills, details and saving through `WorkspaceCore::tick`.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use twenty2nd_accounts::Tool;
use twenty2nd_client::{Backend, MemoryWorkspace, Repo, RepoKind, Worktree};
use twenty2nd_proto::{SessionDetail, SessionId};

use crate::accounts::session_accounts::Launched;
use crate::fake_backend::{lock, Call, FakeBackend, ScopedFake};
use crate::terminal::TerminalState;
use crate::waker::Waker;
use crate::workspace::core::{Tick, WorkspaceCore, DETAIL_POLL, SAVE_DEBOUNCE, TYPE_WAIT};
use crate::workspace::spawn::is_provisional;

struct Rig {
    core: WorkspaceCore,
    backend: Arc<FakeBackend>,
    dir: tempfile::TempDir,
}

fn worktree(path: &str, branch: &str, is_main: bool) -> Worktree {
    Worktree {
        path: path.into(),
        branch: Some(branch.into()),
        head: "0".into(),
        is_main,
        locked: false,
        prunable: false,
    }
}

fn workspace() -> Arc<MemoryWorkspace> {
    Arc::new(MemoryWorkspace::new(vec![(
        Repo {
            name: "app".into(),
            root: "/r/app".into(),
            kind: RepoKind::Git,
        },
        vec![
            worktree("/r/app", "main", true),
            worktree("/r/app-x", "x", false),
        ],
    )]))
}

/// A core over a fake daemon at epoch 1, its layout in a temp dir; nothing selected yet.
fn rig() -> Rig {
    crate::test_env::isolate_git();
    let dir = crate::test_env::tempdir();
    let backend = Arc::new(FakeBackend::default());
    backend.set_epoch(Some(1));
    let mut core = WorkspaceCore::new(
        backend.clone(),
        workspace(),
        dir.path().join("layout.json"),
        true,
        Waker::noop(),
    );
    let epoch_of = Arc::clone(&backend);
    let scope_of = Arc::clone(&backend);
    core.set_epoch_source(
        Arc::new(move || *lock(&epoch_of.epoch)),
        Arc::new(move |epoch| {
            Arc::new(ScopedFake {
                inner: Arc::clone(&scope_of),
                epoch,
            }) as Arc<dyn Backend>
        }),
    );
    Rig { core, backend, dir }
}

impl Rig {
    /// `rig()` once `tick` has started it: the snapshot is in and the first worktree has
    /// its shell.
    fn started() -> Rig {
        let mut r = rig();
        r.until(|c| c.started);
        r.settle();
        r
    }

    fn tick(&mut self) -> Tick {
        self.core.tick(Instant::now(), None, true)
    }

    /// Tick until `done` (≤ 15 s), collecting every tick's removed sessions.
    fn until(&mut self, mut done: impl FnMut(&WorkspaceCore) -> bool) -> Vec<SessionId> {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut removed = Vec::new();
        while !done(&self.core) && Instant::now() < deadline {
            removed.extend(self.tick().removed);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(done(&self.core), "condition not reached within 15 s");
        removed
    }

    /// Tick until every shell being started has its id.
    fn settle(&mut self) {
        self.until(|c| c.pending_spawns.is_empty());
    }

    /// The sessions of the selected worktree's active tab.
    fn tab_sessions(&self) -> Vec<SessionId> {
        let sel = self.core.layout.selected.clone().expect("a selection");
        self.core.layout.worktrees[&sel]
            .active_tab()
            .expect("a tab")
            .leaves()
            .into_iter()
            .map(|(_, s)| s)
            .collect()
    }

    /// A terminal state for `id`, as the frontend makes when it first draws the pane.
    fn draw(&mut self, id: SessionId) {
        self.core.terminals.insert(id, TerminalState::new(id));
    }

    fn calls_since(&self, mark: usize) -> Vec<Call> {
        self.backend.calls()[mark..].to_vec()
    }
}

#[test]
fn epoch_change_reattaches_and_keeps_layout() {
    let mut r = Rig::started();
    let old = r.tab_sessions()[0];
    assert!(r.core.attached.contains(&old));
    r.draw(old);
    // The daemon restarts: its ids start over and the epoch is unknown for a while.
    r.backend.restart_daemon();
    *lock(&r.backend.next) = old;
    let mark = r.backend.calls().len();
    let t = r.tick();
    assert!(r.core.epoch_pending);
    assert!(t
        .repaint_after
        .is_some_and(|d| d <= Duration::from_millis(250)));
    assert_eq!(r.calls_since(mark), [], "calls while the epoch was unknown");
    // The new epoch: old handles are dropped, the selection stays and gets a fresh shell.
    r.backend.set_epoch(Some(2));
    let t = r.tick();
    assert_eq!(t.removed, vec![old]);
    assert!(r.core.terminals.is_empty());
    assert_eq!(
        t.messages,
        vec!["the daemon restarted: earlier terminals are gone".to_owned()]
    );
    assert_eq!(r.core.layout.selected.as_deref(), Some(Path::new("/r/app")));
    assert_eq!(r.core.layout.epoch, Some(2));
    r.settle();
    let tab = r.tab_sessions();
    assert_eq!(tab.len(), 1);
    let fresh = tab[0];
    assert!(!is_provisional(fresh));
    assert_ne!(fresh, old, "the new lineage's session is a new one");
    assert!(r.core.attached.contains(&fresh));
    let calls = r.calls_since(mark);
    assert!(calls.contains(&Call::Attach(fresh)), "{calls:?}");
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, Call::Kill(_) | Call::Write(..))),
        "{calls:?}"
    );
}

#[test]
fn provisional_spawn_is_replaced_by_real_id() {
    let mut r = Rig::started();
    *lock(&r.backend.delay) = Duration::from_millis(200);
    let before = r.core.terminal_count();
    r.core.new_tab();
    let placeholder = r.tab_sessions()[0];
    assert!(is_provisional(placeholder), "the pane shows a placeholder");
    assert_eq!(r.core.pending_spawns.len(), 1);
    assert_eq!(
        r.core.terminal_count(),
        before + 1,
        "a starting shell counts"
    );
    let sel = r.core.layout.selected.clone().unwrap();
    let pane = r.core.layout.worktrees[&sel].active_tab().unwrap().focused;
    r.settle();
    let tab = r.core.layout.worktrees[&sel].active_tab().unwrap().clone();
    assert_eq!(tab.focused, pane, "the pane keeps its id");
    let real = tab.focused_session().unwrap();
    assert!(!is_provisional(real));
    assert!(r.core.fresh_spawns.contains(&real) || r.core.infos.contains_key(&real));
    assert!(r.core.attached.contains(&real));
    assert!(r.backend.calls().contains(&Call::Attach(real)));
    assert_eq!(r.core.terminal_count(), before + 1);
}

#[test]
fn typing_waits_for_output_then_types() {
    assert_eq!(TYPE_WAIT, Duration::from_secs(3));
    let mut r = Rig::started();
    assert_eq!(r.core.type_wait, TYPE_WAIT);
    let asked = Instant::now();
    r.core
        .open_shell_tab(Some((b"claude\r".to_vec(), Tool::Claude, Launched::System)));
    r.settle();
    let id = r.tab_sessions()[0];
    assert_eq!(r.core.typing.len(), 1);
    let deadline = r.core.typing[0].deadline;
    assert!(deadline >= asked + TYPE_WAIT, "types anyway only after 3 s");
    for _ in 0..5 {
        let t = r.tick();
        assert!(
            t.repaint_after
                .is_some_and(|d| d <= Duration::from_millis(50)),
            "looks again while a line waits"
        );
    }
    let writes = |r: &Rig| {
        r.backend
            .calls()
            .into_iter()
            .filter(|c| matches!(c, Call::Write(..)))
            .count()
    };
    assert_eq!(writes(&r), 0, "typed before the prompt");
    r.backend.show_text(id, "~ % ");
    r.tick();
    assert_eq!(
        r.backend.calls().last(),
        Some(&Call::Write(id, b"claude\r".to_vec()))
    );
    assert!(r.core.typing.is_empty());
}

#[test]
fn closing_kills_and_forgets_after_stop() {
    let mut r = Rig::started();
    r.core.new_tab();
    r.settle();
    let id = r.tab_sessions()[0];
    r.draw(id);
    *lock(&r.backend.delay) = Duration::from_millis(200);
    r.core.kill(id);
    assert_eq!(r.core.closing.len(), 1);
    r.core.kill(id);
    assert_eq!(r.core.closing.len(), 1, "one kill however often asked");
    assert_eq!(
        r.tab_sessions(),
        vec![id],
        "the pane stays until the kill is confirmed"
    );
    let removed = r.until(|c| c.closing.is_empty());
    assert_eq!(removed, vec![id]);
    assert!(r.backend.calls().contains(&Call::Kill(id)));
    assert!(!r.core.terminals.contains_key(&id));
    assert!(!r.core.attached.contains(&id));
    assert!(!r.core.infos.contains_key(&id));
    assert!(
        !r.tab_sessions().contains(&id),
        "the pane went with its session"
    );
}

#[test]
fn details_poll_every_second() {
    assert_eq!(DETAIL_POLL, Duration::from_secs(1));
    let mut r = Rig::started();
    assert_eq!(r.core.detail_every, DETAIL_POLL);
    r.until(|c| !c.infos.is_empty());
    let id = *r.core.infos.keys().next().unwrap();
    let detail = SessionDetail {
        fg_pid: 10,
        fg_name: "zsh".into(),
        fg_started_unix: 1_000,
    };
    lock(&r.backend.details).insert(id, detail);
    // A clock of our own: a poll is asked at `t0` and lands while the clock stands still.
    let t0 = Instant::now() + Duration::from_secs(5);
    let tick = |r: &mut Rig, at: Instant| {
        r.core.tick(at, None, true);
    };
    tick(&mut r, t0);
    assert!(r.core.details_poll.is_some());
    let deadline = Instant::now() + Duration::from_secs(15);
    while r.core.session_detail(id).is_none() && Instant::now() < deadline {
        tick(&mut r, t0);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(r.core.session_detail(id).unwrap().fg_name, "zsh");
    let asked = lock(&r.backend.detail_threads).len();
    tick(&mut r, t0 + Duration::from_millis(999));
    assert!(
        r.core.details_poll.is_none(),
        "asked again within the second"
    );
    assert_eq!(lock(&r.backend.detail_threads).len(), asked);
    tick(&mut r, t0 + DETAIL_POLL);
    assert!(r.core.details_poll.is_some(), "a second on, asked again");
}

#[test]
fn save_debounces_one_second() {
    assert_eq!(SAVE_DEBOUNCE, Duration::from_secs(1));
    // Started first, so the start's own layout change is not the one timed here.
    let mut r = Rig::started();
    let path = r.dir.path().join("layout.json");
    r.core.save_now();
    std::fs::remove_file(&path).unwrap();
    r.core.mark_changed();
    let at = r.core.changed_at.unwrap();
    assert_eq!(
        r.core.maybe_save(at + Duration::from_millis(999)),
        Some(Duration::from_millis(1))
    );
    assert!(!path.exists(), "saved before the debounce");
    let t = r.core.tick(at + Duration::from_millis(500), None, true);
    assert!(t
        .repaint_after
        .is_some_and(|d| d <= Duration::from_millis(500)));
    assert!(!path.exists());
    assert_eq!(r.core.maybe_save(at + SAVE_DEBOUNCE), None);
    assert!(path.exists());
    assert!(r.core.changed_at.is_none());
}

#[test]
fn tick_reports_removed_sessions() {
    let mut r = Rig::started();
    let id = r.tab_sessions()[0];
    r.draw(id);
    let t = r.tick();
    assert!(t.removed.is_empty(), "a live session keeps its terminal");
    // The session ends outside the app: the next sessions list no longer has it.
    lock(&r.backend.infos).remove(&id);
    let removed = r.until(|c| !c.terminals.contains_key(&id));
    assert_eq!(removed, vec![id]);
    assert!(r.core.terminal_ids().next().is_none());
}

#[test]
fn tick_alone_starts_and_selects_the_first_worktree() {
    let mut r = rig();
    assert!(!r.core.started);
    r.until(|c| c.started && c.layout.selected.is_some());
    assert_eq!(r.core.layout.selected.as_deref(), Some(Path::new("/r/app")));
    r.settle();
    let tab = r.tab_sessions();
    assert_eq!(tab.len(), 1, "the first worktree gets its shell");
    assert!(!is_provisional(tab[0]));
    assert!(r.core.attached.contains(&tab[0]));
}

#[test]
fn clock_counts_seconds_since_the_core_was_made() {
    let r = rig();
    let a = r.core.clock(Instant::now());
    let b = r.core.clock(Instant::now() + Duration::from_secs(2));
    assert!(a >= 0.0);
    assert!((b - a - 2.0).abs() < 0.5, "{a} {b}");
}

//! `DaemonClient` against the real `22nd-daemon` binary.
// The daemon is Unix-only until W2 (named pipes on Windows).
#![cfg(unix)]

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tempfile::TempDir;
use twenty2nd_client::daemon::DaemonClient;
use twenty2nd_client::{Backend, ConnectionState};
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::SpawnSpec;
use twenty2nd_term::{CommandSpec, Screen, Size};

const TIMEOUT: Duration = Duration::from_secs(5);
const SIZE: Size = Size { cols: 80, rows: 24 };

fn exe() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_22nd-daemon"))
}

fn temp_home() -> (TempDir, Paths) {
    let dir = tempfile::Builder::new()
        .prefix("22nd-c-")
        .tempdir_in("/tmp")
        .expect("temp dir");
    let paths = Paths {
        root: dir.path().to_path_buf(),
    };
    (dir, paths)
}

fn pid_alive(pid: u32) -> bool {
    // SAFETY: signal 0 only checks existence.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

fn wait_until(what: &str, within: Duration, mut pred: impl FnMut() -> bool) {
    let start = Instant::now();
    while !pred() {
        assert!(start.elapsed() < within, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Daemons this test launched, SIGKILLed on drop. Declare it before the clients so they are
/// dropped first: a client still alive when its daemon dies would reconnect and launch another.
#[derive(Default)]
struct DaemonPids(std::sync::Mutex<Vec<u32>>);

impl DaemonPids {
    fn add(&self, pid: u32) {
        self.0.lock().unwrap().push(pid);
    }
}

impl Drop for DaemonPids {
    fn drop(&mut self) {
        for &pid in self.0.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            if pid_alive(pid) {
                // SAFETY: plain syscall on a daemon this test launched.
                unsafe { libc::kill(pid as i32, libc::SIGKILL) };
            }
        }
    }
}

/// Kill every session through `client` so no child outlives the test.
fn kill_sessions(client: &DaemonClient) {
    if let Ok(list) = client.sessions() {
        for s in list {
            let _ = client.kill(s.id);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn sh(script: &str) -> SpawnSpec {
    SpawnSpec {
        command: CommandSpec {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
            cwd: None,
            env: Vec::new(),
            env_remove: Vec::new(),
        },
        tag: "/w".into(),
    }
}

fn cat() -> SpawnSpec {
    SpawnSpec {
        command: CommandSpec {
            program: "/bin/cat".into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            env_remove: Vec::new(),
        },
        tag: "/w".into(),
    }
}

fn row_text(scr: &Screen, row: usize) -> String {
    let cols = scr.size.cols as usize;
    scr.cells[row * cols..(row + 1) * cols]
        .iter()
        .map(|c| c.ch)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn screen_has(scr: &Screen, needle: &str) -> bool {
    (0..scr.size.rows as usize).any(|r| row_text(scr, r).contains(needle))
}

fn start_daemon(paths: &Paths) -> Child {
    start_daemon_in(paths)
}

fn start_daemon_in(paths: &Paths) -> Child {
    let child = Command::new(exe())
        .env("TWENTY2ND_HOME", &paths.root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn daemon");
    wait_until("daemon socket", TIMEOUT, || {
        std::os::unix::net::UnixStream::connect(paths.socket()).is_ok()
    });
    child
}

#[test]
fn connect_or_launch_starts_daemon() {
    let (_dir, paths) = temp_home();
    assert!(DaemonClient::connect(&paths).is_err(), "no daemon yet");
    let daemons = DaemonPids::default();
    let client = DaemonClient::connect_or_launch(&paths, exe()).expect("launch");
    daemons.add(client.daemon_pid());
    assert!(pid_alive(client.daemon_pid()));
    assert_ne!(client.daemon_pid(), std::process::id());
    assert!(!client.daemon_build().is_empty());
    assert_eq!(client.connection(), ConnectionState::Connected);
    assert!(client.sessions().unwrap().is_empty());
    // A second client finds the running daemon instead of launching another.
    let other = DaemonClient::connect_or_launch(&paths, exe()).expect("connect");
    assert_eq!(other.daemon_pid(), client.daemon_pid());
}

#[test]
fn session_survives_client_disconnect() {
    let (_dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let first = DaemonClient::connect_or_launch(&paths, exe()).expect("launch");
    daemons.add(first.daemon_pid());
    let id = first
        .spawn(sh("printf A; sleep 1; printf B; sleep 30"), SIZE)
        .unwrap();
    drop(first);
    std::thread::sleep(Duration::from_millis(1500));

    let second = DaemonClient::connect(&paths).expect("reconnect");
    let list = second.sessions().unwrap();
    assert!(list.iter().any(|s| s.id == id), "session listed");
    second.attach(id).unwrap();
    wait_until("AB on row 0", TIMEOUT, || {
        second
            .screen(id)
            .is_some_and(|s| row_text(&s, 0).starts_with("AB"))
    });
    kill_sessions(&second);
}

#[test]
fn client_mirror_matches_daemon_screen() {
    let (_dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let a = DaemonClient::connect_or_launch(&paths, exe()).expect("launch");
    daemons.add(a.daemon_pid());
    let id = a
        .spawn(
            sh("i=1; while [ $i -le 50 ]; do echo line$i; i=$((i+1)); done; sleep 30"),
            SIZE,
        )
        .unwrap();
    a.attach(id).unwrap();
    a.attach(id).unwrap(); // idempotent
    wait_until("line50", TIMEOUT, || {
        a.screen(id).is_some_and(|s| screen_has(&s, "line50"))
    });

    let b = DaemonClient::connect(&paths).expect("second client");
    b.attach(id).unwrap();
    wait_until("mirrors equal", TIMEOUT, || {
        let sb = b.screen(id);
        sb.is_some() && sb == a.screen(id)
    });
    let info = a.info(id).expect("info");
    assert_eq!(info.tag, "/w");
    assert_eq!(info.size, SIZE);
    kill_sessions(&a);
}

#[test]
fn client_wakeup_fires_on_output() {
    let (_dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let client = DaemonClient::connect_or_launch(&paths, exe()).expect("launch");
    daemons.add(client.daemon_pid());
    let count = Arc::new(AtomicUsize::new(0));
    client.set_wakeup(Arc::new({
        let count = Arc::clone(&count);
        move || {
            count.fetch_add(1, Ordering::SeqCst);
        }
    }));
    let id = client.spawn(cat(), SIZE).unwrap();
    client.attach(id).unwrap();
    wait_until("first screen", TIMEOUT, || client.screen(id).is_some());
    let before = count.load(Ordering::SeqCst);
    assert!(before > 0, "wakeup fired for the first screen");
    client.write(id, b"ping\r").unwrap();
    wait_until("ping mirrored", TIMEOUT, || {
        client.screen(id).is_some_and(|s| row_text(&s, 1) == "ping")
    });
    assert!(count.load(Ordering::SeqCst) > before);
    kill_sessions(&client);
}

#[test]
fn unknown_session_is_an_error() {
    let (_dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let client = DaemonClient::connect_or_launch(&paths, exe()).expect("launch");
    daemons.add(client.daemon_pid());
    assert!(client.attach(4242).is_err());
    assert!(client.kill(4242).is_err());
    assert!(client.screen(4242).is_none());
    assert!(client.info(4242).is_none());
}

/// `jump_prompt` is fire-and-forget: `true` once sent for a session the client knows, `false`
/// for one it does not (nothing is sent). A jump with nowhere to go leaves the session as is.
#[test]
fn daemon_client_jump_prompt_is_sent_for_known_sessions() {
    let (_dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let client = DaemonClient::connect_or_launch(&paths, exe()).expect("launch");
    daemons.add(client.daemon_pid());
    let id = client.spawn(cat(), SIZE).expect("spawn");
    client.attach(id).expect("attach");
    wait_until("first screen", TIMEOUT, || client.screen(id).is_some());
    assert!(client.jump_prompt(id, -1));
    assert!(client.jump_prompt(id, 1));
    assert!(!client.jump_prompt(4242, -1));
    assert_eq!(client.screen(id).unwrap().display_offset, 0);
    assert_eq!(client.connection(), ConnectionState::Connected);
    assert!(client.info(id).is_some(), "the session is untouched");
    kill_sessions(&client);
}

#[test]
fn reconnects_to_new_daemon() {
    let (_dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let mut old = start_daemon(&paths);
    daemons.add(old.id());
    let client = DaemonClient::connect(&paths).expect("connect");
    assert_eq!(client.daemon_pid(), old.id());
    old.kill().unwrap();
    old.wait().unwrap();
    wait_until("Reconnecting", TIMEOUT, || {
        client.connection() != ConnectionState::Connected
    });
    assert_eq!(client.connection(), ConnectionState::Reconnecting);

    let mut new = start_daemon(&paths);
    let new_pid = new.id();
    daemons.add(new_pid);
    wait_until("Connected to the new daemon", TIMEOUT, || {
        client.connection() == ConnectionState::Connected && client.daemon_pid() == new_pid
    });
    assert!(client.sessions().unwrap().is_empty());
    let id = client.spawn(cat(), SIZE).unwrap();
    client.attach(id).unwrap();
    wait_until("screen from new daemon", TIMEOUT, || {
        client.screen(id).is_some()
    });
    kill_sessions(&client);
    let _ = new.kill();
    let _ = new.wait();
}

#[test]
fn client_survives_daemon_idle_exit() {
    let (_dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    // A daemon that exits after 1 s without clients or sessions.
    let mut first = Command::new(exe())
        .env("TWENTY2ND_HOME", &paths.root)
        .env("TWENTY2ND_IDLE_EXIT_SECS", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn daemon");
    daemons.add(first.id());
    wait_until("socket", TIMEOUT, || paths.socket().exists());
    // Its socket is gone: it is shutting down and may still hold the lock, so a daemon
    // launched now can find the lock taken and exit.
    wait_until("idle shutdown", TIMEOUT, || !paths.socket().exists());
    let client = DaemonClient::connect_or_launch(&paths, exe()).expect("launch after idle exit");
    daemons.add(client.daemon_pid());
    assert_ne!(client.daemon_pid(), first.id());
    assert_eq!(first.wait().unwrap().code(), Some(0));
    assert!(client.sessions().is_ok());

    // The daemon vanishes under a connected client (as after an idle exit): the client
    // launches a new one instead of giving up.
    let old = client.daemon_pid();
    // SAFETY: plain syscall on the daemon this client launched.
    unsafe { libc::kill(old as i32, libc::SIGKILL) };
    let _ = std::fs::remove_file(paths.socket());
    wait_until("relaunched daemon", Duration::from_secs(8), || {
        client.connection() == ConnectionState::Connected
            && client.daemon_pid() != old
            && client.daemon_pid() != 0
    });
    daemons.add(client.daemon_pid());
    assert!(client.sessions().is_ok());
}

#[test]
fn client_clamps_sizes_like_the_daemon() {
    let (_dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let client = DaemonClient::connect_or_launch(&paths, exe()).expect("launch");
    daemons.add(client.daemon_pid());
    let huge = Size {
        cols: 5000,
        rows: 5000,
    };
    let max = Size {
        cols: 1000,
        rows: 500,
    };
    let id = client.spawn(cat(), huge).unwrap();
    // Known at once (before the daemon's Info arrives) and already clamped.
    assert_eq!(client.info(id).unwrap().size, max);
    client.resize(id, Size { cols: 0, rows: 0 }).unwrap();
    assert_eq!(client.info(id).unwrap().size, Size { cols: 2, rows: 1 });
    client.attach(id).unwrap();
    wait_until("clamped mirror", TIMEOUT, || {
        client
            .screen(id)
            .is_some_and(|s| s.size == Size { cols: 2, rows: 1 })
    });
    kill_sessions(&client);
}

#[test]
fn epoch_change_drops_mirrors() {
    let (_dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let mut old = start_daemon(&paths);
    daemons.add(old.id());
    let client = DaemonClient::connect(&paths).expect("connect");
    let id = client.spawn(sh("echo OLD; sleep 30"), SIZE).unwrap();
    client.attach(id).unwrap();
    wait_until("OLD", TIMEOUT, || {
        client.screen(id).is_some_and(|s| screen_has(&s, "OLD"))
    });

    // A new daemon (new epoch) that has its own session with the same id, prepared on a
    // separate home so the client cannot reach it before it is ready.
    let (_dir2, other) = temp_home();
    let mut new = start_daemon_in(&other);
    daemons.add(new.id());
    let helper = DaemonClient::connect(&other).expect("helper");
    let new_id = helper.spawn(sh("echo NEW; sleep 30"), SIZE).unwrap();
    assert_eq!(new_id, id, "both daemons hand out the same first id");

    old.kill().unwrap();
    old.wait().unwrap();
    // Point the client's socket path at the new daemon.
    std::fs::rename(other.socket(), paths.socket()).expect("move socket");
    wait_until("Connected to the new daemon", TIMEOUT, || {
        client.connection() == ConnectionState::Connected && client.daemon_pid() == new.id()
    });
    // The session with this id is a different one: it must not stay attached.
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        client.screen(id).is_none(),
        "mirror survived an epoch change"
    );
    assert_eq!(
        client.info(id).map(|i| i.id),
        Some(id),
        "infos come from the new list"
    );

    kill_sessions(&helper);
    let _ = new.kill();
    let _ = new.wait();
}

/// Follow-up B: a session id held from before an epoch change names a different session in
/// the new daemon. Commands scoped to the old epoch are refused and never reach it; scoped to
/// the current epoch they work. Unscoped commands on ids the daemon never told us are refused.
#[test]
fn stale_epoch_ids_are_refused() {
    let (_dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let mut old = start_daemon(&paths);
    daemons.add(old.id());
    let client = DaemonClient::connect(&paths).expect("connect");
    let old_epoch = client.epoch().expect("an epoch once connected");
    let id = client.spawn(cat(), SIZE).unwrap();

    // A new daemon (new epoch) whose first session has the same id.
    let (_dir2, other) = temp_home();
    let mut new = start_daemon_in(&other);
    daemons.add(new.id());
    let helper = DaemonClient::connect(&other).expect("helper");
    let new_id = helper.spawn(cat(), SIZE).unwrap();
    assert_eq!(new_id, id, "both daemons hand out the same first id");
    helper.attach(new_id).unwrap();

    old.kill().unwrap();
    old.wait().unwrap();
    std::fs::rename(other.socket(), paths.socket()).expect("move socket");
    wait_until("Connected to the new daemon", TIMEOUT, || {
        client.connection() == ConnectionState::Connected && client.daemon_pid() == new.id()
    });
    let new_epoch = client.epoch().expect("epoch");
    assert_ne!(new_epoch, old_epoch);

    let stale = client.scoped(old_epoch);
    assert!(stale.write(id, b"STALE\r").is_err());
    assert!(stale.resize(id, SIZE).is_err());
    assert!(stale.scroll(id, 1).is_err());
    assert!(stale.attach(id).is_err());
    assert!(stale.kill(id).is_err());
    std::thread::sleep(Duration::from_millis(300));
    let listed: Vec<u64> = helper.sessions().unwrap().iter().map(|s| s.id).collect();
    assert_eq!(listed, vec![new_id], "the new daemon's session was killed");
    assert!(
        !helper
            .screen(new_id)
            .is_some_and(|s| screen_has(&s, "STALE")),
        "stale input reached the new daemon's session"
    );

    let current = client.scoped(new_epoch);
    current.write(id, b"CURRENT\r").unwrap();
    wait_until("current-epoch input", TIMEOUT, || {
        helper
            .screen(new_id)
            .is_some_and(|s| screen_has(&s, "CURRENT"))
    });

    assert!(client.write(4242, b"x").is_err());
    assert!(client.resize(4242, SIZE).is_err());
    assert!(client.scroll(4242, 1).is_err());

    kill_sessions(&helper);
    let _ = new.kill();
    let _ = new.wait();
}

/// Hardening R1: a kill is acknowledged only once the process tree is gone. A child ignoring
/// SIGHUP survives the grace period and is SIGKILLed; `kill` must not return before that.
#[test]
fn kill_ack_waits_for_a_hup_ignoring_child() {
    let (dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let client = DaemonClient::connect_or_launch(&paths, exe()).expect("launch");
    daemons.add(client.daemon_pid());
    let f = dir.path().join("F");
    let id = client
        .spawn(
            sh(&format!(
                "trap '' HUP; echo $$ > '{}'; while :; do sleep 0.05; done",
                f.display()
            )),
            SIZE,
        )
        .unwrap();
    wait_until("pid file", TIMEOUT, || {
        std::fs::read_to_string(&f).is_ok_and(|s| s.trim().parse::<u32>().is_ok())
    });
    let pid: u32 = std::fs::read_to_string(&f).unwrap().trim().parse().unwrap();
    let started = Instant::now();
    client.kill(id).expect("kill");
    assert!(
        !pid_alive(pid),
        "kill acknowledged after {:?} while the HUP-ignoring child still runs",
        started.elapsed()
    );
    // Its whole group (the `sleep`s) is gone too.
    // SAFETY: signal 0 to a group only checks existence.
    assert!(
        unsafe { libc::kill(-(pid as i32), 0) } != 0,
        "group survives"
    );
}

/// A worktree deleted after the app that parked its pane quit (and a new one started within
/// the park's TTL), through the real delete step (`stop_worktree_sessions`) on a real daemon.
/// One `ListTagged` answer holds the worktree's live session, the one parked by the quit app
/// and one another client is killing (it ignores SIGHUP, so its kill takes the grace period);
/// every one of them is stopped, the confirming ask finds none, and each process is gone.
/// Another worktree's parked session is neither listed nor killed.
#[test]
fn worktree_delete_stops_live_parked_and_exiting_sessions_of_a_quit_app() {
    let (dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let tagged = |tag: &str, file: &Path, trap: &str| SpawnSpec {
        tag: tag.into(),
        ..sh(&format!(
            "{trap}echo $$ > '{}'; while :; do sleep 0.05; done",
            file.display()
        ))
    };
    let read_pid = |f: &Path| -> u32 {
        wait_until("pid file", TIMEOUT, || {
            std::fs::read_to_string(f).is_ok_and(|s| s.trim().parse::<u32>().is_ok())
        });
        std::fs::read_to_string(f).unwrap().trim().parse().unwrap()
    };
    let file = |name: &str| dir.path().join(name);
    let first = DaemonClient::connect_or_launch(&paths, exe()).expect("launch");
    daemons.add(first.daemon_pid());
    let parked = first
        .spawn(tagged("/r/app-x", &file("p"), ""), SIZE)
        .unwrap();
    let y = first
        .spawn(tagged("/r/app-y", &file("y"), ""), SIZE)
        .unwrap();
    let (pp, py) = (read_pid(&file("p")), read_pid(&file("y")));
    first.park(parked, Duration::from_secs(600)).expect("park");
    first.park(y, Duration::from_secs(600)).expect("park y");
    // The app quits; its undo stack goes with it.
    drop(first);

    let second = DaemonClient::connect(&paths).expect("connect");
    let live = second
        .spawn(tagged("/r/app-x", &file("l"), ""), SIZE)
        .unwrap();
    let exiting = second
        .spawn(tagged("/r/app-x", &file("e"), "trap '' HUP; "), SIZE)
        .unwrap();
    let (pl, pe) = (read_pid(&file("l")), read_pid(&file("e")));
    assert_eq!(
        second.sessions().unwrap().len(),
        2,
        "parked sessions are not listed"
    );
    std::thread::scope(|s| {
        // Another client kills one; its kill runs the grace period.
        let killer = s.spawn(|| {
            let third = DaemonClient::connect(&paths).expect("connect");
            third.kill(exiting)
        });
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            second.tagged_sessions("/r/app-x").unwrap(),
            vec![parked, live, exiting],
            "live, parked and exiting in one answer"
        );
        assert_eq!(second.tagged_sessions("/r/app-y").unwrap(), vec![y]);
        assert!(second.tagged_sessions("/r/app").unwrap().is_empty());
        let mut stopped = twenty2nd_core::workspace::dialogs::stop_worktree_sessions(
            &second,
            Vec::new(),
            Path::new("/r/app-x"),
        )
        .expect("every session stopped");
        stopped.sort_unstable();
        assert_eq!(stopped, vec![parked, live, exiting]);
        killer.join().unwrap().expect("the other client's kill");
    });
    for (what, pid) in [("parked", pp), ("live", pl), ("exiting", pe)] {
        assert!(!pid_alive(pid), "the {what} process outlived the delete");
    }
    assert!(second.tagged_sessions("/r/app-x").unwrap().is_empty());
    assert!(
        pid_alive(py),
        "another worktree's parked session was touched"
    );
    second.kill(y).expect("kill parked y");
    assert!(!pid_alive(py));
}

/// The mirror carries the daemon's rows-scrolled count (protocol 6), also when output moved
/// only the count: scrolled back to the top of a full scrollback of identical rows, the cells
/// and offset shown stay while rows land below. Find refreshes its hits on that count.
#[test]
fn mirror_follows_the_scrolled_count_while_the_cells_stay() {
    let (_dir, paths) = temp_home();
    let daemons = DaemonPids::default();
    let mut child = Command::new(exe())
        .env("TWENTY2ND_HOME", &paths.root)
        .env("TWENTY2ND_SCROLLBACK_LINES", "100")
        // Needs a history trimmed to exactly 100 rows (alacritty); Ghostty trims whole pages.
        // Its count past a full history is GE6's `rows_scrolled_counts_past_full_history`.
        .env("TWENTY2ND_ENGINE", "alacritty")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn daemon");
    daemons.add(child.id());
    wait_until("daemon socket", TIMEOUT, || {
        std::os::unix::net::UnixStream::connect(paths.socket()).is_ok()
    });
    let client = DaemonClient::connect(&paths).expect("connect");
    let id = client
        .spawn(
            sh(
                "i=0; while [ $i -lt 300 ]; do echo AAA; i=$((i+1)); done; echo DONE; read x; \
                i=0; while [ $i -lt 61 ]; do echo AAA; i=$((i+1)); done; sleep 30",
            ),
            SIZE,
        )
        .unwrap();
    client.attach(id).unwrap();
    wait_until("DONE", TIMEOUT, || {
        client.screen(id).is_some_and(|s| screen_has(&s, "DONE"))
    });
    assert!(client.scrolled_rows(id).is_some_and(|n| n >= 100));
    client.scroll(id, 1000).unwrap();
    wait_until("scrolled to the top", TIMEOUT, || {
        client.screen(id).is_some_and(|s| s.display_offset == 100)
    });
    let shown = client.screen(id).unwrap();
    assert!((0..24).all(|r| row_text(&shown, r) == "AAA"));
    let before = client.scrolled_rows(id).unwrap();
    // The echoed Enter and 61 rows.
    client.write(id, b"\r").unwrap();
    wait_until("the count to move", TIMEOUT, || {
        client
            .scrolled_rows(id)
            .is_some_and(|n| n.wrapping_sub(before) >= 62)
    });
    assert_eq!(
        client.screen(id),
        Some(shown),
        "the cells shown never changed"
    );
    kill_sessions(&client);
    drop(client);
    let _ = child.kill();
    let _ = child.wait();
}

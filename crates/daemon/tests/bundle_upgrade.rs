//! Replacing the installed `22nd.app` while its daemon runs agents: the next launch hands the
//! sessions over to the new bundle's daemon and every one survives.
//!
//! `#[ignore]`d: they need two real bundles. `scripts/tests/bundle-upgrade.sh` builds them and
//! sets `BUNDLE_A` / `BUNDLE_B` (paths of `22nd.app`; B's daemon is newer than A's).
// The daemon is Unix-only until W2 (named pipes on Windows).
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use twenty2nd_client::daemon::DaemonClient;
use twenty2nd_client::{Backend, ConnectionState};
use twenty2nd_proto::build_id::build_id;
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::{SessionId, SpawnSpec};
use twenty2nd_term::{CommandSpec, Screen, Size};

const TIMEOUT: Duration = Duration::from_secs(8);
const SIZE: Size = Size { cols: 80, rows: 24 };

fn bundle(var: &str) -> PathBuf {
    let p = PathBuf::from(
        std::env::var_os(var).unwrap_or_else(|| panic!("{var} is not set: run bundle-upgrade.sh")),
    );
    assert!(daemon_in(&p).is_file(), "{} has no daemon", p.display());
    p
}

fn daemon_in(bundle: &Path) -> PathBuf {
    bundle.join("Contents/MacOS/22nd-daemon")
}

/// Everything a test starts, under `/tmp` (never the owner's data root or `/Applications`).
struct Home {
    dir: TempDir,
    /// Daemons reached through a client, SIGKILLed on drop.
    daemons: Vec<u32>,
    pid_files: Vec<PathBuf>,
}

impl Home {
    fn new() -> Home {
        let dir = tempfile::Builder::new()
            .prefix("22nd-bu-")
            .tempdir_in("/tmp")
            .expect("temp dir");
        Home {
            dir,
            daemons: Vec::new(),
            pid_files: Vec::new(),
        }
    }

    fn paths(&self) -> Paths {
        Paths {
            root: self.dir.path().join("data"),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// A pid file the session child writes; its group is killed on drop.
    fn pid_file(&mut self, name: &str) -> PathBuf {
        let f = self.file(name);
        self.pid_files.push(f.clone());
        f
    }

    /// `ditto` `from` to `<home>/<name>/22nd.app`, replacing what is there (the way a new
    /// build replaces the installed bundle).
    fn install(&self, from: &Path, name: &str) -> PathBuf {
        let dir = self.file(name);
        std::fs::create_dir_all(&dir).unwrap();
        let to = dir.join("22nd.app");
        let _ = std::fs::remove_dir_all(&to);
        let st = Command::new("ditto").arg(from).arg(&to).status().unwrap();
        assert!(st.success(), "ditto {} failed", from.display());
        to
    }

    fn track(&mut self, c: &DaemonClient) {
        self.daemons.push(c.daemon_pid());
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if let Ok(c) = DaemonClient::connect(&self.paths()) {
            if let Ok(list) = c.sessions() {
                for s in list {
                    let _ = c.kill(s.id);
                }
            }
        }
        for f in &self.pid_files {
            if let Some(pid) = read_pid(f) {
                // SAFETY: signals a process group this test started.
                unsafe { libc::kill(-pid, libc::SIGKILL) };
            }
        }
        for &pid in &self.daemons {
            // SAFETY: a daemon this test launched.
            unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        }
    }
}

fn read_pid(f: &Path) -> Option<i32> {
    std::fs::read_to_string(f).ok()?.trim().parse().ok()
}

fn wait_until(what: &str, mut pred: impl FnMut() -> bool) {
    let start = Instant::now();
    while !pred() {
        assert!(start.elapsed() < TIMEOUT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks existence.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn spec(program: &str, args: &[&str]) -> SpawnSpec {
    SpawnSpec {
        command: CommandSpec {
            program: program.into(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            cwd: None,
            env: Vec::new(),
            env_remove: Vec::new(),
        },
        tag: "/w".into(),
    }
}

fn rows(scr: &Screen) -> Vec<String> {
    let cols = scr.size.cols as usize;
    (0..scr.size.rows as usize)
        .map(|r| {
            scr.cells[r * cols..(r + 1) * cols]
                .iter()
                .filter(|c| !c.wide_spacer)
                .map(|c| c.ch)
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect()
}

fn has_line(c: &DaemonClient, id: SessionId, line: &str) -> bool {
    c.screen(id)
        .is_some_and(|s| rows(&s).iter().any(|r| r == line))
}

/// The session echoes `word` through `cat`.
fn echoes(c: &DaemonClient, id: SessionId, word: &str) {
    c.attach(id).unwrap();
    c.write(id, format!("{word}\r").as_bytes()).unwrap();
    wait_until(&format!("echo of {word}"), || has_line(c, id, word));
}

fn listed(c: &DaemonClient) -> Vec<SessionId> {
    c.sessions().unwrap().iter().map(|s| s.id).collect()
}

/// A session that records its shell's pid in `pidf`, then echoes input.
fn spawn_cat(home: &mut Home, c: &DaemonClient, name: &str) -> (SessionId, PathBuf) {
    let f = home.pid_file(name);
    let script = format!("echo $$ > '{}'; cat", f.display());
    let id = c.spawn(spec("/bin/sh", &["-c", &script]), SIZE).unwrap();
    wait_until("child pid", || read_pid(&f).is_some());
    (id, f)
}

#[test]
#[ignore = "needs BUNDLE_A and BUNDLE_B (scripts/tests/bundle-upgrade.sh)"]
fn bundle_swap_takes_over() {
    let (a, b) = (bundle("BUNDLE_A"), bundle("BUNDLE_B"));
    let mut home = Home::new();
    let paths = home.paths();
    let installed = home.install(&a, "apps");
    let old_daemon = daemon_in(&installed);

    let first = DaemonClient::connect_or_launch(&paths, &old_daemon).expect("launch from A");
    home.track(&first);
    let old_build = build_id(&old_daemon).unwrap();
    assert_eq!(first.daemon_build(), old_build);
    let old_pid = first.daemon_pid();
    let (id, f) = spawn_cat(&mut home, &first, "pid");
    let child = read_pid(&f).unwrap();
    drop(first); // the app quits; the daemon keeps the session

    // The installed bundle is replaced by B; reopening the app resolves the new daemon path.
    let installed = home.install(&b, "apps");
    let new_daemon = daemon_in(&installed);
    assert_ne!(old_build, build_id(&new_daemon).unwrap());
    let client = DaemonClient::connect_upgrading(&paths, &new_daemon).expect("upgrade to B");
    home.track(&client);
    assert_eq!(client.daemon_build(), build_id(&new_daemon).unwrap());
    assert_ne!(client.daemon_pid(), old_pid, "the daemon was not replaced");
    assert!(alive(child), "the session's shell died in the takeover");
    assert_eq!(listed(&client), vec![id]);
    echoes(&client, id, "x");
}

#[test]
#[ignore = "needs BUNDLE_A and BUNDLE_B (scripts/tests/bundle-upgrade.sh)"]
fn alternating_bundles_keep_sessions() {
    let (a, b) = (bundle("BUNDLE_A"), bundle("BUNDLE_B"));
    let mut home = Home::new();
    let paths = home.paths();
    let (da, db) = (daemon_in(&a), daemon_in(&b));
    assert_ne!(build_id(&da).unwrap(), build_id(&db).unwrap());

    let first = DaemonClient::connect_or_launch(&paths, &da).expect("launch from A");
    home.track(&first);
    let (id, f) = spawn_cat(&mut home, &first, "pid");
    let child = read_pid(&f).unwrap();
    drop(first);

    for (round, daemon) in [&db, &da, &db].into_iter().enumerate() {
        let c = DaemonClient::connect_upgrading(&paths, daemon).expect("upgrade");
        home.track(&c);
        assert_eq!(c.daemon_build(), build_id(daemon).unwrap(), "round {round}");
        assert!(alive(child), "shell died in round {round}");
        assert_eq!(listed(&c), vec![id], "round {round}");
        echoes(&c, id, &format!("r{round}"));
        drop(c);
    }
}

#[test]
#[ignore = "needs BUNDLE_A and BUNDLE_B (scripts/tests/bundle-upgrade.sh)"]
fn ditto_copy_is_same_build() {
    let a = bundle("BUNDLE_A");
    let mut home = Home::new();
    let paths = home.paths();
    let copy = home.install(&a, "copy");

    let first = DaemonClient::connect_or_launch(&paths, &daemon_in(&a)).expect("launch from A");
    home.track(&first);
    let pid = first.daemon_pid();
    let (id, _) = spawn_cat(&mut home, &first, "pid");

    // `ditto` keeps mtimes: the copy is the same build, so no takeover.
    assert_eq!(
        build_id(&daemon_in(&a)).unwrap(),
        build_id(&daemon_in(&copy)).unwrap()
    );
    let again = DaemonClient::connect_upgrading(&paths, &daemon_in(&copy)).expect("connect");
    assert_eq!(again.daemon_pid(), pid);
    assert_eq!(first.connection(), ConnectionState::Connected);
    assert_eq!(listed(&again), vec![id]);
}

#[test]
#[ignore = "needs BUNDLE_A and BUNDLE_B (scripts/tests/bundle-upgrade.sh)"]
fn launchd_env_shell_is_utf8_login() {
    const LAUNCHD_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
    let a = bundle("BUNDLE_A");
    let mut home = Home::new();
    let paths = home.paths();
    std::fs::create_dir_all(&paths.root).unwrap();
    let home_dir = std::env::var_os("HOME").expect("HOME");

    // How launchd starts a Finder/Dock app's children: a minimal environment, cwd `/`.
    // `TWENTY2ND_HOME` only keeps the test off the owner's data root.
    let mut child = Command::new(daemon_in(&a))
        .env_clear()
        .env("HOME", home_dir)
        .env("PATH", LAUNCHD_PATH)
        .env("TWENTY2ND_HOME", &paths.root)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start daemon");
    home.daemons.push(child.id());
    wait_until("daemon socket", || {
        std::os::unix::net::UnixStream::connect(paths.socket()).is_ok()
    });
    let c = DaemonClient::connect(&paths).expect("connect");
    let shell = c
        .spawn(
            SpawnSpec {
                command: CommandSpec::login_shell(),
                tag: "/w".into(),
            },
            SIZE,
        )
        .unwrap();
    c.attach(shell).unwrap();
    c.write(shell, b"locale charmap; echo P=$PATH\r").unwrap();
    wait_until("charmap and PATH", || {
        c.screen(shell).is_some_and(|s| {
            let r = rows(&s);
            r.iter().any(|l| l == "UTF-8")
                && r.iter()
                    .any(|l| l.starts_with("P=/") && *l != format!("P={LAUNCHD_PATH}"))
        })
    });
    let _ = child.try_wait();
}

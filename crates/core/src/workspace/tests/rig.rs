//! The rig the part-2 tests share: a `WorkspaceCore` over a fake daemon (epoch 1) and a
//! memory workspace (`/r/app` main, `/r/app-x` on `x`), driven by `tick` alone.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use twenty2nd_client::{Backend, MemoryWorkspace, Repo, RepoKind, Worktree};
use twenty2nd_proto::{AgentKind, AgentState, AgentStatus, SessionId};

use crate::accounts::panel::{AccountsPanel, PathProbe, Startup};
use crate::commands::Command;
use crate::fake_backend::{lock, Call, FakeBackend, ScopedFake};
use crate::features::Features;
use crate::geom::{pos2, Rect};
use crate::prefs::settings::Settings;
use crate::waker::Waker;
use crate::workspace::commands::Effects;
use crate::workspace::core::{Tick, WorkspaceCore};
use crate::workspace::groups::{GroupId, WorktreeTabs};
use crate::workspace::panes::Tab;
use twenty2nd_accounts::{AccountsHome, SharedDirs};
use twenty2nd_design::theme::Scheme;

pub struct Rig {
    pub core: WorkspaceCore,
    pub backend: Arc<FakeBackend>,
    pub dir: tempfile::TempDir,
}

pub fn worktree(path: &str, branch: &str, is_main: bool) -> Worktree {
    Worktree {
        path: path.into(),
        branch: Some(branch.into()),
        head: "0".into(),
        is_main,
        locked: false,
        prunable: false,
    }
}

pub fn memory_ws() -> Arc<MemoryWorkspace> {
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

/// A core over `ws` and a fake daemon at epoch 1, its layout in a temp dir; nothing selected.
pub fn rig_on(ws: Arc<MemoryWorkspace>) -> Rig {
    rig_seeded(ws, None, |_, _| {})
}

/// Accounts for a rig: a home in a temp root (fake `$HOME`), how the panel starts, and the
/// dir it reads as the owner's login `PATH` (`None`: an empty one, so nothing real runs).
pub struct RigAccounts {
    pub home: Arc<AccountsHome>,
    pub startup: Startup,
    pub login_path: Option<PathBuf>,
}

/// [`rig_on`] where `seed` gets the layout path and the backend (epoch 1) before the core is
/// made, and the accounts (when given) start with it, shells printing a prompt at once.
pub fn rig_seeded(
    ws: Arc<MemoryWorkspace>,
    accounts: Option<RigAccounts>,
    seed: impl FnOnce(&Path, &FakeBackend),
) -> Rig {
    rig_featured(ws, accounts, Features::NONE, seed)
}

/// [`rig_seeded`] with `features` on before the epoch is first bound (as the gpui shell does).
pub fn rig_featured(
    ws: Arc<MemoryWorkspace>,
    accounts: Option<RigAccounts>,
    features: Features,
    seed: impl FnOnce(&Path, &FakeBackend),
) -> Rig {
    crate::test_env::isolate_git();
    let dir = crate::test_env::tempdir();
    let backend = Arc::new(FakeBackend::default());
    backend.set_epoch(Some(1));
    seed(&dir.path().join("layout.json"), &backend);
    let mut core = WorkspaceCore::new(
        backend.clone(),
        ws,
        dir.path().join("layout.json"),
        true,
        Waker::noop(),
    );
    // As the egui harness: the saved scheme counts, not `TWENTY2ND_SCHEME`, and the
    // settings live in the temp dir.
    core.scheme_override = None;
    let settings = Settings {
        scheme: Scheme::Dark,
        ..Default::default()
    };
    core.set_settings(Arc::new(Mutex::new(settings)), dir.path().to_path_buf());
    core.refresh_prefs();
    core.set_features(features);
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
    if let Some(a) = accounts {
        // Shells print a prompt at once, so login commands are typed right away.
        *lock(&backend.prompt_on_spawn) = true;
        let login_bin = a.login_path.unwrap_or_else(|| {
            let empty_bin = dir.path().join("empty-bin");
            std::fs::create_dir_all(&empty_bin).unwrap();
            empty_bin
        });
        let probe: PathProbe = Arc::new(move || Some(login_bin.clone().into_os_string()));
        core.set_accounts(AccountsPanel::start_with(
            Waker::noop(),
            a.home,
            probe,
            a.startup,
        ));
    }
    // The egui harness's window: 1280 x 800, the sidebar beside a 1000-wide column.
    let cache = core.frame_mut();
    cache.groups_area = Rect::from_min_max(pos2(280.0, 0.0), pos2(1280.0, 772.0));
    cache.panes_area = Rect::from_min_max(pos2(280.0, 36.0), pos2(1280.0, 772.0));
    Rig { core, backend, dir }
}

/// An accounts home in a temp dir (`root/` and a fake `home/`).
pub fn temp_accounts() -> (tempfile::TempDir, Arc<AccountsHome>) {
    let dir = crate::test_env::tempdir();
    let home = Arc::new(AccountsHome::new(
        dir.path().join("root"),
        SharedDirs::from_home(&dir.path().join("home")),
    ));
    (dir, home)
}

impl Rig {
    /// Started: the snapshot is in and the first worktree has its shell.
    pub fn new() -> Rig {
        Rig::on(memory_ws())
    }

    pub fn on(ws: Arc<MemoryWorkspace>) -> Rig {
        Rig::started(rig_on(ws))
    }

    /// `r` once `tick` has started it and its first shell is in.
    pub fn started(mut r: Rig) -> Rig {
        r.until(|c| c.started);
        r.settle();
        r
    }

    /// Started with accounts over `home` (default startup, an empty login `PATH`).
    #[cfg_attr(windows, allow(dead_code))]
    pub fn with_accounts(ws: Arc<MemoryWorkspace>, home: Arc<AccountsHome>) -> Rig {
        Rig::started(rig_seeded(
            ws,
            Some(RigAccounts {
                home,
                startup: Startup::default(),
                login_path: None,
            }),
            |_, _| {},
        ))
    }

    /// Every write the backend saw, ticking until there are `n` (≤ 2 s).
    pub fn wait_writes(&mut self, n: usize) -> Vec<(SessionId, Vec<u8>)> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            self.tick();
            let writes: Vec<_> = self
                .backend
                .calls()
                .into_iter()
                .filter_map(|c| match c {
                    Call::Write(id, b) => Some((id, b)),
                    _ => None,
                })
                .collect();
            if writes.len() >= n || Instant::now() > deadline {
                return writes;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    pub fn tick(&mut self) -> Tick {
        self.core.tick(Instant::now(), true)
    }

    /// Tick until `done` (≤ 15 s).
    pub fn until(&mut self, mut done: impl FnMut(&WorkspaceCore) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !done(&self.core) && Instant::now() < deadline {
            self.tick();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(done(&self.core), "condition not reached within 15 s");
    }

    /// Tick until every shell being started has its id and the sessions poll lists it.
    pub fn settle(&mut self) {
        self.until(|c| c.pending_spawns.is_empty());
        let ids: Vec<SessionId> = self.all_sessions();
        self.until(|c| ids.iter().all(|id| c.infos.contains_key(id)));
    }

    pub fn run(&mut self, c: Command) -> Effects {
        self.core.run(c)
    }

    /// Run `c` and let what it started settle.
    pub fn command(&mut self, c: Command) -> Effects {
        let fx = self.core.run(c);
        self.settle();
        fx
    }

    pub fn select(&mut self, wt: &str) {
        self.core.select(Path::new(wt));
        self.settle();
    }

    pub fn wt(&self) -> &WorktreeTabs {
        let sel = self.core.layout.selected.as_ref().expect("a selection");
        &self.core.layout.worktrees[sel]
    }

    pub fn tab(&self) -> Tab {
        self.wt().active_tab().expect("a tab").clone()
    }

    pub fn group_ids(&self) -> Vec<GroupId> {
        self.wt().groups().iter().map(|g| g.id).collect()
    }

    /// Each group's tabs, by their first session.
    pub fn group_sessions(&self) -> Vec<Vec<SessionId>> {
        self.wt()
            .groups()
            .iter()
            .map(|g| g.tabs.iter().map(|t| t.leaves()[0].1).collect())
            .collect()
    }

    /// The sessions of the selected worktree's active tab.
    pub fn tab_sessions(&self) -> Vec<SessionId> {
        self.tab().leaves().into_iter().map(|(_, s)| s).collect()
    }

    /// Every session in the selected worktree's layout.
    pub fn all_sessions(&self) -> Vec<SessionId> {
        let Some(sel) = self.core.layout.selected.as_ref() else {
            return Vec::new();
        };
        let Some(wt) = self.core.layout.worktrees.get(sel) else {
            return Vec::new();
        };
        wt.tabs()
            .flat_map(|t| t.leaves())
            .map(|(_, s)| s)
            .filter(|s| !crate::workspace::spawn::is_provisional(*s))
            .collect()
    }

    pub fn kills(&self) -> Vec<SessionId> {
        self.backend
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Kill(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    /// `id` runs Claude (in the view and on the daemon, so the next poll keeps it).
    pub fn agent(&mut self, id: SessionId, state: AgentState) {
        let status = AgentStatus {
            agent: Some(AgentKind::Claude),
            state,
            attention: false,
        };
        if let Some(i) = self.core.infos.get_mut(&id) {
            i.status = status;
        }
        if let Some(i) = lock(&self.backend.infos).get_mut(&id) {
            i.status = status;
        }
    }

    /// `/r/app-x` with two tabs in the left group and one shell in a right group (focused),
    /// made with ⌘T and ⌘\.
    pub fn two_groups() -> Rig {
        let mut r = Rig::new();
        r.select("/r/app-x");
        r.command(Command::NewTab);
        r.command(Command::SplitGroupRight);
        assert_eq!(r.wt().group_count(), 2);
        let sizes: Vec<usize> = r.group_sessions().iter().map(Vec::len).collect();
        assert_eq!(sizes, vec![2, 1]);
        assert_eq!(r.wt().focused, r.wt().groups()[1].id);
        r
    }
}

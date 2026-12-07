//! Logins and agent launches with real accounts (a temp `AccountsHome`, a login `PATH` with
//! no real tools on it), through `WorkspaceCore::tick` (the `workspace_view` and `fix_tests`
//! twins).

// Most of these need Unix shells and shims; Windows runs only the deferred-accounts one.
#![cfg_attr(windows, allow(unused_imports, dead_code))]

use std::path::Path;
use std::sync::Arc;

use twenty2nd_accounts::{AccountError, AccountId, Selection, Tool};
use twenty2nd_client::MemoryWorkspace;
use twenty2nd_proto::{AgentKind, AgentState, SpawnSpec};

use super::rig::{memory_ws, rig_seeded, temp_accounts, Rig, RigAccounts};
use crate::accounts::panel::Startup;
use crate::accounts::session_accounts::Launched;
use crate::accounts::view::AccountAction;
use crate::fake_backend::{lock, Call, FakeBackend};
use crate::workspace::snapshot::tag_of;
use crate::workspace::spawn::login_in_new_tab;

fn account(id: &str) -> AccountId {
    AccountId::parse(id).unwrap()
}

fn env_of<'a>(spec: &'a SpawnSpec, key: &str) -> Option<&'a str> {
    spec.command
        .env
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// The shim line a launch of `tool` with account `id` types.
#[cfg(unix)]
fn line_for(r: &Rig, tool: Tool, id: &str) -> Vec<u8> {
    let shim = r
        .core
        .accounts
        .source()
        .installed_home()
        .expect("accounts installed")
        .layout()
        .shim(tool);
    format!(
        "/usr/bin/env {}='{}' '{}'\r",
        tool.override_env(),
        id,
        shim.display()
    )
    .into_bytes()
}

/// Accounts installed with two Claude accounts (`work`, `side`), both tools installed.
#[cfg(unix)]
fn tools_rig() -> (tempfile::TempDir, Rig) {
    let (dir, home) = temp_accounts();
    std::fs::create_dir_all(dir.path().join("home/.codex")).unwrap();
    home.install().unwrap();
    home.add(Tool::Claude, "Work", 0).unwrap();
    home.add(Tool::Claude, "Side", 0).unwrap();
    let mut r = Rig::with_accounts(memory_ws(), home);
    r.until(|c| {
        let s = c.accounts.states();
        s.len() == 2 && s.iter().all(|t| t.installed) && s[0].accounts.len() == 2
    });
    (dir, r)
}

/// `id` runs Claude, through the poll (a list asked for before the change cannot undo it).
fn make_agent(r: &mut Rig, id: twenty2nd_proto::SessionId) {
    if let Some(i) = lock(&r.backend.infos).get_mut(&id) {
        i.status = twenty2nd_proto::AgentStatus {
            agent: Some(AgentKind::Claude),
            state: AgentState::Running,
            attention: false,
        };
    }
    r.until(|c| c.infos.get(&id).is_some_and(|i| i.status.agent.is_some()));
}

#[cfg(unix)]
#[test]
fn login_flow_spawns_shell_and_types_command() {
    let (dir, home) = temp_accounts();
    let backend = FakeBackend::default();
    let cwd = Path::new("/r/app-x");
    let spawned = login_in_new_tab(
        &backend,
        &home,
        Some(std::ffi::OsStr::new("/usr/bin:/bin")),
        Tool::Claude,
        &account("work"),
        cwd,
        &tag_of(cwd),
        Vec::new(),
    )
    .unwrap();
    let spec = lock(&backend.specs)[0].clone();
    assert_eq!(spec.tag, tag_of(cwd));
    assert_eq!(spec.command.cwd.as_deref(), Some(cwd));
    assert_eq!(
        env_of(&spec, "ZDOTDIR"),
        Some(dir.path().join("root/shell/zsh").to_str().unwrap())
    );
    assert_eq!(spawned.id, 1);
    assert_eq!(
        spawned.type_when_ready.as_deref(),
        Some(&b"TWENTY2ND_CLAUDE_ACCOUNT=work claude auth login\r"[..])
    );
    // Typed by the core once the prompt shows, never straight after the spawn.
    assert!(!backend.calls().iter().any(|c| matches!(c, Call::Write(..))));
    let codex = login_in_new_tab(
        &backend,
        &home,
        None,
        Tool::Codex,
        &account("side"),
        cwd,
        &tag_of(cwd),
        Vec::new(),
    )
    .unwrap();
    assert_eq!(
        codex.type_when_ready.as_deref(),
        Some(&b"TWENTY2ND_CODEX_ACCOUNT=side codex login\r"[..])
    );
}

#[cfg(unix)]
#[test]
fn log_in_opens_a_focused_tab_in_the_selected_worktree() {
    let (_dir, home) = temp_accounts();
    let mut r = Rig::with_accounts(memory_ws(), home);
    let sel = r.core.layout.selected.clone().unwrap();
    let before = r.core.layout.worktrees[&sel].tabs().count();
    r.core
        .accounts
        .act(AccountAction::LogIn(Tool::Claude, account("work")));
    let writes = r.wait_writes(1);
    r.settle();
    let wt = &r.core.layout.worktrees[&sel];
    assert_eq!(wt.tabs().count(), before + 1);
    assert_eq!(wt.focused_group().active, before);
    let (id, bytes) = writes.last().unwrap().clone();
    assert_eq!(bytes, b"TWENTY2ND_CLAUDE_ACCOUNT=work claude auth login\r");
    assert_eq!(wt.tabs().nth(before).unwrap().focused_session(), Some(id));
    assert_eq!(lock(&r.backend.specs).last().unwrap().tag, tag_of(&sel));
}

/// G17: a login tab gets the env every new tab gets (`feature_env`, `codex_hook_env`), so it has
/// shell marks and agent hooks while the account logs in. Install is faked as done, so this runs
/// on Windows too.
#[test]
fn login_tab_gets_the_new_tab_env() {
    let (_dir, home) = temp_accounts();
    let startup = Startup {
        install: |_| Ok(()),
        sync: |_| Ok(Vec::new()),
    };
    let mut r = Rig::started(rig_seeded(
        memory_ws(),
        Some(RigAccounts {
            home,
            startup,
            login_path: None,
        }),
        |_, _| {},
    ));
    r.until(|c| c.accounts.source().installed_home().is_some());
    r.core.set_features(crate::features::Features::GPUI);
    crate::workspace::commands::lock_settings(&r.core.settings).codex_hook = true;
    let mut want = r.core.feature_env();
    want.extend(r.core.codex_hook_env());
    assert!(
        want.iter().any(|(k, _)| k == "TWENTY2ND_SHELL_MARKS")
            && want.iter().any(|(k, _)| k == "TWENTY2ND_CODEX_HOOK"),
        "{want:?}"
    );
    let backend = Arc::clone(&r.backend);
    let before = lock(&backend.specs).len();
    r.core.login_tab(Tool::Claude, account("work")).unwrap();
    r.until(|_| lock(&backend.specs).len() > before);
    let spec = lock(&backend.specs).last().unwrap().clone();
    for (k, v) in &want {
        assert_eq!(env_of(&spec, k), Some(v.as_str()), "{k} in the login tab");
    }
}

#[cfg(unix)]
#[test]
fn login_without_worktree_uses_home() {
    let (dir, home) = temp_accounts();
    let fake_home = dir.path().join("home");
    std::fs::create_dir_all(&fake_home).unwrap();
    let mut r = Rig::with_accounts(Arc::new(MemoryWorkspace::new(vec![])), home);
    r.core.home = Some(fake_home.clone());
    assert_eq!(r.core.layout.selected, None);
    r.core
        .accounts
        .act(AccountAction::LogIn(Tool::Codex, account("side")));
    let writes = r.wait_writes(1);
    r.settle();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].1, b"TWENTY2ND_CODEX_ACCOUNT=side codex login\r");
    let spec = lock(&r.backend.specs).last().unwrap().clone();
    assert_eq!(spec.tag, tag_of(&fake_home));
    assert_eq!(spec.command.cwd.as_deref(), Some(fake_home.as_path()));
    assert_eq!(r.core.layout.selected.as_deref(), Some(fake_home.as_path()));
    assert_eq!(r.core.layout.worktrees[&fake_home].tabs().count(), 1);
}

#[cfg(unix)]
#[test]
fn account_ids_are_quoted_in_the_launch_line() {
    let (_dir, mut r) = tools_rig();
    r.core
        .launch_agent(Tool::Claude, Some(Selection::Account(account("work"))));
    let w = r.wait_writes(1);
    assert_eq!(w[0].1, line_for(&r, Tool::Claude, "work"));
}

#[cfg(unix)]
#[test]
fn a_missing_shim_cancels_the_launch_and_records_nothing() {
    let (_dir, mut r) = tools_rig();
    let shim = r
        .core
        .accounts
        .source()
        .installed_home()
        .unwrap()
        .layout()
        .shim(Tool::Claude);
    std::fs::remove_file(&shim).unwrap();
    let sel = r.core.layout.selected.clone().unwrap();
    let (tabs, spawns) = (
        r.core.layout.worktrees[&sel].tabs().count(),
        lock(&r.backend.specs).len(),
    );
    r.core
        .launch_agent(Tool::Claude, Some(Selection::Account(account("work"))));
    r.settle();
    let message = r.core.message.clone().unwrap_or_default();
    assert!(message.contains("shim is missing"), "{message}");
    assert_eq!(r.core.layout.worktrees[&sel].tabs().count(), tabs, "no tab");
    assert_eq!(lock(&r.backend.specs).len(), spawns, "no shell");
    assert!(
        r.core.agent_accounts.counts().is_empty(),
        "nothing recorded"
    );
    assert!(r
        .backend
        .calls()
        .iter()
        .all(|c| !matches!(c, Call::Write(..))));
}

/// Windows before W3: install answers `Unsupported`. That is expected, so the status line stays
/// quiet; the Accounts screen says why; Claude still starts from the launcher with the system
/// login: the exact file discovery found, called with `&`. The fake `claude` sits on the
/// panel's login `PATH`, as discovery needs it on every platform.
#[test]
fn deferred_accounts_are_quiet_and_agents_run_with_the_system_login() {
    let (dir, home) = temp_accounts();
    let bin = dir.path().join("login-bin");
    std::fs::create_dir_all(&bin).unwrap();
    // Windows finds a tool by its `PATHEXT` suffix; Unix by its executable bit.
    let exe_name = if cfg!(windows) {
        "claude.cmd"
    } else {
        "claude"
    };
    let fake = bin.join(exe_name);
    std::fs::write(&fake, "#!/bin/sh\n").unwrap();
    twenty2nd_os::perms::set_mode(&fake, 0o755).unwrap();
    let startup = Startup {
        install: |_| {
            Err(AccountError::Unsupported(
                "accounts on Windows arrive in W3",
            ))
        },
        sync: |_| panic!("nothing to sync while accounts are deferred"),
    };
    let mut r = Rig::started(rig_seeded(
        memory_ws(),
        Some(RigAccounts {
            home,
            startup,
            login_path: Some(bin),
        }),
        |_, _| {},
    ));
    r.until(|c| {
        c.accounts
            .states()
            .iter()
            .any(|s| s.tool == Tool::Claude && s.installed)
    });
    assert!(r.core.accounts.deferred());
    assert_eq!(r.core.accounts.banner(), None, "no banner on every start");
    assert_eq!(
        r.core.accounts.screen_notice(),
        Some("accounts on Windows arrive in W3")
    );
    assert!(r.core.accounts.take_messages().is_empty());
    let exe = r
        .core
        .accounts
        .tool_exe(Tool::Claude)
        .expect("claude found on the login PATH")
        .to_owned();
    // Windows builds the name from the `PATHEXT` entry, whose case varies (`claude.CMD`).
    let found = exe.file_name().unwrap().to_string_lossy().into_owned();
    if cfg!(windows) {
        assert!(found.eq_ignore_ascii_case(exe_name), "{found}");
    } else {
        assert_eq!(found, exe_name);
    }
    let before = r.wait_writes(0).len();
    r.core.launch_agent(Tool::Claude, None);
    let w = r.wait_writes(before + 1);
    assert_eq!(w.len(), before + 1, "nothing typed");
    let (id, line) = w[before].clone();
    let want = format!("& '{}'\r", exe.to_string_lossy().replace('\'', "''"));
    assert_eq!(String::from_utf8(line).unwrap(), want);
    assert_eq!(r.core.message, None);
    make_agent(&mut r, id);
    r.until(|c| c.agent_accounts.get(id).is_some());
    assert_eq!(r.core.agent_accounts.get(id), Some(&Launched::System));
}

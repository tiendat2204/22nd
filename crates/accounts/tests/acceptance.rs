#![cfg(unix)]
//! F2: the spec's two M3 rules through a real zsh on a PTY. Temp HOME, fake tools only.
//! 1. `claude`/`codex` typed in an old tab follow the current selection.
//! 2. An already running agent keeps the account it started with.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use common::{screen_text, shell, wait_for};
use tempfile::TempDir;
use twenty2nd_accounts::{AccountId, AccountsHome, Selection, SharedDirs, Tool};
use twenty2nd_term::Session;

const WAIT: Duration = Duration::from_secs(8);

struct Env {
    _tmp: TempDir,
    home: AccountsHome,
    session: Session,
}

fn fake(dir: &Path, name: &str, var: &str) {
    fs::create_dir_all(dir).unwrap();
    let p = dir.join(name);
    fs::write(
        &p,
        format!(
            "#!/bin/sh\necho \"CFG=${{{var}-none}}\"\n\
             if [ \"$1\" = slow ]; then sleep 1; echo \"CFG2=${{{var}-none}}\"; fi\n"
        ),
    )
    .unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
}

fn setup() -> Env {
    let t = tempfile::Builder::new()
        .prefix("22nd-f2-")
        .tempdir_in("/tmp")
        .unwrap();
    let home_dir = t.path().join("home");
    fs::create_dir_all(home_dir.join(".claude")).unwrap();
    fs::create_dir_all(home_dir.join(".codex")).unwrap();
    fs::write(home_dir.join(".zshrc"), "path=($HOME/real $path)\n").unwrap();
    fake(&home_dir.join("real"), "claude", "CLAUDE_CONFIG_DIR");
    fake(&home_dir.join("real"), "codex", "CODEX_HOME");
    let home = AccountsHome::new(t.path().join("root"), SharedDirs::from_home(&home_dir));
    home.install().unwrap();
    // Ids are unique across tools, so the codex ones come back suffixed: ask the registry.
    for tool in Tool::ALL {
        home.add(tool, &format!("a {}", tool.name()), 1).unwrap();
        home.add(tool, &format!("b {}", tool.name()), 2).unwrap();
    }
    let env = home
        .shell_env("/bin/zsh", "/usr/bin:/bin".as_ref(), None)
        .set;
    let session = shell(&home_dir, env);
    Env {
        _tmp: t,
        home,
        session,
    }
}

impl Env {
    /// Id of the account added as "<acct> <tool>".
    fn id(&self, tool: Tool, acct: &str) -> AccountId {
        let label = format!("{acct} {}", tool.name());
        self.home
            .accounts(tool)
            .unwrap()
            .into_iter()
            .find(|a| a.label == label)
            .unwrap()
            .id
    }

    fn cfg(&self, tool: Tool, acct: &str) -> String {
        self.home
            .layout()
            .account_dir(tool, &self.id(tool, acct))
            .display()
            .to_string()
    }

    fn run(&self, cmd: &str, needle: &str) {
        self.session.write(format!("{cmd}\r").as_bytes()).unwrap();
        assert!(
            wait_for(&self.session, needle, WAIT),
            "{needle:?} not shown after {cmd:?}; screen:\n{}",
            screen_text(&self.session)
        );
    }

    fn pick(&self, tool: Tool, acct: &str) {
        self.home
            .select(tool, &Selection::Account(self.id(tool, acct)))
            .unwrap();
    }
}

fn follows_selection(tool: Tool) {
    let e = setup();
    let name = tool.name();
    // The shell is already running (its .zshrc has already reordered PATH); only the
    // selection file changes between commands.
    e.pick(tool, "a");
    e.run(name, &format!("CFG={}", e.cfg(tool, "a")));
    e.pick(tool, "b");
    e.run(name, &format!("CFG={}", e.cfg(tool, "b")));
    e.home.select(tool, &Selection::System).unwrap();
    e.run(name, "CFG=none");
}

#[test]
fn typing_claude_follows_selection_in_an_old_tab() {
    follows_selection(Tool::Claude);
}

#[test]
fn codex_follows_selection_too() {
    follows_selection(Tool::Codex);
}

#[test]
fn running_agent_keeps_its_account() {
    let e = setup();
    e.pick(Tool::Claude, "a");
    let a = e.cfg(Tool::Claude, "a");
    e.session.write(b"claude slow\r").unwrap();
    assert!(
        wait_for(&e.session, &format!("CFG={a}"), WAIT),
        "screen:\n{}",
        screen_text(&e.session)
    );
    e.pick(Tool::Claude, "b");
    assert!(
        wait_for(&e.session, &format!("CFG2={a}"), WAIT),
        "screen:\n{}",
        screen_text(&e.session)
    );
    e.run("claude", &format!("CFG={}", e.cfg(Tool::Claude, "b")));
}

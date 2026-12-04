#![cfg(unix)]
//! W1: `claude`/`codex` shim scripts. Fake tools only; temp root, HOME and PATH.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::{fake_tool, run};
use tempfile::TempDir;
use twenty2nd_accounts::shim::{install_shims, shim_script, SHIM_MARKER};
use twenty2nd_accounts::{Layout, Tool};

struct Env {
    _tmp: TempDir,
    tmp: PathBuf,
    layout: Layout,
    real: PathBuf,
    home: PathBuf,
}

fn setup() -> Env {
    setup_with_root(Path::new("root"))
}

fn setup_with_root(rel: &Path) -> Env {
    let tmp_dir = tempfile::Builder::new()
        .prefix("22nd-w1-")
        .tempdir_in("/tmp")
        .unwrap();
    let tmp = tmp_dir.path().to_path_buf();
    let root = tmp.join(rel);
    fs::create_dir_all(&root).unwrap();
    let layout = Layout::new(root);
    install_shims(&layout).unwrap();
    let real = tmp.join("real");
    fake_tool(&real, "claude");
    fake_tool(&real, "codex");
    let home = tmp.join("home");
    fs::create_dir_all(&home).unwrap();
    Env {
        _tmp: tmp_dir,
        tmp,
        layout,
        real,
        home,
    }
}

fn path_of(dirs: &[&Path]) -> String {
    let mut parts: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
    parts.push("/usr/bin".into());
    parts.push("/bin".into());
    parts.join(":")
}

impl Env {
    fn default_path(&self) -> String {
        path_of(&[&self.layout.bin_dir(), &self.real])
    }

    fn cmd_with_path(&self, tool: Tool, path: &str, args: &[&str]) -> Command {
        let mut cmd = Command::new(self.layout.shim(tool));
        cmd.args(args)
            .env_clear()
            .env("PATH", path)
            .env("HOME", &self.home);
        cmd
    }

    fn cmd(&self, tool: Tool, args: &[&str]) -> Command {
        self.cmd_with_path(tool, &self.default_path(), args)
    }

    fn select(&self, tool: Tool, id: &str) {
        fs::create_dir_all(self.layout.accounts_dir()).unwrap();
        fs::write(self.layout.selected_file(tool), format!("{id}\n")).unwrap();
    }

    fn make_account(&self, tool: Tool, id: &str) -> PathBuf {
        let dir = self.layout.tool_dir(tool).join(id);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}

fn line<'a>(out: &'a str, key: &str) -> &'a str {
    out.lines()
        .find_map(|l| l.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("no {key}= line in:\n{out}"))
}

#[test]
fn system_selection_runs_real_binary_unchanged() {
    let env = setup();
    let (code, out, err) = run(env.cmd(Tool::Claude, &["a", "b"]));
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(line(&out, "TOOL"), "claude");
    assert_eq!(line(&out, "CFG"), "none");
    assert_eq!(line(&out, "ARGS"), "a b");

    // An empty selection file also means system.
    env.select(Tool::Codex, "");
    let (code, out, _) = run(env.cmd(Tool::Codex, &[]));
    assert_eq!(code, 0);
    assert_eq!(line(&out, "TOOL"), "codex");
    assert_eq!(line(&out, "CODEXHOME"), "none");
}

#[test]
fn selected_account_sets_config_env() {
    let env = setup();
    env.select(Tool::Claude, "work");
    let claude_dir = env.make_account(Tool::Claude, "work");
    let (code, out, err) = run(env.cmd(Tool::Claude, &[]));
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(line(&out, "CFG"), claude_dir.display().to_string());
    assert_eq!(line(&out, "CODEXHOME"), "none");

    env.select(Tool::Codex, "work");
    let codex_dir = env.make_account(Tool::Codex, "work");
    let (code, out, err) = run(env.cmd(Tool::Codex, &[]));
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(line(&out, "CODEXHOME"), codex_dir.display().to_string());
    assert_eq!(line(&out, "CFG"), "none");
}

#[test]
fn account_mode_unsets_auth_env_overrides() {
    let env = setup();
    // System: the override stays.
    let mut cmd = env.cmd(Tool::Claude, &[]);
    cmd.env("ANTHROPIC_API_KEY", "x");
    let (_, out, _) = run(cmd);
    assert_eq!(line(&out, "APIKEY"), "set");

    env.select(Tool::Claude, "work");
    env.make_account(Tool::Claude, "work");
    let mut cmd = env.cmd(Tool::Claude, &[]);
    cmd.env("ANTHROPIC_API_KEY", "x")
        .env("ANTHROPIC_AUTH_TOKEN", "y")
        .env("CLAUDE_CODE_OAUTH_TOKEN", "z");
    let (code, out, err) = run(cmd);
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(line(&out, "APIKEY"), "");
    // Values are never echoed by the shim.
    assert!(!err.contains('x') && !err.contains('y') && !err.contains('z'));
}

#[test]
fn override_env_beats_selection() {
    let env = setup();
    env.select(Tool::Claude, "a");
    env.make_account(Tool::Claude, "a");
    let b = env.make_account(Tool::Claude, "b");
    let mut cmd = env.cmd(Tool::Claude, &[]);
    cmd.env("TWENTY2ND_CLAUDE_ACCOUNT", "b");
    let (code, out, err) = run(cmd);
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(line(&out, "CFG"), b.display().to_string());
}

#[test]
fn selection_read_at_each_run() {
    let env = setup();
    let a = env.make_account(Tool::Claude, "a");
    let b = env.make_account(Tool::Claude, "b");
    env.select(Tool::Claude, "a");
    let (_, out, _) = run(env.cmd(Tool::Claude, &[]));
    assert_eq!(line(&out, "CFG"), a.display().to_string());
    env.select(Tool::Claude, "b");
    let (_, out, _) = run(env.cmd(Tool::Claude, &[]));
    assert_eq!(line(&out, "CFG"), b.display().to_string());
}

#[test]
fn args_with_spaces_and_quotes_pass_through() {
    let env = setup();
    let (code, out, err) = run(env.cmd(Tool::Claude, &["a b", "it's"]));
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(line(&out, "ARGC"), "2");
    assert_eq!(line(&out, "ARGS"), "a b it's");

    env.select(Tool::Claude, "work");
    env.make_account(Tool::Claude, "work");
    let (_, out, _) = run(env.cmd(Tool::Claude, &["a b", "it's"]));
    assert_eq!(line(&out, "ARGC"), "2");
}

#[test]
fn missing_account_dir_refuses_with_message() {
    let env = setup();
    env.select(Tool::Claude, "gone");
    let (code, out, err) = run(env.cmd(Tool::Claude, &[]));
    assert_eq!(code, 1);
    assert!(err.contains("no longer exists"), "stderr: {err}");
    assert!(err.contains("'gone'"), "stderr: {err}");
    assert!(!out.contains("TOOL="), "real binary must not run: {out}");
}

#[test]
fn invalid_selection_refuses() {
    let env = setup();
    env.make_account(Tool::Claude, "x");
    env.select(Tool::Claude, "../x");
    let (code, out, err) = run(env.cmd(Tool::Claude, &[]));
    assert_eq!(code, 1);
    assert!(err.contains("invalid claude account id"), "stderr: {err}");
    assert!(!out.contains("TOOL="));

    let mut cmd = env.cmd(Tool::Codex, &[]);
    cmd.env("TWENTY2ND_CODEX_ACCOUNT", "A B");
    let (code, _, err) = run(cmd);
    assert_eq!(code, 1);
    assert!(err.contains("invalid codex account id"), "stderr: {err}");
}

#[test]
fn no_real_binary_exits_127() {
    let env = setup();
    let empty = env.tmp.join("empty");
    fs::create_dir_all(&empty).unwrap();
    // A directory named `claude` is not a binary either.
    fs::create_dir_all(empty.join("claude")).unwrap();
    let path = path_of(&[&env.layout.bin_dir(), &empty]);
    let (code, out, err) = run(env.cmd_with_path(Tool::Claude, &path, &[]));
    assert_eq!(code, 127, "stdout: {out} stderr: {err}");
    assert!(
        err.contains("22nd: claude not found on PATH"),
        "stderr: {err}"
    );
}

#[test]
fn two_shim_dirs_on_path_do_not_recurse() {
    let env = setup();
    let other = Layout::new(env.tmp.join("other-root"));
    fs::create_dir_all(&other.root).unwrap();
    install_shims(&other).unwrap();
    // The other root selects nothing; ours selects an account.
    env.select(Tool::Claude, "work");
    let dir = env.make_account(Tool::Claude, "work");
    let path = path_of(&[&env.layout.bin_dir(), &other.bin_dir(), &env.real]);
    let mut cmd = env.cmd_with_path(Tool::Claude, &path, &[]);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let start = Instant::now();
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if start.elapsed() > Duration::from_secs(2) {
            child.kill().ok();
            panic!("shim did not finish within 2 s (recursion?)");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(stdout.matches("TOOL=claude").count(), 1, "{stdout}");
    assert_eq!(line(&stdout, "CFG"), dir.display().to_string());
}

#[test]
fn shim_works_under_root_with_space_quote_and_vietnamese() {
    let env = setup_with_root(Path::new("Application Support/it's/Dự án"));
    env.select(Tool::Claude, "work");
    env.make_account(Tool::Claude, "work");
    let (code, out, err) = run(env.cmd(Tool::Claude, &["x"]));
    assert_eq!(code, 0, "stderr: {err}");
    let expected = format!("{}/accounts/claude/work", env.layout.root.display());
    assert!(expected.contains("Application Support/it's/Dự án"));
    assert_eq!(line(&out, "CFG"), expected);
}

#[test]
fn install_is_idempotent() {
    let env = setup();
    let bin = env.layout.bin_dir();
    assert_eq!(
        fs::metadata(&bin).unwrap().permissions().mode() & 0o777,
        0o755
    );
    let mut before = Vec::new();
    for tool in Tool::ALL {
        let shim = env.layout.shim(tool);
        let meta = fs::metadata(&shim).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o755);
        let text = fs::read_to_string(&shim).unwrap();
        assert_eq!(text, shim_script(&env.layout.root, tool));
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("#!/bin/sh"));
        assert_eq!(
            lines.next().map(str::to_owned),
            Some(format!("# {SHIM_MARKER} tool={}", tool.name()))
        );
        let (code, _, err) = {
            let mut c = Command::new("/bin/sh");
            c.arg("-n").arg(&shim);
            run(c)
        };
        assert_eq!(code, 0, "sh -n {}: {err}", shim.display());
        before.push(meta.modified().unwrap());
    }
    assert_eq!(
        shim_script(&env.layout.root, Tool::Claude).lines().nth(1),
        Some("# 22nd-shim v1 tool=claude")
    );

    std::thread::sleep(Duration::from_millis(50));
    install_shims(&env.layout).unwrap();
    for (tool, mtime) in Tool::ALL.into_iter().zip(before) {
        let meta = fs::metadata(env.layout.shim(tool)).unwrap();
        assert_eq!(meta.modified().unwrap(), mtime, "{} rewritten", tool.name());
    }
    // No temp files left behind.
    let names: Vec<_> = fs::read_dir(&bin)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(sorted, ["claude", "codex"]);

    // A stale shim is rewritten.
    fs::write(env.layout.shim(Tool::Claude), "#!/bin/sh\nexit 3\n").unwrap();
    install_shims(&env.layout).unwrap();
    assert_eq!(
        fs::read_to_string(env.layout.shim(Tool::Claude)).unwrap(),
        shim_script(&env.layout.root, Tool::Claude)
    );
}

#[test]
fn system_selection_runs_real_binary() {
    // Track P writes `system` for the owner's own login: same as an empty selection.
    let env = setup();
    env.select(Tool::Claude, "system");
    let mut cmd = env.cmd(Tool::Claude, &["a b"]);
    cmd.env("ANTHROPIC_API_KEY", "x");
    let (code, out, err) = run(cmd);
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(line(&out, "TOOL"), "claude");
    assert_eq!(line(&out, "CFG"), "none");
    assert_eq!(line(&out, "ARGS"), "a b");
    // Unchanged: auth overrides are left alone in system mode.
    assert_eq!(line(&out, "APIKEY"), "set");

    env.select(Tool::Codex, "system");
    let (code, out, err) = run(env.cmd(Tool::Codex, &[]));
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(line(&out, "CODEXHOME"), "none");

    // The one-shot override `system` beats a selected account.
    env.select(Tool::Claude, "work");
    env.make_account(Tool::Claude, "work");
    let mut cmd = env.cmd(Tool::Claude, &[]);
    cmd.env("TWENTY2ND_CLAUDE_ACCOUNT", "system");
    let (code, out, err) = run(cmd);
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(line(&out, "CFG"), "none");
}

#[test]
fn symlinked_account_dir_is_refused() {
    let env = setup();
    let elsewhere = env.tmp.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::create_dir_all(env.layout.tool_dir(Tool::Claude)).unwrap();
    std::os::unix::fs::symlink(&elsewhere, env.layout.tool_dir(Tool::Claude).join("work")).unwrap();
    env.select(Tool::Claude, "work");
    let (code, out, err) = run(env.cmd(Tool::Claude, &[]));
    assert_eq!(code, 1, "stdout: {out}");
    assert!(err.contains("'work'"), "stderr: {err}");
    assert!(err.contains("symlink"), "stderr: {err}");
    assert!(!out.contains("TOOL="), "real binary must not run: {out}");
}

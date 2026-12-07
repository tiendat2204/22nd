#![cfg(unix)]
//! S9: agent status hooks through the shim. Fake tools only; temp root, HOME and PATH. Nothing
//! here runs a real agent, touches the real data root or the owner's config, or the network.

mod common;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use common::run;
use tempfile::TempDir;
use twenty2nd_accounts::hooks::{
    claude_settings_json, claude_settings_path, codex_notify_line, codex_notify_path, hook_status,
    hooks_dir, install_hooks, HookStatus, CLAUDE_SKIP,
};
use twenty2nd_accounts::shim::install_shims;
use twenty2nd_accounts::{Layout, Tool};

const TOKEN: &str = "00112233445566778899aabbccddeeff";

struct Env {
    _tmp: TempDir,
    tmp: PathBuf,
    layout: Layout,
    real: PathBuf,
    home: PathBuf,
    exe: PathBuf,
}

/// A fake tool that prints each argument on its own line (`ARG=`), the socket, and whether
/// the token reached it unchanged (`TOKEN=same`; never its value).
fn fake_tool(dir: &Path, name: &str) {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    let script = format!(
        "#!/bin/sh\n\
         echo \"TOOL={name}\"\n\
         echo \"ARGC=$#\"\n\
         for a in \"$@\"; do echo \"ARG=$a\"; done\n\
         echo \"SOCK=${{TWENTY2ND_HOOK_SOCKET-none}}\"\n\
         case ${{TWENTY2ND_HOOK_TOKEN+x}}${{TWENTY2ND_HOOK_TOKEN-}} in\n\
           x{TOKEN}) echo TOKEN=same ;;\n\
           x*) echo TOKEN=changed ;;\n\
           *) echo TOKEN= ;;\n\
         esac\n\
         echo \"CFG=${{CLAUDE_CONFIG_DIR-none}}\"\n\
         exit 0\n"
    );
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn setup() -> Env {
    let tmp_dir = tempfile::Builder::new()
        .prefix("22nd-s9-")
        .tempdir_in("/tmp")
        .unwrap();
    let tmp = tmp_dir.path().to_path_buf();
    let layout = Layout::new(tmp.join("Application Support/it's/22nd"));
    fs::create_dir_all(&layout.root).unwrap();
    install_shims(&layout).unwrap();
    let real = tmp.join("real");
    fake_tool(&real, "claude");
    fake_tool(&real, "codex");
    let home = tmp.join("home");
    fs::create_dir_all(&home).unwrap();
    let exe = tmp.join("App Dir/22nd.app/Contents/MacOS/22nd-daemon");
    Env {
        _tmp: tmp_dir,
        tmp,
        layout,
        real,
        home,
        exe,
    }
}

impl Env {
    fn socket(&self) -> PathBuf {
        self.layout.root.join("daemon.sock")
    }

    /// The shim with a clean env: PATH, HOME, and `vars`.
    fn cmd(&self, tool: Tool, args: &[&str], vars: &[(&str, &str)]) -> Command {
        let path = format!(
            "{}:{}:/usr/bin:/bin",
            self.layout.bin_dir().display(),
            self.real.display()
        );
        let mut cmd = Command::new(self.layout.shim(tool));
        cmd.args(args)
            .env_clear()
            .env("PATH", path)
            .env("HOME", &self.home);
        for (k, v) in vars {
            cmd.env(k, v);
        }
        cmd
    }

    /// What a 22nd session with hooks on carries: the settings file, socket and token.
    fn hook_env(&self) -> Vec<(&'static str, String)> {
        vec![
            (
                "TWENTY2ND_AGENT_HOOKS",
                claude_settings_path(&self.layout).display().to_string(),
            ),
            ("TWENTY2ND_HOOK_SOCKET", self.socket().display().to_string()),
            ("TWENTY2ND_HOOK_TOKEN", TOKEN.to_owned()),
        ]
    }

    fn run_with(&self, tool: Tool, args: &[&str], vars: &[(&str, String)]) -> Out {
        let vars: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let (code, out, err) = run(self.cmd(tool, args, &vars));
        assert_eq!(code, 0, "stderr: {err}");
        assert!(
            !err.contains(TOKEN) && !out.contains(TOKEN),
            "token printed"
        );
        Out(out)
    }
}

struct Out(String);

impl Out {
    fn args(&self) -> Vec<&str> {
        self.0
            .lines()
            .filter_map(|l| l.strip_prefix("ARG="))
            .collect()
    }

    fn get(&self, key: &str) -> &str {
        self.0
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .unwrap_or_else(|| panic!("no {key}= in:\n{}", self.0))
    }
}

/// Every file under `dir` (recursively) with its bytes, mode and mtime.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>, u32, i64, i64)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let meta = fs::symlink_metadata(&d).unwrap();
        if meta.is_dir() {
            out.push((
                d.clone(),
                Vec::new(),
                meta.mode(),
                meta.mtime(),
                meta.mtime_nsec(),
            ));
            for e in fs::read_dir(&d).unwrap() {
                stack.push(e.unwrap().path());
            }
        } else {
            let bytes = fs::read(&d).unwrap_or_default();
            out.push((d, bytes, meta.mode(), meta.mtime(), meta.mtime_nsec()));
        }
    }
    out.sort();
    out
}

#[test]
fn install_writes_only_under_data_root() {
    let env = setup();
    // Canaries: the owner's own config.
    let claude = env.home.join(".claude");
    let codex = env.home.join(".codex");
    fs::create_dir_all(&claude).unwrap();
    fs::create_dir_all(&codex).unwrap();
    fs::write(claude.join("settings.json"), b"{\"hooks\":{}}\n").unwrap();
    fs::write(codex.join("config.toml"), b"notify = [\"mine\"]\n").unwrap();
    fs::write(env.home.join(".claude.json"), b"{}\n").unwrap();
    // A per-account config dir too.
    let account = env.layout.tool_dir(Tool::Claude).join("work");
    fs::create_dir_all(&account).unwrap();
    fs::write(account.join("settings.json"), b"{}\n").unwrap();
    let home_before = snapshot(&env.home);
    let accounts_before = snapshot(&env.layout.accounts_dir());
    let bin_before = snapshot(&env.layout.bin_dir());
    std::thread::sleep(Duration::from_millis(20));

    install_hooks(&env.layout, &env.exe).unwrap();

    assert_eq!(snapshot(&env.home), home_before, "owner config changed");
    assert_eq!(snapshot(&env.layout.accounts_dir()), accounts_before);
    assert_eq!(snapshot(&env.layout.bin_dir()), bin_before);
    // Everything new is under <root>/agent-hooks.
    let mut top: Vec<String> = fs::read_dir(&env.tmp)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    top.sort();
    assert_eq!(top, ["Application Support", "home", "real"]);
    let mut names: Vec<String> = fs::read_dir(&env.layout.root)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["accounts", "agent-hooks", "bin"]);
    let mut files: Vec<String> = fs::read_dir(hooks_dir(&env.layout))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(files, ["claude-settings.json", "codex-notify"]);
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode(&hooks_dir(&env.layout)), 0o755);
    assert_eq!(mode(&claude_settings_path(&env.layout)), 0o644);
    assert_eq!(mode(&codex_notify_path(&env.layout)), 0o644);

    // Idempotent: a second install rewrites nothing.
    let hooks_before = snapshot(&hooks_dir(&env.layout));
    std::thread::sleep(Duration::from_millis(20));
    install_hooks(&env.layout, &env.exe).unwrap();
    assert_eq!(snapshot(&hooks_dir(&env.layout)), hooks_before);
    assert_eq!(snapshot(&env.home), home_before);

    // Symlinks are refused, and their targets are left alone.
    let elsewhere = env.tmp.join("elsewhere.json");
    fs::write(&elsewhere, b"theirs").unwrap();
    fs::remove_file(claude_settings_path(&env.layout)).unwrap();
    std::os::unix::fs::symlink(&elsewhere, claude_settings_path(&env.layout)).unwrap();
    assert!(install_hooks(&env.layout, &env.exe).is_err());
    assert_eq!(fs::read(&elsewhere).unwrap(), b"theirs");

    let env2 = setup();
    let target = env2.tmp.join("target-dir");
    fs::create_dir_all(&target).unwrap();
    std::os::unix::fs::symlink(&target, hooks_dir(&env2.layout)).unwrap();
    assert!(install_hooks(&env2.layout, &env2.exe).is_err());
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
}

#[test]
fn settings_json_names_the_hook_exe_and_events() {
    let exe = Path::new("/Apps/It's 22nd.app/Contents/MacOS/22nd-daemon");
    let text = claude_settings_json(exe);
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    let obj = doc.as_object().unwrap();
    assert_eq!(
        obj.keys().collect::<Vec<_>>(),
        ["hooks"],
        "nothing but hooks"
    );
    let hooks = obj["hooks"].as_object().unwrap();
    let mut events: Vec<&str> = hooks.keys().map(String::as_str).collect();
    events.sort();
    assert_eq!(
        events,
        [
            "Elicitation",
            "Notification",
            "PermissionRequest",
            "PostToolUse",
            "PostToolUseFailure",
            "PreToolUse",
            "SessionEnd",
            "Stop",
            "StopFailure",
            "UserPromptSubmit",
        ]
    );
    let expected = r#"'/Apps/It'\''s 22nd.app/Contents/MacOS/22nd-daemon' hook claude"#;
    for (event, groups) in hooks {
        let groups = groups.as_array().unwrap();
        assert_eq!(groups.len(), 1, "{event}");
        let hs = groups[0]["hooks"].as_array().unwrap();
        assert_eq!(hs.len(), 1, "{event}");
        assert_eq!(hs[0]["type"], "command", "{event}");
        assert_eq!(hs[0]["command"], expected, "{event}");
        assert!(hs[0]["timeout"].as_u64().unwrap() <= 10, "{event}");
    }
    assert_eq!(hooks["PreToolUse"][0]["matcher"], "*");
    assert_eq!(hooks["PermissionRequest"][0]["matcher"], "*");
    // The command really runs the exe with `hook claude` under sh.
    let out = Command::new("/bin/sh")
        .arg("-c")
        .arg(format!("set -- {expected}; printf '%s\\n' \"$@\""))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("{}\nhook\nclaude\n", exe.display())
    );
    // Codex: a TOML array, one line.
    assert_eq!(
        codex_notify_line(Path::new("/a\"b/22nd-daemon")),
        "[\"/a\\\"b/22nd-daemon\", \"hook\", \"codex\"]\n"
    );
}

#[test]
fn hook_status_current_outdated_missing_foreign() {
    let env = setup();
    assert_eq!(hook_status(&env.layout, &env.exe), HookStatus::Missing);
    install_hooks(&env.layout, &env.exe).unwrap();
    assert_eq!(hook_status(&env.layout, &env.exe), HookStatus::Current);
    // Another hook program (an app moved or updated): ours, outdated.
    let moved = env.tmp.join("Moved/22nd-daemon");
    assert_eq!(hook_status(&env.layout, &moved), HookStatus::Outdated);
    install_hooks(&env.layout, &moved).unwrap();
    assert_eq!(hook_status(&env.layout, &moved), HookStatus::Current);
    // A mode change or a stale codex file is outdated too.
    fs::set_permissions(
        claude_settings_path(&env.layout),
        fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    assert_eq!(hook_status(&env.layout, &moved), HookStatus::Outdated);
    install_hooks(&env.layout, &moved).unwrap();
    fs::remove_file(codex_notify_path(&env.layout)).unwrap();
    assert_eq!(hook_status(&env.layout, &moved), HookStatus::Outdated);
    install_hooks(&env.layout, &moved).unwrap();
    assert_eq!(hook_status(&env.layout, &moved), HookStatus::Current);
    // Someone else's settings: foreign (install still owns the path and rewrites it).
    fs::write(
        claude_settings_path(&env.layout),
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"say hi"}]}]}}"#,
    )
    .unwrap();
    assert_eq!(hook_status(&env.layout, &moved), HookStatus::Foreign);
    fs::write(claude_settings_path(&env.layout), "not json").unwrap();
    assert_eq!(hook_status(&env.layout, &moved), HookStatus::Foreign);
    install_hooks(&env.layout, &moved).unwrap();
    assert_eq!(hook_status(&env.layout, &moved), HookStatus::Current);
    // A symlink: foreign, even to a current copy.
    let copy = env.tmp.join("copy.json");
    fs::copy(claude_settings_path(&env.layout), &copy).unwrap();
    fs::remove_file(claude_settings_path(&env.layout)).unwrap();
    std::os::unix::fs::symlink(&copy, claude_settings_path(&env.layout)).unwrap();
    assert_eq!(hook_status(&env.layout, &moved), HookStatus::Foreign);
    // A directory where the file goes: foreign.
    fs::remove_file(claude_settings_path(&env.layout)).unwrap();
    fs::create_dir(claude_settings_path(&env.layout)).unwrap();
    assert_eq!(hook_status(&env.layout, &moved), HookStatus::Foreign);
    assert!(install_hooks(&env.layout, &moved).is_err());
}

#[test]
fn shim_without_env_execs_unchanged() {
    let env = setup();
    install_hooks(&env.layout, &env.exe).unwrap();
    let args = ["-p", "a b", "--settings", "x.json", "it's"];
    for tool in Tool::ALL {
        let out = env.run_with(tool, &args, &[]);
        assert_eq!(out.args(), args, "{}", tool.name());
        assert_eq!(out.get("SOCK"), "none");
        assert_eq!(out.get("TOKEN"), "");
    }
    // The shim never sets, exports or unsets the daemon's hook variables (S7 owns them).
    for tool in Tool::ALL {
        let text = twenty2nd_accounts::shim::shim_script(&env.layout.root, tool);
        for var in ["TWENTY2ND_HOOK_SOCKET", "TWENTY2ND_HOOK_TOKEN"] {
            for bad in [
                format!("{var}="),
                format!("export {var}"),
                format!("unset {var}"),
            ] {
                assert!(!text.contains(&bad), "{}: {bad}", tool.name());
            }
            assert!(
                !text.contains(&format!(" {var} ")),
                "{}: {var}",
                tool.name()
            );
        }
    }
    // The settings path alone (no daemon socket or token, e.g. an in-process session) changes
    // nothing; a socket and token alone change no argument and pass through untouched (the
    // daemon owns them, the shim never sets or unsets them).
    let only_file = [(
        "TWENTY2ND_AGENT_HOOKS",
        claude_settings_path(&env.layout).display().to_string(),
    )];
    let out = env.run_with(Tool::Claude, &args, &only_file);
    assert_eq!(out.args(), args);
    let only_token = [
        ("TWENTY2ND_HOOK_SOCKET", env.socket().display().to_string()),
        ("TWENTY2ND_HOOK_TOKEN", TOKEN.to_owned()),
    ];
    for tool in Tool::ALL {
        let out = env.run_with(tool, &args, &only_token);
        assert_eq!(out.args(), args);
        assert_eq!(
            out.get("SOCK"),
            env.socket().display().to_string(),
            "{}",
            tool.name()
        );
        assert_eq!(out.get("TOKEN"), "same", "{}", tool.name());
    }
}

#[test]
fn shim_adds_settings_for_claude_with_env() {
    let env = setup();
    install_hooks(&env.layout, &env.exe).unwrap();
    let file = claude_settings_path(&env.layout).display().to_string();
    let out = env.run_with(Tool::Claude, &["-p", "hi there"], &env.hook_env());
    assert_eq!(out.args(), ["--settings", file.as_str(), "-p", "hi there"]);
    assert_eq!(out.get("SOCK"), env.socket().display().to_string());
    assert_eq!(out.get("TOKEN"), "same");
    // No args: a plain interactive session.
    let out = env.run_with(Tool::Claude, &[], &env.hook_env());
    assert_eq!(out.args(), ["--settings", file.as_str()]);

    // The account exec line gets the same treatment.
    fs::create_dir_all(env.layout.accounts_dir()).unwrap();
    fs::write(env.layout.selected_file(Tool::Claude), "work\n").unwrap();
    let dir = env.layout.tool_dir(Tool::Claude).join("work");
    fs::create_dir_all(&dir).unwrap();
    let out = env.run_with(Tool::Claude, &["x"], &env.hook_env());
    assert_eq!(out.get("CFG"), dir.display().to_string());
    assert_eq!(out.args(), ["--settings", file.as_str(), "x"]);
    assert_eq!(out.get("TOKEN"), "same");

    // A user `--settings` still comes later on the line (and so wins for that run).
    let out = env.run_with(Tool::Claude, &["--settings", "mine.json"], &env.hook_env());
    assert_eq!(
        out.args(),
        ["--settings", file.as_str(), "--settings", "mine.json"]
    );
}

#[test]
fn shim_ignores_hooks_path_outside_root() {
    let env = setup();
    install_hooks(&env.layout, &env.exe).unwrap();
    let real_file = claude_settings_path(&env.layout);
    let outside = env.tmp.join("evil.json");
    fs::write(&outside, b"{}").unwrap();
    let inside_link = hooks_dir(&env.layout).join("link.json");
    std::os::unix::fs::symlink(&real_file, &inside_link).unwrap();
    let other_root = env.tmp.join("other/agent-hooks/claude-settings.json");
    fs::create_dir_all(other_root.parent().unwrap()).unwrap();
    fs::write(&other_root, b"{}").unwrap();
    let candidates = [
        outside.display().to_string(),
        other_root.display().to_string(),
        inside_link.display().to_string(),
        format!(
            "{}/agent-hooks/../agent-hooks/claude-settings.json",
            env.layout.root.display()
        ),
        hooks_dir(&env.layout).display().to_string(),
        String::new(),
        "relative/agent-hooks/claude-settings.json".to_owned(),
    ];
    for c in candidates {
        let mut vars = env.hook_env();
        vars[0].1 = c.clone();
        let out = env.run_with(Tool::Claude, &["x"], &vars);
        assert_eq!(out.args(), ["x"], "{c}");
        assert_eq!(out.get("TOKEN"), "same", "{c}: token inherited untouched");
    }

    // The right path, but a symlink in place of the file, or of the directory.
    let copy = env.tmp.join("copy.json");
    fs::copy(&real_file, &copy).unwrap();
    fs::remove_file(&real_file).unwrap();
    std::os::unix::fs::symlink(&copy, &real_file).unwrap();
    let out = env.run_with(Tool::Claude, &["x"], &env.hook_env());
    assert_eq!(out.args(), ["x"], "symlinked file");
    fs::remove_file(&real_file).unwrap();
    let real_dir = env.tmp.join("real-hooks");
    fs::rename(hooks_dir(&env.layout), &real_dir).unwrap();
    install_hooks(&Layout::new(env.tmp.join("scratch")), &env.exe).unwrap();
    fs::copy(
        env.tmp.join("scratch/agent-hooks/claude-settings.json"),
        real_dir.join("claude-settings.json"),
    )
    .unwrap();
    std::os::unix::fs::symlink(&real_dir, hooks_dir(&env.layout)).unwrap();
    let out = env.run_with(Tool::Claude, &["x"], &env.hook_env());
    assert_eq!(out.args(), ["x"], "symlinked dir");
}

#[test]
fn shim_skips_listed_subcommands() {
    let env = setup();
    install_hooks(&env.layout, &env.exe).unwrap();
    for sub in CLAUDE_SKIP {
        let out = env.run_with(Tool::Claude, &[sub, "y"], &env.hook_env());
        assert_eq!(out.args(), [sub, "y"], "{sub}");
        assert_eq!(out.get("TOKEN"), "same", "{sub}");
    }
    for args in [
        &["--bg"][..],
        &["-p", "x", "--background"],
        &["--model", "m", "--bg", "do it"],
    ] {
        let out = env.run_with(Tool::Claude, args, &env.hook_env());
        assert_eq!(out.args(), args, "{args:?}");
    }
    // Only an exact first argument counts.
    let file = claude_settings_path(&env.layout).display().to_string();
    for first in ["mcpx", "explain mcp", "-p"] {
        let out = env.run_with(Tool::Claude, &[first, "mcp"], &env.hook_env());
        assert_eq!(
            out.args(),
            ["--settings", file.as_str(), first, "mcp"],
            "{first}"
        );
    }
}

#[test]
fn codex_hook_needs_opt_in() {
    let env = setup();
    install_hooks(&env.layout, &env.exe).unwrap();
    let mut vars = env.hook_env();
    // Hooks on but no opt-in: Codex runs unchanged (the token is inherited untouched).
    let out = env.run_with(Tool::Codex, &["exec", "hi"], &vars);
    assert_eq!(out.args(), ["exec", "hi"]);
    assert_eq!(out.get("TOKEN"), "same");
    for v in ["0", "", "true", "yes"] {
        let mut with = vars.clone();
        with.push(("TWENTY2ND_CODEX_HOOK", v.to_owned()));
        let out = env.run_with(Tool::Codex, &["exec", "hi"], &with);
        assert_eq!(out.args(), ["exec", "hi"], "{v:?}");
    }
    // Opted in.
    vars.push(("TWENTY2ND_CODEX_HOOK", "1".to_owned()));
    let out = env.run_with(Tool::Codex, &["exec", "hi"], &vars);
    let notify = format!("notify=[\"{}\", \"hook\", \"codex\"]", env.exe.display());
    assert_eq!(out.args(), ["-c", notify.as_str(), "exec", "hi"]);
    assert_eq!(out.get("TOKEN"), "same");
    assert_eq!(out.get("SOCK"), env.socket().display().to_string());
    // The opt-in never touches Claude's argv.
    let file = claude_settings_path(&env.layout).display().to_string();
    let out = env.run_with(Tool::Claude, &["x"], &vars);
    assert_eq!(out.args(), ["--settings", file.as_str(), "x"]);
    // Opted in but no socket or token: unchanged.
    let out = env.run_with(
        Tool::Codex,
        &["exec"],
        &[("TWENTY2ND_CODEX_HOOK", "1".to_owned())],
    );
    assert_eq!(out.args(), ["exec"]);
    // Opted in, but the notify file is a symlink: unchanged.
    let copy = env.tmp.join("notify-copy");
    fs::copy(codex_notify_path(&env.layout), &copy).unwrap();
    fs::remove_file(codex_notify_path(&env.layout)).unwrap();
    std::os::unix::fs::symlink(&copy, codex_notify_path(&env.layout)).unwrap();
    let out = env.run_with(Tool::Codex, &["exec"], &vars);
    assert_eq!(out.args(), ["exec"]);
}

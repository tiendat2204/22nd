//! Shared test helpers (Track W; reused by W2 and F2). Not every test binary uses every helper.
#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use twenty2nd_term::{CommandSpec, Session, Size};

/// Writes `<dir>/<name>`: an executable fake `claude`/`codex` that prints what it received, one
/// item per line, and exits 0. Never a real binary, never real credentials.
pub fn fake_tool(dir: &Path, name: &str) -> PathBuf {
    fs::create_dir_all(dir).expect("create fake bin dir");
    let path = dir.join(name);
    let script = format!(
        "#!/bin/sh\n\
         echo \"TOOL={name}\"\n\
         echo \"ARGC=$#\"\n\
         echo \"ARGS=$*\"\n\
         echo \"CFG=${{CLAUDE_CONFIG_DIR-none}}\"\n\
         echo \"CODEXHOME=${{CODEX_HOME-none}}\"\n\
         echo \"APIKEY=${{ANTHROPIC_API_KEY+set}}\"\n\
         exit 0\n"
    );
    fs::write(&path, script).expect("write fake tool");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod fake tool");
    path
}

/// Runs `cmd` to completion: (exit code or -1, stdout, stderr).
pub fn run(mut cmd: Command) -> (i32, String, String) {
    let out = cmd.output().expect("run command");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Variables a test shell must never inherit from the process running the tests.
const SHELL_ENV_REMOVE: &[&str] = &[
    "ZDOTDIR",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "TWENTY2ND_USER_ZDOTDIR",
    "TWENTY2ND_CLAUDE_ACCOUNT",
    "TWENTY2ND_CODEX_ACCOUNT",
    "TWENTY2ND_SHIM_DIR",
];

/// An interactive login zsh (`/bin/zsh -l`) on a 250x40 PTY with `HOME=home` plus `env`.
pub fn shell(home: &Path, env: Vec<(String, String)>) -> Session {
    let mut vars = vec![("HOME".to_owned(), home.to_string_lossy().into_owned())];
    vars.extend(env);
    let spec = CommandSpec {
        program: "/bin/zsh".into(),
        args: vec!["-l".into()],
        cwd: Some(home.to_path_buf()),
        env: vars,
        env_remove: SHELL_ENV_REMOVE.iter().map(|v| (*v).to_owned()).collect(),
    };
    Session::spawn(
        spec,
        Size {
            cols: 250,
            rows: 40,
        },
    )
    .expect("spawn zsh")
}

/// The screen as text: rows of `Cell.ch` joined by `\n`.
pub fn screen_text(s: &Session) -> String {
    let scr = s.screen();
    let cols = scr.size.cols as usize;
    scr.cells
        .chunks(cols)
        .map(|row| {
            row.iter()
                .filter(|c| !c.wide_spacer)
                .map(|c| c.ch)
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Polls the screen every 50 ms until it contains `needle` or `timeout` elapses.
pub fn wait_for(s: &Session, needle: &str, timeout: Duration) -> bool {
    let start = Instant::now();
    loop {
        if screen_text(s).contains(needle) {
            return true;
        }
        if start.elapsed() > timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

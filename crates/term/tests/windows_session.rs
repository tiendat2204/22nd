//! The ConPTY session against a real PowerShell (Windows only).
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use twenty2nd_term::kill::terminate_session;
use twenty2nd_term::shell::{encode_command, pwsh_integration_script};
use twenty2nd_term::{CommandSpec, Exit, Screen, Session, Size};

/// PowerShell can take a while to show its first prompt on a loaded runner.
const TIMEOUT: Duration = Duration::from_secs(30);

fn row_text(scr: &Screen, row: usize) -> String {
    let cols = scr.size.cols as usize;
    scr.cells[row * cols..(row + 1) * cols]
        .iter()
        .filter(|c| !c.wide_spacer)
        .map(|c| c.ch)
        .collect()
}

fn rows(s: &Session) -> Vec<String> {
    let scr = s.screen();
    (0..scr.size.rows as usize)
        .map(|r| row_text(&scr, r))
        .collect()
}

/// Polls `f` every 20 ms until it returns `Some` or [`TIMEOUT`] passes; panics with the screen.
fn wait<T>(s: &Session, what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(
            start.elapsed() < TIMEOUT,
            "timed out waiting for {what}; screen:\n{}",
            rows(s).join("\n")
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A row that starts with `prefix` (so not the echoed command line, which follows the prompt).
fn wait_row(s: &Session, prefix: &str) -> String {
    wait(s, &format!("a row starting {prefix:?}"), || {
        rows(s).into_iter().find(|r| r.starts_with(prefix))
    })
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Test-only, run before the integration script: nothing typed in a test reaches the owner's
/// PSReadLine history file. Guarded: PSReadLine may be absent (or the option unknown).
const NO_HISTORY: &str =
    "try { Set-PSReadLineOption -HistorySaveStyle SaveNothing -ErrorAction Stop } catch {}\n";

/// The default shell's program and environment, but isolated from the owner: `-NoProfile`
/// (no `$PROFILE`) and history off, then the unchanged production integration script.
/// Production still loads the profile; only these tests skip it.
fn isolated_default_shell() -> CommandSpec {
    let spec = CommandSpec::default_shell();
    assert!(
        spec.args.iter().any(|a| a == "-EncodedCommand"),
        "default shell is not PowerShell: {spec:?}"
    );
    let script = format!("{NO_HISTORY}{}", pwsh_integration_script());
    CommandSpec {
        args: vec![
            "-NoProfile".into(),
            "-NoLogo".into(),
            "-NoExit".into(),
            "-EncodedCommand".into(),
            encode_command(&script),
        ],
        ..spec
    }
}

/// The default shell (PowerShell with the integration script, no profile, no history) in
/// `cwd`, at its first integrated prompt.
fn shell_in(cwd: &Path) -> Session {
    let spec = CommandSpec {
        cwd: Some(cwd.to_path_buf()),
        ..isolated_default_shell()
    };
    let s = Session::spawn(spec, Size { cols: 80, rows: 24 }).expect("spawn");
    wait(&s, "the integrated prompt", || {
        s.shell_state().integrated.then_some(())
    });
    s
}

fn run(s: &Session, line: &str) {
    s.write(format!("{line}\r").as_bytes()).expect("write");
}

#[test]
fn pwsh_prompt_emits_osc() {
    let dir = tempfile::tempdir().expect("tempdir");
    let s = shell_in(dir.path());
    let cwd = wait(&s, "the prompt's cwd", || s.shell_state().cwd);
    assert!(
        same_dir(&PathBuf::from(&cwd), dir.path()),
        "cwd {cwd:?}, spawned in {:?}",
        dir.path()
    );
}

#[test]
fn echo_roundtrip_utf8() {
    let dir = tempfile::tempdir().expect("tempdir");
    let s = shell_in(dir.path());
    run(&s, "Write-Output 'Tiếng Việt'");
    let row = wait_row(&s, "Tiếng Việt");
    assert_eq!(row.trim_end(), "Tiếng Việt");
}

/// A native program's output, read back by PowerShell through a pipe: decoded right only when
/// the integration script set `[Console]::OutputEncoding` to UTF-8 (cmd writes the console's
/// output code page to a pipe; `Write-Output` alone never leaves UTF-16).
#[test]
fn native_exe_output_is_utf8() {
    let dir = tempfile::tempdir().expect("tempdir");
    let s = shell_in(dir.path());
    run(
        &s,
        "cmd /d /c echo Tiếng Việt | ForEach-Object { ('NA'+'T=') + $_ }",
    );
    let row = wait_row(&s, "NAT=");
    assert_eq!(row.trim_end(), "NAT=Tiếng Việt");
}

#[test]
fn resize_reaches_conpty() {
    let dir = tempfile::tempdir().expect("tempdir");
    let s = shell_in(dir.path());
    s.resize(Size {
        cols: 100,
        rows: 30,
    })
    .expect("resize");
    // The marker is built at run time, so the echoed command line never starts a row with it.
    run(
        &s,
        "Write-Output (('W'+'=') + $Host.UI.RawUI.WindowSize.Width)",
    );
    assert_eq!(wait_row(&s, "W=").trim_end(), "W=100");
}

#[test]
fn exit_code_reported() {
    let dir = tempfile::tempdir().expect("tempdir");
    let s = shell_in(dir.path());
    run(&s, "exit 7");
    let exit = wait(&s, "the exit", || s.exited());
    assert_eq!(exit, Exit { code: Some(7) });
}

/// `tasklist` lists `pid` (checked by name, never opened or signalled).
fn pid_listed(pid: u32) -> bool {
    let out = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .expect("tasklist");
    String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
}

#[test]
fn terminate_kills_child_tree() {
    let dir = tempfile::tempdir().expect("tempdir");
    let s = shell_in(dir.path());
    run(
        &s,
        "$p = Start-Process ping -ArgumentList '-n','30','127.0.0.1' -NoNewWindow -PassThru; \
         Write-Output (('PI'+'D=') + $p.Id)",
    );
    let row = wait_row(&s, "PID=");
    let pid: u32 = row["PID=".len()..]
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("no pid in {row:?}"));
    assert!(pid_listed(pid), "ping {pid} not running");
    assert!(terminate_session(&s, Duration::from_millis(500)));
    assert!(!pid_listed(pid), "ping {pid} survived the kill");
    let exit = wait(&s, "the shell's exit", || s.exited());
    assert_eq!(exit, Exit { code: Some(1) });
}

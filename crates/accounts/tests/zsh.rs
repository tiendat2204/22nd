#![cfg(unix)]
//! W2: zsh `ZDOTDIR` wrapper, driven through a PTY. Temp HOME/ZDOTDIR only; fake tools only.

mod common;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use common::{fake_tool, screen_text, shell, wait_for};
use tempfile::TempDir;
use twenty2nd_accounts::shim::install_shims;
use twenty2nd_accounts::zsh::{install_zsh, zshenv_script, SHIM_DIR_ENV, USER_ZDOTDIR_ENV};
use twenty2nd_accounts::{Layout, Tool};
use twenty2nd_term::Session;

const WAIT: Duration = Duration::from_secs(5);

struct Env {
    _tmp: TempDir,
    tmp: PathBuf,
    layout: Layout,
    home: PathBuf,
}

fn setup() -> Env {
    let tmp_dir = tempfile::Builder::new()
        .prefix("22nd-w2-")
        .tempdir_in("/tmp")
        .unwrap();
    let tmp = tmp_dir.path().to_path_buf();
    let layout = Layout::new(tmp.join("root"));
    fs::create_dir_all(&layout.root).unwrap();
    install_shims(&layout).unwrap();
    install_zsh(&layout).unwrap();
    let home = tmp.join("home");
    fs::create_dir_all(&home).unwrap();
    Env {
        _tmp: tmp_dir,
        tmp,
        layout,
        home,
    }
}

impl Env {
    fn base_env(&self, with_shim_dir: bool) -> Vec<(String, String)> {
        let bin = self.layout.bin_dir().display().to_string();
        let mut env = vec![
            (
                "ZDOTDIR".to_owned(),
                self.layout.zsh_dir().display().to_string(),
            ),
            ("PATH".to_owned(), format!("{bin}:/usr/bin:/bin")),
        ];
        if with_shim_dir {
            env.push((SHIM_DIR_ENV.to_owned(), bin));
        }
        env
    }

    fn home_file(&self, name: &str, content: &str) {
        fs::write(self.home.join(name), content).unwrap();
    }
}

fn expect(s: &Session, cmd: &str, needle: &str) {
    s.write(format!("{cmd}\r").as_bytes()).unwrap();
    assert!(
        wait_for(s, needle, WAIT),
        "{needle:?} not shown after {cmd:?}; screen:\n{}",
        screen_text(s)
    );
}

#[test]
fn rc_files_reordering_path_do_not_hide_shim() {
    let env = setup();
    fake_tool(&env.home.join("real"), "claude");
    env.home_file(".zprofile", "path=($HOME/real $path)\n");
    env.home_file(".zshrc", "path=($HOME/real $path)\n");
    fs::create_dir_all(env.layout.accounts_dir()).unwrap();
    fs::write(env.layout.selected_file(Tool::Claude), "work\n").unwrap();
    let work = env.layout.tool_dir(Tool::Claude).join("work");
    fs::create_dir_all(&work).unwrap();

    let s = shell(&env.home, env.base_env(true));
    expect(&s, "claude", &format!("CFG={}", work.display()));
    expect(
        &s,
        "print -r -- P=${path[1]}=",
        &format!("P={}=", env.layout.bin_dir().display()),
    );
}

#[test]
fn user_startup_files_still_run() {
    let env = setup();
    for (file, var) in [
        (".zshenv", "ZSHENV"),
        (".zprofile", "ZPROFILE"),
        (".zshrc", "ZSHRC"),
        (".zlogin", "ZLOGIN"),
    ] {
        env.home_file(file, &format!("export SEEN_{var}=1\n"));
    }
    let s = shell(&env.home, env.base_env(true));
    expect(
        &s,
        "print -r -- X${SEEN_ZSHENV}${SEEN_ZPROFILE}${SEEN_ZSHRC}${SEEN_ZLOGIN}X",
        "X1111X",
    );
}

#[test]
fn user_zdotdir_is_honoured() {
    let env = setup();
    let zd = env.tmp.join("zd");
    fs::create_dir_all(&zd).unwrap();
    fs::write(zd.join(".zshrc"), "export SEEN=zd\n").unwrap();
    env.home_file(".zshrc", "export SEEN=home\n");
    let mut vars = env.base_env(true);
    vars.push((USER_ZDOTDIR_ENV.to_owned(), zd.display().to_string()));
    let s = shell(&env.home, vars);
    expect(&s, "print -r -- S=${SEEN}=", "S=zd=");
    expect(
        &s,
        "print -r -- Z=${ZDOTDIR}=",
        &format!("Z={}=", zd.display()),
    );
    expect(&s, "print -r -- U=${+TWENTY2ND_USER_ZDOTDIR}=", "U=0=");
}

#[test]
fn zdotdir_unset_when_user_had_none() {
    let env = setup();
    env.home_file(".zshrc", "");
    let s = shell(&env.home, env.base_env(true));
    expect(&s, "print -r -- Z=${+ZDOTDIR}=", "Z=0=");
}

#[test]
fn no_shim_env_means_no_hook() {
    let env = setup();
    env.home_file(".zshrc", "");
    let s = shell(&env.home, env.base_env(false));
    expect(&s, "print -r -- F=${+functions[_twenty2nd_path]}=", "F=0=");
}

#[test]
fn install_zsh_writes_wrapper_once() {
    let env = setup();
    let file = env.layout.zsh_dir().join(".zshenv");
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text, zshenv_script());
    assert!(text.starts_with("# 22nd zsh wrapper v2\n"));
    use std::os::unix::fs::PermissionsExt;
    let meta = fs::metadata(&file).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o644);
    std::thread::sleep(Duration::from_millis(50));
    install_zsh(&env.layout).unwrap();
    assert_eq!(
        fs::metadata(&file).unwrap().modified().unwrap(),
        meta.modified().unwrap()
    );
}

extern "C" {
    #[link_name = "kill"]
    fn kill_raw(pid: i32, sig: i32) -> i32;
}

unsafe fn libc_kill(pid: i32) {
    let _ = kill_raw(pid, 9);
}

fn have_zsh() -> bool {
    let ok = std::path::Path::new("/bin/zsh").exists();
    if !ok {
        eprintln!("skipping: /bin/zsh missing");
    }
    ok
}

/// Raw bytes of an interactive zsh (under `script` for a PTY) fed `lines`, with the wrapper's
/// ZDOTDIR and `HOME=env.home`; the marks variable is set when `marks`.
fn run_interactive(env: &Env, marks: bool, lines: &[&str]) -> Vec<u8> {
    run_interactive_with(env, marks, &[], lines)
}

/// [`run_interactive`] plus extra environment variables. Killed after a 20 s deadline.
fn run_interactive_with(env: &Env, marks: bool, extra: &[(&str, &str)], lines: &[&str]) -> Vec<u8> {
    use std::io::{Read, Write};
    let mut cmd = std::process::Command::new("/usr/bin/script");
    cmd.args(["-q", "/dev/null", "/bin/zsh", "-i"])
        .env_clear()
        .env("HOME", &env.home)
        .env("ZDOTDIR", env.layout.zsh_dir())
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", env.layout.bin_dir().display()),
        )
        .env(SHIM_DIR_ENV, env.layout.bin_dir())
        .current_dir(&env.home)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped());
    if marks {
        cmd.env("TWENTY2ND_SHELL_MARKS", "1");
    }
    cmd.envs(extra.iter().copied());
    let mut child = cmd.spawn().unwrap();
    let pid = child.id();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        // SAFETY: plain kill(2) on our own child; a recycled pid is not a concern in 20 s.
        unsafe { libc_kill(pid as i32) };
    });
    let mut out = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        buf
    });
    let mut stdin = child.stdin.take().unwrap();
    std::thread::sleep(Duration::from_millis(800));
    for line in lines.iter().chain(&["exit"]) {
        writeln!(stdin, "{line}").unwrap();
        std::thread::sleep(Duration::from_millis(400));
    }
    drop(stdin);
    let _ = child.wait();
    reader.join().unwrap()
}

fn marks_of(bytes: &[u8]) -> Vec<twenty2nd_term::ShellMark> {
    let mut sc = twenty2nd_term::OscScanner::new();
    let mut out = Vec::new();
    sc.feed(bytes, &mut out);
    out
}

#[test]
#[cfg(target_os = "macos")]
fn zshenv_v1_behaviour_without_env() {
    if !have_zsh() {
        return;
    }
    let env = setup();
    env.home_file(".zshrc", "");
    let out = run_interactive(
        &env,
        false,
        &["print -r -- P=${path[1]}= X=${+functions[_twenty2nd_marks_precmd]}="],
    );
    assert!(
        !out.contains(&0x1b) || marks_of(&out).is_empty(),
        "marks without the variable"
    );
    let text = String::from_utf8_lossy(&out);
    assert!(
        text.contains(&format!("P={}=", env.layout.bin_dir().display())),
        "{text}"
    );
    assert!(text.contains("X=0="), "{text}");
    assert!(!text.contains("]133;") && !text.contains("]7;"), "{text:?}");
}

#[test]
#[cfg(target_os = "macos")]
fn zshenv_emits_marks_with_env() {
    if !have_zsh() {
        return;
    }
    use twenty2nd_term::{ShellMark, ShellPhase, ShellState};
    let env = setup();
    env.home_file(".zshrc", "");
    let out = run_interactive(&env, true, &["true; false"]);
    let marks = marks_of(&out);
    let mut st = ShellState::default();
    let mut after_first_prompt = None;
    for m in &marks {
        st.apply(m);
        if after_first_prompt.is_none() && st.phase == ShellPhase::Input {
            after_first_prompt = Some(st.clone());
        }
    }
    let first = after_first_prompt.expect("no prompt marks");
    assert_eq!(
        first.cwd.map(|c| fs::canonicalize(c).unwrap()),
        Some(fs::canonicalize(&env.home).unwrap())
    );
    assert!(st.integrated);
    assert!(marks.contains(&ShellMark::CommandExecuted));
    assert!(
        marks.contains(&ShellMark::CommandFinished(Some(1))),
        "{marks:?}"
    );
    // no D before the very first prompt
    assert_eq!(
        marks
            .iter()
            .position(|m| matches!(m, ShellMark::CommandFinished(_)))
            .map(|i| i > 1),
        Some(true)
    );
}

#[test]
#[cfg(target_os = "macos")]
fn osc7_percent_encodes_spaces() {
    if !have_zsh() {
        return;
    }
    let env = setup();
    env.home_file(".zshrc", "");
    let dir = env.home.join("my dir é–%");
    fs::create_dir_all(&dir).unwrap();
    let out = run_interactive_with(&env, true, &[("LANG", "en_US.UTF-8")], &["cd 'my dir é–%'"]);
    let text = String::from_utf8_lossy(&out);
    assert!(
        text.contains("my%20dir%20%C3%A9%E2%80%93%25\u{7}"),
        "{text:?}"
    );
    assert!(text.contains("\u{1b}]7;file://localhost/"), "{text:?}");
    let cwds: Vec<_> = marks_of(&out)
        .into_iter()
        .filter_map(|m| match m {
            twenty2nd_term::ShellMark::Cwd(c) => Some(c),
            _ => None,
        })
        .collect();
    let last = cwds.last().unwrap();
    assert_eq!(
        fs::canonicalize(last).unwrap(),
        fs::canonicalize(&dir).unwrap()
    );
}

#[test]
#[cfg(target_os = "macos")]
fn owners_own_133_emitter_is_not_doubled() {
    if !have_zsh() {
        return;
    }
    let env = setup();
    env.home_file(".zshrc", "PS1=$'%{\\e]133;A\\a%}> %{\\e]133;B\\a%}'\n");
    let out = run_interactive(&env, true, &["true"]);
    let text = String::from_utf8_lossy(&out);
    // the owner's PS1 emits A and B itself; ours must add nothing
    assert!(!text.contains("]133;D"), "{text:?}");
    assert_eq!(
        text.matches("]133;B").count(),
        text.matches("]133;A").count(),
        "{text:?}"
    );
    assert!(!text.contains("]7;file://"), "{text:?}");
}

#[test]
#[cfg(target_os = "macos")]
fn owners_precmd_and_theme_prompt_survive() {
    if !have_zsh() {
        return;
    }
    let env = setup();
    env.home_file(
        ".zshrc",
        "precmd() { PS1='THEME> '; print -r -- OWNERPRECMD }\npreexec() { print -r -- OWNERPREEXEC }\n",
    );
    let out = run_interactive(&env, true, &["true"]);
    let text = String::from_utf8_lossy(&out);
    assert!(
        text.contains("OWNERPRECMD") && text.contains("OWNERPREEXEC"),
        "{text:?}"
    );
    assert!(
        text.contains("THEME> \u{1b}]133;B;aid=22nd\u{7}"),
        "{text:?}"
    );
    assert!(
        text.contains("\u{1b}]133;A;aid=22nd\u{7}THEME> "),
        "{text:?}"
    );
    assert!(text.contains("]133;D;0"), "{text:?}");
}

#[test]
#[cfg(target_os = "macos")]
fn hook_theme_gets_a_and_b_on_later_prompts() {
    if !have_zsh() {
        return;
    }
    let env = setup();
    env.home_file(
        ".zshrc",
        "autoload -Uz add-zsh-hook\n_theme() { PS1='HOOK> ' }\nadd-zsh-hook precmd _theme\n",
    );
    let out = run_interactive(&env, true, &["true"]);
    let text = String::from_utf8_lossy(&out);
    assert!(
        text.contains("\u{1b}]133;A;aid=22nd\u{7}HOOK> \u{1b}]133;B;aid=22nd\u{7}"),
        "{text:?}"
    );
    // the theme hook runs after ours on the first prompt only: that prompt has no A/B, the one
    // after "true" does
    let first_c = text.find("]133;C").unwrap();
    assert!(!text[..first_c].contains("]133;A"), "{text:?}");
    assert_eq!(text.matches("]133;A;aid=22nd").count(), 1, "{text:?}");
    assert_eq!(text.matches("]133;B;aid=22nd").count(), 1, "{text:?}");
}

#[test]
#[cfg(target_os = "macos")]
fn a_133_emitter_set_in_a_hook_is_detected() {
    if !have_zsh() {
        return;
    }
    let env = setup();
    env.home_file(
        ".zshrc",
        "autoload -Uz add-zsh-hook\n_theme() { PS1=$'%{\\e]133;A\\a%}HK> %{\\e]133;B\\a%}' }\nadd-zsh-hook precmd _theme\n",
    );
    let out = run_interactive(&env, true, &["true", "true"]);
    let text = String::from_utf8_lossy(&out);
    assert!(!text.contains("]133;D"), "{text:?}");
    // the hook is added after ours, so ours ran once before it was seen: that prompt only
    assert!(text.matches("]7;file://").count() <= 1, "{text:?}");
    assert!(text.matches("]133;C").count() <= 1, "{text:?}");
    assert_eq!(
        text.matches("]133;A").count(),
        text.matches("]133;B").count()
    );
    assert!(text.matches("]133;A").count() >= 3, "{text:?}");
    // our wrapper left nothing around the owner's own marks
    assert!(!text.contains("\u{7}\u{1b}]133;A\u{7}HK"), "{text:?}");
    assert!(!text.contains("]133;B\u{7}\u{1b}]133;B"), "{text:?}");
}

#[test]
#[cfg(target_os = "macos")]
fn colour_codes_with_133_are_not_an_emitter() {
    if !have_zsh() {
        return;
    }
    let env = setup();
    env.home_file(".zshrc", "PS1=$'%{\\e[38;5;133;1m%}> %{\\e[0m%}'\n");
    let out = run_interactive(&env, true, &["true"]);
    let text = String::from_utf8_lossy(&out);
    assert!(text.contains("]133;D;0"), "{text:?}");
}

#[test]
#[cfg(target_os = "macos")]
fn warncreateglobal_users_see_no_warnings() {
    if !have_zsh() {
        return;
    }
    let env = setup();
    env.home_file(".zshrc", "setopt warncreateglobal\n");
    let out = run_interactive(&env, true, &["true", "true"]);
    let text = String::from_utf8_lossy(&out);
    assert!(!text.contains("scalar parameter"), "{text:?}");
    assert!(!text.contains("_twenty2nd"), "{text:?}");
    assert!(text.contains("]133;D;0"), "{text:?}");
}

#[test]
#[cfg(target_os = "macos")]
fn marks_variable_is_not_left_in_the_environment() {
    if !have_zsh() {
        return;
    }
    let env = setup();
    env.home_file(".zshrc", "");
    let out = run_interactive(&env, true, &["print -r -- M=${+TWENTY2ND_SHELL_MARKS}="]);
    assert!(String::from_utf8_lossy(&out).contains("M=0="));
}

#[test]
#[cfg(target_os = "macos")]
fn venv_style_ps1_prefix_keeps_the_marks_and_restores_cleanly() {
    if !have_zsh() {
        return;
    }
    let env = setup();
    env.home_file(".zshrc", "PS1='base> '\n");
    let out = run_interactive(
        &env,
        true,
        &[
            "_old=$PS1; PS1=\"(venv) $PS1\"",
            "true",
            "false",
            "PS1=$_old",
            "true",
        ],
    );
    let text = String::from_utf8_lossy(&out);
    let a = "\u{1b}]133;A;aid=22nd\u{7}";
    let b = "\u{1b}]133;B;aid=22nd\u{7}";
    // venv text sits inside our wrapper, once per prompt; no mark ever doubled
    assert!(text.contains(&format!("{a}(venv) base> {b}")), "{text:?}");
    assert!(!text.contains(&format!("{a}{a}")) && !text.contains(&format!("{b}{b}")));
    assert!(!text.contains(&format!("(venv) {a}")), "{text:?}");
    // still on: D and OSC 7 continue, with the exit codes
    assert!(text.contains("]133;D;1"), "{text:?}");
    assert!(text.matches("]133;D;0").count() >= 2, "{text:?}");
    assert!(text.matches("]7;file://").count() >= 5, "{text:?}");
    // restored PS1 is clean again
    assert!(text.contains(&format!("{a}base> {b}")), "{text:?}");
    assert_eq!(
        text.matches("]133;A").count(),
        text.matches("]133;B").count()
    );
    let marks = marks_of(&out);
    assert!(marks.contains(&twenty2nd_term::ShellMark::CommandFinished(Some(1))));
}

#[test]
#[cfg(target_os = "macos")]
fn allexport_in_zshenv_does_not_export_our_variables() {
    if !have_zsh() {
        return;
    }
    let env = setup();
    env.home_file(".zshenv", "setopt allexport\n");
    env.home_file(".zshrc", "");
    let out = run_interactive(&env, true, &["env | grep -c _twenty2nd_"]);
    let text = String::from_utf8_lossy(&out);
    assert!(text.contains("]133;C\u{7}0\r\n"), "{text:?}");
}

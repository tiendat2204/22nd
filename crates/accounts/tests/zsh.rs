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
    assert!(text.starts_with("# 22nd zsh wrapper v1\n"));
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

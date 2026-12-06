//! Test-only process environment. App and core tests reach the real `git` through the git crate
//! (`GitSource`, the diff view, worktree fixtures), and that crate's own test isolation does not
//! apply when it is built as a dependency: without this, the owner's `~/.gitconfig` (hooks,
//! signing, templates, fsmonitor) and `~/.config/git` would leak into the tests.

use std::path::{Path, PathBuf};
use std::sync::Once;

/// Point git at an empty home for the whole test process. Idempotent (runs once); call it from
/// every fixture or harness constructor that can lead to git, before it spawns anything.
///
/// Sets `GIT_CONFIG_GLOBAL` to the null device (`/dev/null`, `NUL` on Windows), `GIT_CONFIG_NOSYSTEM=1` and removes `XDG_CONFIG_HOME`.
/// `HOME` becomes a directory under `target/`, unless it was already overridden (it is under
/// the temp dir or `target/`): a test or runner that set its own fake home keeps it.
pub fn isolate_git() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let target = target_dir();
        let overridden = std::env::var_os("HOME")
            .map(PathBuf::from)
            .is_some_and(|h| {
                h.starts_with(&target)
                    || h.starts_with(std::env::temp_dir())
                    || h.starts_with("/tmp")
            });
        if !overridden {
            let home = target.join("22nd-app-test-home");
            std::fs::create_dir_all(&home).expect("create the test home");
            std::env::set_var("HOME", &home);
        }
        std::env::set_var("GIT_CONFIG_GLOBAL", null_device());
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
        std::env::remove_var("XDG_CONFIG_HOME");
    });
}

/// Where test fixtures live: `/tmp` on macOS (short paths, as before); Windows has no `/tmp`,
/// so its temp dir.
pub fn tmp_root() -> PathBuf {
    if cfg!(windows) {
        std::env::temp_dir()
    } else {
        PathBuf::from("/tmp")
    }
}

/// A fresh temp dir under [`tmp_root`], removed on drop.
pub fn tempdir() -> tempfile::TempDir {
    tempfile::tempdir_in(tmp_root()).expect("temp dir")
}

/// The null device (as `twenty2nd_git::program::null_device`; core does not depend on git).
fn null_device() -> &'static str {
    if cfg!(windows) {
        "NUL"
    } else {
        "/dev/null"
    }
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"))
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    #[test]
    fn the_owners_global_git_config_is_out_of_reach() {
        super::isolate_git();
        let out = Command::new("git")
            .args(["config", "--global", "--list"])
            .output()
            .expect("git");
        assert!(
            out.stdout.is_empty(),
            "global config leaked: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(std::env::var_os("XDG_CONFIG_HOME").is_none());
        assert_eq!(std::env::var("GIT_CONFIG_NOSYSTEM").as_deref(), Ok("1"));
    }
}

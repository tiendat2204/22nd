//! Where `22nd-daemon` lives relative to the running app binary.

use std::io;
use std::path::{Path, PathBuf};

use twenty2nd_os::Platform;

/// The daemon binary's file name on `p`.
pub fn daemon_name(p: Platform) -> &'static str {
    match p {
        Platform::Mac => "22nd-daemon",
        Platform::Windows => "22nd-daemon.exe",
    }
}

/// `22nd-daemon` next to `current_exe`, after resolving symlinks. Inside `22nd.app` that is
/// `Contents/MacOS/22nd-daemon` (the app binary is `Contents/MacOS/22nd`); in a dev build it
/// is `target/{debug,release}/22nd-daemon` (`22nd-daemon.exe` on Windows). Resolving first
/// means a symlink to the app binary (e.g. in `~/bin`) still finds the daemon of the bundle it
/// points into.
#[cfg_attr(
    windows,
    allow(dead_code, reason = "the daemon arrives on Windows in W2")
)]
pub fn daemon_exe(current_exe: &Path) -> io::Result<PathBuf> {
    Ok(std::fs::canonicalize(current_exe)?.with_file_name(daemon_name(Platform::CURRENT)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_bundle(root: &Path) -> PathBuf {
        let macos = root.join("22nd.app/Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::write(macos.join("22nd"), b"app").unwrap();
        std::fs::write(macos.join("22nd-daemon"), b"daemon").unwrap();
        macos
    }

    #[test]
    fn daemon_exe_is_sibling() {
        let dir = tempfile::tempdir().unwrap();
        let macos = fake_bundle(dir.path());
        let got = daemon_exe(&macos.join("22nd")).unwrap();
        assert_eq!(
            got,
            std::fs::canonicalize(&macos).unwrap().join("22nd-daemon")
        );
    }

    #[test]
    fn daemon_exe_name_per_platform() {
        assert_eq!(daemon_name(Platform::Mac), "22nd-daemon");
        assert_eq!(daemon_name(Platform::Windows), "22nd-daemon.exe");
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("22nd");
        std::fs::write(&app, b"app").unwrap();
        assert_eq!(
            daemon_exe(&app).unwrap().file_name().unwrap(),
            daemon_name(Platform::CURRENT)
        );
    }

    #[cfg(unix)]
    #[test]
    fn daemon_exe_resolves_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let macos = fake_bundle(dir.path());
        let outside = dir.path().join("bin");
        std::fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(macos.join("22nd"), outside.join("22nd")).unwrap();
        let got = daemon_exe(&outside.join("22nd")).unwrap();
        assert_eq!(
            got,
            std::fs::canonicalize(&macos).unwrap().join("22nd-daemon")
        );
        assert!(got.exists());
    }

    #[test]
    fn daemon_exe_missing_app_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(daemon_exe(&dir.path().join("nope")).is_err());
    }
}

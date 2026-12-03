//! Where `22nd-daemon` lives relative to the running app binary.

use std::io;
use std::path::{Path, PathBuf};

/// `22nd-daemon` next to `current_exe`, after resolving symlinks. Inside `22nd.app` that is
/// `Contents/MacOS/22nd-daemon` (the app binary is `Contents/MacOS/22nd`); in a dev build it
/// is `target/{debug,release}/22nd-daemon`. Resolving first means a symlink to the app binary
/// (e.g. in `~/bin`) still finds the daemon of the bundle it points into.
pub fn daemon_exe(current_exe: &Path) -> io::Result<PathBuf> {
    Ok(std::fs::canonicalize(current_exe)?.with_file_name("22nd-daemon"))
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

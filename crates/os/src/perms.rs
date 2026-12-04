//! File permission helpers (owner: task O2).
//!
//! Unix: real mode bits. Windows: documented stand-ins (plain create / no-op). On Windows these
//! functions apply NO protection at all; privacy relies on the per-user %APPDATA% ACL being
//! inherited by everything under it. Real DACLs come in W2.

use std::fs::OpenOptions;
use std::io;
use std::path::Path;

/// Create `dir` (and parents). Unix: every newly created component gets 0700; pre-existing
/// components keep their mode. Windows: plain `create_dir_all`, no protection applied (relies on
/// the per-user %APPDATA% ACL; DACLs come in W2).
pub fn create_private_dir_all(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)
    }
}

/// Create one private dir (Unix mode 0700; Windows default, no protection applied beyond the
/// inherited per-user %APPDATA% ACL). Errors as `DirBuilder::create`.
pub fn create_private_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::DirBuilder::new().create(dir)
    }
}

/// `OpenOptions` with Unix mode `mode` (0600 for secrets). The mode applies only when the file is
/// created; an existing file is untouched (use [`set_mode`] to tighten it). Use `create_new` for
/// secrets so an existing file or symlink is never opened. Windows: unchanged options, no
/// protection applied.
pub fn private_open_options(mode: u32) -> OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut o = OpenOptions::new();
        o.mode(mode);
        o
    }
    #[cfg(not(unix))]
    {
        let _ = mode;
        OpenOptions::new()
    }
}

/// Set Unix permission bits; follows symlinks (chmod semantics). Windows: no-op returning Ok,
/// which does NOT mean the mode was enforced.
pub fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Ok(())
    }
}

/// Unix `st_mode` (includes file-type bits; mask with `0o777` for permissions), `None` on Windows.
pub fn mode_of(meta: &std::fs::Metadata) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(meta.permissions().mode())
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> tempfile_dir::Dir {
        tempfile_dir::Dir::new()
    }

    mod tempfile_dir {
        use std::path::{Path, PathBuf};
        pub struct Dir(PathBuf);
        impl Dir {
            pub fn new() -> Self {
                use std::sync::atomic::{AtomicU32, Ordering};
                static N: AtomicU32 = AtomicU32::new(0);
                let p = std::env::temp_dir().join(format!(
                    "t22-perms-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, Ordering::Relaxed)
                ));
                std::fs::create_dir_all(&p).unwrap();
                Dir(p)
            }
            pub fn path(&self) -> &Path {
                &self.0
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn private_dir_is_0700() {
        let t = tmp();
        let d = t.path().join("p");
        create_private_dir(&d).unwrap();
        assert_eq!(
            mode_of(&std::fs::metadata(&d).unwrap()).unwrap() & 0o777,
            0o700
        );
    }

    #[cfg(unix)]
    #[test]
    fn private_dir_all_sets_new_components_only() {
        use std::os::unix::fs::PermissionsExt;
        let t = tmp();
        let parent = t.path().join("a");
        std::fs::create_dir(&parent).unwrap();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let leaf = parent.join("mid").join("b");
        create_private_dir_all(&leaf).unwrap();
        assert_eq!(
            mode_of(&std::fs::metadata(parent.join("mid")).unwrap()).unwrap() & 0o777,
            0o700
        );
        assert_eq!(
            mode_of(&std::fs::metadata(&parent).unwrap()).unwrap() & 0o777,
            0o755
        );
        assert_eq!(
            mode_of(&std::fs::metadata(&leaf).unwrap()).unwrap() & 0o777,
            0o700
        );
    }

    #[cfg(unix)]
    #[test]
    fn private_file_is_0600() {
        let t = tmp();
        let f = t.path().join("s");
        private_open_options(0o600)
            .write(true)
            .create_new(true)
            .open(&f)
            .unwrap();
        assert_eq!(
            mode_of(&std::fs::metadata(&f).unwrap()).unwrap() & 0o777,
            0o600
        );
    }

    #[cfg(unix)]
    #[test]
    fn set_mode_roundtrip() {
        let t = tmp();
        let f = t.path().join("m");
        std::fs::write(&f, b"x").unwrap();
        set_mode(&f, 0o640).unwrap();
        assert_eq!(
            mode_of(&std::fs::metadata(&f).unwrap()).unwrap() & 0o777,
            0o640
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_stand_ins() {
        let t = tmp();
        let f = t.path().join("m");
        std::fs::write(&f, b"x").unwrap();
        set_mode(&f, 0o600).unwrap();
        assert_eq!(mode_of(&std::fs::metadata(&f).unwrap()), None);
    }

    #[test]
    fn private_dir_create_twice_is_already_exists() {
        let t = tmp();
        let d = t.path().join("p");
        create_private_dir(&d).unwrap();
        let e = create_private_dir(&d).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
    }
}

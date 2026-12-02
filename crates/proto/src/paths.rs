//! Locations under the app data root.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

/// Longest Unix socket path macOS accepts (`sun_path` is 104 bytes including the NUL).
pub const MAX_SOCKET_PATH: usize = 103;

/// The app data root (`$HOME/Library/Application Support/22nd`, or `$TWENTY2ND_HOME`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    /// `$TWENTY2ND_HOME` when set and non-empty, else `$HOME/Library/Application Support/22nd`.
    pub fn from_env() -> Paths {
        if let Some(root) = std::env::var_os("TWENTY2ND_HOME").filter(|v| !v.is_empty()) {
            return Paths { root: root.into() };
        }
        let home: PathBuf = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(Into::into)
            .unwrap_or_else(|| "/".into());
        Paths {
            root: home.join("Library/Application Support/22nd"),
        }
    }

    pub fn socket(&self) -> PathBuf {
        self.root.join("daemon.sock")
    }

    pub fn lock(&self) -> PathBuf {
        self.root.join("daemon.lock")
    }

    pub fn daemon_log(&self) -> PathBuf {
        self.root.join("daemon.log")
    }

    pub fn repos(&self) -> PathBuf {
        self.root.join("repos.json")
    }

    pub fn layout(&self) -> PathBuf {
        self.root.join("layout.json")
    }

    /// Create the root (and parents) and set it to mode 0700.
    pub fn ensure(&self) -> io::Result<()> {
        std::fs::create_dir_all(&self.root)?;
        std::fs::set_permissions(&self.root, std::fs::Permissions::from_mode(0o700))
    }
}

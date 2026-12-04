//! Locations under the app data root.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

use twenty2nd_os::{perms, winpath, Platform};

/// Longest Unix socket path macOS accepts (`sun_path` is 104 bytes including the NUL).
pub const MAX_SOCKET_PATH: usize = 103;

/// The app data root (see [`data_root_for`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub root: PathBuf,
}

/// The data root: `$TWENTY2ND_HOME` when set and non-empty; else Mac `$HOME/Library/Application
/// Support/22nd`, Windows `%APPDATA%\22nd` (joined with `\`). Errors (never guesses) when the
/// platform's variable is missing: guessing a system path would put private state somewhere
/// shared. Pure: `env` is the only input.
pub fn data_root_for(p: Platform, env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<PathBuf> {
    let get = |k: &str| env(k).filter(|v| !v.is_empty());
    if let Some(root) = get("TWENTY2ND_HOME") {
        return Ok(root.into());
    }
    let missing = |what: &str| io::Error::new(io::ErrorKind::NotFound, what.to_string());
    match p {
        Platform::Mac => {
            let home = PathBuf::from(
                get("HOME").ok_or_else(|| missing("neither TWENTY2ND_HOME nor HOME is set"))?,
            );
            Ok(home.join("Library/Application Support/22nd"))
        }
        Platform::Windows => {
            let appdata = get("APPDATA")
                .ok_or_else(|| missing("neither TWENTY2ND_HOME nor APPDATA is set"))?;
            // Non-UTF-8 is not representable as a `winpath` string; the lossy form would name
            // a different directory, so refuse instead.
            let appdata = appdata.into_string().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "APPDATA is not valid Unicode")
            })?;
            Ok(PathBuf::from(winpath::join(&appdata, "22nd")))
        }
    }
}

impl Paths {
    /// [`data_root_for`] the current platform and process environment.
    pub fn from_env() -> io::Result<Paths> {
        data_root_for(Platform::CURRENT, &|k| std::env::var_os(k)).map(|root| Paths { root })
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

    /// Create the root (and parents) as a private directory; on Unix an existing looser root is
    /// tightened to 0700.
    pub fn ensure(&self) -> io::Result<()> {
        perms::create_private_dir_all(&self.root)?;
        perms::set_mode(&self.root, 0o700)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| m.get(k).map(OsString::from)
    }

    fn root(p: Platform, pairs: &[(&str, &str)]) -> io::Result<String> {
        data_root_for(p, &env(pairs)).map(|r| r.to_string_lossy().into_owned())
    }

    #[test]
    fn override_wins_on_both_platforms() {
        let e = [
            ("TWENTY2ND_HOME", "/x/y"),
            ("HOME", "/h"),
            ("APPDATA", "C:\\A"),
        ];
        assert_eq!(root(Platform::Mac, &e).unwrap(), "/x/y");
        assert_eq!(root(Platform::Windows, &e).unwrap(), "/x/y");
    }

    #[test]
    fn empty_override_ignored() {
        let e = [("TWENTY2ND_HOME", ""), ("HOME", "/h"), ("APPDATA", "C:\\A")];
        assert_eq!(
            root(Platform::Mac, &e).unwrap(),
            "/h/Library/Application Support/22nd"
        );
        assert_eq!(root(Platform::Windows, &e).unwrap(), "C:\\A\\22nd");
    }

    #[test]
    fn mac_root_unchanged() {
        assert_eq!(
            root(Platform::Mac, &[("HOME", "/Users/u")]).unwrap(),
            "/Users/u/Library/Application Support/22nd"
        );
        assert!(root(Platform::Mac, &[]).is_err());
        assert!(root(Platform::Mac, &[("HOME", "")]).is_err());
    }

    #[test]
    fn windows_root_under_appdata() {
        let e = [("APPDATA", "C:\\Users\\u\\AppData\\Roaming")];
        assert_eq!(
            root(Platform::Windows, &e).unwrap(),
            "C:\\Users\\u\\AppData\\Roaming\\22nd"
        );
        let e = [("APPDATA", "C:\\Users\\u\\AppData\\Roaming\\")];
        assert_eq!(
            root(Platform::Windows, &e).unwrap(),
            "C:\\Users\\u\\AppData\\Roaming\\22nd"
        );
    }

    #[test]
    fn windows_without_appdata_errors() {
        let e = [("HOME", "/h"), ("USERPROFILE", "C:\\Users\\u")];
        assert!(root(Platform::Windows, &e).is_err());
        assert!(root(Platform::Windows, &[("APPDATA", "")]).is_err());
    }
}

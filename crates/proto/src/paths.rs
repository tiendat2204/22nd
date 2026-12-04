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
/// platform's variable is missing, so private state never lands somewhere shared. Pure: `env` is
/// the only input.
///
/// A `TWENTY2ND_HOME` that is not absolute on the target platform (`Path::is_absolute` on Mac,
/// `winpath::is_rooted` on Windows) is an `InvalidInput` error, as is a relative `%APPDATA%`: a
/// data root resolved against the CWD is never wanted. On Windows both variables must also be
/// valid Unicode (`InvalidData` otherwise; a lossy form would name a different directory). Mac
/// uses the `OsString` bytes as-is; a relative `HOME` is not checked there (unchanged behavior).
pub fn data_root_for(p: Platform, env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<PathBuf> {
    let get = |k: &str| env(k).filter(|v| !v.is_empty());
    let invalid = |kind, msg: String| io::Error::new(kind, msg);
    let windows_str = |k: &str, v: OsString| {
        v.into_string().map_err(|_| {
            invalid(
                io::ErrorKind::InvalidData,
                format!("{k} is not valid Unicode"),
            )
        })
    };
    if let Some(root) = get("TWENTY2ND_HOME") {
        return match p {
            Platform::Mac => {
                // macOS rules on every host (testable from Windows): absolute = starts with '/'.
                let root = PathBuf::from(root);
                if root.as_os_str().to_string_lossy().starts_with('/') {
                    Ok(root)
                } else {
                    Err(invalid(
                        io::ErrorKind::InvalidInput,
                        format!("TWENTY2ND_HOME must be an absolute path, got {root:?}"),
                    ))
                }
            }
            Platform::Windows => {
                let root = windows_str("TWENTY2ND_HOME", root)?;
                if winpath::is_rooted(&root) {
                    Ok(PathBuf::from(root))
                } else {
                    Err(invalid(
                        io::ErrorKind::InvalidInput,
                        format!("TWENTY2ND_HOME must be an absolute path, got {root:?}"),
                    ))
                }
            }
        };
    }
    match p {
        Platform::Mac => {
            let mut home = get("HOME").ok_or_else(|| {
                invalid(
                    io::ErrorKind::NotFound,
                    "neither TWENTY2ND_HOME nor HOME is set".into(),
                )
            })?;
            // macOS separators on every host (the rules are testable from Windows too);
            // byte-identical to `Path::join` on macOS.
            if !home.to_string_lossy().ends_with('/') {
                home.push("/");
            }
            home.push("Library/Application Support/22nd");
            Ok(PathBuf::from(home))
        }
        Platform::Windows => {
            let appdata = get("APPDATA").ok_or_else(|| {
                invalid(
                    io::ErrorKind::NotFound,
                    "neither TWENTY2ND_HOME nor APPDATA is set (or both are empty)".into(),
                )
            })?;
            let appdata = windows_str("APPDATA", appdata)?;
            if !winpath::is_rooted(&appdata) {
                return Err(invalid(
                    io::ErrorKind::InvalidInput,
                    format!("APPDATA must be an absolute path, got {appdata:?}"),
                ));
            }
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
        let e = |h: &'static str| [("TWENTY2ND_HOME", h), ("HOME", "/h"), ("APPDATA", "C:\\A")];
        assert_eq!(root(Platform::Mac, &e("/x/y")).unwrap(), "/x/y");
        assert_eq!(root(Platform::Windows, &e("D:\\x\\y")).unwrap(), "D:\\x\\y");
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

    #[test]
    fn windows_relative_appdata_errors() {
        for bad in ["foo", "C:foo", "\\x", ".\\x"] {
            let e = root(Platform::Windows, &[("APPDATA", bad)]).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{bad}");
            assert!(e.to_string().contains("APPDATA"), "{bad}: {e}");
        }
    }

    #[test]
    fn windows_unc_and_verbatim_appdata_accepted() {
        assert_eq!(
            root(Platform::Windows, &[("APPDATA", "\\\\server\\share")]).unwrap(),
            "\\\\server\\share\\22nd"
        );
        assert_eq!(
            root(Platform::Windows, &[("APPDATA", "\\\\?\\C:\\x")]).unwrap(),
            "\\\\?\\C:\\x\\22nd"
        );
    }

    #[test]
    fn relative_override_errors_on_both_platforms() {
        let e = [
            ("TWENTY2ND_HOME", "rel/dir"),
            ("HOME", "/h"),
            ("APPDATA", "C:\\A"),
        ];
        for p in [Platform::Mac, Platform::Windows] {
            let err = root(p, &e).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{p:?}");
            assert!(err.to_string().contains("TWENTY2ND_HOME"), "{err}");
        }
        // Rooted per platform: a Windows path is not a Mac absolute path and vice versa.
        assert!(root(Platform::Windows, &[("TWENTY2ND_HOME", "C:\\d")]).is_ok());
        assert!(root(Platform::Mac, &[("TWENTY2ND_HOME", "C:\\d")]).is_err());
        assert!(root(Platform::Windows, &[("TWENTY2ND_HOME", "/d")]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn windows_non_unicode_variables_error_mac_keeps_them() {
        use std::os::unix::ffi::OsStringExt;
        let bad = OsString::from_vec(vec![b'/', 0xff, b'x']);
        for var in ["APPDATA", "TWENTY2ND_HOME"] {
            let b = bad.clone();
            let f = move |k: &str| (k == var).then(|| b.clone());
            let e = data_root_for(Platform::Windows, &f).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{var}");
        }
        let b = bad.clone();
        let f = move |k: &str| (k == "TWENTY2ND_HOME").then(|| b.clone());
        assert_eq!(
            data_root_for(Platform::Mac, &f).unwrap(),
            PathBuf::from(bad)
        );
    }
}

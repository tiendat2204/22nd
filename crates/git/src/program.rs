//! Which git to run, and the platform's null device.

use std::ffi::OsStr;

use twenty2nd_client::workspace::WorkspaceError;
use twenty2nd_os::which::{env_get, which_windows, FileProbe};

/// Pure: absolute `git.exe` from rooted PATH entries (relative entries, so the current
/// directory, never win). Only `.exe`: `git.cmd` shims and `.bat` files are not git.
pub fn resolve_git_windows(env: &[(String, String)], probe: &dyn FileProbe) -> Option<String> {
    let path = env_get(env, "PATH")?;
    which_windows("git", path, Some(".exe"), Some(&[".exe"]), probe)
}

/// `Command::metadata` backed probe: regular files only.
#[cfg(any(windows, test))]
struct FsProbe;

#[cfg(any(windows, test))]
impl FileProbe for FsProbe {
    fn file_len(&self, path: &str) -> Option<u64> {
        std::fs::metadata(path)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len())
    }
}

/// What `Command::new` gets: Unix `git` (unchanged); Windows the resolved `git.exe`, cached at
/// first use. Unresolved is an error, never a PATH search that could pick up the current
/// directory.
pub fn git_program() -> Result<&'static OsStr, WorkspaceError> {
    #[cfg(windows)]
    {
        static GIT: std::sync::OnceLock<Result<String, WorkspaceError>> =
            std::sync::OnceLock::new();
        let found = GIT.get_or_init(|| {
            // var_os: `std::env::vars()` panics on a non-Unicode variable.
            let env: Vec<(String, String)> = ["PATH"]
                .iter()
                .filter_map(|k| {
                    std::env::var_os(k).map(|v| (k.to_string(), v.to_string_lossy().into_owned()))
                })
                .collect();
            resolve_git_windows(&env, &FsProbe).ok_or_else(|| WorkspaceError::Git {
                command: "git".into(),
                stderr: "git.exe not found on PATH".into(),
            })
        });
        match found {
            Ok(p) => Ok(OsStr::new(p.as_str())),
            Err(e) => Err(e.clone()),
        }
    }
    #[cfg(not(windows))]
    {
        Ok(OsStr::new("git"))
    }
}

/// `NUL` on Windows, `/dev/null` elsewhere.
pub fn null_device() -> &'static str {
    if cfg!(windows) {
        "NUL"
    } else {
        "/dev/null"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct MapProbe(HashMap<String, u64>);

    impl MapProbe {
        fn new(items: &[(&str, u64)]) -> Self {
            Self(
                items
                    .iter()
                    .map(|(p, l)| (p.to_ascii_lowercase(), *l))
                    .collect(),
            )
        }
    }

    impl FileProbe for MapProbe {
        fn file_len(&self, path: &str) -> Option<u64> {
            self.0.get(&path.to_ascii_lowercase()).copied()
        }
    }

    fn env(path: &str) -> Vec<(String, String)> {
        vec![("Path".into(), path.into())]
    }

    #[test]
    fn resolves_git_exe_not_cmd() {
        let probe = MapProbe::new(&[
            ("C:\\a\\git.cmd", 10),
            ("C:\\a\\git.bat", 10),
            ("C:\\b\\git.exe", 10),
        ]);
        assert_eq!(
            resolve_git_windows(&env("C:\\a;C:\\b"), &probe).as_deref(),
            Some("C:\\b\\git.exe")
        );
    }

    #[test]
    fn ignores_relative_path_entries() {
        let probe = MapProbe::new(&[(".\\git.exe", 10), ("git.exe", 10), ("C:\\b\\git.exe", 10)]);
        assert_eq!(
            resolve_git_windows(&env(".;;C:\\b"), &probe).as_deref(),
            Some("C:\\b\\git.exe")
        );
        assert_eq!(resolve_git_windows(&env(".;bin"), &probe), None);
    }

    #[test]
    fn missing_git_is_none() {
        let probe = MapProbe::new(&[("C:\\a\\git.cmd", 10)]);
        assert_eq!(resolve_git_windows(&env("C:\\a"), &probe), None);
        assert_eq!(resolve_git_windows(&[], &probe), None);
    }

    #[test]
    fn null_device_per_platform() {
        assert_eq!(
            null_device(),
            if cfg!(windows) { "NUL" } else { "/dev/null" }
        );
    }

    #[test]
    fn fs_probe_sees_files_not_dirs() {
        let d = std::env::temp_dir();
        assert_eq!(FsProbe.file_len(d.to_str().unwrap()), None);
    }
}

//! Executable lookup on PATH/PATHEXT. Pure: file existence goes through [`FileProbe`].

use crate::winpath;

/// Answers whether a path is a regular file and how big it is.
pub trait FileProbe {
    /// `None` = no such regular file.
    fn file_len(&self, path: &str) -> Option<u64>;
}

pub const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

const STORE_ALIAS_DIR: &str = "\\microsoft\\windowsapps\\";

/// Case-insensitive env lookup (`Path` vs `PATH`), as Windows env blocks are.
pub fn env_get<'a>(env: &'a [(String, String)], key: &str) -> Option<&'a str> {
    env.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

fn norm_ext(e: &str) -> String {
    let e = e.trim();
    if e.starts_with('.') {
        e.to_string()
    } else {
        format!(".{e}")
    }
}

/// First `<dir>\<name><ext>` over rooted `path` entries (relative entries ignored), with exts
/// from `pathext` (or `name` as is when it already ends in one of them). Zero-byte files under
/// `\Microsoft\WindowsApps\` (Store App Execution Alias stubs) are skipped.
pub fn which_windows(
    name: &str,
    path: &str,
    pathext: Option<&str>,
    only_exts: Option<&[&str]>,
    probe: &dyn FileProbe,
) -> Option<String> {
    if name.is_empty() || name.contains(['\\', '/', ':']) {
        return None;
    }
    let pathext = pathext.filter(|p| !p.trim().is_empty());
    let only: Option<Vec<String>> =
        only_exts.map(|o| o.iter().map(|e| norm_ext(e).to_ascii_lowercase()).collect());
    let exts: Vec<String> = pathext
        .unwrap_or(DEFAULT_PATHEXT)
        .split(';')
        .filter(|e| !e.trim().is_empty())
        .map(norm_ext)
        .filter(|e| {
            only.as_ref()
                .is_none_or(|o| o.contains(&e.to_ascii_lowercase()))
        })
        .collect();
    let lname = name.to_ascii_lowercase();
    let has_ext = exts
        .iter()
        .any(|e| lname.ends_with(&e.to_ascii_lowercase()));
    let candidates: Vec<String> = if has_ext {
        vec![name.to_string()]
    } else {
        exts.iter().map(|e| format!("{name}{e}")).collect()
    };

    for dir in path.split(';') {
        let dir = dir.trim().trim_matches('"');
        if dir.is_empty() || !winpath::is_rooted(dir) {
            continue;
        }
        for cand in &candidates {
            let full = winpath::join(dir, cand);
            let Some(len) = probe.file_len(&full) else {
                continue;
            };
            let canon = full.replace('/', "\\").to_ascii_lowercase();
            if len == 0 && canon.contains(STORE_ALIAS_DIR) {
                continue;
            }
            return Some(full);
        }
    }
    None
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

    /// Says every path is a 5-byte file, so only the relative-entry skip can keep a leaked
    /// `.\git.EXE` (or similar) from being returned.
    struct AnyProbe;

    impl FileProbe for AnyProbe {
        fn file_len(&self, _path: &str) -> Option<u64> {
            Some(5)
        }
    }

    /// Answers None for everything: models a probe that rejects directories.
    struct NoneProbe;

    impl FileProbe for NoneProbe {
        fn file_len(&self, _path: &str) -> Option<u64> {
            None
        }
    }

    #[test]
    fn which_ignores_relative_entries() {
        for path in [
            ".",
            "",
            ";;",
            "C:foo",
            "\\x",
            "..\\bin",
            ".;;C:foo;\\x;..\\bin;bin",
        ] {
            assert_eq!(
                which_windows("git", path, None, None, &AnyProbe),
                None,
                "{path}"
            );
        }
        assert_eq!(
            which_windows("git", ".;C:\\Git\\cmd", None, None, &AnyProbe).as_deref(),
            Some("C:\\Git\\cmd\\git.COM")
        );
        let p = MapProbe::new(&[("C:\\Git\\cmd\\git.exe", 5)]);
        assert_eq!(
            which_windows("git", ".;C:\\Git\\cmd", None, None, &p).as_deref(),
            Some("C:\\Git\\cmd\\git.EXE")
        );
    }

    #[test]
    fn which_rejects_bad_names() {
        for name in ["", "..\\evil", "sub\\x", "sub/x", "D:x", "D:\\x"] {
            assert_eq!(
                which_windows(name, "C:\\d", None, None, &AnyProbe),
                None,
                "{name}"
            );
        }
    }

    #[test]
    fn which_empty_pathext_means_default_and_odd_casing_works() {
        let p = MapProbe::new(&[("C:\\d\\x.exe", 1), ("C:\\d\\y.bat", 1)]);
        assert_eq!(
            which_windows("x", "C:\\d", Some(""), None, &p).as_deref(),
            Some("C:\\d\\x.EXE")
        );
        assert_eq!(
            which_windows("x", "C:\\d", Some(" ;exe;; .Bat "), None, &p).as_deref(),
            Some("C:\\d\\x.exe")
        );
        assert_eq!(
            which_windows("y.BAT", "C:\\d", Some(" ;exe;; .Bat "), None, &p).as_deref(),
            Some("C:\\d\\y.BAT")
        );
    }

    #[test]
    fn which_directory_probe_yields_none() {
        // The real probe must use `metadata().is_file()` so directories report None.
        assert_eq!(which_windows("git", "C:\\d", None, None, &NoneProbe), None);
    }

    #[test]
    fn which_honours_pathext_order() {
        let p = MapProbe::new(&[("C:\\d\\x.exe", 1), ("C:\\d\\x.cmd", 1)]);
        assert_eq!(
            which_windows("x", "C:\\d", Some(".CMD;.EXE"), None, &p).as_deref(),
            Some("C:\\d\\x.CMD")
        );
        assert_eq!(
            which_windows("x", "C:\\d", None, None, &p).as_deref(),
            Some("C:\\d\\x.EXE")
        );
    }

    #[test]
    fn which_only_exts_exe_for_git() {
        let p = MapProbe::new(&[("C:\\a\\git.cmd", 1), ("C:\\b\\git.exe", 1)]);
        assert_eq!(
            which_windows("git", "C:\\a;C:\\b", None, Some(&[".exe"]), &p).as_deref(),
            Some("C:\\b\\git.EXE")
        );
        assert_eq!(
            which_windows("git", "C:\\a;C:\\b", None, None, &p).as_deref(),
            Some("C:\\a\\git.CMD")
        );
    }

    #[test]
    fn which_skips_store_alias_stub() {
        let stub = "C:\\Users\\u\\AppData\\Local\\Microsoft\\WindowsApps\\pwsh.exe";
        let p = MapProbe::new(&[(stub, 0), ("C:\\Program Files\\PowerShell\\7\\pwsh.exe", 9)]);
        let path =
            "C:\\Users\\u\\AppData\\Local\\Microsoft\\WindowsApps;C:\\Program Files\\PowerShell\\7";
        assert_eq!(
            which_windows("pwsh", path, None, None, &p).as_deref(),
            Some("C:\\Program Files\\PowerShell\\7\\pwsh.EXE")
        );
        // A non-empty file in that directory is a real binary.
        let p = MapProbe::new(&[(stub, 3)]);
        assert_eq!(
            which_windows("pwsh", path, None, None, &p).as_deref(),
            Some(stub.replace("pwsh.exe", "pwsh.EXE").as_str())
        );
    }

    #[test]
    fn which_name_with_extension() {
        let p = MapProbe::new(&[("C:\\d\\tool.exe", 1), ("C:\\d\\tool.exe.exe", 1)]);
        assert_eq!(
            which_windows("tool.EXE", "C:\\d", None, None, &p).as_deref(),
            Some("C:\\d\\tool.EXE")
        );
        assert_eq!(which_windows("nope", "C:\\d", None, None, &p), None);
    }

    #[test]
    fn env_get_is_case_insensitive() {
        let env = vec![("Path".to_string(), "C:\\x".to_string())];
        assert_eq!(env_get(&env, "PATH"), Some("C:\\x"));
        assert_eq!(env_get(&env, "PATHEXT"), None);
    }
}

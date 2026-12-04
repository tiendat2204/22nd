//! One path form for everything this crate compares or hands out.
//!
//! On Windows `fs::canonicalize` returns verbatim paths (`\\?\C:\x`, `\\?\UNC\srv\share`) while
//! git prints `C:/x`; the two never compare equal, and cmd.exe refuses a `\\?\` cwd. Every path
//! from `canonicalize` or from git output goes through [`norm_path`], and paths are compared with
//! [`same_path`] (NTFS is case-insensitive). On Unix both are the plain identity / `==`.
//!
//! The Windows logic is pure string work, selected by [`Style`], so it is tested on any host.

use std::io;
use std::path::{Path, PathBuf};

use twenty2nd_os::winpath;

/// Which path rules apply. [`Style::HOST`] in production; tests pick either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Unix,
    Windows,
}

impl Style {
    pub const HOST: Style = if cfg!(windows) {
        Style::Windows
    } else {
        Style::Unix
    };
}

/// Windows: verbatim prefix dropped (`\\?\UNC\srv\x` becomes `\\srv\x`), `/` turned into `\`.
/// Unix: unchanged. A non-UTF-8 path is returned unchanged.
pub fn norm_as(style: Style, p: &Path) -> PathBuf {
    match (style, p.to_str()) {
        (Style::Windows, Some(s)) => PathBuf::from(winpath::strip_verbatim(s).replace('/', "\\")),
        _ => p.to_owned(),
    }
}

/// Windows: equal after [`norm_as`] and ASCII case folding. Unix: `==`.
pub fn same_as(style: Style, a: &Path, b: &Path) -> bool {
    match (style, a.to_str(), b.to_str()) {
        (Style::Windows, Some(a), Some(b)) => winpath::eq_ignore_case(a, b),
        _ => a == b,
    }
}

/// [`norm_as`] with the host's rules: the identity on Unix.
pub fn norm_path(p: &Path) -> PathBuf {
    norm_as(Style::HOST, p)
}

/// [`same_as`] with the host's rules: `==` on Unix.
pub fn same_path(a: &Path, b: &Path) -> bool {
    same_as(Style::HOST, a, b)
}

/// `fs::canonicalize`, then [`norm_path`]: never a `\\?\` path.
pub fn canonicalize(p: impl AsRef<Path>) -> io::Result<PathBuf> {
    std::fs::canonicalize(p).map(|c| norm_path(&c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(s: &str) -> String {
        norm_as(Style::Windows, Path::new(s))
            .to_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn windows_strips_verbatim_and_slashes() {
        assert_eq!(win("\\\\?\\C:\\Users\\a\\repo"), "C:\\Users\\a\\repo");
        assert_eq!(win("\\\\?\\UNC\\srv\\share\\x"), "\\\\srv\\share\\x");
        assert_eq!(win("C:/Users/a/repo-x"), "C:\\Users\\a\\repo-x");
        assert_eq!(win("C:\\plain"), "C:\\plain");
        assert_eq!(win("//srv/share/x"), "\\\\srv\\share\\x");
    }

    #[test]
    fn windows_compare_ignores_prefix_slashes_and_case() {
        let s = |a: &str, b: &str| same_as(Style::Windows, Path::new(a), Path::new(b));
        assert!(s("\\\\?\\C:\\Users\\A\\repo", "c:/users/a/repo"));
        assert!(s("\\\\?\\UNC\\srv\\Share\\x", "//SRV/share/x"));
        assert!(!s("C:\\a\\repo", "C:\\a\\repo-x"));
        assert!(!s("", "C:\\a"));
    }

    #[test]
    fn unix_is_identity() {
        for p in ["/a/b", "\\\\?\\C:\\x", "C:/x", "/A/B"] {
            assert_eq!(norm_as(Style::Unix, Path::new(p)), PathBuf::from(p));
        }
        assert!(same_as(Style::Unix, Path::new("/a/b"), Path::new("/a/b")));
        assert!(!same_as(Style::Unix, Path::new("/a/B"), Path::new("/a/b")));
        assert!(!same_as(
            Style::Unix,
            Path::new("\\\\?\\C:\\x"),
            Path::new("C:/x")
        ));
    }

    #[test]
    fn host_canonicalize_never_verbatim() {
        let t = std::env::temp_dir();
        let c = canonicalize(&t).unwrap();
        assert!(!c.to_string_lossy().starts_with("\\\\?\\"), "{c:?}");
        assert!(same_path(
            &c,
            &norm_path(&std::fs::canonicalize(&t).unwrap())
        ));
    }
}

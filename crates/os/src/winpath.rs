//! Windows-shaped paths as plain strings, usable (and testable) on any host. No I/O.

use std::borrow::Cow;

fn is_sep(c: char) -> bool {
    c == '\\' || c == '/'
}

/// Joins with exactly one `\` between; `rest`'s `/` become `\`. Empty `rest` returns `base`.
pub fn join(base: &str, rest: &str) -> String {
    let rest = rest.trim_start_matches(is_sep).replace('/', "\\");
    if rest.is_empty() {
        return base.to_string();
    }
    let base = base.trim_end_matches(is_sep);
    format!("{base}\\{rest}")
}

/// `C:\..`, `\\server\share`, `\\?\..` are rooted; `C:foo`, `foo\bar`, `.\x`, `\x` are not.
pub fn is_rooted(p: &str) -> bool {
    let b = p.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
    {
        return true;
    }
    if let Some(unc) = p.strip_prefix("\\\\") {
        if let Some(v) = unc.strip_prefix('?') {
            // `\\?\X`: needs something after the verbatim prefix.
            return v.strip_prefix('\\').is_some_and(|r| !r.is_empty());
        }
        return !unc.is_empty() && !unc.starts_with(is_sep);
    }
    false
}

/// Drops a `\\?\` prefix and maps `\\?\UNC\server\share` to `\\server\share`.
pub fn strip_verbatim(p: &str) -> Cow<'_, str> {
    match p.strip_prefix("\\\\?\\") {
        None => Cow::Borrowed(p),
        Some(rest) => match rest.get(..4) {
            Some(head) if head.eq_ignore_ascii_case("UNC\\") => {
                Cow::Owned(format!("\\\\{}", &rest[4..]))
            }
            _ => Cow::Borrowed(rest),
        },
    }
}

fn canon(p: &str) -> String {
    strip_verbatim(p).replace('/', "\\").to_ascii_lowercase()
}

/// Equality after `strip_verbatim`, `/` = `\`, ASCII case folding.
pub fn eq_ignore_case(a: &str, b: &str) -> bool {
    canon(a) == canon(b)
}

/// `%SystemRoot%\System32\<exe>`; the root defaults to `C:\Windows` when unset or not rooted.
pub fn system32_exe(system_root: Option<&str>, exe: &str) -> String {
    let root = system_root
        .map(|r| r.trim_end_matches(is_sep))
        .filter(|r| is_rooted(r))
        .unwrap_or("C:\\Windows");
    format!("{root}\\System32\\{exe}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_normalizes_slashes() {
        assert_eq!(join("C:\\a", "b/c"), "C:\\a\\b\\c");
        assert_eq!(join("C:\\a\\", "\\b"), "C:\\a\\b");
        assert_eq!(join("C:\\", "x"), "C:\\x");
        assert_eq!(join("C:\\a", ""), "C:\\a");
    }

    #[test]
    fn rooted_forms() {
        assert!(is_rooted("C:\\x"));
        assert!(is_rooted("c:/x"));
        assert!(is_rooted("\\\\server\\share"));
        assert!(is_rooted("\\\\?\\C:\\x"));
        assert!(!is_rooted("C:foo"));
        assert!(!is_rooted("foo\\bar"));
        assert!(!is_rooted(".\\x"));
        assert!(!is_rooted(""));
        assert!(!is_rooted("\\\\"));
        assert!(!is_rooted("\\\\?\\"));
        assert!(!is_rooted("\\\\?"));
    }

    #[test]
    fn verbatim_and_unc_stripped() {
        assert_eq!(strip_verbatim("\\\\?\\C:\\x"), "C:\\x");
        assert_eq!(strip_verbatim("\\\\?\\UNC\\srv\\sh\\f"), "\\\\srv\\sh\\f");
        assert_eq!(strip_verbatim("C:\\x"), "C:\\x");
    }

    #[test]
    fn case_insensitive_compare() {
        assert!(eq_ignore_case("\\\\?\\C:\\Users\\A", "c:/users/a"));
        assert!(eq_ignore_case("\\\\?\\UNC\\S\\x", "\\\\s\\X"));
        assert!(!eq_ignore_case("C:\\a", "C:\\b"));
    }

    #[test]
    fn system32_default_root() {
        assert_eq!(
            system32_exe(None, "cmd.exe"),
            "C:\\Windows\\System32\\cmd.exe"
        );
        assert_eq!(
            system32_exe(Some("D:\\Win\\"), "cmd.exe"),
            "D:\\Win\\System32\\cmd.exe"
        );
        for bad in [".", "Windows", "", "C:Windows", "\\Windows"] {
            assert_eq!(
                system32_exe(Some(bad), "cmd.exe"),
                "C:\\Windows\\System32\\cmd.exe",
                "{bad}"
            );
        }
    }
}

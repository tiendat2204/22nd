//! Shared test helpers: fake `security`, `curl`, `codex` scripts and redaction scans.
//! Never the real Keychain, endpoint or `codex`.
#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The fake OAuth access token; it must never show up anywhere observable.
pub const TOKEN: &str = "sk-ant-oat01-FAKE-SECRET-7f3a9c";
/// The fake refresh token stored next to it in the Keychain JSON.
pub const REFRESH: &str = "sk-ant-ort01-FAKE-REFRESH-2b8d1e";

/// Writes an executable `sh` script.
pub fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    fs::create_dir_all(dir).expect("create script dir");
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}")).expect("write script");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod script");
    path
}

/// Fake `security`: records its argv to `<log>/security.args` and prints the Keychain JSON.
pub fn fake_security(bin: &Path, log: &Path) -> PathBuf {
    script(
        bin,
        "security",
        &format!(
            "printf '%s\\n' \"$@\" > '{log}/security.args'\n\
             printf '%s\\n' '{{\"claudeAiOauth\":{{\"accessToken\":\"{TOKEN}\",\"refreshToken\":\"{REFRESH}\",\"expiresAt\":1999999999000,\"subscriptionType\":\"max\"}}}}'\n",
            log = log.display()
        ),
    )
}

/// Fake `curl`: records argv, checks the bearer header came on stdin, then answers `body`
/// with `code` (or 401 when the header is missing).
pub fn fake_curl(bin: &Path, log: &Path, body: &str, code: u16) -> PathBuf {
    let body_file = log.join("curl.body");
    fs::write(&body_file, body).expect("write body");
    script(
        bin,
        "curl",
        &format!(
            "printf '%s\\n' \"$@\" > '{log}/curl.args'\n\
             hdr=$(cat)\n\
             case \"$hdr\" in\n\
               *'Authorization: Bearer {TOKEN}'*'anthropic-beta: oauth-2025-04-20'*) ;;\n\
               *) printf '\\n401'; exit 0 ;;\n\
             esac\n\
             echo ok > '{log}/curl.header-ok'\n\
             cat '{body}'\n\
             printf '\\n{code}'\n",
            log = log.display(),
            body = body_file.display()
        ),
    )
}

/// Every regular file under `root` (recursively), as lossy text.
pub fn all_file_text(root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(m) = fs::symlink_metadata(&p) else {
                continue;
            };
            if m.is_dir() {
                stack.push(p);
            } else if m.is_file() {
                let bytes = fs::read(&p).unwrap_or_default();
                out.push((p, String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
    }
    out
}

/// Panics when either fake secret appears in `text`.
pub fn assert_no_secret(what: &str, text: &str) {
    assert!(
        !text.contains(TOKEN),
        "{what} leaks the access token: {text}"
    );
    assert!(
        !text.contains(REFRESH),
        "{what} leaks the refresh token: {text}"
    );
    assert!(
        !text.contains("FAKE-SECRET"),
        "{what} leaks part of the token"
    );
}

/// Asserts no file under `root` holds a secret.
pub fn assert_tree_clean(root: &Path) {
    for (p, text) in all_file_text(root) {
        assert_no_secret(&format!("file {}", p.display()), &text);
    }
}

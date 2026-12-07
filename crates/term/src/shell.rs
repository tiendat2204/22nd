//! Windows shell choice and the PowerShell integration launch line. Pure: file existence goes
//! through [`FileProbe`], nothing here spawns anything.

use crate::session::{CommandSpec, FOREIGN_TERMINAL_VARS};
use twenty2nd_os::which::{env_get, which_windows, FileProbe};
use twenty2nd_os::winpath;

/// The shell a Windows terminal starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowsShell {
    /// Absolute `pwsh.exe` from PATH (Store alias stubs skipped).
    Pwsh(String),
    /// `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`.
    WindowsPowerShell(String),
    /// `%ComSpec%`, else `%SystemRoot%\System32\cmd.exe`.
    Cmd(String),
}

/// Orca's cap on the encoded script; CreateProcess allows 32 767 characters.
pub const MAX_ENCODED_LEN: usize = 24_000;

/// Order: pwsh on PATH, then System32 `powershell.exe` if it exists, then `%ComSpec%`. `env` is
/// the environment block (case-insensitive keys).
pub fn choose_windows_shell(env: &[(String, String)], probe: &dyn FileProbe) -> WindowsShell {
    // Always `.exe`, whatever PATHEXT says: pwsh ships only as an exe.
    if let Some(p) = which_windows(
        "pwsh",
        env_get(env, "PATH").unwrap_or(""),
        Some(".EXE"),
        None,
        probe,
    ) {
        return WindowsShell::Pwsh(p);
    }
    let root = env_get(env, "SystemRoot");
    let ps = winpath::system32_exe(root, "WindowsPowerShell\\v1.0\\powershell.exe");
    if probe.file_len(&ps).is_some() {
        return WindowsShell::WindowsPowerShell(ps);
    }
    let cmd = env_get(env, "ComSpec")
        .map(str::trim)
        .filter(|c| winpath::is_rooted(c))
        .map(str::to_string)
        .unwrap_or_else(|| winpath::system32_exe(root, "cmd.exe"));
    WindowsShell::Cmd(cmd)
}

/// The integration script (UTF-8 source of truth, `assets/pwsh-integration.ps1`).
pub fn pwsh_integration_script() -> &'static str {
    include_str!("../assets/pwsh-integration.ps1")
}

/// Base64 of the UTF-16LE bytes, what `-EncodedCommand` expects.
pub fn encode_command(script: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |a, (i, b)| a | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// argv after the program: PowerShell gets `-NoLogo -NoExit -EncodedCommand <b64>` (the profile
/// still loads); cmd gets nothing.
pub fn windows_shell_args(shell: &WindowsShell) -> Vec<String> {
    match shell {
        WindowsShell::Pwsh(_) | WindowsShell::WindowsPowerShell(_) => vec![
            "-NoLogo".into(),
            "-NoExit".into(),
            "-EncodedCommand".into(),
            encode_command(pwsh_integration_script()),
        ],
        WindowsShell::Cmd(_) => Vec::new(),
    }
}

fn spec_with(shell: &WindowsShell, python_utf8_set: bool) -> CommandSpec {
    let (WindowsShell::Pwsh(program)
    | WindowsShell::WindowsPowerShell(program)
    | WindowsShell::Cmd(program)) = shell;
    let mut env = vec![
        ("TERM_PROGRAM".to_string(), "22nd".to_string()),
        ("COLORTERM".to_string(), "truecolor".to_string()),
    ];
    if !python_utf8_set {
        env.push(("PYTHONUTF8".to_string(), "1".to_string()));
    }
    CommandSpec {
        program: program.clone(),
        args: windows_shell_args(shell),
        cwd: None,
        env,
        env_remove: FOREIGN_TERMINAL_VARS
            .iter()
            .map(|v| (*v).to_owned())
            .collect(),
    }
}

/// Full spec: program, args, `TERM_PROGRAM=22nd`, `COLORTERM=truecolor`, `PYTHONUTF8=1` (when
/// unset in `env`, the environment block the child inherits). `cwd` stays `None`; callers set it.
pub fn windows_shell_spec(shell: &WindowsShell, env: &[(String, String)]) -> CommandSpec {
    spec_with(shell, env_get(env, "PYTHONUTF8").is_some())
}

/// `std::fs::metadata` backed probe: regular files only.
#[cfg(any(windows, test))]
pub(crate) struct FsProbe;

#[cfg(any(windows, test))]
impl FileProbe for FsProbe {
    fn file_len(&self, path: &str) -> Option<u64> {
        std::fs::metadata(path)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len())
    }
}

/// The variables [`choose_windows_shell`] and [`windows_shell_spec`] read.
#[cfg(windows)]
const SHELL_ENV_KEYS: &[&str] = &["PATH", "SystemRoot", "ComSpec", "PYTHONUTF8"];

/// [`windows_shell_spec`] for this process: its environment, file checks on the real disk.
/// Non-Unicode values are skipped (`std::env::vars` would panic on them).
#[cfg(windows)]
pub(crate) fn current_windows_shell_spec() -> CommandSpec {
    let env: Vec<(String, String)> = SHELL_ENV_KEYS
        .iter()
        .filter_map(|k| Some(((*k).to_owned(), std::env::var_os(k)?.into_string().ok()?)))
        .collect();
    windows_shell_spec(&choose_windows_shell(&env, &FsProbe), &env)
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

    fn env(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    const PS5: &str = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe";

    #[test]
    fn prefers_pwsh_on_path() {
        let e = env(&[("Path", "C:\\Tools;C:\\Program Files\\PowerShell\\7")]);
        let p = MapProbe::new(&[("C:\\Program Files\\PowerShell\\7\\pwsh.exe", 9), (PS5, 9)]);
        let WindowsShell::Pwsh(got) = choose_windows_shell(&e, &p) else {
            panic!("expected pwsh");
        };
        // The extension keeps PATHEXT's spelling; Windows paths compare case-insensitively.
        assert!(winpath::eq_ignore_case(
            &got,
            "C:\\Program Files\\PowerShell\\7\\pwsh.exe"
        ));
    }

    #[test]
    fn skips_store_alias_pwsh() {
        let e = env(&[(
            "PATH",
            "C:\\Users\\a\\AppData\\Local\\Microsoft\\WindowsApps",
        )]);
        let p = MapProbe::new(&[
            (
                "C:\\Users\\a\\AppData\\Local\\Microsoft\\WindowsApps\\pwsh.exe",
                0,
            ),
            (PS5, 9),
        ]);
        assert_eq!(
            choose_windows_shell(&e, &p),
            WindowsShell::WindowsPowerShell(PS5.into())
        );
    }

    #[test]
    fn falls_back_to_system32_powershell() {
        let e = env(&[("PATH", "C:\\Tools"), ("SystemRoot", "D:\\Win")]);
        let ps = "D:\\Win\\System32\\WindowsPowerShell\\v1.0\\powershell.exe";
        let p = MapProbe::new(&[(ps, 9)]);
        assert_eq!(
            choose_windows_shell(&e, &p),
            WindowsShell::WindowsPowerShell(ps.into())
        );
    }

    #[test]
    fn falls_back_to_comspec_then_cmd_exe() {
        let p = MapProbe::new(&[]);
        let e = env(&[("PATH", "C:\\Tools"), ("COMSPEC", "D:\\Win\\cmd.exe")]);
        assert_eq!(
            choose_windows_shell(&e, &p),
            WindowsShell::Cmd("D:\\Win\\cmd.exe".into())
        );
        let e = env(&[("PATH", "C:\\Tools"), ("SystemRoot", "D:\\Win")]);
        assert_eq!(
            choose_windows_shell(&e, &p),
            WindowsShell::Cmd("D:\\Win\\System32\\cmd.exe".into())
        );
        assert_eq!(
            choose_windows_shell(&[], &p),
            WindowsShell::Cmd("C:\\Windows\\System32\\cmd.exe".into())
        );
    }

    #[test]
    fn system32_path_is_absolute_not_path_lookup() {
        let e = env(&[("PATH", "C:\\Evil")]);
        let p = MapProbe::new(&[("C:\\Evil\\powershell.exe", 9), (PS5, 9)]);
        assert_eq!(
            choose_windows_shell(&e, &p),
            WindowsShell::WindowsPowerShell(PS5.into())
        );
    }

    #[test]
    fn encode_known_vector() {
        assert_eq!(encode_command("dir"), "ZABpAHIA");
        assert_eq!(encode_command(""), "");
        assert_eq!(encode_command("a"), "YQA=");
    }

    fn b64_decode(s: &str) -> Vec<u8> {
        let val = |c: u8| match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            _ => 63,
        };
        let mut out = Vec::new();
        for ch in s.as_bytes().chunks(4) {
            let n = ch
                .iter()
                .take_while(|c| **c != b'=')
                .enumerate()
                .fold(0u32, |a, (i, c)| a | (u32::from(val(*c)) << (18 - 6 * i)));
            let bytes = ch.iter().take_while(|c| **c != b'=').count() - 1;
            for i in 0..bytes {
                out.push((n >> (16 - 8 * i)) as u8);
            }
        }
        out
    }

    #[test]
    fn encode_non_ascii() {
        for s in ["Việt", "日本語 😀", "x"] {
            let u: Vec<u16> = b64_decode(&encode_command(s))
                .chunks(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            assert_eq!(String::from_utf16(&u).unwrap(), s);
        }
    }

    #[test]
    fn script_fits_cap() {
        assert!(encode_command(pwsh_integration_script()).len() < MAX_ENCODED_LEN);
    }

    #[test]
    fn script_has_no_profile_writes() {
        let s = pwsh_integration_script();
        for bad in [
            "Out-File",
            "Set-Content",
            "Add-Content",
            ">",
            "-NoProfile",
            "Set-PSReadLineKeyHandler",
            "$PROFILE",
        ] {
            assert!(!s.contains(bad), "script contains {bad}");
        }
    }

    #[test]
    fn script_emits_osc_set() {
        let s = pwsh_integration_script();
        for want in ["133;A", "133;B", "133;D", "]7;file://", "$function:prompt"] {
            assert!(s.contains(want), "script lacks {want}");
        }
        assert!(!s.contains("`e"));
    }

    #[test]
    fn pwsh_found_when_pathext_lacks_exe() {
        let e = env(&[("PATH", "C:\\PS"), ("PATHEXT", ".CMD;.BAT")]);
        let p = MapProbe::new(&[("C:\\PS\\pwsh.exe", 9)]);
        assert!(matches!(
            choose_windows_shell(&e, &p),
            WindowsShell::Pwsh(_)
        ));
        let e = env(&[("PATH", "relative;C:\\PS")]);
        assert!(matches!(
            choose_windows_shell(&e, &p),
            WindowsShell::Pwsh(_)
        ));
    }

    #[test]
    fn script_survives_strict_mode_and_errors() {
        let s = pwsh_integration_script();
        assert!(s.contains("Get-Variable -Scope Global -Name LASTEXITCODE"));
        assert!(!s.contains("if ($global:LASTEXITCODE"));
        assert!(s.contains("try {") && s.contains("} catch {"));
        assert!(s.contains("Get-Variable -Scope Global -Name __22nd_integrated"));
    }

    #[test]
    fn script_keeps_failure_state_for_saved_prompt() {
        let s = pwsh_integration_script();
        let w = s
            .find("Write-Error 'x' -ErrorAction Ignore")
            .expect("restores $?");
        let call = s
            .find("& $global:__22nd_prompt")
            .expect("calls saved prompt");
        assert!(w < call);
        let before = &s[..call];
        assert!(before.rfind("$global:LASTEXITCODE = $lec").unwrap() < call);
        assert!(s[call..].contains("$global:LASTEXITCODE = $lec"));
    }

    /// Reference for what the script writes for a cwd (the OSC 7 or 9;9 sequence, BEL ended).
    fn cwd_osc(computer: &str, provider_path: &str) -> String {
        fn enc(s: &str) -> String {
            s.bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => (b as char).to_string(),
                    b'.' | b'_' | b'~' | b'/' | b':' | b'-' => (b as char).to_string(),
                    _ => format!("%{b:02X}"),
                })
                .collect()
        }
        if provider_path.starts_with("\\\\") {
            return format!("\x1b]9;9;\"{provider_path}\"\x07");
        }
        let p = provider_path.replace('\\', "/");
        format!(
            "\x1b]7;file://{}/{}\x07",
            enc(computer),
            enc(p.trim_start_matches('/'))
        )
    }

    const CWD_VECTORS: &[(&str, &str)] = &[
        ("C:\\Users\\a b", "file://PC/C:/Users/a%20b"),
        ("C:\\Việt", "file://PC/C:/Vi%E1%BB%87t"),
    ];

    #[test]
    fn local_cwd_vectors_match_reference_and_script_comment() {
        let s = pwsh_integration_script();
        for (path, url) in CWD_VECTORS {
            assert_eq!(cwd_osc("PC", path), format!("\x1b]7;{url}\x07"), "{path}");
            assert!(s.contains(path) && s.contains(url), "script lacks {url}");
        }
        for want in [
            "function global:__22nd_uri($s)",
            "UTF8.GetBytes($s)",
            "'[A-Za-z0-9._~/:-]'",
            "'%{0:X2}'",
            "$host22 = __22nd_uri ([string]$env:COMPUTERNAME)",
        ] {
            assert!(s.contains(want), "script lacks {want}");
        }
    }

    #[test]
    fn unc_cwd_uses_osc_9_9_and_the_scanner_keeps_the_full_path() {
        let s = pwsh_integration_script();
        // The script's exact emission for UNC, and its documented vector.
        assert!(s.contains(r#"[void]$out.Append("$esc]9;9;`"$raw`"$bel")"#));
        assert!(s.contains(r#"ESC]9;9;"\\srv\share\d"BEL"#));
        assert!(s.contains(r"$raw.StartsWith('\\')"));
        for path in [r"\\srv\share\d", r"\\srv\share", r"\\srv\share\Việt nam"] {
            let bytes = cwd_osc("PC", path);
            let mut sc = crate::OscScanner::new();
            let mut out = Vec::new();
            sc.feed(bytes.as_bytes(), &mut out);
            // The scanner trusts OSC 9;9 only on Windows (it carries no host).
            let want = if cfg!(windows) {
                vec![crate::ShellMark::Cwd(path.into())]
            } else {
                vec![]
            };
            assert_eq!(out, want, "{path}");
        }
    }

    #[test]
    fn saved_prompt_is_never_called_twice() {
        let s = pwsh_integration_script();
        assert!(s.contains("try { $text = (& $global:__22nd_prompt) -join '' } catch {}"));
        assert!(s.contains("$global:__22nd_prompt -and -not $called"));
        assert_eq!(s.matches("& $global:__22nd_prompt").count(), 2);
    }

    #[test]
    fn script_skips_d_without_new_command_and_skips_d_check() {
        let s = pwsh_integration_script();
        assert!(s.contains("Get-History -Count 1"));
        assert!(s.contains("$id -ne $global:__22nd_last_id"));
        assert!(s.contains("$exit = 0"));
    }

    #[test]
    fn args_for_powershell_and_cmd() {
        let a = windows_shell_args(&WindowsShell::Pwsh("p".into()));
        assert_eq!(&a[..3], ["-NoLogo", "-NoExit", "-EncodedCommand"]);
        assert_eq!(a[3], encode_command(pwsh_integration_script()));
        assert_eq!(a.len(), 4);
        assert_eq!(
            windows_shell_args(&WindowsShell::WindowsPowerShell("p".into())),
            a
        );
        assert!(windows_shell_args(&WindowsShell::Cmd("c".into())).is_empty());
    }

    #[test]
    fn spec_reads_pythonutf8_from_given_env() {
        let sh = WindowsShell::Cmd("c".into());
        let s = windows_shell_spec(&sh, &env(&[("pythonutf8", "0")]));
        assert!(!s.env.iter().any(|(k, _)| k == "PYTHONUTF8"));
        let s = windows_shell_spec(&sh, &[]);
        assert!(s.env.contains(&("PYTHONUTF8".into(), "1".into())));
    }

    #[test]
    fn script_sets_utf8_output() {
        let s = pwsh_integration_script();
        let set = "[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)";
        let at = s.find(set).expect("script sets UTF-8 output");
        // Guarded (a constrained host may refuse it) and done once, before the prompt wrapper.
        assert!(s[..at].ends_with("try { "));
        assert!(at < s.find("function global:prompt").expect("prompt"));
        assert!(at > s.find("__22nd_integrated").expect("guard"));
    }

    #[test]
    fn fs_probe_sees_regular_files_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("pwsh.exe");
        std::fs::write(&file, b"abc").expect("write");
        assert_eq!(FsProbe.file_len(file.to_str().expect("utf-8")), Some(3));
        assert_eq!(FsProbe.file_len(dir.path().to_str().expect("utf-8")), None);
        assert_eq!(FsProbe.file_len("/no/such/22nd/file"), None);
    }

    #[test]
    fn spec_env() {
        let sh = WindowsShell::Cmd("C:\\Windows\\System32\\cmd.exe".into());
        let s = spec_with(&sh, false);
        assert_eq!(s.program, "C:\\Windows\\System32\\cmd.exe");
        assert!(s.cwd.is_none());
        assert!(s.env.contains(&("TERM_PROGRAM".into(), "22nd".into())));
        assert!(s.env.contains(&("COLORTERM".into(), "truecolor".into())));
        assert!(s.env.contains(&("PYTHONUTF8".into(), "1".into())));
        assert!(s.env_remove.iter().any(|v| v == "ITERM_SESSION_ID"));
        let s = spec_with(&sh, true);
        assert!(!s.env.iter().any(|(k, _)| k == "PYTHONUTF8"));
    }
}

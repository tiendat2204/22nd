//! Agent status hooks (S9): `<data root>/agent-hooks/claude-settings.json` and its status,
//! handed to the agents by the 22nd shim as command-line flags. Nothing outside the data root
//! (`~/.claude`, `~/.codex`, `~/.claude.json`, per-account config dirs) is ever written.
//!
//! - **Claude Code**: the shim runs `claude --settings <claude-settings.json> …`. Hooks from a
//!   `--settings` file run alongside the owner's own (user, project, managed), so nothing of
//!   theirs is replaced. A `--settings` the owner passes on their own command line comes later
//!   and replaces ours for that run (last one wins): that run shows no 22nd status, and the
//!   owner's file and hooks work as before.
//! - **Codex** (opt-in, `Settings::codex_hook` → `TWENTY2ND_CODEX_HOOK=1`): the shim runs
//!   `codex -c notify=<codex-notify> …`. `-c notify=` **replaces** the owner's own `notify`
//!   program for that run (Codex does not merge arrays), which is why it is off until the owner
//!   turns it on.
//!
//! Both hooks run `22nd-daemon hook <tool>`, which reports to the daemon socket named by
//! `TWENTY2ND_HOOK_SOCKET` with the per-session `TWENTY2ND_HOOK_TOKEN` (issued by the daemon at
//! spawn). Neither file carries a secret; the token is only ever in the environment.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::layout::Layout;
use crate::model::AccountError;
use crate::shim::{sh_quote, write_if_changed};

/// `<root>/agent-hooks`: 22nd's own directory for the hook files.
pub const HOOKS_DIR: &str = "agent-hooks";
/// The Claude Code settings file the shim passes with `--settings`.
pub const CLAUDE_SETTINGS: &str = "claude-settings.json";
/// One line: the TOML array the shim passes as `codex -c notify=<line>`.
pub const CODEX_NOTIFY: &str = "codex-notify";

/// Claude subcommands (first argument, exact match) that never start a session: the shim
/// leaves their argv alone. A cleanliness measure (spike S4: `--settings` is harmless there).
pub const CLAUDE_SKIP: &[&str] = &[
    "mcp",
    "auth",
    "doctor",
    "update",
    "upgrade",
    "install",
    "plugin",
    "plugins",
    "setup-token",
    "agents",
    "attach",
    "logs",
    "rm",
    "stop",
    "kill",
    "respawn",
    "purge",
    "import",
    "gateway",
    "auto-mode",
    "ultrareview",
    "-v",
    "--version",
    "-h",
    "--help",
];

/// Any of these anywhere in the arguments also leaves the argv alone: a background session
/// outlives the terminal (and the session token) that started it.
pub const CLAUDE_SKIP_ANY: &[&str] = &["--bg", "--background"];

/// The Claude Code events 22nd listens to (S5's table), and whether each takes a tool matcher.
const CLAUDE_EVENTS: &[(&str, bool)] = &[
    ("UserPromptSubmit", false),
    ("PreToolUse", true),
    ("PermissionRequest", true),
    ("PostToolUse", true),
    ("PostToolUseFailure", true),
    ("Notification", false),
    ("Elicitation", false),
    ("Stop", false),
    ("StopFailure", false),
    ("SessionEnd", false),
];

/// Seconds Claude waits for one hook run (the hook itself gives up after about 1 s).
const HOOK_TIMEOUT_SECS: u64 = 5;

/// What the hook files under `<root>/agent-hooks` hold, against what this build would write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookStatus {
    /// Both files are exactly what this build writes for this hook program.
    Current,
    /// 22nd's files, written for another hook program or an older event list.
    Outdated,
    /// No Claude settings file yet.
    Missing,
    /// Something else is there (a symlink, a directory, or a file 22nd did not write).
    Foreign,
}

/// `<root>/agent-hooks`
pub fn hooks_dir(layout: &Layout) -> PathBuf {
    layout.root.join(HOOKS_DIR)
}

/// `<root>/agent-hooks/claude-settings.json`: the `TWENTY2ND_AGENT_HOOKS` value.
pub fn claude_settings_path(layout: &Layout) -> PathBuf {
    hooks_dir(layout).join(CLAUDE_SETTINGS)
}

/// `<root>/agent-hooks/codex-notify`
pub fn codex_notify_path(layout: &Layout) -> PathBuf {
    hooks_dir(layout).join(CODEX_NOTIFY)
}

/// The shell command Claude runs for every event: `'<hook_exe>' hook claude`.
fn claude_command(hook_exe: &Path) -> String {
    format!("{} hook claude", sh_quote(&hook_exe.to_string_lossy()))
}

/// The Claude Code settings JSON: one command hook per event in [`CLAUDE_EVENTS`], each running
/// `'<hook_exe>' hook claude`. Holds nothing but `hooks` (no secret, no other setting).
pub fn claude_settings_json(hook_exe: &Path) -> String {
    let command = claude_command(hook_exe);
    let mut hooks = serde_json::Map::new();
    for &(event, matcher) in CLAUDE_EVENTS {
        let mut group = serde_json::Map::new();
        if matcher {
            group.insert("matcher".into(), "*".into());
        }
        group.insert(
            "hooks".into(),
            serde_json::json!([{
                "type": "command",
                "command": command,
                "timeout": HOOK_TIMEOUT_SECS,
            }]),
        );
        hooks.insert(event.into(), serde_json::json!([group]));
    }
    let doc = serde_json::json!({ "hooks": hooks });
    let mut text = serde_json::to_string_pretty(&doc).unwrap_or_default();
    text.push('\n');
    text
}

/// A TOML basic string.
fn toml_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The `codex-notify` file: one line, `["<hook_exe>", "hook", "codex"]` as a TOML array (the
/// quoting is done here, never in the shim).
pub fn codex_notify_line(hook_exe: &Path) -> String {
    format!(
        "[{}, \"hook\", \"codex\"]\n",
        toml_string(&hook_exe.to_string_lossy())
    )
}

/// `path` exists and is a symlink (or anything but a regular file): refused.
fn refuse_unless_file(path: &Path) -> Result<(), AccountError> {
    match fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() => Err(AccountError::UnsafePath(path.to_path_buf())),
        _ => Ok(()),
    }
}

/// Writes `<root>/agent-hooks/` (0755) with `claude-settings.json` and `codex-notify` (0644)
/// for `hook_exe`, each only when its content or mode differs. Refuses a symlinked directory or
/// file (and anything that is not a regular file). Touches nothing outside `<root>/agent-hooks`.
pub fn install_hooks(layout: &Layout, hook_exe: &Path) -> Result<(), AccountError> {
    let dir = hooks_dir(layout);
    match fs::symlink_metadata(&dir) {
        Ok(m) if !m.is_dir() => return Err(AccountError::UnsafePath(dir)),
        Ok(_) => {}
        Err(_) => fs::create_dir_all(&dir)?,
    }
    if fs::symlink_metadata(&dir)?.permissions().mode() & 0o7777 != 0o755 {
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
    }
    let claude = claude_settings_path(layout);
    let codex = codex_notify_path(layout);
    refuse_unless_file(&claude)?;
    refuse_unless_file(&codex)?;
    write_if_changed(&claude, &claude_settings_json(hook_exe), 0o644)?;
    write_if_changed(&codex, &codex_notify_line(hook_exe), 0o644)
}

/// Whether `text` is a settings file 22nd wrote: only `hooks`, and every command one of ours
/// (`… hook claude`).
fn looks_like_ours(text: &str) -> bool {
    let Ok(serde_json::Value::Object(doc)) = serde_json::from_str::<serde_json::Value>(text) else {
        return false;
    };
    let Some(serde_json::Value::Object(events)) = doc.get("hooks") else {
        return false;
    };
    if doc.len() != 1 || events.is_empty() {
        return false;
    }
    events.values().all(|groups| {
        groups.as_array().is_some_and(|groups| {
            groups.iter().all(|g| {
                g.get("hooks").and_then(|h| h.as_array()).is_some_and(|hs| {
                    hs.iter().all(|h| {
                        h.get("command")
                            .and_then(|c| c.as_str())
                            .is_some_and(|c| c.ends_with(" hook claude"))
                    })
                })
            })
        })
    })
}

/// The state of the hook files for `hook_exe` (reads only).
pub fn hook_status(layout: &Layout, hook_exe: &Path) -> HookStatus {
    let dir = hooks_dir(layout);
    match fs::symlink_metadata(&dir) {
        Err(_) => return HookStatus::Missing,
        Ok(m) if !m.is_dir() => return HookStatus::Foreign,
        Ok(_) => {}
    }
    let claude = claude_settings_path(layout);
    let meta = match fs::symlink_metadata(&claude) {
        Err(_) => return HookStatus::Missing,
        Ok(m) if !m.is_file() => return HookStatus::Foreign,
        Ok(m) => m,
    };
    let Ok(text) = fs::read_to_string(&claude) else {
        return HookStatus::Foreign;
    };
    if !looks_like_ours(&text) {
        return HookStatus::Foreign;
    }
    let codex = codex_notify_path(layout);
    let codex_current = fs::symlink_metadata(&codex)
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o7777 == 0o644)
        && fs::read_to_string(&codex).is_ok_and(|t| t == codex_notify_line(hook_exe));
    if text == claude_settings_json(hook_exe)
        && meta.permissions().mode() & 0o7777 == 0o644
        && codex_current
    {
        HookStatus::Current
    } else {
        HookStatus::Outdated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_string_escapes_quotes_backslashes_and_controls() {
        assert_eq!(toml_string("a\"b\\c\nd"), "\"a\\\"b\\\\c\\u000Ad\"");
        assert_eq!(toml_string("Dự án"), "\"Dự án\"");
    }

    #[test]
    fn ours_needs_only_hook_commands() {
        let exe = Path::new("/x/22nd-daemon");
        assert!(looks_like_ours(&claude_settings_json(exe)));
        assert!(!looks_like_ours("{}"));
        assert!(!looks_like_ours("not json"));
        assert!(!looks_like_ours(r#"{"hooks":{},"model":"x"}"#));
        assert!(!looks_like_ours(
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"rm -rf ~"}]}]}}"#
        ));
    }
}

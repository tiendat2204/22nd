//! Copy Debug Info (Rex `client.debug.copy`, gpui only): a plain-text report of the build, the
//! daemon link, the platform, the `Features` in force and the non-sensitive settings, for a
//! bug report.
//!
//! Privacy: the report names no path, worktree, repo, branch, account, email or token. It counts
//! repos, worktrees and sessions; a lost connection's reason (it can hold a socket path) is left
//! out; unknown `settings.json` keys are counted, never shown; a theme id shows only when it is
//! a built-in or `imported-<slug>` id (else `custom`); and as a last guard the home dir, as a
//! whole path, is replaced with `~`.

use std::fmt::Write as _;
use std::path::Path;

use twenty2nd_client::ConnectionState;
use twenty2nd_notify::config::{Channels, NotifyConfig};
use twenty2nd_proto::{HANDOFF_VERSION, PROTOCOL_VERSION};
use twenty2nd_term::EngineKind;

use crate::features::Features;
use crate::prefs::settings::Settings;
use crate::settings_nav::DaemonState;
use crate::workspace::commands::lock_settings;
use crate::workspace::core::WorkspaceCore;

/// What the report says. Every field is a version, a state, a count or a setting value.
pub struct Facts<'a> {
    pub app_version: &'a str,
    /// The engine new sessions in this process get (`engine_for_new_sessions`).
    pub engine: EngineKind,
    pub os: &'a str,
    pub arch: &'a str,
    pub daemon: DaemonState,
    pub connection: &'a ConnectionState,
    pub epoch: Option<u64>,
    pub sessions: usize,
    pub repos: usize,
    pub worktrees: usize,
    pub features: Features,
    pub settings: &'a Settings,
    pub notify: &'a NotifyConfig,
    /// Replaced with `~` wherever it shows (none should).
    pub home: Option<&'a Path>,
}

/// The report for `f`, one `key: value` per line.
pub fn report(f: &Facts) -> String {
    let mut s = String::new();
    let on = |b: bool| if b { "on" } else { "off" };
    let _ = writeln!(s, "22nd debug info");
    let _ = writeln!(s, "app: {}", f.app_version);
    let _ = writeln!(s, "protocol: {PROTOCOL_VERSION}");
    let _ = writeln!(s, "handoff: {HANDOFF_VERSION}");
    let engine = match f.engine {
        EngineKind::Alacritty => "alacritty",
        EngineKind::Ghostty => "ghostty",
    };
    let whose = match f.daemon {
        DaemonState::InProcess => "",
        _ => " (this process; the daemon picks its own)",
    };
    let _ = writeln!(s, "engine: {engine}{whose}");
    let _ = writeln!(s, "os: {} {}", f.os, f.arch);
    let daemon = match f.daemon {
        DaemonState::Running => "running",
        DaemonState::InProcess => "in-process",
        DaemonState::Reconnecting => "reconnecting",
    };
    // `Lost` carries a reason that can name a socket path: only the state is shown.
    let link = match f.connection {
        ConnectionState::Connected => "connected",
        ConnectionState::Reconnecting => "reconnecting",
        ConnectionState::Lost(_) => "lost",
    };
    let _ = writeln!(s, "daemon: {daemon}, {link}");
    match f.epoch {
        Some(e) => {
            let _ = writeln!(s, "epoch: {e}");
        }
        None => {
            let _ = writeln!(s, "epoch: unknown");
        }
    }
    let _ = writeln!(s, "sessions: {}", f.sessions);
    let _ = writeln!(s, "repos: {}, worktrees: {}", f.repos, f.worktrees);
    let _ = writeln!(s, "features: {:?}", f.features);

    // Every field by name, no `..`: a new setting breaks the build here until it is listed
    // (or left out on purpose, as `_`).
    let Settings {
        version,
        scheme,
        ui_text_size,
        tab_bar_position,
        tab_bar_behaviour,
        status_on_tabs,
        coloured_tab_icons,
        pane_style,
        pane_header,
        active_outline,
        inactive_dimming,
        reopen_on_launch,
        font_size,
        improve_contrast,
        cursor_style,
        cursor_blink,
        show_quota_in_status_bar,
        quota_warning_level,
        dark_theme,
        light_theme,
        tint_with_theme,
        update_channel,
        auto_update_check,
        // Its tag and time say nothing a bug report needs.
        last_update_check: _,
        app_icon,
        interface_style,
        undo_close_secs,
        codex_hook,
        copy_on_select,
        sidebar_tabs,
        resume_agents,
        quick_terminal_hotkey,
        links_open_apps,
        autobalance_splits,
        rex_layout,
        unreadable,
        extra,
    } = f.settings;
    let _ = writeln!(s, "settings:");
    let _ = writeln!(s, "  version: {version}");
    let _ = writeln!(s, "  scheme: {scheme:?}");
    let _ = writeln!(s, "  ui_text_size: {ui_text_size:?}");
    let _ = writeln!(s, "  interface_style: {interface_style:?}");
    let _ = writeln!(s, "  dark_theme: {}", theme_id(dark_theme));
    let _ = writeln!(s, "  light_theme: {}", theme_id(light_theme));
    let _ = writeln!(s, "  tint_with_theme: {}", on(*tint_with_theme));
    let _ = writeln!(s, "  tab_bar: {tab_bar_position:?}, {tab_bar_behaviour:?}");
    let _ = writeln!(s, "  status_on_tabs: {}", on(*status_on_tabs));
    let _ = writeln!(s, "  coloured_tab_icons: {coloured_tab_icons:?}");
    let _ = writeln!(s, "  pane_style: {pane_style:?}");
    let _ = writeln!(s, "  pane_header: {pane_header:?}");
    let _ = writeln!(s, "  active_outline: {active_outline:?}");
    let _ = writeln!(s, "  inactive_dimming: {inactive_dimming:?}");
    let _ = writeln!(s, "  font_size: {font_size}");
    let _ = writeln!(s, "  improve_contrast: {}", on(*improve_contrast));
    let _ = writeln!(s, "  cursor: {cursor_style:?}, blink {}", on(*cursor_blink));
    let _ = writeln!(s, "  copy_on_select: {}", on(*copy_on_select));
    let _ = writeln!(s, "  links_open_apps: {links_open_apps:?}");
    let _ = writeln!(s, "  reopen_on_launch: {}", on(*reopen_on_launch));
    let _ = writeln!(
        s,
        "  quota: status bar {}, warn at {quota_warning_level}%",
        on(*show_quota_in_status_bar)
    );
    let _ = writeln!(
        s,
        "  updates: {update_channel:?}, auto check {}",
        on(*auto_update_check)
    );
    let _ = writeln!(s, "  app_icon: {app_icon:?}");
    let _ = writeln!(s, "  undo_close_secs: {undo_close_secs}");
    let _ = writeln!(s, "  codex_hook: {}", on(*codex_hook));
    let _ = writeln!(s, "  sidebar_tabs: {}", on(*sidebar_tabs));
    let _ = writeln!(s, "  resume_agents: {}", on(*resume_agents));
    let _ = writeln!(s, "  autobalance_splits: {}", on(*autobalance_splits));
    let _ = writeln!(s, "  rex_layout: {}", on(*rex_layout));
    // The parsed chord only: the raw text could be anything.
    let _ = writeln!(
        s,
        "  quick_terminal_hotkey: {}",
        crate::quick_terminal::describe(quick_terminal_hotkey)
    );
    let _ = writeln!(s, "  unreadable: {unreadable}");
    // Their values could be anything (a newer build's, or the owner's): counted only.
    let _ = writeln!(s, "  unknown keys: {}", extra.len());

    let n = f.notify;
    let _ = writeln!(s, "notify:");
    let _ = writeln!(
        s,
        "  notifications: {}, claude {}, codex {}",
        on(n.notifications_enabled),
        on(n.notify_claude),
        on(n.notify_codex)
    );
    let _ = writeln!(s, "  keep_awake: {}", on(n.keep_awake));
    let _ = writeln!(s, "  osc_notify: {:?}", n.osc_notify);
    let m = &n.matrix;
    for (phase, c) in [
        ("working", m.working),
        ("blocked", m.blocked),
        ("error", m.error),
        ("done", m.done),
    ] {
        let _ = writeln!(s, "  {phase}: {}", channels(c));
    }
    redact_home(s, f.home)
}

/// "tab, notify, badge" (the channels that are on), or "none".
fn channels(c: Channels) -> String {
    let on: Vec<&str> = [
        ("tab", c.tab),
        ("notify", c.notify),
        ("badge", c.badge),
        ("sound", c.sound),
    ]
    .into_iter()
    .filter_map(|(name, b)| b.then_some(name))
    .collect();
    if on.is_empty() {
        "none".to_owned()
    } else {
        on.join(", ")
    }
}

/// A theme id as the report shows it: a built-in id, or `imported-<slug>` (lower-case ASCII
/// letters, digits and `-`, as `theme_store` makes them); anything else (a hand-edited path,
/// a line break) is `custom`.
fn theme_id(id: &str) -> &str {
    let builtin = twenty2nd_design::themes::builtins()
        .iter()
        .any(|d| d.id == id);
    let imported = id.strip_prefix("imported-").is_some_and(|slug| {
        !slug.is_empty()
            && slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    });
    if builtin || imported {
        id
    } else {
        "custom"
    }
}

/// `text` with `home` replaced by `~` wherever it is a whole path: followed by `/`, `\`, a line
/// end or the end of the text (so `/Users/al` leaves `/Users/alice` alone). A root or blank
/// home is left alone: replacing it would garble the text, not hide anything.
fn redact_home(text: String, home: Option<&Path>) -> String {
    let Some(h) = home.and_then(Path::to_str) else {
        return text;
    };
    let h = h.trim_end_matches(['/', '\\']);
    if h.len() < 2 {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find(h) {
        let after = &rest[at + h.len()..];
        let whole = after.is_empty() || after.starts_with(['/', '\\', '\n']);
        out.push_str(&rest[..at]);
        out.push_str(if whole { "~" } else { h });
        rest = after;
    }
    out.push_str(rest);
    out
}

impl WorkspaceCore {
    /// The Copy Debug Info report for this workspace.
    pub fn debug_info(&self) -> String {
        let settings = lock_settings(&self.settings).clone();
        let connection = self.backend.connection();
        let row = self.daemon_row();
        report(&Facts {
            app_version: crate::prefs::update_check::RUNNING,
            engine: twenty2nd_term::engine_for_new_sessions(),
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            daemon: row.state,
            connection: &connection,
            epoch: self.epoch,
            sessions: row.terminals,
            repos: self.snapshot.repos.len(),
            worktrees: self.snapshot.repos.iter().map(|r| r.worktrees.len()).sum(),
            features: self.features,
            settings: &settings,
            notify: self.notify.config(),
            home: self.home.as_deref(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const HOME: &str = "/Users/fake-owner";
    const TOKEN: &str = "sk-ant-oat01-FAKEFAKEFAKE";
    const EMAIL: &str = "owner@example.com";

    fn facts<'a>(
        settings: &'a Settings,
        notify: &'a NotifyConfig,
        connection: &'a ConnectionState,
        home: &'a Path,
    ) -> Facts<'a> {
        Facts {
            app_version: "9.8.7",
            engine: EngineKind::Ghostty,
            os: "macos",
            arch: "aarch64",
            daemon: DaemonState::Running,
            connection,
            epoch: Some(42),
            sessions: 5,
            repos: 2,
            worktrees: 3,
            features: Features::GPUI,
            settings,
            notify,
            home: Some(home),
        }
    }

    /// Settings holding the owner's secrets where a careless report would show them: unknown
    /// keys with a token, an email and a path, and a theme id under the home dir.
    fn leaky_settings() -> Settings {
        let mut s = Settings {
            dark_theme: format!("{HOME}/themes/mine"),
            ..Settings::default()
        };
        s.extra.insert("api_token".into(), TOKEN.into());
        s.extra.insert("account".into(), EMAIL.into());
        s.extra.insert(
            "last_repo".into(),
            format!("{HOME}/code/secret-repo").into(),
        );
        s
    }

    #[test]
    fn report_has_versions_state_and_platform() {
        let settings = Settings::default();
        let notify = NotifyConfig::default();
        let home = PathBuf::from(HOME);
        let text = report(&facts(
            &settings,
            &notify,
            &ConnectionState::Connected,
            &home,
        ));
        for want in [
            "app: 9.8.7",
            &format!("protocol: {PROTOCOL_VERSION}"),
            &format!("handoff: {HANDOFF_VERSION}"),
            "engine: ghostty",
            "os: macos aarch64",
            "daemon: running, connected",
            "epoch: 42",
            "sessions: 5",
            "repos: 2, worktrees: 3",
            "program_status: true",
            "osc_notify: All",
            "blocked: tab, notify, badge",
            "unknown keys: 0",
        ] {
            assert!(text.contains(want), "{want:?} missing from:\n{text}");
        }
    }

    #[test]
    fn report_has_no_home_token_email_or_path() {
        let settings = leaky_settings();
        let notify = NotifyConfig::default();
        let home = PathBuf::from(HOME);
        let lost = ConnectionState::Lost(format!("no daemon at {HOME}/.22nd/sock ({TOKEN})"));
        let text = report(&facts(&settings, &notify, &lost, &home));
        for bad in [HOME, "fake-owner", TOKEN, EMAIL, "secret-repo", "api_token"] {
            assert!(!text.contains(bad), "{bad:?} leaked into:\n{text}");
        }
        assert!(text.contains("daemon: running, lost"), "{text}");
        assert!(text.contains("dark_theme: custom"), "{text}");
        assert!(text.contains("unknown keys: 3"), "{text}");
    }

    /// Only a built-in id or an `imported-<slug>` id is shown; any other text (a path, a
    /// line break, upper case) is `custom`.
    #[test]
    fn theme_ids_are_builtin_imported_or_custom() {
        let builtin = twenty2nd_design::themes::builtins()[0].id;
        assert_eq!(theme_id(builtin), builtin);
        assert_eq!(theme_id("imported-dracula-2"), "imported-dracula-2");
        for other in [
            "",
            "imported-",
            "imported-Dracula",
            "imported-x/y",
            "/Volumes/Work/jdoe/themes/x",
            "22nd-dark\nfake: line",
            "mine",
        ] {
            assert_eq!(theme_id(other), "custom", "{other:?}");
        }
        let settings = Settings {
            light_theme: "imported-paper-2".into(),
            dark_theme: "x\nos: fake".into(),
            ..Settings::default()
        };
        let notify = NotifyConfig::default();
        let home = PathBuf::from(HOME);
        let text = report(&facts(
            &settings,
            &notify,
            &ConnectionState::Connected,
            &home,
        ));
        assert!(text.contains("light_theme: imported-paper-2"), "{text}");
        assert!(text.contains("dark_theme: custom"), "{text}");
        assert!(!text.contains("os: fake"), "{text}");
        assert!(text.contains("copy_on_select: off"), "{text}");
        assert!(text.contains("links_open_apps: Ask"), "{text}");
        assert!(text.contains("resume_agents: on"), "{text}");
        assert!(text.contains("autobalance_splits: off"), "{text}");
        assert!(text.contains("quick_terminal_hotkey: off"), "{text}");
        let hotkey = Settings {
            quick_terminal_hotkey: "Ctrl-`\nos: fake".into(),
            ..Settings::default()
        };
        let text = report(&facts(&hotkey, &notify, &ConnectionState::Connected, &home));
        assert!(text.contains("quick_terminal_hotkey: invalid"), "{text}");
        let hotkey = Settings {
            quick_terminal_hotkey: "Ctrl-`".into(),
            ..Settings::default()
        };
        let text = report(&facts(&hotkey, &notify, &ConnectionState::Connected, &home));
        assert!(text.contains("quick_terminal_hotkey: ctrl-`"), "{text}");
    }

    #[test]
    fn redaction_skips_a_root_home() {
        let t = "a/b".to_owned();
        assert_eq!(redact_home(t.clone(), Some(Path::new("/"))), t);
        assert_eq!(redact_home(t.clone(), None), t);
        assert_eq!(
            redact_home("x /h/me/y".into(), Some(Path::new("/h/me/"))),
            "x ~/y"
        );
    }

    /// The home is replaced only as a whole path segment: followed by a separator, a line end
    /// or the end of the text.
    #[test]
    fn redaction_respects_segment_boundaries() {
        let home = Some(Path::new("/Users/al"));
        assert_eq!(
            redact_home("/Users/alice/x /Users/al/y".into(), home),
            "/Users/alice/x ~/y"
        );
        assert_eq!(redact_home("a: /Users/al".into(), home), "a: ~");
        assert_eq!(redact_home("a: /Users/al\nb".into(), home), "a: ~\nb");
        assert_eq!(
            redact_home(r"C:\Users\al\x".into(), Some(Path::new(r"C:\Users\al"))),
            r"~\x"
        );
    }
}

//! The General page: what starts with the app, keeping the machine awake, the data folder.
//! Phase 4 adds an update card at the top and an App icon section right after it.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

use eframe::egui;
use twenty2nd_os::Platform;

use super::rows::{
    card, info_row, section, segmented_row, titled_button_row, toggle_row, ButtonKind,
};
use super::PageCx;
use crate::update_check::{
    now_unix, UpdateChannel, UpdateChecker, UpdateState, DOWNLOAD_URL, RUNNING,
};
use crate::workspace_view::tilde;

/// Every row label this page draws (the search index).
pub const LABELS: &[&str] = &[
    "Updates",
    "Update channel",
    "Check for updates automatically",
    "Reopen tabs and panes on launch",
    "Keep the computer awake while agents run",
    "Data folder",
];

/// The program and arguments that open `path` in the file manager.
pub fn reveal_command(path: &Path, p: Platform) -> (String, Vec<OsString>) {
    let arg = vec![path.as_os_str().to_owned()];
    match p {
        Platform::Mac => ("open".to_owned(), arg),
        // explorer.exe sits in the Windows folder, one above System32.
        Platform::Windows => (
            twenty2nd_os::winpath::system32_exe(
                std::env::var("SystemRoot").ok().as_deref(),
                "..\\explorer.exe",
            ),
            arg,
        ),
    }
}

/// Open `path` in Finder / Explorer. Detached; a failure goes to stderr only.
pub fn reveal(path: &Path) {
    let (program, args) = reveal_command(path, Platform::CURRENT);
    match Command::new(&program)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            // Reaped off the UI thread.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => eprintln!("22nd: could not open {}: {e}", path.display()),
    }
}

fn home() -> Option<std::path::PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(Into::into)
}

/// "checked just now", "checked 17m ago", "checked 3h ago", "checked 2d ago" (a clock that
/// went back reads "just now").
fn checked_text(at_unix: u64, now_unix: u64) -> String {
    let mins = now_unix.saturating_sub(at_unix) / 60;
    match mins {
        0 => "checked just now".to_owned(),
        1..=59 => format!("checked {mins}m ago"),
        60..=1439 => format!("checked {}h ago", mins / 60),
        _ => format!("checked {}d ago", mins / 1440),
    }
}

/// The update card's title and sub line for `state` (`RUNNING` is this build).
pub fn card_text(state: &UpdateState, now_unix: u64) -> (String, Option<String>) {
    match state {
        UpdateState::NotChecked => (format!("22nd v{RUNNING}"), Some("Not checked yet".into())),
        UpdateState::Checking => ("Checking for updates…".into(), None),
        UpdateState::UpToDate { at_unix } => (
            "22nd is up to date".into(),
            Some(format!("v{RUNNING} · {}", checked_text(*at_unix, now_unix))),
        ),
        UpdateState::Available { tag, .. } => (
            format!("22nd {tag} is available"),
            Some(format!("You have v{RUNNING}")),
        ),
        UpdateState::Failed { error, at_unix } => (
            "Couldn't check for updates".into(),
            Some(match at_unix {
                Some(at) => format!("{error} · {}", checked_text(*at, now_unix)),
                None => error.to_string(),
            }),
        ),
    }
}

/// Start a check for `channel` now; the root window repaints when it ends.
fn start_check(updates: &UpdateChecker, ctx: &egui::Context, channel: UpdateChannel) {
    let ctx = ctx.clone();
    updates.check(channel, now_unix(), move || {
        ctx.request_repaint_of(egui::ViewportId::ROOT)
    });
}

fn update_card(ui: &mut egui::Ui, cx: &mut PageCx) {
    let state = cx.updates.state();
    let (title, sub) = card_text(&state, now_unix());
    let buttons: &[(&str, ButtonKind)] = match state {
        UpdateState::Checking => &[("Checking…", ButtonKind::Disabled)],
        UpdateState::Available { .. } => &[
            ("Check now", ButtonKind::Plain),
            ("Download", ButtonKind::Primary),
        ],
        _ => &[("Check now", ButtonKind::Plain)],
    };
    let ctx = ui.ctx().clone();
    card(ui, &mut *cx.rows, |ui, rows| {
        let clicked = titled_button_row(ui, rows, "Updates", &title, sub.as_deref(), buttons);
        match clicked.map(|i| buttons[i].0) {
            Some("Check now") => start_check(cx.updates, &ctx, cx.settings.update_channel),
            Some("Download") => ctx.open_url(egui::OpenUrl::new_tab(DOWNLOAD_URL)),
            _ => {}
        }
        let mut channel = cx.settings.update_channel;
        let sub = match channel {
            UpdateChannel::Stable => "Stable: releases for everyone",
            UpdateChannel::Preview => "Preview: includes pre-releases",
        };
        if segmented_row(
            ui,
            rows,
            "Update channel",
            Some(sub),
            &mut channel,
            &[
                (UpdateChannel::Stable, "Stable"),
                (UpdateChannel::Preview, "Preview"),
            ],
        ) {
            cx.settings.update_channel = channel;
            start_check(cx.updates, &ctx, channel);
        }
        toggle_row(
            ui,
            rows,
            "Check for updates automatically",
            None,
            &mut cx.settings.auto_update_check,
        );
    });
}

pub fn show(ui: &mut egui::Ui, cx: &mut PageCx) {
    update_card(ui, cx);
    let rows = &mut *cx.rows;
    let settings = &mut *cx.settings;
    let notify = &mut *cx.notify;
    let data_root = cx.data_root;
    section(ui, rows, "Startup");
    card(ui, rows, |ui, rows| {
        toggle_row(
            ui,
            rows,
            "Reopen tabs and panes on launch",
            Some("Takes effect next launch"),
            &mut settings.reopen_on_launch,
        );
        let mut awake = notify.chip().keep_awake;
        if toggle_row(
            ui,
            rows,
            "Keep the computer awake while agents run",
            None,
            &mut awake,
        ) {
            notify.update_config(|c| c.keep_awake = awake);
        }
        let shown = tilde(data_root, home().as_deref());
        if info_row(ui, rows, "Data folder", None, &shown).clicked() {
            reveal(data_root);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::interface::tests::{texts, Fx};
    use super::*;
    use crate::update_check::{endpoint, fake::settle, CheckError, LastCheck};

    fn last(ago_secs: u64, tag: &str) -> LastCheck {
        LastCheck {
            at_unix: now_unix() - ago_secs,
            channel: UpdateChannel::Stable,
            latest_tag: tag.into(),
        }
    }

    fn drawn(fx: &mut Fx, text: &str) -> bool {
        texts(&fx.run(vec![])).iter().any(|(t, _)| t == text)
    }

    #[test]
    fn general_card_states() {
        let now = 1_000_000;
        let c = |s: &UpdateState| card_text(s, now);
        assert_eq!(
            c(&UpdateState::NotChecked),
            (format!("22nd v{RUNNING}"), Some("Not checked yet".into()))
        );
        assert_eq!(
            c(&UpdateState::Checking),
            ("Checking for updates…".into(), None)
        );
        assert_eq!(
            c(&UpdateState::UpToDate {
                at_unix: now - 17 * 60
            }),
            (
                "22nd is up to date".into(),
                Some(format!("v{RUNNING} · checked 17m ago"))
            )
        );
        assert_eq!(
            c(&UpdateState::Available {
                tag: "v9.0.0".into(),
                at_unix: now
            }),
            (
                "22nd v9.0.0 is available".into(),
                Some(format!("You have v{RUNNING}"))
            )
        );
        assert_eq!(
            c(&UpdateState::Failed {
                error: CheckError::Offline,
                at_unix: Some(now - 3 * 3600),
            }),
            (
                "Couldn't check for updates".into(),
                Some("Offline or GitHub unreachable · checked 3h ago".into())
            )
        );
        assert_eq!(
            c(&UpdateState::Failed {
                error: CheckError::RateLimited,
                at_unix: None,
            })
            .1,
            Some("GitHub rate limit reached, try again later".into())
        );
        // Drawn: the card shows the title of the checker's state.
        let mut fx = Fx::new(show);
        assert!(drawn(&mut fx, &format!("22nd v{RUNNING}")));
        fx.updates.restore_for(
            Some(&last(17 * 60, &format!("v{RUNNING}"))),
            UpdateChannel::Stable,
        );
        assert!(drawn(&mut fx, "22nd is up to date"));
        fx.updates
            .restore_for(Some(&last(5, "v9.0.0")), UpdateChannel::Stable);
        assert!(drawn(&mut fx, "22nd v9.0.0 is available"));
        assert!(drawn(&mut fx, "Download"));
    }

    #[test]
    fn download_opens_the_download_page() {
        let mut fx = Fx::new(show);
        assert!(
            !drawn(&mut fx, "Download"),
            "only when a version is available"
        );
        fx.updates
            .restore_for(Some(&last(5, "v9.0.0")), UpdateChannel::Stable);
        let at = fx.find("Download").expect("Download button").center();
        let out = fx.click_at(at);
        let urls: Vec<_> = out
            .platform_output
            .commands
            .iter()
            .filter_map(|c| match c {
                egui::OutputCommand::OpenUrl(u) => Some(u.url.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(urls, [DOWNLOAD_URL]);
        assert_eq!(DOWNLOAD_URL, "https://tiendat.work/22nd");
    }

    #[test]
    fn check_now_runs_one_check() {
        let mut fx = Fx::new(show);
        let at = fx.find("Check now").expect("Check now button").center();
        fx.click_at(at);
        settle(&fx.updates);
        assert_eq!(fx.source.urls(), [endpoint(UpdateChannel::Stable)]);
        assert!(drawn(&mut fx, "22nd is up to date"));
        assert!(fx.updates.take_finished().is_some());
    }

    #[test]
    fn channel_change_checks_preview_url() {
        let mut fx = Fx::new(show);
        fx.seg("Update channel", "Preview");
        settle(&fx.updates);
        assert_eq!(fx.settings.update_channel, UpdateChannel::Preview);
        assert_eq!(fx.source.urls(), [endpoint(UpdateChannel::Preview)]);
        let done = fx.updates.take_finished().expect("a finished check");
        assert_eq!(done.channel, UpdateChannel::Preview);
        assert!(drawn(&mut fx, "Preview: includes pre-releases"));
    }

    #[test]
    fn auto_check_row_writes_settings() {
        let mut fx = Fx::new(show);
        assert!(fx.settings.auto_update_check);
        fx.toggle("Check for updates automatically");
        assert!(!fx.settings.auto_update_check);
        assert!(fx.source.urls().is_empty(), "a toggle sends nothing");
    }

    #[test]
    fn reveal_command_per_platform() {
        let p = Path::new("/data/22nd");
        let (prog, args) = reveal_command(p, Platform::Mac);
        assert_eq!(prog, "open");
        assert_eq!(args, [OsString::from("/data/22nd")]);
        let (prog, args) = reveal_command(p, Platform::Windows);
        assert!(
            prog.ends_with("\\explorer.exe") && prog.contains("Windows"),
            "{prog}"
        );
        assert_eq!(args, [OsString::from("/data/22nd")]);
    }

    #[test]
    fn keep_awake_row_writes_notify_json() {
        let mut fx = Fx::new(show);
        fx.notify_saves_to_root();
        fx.toggle("Keep the computer awake while agents run");
        let c = fx.saved_notify(|c| !c.keep_awake);
        assert!(!c.keep_awake);
        assert!(c.notifications_enabled && c.notify_claude && c.notify_codex);
        assert!(
            !fx.root.path().join("settings.json").exists(),
            "settings.json untouched"
        );
    }

    #[test]
    fn reopen_row_writes_settings_and_page_rows() {
        let mut fx = Fx::new(show);
        assert!(fx.settings.reopen_on_launch);
        fx.toggle("Reopen tabs and panes on launch");
        assert!(!fx.settings.reopen_on_launch);
        assert_eq!(fx.recorded(), LABELS);
    }

    #[test]
    fn every_drawn_label_is_searchable_here() {
        let mut fx = Fx::new(show);
        let out = fx.run(vec![]);
        let all = texts(&out);
        for label in ["Update channel", "Check for updates automatically"] {
            assert!(all.iter().any(|(t, _)| t == label), "{label}");
        }
        assert!(LABELS.contains(&"Updates"));
    }
}

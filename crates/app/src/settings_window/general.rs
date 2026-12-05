//! The General page: what starts with the app, keeping the machine awake, the data folder.
//! Phase 4 adds an update card at the top and an App icon section right after it.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

use eframe::egui;
use twenty2nd_os::Platform;

use super::rows::{card, info_row, section, toggle_row};
use super::PageCx;
use crate::workspace_view::tilde;

/// Every row label this page draws (the search index).
pub const LABELS: &[&str] = &[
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

pub fn show(ui: &mut egui::Ui, cx: &mut PageCx) {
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
    use super::super::interface::tests::Fx;
    use super::*;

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
}

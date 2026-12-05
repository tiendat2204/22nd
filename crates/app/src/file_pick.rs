//! The platform's own open-file dialog, run as a child process on a short-lived thread so the
//! UI thread never waits on it: `osascript` (`choose file`) on macOS, PowerShell's
//! `OpenFileDialog` on Windows. Both are absolute paths with fixed arguments: no shell parses
//! anything, and nothing the owner typed reaches a command line.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

use eframe::egui;

use crate::shortcuts::Platform;

/// The dialog's prompt (macOS) and title (Windows).
const PROMPT: &str = "Import a Ghostty or iTerm theme";

/// PowerShell: an owner form kept on top (so the dialog does not open behind 22nd), the
/// dialog, and the chosen path printed as UTF-8 without a byte-order mark. Cancel prints
/// nothing.
const PS_SCRIPT: &str = "Add-Type -AssemblyName System.Windows.Forms; \
    [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false; \
    $owner = New-Object System.Windows.Forms.Form -Property @{ TopMost = $true }; \
    $d = New-Object System.Windows.Forms.OpenFileDialog; \
    $d.Title = 'Import a Ghostty or iTerm theme'; \
    if ($d.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) { \
    [Console]::Out.Write($d.FileName) }";

/// The command that shows the dialog and prints the chosen file's path.
pub fn picker_command(platform: Platform) -> Command {
    match platform {
        Platform::Mac => {
            let mut cmd = Command::new("/usr/bin/osascript");
            cmd.arg("-e").arg(format!(
                "POSIX path of (choose file with prompt \"{PROMPT}\")"
            ));
            cmd
        }
        Platform::Windows => {
            let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
            let mut cmd = Command::new(format!(
                r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe"
            ));
            cmd.args(["-NoProfile", "-STA", "-Command", PS_SCRIPT]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
            cmd
        }
    }
}

/// The chosen path from the dialog's exit status and output: `None` (cancelled) on a non-zero
/// exit or an empty path. The trailing line break is not part of the path.
pub fn chosen_path(exit_ok: bool, stdout: &[u8]) -> Option<PathBuf> {
    if !exit_ok {
        return None;
    }
    let bytes = stdout.strip_prefix(b"\xef\xbb\xbf").unwrap_or(stdout);
    let mut end = bytes.len();
    while end > 0 && matches!(bytes[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    let bytes = &bytes[..end];
    if bytes.is_empty() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
    }
    #[cfg(not(unix))]
    {
        std::str::from_utf8(bytes).ok().map(PathBuf::from)
    }
}

/// Run `cmd` on its own thread; its [`chosen_path`] arrives on the receiver, and the viewport
/// that asked is repainted once then.
fn pick_with(ctx: &egui::Context, mut cmd: Command) -> Receiver<Option<PathBuf>> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    let viewport = ctx.viewport_id();
    let spawned = std::thread::Builder::new()
        .name("22nd-file-pick".into())
        .spawn(move || {
            let out = cmd
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()
                .and_then(|o| chosen_path(o.status.success(), &o.stdout));
            let _ = tx.send(out);
            repaint_after_pick(&ctx, viewport);
        });
    if let Err(e) = spawned {
        eprintln!("22nd: cannot start the file picker: {e}");
    }
    rx
}

/// The pick answered: repaint the viewport that asked (Settings) and the main window, whose
/// pass imports the picked file (review C6).
fn repaint_after_pick(ctx: &egui::Context, viewport: egui::ViewportId) {
    ctx.request_repaint_of(viewport);
    if viewport != egui::ViewportId::ROOT {
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

/// Ask the owner for a theme file without blocking: the answer (`None` when cancelled) comes
/// on the receiver.
pub fn pick_theme_file(ctx: &egui::Context) -> Receiver<Option<PathBuf>> {
    pick_with(ctx, picker_command(Platform::CURRENT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_command_is_absolute_and_shell_free() {
        let mac = picker_command(Platform::Mac);
        assert_eq!(mac.get_program(), "/usr/bin/osascript");
        let args: Vec<_> = mac.get_args().collect();
        assert_eq!(args.len(), 2);
        assert_eq!(args[0], "-e");
        assert_eq!(
            args[1],
            "POSIX path of (choose file with prompt \"Import a Ghostty or iTerm theme\")"
        );
        let win = picker_command(Platform::Windows);
        let program = win.get_program().to_string_lossy().into_owned();
        assert!(program.ends_with(r"\System32\WindowsPowerShell\v1.0\powershell.exe"));
        assert!(!program.starts_with("powershell"), "absolute: {program}");
        let args: Vec<_> = win
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.iter().any(|a| a == "-NoProfile"), "{args:?}");
        assert!(args.iter().any(|a| a == "-STA"), "{args:?}");
        assert!(args.iter().any(|a| a.contains("OpenFileDialog")));
        for cmd in [&mac, &win] {
            let p = cmd.get_program().to_string_lossy();
            for shell in ["/bin/sh", "/bin/bash", "/bin/zsh", "cmd.exe"] {
                assert!(!p.ends_with(shell), "{p}");
            }
        }
    }

    #[test]
    fn cancel_and_empty_output_are_none() {
        assert_eq!(chosen_path(false, b"/tmp/x\n"), None);
        assert_eq!(chosen_path(true, b""), None);
        assert_eq!(chosen_path(true, b"\r\n"), None);
        assert_eq!(
            chosen_path(true, b"/Users/me/My Theme.itermcolors\n"),
            Some(PathBuf::from("/Users/me/My Theme.itermcolors"))
        );
        assert_eq!(
            chosen_path(true, "\u{feff}C:\\t\\x.theme\r\n".as_bytes()),
            Some(PathBuf::from("C:\\t\\x.theme"))
        );
    }

    /// Review C6: the answer repaints the viewport that asked (Settings) and the main one,
    /// whose pass imports the picked file.
    #[test]
    fn answer_repaints_the_asker_and_the_main_window() {
        use std::sync::{Arc, Mutex};
        let ctx = egui::Context::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        ctx.set_request_repaint_callback(move |info| log.lock().unwrap().push(info.viewport_id));
        let settings = egui::ViewportId::from_hash_of("22nd-settings");
        repaint_after_pick(&ctx, settings);
        let seen = seen.lock().unwrap();
        assert!(seen.contains(&settings), "{seen:?}");
        assert!(seen.contains(&egui::ViewportId::ROOT), "{seen:?}");
    }

    /// The pick runs off the UI thread and answers on the channel.
    #[cfg(unix)]
    #[test]
    fn pick_runs_on_a_thread_and_answers() {
        let ctx = egui::Context::default();
        let mut echo = Command::new("/bin/echo");
        echo.arg("/tmp/picked theme");
        let rx = pick_with(&ctx, echo);
        let got = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(got, Some(PathBuf::from("/tmp/picked theme")));
        let rx = pick_with(&ctx, Command::new("/usr/bin/false"));
        let got = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(got, None);
    }
}

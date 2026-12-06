// Release builds on Windows are GUI apps: no console window behind the app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod accounts_panel;
mod accounts_screen;
mod accounts_view;
mod app_icon;
mod band;
mod bundle_paths;
mod chrome;
mod controls;
mod daemon_gate;
#[cfg(unix)]
mod daemon_link;
mod dialogs;
mod diff_view;
#[cfg(windows)]
mod dll_search;
mod draw;
mod egui_adapt;
#[cfg(test)]
#[allow(dead_code, reason = "parts used by the dialog tests")]
mod fake_backend;
mod file_pick;
mod find_bar;
mod glass;
mod group_view;
mod groups;
mod jobs;
mod launcher;
#[cfg(test)]
mod layout;
mod pane_status;
mod panes;
mod quota;
mod quota_popover;
#[cfg(test)]
mod raster;
mod selection;
#[cfg(test)]
mod session_accounts;
mod settings;
mod settings_window;
mod shortcuts;
mod sidebar;
mod status_line;
mod tabs;
mod terminal_view;
#[cfg(test)]
mod test_env;
mod theme;
mod theme_store;
mod update_check;
mod wiring;
mod workspace_view;

use std::sync::{Arc, Mutex};

use eframe::egui;
use twenty2nd_proto::paths::Paths;
use workspace_view::WorkspaceView;

/// Before the daemon could be used: the error band. Then: the workspace.
type Stage = twenty2nd_core::daemon::Stage<WorkspaceView>;

struct App {
    stage: Stage,
    /// For the workspace the daemon gate starts.
    #[cfg(unix)]
    paths: Paths,
    quit: twenty2nd_core::daemon::QuitGuard,
    /// `settings.json`, shared with the view; the daemon gate takes its scheme and themes from
    /// it (the view applies them itself once running).
    #[cfg(unix)]
    settings: settings::SharedSettings,
    /// Puts Glass on and off once per change, two frames each way.
    glass: glass::GlassSync,
    vibrancy: glass::PlatformVibrancy,
}

impl App {
    #[cfg(unix)]
    fn start(&mut self, ctx: &egui::Context, wiring: wiring::Wiring) {
        self.quit = twenty2nd_core::daemon::QuitGuard::new(wiring.in_process);
        self.stage = Stage::Running(Box::new(start_view(
            ctx,
            wiring,
            &self.paths,
            Arc::clone(&self.settings),
        )));
    }
}

/// The workspace on `wiring`, with accounts when `$HOME` is known.
fn start_view(
    ctx: &egui::Context,
    wiring: wiring::Wiring,
    paths: &Paths,
    settings: settings::SharedSettings,
) -> WorkspaceView {
    let wiring::Wiring {
        backend,
        ws,
        epoch,
        scope,
        banner,
        in_process,
    } = wiring;
    let repaint = ctx.clone();
    backend.set_wakeup(Arc::new(move || repaint.request_repaint()));
    // Read once: the toggle takes effect next launch.
    let reopen = settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .reopen_on_launch;
    let mut view = WorkspaceView::new(ctx, backend, ws, paths.layout(), reopen);
    view.set_settings(settings, paths.root.clone());
    view.set_updates(update_check::UpdateChecker::new(Arc::new(
        update_check::CurlSource::default(),
    )));
    view.start_update_check(update_check::now_unix());
    view.set_epoch_source(epoch, scope);
    view.set_banner(banner);
    view.set_in_process(in_process);
    view.set_notify(workspace_view::notify_glue::NotifyGlue::start(&paths.root));
    if let Some(home) = wiring::accounts(paths) {
        let probe = accounts_panel::login_path_probe();
        let mut panel = accounts_panel::AccountsPanel::start(
            egui_adapt::waker(ctx),
            Arc::clone(&home),
            probe.clone(),
        );
        // One quota thread for the whole run; it repaints the UI only when a report lands.
        panel.set_usage(quota::start_service(
            egui_adapt::waker(ctx),
            paths.root.clone(),
            home,
            panel.source().clone(),
            probe,
        ));
        view.set_accounts(panel);
    }
    view
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        glass::clear_color(self.glass.see_through(), theme::t().src)
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let close = ctx.input(|i| i.viewport().close_requested());
        match &mut self.stage {
            #[cfg(unix)]
            Stage::Gate(gate) => {
                let prefs = self
                    .settings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .prefs(theme::scheme_override());
                theme::apply_with(&ctx, prefs.scheme, prefs.themes);
                if let Some(wiring) = daemon_gate::gate_ui(gate, ui) {
                    self.start(&ctx, wiring);
                }
            }
            Stage::Running(view) => {
                // Glass from the last frame's settings and theme (this frame's are read in
                // `view.ui`), so the view draws for the clear colour this frame gets.
                let want = view.glass_wanted() && glass::supported();
                let dark = glass::glass_dark(theme::t().src);
                if self.glass.sync(frame, want, dark, &mut self.vibrancy) {
                    ctx.request_repaint();
                }
                view.set_glass(self.glass.see_through());
                view.ui(ui);
                // A change made this frame (Settings, the scheme) is applied on the next.
                let want = view.glass_wanted() && glass::supported();
                if !self.glass.settled(want, glass::glass_dark(theme::t().src)) {
                    ctx.request_repaint();
                }
                if close && self.quit.on_close_requested(view.terminal_count()) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                daemon_gate::quit_ui(&mut self.quit, &ctx);
            }
        }
    }
}

/// The instance lock, or exit code 3 (one stderr line, one `22nd.log` line) while another
/// frontend holds it. A lock file that cannot be opened fails open, with a stderr line.
fn take_instance_lock(root: &std::path::Path) -> Option<twenty2nd_core::instance::InstanceLock> {
    use twenty2nd_core::instance::{acquire, busy_message, Acquired, Frontend};
    match acquire(root, Frontend::Egui) {
        Ok(Acquired::Held(lock)) => Some(lock),
        Ok(Acquired::Busy { holder }) => {
            let line = busy_message(holder.as_deref());
            eprintln!("22nd: {line}");
            fail_open_log(root, &line);
            std::process::exit(3);
        }
        Err(e) => {
            eprintln!("22nd: cannot take the instance lock: {e}");
            None
        }
    }
}

/// Appends one `unix-seconds message` line to `<root>/22nd.log`. Best effort: the app is already
/// failing open, so a log that cannot be written is ignored.
fn fail_open_log(root: &std::path::Path, message: &str) {
    use std::io::Write as _;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("22nd.log"))
        .and_then(|mut f| writeln!(f, "{now} {message}"));
}

/// The log line for a panic: where, and the message flattened to one line and capped, so a
/// payload cannot flood the log. Only the panic's own message is written (no environment, no
/// arguments), so no credential reaches the log unless code put one in a panic message.
#[cfg(any(windows, test))]
fn panic_line(
    payload: &(dyn std::any::Any + Send),
    location: Option<&std::panic::Location<'_>>,
) -> String {
    const MAX: usize = 500;
    let message = if let Some(s) = payload.downcast_ref::<&str>() {
        s
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.as_str()
    } else {
        "(no message)"
    };
    let mut flat: String = message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX)
        .collect();
    if message.chars().count() > MAX {
        flat.push('…');
    }
    match location {
        Some(at) => format!("panic at {}:{}: {flat}", at.file(), at.line()),
        None => format!("panic: {flat}"),
    }
}

/// A release Windows build has no console: panics also go to `<root>/22nd.log`, after the
/// default hook has run.
#[cfg(windows)]
fn install_panic_log(root: std::path::PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        fail_open_log(&root, &panic_line(info.payload(), info.location()));
    }));
}

/// `result` of the event loop, its error also written to `<root>/22nd.log` (a release Windows
/// build has no console to show it; e.g. no usable graphics adapter).
#[cfg(any(windows, test))]
fn log_run_result(root: &std::path::Path, result: eframe::Result) -> eframe::Result {
    if let Err(e) = &result {
        fail_open_log(root, &format!("eframe stopped: {e}"));
    }
    result
}

/// The window icon at start (the bundle's Finder icon is `22nd.icns`): an explicit scheme
/// (`TWENTY2ND_SCHEME`, else the saved one) decides Auto's variant; Auto's system look is
/// assumed dark and the first frame corrects it.
fn startup_icon(settings: &settings::SharedSettings) -> egui::IconData {
    let s = settings.lock().unwrap_or_else(|e| e.into_inner());
    let scheme = theme::scheme_override().unwrap_or(s.scheme);
    app_icon::icon_data(app_icon::startup_variant(s.app_icon, scheme))
}

#[cfg_attr(
    not(windows),
    allow(clippy::let_and_return, reason = "Windows logs the result first")
)]
fn main() -> eframe::Result {
    // Before anything can load a DLL by bare name (portable-pty's `conpty.dll` on the first
    // terminal): only System32 and the app's own directory are searched.
    #[cfg(windows)]
    let dll_search_error = dll_search::restrict_dll_search().err();
    let args = wiring::parse_args(std::env::args().skip(1));
    let paths = match Paths::from_env() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("22nd: cannot locate the data directory: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = paths.ensure() {
        eprintln!("22nd: cannot create {}: {e}", paths.root.display());
    }
    // One frontend at a time (the gpui `22nd-gpui` shares the data root): held until exit.
    let _instance = take_instance_lock(&paths.root);
    // Fail open, but not silently: a release Windows build has no console, so the line also
    // goes to `22nd.log` under the data root (needs the root, hence after `ensure`).
    #[cfg(windows)]
    if let Some(e) = dll_search_error {
        let line = format!("cannot restrict the DLL search path: {e}");
        eprintln!("22nd: {line}");
        fail_open_log(&paths.root, &line);
    }
    #[cfg(windows)]
    install_panic_log(paths.root.clone());
    #[cfg(windows)]
    let log_root = paths.root.clone();
    // Imported themes first, so the stored choice resolves on the first frame.
    theme_store::ThemeStore::new(&paths.root).load_all();
    let settings: settings::SharedSettings =
        Arc::new(Mutex::new(settings::Settings::load(&paths.root)));
    // Before the window opens, so connecting never stalls a frame.
    let startup = wiring::make(&args, &paths);
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("22nd")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 500.0])
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_icon(startup_icon(&settings))
            // Glass needs a see-through window; Classic clears it to the opaque theme colour.
            .with_transparent(glass::supported()),
        ..Default::default()
    };
    glass::watch_surfaces(&mut options);
    #[cfg(target_os = "macos")]
    if !startup.keeps_default_menu() {
        // Terminals may live in this process: the menu's Quit would exit without asking.
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            builder.with_default_menu(false);
        }));
    }
    let result = eframe::run_native(
        "22nd",
        options,
        Box::new(move |cc| {
            theme::install_fonts(&cc.egui_ctx);
            theme::install_style(&cc.egui_ctx);
            let (stage, quit) = match startup {
                wiring::Startup::Ready(wiring) => {
                    let quit = twenty2nd_core::daemon::QuitGuard::new(wiring.in_process);
                    let view = start_view(&cc.egui_ctx, wiring, &paths, Arc::clone(&settings));
                    (Stage::Running(Box::new(view)), quit)
                }
                #[cfg(unix)]
                wiring::Startup::Failed { ws, failure } => (
                    Stage::Gate(twenty2nd_core::daemon::DaemonGate::new(
                        paths.clone(),
                        ws,
                        failure,
                    )),
                    twenty2nd_core::daemon::QuitGuard::default(),
                ),
            };
            let app = App {
                stage,
                #[cfg(unix)]
                paths,
                quit,
                #[cfg(unix)]
                settings,
                glass: glass::GlassSync::default(),
                vibrancy: glass::PlatformVibrancy::default(),
            };
            Ok(Box::new(app))
        }),
    );
    #[cfg(windows)]
    let result = log_run_result(&log_root, result);
    result
}

#[cfg(test)]
mod fail_open_log_tests {
    use super::fail_open_log;

    #[test]
    fn appends_lines_to_the_data_root_log() {
        let dir = crate::test_env::tempdir();
        fail_open_log(dir.path(), "first");
        fail_open_log(dir.path(), "second");
        let text = std::fs::read_to_string(dir.path().join("22nd.log")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with(" first") && lines[1].ends_with(" second"));
    }

    #[test]
    fn panic_lines_name_the_message_and_place_on_one_line() {
        use super::panic_line;
        let here = std::panic::Location::caller();
        let line = panic_line(&"boom\nsecond", Some(here));
        assert!(line.starts_with("panic at "), "{line}");
        assert!(line.contains("main.rs:"), "{line}");
        assert!(line.ends_with(": boom second"), "{line}");
        let owned = String::from("owned");
        assert_eq!(panic_line(&owned, None), "panic: owned");
        assert_eq!(panic_line(&42_u8, None), "panic: (no message)");
        let long: &'static str = "x".repeat(5000).leak();
        assert!(panic_line(&long, None).chars().count() < 600);
    }

    #[test]
    fn run_errors_are_logged() {
        use super::log_run_result;
        let dir = crate::test_env::tempdir();
        let err: eframe::Result = Err(eframe::Error::AppCreation("no adapter".into()));
        assert!(log_run_result(dir.path(), err).is_err());
        assert!(log_run_result(dir.path(), Ok(())).is_ok());
        let text = std::fs::read_to_string(dir.path().join("22nd.log")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 1, "{text}");
        assert!(lines[0].contains("eframe stopped: ") && lines[0].contains("no adapter"));
    }

    #[test]
    fn a_missing_root_is_ignored() {
        let dir = crate::test_env::tempdir();
        fail_open_log(&dir.path().join("nope"), "lost");
        assert!(!dir.path().join("nope").exists());
    }
}

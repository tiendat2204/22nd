//! Startup, in order: (1) the data root (the caller), (2) the instance lock, refusing while the
//! other frontend runs, (3) imported themes, then settings (so the stored theme choice resolves on the first frame), (4) the wiring, which may
//! block for the daemon client's bounded connect/launch timeouts before any window opens, (5) the
//! main window. Also the app-wide actions and quitting.

use std::sync::{Arc, Mutex};

use gpui::{
    point, px, size, AnyWindowHandle, App, AppContext as _, Bounds, Context, Global, IntoElement,
    PromptLevel, Render, TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions,
};
use twenty2nd_core::daemon::wiring::Args;
use twenty2nd_core::instance::{self, Acquired, Frontend, InstanceLock};
use twenty2nd_proto::paths::Paths;

use crate::glass::Desktop;
use crate::keymap::Quit;
use crate::menu::About;
use crate::settings_store::SettingsStore;
use crate::stage::{Begin, Root};
use twenty2nd_core::models::frame::PLACED_LIGHTS_ORIGIN;
use twenty2nd_core::prefs::app_icon::{startup_variant, Variant};
use twenty2nd_core::prefs::settings::{scheme_override, Settings};
use twenty2nd_core::prefs::theme_store::ThemeStore;

/// Window title and the app's name.
pub const TITLE: &str = "22nd";
/// The refusal prompt's message.
pub const ALREADY_RUNNING: &str = "22nd is already running";

/// Step 4: what the main window starts on, from the arguments and the data root.
pub type BeginFn = Box<dyn FnOnce(&Args, &Paths) -> Begin>;

/// How to start: the real data root and daemon in production, fakes in the Harness.
pub struct Boot {
    pub paths: Paths,
    pub args: Args,
    /// This user's process names (only "22nd" matters; see `instance::legacy_running`).
    pub processes: Box<dyn Fn() -> Vec<String>>,
    /// `paths.root` is the default data root: only then can a pre-lock egui app share it.
    pub default_root: bool,
    /// Step 4.
    pub begin: BeginFn,
}

impl Boot {
    /// Production: `wiring::make` and `pgrep`.
    pub fn production(paths: Paths, args: Args) -> Boot {
        let default_root =
            instance::is_default_root(&paths.root, twenty2nd_os::Platform::CURRENT, &|k| {
                std::env::var_os(k)
            });
        Boot {
            paths,
            args,
            processes: Box::new(processes_named_22nd),
            default_root,
            begin: Box::new(|args, paths| {
                Begin::from_startup(twenty2nd_core::daemon::wiring::make(args, paths), paths)
            }),
        }
    }
}

/// `pgrep -x -u <uid> 22nd`: one "22nd" per match (an egui `22nd` that predates the lock).
pub fn processes_named_22nd() -> Vec<String> {
    let uid = std::process::Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
    let Some(uid) = uid else {
        return Vec::new();
    };
    std::process::Command::new("pgrep")
        .args(["-x", "-u", &uid, "22nd"])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|_| "22nd".to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The held instance lock, for the life of the app.
struct HeldLock(#[allow(dead_code, reason = "held, never read")] InstanceLock);

impl Global for HeldLock {}

/// The app icon variant at start: an explicit scheme (`TWENTY2ND_SCHEME`, else the saved one)
/// decides Auto's variant. The Dock icon itself (its PNGs move to `design` in G10) reads it.
pub struct StartupIcon(pub Variant);

impl Global for StartupIcon {}

/// The main window, once open.
pub struct MainWindow(pub WindowHandle<Root>);

impl Global for MainWindow {}

/// Set when the app asked to quit (the test platform's `quit` does nothing).
#[derive(Default)]
pub struct Quitting(pub bool);

impl Global for Quitting {}

/// The refusal shown instead of the main window: (message, detail).
pub struct Refused(pub String, pub String);

impl Global for Refused {}

/// 1280×800 centred, min 800×500, title "22nd", transparent title bar with the traffic lights in
/// the title row, the app owning the title bar drag.
pub fn main_window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1280.), px(800.)),
            cx,
        ))),
        window_min_size: Some(size(px(800.), px(500.))),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            appears_transparent: true,
            // Centred on the title row with the sidebar toggle (UX1).
            traffic_light_position: Some(point(
                px(PLACED_LIGHTS_ORIGIN.0),
                px(PLACED_LIGHTS_ORIGIN.1),
            )),
        }),
        app_owns_titlebar_drag: true,
        ..Default::default()
    }
}

/// Quit the app.
pub fn quit_app(cx: &mut App) {
    cx.set_global(Quitting(true));
    cx.quit();
}

/// The global actions, menu, key bindings and fonts.
fn install(cx: &mut App) {
    if let Err(e) = crate::fonts::register(cx) {
        eprintln!("22nd-gpui: bundled fonts: {e:#}");
    }
    crate::keymap::install(cx);
    crate::menu::install(cx);
    crate::probe::install(cx);
    // The main window's root handles Quit itself; this is Quit from elsewhere (another window,
    // the menu with no focus). Deferred: the dispatching window is still being updated here.
    cx.on_action(|_: &Quit, cx| cx.defer(request_quit));
    cx.on_action(|_: &About, cx| cx.defer(about));
    crate::menu::register(cx);
    cx.on_window_closed(|cx, id| {
        crate::glass::window_closed(id);
        let main = cx.try_global::<MainWindow>().map(|m| m.0.window_id());
        if main == Some(id) {
            quit_app(cx);
        }
    })
    .detach();
}

/// Quit through the main window's quit guard.
pub fn request_quit(cx: &mut App) {
    let Some(main) = cx.try_global::<MainWindow>().map(|m| m.0) else {
        quit_app(cx);
        return;
    };
    let close = main
        .update(cx, |root, window, cx| root.close_requested(window, cx))
        .unwrap_or(true);
    if close {
        quit_app(cx);
    }
}

fn about(cx: &mut App) {
    let Some(main) = cx.try_global::<MainWindow>().map(|m| m.0) else {
        return;
    };
    let detail = format!("Version {} (gpui)", env!("CARGO_PKG_VERSION"));
    main.update(cx, |_, window, cx| {
        // The answer needs no handling.
        drop(window.prompt(PromptLevel::Info, TITLE, Some(&detail), &["OK"], cx));
    })
    .ok();
}

/// Start the app (steps 2 to 5).
pub fn start(boot: Boot, cx: &mut App) {
    install(cx);
    let Boot {
        paths,
        args,
        processes,
        default_root,
        begin,
    } = boot;
    // A pre-lock egui `22nd` never takes the lock; checked first, so a refusal never touches
    // the lock file.
    if default_root && instance::legacy_running(&*processes) {
        refuse(&paths, None, cx);
        return;
    }
    match instance::acquire(&paths.root, Frontend::Gpui) {
        Ok(Acquired::Held(lock)) => cx.set_global(HeldLock(lock)),
        Ok(Acquired::Busy { holder }) => {
            refuse(&paths, holder.as_deref(), cx);
            return;
        }
        // Fail open, but not silently.
        Err(e) => eprintln!("22nd-gpui: cannot take the instance lock: {e}"),
    }
    ThemeStore::new(&paths.root).load_all();
    let mut settings = Settings::load(&paths.root);
    // Rex UI G1: the sidebar layout (Left, no tab bars) becomes the default once; a saved
    // Above moves to Left. Not saved here: until the owner changes a setting, adopting again
    // next launch gives the same values, and the first save records the marker, so a later
    // choice of Above stays.
    settings.adopt_rex_layout();
    let scheme = scheme_override().unwrap_or(settings.scheme);
    let icon = startup_variant(settings.app_icon, scheme);
    cx.set_global(StartupIcon(icon));
    // The Dock follows the chosen icon from launch, also while the daemon gate below blocks
    // (as egui sets it at window creation).
    Desktop::current(cx).icon.borrow_mut().set(&(), icon);
    SettingsStore::install(Arc::new(Mutex::new(settings)), paths.root.clone(), cx);
    // ⌘, / the menu open it; it saves `settings.json` after a change.
    crate::settings_window::install(&paths.root, cx);
    let begin = begin(&args, &paths);
    open_main(begin, paths, cx);
}

fn open_main(begin: Begin, paths: Paths, cx: &mut App) {
    let options = main_window_options(cx);
    let task = cx.open_window(options, move |window, cx| {
        cx.new(|cx| Root::new(begin, paths, window, cx))
    });
    cx.spawn(async move |cx| match task.await {
        Ok(handle) => {
            cx.update(|cx| {
                cx.set_global(MainWindow(handle));
                handle
                    .update(cx, |_, window, _| {
                        crate::probe::print_window("main", window)
                    })
                    .ok();
            });
        }
        Err(e) => {
            eprintln!("22nd-gpui: cannot open the window: {e:#}");
            cx.update(quit_app);
        }
    })
    .detach();
    cx.activate(true);
}

/// The window shown only to carry the refusal prompt.
struct Refusal;

impl Render for Refusal {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// Another frontend runs: one small window with the warning, then quit. Also one stderr line
/// and one `22nd.log` line.
fn refuse(paths: &Paths, holder: Option<&str>, cx: &mut App) {
    let detail = instance::busy_message(holder);
    eprintln!("22nd-gpui: {detail}");
    log_line(&paths.root, &detail);
    cx.set_global(Refused(ALREADY_RUNNING.to_owned(), detail.clone()));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(420.), px(160.)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        is_minimizable: false,
        is_resizable: false,
        ..Default::default()
    };
    let task = cx.open_window(options, |_, cx| cx.new(|_| Refusal));
    cx.spawn(async move |cx| {
        let Ok(handle) = task.await else {
            cx.update(quit_app);
            return;
        };
        let handle: AnyWindowHandle = handle.into();
        let answer = cx.update(|cx| {
            handle
                .update(cx, |_, window, cx| {
                    window.prompt(
                        PromptLevel::Warning,
                        ALREADY_RUNNING,
                        Some(&detail),
                        &["Quit"],
                        cx,
                    )
                })
                .ok()
        });
        if let Some(answer) = answer {
            let _ = answer.await;
        }
        cx.update(quit_app);
    })
    .detach();
    cx.activate(true);
}

/// One `unix-seconds message` line in `<root>/22nd.log`, best effort.
fn log_line(root: &std::path::Path, message: &str) {
    use std::io::Write as _;
    let now = twenty2nd_core::models::clock::now_unix();
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("22nd.log"))
        .and_then(|mut f| writeln!(f, "{now} {message}"));
}

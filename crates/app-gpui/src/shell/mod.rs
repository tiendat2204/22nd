//! The workspace shell: the main window's body over [`WorkspaceCore`], as egui's
//! `WorkspaceView` draws it. The frame (`frame_layout_with`): the title cell (traffic lights'
//! room, the sidebar toggle, Doto `22nd`), the tab groups in the main column (their bars the
//! title row while Above; else a title strip with the eye and ⌘), the sidebar, the status line
//! and the ⚙ popover. The core is ticked by the [`pump`], never by `render`; every
//! `Workspace` action goes `command_of` → `core.run_shortcut` → [`effects::apply`].
//!
//! The core is shared with the terminal views (their states are `core.terminal(id)`), as
//! [`SharedCore`]: it is borrowed only for a step and never across a view update.
//!
//! Mount slots for later tasks: the launcher (G7, `pending_launcher`), the dialog band and
//! CHANGES (G8, `pending_changes`) and the accounts hooks (G9b) — see `Shell::render` and
//! `effects`.
//!
//! Rex adopt (A2): the shell turns on `Features::GPUI` in its core; the sidebar is
//! [`crate::activity_view`] while `core.activity_mode()` (G7); the title cell has
//! [`crate::title_tools`]' slot (G8); each pump turn routes notification clicks, plays queued
//! sounds and syncs the Dock badge (G3, G2; see [`pump`]).
//!
//! Glass (G10): each render runs `GlassSync` with `glass_wanted() && supported()` and asks
//! for the next frame until it settles; while see-through, only the sidebar and the title row
//! are the theme's `bg` at `glass_alpha` (the [`Recorder`]'s `chrome_bg`), the main column,
//! the panes and the status line stay opaque. The Dock icon follows
//! `effective(app_icon, scheme)`, set once per change.

pub mod dividers;
pub mod dnd;
pub mod effects;
pub mod empty;
pub mod groups;
pub mod header;
pub mod pane;
pub mod pump;
pub mod quick;
pub mod tab_bar;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, AnyView, App, AppContext as _, Context, Div, Entity, FocusHandle,
    Focusable, Global, InteractiveElement as _, IntoElement, MouseButton, MouseMoveEvent,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, WeakEntity, Window,
};
use twenty2nd_core::accounts::panel::{login_path_probe, AccountsPanel};
use twenty2nd_core::accounts::quota;
use twenty2nd_core::commands::{Command, Platform};
use twenty2nd_core::daemon::wiring::{self, Wiring};
use twenty2nd_core::features::Features;
use twenty2nd_core::geom::{pos2, vec2, Pos2, Rect};
use twenty2nd_core::models::clock::now_unix;
use twenty2nd_core::models::diff::DiffState;
use twenty2nd_core::models::frame::{
    toggle_rect, toggle_slot_room, toggle_tooltip_with, PLACED_LIGHTS_ROOM,
};
use twenty2nd_core::models::group_geom::GroupGeom;
use twenty2nd_core::models::sidebar::{footer_buttons, side_regions, SidebarAction};
use twenty2nd_core::models::tabs::TabAction;
use twenty2nd_core::notify::{NotifyGlue, StatusAction};
use twenty2nd_core::prefs::app_icon::{effective, IconSync};
use twenty2nd_core::prefs::update_check::{self, ReleaseSource, UpdateChecker};
use twenty2nd_core::terminal::colors::TermLook;
use twenty2nd_core::terminal::copy_mode::cancel_notice;
use twenty2nd_core::terminal::input::dropped_skip_notice;
use twenty2nd_core::terminal::links::REFUSED_NOTICE;
use twenty2nd_core::workspace::commands::lock_settings;
use twenty2nd_core::workspace::groups::GroupId;
use twenty2nd_core::workspace::panes::PaneId;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_design::fonts::set_ui_text_size;
use twenty2nd_design::theme::t;
use twenty2nd_design::Rgba;
use twenty2nd_proto::paths::Paths;
use twenty2nd_proto::SessionId;

use crate::color::hsla;
use crate::diff_view::{DiffEvent, DiffView};
use crate::fonts::MONO;
use crate::glass::{failed, Desktop, Glass, Vibrancy};
use crate::keymap::{action_for, all_commands};
use crate::kit::button::Tip;
use crate::kit::measure::GpuiMeasure;
use crate::kit::popover::popover;
use crate::kit::radius::RADIUS_SM;
use crate::kit::spinner::Spinner;
use crate::launcher::{LauncherEvent, LauncherView};
use crate::popover::quota::{PopoverEvent, QuotaPopover};
use crate::settings_store::SettingsStore;
use crate::sidebar::{sidebar, SidebarState};
use crate::terminal::view::{TerminalEvent, TerminalView};
use crate::title_drag::drag_area;
use crate::waker::waker_in;

pub use crate::terminal::view::SharedCore;
use groups::{DividerPlan, Layout, LayoutInput};
use header::HeaderPlan;
use pump::Pump;

/// What the shell starts besides the core: the real ones in the app; tests set a global with
/// no accounts, no network and an inert notifier.
#[derive(Clone)]
pub struct ShellServices {
    /// Claude / Codex accounts and their quota service, when the home directory is known.
    pub accounts: bool,
    /// Where update checks look.
    pub updates: Arc<dyn ReleaseSource>,
    /// Notifications and keep-awake for this data root.
    pub notify: Rc<dyn Fn(&Path) -> NotifyGlue>,
    /// F5: the Quick Terminal's global hotkey.
    pub hotkeys: Rc<dyn crate::quick::Hotkeys>,
    /// Add repo's folder picker (macOS's open panel; tests answer it).
    pub folders: Rc<dyn crate::folder_picker::FolderPicker>,
}

impl Global for ShellServices {}

impl ShellServices {
    /// The app's: accounts, `curl`, and the platform's notifier (G3: `notify_mac`).
    pub fn production() -> ShellServices {
        ShellServices {
            accounts: true,
            updates: Arc::new(update_check::CurlSource::default()),
            // G3: UNUserNotificationCenter inside a bundle, `osascript` outside one.
            notify: Rc::new(crate::notify_mac::start_glue),
            hotkeys: crate::quick::production_hotkeys(),
            folders: Rc::new(crate::folder_picker::SystemFolderPicker),
        }
    }

    /// Nothing outside the process: no accounts, no update source, inert notifications.
    pub fn offline() -> ShellServices {
        ShellServices {
            accounts: false,
            updates: Arc::new(update_check::NoSource),
            notify: Rc::new(|_| NotifyGlue::inert()),
            hotkeys: Rc::new(crate::quick::FakeHotkeys::default()),
            // Every pick is cancelled unless a test queues an answer.
            folders: Rc::new(crate::folder_picker::FakeFolderPicker::default()),
        }
    }
}

/// The Warning when files (not folders) are dropped on the sidebar.
pub const DROP_FILES_NOTICE: &str = "Only folders can be added as repos: files were left out.";

/// What the user did, routed to [`Shell::act`].
#[derive(Debug, Clone)]
pub enum Intent {
    /// A window-wide command from a button (the toggle, the strip's eye).
    Run(Command),
    /// The strip's ⌘ (opens the launcher unless it is open).
    Launcher,
    /// A click on group `GroupId`'s bar.
    Group(GroupId, TabAction),
    /// A pane header button (`Some`) or a press on an unfocused pane.
    PaneClick(GroupId, PaneId, Option<Command>),
    Sidebar(SidebarAction),
    Status(StatusAction),
    /// The status line's diff fact.
    OpenChanges,
    HoverPane(PaneId, bool),
    HoverBar(GroupId, bool),
    /// Scroll group `GroupId`'s strip by this many points.
    ScrollBar(GroupId, f32),
    DividerStart(DividerPlan),
    /// Open (`Some`) or close a narrow bar's `…` menu.
    Menu(Option<GroupId>),
    /// A right-click on a pane header: its menu at that point (`header::pane_menu`).
    PaneMenu(
        gpui::Point<gpui::Pixels>,
        Vec<crate::kit::menu::Entry<Intent>>,
    ),
}

/// The intent sink element callbacks call.
pub type Act = Rc<dyn Fn(Intent, &mut Window, &mut App)>;

/// The shell's own view state between frames.
#[derive(Default)]
pub struct UiState {
    pub hover_pane: Option<PaneId>,
    pub hover_bar: Option<GroupId>,
    /// Each bar's scroll (offset, what it last followed).
    pub offsets: HashMap<GroupId, tab_bar::Scroll>,
    pub divider: Option<DividerPlan>,
    pub menu: Option<GroupId>,
    /// Last frame's groups (drop targeting, G5b).
    pub geoms: Vec<GroupGeom>,
    /// A tab drag is live this frame (hover-only bars show, G5b).
    pub tab_drag: bool,
    /// The pane header's right-click menu (Rex).
    pub pane_menu: crate::kit::menu::MenuSlot<Intent>,
}

impl UiState {
    pub fn offset(&mut self, g: GroupId) -> &mut tab_bar::Scroll {
        self.offsets.entry(g).or_insert((0.0, None))
    }
}

/// One pane as the last frame drew it.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneFrame {
    pub group: GroupId,
    pub pane: PaneId,
    pub session: SessionId,
    pub rect: Rect,
    pub body: Rect,
    pub focused: bool,
    pub fill: Rgba,
    pub level: f32,
    /// The focus outline's colour (`None`: not focused, or the outline is Off).
    pub outline: Option<Rgba>,
    pub header: Option<HeaderPlan>,
}

/// What the last frame drew: the tests' view of the shell (never pixels).
#[derive(Debug, Clone, Default)]
pub struct ShellFrame {
    pub layout: Option<Layout>,
    /// The frame's region fills: (`sidebar`, `title-cell`, `title-row`, `main`, `status`),
    /// rect, colour (translucent only under Glass).
    pub fills: Vec<(String, Rect, Rgba)>,
    /// Window drag regions.
    pub drag: Vec<Rect>,
    /// Every button: (name, rect, tooltip).
    pub buttons: Vec<(String, Rect, Option<String>)>,
    pub panes: Vec<PaneFrame>,
    pub dividers: Vec<(String, Rect)>,
    pub empty: Vec<(Rect, String)>,
    /// The tab drop overlay: its zone and whether it is the insertion mark (G5b).
    pub drop: Option<(Rect, bool)>,
    /// Every text the title cell draws (UX1: none; the version is in Settings → General).
    pub title: Vec<String>,
}

impl ShellFrame {
    pub fn button(&self, name: &str) -> Option<&(String, Rect, Option<String>)> {
        self.buttons.iter().find(|b| b.0 == name)
    }
}

/// The per-frame drawing context: what is recorded, the spinner's phase.
pub struct Recorder {
    pub frame: ShellFrame,
    pub phase: f32,
    pub window_w: f32,
    /// Under Glass, the regions that stay opaque (the main column, the status line); `None`
    /// in Classic.
    pub opaque: Option<[Rect; 2]>,
}

impl Recorder {
    /// The fill behind chrome at `rect` (a tab bar, the title strip): the theme's `bg`, or
    /// nothing under Glass outside the opaque regions, where the title row's tint shows.
    pub fn chrome_bg(&self, rect: Rect) -> Option<Rgba> {
        match self.opaque {
            Some(regions) if !regions.iter().any(|r| r.expand(0.5).contains_rect(rect)) => None,
            _ => Some(t().bg),
        }
    }

    pub fn fill(&mut self, name: &str, rect: Rect, color: Rgba) {
        self.frame.fills.push((name.to_owned(), rect, color));
    }

    pub fn button(&mut self, name: &str, rect: Rect, tip: Option<&str>) {
        self.frame
            .buttons
            .push((name.to_owned(), rect, tip.map(str::to_owned)));
    }

    pub fn drag(&mut self, rect: Rect) {
        self.frame.drag.push(rect);
    }
}

/// An absolutely placed div over `r` (its parent's coordinates).
pub fn place(r: Rect) -> Div {
    div()
        .absolute()
        .left(px(r.min.x))
        .top(px(r.min.y))
        .w(px(r.width().max(0.0)))
        .h(px(r.height().max(0.0)))
}

/// A tooltip view.
pub fn tip(text: SharedString, cx: &mut App) -> AnyView {
    cx.new(|_| Tip(text)).into()
}

pub struct Shell {
    core: SharedCore,
    /// One view per drawn session (its state is `core.terminal(id)`).
    pub views: HashMap<SessionId, Entity<TerminalView>>,
    pub(crate) pump: Pump,
    /// The launcher opened (G7 focuses its field).
    pub pending_launcher: bool,
    /// CHANGES opened, moved or closed (G8 follows `core.changes`).
    pub pending_changes: bool,
    pub(crate) sidebar: SidebarState,
    pub(crate) popover: Entity<QuotaPopover>,
    platform: Platform,
    pub(crate) ui: UiState,
    last: ShellFrame,
    focus: FocusHandle,
    /// The session the keyboard went to last frame.
    keyboard: Option<SessionId>,
    /// Sessions drawn last frame (a pane leaving view hides its find bar).
    drawn: HashSet<SessionId>,
    /// Each view's `Pressed` subscription (dropped with the view).
    view_subs: HashMap<SessionId, Subscription>,
    /// The `…` menu's keyboard focus, and where the keyboard goes back when it closes.
    menu_focus: FocusHandle,
    menu_restore: Option<FocusHandle>,
    renders: u64,
    /// G7: the launcher's view (mounted while `core.launcher` is live).
    launcher: Entity<LauncherView>,
    /// The fire-once command whose chord is being dispatched right now (set by the
    /// keystroke interceptor, taken by `held_chord`).
    typed_chord: Rc<Cell<Option<Command>>>,
    /// G8: the dialog band's fields, and the CHANGES view (it follows `core.changes_gen`).
    band: crate::band::BandFields,
    changes: Option<(Entity<DiffView>, Subscription)>,
    changes_seen: u64,
    /// The window's Glass (G10) and the platform pieces it and the Dock icon go through.
    glass: Glass<dyn Vibrancy<Surface = Window>>,
    desktop: Desktop,
    icon: IconSync,
    /// Glass failed this run and Settings was told (its row hides).
    glass_failed: bool,
    /// The tab being dragged and where it would land (G5b).
    pub(crate) dnd: dnd::DropState,
    /// G7: the Activity list's keyboard focus, and whether the mode was on last frame (on
    /// leaving, keys the list held go back to the focused pane).
    activity_focus: FocusHandle,
    activity_was: bool,
    /// The list should take the keys on the first frame nothing else holds them (set on
    /// entry, by ⌘. in the mode and by a press on the list; cleared when a pane takes them).
    list_wants_keys: bool,
    /// The rows' scroll, and the highlight it last scrolled to.
    activity_scroll: gpui::ScrollHandle,
    activity_scrolled: Option<usize>,
    /// F5: the Quick Terminal's window and hotkey.
    pub(crate) quick: quick::Quick,
    /// Add repo's folder picker, and whether it is showing (a second ask while it shows does
    /// nothing).
    folders: Rc<dyn crate::folder_picker::FolderPicker>,
    picking: bool,
    _subs: Vec<Subscription>,
}

/// Commands a held key must not repeat (egui's `take_commands`): closing pane after pane,
/// opening and closing the launcher, starting agent after agent, undoing close after close,
/// toggling Activity. Only a fresh press counts.
pub fn fires_once(c: Command) -> bool {
    matches!(
        c,
        Command::CloseTab
            | Command::ClosePane
            | Command::OpenLauncher
            | Command::NewClaudeTab
            | Command::NewCodexTab
            // Rex adopt: a held ⇧⌘T would reopen pane after pane, a held ⌘. flicker the
            // sidebar, a held ⇧⌘X flip copy mode on and off.
            | Command::UndoClose
            | Command::ToggleActivity
            | Command::CopyMode
            // G5: a held ⌃⌘F would flip full screen in and out.
            | Command::ToggleFullScreen
            // Rex keys: a held ⌘K would open and close the picker, a held ⇧⌘S flip the
            // layout back and forth.
            | Command::ChangeWorktree
            | Command::ToggleToolbarLayout
    )
}

/// The keystrokes bound now to [`fires_once`] commands, with their command. Read from the live
/// bindings, so a chord rebound by `keybindings.json` (F4) fires once too.
fn once_chords(cx: &App) -> Vec<(gpui::Keystroke, Command)> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    keymap
        .bindings()
        .filter_map(|b| {
            let c = crate::keymap::command_of(b.action()).filter(|c| fires_once(*c))?;
            Some((b.keystrokes().first()?.inner().clone(), c))
        })
        .collect()
}

fn chord_command(chords: &[(gpui::Keystroke, Command)], k: &gpui::Keystroke) -> Option<Command> {
    chords
        .iter()
        .find(|(ks, _)| ks.key == k.key && ks.modifiers == k.modifiers)
        .map(|(_, c)| *c)
}

impl Shell {
    /// The workspace on `wiring`, built as egui's `start_view`: settings, update checker,
    /// epoch source, banner, in-process flag, notifications, and the accounts with their quota
    /// service when there is a home. The backend's wakeup goes to the shell, which repaints
    /// the terminal views; the core's waker runs the pump.
    pub fn new(wiring: Wiring, paths: &Paths, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Wiring {
            backend,
            ws,
            epoch,
            scope,
            banner,
            in_process,
        } = wiring;
        let services = cx
            .try_global::<ShellServices>()
            .cloned()
            .unwrap_or_else(ShellServices::production);
        let store = SettingsStore::global(cx);
        let settings = store.read(cx).shared();
        // Read once: the toggle takes effect next launch.
        let reopen = lock_settings(&settings).reopen_on_launch;
        let waker = waker_in(window, cx, pump::on_wake);
        let mut core = WorkspaceCore::new(
            Arc::clone(&backend),
            ws,
            paths.layout(),
            reopen,
            waker.clone(),
        );
        // Rex adopt: every behaviour the egui app leaves off is on here.
        core.set_features(Features::GPUI);
        core.set_settings(settings, paths.root.clone());
        // F4: `keybindings.json` in the home; its chords replace the default ones.
        core.load_keymap();
        crate::keymap::apply(Arc::clone(&core.keymap), cx);
        // A change made before the shell started (Settings at the daemon gate) is saved by the
        // core now.
        if store.update(cx, |s, _| s.take_unsaved()) {
            core.settings_changed();
        }
        core.set_updates(UpdateChecker::new(Arc::clone(&services.updates)));
        let wake = waker.clone();
        core.start_update_check(now_unix(), move || wake.wake());
        core.set_epoch_source(epoch, scope);
        core.set_banner(banner);
        core.set_in_process(in_process);
        core.set_notify((services.notify)(&paths.root));
        if services.accounts {
            if let Some(home) = wiring::accounts(paths) {
                let probe = login_path_probe();
                let mut panel =
                    AccountsPanel::start(waker.clone(), Arc::clone(&home), probe.clone());
                // One quota thread for the whole run; it wakes the pump when a report lands.
                panel.set_usage(quota::start_service(
                    waker.clone(),
                    paths.root.clone(),
                    home,
                    panel.source().clone(),
                    probe,
                ));
                core.set_accounts(panel);
            }
        }
        let core = SharedCore::new(core);
        // The backend's one wakeup: output and session changes repaint the terminal views.
        let output = waker_in(window, cx, Shell::on_output);
        backend.set_wakeup(Arc::new(move || output.wake()));

        let popover = cx.new(QuotaPopover::new);
        let mut subs = vec![
            // G5b: a drag never outlives the window's activation.
            cx.observe_window_activation(window, Shell::drag_window_activation),
            // A setting changed (Settings, the store): saved after the core's debounce.
            cx.observe(&store, |shell: &mut Shell, store, cx| {
                // The core owns the save from here on.
                store.update(cx, |s, _| s.take_unsaved());
                shell.core.with_mut(|core| {
                    core.settings_changed();
                    // A pump turn sets its timer for the save.
                    core.waker.wake();
                });
                // F5: a changed hotkey is registered again.
                shell.sync_quick_hotkey();
                cx.notify();
            }),
            // Account actions from the ⚙ popover run on the panel (an unsubscribed owner
            // would lose them: the popover only emits).
            cx.subscribe_in(&popover, window, Shell::on_popover),
        ];
        let saved = core.clone();
        subs.push(cx.on_app_quit(move |_, _| {
            // A layout or settings change still inside its debounce is on disk for the next
            // launch (the core's `Drop` order: the layout, then the settings).
            saved.with_mut(|c| {
                if c.changed_at.is_some() {
                    c.save_now();
                }
                if c.settings_changed_at.is_some() {
                    c.save_settings_now();
                }
            });
            async {}
        }));
        install_hooks(&core, cx);
        // G7: the launcher, and its effects applied here.
        let launcher = {
            let core = core.clone();
            cx.new(|cx| LauncherView::new(core, cx))
        };
        subs.push(cx.subscribe_in(
            &launcher,
            window,
            |shell: &mut Shell, _, ev: &LauncherEvent, window, cx| match ev {
                LauncherEvent::Applied(fx) => effects::apply(shell, fx.clone(), window, cx),
            },
        ));
        // A held key repeats its key-down, and gpui runs a binding before any key listener
        // could see `is_held`. So a fire-once chord typed in this window is noted here; its
        // action then passes the key on, and `held_chord` (the root's capture listener, which
        // sees `is_held`) runs it once. This relies on two gpui invariants (rev ce8287d,
        // `Window::dispatch_key_event`): keystroke interceptors run before the bindings are
        // matched, and an action handler that propagates lets the key event go on to the key
        // listeners, the root's capture listener first. The note is cleared at the end of the
        // effect cycle, so it never outlives its key (a later menu command runs as usual).
        let typed: Rc<Cell<Option<Command>>> = Rc::default();
        let main = window.window_handle();
        {
            let typed = Rc::clone(&typed);
            subs.push(cx.intercept_keystrokes(move |ev, window, cx| {
                let c = chord_command(&once_chords(cx), &ev.keystroke);
                typed.set(c.filter(|_| window.window_handle() == main));
                let typed = Rc::clone(&typed);
                cx.defer(move |_| typed.set(None));
            }));
        }
        // F5: the Quick Terminal's hotkey presses toggle it (registered below, from the
        // setting).
        let (presses, mut pressed) = futures::channel::mpsc::unbounded();
        if let Err(e) = services.hotkeys.listen(presses) {
            eprintln!("22nd-gpui: Quick Terminal hotkey: {e}");
        }
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while pressed.next().await.is_some() {
                if this.update(cx, |shell, cx| shell.toggle_quick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let desktop = Desktop::current(cx);
        // The first turn starts the workspace (the snapshot, the start gate).
        cx.spawn_in(window, async move |this, cx| {
            this.update_in(cx, pump::turn).ok();
        })
        .detach();
        // Rex adopt (G3): a notification click wakes the pump, which delivers it.
        let mut pump = Pump::default();
        pump.clicks = crate::notify_mac::Clicks::for_app(waker.clone(), cx);
        // G3: the platform's notification clicks go to the bridge; sounds to the speaker.
        crate::notify_mac::listen(&pump.clicks, cx);
        pump.sounds = crate::sound::Player::for_app(cx);
        // Rex adopt (G2, X1g): the Dock badge's sink, before the first turn shows a count.
        pump.badge.attach(Box::new(Rc::clone(&desktop.badge)));
        let mut shell = Shell {
            core,
            views: HashMap::new(),
            pump,
            pending_launcher: false,
            pending_changes: false,
            sidebar: SidebarState::default(),
            popover,
            platform: Platform::CURRENT,
            ui: UiState::default(),
            last: ShellFrame::default(),
            focus: cx.focus_handle(),
            keyboard: None,
            drawn: HashSet::new(),
            view_subs: HashMap::new(),
            menu_focus: cx.focus_handle(),
            menu_restore: None,
            renders: 0,
            launcher,
            typed_chord: typed,
            band: crate::band::BandFields::new(cx),
            changes: None,
            changes_seen: 0,
            glass: Glass::new((desktop.vibrancy)()),
            desktop,
            icon: IconSync::default(),
            glass_failed: false,
            dnd: dnd::DropState::default(),
            activity_focus: cx.focus_handle(),
            activity_was: false,
            list_wants_keys: false,
            activity_scroll: gpui::ScrollHandle::new(),
            activity_scrolled: None,
            quick: quick::Quick::new(Rc::clone(&services.hotkeys)),
            folders: Rc::clone(&services.folders),
            picking: false,
            _subs: subs,
        };
        shell.sync_quick_hotkey();
        shell
    }

    /// The core held for reading (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn core(&self) -> std::cell::Ref<'_, WorkspaceCore> {
        self.core.peek()
    }

    /// The core held for writing (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn core_mut(&self) -> std::cell::RefMut<'_, WorkspaceCore> {
        self.core.peek_mut()
    }

    /// The shared core (the terminal views' states live there): see [`SharedCore`]'s rule.
    pub fn shared_core(&self) -> SharedCore {
        self.core.clone()
    }

    /// What the last frame drew.
    pub fn last_frame(&self) -> &ShellFrame {
        &self.last
    }

    /// Frames rendered (flat while idle).
    pub fn render_count(&self) -> u64 {
        self.renders
    }

    /// Pump turns so far.
    pub fn pump_turns(&self) -> u64 {
        self.pump.turns
    }

    pub fn ui(&self) -> &UiState {
        &self.ui
    }

    /// The sidebar's right-click menu is open.
    pub fn sidebar_menu_open(&self) -> bool {
        self.sidebar.menu_open()
    }

    /// The pane header menu's entries while it is open (empty when closed).
    pub fn pane_menu_labels(&self) -> Vec<String> {
        self.ui.pane_menu.labels()
    }

    pub fn popover(&self) -> &Entity<QuotaPopover> {
        &self.popover
    }

    /// The session the keyboard goes to (its view has the caller's focus).
    pub fn keyboard_session(&self) -> Option<SessionId> {
        self.keyboard
    }

    /// The Dock icon for the owner's pick in the current scheme (once per change).
    pub(crate) fn sync_icon(&mut self) {
        let want = effective(self.core.with(|c| c.prefs.app_icon), t().dark);
        let sink = Rc::clone(&self.desktop.icon);
        self.icon.sync(&(), want, &mut *sink.borrow_mut());
    }

    /// One frame's Glass step: returns whether the chrome is see-through this frame. Asks for
    /// the next frame until the change has settled, and tells Settings once when applying
    /// failed (its Glass row hides).
    fn sync_glass(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let wanted = self.core.with(|c| c.glass_wanted());
        let more = self.glass.frame(window, wanted, t());
        let see_through = self.glass.see_through();
        self.core.with_mut(|c| c.set_glass(see_through));
        if more {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        if failed() && !self.glass_failed {
            self.glass_failed = true;
            cx.defer(crate::settings_window::refresh);
        }
        see_through
    }

    /// Output or session changes: the terminal views draw again.
    fn on_output(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        for view in self.views.values() {
            view.update(cx, |_, cx| cx.notify());
        }
        self.quick.wake(cx);
    }

    /// Drop the views of `removed` sessions (the core dropped their states); true when any
    /// went.
    pub(crate) fn drop_views(&mut self, removed: &[SessionId]) -> bool {
        let before = self.views.len();
        for id in removed {
            self.views.remove(id);
            self.view_subs.remove(id);
        }
        self.views.len() != before
    }

    /// Where the ⚙ popover hangs: the sidebar's gear.
    pub(crate) fn gear_anchor(&self) -> gpui::Bounds<gpui::Pixels> {
        let frame = self.core.with(|c| c.frame().frame);
        effects::bounds(footer_buttons(side_regions(frame.sidebar).foot).0)
    }

    fn on_popover(
        &mut self,
        _: &Entity<QuotaPopover>,
        ev: &PopoverEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use twenty2nd_core::accounts::view::AccountAction;
        use twenty2nd_core::settings_nav::Page;
        match ev {
            PopoverEvent::Act(a) => self.core.with_mut(|c| c.accounts.act(a.clone())),
            PopoverEvent::Refresh => self
                .core
                .with_mut(|c| c.accounts.act(AccountAction::Refresh)),
            PopoverEvent::Manage => {
                cx.defer(|cx| crate::settings_window::open(cx, Some(Page::Accounts)))
            }
            PopoverEvent::OpenGeneral => {
                cx.defer(|cx| crate::settings_window::open(cx, Some(Page::General)))
            }
            PopoverEvent::OpenSettings => cx.defer(|cx| crate::settings_window::open(cx, None)),
        }
        cx.notify();
    }

    /// A press in session `session`'s pane: it takes the focus (the view took the keyboard).
    fn pane_pressed(&mut self, session: SessionId, cx: &mut Context<Self>) {
        // G7: the pane took the keys; a pending hand-over to the Activity list is off.
        self.list_wants_keys = false;
        let hit = self
            .last
            .panes
            .iter()
            .find(|p| p.session == session)
            .map(|p| (p.group, p.pane, p.focused));
        if let Some((group, pane, false)) = hit {
            self.core.with_mut(|c| c.pane_clicked(group, pane, None));
            cx.notify();
        }
    }

    /// E4: files were dropped on a pane. When their paths went in (`typed`, after the pane's
    /// `Pressed`), close what an outside press would: a drop has no mouse-down, so the
    /// launcher's, the ⚙ popover's and the menus' `on_mouse_down_out` never ran, and they
    /// would keep the keys from the pane that now has the focus. Refused names leave a
    /// warning in the status line.
    fn files_dropped(
        &mut self,
        typed: bool,
        skipped: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if typed {
            self.launcher.update(cx, |l, cx| l.close(cx));
            self.popover.update(cx, |p, _| p.close());
            self.sidebar.close_menu(window, cx);
            self.ui.pane_menu.close(window, cx);
            self.set_menu(None, window, cx);
        }
        if let Some(text) = dropped_skip_notice(skipped) {
            self.warn(text, cx);
        }
        cx.notify();
    }

    /// G3: ⌘ pressed or released, wherever the keyboard is (the event follows the focus, so
    /// the pane under the pointer may not hear it): every pane's link underline follows
    /// (review M1). A pane the pointer is not over looks nothing up.
    fn modifiers_changed(
        &mut self,
        ev: &gpui::ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pos = window.mouse_position();
        let cmd = ev.modifiers.platform;
        for view in self.views.values() {
            view.update(cx, |v, cx| v.refresh_link(pos, cmd, cx));
        }
    }

    /// G3: ask in the dialog band before opening `url` (a `file://` or `mailto:` link the
    /// user ⌘-clicked); the band's action opens it (`band_act`).
    fn ask_open_link(&mut self, url: String, cx: &mut Context<Self>) {
        self.core.with_mut(|c| c.ask_open_link(url));
        cx.notify();
    }

    /// Add repo: show the folder picker; the folders chosen are added as the band's Enter
    /// would add a path (`core.add_picked_repos`), a cancel adds nothing. The answer comes
    /// later, so it is applied in a spawned update, never inside a `SharedCore` step.
    pub fn pick_folders(&mut self, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        let picked = self.folders.pick(cx);
        cx.spawn(async move |this, cx| {
            let paths = picked.await.ok().and_then(Result::ok).flatten();
            this.update(cx, |shell, cx| {
                shell.folders_picked(paths.unwrap_or_default(), cx)
            })
            .ok();
        })
        .detach();
    }

    /// The picker answered (or folders were dropped on the sidebar): add them.
    fn folders_picked(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        self.picking = false;
        if !paths.is_empty() {
            self.core.with_mut(|c| {
                c.add_picked_repos(paths);
                // The pump polls the adds; the jobs wake it as each lands.
                c.waker.wake();
            });
        }
        cx.notify();
    }

    /// Items dropped from Finder on the sidebar: each folder is added as a picked one. Files
    /// are left out with a Warning (git's check would add the folder holding them).
    pub(crate) fn folders_dropped(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let (folders, files): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| p.is_dir());
        if !files.is_empty() {
            self.warn(DROP_FILES_NOTICE.to_owned(), cx);
        }
        if folders.is_empty() {
            return;
        }
        self.core.with_mut(|c| {
            c.add_picked_repos(folders);
            c.waker.wake();
        });
        cx.notify();
    }

    /// Show `text` as a Warning notice.
    fn warn(&mut self, text: String, cx: &mut Context<Self>) {
        self.core.with_mut(|c| {
            c.info_message = None;
            c.message = Some(text);
        });
        cx.notify();
    }

    /// Carry out `intent`.
    pub fn act(&mut self, intent: Intent, window: &mut Window, cx: &mut Context<Self>) {
        // The shell's own view state first (no core).
        match intent {
            Intent::HoverPane(p, on) => {
                let next = if on {
                    Some(p)
                } else if self.ui.hover_pane == Some(p) {
                    None
                } else {
                    self.ui.hover_pane
                };
                if next != self.ui.hover_pane {
                    self.ui.hover_pane = next;
                    cx.notify();
                }
                return;
            }
            Intent::HoverBar(g, on) => {
                let next = if on {
                    Some(g)
                } else if self.ui.hover_bar == Some(g) {
                    None
                } else {
                    self.ui.hover_bar
                };
                if next != self.ui.hover_bar {
                    self.ui.hover_bar = next;
                    cx.notify();
                }
                return;
            }
            Intent::ScrollBar(g, d) => {
                let s = self.ui.offset(g);
                s.0 = (s.0 + d).max(0.0);
                cx.notify();
                return;
            }
            Intent::DividerStart(d) => {
                self.ui.divider = Some(d);
                return;
            }
            Intent::Menu(g) => {
                self.set_menu(g, window, cx);
                return;
            }
            Intent::PaneMenu(at, entries) => {
                self.ui.pane_menu.open_at(at, entries, window, cx);
                cx.notify();
                return;
            }
            _ => {}
        }
        if let Intent::Group(..) = intent {
            self.set_menu(None, window, cx);
        }
        let fx = self.core.with_mut(|core| match intent {
            Intent::Run(cmd) => (!core.epoch_pending).then(|| core.run(cmd)),
            Intent::Launcher => (!core.epoch_pending && core.launcher.is_none())
                .then(|| core.run(Command::OpenLauncher)),
            Intent::Group(g, a) => Some(core.group_action(g, a)),
            Intent::PaneClick(g, p, cmd) => Some(core.pane_clicked(g, p, cmd)),
            Intent::Sidebar(a) => (!core.epoch_pending).then(|| core.sidebar_action(a)),
            Intent::Status(a) => {
                core.notify_status_actions(&[a]);
                None
            }
            Intent::OpenChanges => {
                let gen = core.changes_gen;
                core.open_changes();
                Some(twenty2nd_core::workspace::Effects {
                    toggle_changes: core.changes_gen != gen,
                    ..Default::default()
                })
            }
            Intent::HoverPane(..)
            | Intent::HoverBar(..)
            | Intent::ScrollBar(..)
            | Intent::DividerStart(_)
            | Intent::Menu(_)
            | Intent::PaneMenu(..) => None,
        });
        if let Some(fx) = fx {
            effects::apply(self, fx, window, cx);
        }
        cx.notify();
    }

    /// G7: an Activity list key or click. Enter and a click on a row jump to the row's pane
    /// and hand it the keys (so a blocked prompt can be answered at once); the mode stays,
    /// and ⌘. or a press on the list gives the list the keys back. Esc leaves the mode (the
    /// next frame gives the keys back to the focused pane).
    fn activity_act(
        &mut self,
        intent: crate::activity_view::ActivityIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::activity_view::ActivityIntent;
        let jumped = self.core.with_mut(|core| match intent {
            ActivityIntent::Move(dir) => {
                core.activity_move(dir);
                false
            }
            ActivityIntent::Enter => core.activity_enter(),
            ActivityIntent::Open(id) => core.activity_open(id),
            ActivityIntent::Leave => {
                core.leave_activity();
                false
            }
            ActivityIntent::Focus => false,
        });
        match intent {
            ActivityIntent::Focus => {
                self.list_wants_keys = true;
            }
            ActivityIntent::Enter | ActivityIntent::Open(_) if jumped => {
                // The list lets go; `sync_focus` gives the pane the keys.
                self.list_wants_keys = false;
                self.keyboard = None;
                if self.activity_focus.is_focused(window) {
                    window.blur(cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// Open a narrow bar's `…` menu (it takes the keyboard, so Esc closes it) or close it
    /// (the keyboard goes back where it was).
    fn set_menu(&mut self, g: Option<GroupId>, window: &mut Window, cx: &mut Context<Self>) {
        match g {
            Some(_) => {
                if self.ui.menu.is_none() {
                    self.menu_restore = window.focused(cx);
                }
                self.ui.menu = g;
                window.focus(&self.menu_focus, cx);
            }
            None => {
                if self.ui.menu.take().is_some() && self.menu_focus.is_focused(window) {
                    match self.menu_restore.take() {
                        Some(back) => window.focus(&back, cx),
                        None => window.blur(cx),
                    }
                }
            }
        }
        cx.notify();
    }

    /// A key chord's command (the `Workspace` actions), held while a dialog or an accounts
    /// band has the keys; the core holds it while the epoch is unknown or the launcher is
    /// open.
    fn shortcut(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        if self.typed_chord.get() == Some(command) {
            // Its key goes on to `held_chord`, which knows whether it is held.
            cx.propagate();
            return;
        }
        // G7: ⌘. in Activity mode while a pane has the keys gives them to the list (it
        // leaves the mode only from the list). G36: only while the list can take them now;
        // with CHANGES, the ⚙ popover or a menu holding them, ⌘. leaves the mode.
        if command == Command::ToggleActivity {
            let (on, hidden) = self.core.with(|c| (c.activity_mode(), c.sidebar_hidden()));
            if on && !hidden && !self.activity_focus.is_focused(window) && self.keys_unclaimed(cx) {
                self.list_wants_keys = true;
                cx.notify();
                return;
            }
        }
        let fx = self.core.with_mut(|core| {
            (core.dialog.is_none() && !core.accounts_band_here())
                .then(|| core.run_shortcut(command))
        });
        if command == Command::ToggleActivity && self.core.with(|c| c.activity_mode()) {
            self.list_wants_keys = true;
        }
        if let Some(fx) = fx {
            effects::apply(self, fx, window, cx);
        }
    }

    /// A fire-once chord (see [`fires_once`]) typed in this window, passed on by its action:
    /// a fresh press runs as the shortcut, a held key's repeats do nothing.
    fn held_chord(&mut self, ev: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = self.typed_chord.take() else {
            return;
        };
        if chord_command(&once_chords(cx), &ev.keystroke) != Some(command) {
            return;
        }
        cx.stop_propagation();
        if !ev.is_held {
            self.shortcut(command, window, cx);
        }
    }

    /// The launcher's view (tests read its field and rectangles).
    pub fn launcher(&self) -> &Entity<LauncherView> {
        &self.launcher
    }

    fn divider_moved(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.ui.divider.clone() else {
            return;
        };
        if ev.pressed_button != Some(MouseButton::Left) {
            self.ui.divider = None;
            return;
        }
        let pos = Pos2::new(f32::from(ev.position.x), f32::from(ev.position.y));
        self.core.with_mut(|core| dividers::drag_to(core, &d, pos));
        cx.notify();
    }

    /// Make sure every drawn session has its state and view, with the pane's look.
    fn sync_views(
        &mut self,
        layout: &Layout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> HashSet<SessionId> {
        let mut drawn = HashSet::new();
        let mut make = Vec::new();
        let platform = self.platform;
        let (views, view_subs, last_drawn) = (&mut self.views, &mut self.view_subs, &self.drawn);
        let backend = self.core.with_mut(|core| {
            let prefs = core.prefs;
            let look = TermLook {
                font_size: prefs.font_size,
                improve_contrast: prefs.improve_contrast,
                cursor: prefs.cursor_style,
                blink: prefs.cursor_blink,
            };
            for g in &layout.groups {
                let groups::Body::Panes(panes, _) = &g.content else {
                    continue;
                };
                for p in panes.iter().filter(|p| !p.provisional) {
                    // A state and its view are made together: a state the core dropped and
                    // made again never meets an older view.
                    if core.terminal(p.session).is_none() {
                        views.remove(&p.session);
                        view_subs.remove(&p.session);
                    }
                    let state = core.terminal_or_insert(p.session, platform);
                    state.set_pane(p.fill, p.level, p.pad);
                    state.set_look(look);
                    state.copy_on_select = prefs.copy_on_select;
                    state.links_open_apps = prefs.links_open_apps;
                    drawn.insert(p.session);
                    if !views.contains_key(&p.session) {
                        make.push(p.session);
                    }
                }
            }
            // A pane that left the screen hides its find bar (FindBar::hidden's contract) and
            // leaves copy mode (F3).
            for gone in last_drawn.difference(&drawn) {
                if let Some(st) = core.terminal_mut(*gone) {
                    if let Some(f) = st.find.as_mut() {
                        f.hidden();
                    }
                    st.copy = None;
                }
            }
            Arc::clone(&core.scoped)
        });
        for id in make {
            let core = self.core.clone();
            let backend = Arc::clone(&backend);
            let view = cx.new(|cx| TerminalView::in_core(core, backend, id, cx));
            let sub = cx.subscribe_in(
                &view,
                window,
                move |shell: &mut Shell, _, ev, window, cx| match ev {
                    TerminalEvent::Pressed => shell.pane_pressed(id, cx),
                    TerminalEvent::Dropped { typed, skipped } => {
                        shell.files_dropped(*typed, *skipped, window, cx)
                    }
                    // The header's COPY mark.
                    TerminalEvent::CopyMode => cx.notify(),
                    TerminalEvent::CopyCancelled(why) => shell.warn(cancel_notice(*why), cx),
                    TerminalEvent::PasteRefused(why) => shell.warn(why.notice(), cx),
                    // G3: a `file://` / `mailto:` link: ask in the band, or say it is off.
                    TerminalEvent::AskOpenLink(url) => shell.ask_open_link(url.clone(), cx),
                    TerminalEvent::LinkRefused => shell.warn(REFUSED_NOTICE.to_owned(), cx),
                },
            );
            self.view_subs.insert(id, sub);
            self.views.insert(id, view);
        }
        drawn
    }

    /// Give the keyboard to the focused pane's view (no dialog, band, launcher, popover or
    /// menu has it), taking the window's focus when the pane focus moved or nothing in the
    /// shell holds it.
    fn sync_focus(&mut self, layout: &Layout, window: &mut Window, cx: &mut Context<Self>) {
        // A menu whose owner is no longer drawn has lost its Esc and outside-click handlers:
        // close it, or it would keep the keyboard from every pane. The `…` menu goes when its
        // group or the group's overflow button does (the bar widened); the sidebar's
        // right-click menu goes when the sidebar is hidden.
        if let Some(g) = self.ui.menu {
            let shown = layout
                .groups
                .iter()
                .find(|x| x.id == g)
                .and_then(|x| x.bar.as_ref())
                .is_some_and(|bar| bar.more.is_some());
            if !shown {
                self.set_menu(None, window, cx);
            }
        }
        if layout.sidebar_hidden && self.sidebar.menu_open() {
            self.sidebar.close_menu(window, cx);
        }
        let activity = self
            .core
            .with(|core| core.activity_mode() && !layout.sidebar_hidden);
        // G7: entering Activity mode asks for the keys for the list; leaving it while the
        // list held them gives them back to the focused pane.
        if activity && !self.activity_was {
            self.list_wants_keys = true;
        }
        if !activity {
            self.list_wants_keys = false;
            // The next entry scrolls to its highlight afresh.
            self.activity_scrolled = None;
            if self.activity_was && self.activity_focus.is_focused(window) {
                self.keyboard = None;
                window.blur(cx);
            }
        }
        self.activity_was = activity;
        let unclaimed = self.keys_unclaimed(cx);
        // The list takes them on the first frame nothing else holds them.
        if activity && self.list_wants_keys && unclaimed {
            self.list_wants_keys = false;
            window.focus(&self.activity_focus, cx);
        }
        let keyboard = unclaimed && !(activity && self.activity_focus.is_focused(window));
        let focused = layout
            .groups
            .iter()
            .filter_map(|g| match &g.content {
                groups::Body::Panes(p, _) => Some(p),
                groups::Body::Empty(_) => None,
            })
            .flatten()
            .find(|p| p.focused && !p.provisional)
            .map(|p| p.session)
            .filter(|_| keyboard);
        for (id, view) in &self.views {
            let want = Some(*id) == focused;
            if view.read(cx).is_focused() != want {
                view.update(cx, |v, cx| v.set_focused(want, cx));
            }
        }
        if let Some(view) = focused.and_then(|s| self.views.get(&s)) {
            let handle = view.read(cx).focus_handle(cx);
            let current = window.focused(cx);
            let on_other_terminal = self
                .views
                .values()
                .any(|v| Some(v.read(cx).focus_handle(cx)) == current);
            let moved = self.keyboard != focused;
            if !handle.is_focused(window)
                && (moved || on_other_terminal || !self.focus.contains_focused(window, cx))
            {
                window.focus(&handle, cx);
            }
        }
        // No pane to type into (no repo yet, the worktree's last tab closed) and nothing in the shell holds
        // the keys (the window's root has them, whose context has no workspace chords): the
        // shell takes them, so its chords still act (⌘O on a first launch). A pane that
        // appears later takes them back (`moved` above).
        if focused.is_none() && keyboard && !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        self.keyboard = focused;
    }

    /// Nothing but a pane or the Activity list wants the keys: no dialog, accounts band,
    /// launcher, ⚙ popover, menu or CHANGES holds them.
    fn keys_unclaimed(&self, cx: &App) -> bool {
        let free = self.core.with(|core| {
            core.dialog.is_none() && !core.accounts_band_here() && core.launcher.is_none()
        });
        free && !self.popover.read(cx).is_open()
            && !self.sidebar.menu_open()
            && !self.ui.pane_menu.is_open()
            && self.ui.menu.is_none()
            && self.changes.is_none()
    }

    /// The title cell, as Rex's (UX1): the traffic lights' room and the sidebar toggle centred
    /// on their row; no wordmark, no version (Settings → General shows it); with the sidebar
    /// shown, the eye / ⌘ / + at its right edge (G8). The rest drags the window.
    fn title_cell(
        &self,
        layout: &Layout,
        act: &Act,
        chrome: Rgba,
        rec: &mut Recorder,
    ) -> AnyElement {
        let theme = t();
        let cell = layout.frame.title_cell;
        let hidden = layout.sidebar_hidden;
        let toggle = toggle_rect(toggle_slot_room(
            &layout.frame,
            self.platform,
            PLACED_LIGHTS_ROOM,
        ));
        // Rex keys: the effective chord (⌘/ by default).
        let key = self
            .core
            .with(|c| c.keymap.hint(self.platform, Command::ToggleSidebar));
        let tip = toggle_tooltip_with(hidden, &key);
        // Rex layout (G2): with the sidebar hidden the cell floats over the top-left pane
        // (no fill, no rules); with it shown the cell is the sidebar's top, with no rule under.
        let floating = layout.rex_frame && hidden;
        let mut out: Vec<AnyElement> = Vec::new();
        if !floating {
            rec.fill("title-cell", cell, chrome);
            out.push(place(cell).bg(hsla(chrome)).into_any_element());
        }
        // The drag areas around the toggle and the eye / ⌘ / + (never under them).
        let tools = layout.title_tools.as_ref().map(|tt| tt.span());
        let after_toggle = tools.map_or(cell.max.x, |t| t.min.x);
        for r in [
            Rect::from_min_max(cell.min, pos2(toggle.min.x, cell.max.y)),
            Rect::from_min_max(
                pos2(toggle.max.x, cell.min.y),
                pos2(after_toggle, cell.max.y),
            ),
            tools.map_or(Rect::NOTHING, |t| {
                Rect::from_min_max(pos2(t.max.x, cell.min.y), cell.max)
            }),
        ] {
            if r.is_positive() {
                rec.drag(r);
                out.push(drag_area(place(r)).into_any_element());
            }
        }
        // Rules right and bottom (the Rex layout keeps only the sidebar's right rule).
        let rules = [
            (!floating).then(|| {
                Rect::from_min_size(pos2(cell.max.x - 1.0, cell.min.y), vec2(1.0, cell.height()))
            }),
            (!layout.rex_frame).then(|| {
                Rect::from_min_size(pos2(cell.min.x, cell.max.y - 1.0), vec2(cell.width(), 1.0))
            }),
        ];
        for r in rules.into_iter().flatten() {
            out.push(place(r).bg(hsla(theme.rule)).into_any_element());
        }
        // Rex (G11): the toggle, then the eye / ⌘ / + at the cell's right edge.
        out.push(crate::title_tools::toggle(toggle, tip, act, rec));
        out.extend(crate::title_tools::render(layout, act, rec));
        div()
            .absolute()
            .size_full()
            .children(out)
            .into_any_element()
    }

    /// A narrow bar's `…` menu: its buttons as rows.
    fn bar_menu(&self, layout: &Layout, act: &Act) -> Option<AnyElement> {
        let g = self.ui.menu?;
        let bar = layout.groups.iter().find(|x| x.id == g)?.bar.as_ref()?;
        let more = bar.more?;
        let theme = t();
        let mut list = div()
            .track_focus(&self.menu_focus)
            .flex()
            .flex_col()
            .p(px(crate::kit::popover::PAD))
            .min_w(px(220.));
        for tool in &bar.tools {
            let a = act.clone();
            let action = tool.action;
            let name = format!("bar-menu-{}-{}", g.0, tab_bar::tool_name(action));
            let hover = hsla(theme.surface);
            list = list.child(
                div()
                    .id(SharedString::from(name.clone()))
                    .debug_selector(|| name.clone())
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(RADIUS_SM))
                    .font_family(MONO)
                    .text_size(px(12.5))
                    .text_color(hsla(theme.fg))
                    .hover(move |s| s.bg(hover))
                    .on_click(move |_, window, cx| a(Intent::Group(g, action), window, cx))
                    .child(tool.tip.clone()),
            );
        }
        let a = act.clone();
        Some(
            popover(effects::bounds(more), list)
                .on_dismiss(move |window, cx| a(Intent::Menu(None), window, cx))
                .into_any_element(),
        )
    }
}

/// The Settings window's hooks over this core.
fn install_hooks(core: &SharedCore, cx: &mut App) {
    use crate::settings_window::hooks::SettingsHooks;
    let (c1, c2, c3, c4, c5, c6, c7) = (
        core.clone(),
        core.clone(),
        core.clone(),
        core.clone(),
        core.clone(),
        core.clone(),
        core.clone(),
    );
    cx.set_global(SettingsHooks {
        daemon_row: Box::new(move |_| c1.with(|c| c.daemon_row())),
        update_state: Box::new(move |_| c2.with(|c| c.updates.state())),
        check_updates_now: Rc::new(move |channel, _| {
            c3.with(|core| {
                let waker = core.waker.clone();
                core.updates
                    .check(channel, now_unix(), move || waker.wake());
            })
        }),
        notify_chip: Box::new(move |_| c4.with(|c| c.notify.chip())),
        notify_config: Box::new(move |_| c7.with(|c| c.notify.config().clone())),
        // G35: a pump turn at once, so the Dock badge follows a changed matrix now.
        notify: Rc::new(move |edit, _| {
            c5.with_mut(|c| {
                c.notify.update_config(edit);
                c.waker.wake();
            })
        }),
        // Settings changed page or closed: a pump turn runs `settings_shown` at once.
        shown_changed: Rc::new(move |_| c6.with(|c| c.waker.wake())),
        accounts: accounts_hook(core),
    });
}

/// G9b: the Settings Accounts page runs its steps on the core's panel, borrowed for the step
/// only; an action wakes the pump, whose turn polls the panel (a login opens its tab there and
/// brings this window forward).
fn accounts_hook(core: &SharedCore) -> crate::settings_window::hooks::AccountsFn {
    let core = core.clone();
    // `f` only touches the panel (the page copies out what it draws): nothing gpui runs inside.
    Rc::new(move |f, wake, _| {
        let waker = core.with_mut(|c| {
            f(&mut c.accounts);
            c.waker.clone()
        });
        if wake {
            waker.wake();
        }
    })
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // G11: the probe times the shell's own work (the layout pass and the element tree).
        let started = crate::probe::start();
        let frame = self.render_frame(window, cx);
        crate::probe::shell_rendered(started);
        frame
    }
}

impl Shell {
    fn render_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        crate::probe::count(crate::probe::Site::Shell);
        let theme = t();
        let size = window.viewport_size();
        let win = Rect::from_min_size(
            Pos2::ZERO,
            vec2(f32::from(size.width), f32::from(size.height)),
        );
        let this: WeakEntity<Shell> = cx.entity().downgrade();
        let act: Act = Rc::new(move |intent, window, cx| {
            this.update(cx, |s, cx| s.act(intent, window, cx)).ok();
        });
        // The layout pass: the frame cache is written here, the sidebar's reveal taken once.
        let platform = self.platform;
        self.ui.tab_drag = cx.has_active_drag();
        let ui = &mut self.ui;
        let (layout, side_model, status_model, activity, (side_list, tab_status)) =
            self.core.with_mut(|core| {
                core.refresh_prefs();
                set_ui_text_size(core.prefs.ui_text_size);
                let now = Instant::now();
                let input = LayoutInput {
                    window: win,
                    platform,
                    measure: &GpuiMeasure(window),
                    now: core.clock(now),
                    now_unix: now_unix(),
                };
                let layout = groups::plan(core, &input, ui);
                let model = core.sidebar_model();
                // G3: the Rex sidebar's list (it reads the reveal before it is taken).
                let side_list = core.side_list();
                core.take_reveal();
                let (h, m, _) = twenty2nd_core::models::clock::local_time();
                let status = core.status_line_model(&model, now_unix(), (h, m));
                // G1: the sidebar rows' pie, still marks, mute and blocked messages.
                let tab_status = crate::tab_status::side_rows(core, &side_list);
                // G7: the Activity rows (aged on the run clock) and the highlighted one.
                let activity = core.activity_mode().then(|| {
                    let rows = core.activity_list(core.clock(now));
                    let highlight = core.activity_highlight_in(&rows);
                    (rows, highlight, core.focused_session_now())
                });
                (layout, model, status, activity, (side_list, tab_status))
            });
        // G8: CHANGES replaces the groups while open (their panes are not drawn).
        let changes_open = self.sync_changes(cx);
        let drawn = if changes_open {
            HashSet::new()
        } else {
            self.sync_views(&layout, window, cx)
        };
        self.drawn = drawn;
        self.sync_focus(&layout, window, cx);
        let see_through = self.sync_glass(window, cx);
        self.sync_icon();
        let chrome = crate::glass::chrome_fill(theme, see_through);
        self.sync_band(window, cx);

        let phase = cx.default_global::<Spinner>().phase(Instant::now());
        let mut rec = Recorder {
            frame: ShellFrame::default(),
            phase,
            window_w: win.width(),
            opaque: see_through.then_some([layout.frame.main, layout.frame.status]),
        };
        let mut children: Vec<AnyElement> = Vec::new();
        // The main column on the window background (the gaps show it). Under Glass the title
        // row is the translucent chrome and only the main column below it is opaque.
        if see_through {
            children.push(
                place(layout.frame.tabbar)
                    .bg(hsla(chrome))
                    .into_any_element(),
            );
            children.push(
                place(layout.frame.main)
                    .bg(hsla(theme.window))
                    .into_any_element(),
            );
        } else {
            children.push(
                place(layout.column)
                    .bg(hsla(theme.window))
                    .into_any_element(),
            );
        }
        rec.fill("title-row", layout.frame.tabbar, chrome);
        rec.fill("main", layout.frame.main, theme.window);
        if let Some(strip) = layout.strip.as_ref().filter(|_| !changes_open) {
            children.push(tab_bar::strip_element(strip, &act, &mut rec));
        }
        let outline = self.core.with(|c| c.prefs.active_outline);
        for g in layout.groups.iter().filter(|_| !changes_open) {
            if let Some(bar) = &g.bar {
                children.push(tab_bar::bar_element(bar, &act, window, &mut rec));
            }
            children.extend(pane::group_body(
                g,
                &self.views,
                outline,
                &act,
                window,
                &mut rec,
            ));
        }
        for (i, d) in layout.dividers.iter().filter(|_| !changes_open).enumerate() {
            children.push(dividers::divider(
                d,
                format!("group-divider-{i}"),
                &act,
                &mut rec,
            ));
        }
        // G8: CHANGES over the main column (the tab bars' row and the panes).
        if let Some(el) = self.changes_element(&layout) {
            children.push(el);
        }
        if self.platform == Platform::Mac {
            children.push(self.title_cell(&layout, &act, chrome, &mut rec));
        }
        if !layout.sidebar_hidden {
            let side = layout.frame.sidebar;
            self.sidebar.width = side.width();
            let a = act.clone();
            let on: crate::sidebar::OnAction =
                Rc::new(move |action, window, cx| a(Intent::Sidebar(action), window, cx));
            let fill = if see_through {
                chrome
            } else {
                crate::sidebar::SideColors::of(theme).bg
            };
            rec.fill("sidebar", side, fill);
            // Rex adopt (G7): ⌘. swaps the worktree list for the Activity list.
            let body = if let Some((rows, highlight, watched)) = activity {
                // A highlight that moved is scrolled into view (once, so a wheel scroll stays).
                if highlight != self.activity_scrolled {
                    if let Some(ix) = highlight {
                        self.activity_scroll.scroll_to_item(ix);
                    }
                    self.activity_scrolled = highlight;
                }
                let this = cx.entity().downgrade();
                let list = crate::activity_view::ActivityList {
                    rows,
                    highlight,
                    focus: self.activity_focus.clone(),
                    on: Rc::new(move |intent, window, cx| {
                        this.update(cx, |s, cx| s.activity_act(intent, window, cx))
                            .ok();
                    }),
                    phase,
                    watched,
                    scroll: self.activity_scroll.clone(),
                };
                crate::activity_view::render(&side_list, &self.sidebar, theme, on, fill, list)
            } else {
                sidebar(&side_list, &self.sidebar, theme, on)
                    .fill(fill)
                    .tab_status(tab_status)
                    .into_any_element()
            };
            // Folders dropped from Finder on the sidebar are added as repos.
            children.push(
                place(side)
                    .on_drop(cx.listener(|shell, paths: &gpui::ExternalPaths, _, cx| {
                        shell.folders_dropped(paths.paths().to_vec(), cx);
                    }))
                    .child(body)
                    .into_any_element(),
            );
        }
        {
            let status = layout.frame.status;
            rec.fill("status", status, theme.bg);
            let a = act.clone();
            let on: crate::status_line::OnAction =
                Rc::new(move |action, window, cx| a(Intent::Status(action), window, cx));
            let a = act.clone();
            children.push(
                place(status)
                    .child(
                        crate::status_line::status_line(&status_model, theme, on)
                            .on_diff(move |window, cx| a(Intent::OpenChanges, window, cx))
                            .width(status.width()),
                    )
                    .into_any_element(),
            );
        }
        // G7: the launcher, while live (a dialog or an accounts band closes it). (G8: CHANGES
        // is placed above, the band below.)
        if self.core.with_mut(|c| c.launcher_live()) {
            children.push(self.launcher.clone().into_any_element());
        }
        // G5b: the tab drop overlay, above the panes (a drag released outside the window
        // ended without a drop: forget it).
        self.sweep_drag(cx);
        if let Some(el) = dnd::overlay(&self.dnd, &self.ui.geoms, &mut rec) {
            children.push(el);
        }
        if let Some(menu) = self.bar_menu(&layout, &act) {
            children.push(menu);
        }
        let pick: Act = act.clone();
        if let Some(menu) = self.ui.pane_menu.render("pane-menu", pick, window, cx) {
            children.push(menu);
        }
        // G8: the dialog band over everything but the popovers.
        if let Some(el) = self.band_element(win, window, cx) {
            children.push(el);
        }
        {
            let update = match self.core.with(|c| c.updates.state()) {
                twenty2nd_core::prefs::update_check::UpdateState::Available { tag, .. } => {
                    Some(tag)
                }
                _ => None,
            };
            let quota = side_model.quota.clone();
            let core = self.core.clone();
            // The popover reads no core state of its own: it may run inside `with_mut`.
            let el = self.popover.update(cx, |p, cx| {
                core.with_mut(|c| {
                    p.render_with(&mut c.accounts, &quota, update.as_deref(), window, cx)
                })
            });
            children.push(el);
        }
        rec.frame.layout = Some(layout);
        self.last = rec.frame;

        div()
            .id("shell")
            .relative()
            .size_full()
            .track_focus(&self.focus)
            // Under Glass nothing paints the whole window: the blur shows through the chrome.
            .when(!see_through, |d| d.bg(hsla(theme.window)))
            .text_color(hsla(theme.fg))
            .font_family(MONO)
            // The window's root keeps clicks from taking the keyboard off the panes.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .capture_key_down(cx.listener(Shell::held_chord))
            .on_mouse_move(cx.listener(Shell::divider_moved))
            .on_modifiers_changed(cx.listener(Shell::modifiers_changed))
            .on_drag_move::<dnd::DraggedTab>(cx.listener(Shell::drag_moved))
            .on_drop::<dnd::DraggedTab>(cx.listener(Shell::dropped))
            .capture_key_down(cx.listener(Shell::drag_key))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.ui.divider = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.ui.divider = None),
            )
            .map(|d| {
                let mut d = d;
                for c in all_commands() {
                    let this = cx.entity().downgrade();
                    d = d.on_boxed_action(&*action_for(c), move |_, window, cx| {
                        this.update(cx, |s, cx| s.shortcut(c, window, cx)).ok();
                    });
                }
                // F7: the fire-once commands' menu items (no chord: never a held key).
                for (action, c) in crate::menu::chordless_actions() {
                    let this = cx.entity().downgrade();
                    d = d.on_boxed_action(&*action, move |_, window, cx| {
                        this.update(cx, |s, cx| s.shortcut(c, window, cx)).ok();
                    });
                }
                d
            })
            .children(children)
    }
}

/// G8: the dialog band and the CHANGES view.
impl Shell {
    /// The CHANGES view, while open.
    pub fn changes_view(&self) -> Option<&Entity<DiffView>> {
        self.changes.as_ref().map(|(v, _)| v)
    }

    /// The dialog band's fields and focus targets.
    pub fn band(&self) -> &crate::band::BandFields {
        &self.band
    }

    /// Follow `core.changes` (a new view per open or move, none once closed); true while
    /// open. While the selection has moved away from what CHANGES shows, a pump turn starts
    /// the core's debounce (`changes_follow`).
    fn sync_changes(&mut self, cx: &mut Context<Self>) -> bool {
        let (gen, target, follow) = self.core.with(|core| {
            let follow = core
                .changes
                .as_ref()
                .is_some_and(|c| core.layout.selected.as_deref() != Some(c.worktree.as_path()));
            (core.changes_gen, core.changes.clone(), follow)
        });
        if self.pending_changes || gen != self.changes_seen {
            self.pending_changes = false;
            self.changes_seen = gen;
            self.changes = target.map(|c| {
                let state = DiffState::open(c.jobs, c.worktree, c.label);
                let view = cx.new(|cx| DiffView::new(state, cx));
                let sub =
                    cx.subscribe(&view, |shell: &mut Shell, _, ev: &DiffEvent, cx| match ev {
                        DiffEvent::Close => shell.close_changes_view(cx),
                    });
                (view, sub)
            });
        }
        if follow {
            self.core.with(|c| c.waker.wake());
        }
        self.changes.is_some()
    }

    /// Esc or ← BACK on CHANGES.
    fn close_changes_view(&mut self, cx: &mut Context<Self>) {
        self.core.with_mut(|c| c.close_changes());
        self.pending_changes = true;
        cx.notify();
    }

    /// The CHANGES view placed over the main column.
    fn changes_element(&self, layout: &Layout) -> Option<AnyElement> {
        let (view, _) = self.changes.as_ref()?;
        let f = &layout.frame;
        let rect = Rect::from_min_max(f.tabbar.min, f.main.max);
        Some(place(rect).child(view.clone()).into_any_element())
    }

    /// The band's fields follow the dialog (made once, the keyboard given to it); the ⚙
    /// popover closes under a band; CHANGES takes the keyboard when nothing over it has it.
    fn sync_band(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (kind, others, seed) = self.core.with(|core| {
            use twenty2nd_core::workspace::dialogs_flow::Dialog;
            let path = match core.dialog() {
                Some(Dialog::AddRepo { input, .. }) => input.clone(),
                _ => String::new(),
            };
            let seed = crate::band::Seed {
                path,
                home: core.home.clone(),
            };
            (
                core.dialog().map(crate::band::identity),
                core.accounts_band_here() || core.launcher.is_some(),
                seed,
            )
        });
        if kind.is_some() && self.popover.read(cx).is_open() {
            self.popover.update(cx, |p, _| p.close());
        }
        let open = kind.is_some();
        crate::band::sync(&mut self.band, kind, seed, window, cx);
        if let Some((view, _)) = &self.changes {
            let free = !open
                && !others
                && !self.popover.read(cx).is_open()
                && !self.sidebar.menu_open()
                && !self.ui.pane_menu.is_open()
                && self.ui.menu.is_none();
            let handle = view.read(cx).focus_handle(cx);
            if free && !handle.is_focused(window) {
                window.focus(&handle, cx);
            }
        }
    }

    /// The band, while a dialog is open.
    fn band_element(
        &self,
        win: Rect,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let this = cx.entity().downgrade();
        let on: crate::band::OnBand = Rc::new(move |intent, window, cx| {
            this.update(cx, |s, cx| s.band_act(intent, window, cx)).ok();
        });
        // `band` only builds elements: it reaches no entity.
        self.core.with(|core| {
            let d = core.dialog()?;
            let area = core.frame().panes_area;
            Some(crate::band::band(d, &self.band, area, win, on, window))
        })
    }

    /// A band button, key or toggle: its outcome goes to `core.apply_dialog_outcome`.
    pub fn band_act(
        &mut self,
        intent: crate::band::BandIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::band::{self as band, BandIntent, Field};
        use twenty2nd_core::workspace::dialogs_flow::Dialog;
        let on_cancel = self.band.cancel.is_focused(window);
        let mut pick = None;
        let mut focus = None;
        let mut focus_field = None;
        let mut walk = None;
        let mut link = None;
        self.core.with_mut(|core| {
            let outcome = match intent {
                BandIntent::Outcome(o) => Some(o),
                BandIntent::Escape => core.dialog().and_then(band::escape_outcome),
                BandIntent::Enter => core
                    .dialog()
                    .and_then(|d| band::enter_outcome(d, on_cancel, t())),
                BandIntent::Existing(mode) => {
                    if let Some(Dialog::NewWorktree { existing, .. }) = core.dialog_mut() {
                        *existing = mode;
                    }
                    focus_field = Some(if mode { Field::Filter } else { Field::Name });
                    None
                }
                BandIntent::Branch(b) => {
                    if let Some(Dialog::NewWorktree { name, .. }) = core.dialog_mut() {
                        name.clone_from(&b);
                    }
                    pick = Some(b);
                    None
                }
                BandIntent::FocusNext => {
                    walk = Some(false);
                    None
                }
                BandIntent::FocusPrev => {
                    walk = Some(true);
                    None
                }
            };
            if let Some(o) = outcome {
                core.apply_dialog_outcome(o);
            }
            // G3: the Open link band's action confirmed its link.
            link = core.take_link_to_open();
        });
        if let Some(url) = link {
            cx.open_url(&url);
        }
        if let Some(f) = focus_field.and_then(|f| self.band.field(f)) {
            focus = Some(f.read(cx).focus_handle());
        }
        if let Some(back) = walk {
            self.band_walk(back, window, cx);
        }
        if let (Some(b), Some(name)) = (pick, self.band.name.clone()) {
            name.update(cx, |f, cx| f.set_text(&b, cx));
        }
        if let Some(h) = focus {
            window.focus(&h, cx);
        }
        cx.notify();
    }

    /// Tab / Shift-Tab: the keyboard moves to the next (`back`: previous) stop of the band's
    /// focus ring (its fields, Cancel, the action).
    fn band_walk(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ring) = self
            .core
            .with(|c| c.dialog().map(|d| crate::band::ring(d, t())))
        else {
            return;
        };
        let current = self.band.focused(&ring, window, cx);
        let Some(next) = crate::band::walk(&ring, current, back) else {
            return;
        };
        if let Some(h) = self.band.handle(next, cx) {
            window.focus(&h, cx);
        }
        cx.notify();
    }

    /// Tab in Add repo's path field: complete the path against the folders on disk (the
    /// field and the dialog both take it). False when nothing would change.
    fn complete_path(&mut self, cx: &mut Context<Self>) -> bool {
        use twenty2nd_core::workspace::dialogs::complete_dir;
        use twenty2nd_core::workspace::dialogs_flow::Dialog;
        let Some(field) = self.band.path.clone() else {
            return false;
        };
        let done = self.core.with_mut(|core| {
            let home = core.home.clone()?;
            let Some(Dialog::AddRepo {
                input, busy: None, ..
            }) = core.dialog_mut()
            else {
                return None;
            };
            let done = complete_dir(input, &home)?;
            input.clone_from(&done);
            Some(done)
        });
        let Some(done) = done else {
            return false;
        };
        field.update(cx, |f, cx| f.set_text(&done, cx));
        cx.notify();
        true
    }

    /// A band field's event: its text goes into the dialog; Enter and Esc act as the band's.
    pub fn band_field(
        &mut self,
        f: crate::band::Field,
        ev: &crate::kit::text_field::FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::kit::text_field::{FieldEvent, NavKey};
        if *ev == FieldEvent::Nav(NavKey::Tab) {
            // Add repo's path: Tab completes it while there is something to complete.
            if f == crate::band::Field::Path && self.complete_path(cx) {
                return;
            }
            self.band_walk(false, window, cx);
            return;
        }
        self.core.with_mut(|core| {
            let outcome = match ev {
                FieldEvent::Changed(text) => {
                    if let Some(d) = core.dialog_mut() {
                        crate::band::write_field(d, f, text);
                    }
                    None
                }
                _ => core
                    .dialog()
                    .and_then(|d| crate::band::field_outcome(d, ev, t())),
            };
            if let Some(o) = outcome {
                core.apply_dialog_outcome(o);
            }
        });
        cx.notify();
    }
}

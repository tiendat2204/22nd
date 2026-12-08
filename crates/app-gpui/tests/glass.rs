//! Glass, the Dock icon, the update check's surfaces and the notification facts through the
//! Harness (G10): what the shell asks of the platform (a fake `Vibrancy` and a fake icon
//! sink, never AppKit), the fills it draws under Glass, the launch check over a fake release
//! source (never the network) and the window-focus fact the pump hands the core.

mod support;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::Window;
use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::lock;
use twenty2nd_core::glass::{failed, reset_failed, ApplyError, Vibrancy};
use twenty2nd_core::notify::{fakes, NotifyGlue};
use twenty2nd_core::prefs::app_icon::{AppIcon, IconSink, Variant};
use twenty2nd_core::prefs::settings::{InterfaceStyle, Scheme, Settings};
use twenty2nd_core::prefs::update_check::fake::FakeSource;
use twenty2nd_core::prefs::update_check::{NoSource, ReleaseSource, UpdateState};
use twenty2nd_core::settings_nav::Page;
use twenty2nd_design::glass::glass_alpha;
use twenty2nd_design::theme::t;
use twenty2nd_gpui::glass::Desktop;
use twenty2nd_gpui::settings_window as sw;
use twenty2nd_gpui::shell::ShellServices;
use twenty2nd_proto::{AgentKind, AgentState, AgentStatus, SessionId};

/// What the shell asked of the platform's blur.
#[derive(Default)]
struct Log {
    /// Each apply's look (dark).
    applies: Vec<bool>,
    clears: usize,
    /// Applying fails (a machine without the effect).
    fail: bool,
}

struct FakeVibrancy(Rc<RefCell<Log>>);

impl Vibrancy for FakeVibrancy {
    type Surface = Window;
    fn apply(&mut self, _: &Window, dark: bool) -> Result<(), ApplyError> {
        let mut log = self.0.borrow_mut();
        log.applies.push(dark);
        if log.fail {
            Err(ApplyError::Unavailable)
        } else {
            Ok(())
        }
    }
    fn clear(&mut self, _: &Window) {
        self.0.borrow_mut().clears += 1;
    }
}

/// The Dock icons the shell set.
#[derive(Default)]
struct Icons(Vec<Variant>);

impl IconSink for Icons {
    type Ctx = ();
    fn set(&mut self, _: &(), v: Variant) {
        self.0.push(v);
    }
}

/// A fake desktop (blur and Dock), installed before the app opens.
fn desktop(h: &mut Harness) -> (Rc<RefCell<Log>>, Rc<RefCell<Icons>>) {
    reset_failed();
    let log: Rc<RefCell<Log>> = Rc::default();
    let icons: Rc<RefCell<Icons>> = Rc::default();
    let (l, i) = (Rc::clone(&log), Rc::clone(&icons));
    h.app(move |cx| {
        cx.set_global(Desktop {
            vibrancy: Rc::new(move || Box::new(FakeVibrancy(Rc::clone(&l)))),
            icon: i,
            ..Desktop::inert()
        })
    });
    (log, icons)
}

/// Update checks against `source`; no accounts, inert notifications.
fn services(h: &mut Harness, source: Arc<dyn ReleaseSource>) {
    h.app(move |cx| {
        cx.set_global(ShellServices {
            accounts: false,
            updates: source,
            notify: Rc::new(|_| NotifyGlue::inert()),
            ..ShellServices::offline()
        })
    });
}

/// `settings.json` before the app opens.
fn write_settings(h: &Harness, f: impl FnOnce(&mut Settings)) {
    let mut s = Settings::default();
    f(&mut s);
    s.save(&h.paths().root).unwrap();
}

fn glass(h: &mut Harness, on: bool) {
    h.set_settings(move |s| {
        s.interface_style = if on {
            InterfaceStyle::Glass
        } else {
            InterfaceStyle::Classic
        }
    });
    h.settle();
}

fn fill(frame: &twenty2nd_gpui::shell::ShellFrame, name: &str) -> twenty2nd_design::Rgba {
    frame
        .fills
        .iter()
        .find(|f| f.0 == name)
        .unwrap_or_else(|| panic!("no fill {name:?}: {:?}", frame.fills))
        .2
}

/// On, the effect goes on once however many frames follow; a scheme flip re-applies it once
/// in the new look; off, it comes off once. Idle frames ask the platform nothing.
#[test]
fn sync_applies_once_per_change() {
    let mut h = Harness::new();
    let (log, _) = desktop(&mut h);
    h.open_rig();
    assert!(log.borrow().applies.is_empty(), "Classic asks nothing");
    glass(&mut h, true);
    let dark = t().dark;
    assert_eq!(log.borrow().applies, [dark]);
    for _ in 0..20 {
        h.core_mut(|_| ());
    }
    assert_eq!(log.borrow().applies.len(), 1, "applied once in 20 frames");
    h.set_settings(move |s| s.scheme = if dark { Scheme::Light } else { Scheme::Dark });
    h.settle();
    for _ in 0..5 {
        h.core_mut(|_| ());
    }
    assert_eq!(log.borrow().applies, [dark, !dark]);
    assert_eq!(log.borrow().clears, 0);
    glass(&mut h, false);
    for _ in 0..5 {
        h.core_mut(|_| ());
    }
    assert_eq!(log.borrow().clears, 1);
    assert_eq!(log.borrow().applies.len(), 2);
    assert!(!h.core(|c| c.glass), "the core draws Classic again");
}

/// Under Glass only the sidebar and the title row (the title cell and the bar row beside it)
/// are the theme's `bg` at `glass_alpha`; the main column, the panes and the status line stay
/// opaque. Classic is opaque everywhere.
#[test]
fn glass_fills_only_sidebar_and_title() {
    let mut h = Harness::new();
    desktop(&mut h);
    h.open_rig();
    let classic = h.frame();
    for name in ["sidebar", "title-cell", "title-row", "main", "status"] {
        assert_eq!(fill(&classic, name).a(), 255, "Classic {name}");
    }
    glass(&mut h, true);
    assert!(h.core(|c| c.glass), "see-through once the effect is up");
    let f = h.frame();
    let alpha = glass_alpha(t());
    assert!((140..255).contains(&alpha), "{alpha}");
    for name in ["sidebar", "title-cell", "title-row"] {
        let c = fill(&f, name);
        assert_eq!(c.a(), alpha, "{name}");
        let bg = t().bg;
        assert_eq!(
            c,
            twenty2nd_design::Rgba::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), alpha),
            "{name}: the theme's bg"
        );
    }
    for name in ["main", "status"] {
        assert_eq!(fill(&f, name).a(), 255, "{name}");
    }
    assert!(!f.panes.is_empty());
    for p in &f.panes {
        assert_eq!(p.fill.a(), 255, "pane {:?}", p.pane);
    }
    // The opaque main column is exactly the area under the title row.
    let layout = f.layout.as_ref().unwrap();
    let main = f.fills.iter().find(|x| x.0 == "main").unwrap().1;
    assert_eq!(main, layout.frame.main);
    glass(&mut h, false);
    let back = h.frame();
    for name in ["sidebar", "title-cell", "title-row", "main", "status"] {
        assert_eq!(fill(&back, name).a(), 255, "Classic again {name}");
    }
}

/// Applying fails at run time: Glass is off for the run and the Interface page no longer
/// offers it (the open Settings window redraws without the row).
#[test]
fn runtime_failure_hides_the_row() {
    let mut h = Harness::new();
    let (log, _) = desktop(&mut h);
    log.borrow_mut().fail = true;
    h.open_rig();
    let main = h.main_handle().unwrap();
    h.app(|cx| sw::open(cx, Some(Page::Interface)));
    let handle = h.app(|cx| sw::handle(cx)).expect("Settings open");
    let view = h.app(|cx| handle.entity(cx).unwrap());
    let labels = |h: &mut Harness| h.read_entity(&view, |v| v.drawn().recorded.clone());
    assert!(labels(&mut h).contains(&"Interface style"));
    h.use_window(main);
    glass(&mut h, true);
    assert!(failed(), "the failure latched");
    assert_eq!(log.borrow().applies.len(), 1, "tried once");
    assert!(!h.core(|c| c.glass), "never see-through");
    assert_eq!(fill(&h.frame(), "sidebar").a(), 255);
    h.use_window(handle.into());
    h.run_until_idle();
    assert!(
        !labels(&mut h).contains(&"Interface style"),
        "the Glass row is hidden"
    );
    reset_failed();
}

/// Auto's Dock icon follows the resolved scheme (Night dark, Paper light), set once per
/// change; an explicit pick holds whatever the scheme.
#[test]
fn effective_icon_follows_scheme_for_auto() {
    let mut h = Harness::new();
    let (_, icons) = desktop(&mut h);
    write_settings(&h, |s| s.scheme = Scheme::Dark);
    h.open_rig();
    // `app::start` sets the startup icon before the daemon gate; the shell's first sync follows.
    assert_eq!(icons.borrow().0, [Variant::Night, Variant::Night]);
    for _ in 0..10 {
        h.core_mut(|_| ());
    }
    assert_eq!(icons.borrow().0.len(), 2, "once per change");
    h.set_settings(|s| s.scheme = Scheme::Light);
    h.settle();
    assert_eq!(
        icons.borrow().0,
        [Variant::Night, Variant::Night, Variant::Paper]
    );
    h.set_settings(|s| s.app_icon = AppIcon::Terminal);
    h.settle();
    h.set_settings(|s| s.scheme = Scheme::Dark);
    h.settle();
    assert_eq!(
        icons.borrow().0,
        [
            Variant::Night,
            Variant::Night,
            Variant::Paper,
            Variant::Terminal
        ]
    );
}

/// Automatic checks off: launch asks nothing (and shows "not checked"); on, launch checks
/// once on the chosen channel.
#[test]
fn auto_off_skips_launch_check() {
    let source = FakeSource::new("v99.0.0");
    let mut h = Harness::new();
    desktop(&mut h);
    services(&mut h, source.clone());
    write_settings(&h, |s| s.auto_update_check = false);
    h.open_rig();
    h.settle();
    assert!(source.urls().is_empty(), "{:?}", source.urls());
    assert_eq!(h.core(|c| c.updates.state()), UpdateState::NotChecked);
    drop(h);

    let source = FakeSource::new("v99.0.0");
    let mut h = Harness::new();
    desktop(&mut h);
    services(&mut h, source.clone());
    h.open_rig();
    h.wait_core("the launch check ends", |c| {
        !matches!(c.updates.state(), UpdateState::Checking)
    });
    assert_eq!(source.urls().len(), 1, "{:?}", source.urls());
}

/// A newer release lights the gear badge fact (the sidebar no longer draws a ⚙: owner answer
/// 4), and the finished check is kept in `settings.json`.
#[test]
fn gear_badge_lights_for_update() {
    let mut h = Harness::new();
    desktop(&mut h);
    services(&mut h, Arc::new(NoSource));
    h.open_rig();
    assert!(!h.has_element("side-gear-badge"));
    drop(h);

    let mut h = Harness::new();
    desktop(&mut h);
    services(&mut h, FakeSource::new("v99.0.0"));
    h.open_rig();
    h.wait_core("an update is found", |c| {
        matches!(c.updates.state(), UpdateState::Available { .. })
    });
    h.settle();
    assert!(h.core(|c| c.sidebar_model().gear_badge));
    assert!(!h.has_element("side-gear-badge"), "no sidebar ⚙ to badge");
    h.wait_core("the check is saved", |c| {
        c.settings
            .lock()
            .unwrap()
            .last_update_check
            .as_ref()
            .is_some_and(|l| l.latest_tag == "v99.0.0")
    });
}

/// The ⚙ popover's update row: "Details" opens Settings on its General page.
#[test]
fn popover_update_row_opens_general() {
    let mut h = Harness::new();
    desktop(&mut h);
    services(&mut h, FakeSource::new("v99.0.0"));
    h.open_rig();
    h.wait_core("an update is found", |c| {
        matches!(c.updates.state(), UpdateState::Available { .. })
    });
    h.settle();
    let shell = h.shell();
    h.update_entity(&shell, |s, window, cx| {
        s.act(
            twenty2nd_gpui::shell::Intent::Sidebar(
                twenty2nd_core::models::sidebar::SidebarAction::OpenSettingsPopover,
            ),
            window,
            cx,
        )
    });
    assert!(h.has_element("quota-update-details"), "the update row");
    h.click_on("quota-update-details");
    h.run_until_idle();
    let handle = h.app(|cx| sw::handle(cx)).expect("Settings opened");
    let view = h.app(|cx| handle.entity(cx).unwrap());
    assert_eq!(h.read_entity(&view, |v| v.page()), Page::General);
}

/// The window is active and the agent is in the focused pane of the shown worktree: its
/// Running → Waiting is never delivered (the pump hands the core the window's focus).
#[test]
fn focused_window_is_never_notified() {
    let r = fakes::rig();
    let notifier = Arc::clone(&r.notifier);
    let glue = Rc::new(RefCell::new(Some(r.glue)));
    let mut h = Harness::new();
    desktop(&mut h);
    h.app(|cx| {
        let glue = Rc::clone(&glue);
        cx.set_global(ShellServices {
            accounts: false,
            updates: Arc::new(NoSource),
            notify: Rc::new(move |_| glue.borrow_mut().take().unwrap_or_else(NotifyGlue::inert)),
            ..ShellServices::offline()
        })
    });
    h.open_rig();
    h.set_window_active(true);
    let id: SessionId = h.core(|c| {
        let wt = c.layout.selected.as_ref().unwrap();
        let tab = c.layout.worktrees[wt].active_tab().unwrap();
        tab.leaves()[0].1
    });
    let backend = h.backend();
    let set = |state: AgentState| {
        let mut infos = lock(&backend.infos);
        infos.get_mut(&id).unwrap().status = AgentStatus {
            agent: Some(AgentKind::Claude),
            state,
            attention: false,
        };
    };
    set(AgentState::Running);
    h.wait_core("the core sees it run", |c| {
        c.infos
            .get(&id)
            .is_some_and(|i| i.status.state == AgentState::Running)
    });
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(50));
        h.advance_synced(Duration::from_millis(1));
    }
    set(AgentState::Waiting);
    h.wait_core("the core sees it wait", |c| {
        c.infos
            .get(&id)
            .is_some_and(|i| i.status.state == AgentState::Waiting)
    });
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(50));
        h.advance_synced(Duration::from_millis(1));
    }
    assert!(
        notifier.sent.lock().unwrap().is_empty(),
        "focused: no delivery"
    );
    // Control: the same in an inactive window is delivered (the fact, not the fake, decides).
    h.set_window_active(false);
    h.command(Command::NextWorktree);
    h.wait_core("app-x selected", |c| {
        c.layout.selected.as_deref() == Some(Path::new("/r/app-x"))
    });
    set(AgentState::Running);
    h.wait_core("it runs again", |c| {
        c.infos
            .get(&id)
            .is_some_and(|i| i.status.state == AgentState::Running)
    });
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(50));
        h.advance_synced(Duration::from_millis(1));
    }
    set(AgentState::Waiting);
    for _ in 0..80 {
        std::thread::sleep(Duration::from_millis(50));
        h.advance_synced(Duration::from_millis(1));
    }
    assert_eq!(fakes::wait_sent(&notifier, 1), 1, "unfocused: one delivery");
}

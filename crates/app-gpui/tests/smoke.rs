//! The whole app through the Harness: the main window, the daemon gate, quitting, the theme and
//! the one-frontend rule.

mod support;

use std::sync::Arc;

use gpui::{point, px, size, WindowBounds};
use support::Harness;
use twenty2nd_core::daemon::gate::{ConnectFn, RUN_WITHOUT_DAEMON};
use twenty2nd_core::daemon::quit::quit_message;
use twenty2nd_core::daemon::wiring::{self, FailureKind};
use twenty2nd_core::instance::{acquire, Acquired, Frontend};
use twenty2nd_design::theme::{dark, light, t};
use twenty2nd_gpui::app::{main_window_options as options_for, ALREADY_RUNNING};
use twenty2nd_gpui::gate_view::{RETRY, RUN_WITHOUT};

#[test]
fn main_window_options() {
    let mut h = Harness::new();
    h.open();
    let o = h.read(|_, cx| options_for(cx));
    match o.window_bounds {
        Some(WindowBounds::Windowed(b)) => assert_eq!(b.size, size(px(1280.), px(800.))),
        other => panic!("{other:?}"),
    }
    assert_eq!(o.window_min_size, Some(size(px(800.), px(500.))));
    let title = o.titlebar.expect("titlebar");
    assert_eq!(title.title.as_deref(), Some("22nd"));
    assert!(title.appears_transparent);
    let (x, y) = twenty2nd_core::models::frame::PLACED_LIGHTS_ORIGIN;
    assert_eq!(title.traffic_light_position, Some(point(px(x), px(y))));
    assert!(o.app_owns_titlebar_drag);
    assert!(h.has_main_window());
    assert!(h.read(|root, _| root.is_running()));
}

/// A retry that reaches "the daemon" (an in-process wiring standing in for it).
fn connects() -> ConnectFn {
    Arc::new(|_, ws| {
        let mut w = wiring::in_process(ws);
        w.in_process = false;
        w.banner = None;
        Ok(w)
    })
}

#[test]
fn gate_retry_hands_over_wiring() {
    let mut h = Harness::new();
    h.open_gate(FailureKind::Unreachable, connects());
    assert!(h.read(|root, _| root.is_gate()));
    assert!(h.has_element(RETRY));
    assert!(
        h.has_element(RUN_WITHOUT),
        "unreachable: running without is offered"
    );
    h.click_on(RETRY);
    h.wait_until("the retry hands over the wiring", |root, _| {
        root.is_running()
    });
    assert!(!h.read(|root, _| root.in_process()));
    assert!(!h.has_element(RETRY));
}

#[test]
fn gate_in_process_is_explicit() {
    // Unreachable: the opt-in is offered and wires the app's own terminals.
    let mut h = Harness::new();
    h.open_gate(
        FailureKind::Unreachable,
        Arc::new(|_, _| unreachable!("no retry")),
    );
    assert_eq!(
        RUN_WITHOUT_DAEMON,
        "Run without daemon (terminals close when the app quits)"
    );
    assert!(h.read(|root, _| root.is_gate()), "never a silent fallback");
    h.click_on(RUN_WITHOUT);
    assert!(h.read(|root, _| root.is_running() && root.in_process()));
    drop(h);

    // A daemon that refused us: never run next to it.
    let mut h = Harness::new();
    h.open_gate(
        FailureKind::Refused,
        Arc::new(|_, _| unreachable!("no retry")),
    );
    assert!(h.has_element(RETRY));
    assert!(!h.has_element(RUN_WITHOUT));
    assert!(h.read(|root, _| root.gate().is_some_and(|g| !g.offers_in_process())));
}

#[test]
fn quit_in_process_asks_and_daemon_never_asks() {
    let mut h = Harness::new();
    h.add_session();
    h.open_in_process();
    h.keys("cmd-q");
    assert_eq!(h.prompt(), Some(("Quit 22nd?".to_owned(), quit_message(1))));
    assert!(!h.quit_requested());
    h.answer_prompt("Cancel");
    assert!(!h.quit_requested());
    assert_eq!(h.read(|root, _| root.quit_guard().asking()), None);
    h.keys("cmd-q");
    assert!(h.prompt().is_some(), "asks again");
    h.answer_prompt("Quit");
    assert!(h.quit_requested());
    drop(h);

    // No terminals in the app: quits at once.
    let mut h = Harness::new();
    h.open_in_process();
    h.keys("cmd-q");
    assert_eq!(h.prompt(), None);
    assert!(h.quit_requested());
    drop(h);

    // Through the daemon: never asks, whatever runs.
    let mut h = Harness::new();
    h.add_session();
    h.add_session();
    h.open();
    h.keys("cmd-q");
    assert_eq!(h.prompt(), None);
    assert!(h.quit_requested());
}

#[test]
fn auto_scheme_follows_window_appearance() {
    let mut h = Harness::new();
    h.open();
    // The test window starts Light; the stored scheme is Auto.
    assert!(!h.read(|root, _| root.system_dark()));
    assert_eq!(t().name, light().name);
    let before = h.render_count();
    h.update_root(|root, _, cx| root.set_system_dark(true, cx));
    assert_eq!(t().name, dark().name);
    assert!(h.render_count() > before, "the flip redraws");
    h.update_root(|root, _, cx| root.set_system_dark(false, cx));
    assert_eq!(t().name, light().name);
}

#[test]
fn legacy_egui_process_blocks_start() {
    let mut h = Harness::new();
    // A pre-lock egui `22nd` uses the default data root; only there does it count.
    h.default_root = true;
    h.processes = vec!["22nd-daemon".into(), "22nd".into()];
    h.open();
    assert!(
        !h.has_main_window(),
        "no main window next to a pre-lock 22nd"
    );
    let (message, detail) = h.prompt().expect("the refusal prompt");
    assert_eq!(message, ALREADY_RUNNING);
    assert!(detail.contains("22nd"), "{detail}");
    assert_eq!(h.refused().map(|r| r.1), Some(detail));
    // The lock file is never written while refusing.
    let root = h.paths().root.clone();
    assert!(!twenty2nd_core::instance::lock_path(&root).exists());
    assert!(matches!(
        acquire(&root, Frontend::Egui).unwrap(),
        Acquired::Held(_)
    ));
    h.answer_prompt("Quit");
    assert!(h.quit_requested());
}

#[test]
fn a_held_lock_blocks_start_and_names_the_holder() {
    let mut h = Harness::new();
    let root = h.paths().root.clone();
    let _egui = acquire(&root, Frontend::Egui).unwrap();
    h.open();
    assert!(!h.has_main_window());
    let (_, detail) = h.prompt().expect("the refusal prompt");
    assert!(
        detail.contains(&format!("22nd (pid {})", std::process::id())),
        "{detail}"
    );
    let log = std::fs::read_to_string(root.join("22nd.log")).unwrap();
    assert_eq!(log.lines().count(), 1);
}

#[test]
fn idle_renders_stay_flat() {
    let mut h = Harness::new();
    h.open();
    let settled = h.render_count();
    h.advance(std::time::Duration::from_secs(5));
    assert_eq!(h.render_count(), settled, "no repaint loop while idle");
}

#[test]
fn a_settings_change_applies_live() {
    use twenty2nd_core::prefs::settings::Scheme;
    use twenty2nd_gpui::settings_store::SettingsStore;
    let mut h = Harness::new();
    h.open();
    assert_eq!(t().name, light().name, "Auto on a light window");
    h.update_root(|_, _, cx| {
        SettingsStore::global(cx).update(cx, |s, cx| s.update(cx, |s| s.scheme = Scheme::Dark))
    });
    assert_eq!(t().name, dark().name);
}

#[test]
fn a_legacy_process_does_not_block_another_data_root() {
    let mut h = Harness::new();
    h.processes = vec!["22nd".into()];
    h.default_root = false;
    h.open();
    assert!(
        h.has_main_window(),
        "an egui 22nd on the default root is not ours to wait for"
    );
    assert_eq!(h.prompt(), None);
}

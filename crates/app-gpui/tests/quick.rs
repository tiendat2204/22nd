//! F5: the Quick Terminal in the app. The palette and the global hotkey toggle a window that
//! holds the core's quick session (made on the first show, then hidden and shown); it takes
//! the keys while shown, hides when it loses them, and its session lives on while hidden. The
//! hotkey is registered from `quick_terminal_hotkey` again whenever the setting changes.
//! (The test platform has no AppKit window: `QuickView::present` falls back to gpui's
//! activation, and the view's `is_visible` stands for the window being on screen.)

mod support;

use std::rc::Rc;

use gpui::Entity;
use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::{lock, Call};
use twenty2nd_core::quick_terminal::{CARBON_CONTROL, CARBON_OPTION, QUICK_TAG};
use twenty2nd_gpui::quick::{FakeHotkeys, QuickView};
use twenty2nd_gpui::shell::ShellServices;
use twenty2nd_proto::SessionId;

/// The rig, its hotkeys recorded by `hotkeys`.
fn rig(hotkeys: &Rc<FakeHotkeys>) -> Harness {
    let mut h = Harness::new();
    let hk = Rc::clone(hotkeys);
    h.app(move |cx| {
        cx.set_global(ShellServices {
            hotkeys: hk,
            ..ShellServices::offline()
        })
    });
    h.open_rig();
    h
}

fn view(h: &mut Harness) -> Option<Entity<QuickView>> {
    let shell = h.shell();
    h.app(|cx| shell.read(cx).quick_view())
}

fn visible(h: &mut Harness) -> bool {
    match view(h) {
        Some(v) => h.read_entity(&v, |v| v.is_visible()),
        None => false,
    }
}

/// The quick session once the window draws it.
fn shown_session(h: &mut Harness) -> SessionId {
    h.wait_core("the quick shell", |c| c.quick_session().is_some());
    h.settle();
    let v = view(h).expect("the window opened");
    let id = h.core(|c| c.quick_session()).unwrap();
    assert_eq!(h.read_entity(&v, |v| v.session()), Some(id));
    id
}

fn quick_spawns(h: &Harness) -> usize {
    h.backend()
        .calls()
        .iter()
        .filter(|c| **c == Call::Spawn(QUICK_TAG.to_owned()))
        .count()
}

#[test]
fn the_palette_toggles_a_window_with_the_quick_shell() {
    let hotkeys = Rc::default();
    let mut h = rig(&hotkeys);
    let windows = h.windows().len();
    h.command(Command::ToggleQuickTerminal);
    let id = shown_session(&mut h);
    assert!(visible(&mut h));
    assert_eq!(h.windows().len(), windows + 1, "one window more");
    let spec = lock(&h.backend().specs).last().cloned().unwrap();
    assert_eq!(spec.tag, QUICK_TAG);
    // The terminal has the keys there.
    let v = view(&mut h).unwrap();
    let term = h.read_entity(&v, |v| v.terminal().cloned()).unwrap();
    assert!(h.read_entity(&term, |t| t.is_focused()));
    // Hidden: alive, the same window.
    h.command(Command::ToggleQuickTerminal);
    h.settle();
    assert!(!visible(&mut h));
    assert!(!h.core(|c| c.quick_shown()));
    assert!(!h.backend().calls().contains(&Call::Kill(id)));
    // Shown again: the same session, no new shell, no new window.
    h.command(Command::ToggleQuickTerminal);
    h.settle();
    assert!(visible(&mut h));
    assert_eq!(h.core(|c| c.quick_session()), Some(id));
    assert_eq!(quick_spawns(&h), 1);
    assert_eq!(h.windows().len(), windows + 1);
}

#[test]
fn keys_typed_there_reach_the_quick_shell_only() {
    let hotkeys = Rc::default();
    let mut h = rig(&hotkeys);
    h.command(Command::ToggleQuickTerminal);
    let id = shown_session(&mut h);
    let quick = h.shell();
    let window = h.app(|cx| quick.read(cx).quick_window()).unwrap();
    let mark = h.backend().calls().len();
    h.use_window(window);
    h.type_text("x");
    h.settle();
    let writes: Vec<_> = h.backend().calls()[mark..]
        .iter()
        .filter_map(|c| match c {
            Call::Write(s, b) => Some((*s, b.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(writes, vec![(id, b"x".to_vec())]);
}

/// Codex review: after a daemon restart the quick session may come back under the same id;
/// the window then gets a new terminal view (the old one holds the old lineage's backend),
/// and keys reach the new session.
#[test]
fn a_new_daemon_lineage_gets_a_new_terminal_view() {
    let hotkeys = Rc::default();
    let mut h = rig(&hotkeys);
    h.command(Command::ToggleQuickTerminal);
    shown_session(&mut h);
    let v = view(&mut h).unwrap();
    let old = h.read_entity(&v, |v| v.terminal().cloned()).unwrap();
    h.backend().restart_daemon();
    h.backend().set_epoch(Some(2));
    h.wait_core("the new lineage", |c| {
        c.epoch == Some(2) && !c.epoch_pending
    });
    let id = shown_session(&mut h);
    let new = h.read_entity(&v, |v| v.terminal().cloned()).unwrap();
    assert_ne!(
        old.entity_id(),
        new.entity_id(),
        "a new view for the new lineage"
    );
    let quick = h.shell();
    let window = h.app(|cx| quick.read(cx).quick_window()).unwrap();
    let mark = h.backend().calls().len();
    h.use_window(window);
    h.type_text("x");
    h.settle();
    let writes: Vec<_> = h.backend().calls()[mark..]
        .iter()
        .filter_map(|c| match c {
            Call::Write(s, b) => Some((*s, b.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(writes, vec![(id, b"x".to_vec())]);
}

#[test]
fn focus_loss_hides_it_and_the_next_toggle_shows_it() {
    let hotkeys = Rc::default();
    let mut h = rig(&hotkeys);
    let main = h.main_handle().unwrap();
    h.command(Command::ToggleQuickTerminal);
    let id = shown_session(&mut h);
    let shell = h.shell();
    let window = h.app(|cx| shell.read(cx).quick_window()).unwrap();
    h.use_window(window);
    assert!(visible(&mut h));
    // Another window takes the keys.
    h.use_window(main);
    h.settle();
    assert!(!visible(&mut h));
    assert!(!h.core(|c| c.quick_shown()));
    h.command(Command::ToggleQuickTerminal);
    h.settle();
    assert!(visible(&mut h), "the next toggle shows, not hides");
    assert_eq!(h.core(|c| c.quick_session()), Some(id));
}

#[test]
fn the_hotkey_follows_the_setting() {
    let hotkeys: Rc<FakeHotkeys> = Rc::default();
    let mut h = rig(&hotkeys);
    // Off by default: nothing registered, a press does nothing.
    assert_eq!(*hotkeys.sets.borrow(), vec![None]);
    assert!(!hotkeys.press());
    h.set_settings(|s| s.quick_terminal_hotkey = "ctrl-`".into());
    assert_eq!(hotkeys.current(), Some((0x32, CARBON_CONTROL)));
    // A press shows it; the next hides it.
    assert!(hotkeys.press());
    h.run_until_idle();
    shown_session(&mut h);
    assert!(visible(&mut h));
    assert!(hotkeys.press());
    h.run_until_idle();
    h.settle();
    assert!(!visible(&mut h));
    // Another setting change leaves the hotkey alone.
    let sets = hotkeys.sets.borrow().len();
    h.set_settings(|s| s.copy_on_select = !s.copy_on_select);
    assert_eq!(hotkeys.sets.borrow().len(), sets);
    // Turned off: unregistered.
    h.set_settings(|s| s.quick_terminal_hotkey.clear());
    assert_eq!(hotkeys.current(), None);
    assert!(!hotkeys.press());
    // A chord that cannot be one: none, and the status line says why.
    h.set_settings(|s| s.quick_terminal_hotkey = "ctrl-|".into());
    assert_eq!(hotkeys.current(), None);
    let message = h.core(|c| c.message.clone()).unwrap_or_default();
    assert!(message.contains("quick_terminal_hotkey"), "{message}");
    // Taken by another app: none, and the status line says so.
    *hotkeys.refuse.borrow_mut() = Some("another app already uses this hotkey".into());
    h.set_settings(|s| s.quick_terminal_hotkey = "ctrl-alt-space".into());
    assert_eq!(hotkeys.current(), None);
    let message = h.core(|c| c.message.clone()).unwrap_or_default();
    assert!(message.contains("another app"), "{message}");
    // Fixed: registered.
    h.set_settings(|s| s.quick_terminal_hotkey = "ctrl-alt-`".into());
    assert_eq!(
        hotkeys.current(),
        Some((0x32, CARBON_CONTROL | CARBON_OPTION))
    );
}

#[test]
fn the_main_window_never_shows_it() {
    let hotkeys = Rc::default();
    let mut h = rig(&hotkeys);
    h.command(Command::ToggleQuickTerminal);
    let id = shown_session(&mut h);
    h.settle();
    let shell = h.shell();
    assert!(!h.app(|cx| shell.read(cx).views.contains_key(&id)));
    assert!(h.core(|c| !c.infos.contains_key(&id) && c.other_keys().is_empty()));
    let sidebar = format!("{:?}", h.core(|c| c.sidebar_model()));
    assert!(!sidebar.contains(QUICK_TAG));
}

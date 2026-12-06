// Included from `workspace_view::tests` (needs its harness): the Settings window driven
// through the view's real commands, the ⚙ popover and the daemon row.

use super::*;
use crate::settings_window::host::VIEWPORT;
use crate::settings_window::{DaemonState, Page};

fn settings_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of(VIEWPORT)
}

/// Make the harness open real (not embedded) viewports; the stand-in renderer runs the
/// Settings pass on empty input, as eframe would with a second window.
fn native(h: &mut Harness) {
    h.ctx.set_embed_viewports(false);
    egui::Context::set_immediate_viewport_renderer(|ctx, viewport| {
        let mut input = egui::RawInput {
            viewport_id: viewport.ids.this,
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(860.0, 620.0),
            )),
            ..Default::default()
        };
        input.viewports.entry(viewport.ids.this).or_default();
        let mut cb = viewport.viewport_ui_cb;
        ctx.run_ui(input, |ui| cb(ui)).textures_delta.clear();
    });
}

fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn cmd() -> egui::Modifiers {
    egui::Modifiers {
        mac_cmd: true,
        command: true,
        ..Default::default()
    }
}

fn focus_sent(out: &egui::FullOutput) -> usize {
    out.viewport_output
        .get(&settings_id())
        .map_or(0, |v| {
            v.commands
                .iter()
                .filter(|c| **c == egui::ViewportCommand::Focus)
                .count()
        })
}

/// Review Focus 3 through the real command: ⌘, opens one Settings window; ⌘, again keeps
/// that one and brings it to the front.
#[test]
fn cmd_comma_opens_settings_once_and_focuses_it() {
    let mut h = Harness::new();
    native(&mut h);
    assert!(!h.view.settings_window.is_open());
    let out = h.frame(vec![key_event(egui::Key::Comma, cmd())]);
    assert!(h.view.settings_window.is_open());
    assert!(out.viewport_output.contains_key(&settings_id()));
    assert_eq!(out.viewport_output.len(), 2, "the main window and Settings");
    assert_eq!(focus_sent(&out), 0, "a new window is focused by the OS");
    h.frame(vec![]);
    let out = h.frame(vec![key_event(egui::Key::Comma, cmd())]);
    assert_eq!(out.viewport_output.len(), 2, "still one Settings window");
    assert_eq!(focus_sent(&out), 1, "the open window comes to the front");
    let out = h.frame(vec![]);
    assert_eq!(focus_sent(&out), 0);
    assert!(out.viewport_output.contains_key(&settings_id()));
}

/// Review A5: Settings opened at launch (`TWENTY2ND_OPEN_SETTINGS=1`) is raised on the
/// second pass, once the main window has come up over it.
#[test]
fn launch_time_open_focuses_settings_on_the_second_pass() {
    let mut h = Harness::new();
    native(&mut h);
    h.view.settings_window.close();
    h.view.settings_window.open_at_launch();
    let out = h.frame(vec![]);
    assert!(out.viewport_output.contains_key(&settings_id()));
    assert_eq!(focus_sent(&out), 0, "the first pass creates the window");
    let out = h.frame(vec![]);
    assert_eq!(focus_sent(&out), 1, "the second raises it over the main window");
    let out = h.frame(vec![]);
    assert_eq!(focus_sent(&out), 0, "once");
}

/// Ctrl+, does the same on Windows; the launcher lists it as "Open settings".
#[test]
fn ctrl_comma_opens_settings_on_windows() {
    let mut h = Harness::new();
    h.view.platform = Platform::Windows;
    let ctrl = egui::Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    h.press(egui::Key::Comma, ctrl);
    assert!(h.view.settings_window.is_open());
}

/// Review Focus 4: ⌘= held from 14 stops at 24, ⌘− at 10; each step is saved.
#[test]
fn font_chords_step_and_clamp() {
    let mut h = Harness::new();
    let font = |h: &Harness| lock_settings(&h.view.core.settings).font_size;
    assert_eq!(font(&h), 14.0);
    h.press(egui::Key::Equals, cmd());
    assert_eq!(font(&h), 15.0);
    assert!(h.view.core.settings_changed_at.is_some(), "the change is saved");
    for _ in 0..20 {
        h.press(egui::Key::Equals, cmd());
    }
    assert_eq!(font(&h), 24.0);
    // Held down: repeats step too, and stop at the ceiling.
    h.frame(vec![
        Event::Key {
            key: egui::Key::Equals,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: cmd(),
        };
        5
    ]);
    assert_eq!(font(&h), 24.0);
    for _ in 0..20 {
        h.press(egui::Key::Minus, cmd());
    }
    assert_eq!(font(&h), 10.0);
    // ⌘+ typed with Shift on a US layout.
    h.press(
        egui::Key::Plus,
        egui::Modifiers {
            shift: true,
            ..cmd()
        },
    );
    assert_eq!(font(&h), 11.0);
    // Nothing reached the terminal: no `=` or `-` was written to a session.
    let typed = lock(&h.backend.log)
        .iter()
        .any(|c| matches!(c, Call::Write(_, b) if b.contains(&b'=') || b.contains(&b'-')));
    assert!(!typed);
}

/// Every painted text containing `text`, last one.
fn find_text(out: &egui::FullOutput, text: &str) -> Option<Rect> {
    fn walk(s: &egui::Shape, text: &str, found: &mut Option<Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, text, found)),
            egui::Shape::Text(t) if t.galley.job.text == text => {
                *found = Some(t.galley.rect.translate(t.pos.to_vec2()));
            }
            _ => {}
        }
    }
    let mut found = None;
    for c in &out.shapes {
        walk(&c.shape, text, &mut found);
    }
    found
}

/// "Open Settings" opens Settings where it was; "Manage accounts" on its Accounts page.
#[test]
fn popover_buttons_open_settings() {
    let mut h = Harness::new();
    h.view.settings_window.open(Some(Page::Shortcuts));
    h.view.settings_window.close();
    for (button, page) in [
        ("Open Settings", Page::Shortcuts),
        ("Manage accounts", Page::Accounts),
    ] {
        h.view.popover.toggle();
        h.frame(vec![]);
        let out = h.frame(vec![]);
        let r = find_text(&out, button).unwrap_or_else(|| panic!("{button} is shown"));
        h.click(r.center());
        assert!(h.view.settings_window.is_open(), "{button}");
        assert_eq!(h.view.settings_window.page(), page, "{button}");
        assert!(!h.view.popover.is_open(), "{button}: the popover gave way");
        h.view.settings_window.close();
        h.frame(vec![]);
    }
}

#[test]
fn daemon_row_follows_the_view() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let row = h.view.daemon_row();
    assert_eq!(row.state, DaemonState::Running);
    assert_eq!(row.terminals, h.view.terminal_count());
    h.view.set_in_process(true);
    assert_eq!(h.view.daemon_row().state, DaemonState::InProcess);
    // The epoch goes unknown: reconnecting, and ⌘, still opens Settings.
    h.backend.set_epoch(None);
    h.frame(vec![]);
    assert_eq!(h.view.daemon_row().state, DaemonState::Reconnecting);
    h.cmd(egui::Key::Comma, false);
    assert!(h.view.settings_window.is_open());
}

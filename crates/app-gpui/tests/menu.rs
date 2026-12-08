//! F7: the macOS menu bar. The tree is set at startup; each chord it shows is a ⌘ chord the
//! keymap sends to the same action (never PTY bytes, never a fire-once chord); the menu's
//! actions do what the keys do; a rebind moves the shown chord; Help opens the README.

mod support;

use std::time::Duration;

use gpui::{Action, KeyContext, Keystroke, MenuItem, OperatingSystem, OwnedMenuItem};
use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::Call;
use twenty2nd_gpui::keymap::{command_of, Copy, Find, Paste};
use twenty2nd_gpui::kit::text_field::SelectAll;
use twenty2nd_gpui::menu::{
    chordless_actions, menus, shown_keystroke, MenuChangeWorktree, MenuClosePane,
    MenuToggleActivity, MenuToggleToolbarLayout, OpenReadme, README_URL,
};
use twenty2nd_gpui::shell::fires_once;
use twenty2nd_proto::SessionId;

/// The rig with its shell running and holding the keyboard.
fn rig() -> Harness {
    let mut h = Harness::new();
    h.open_rig();
    h.wait_core("the shell", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == 1
    });
    h.settle();
    h
}

fn split(h: &mut Harness, n: usize) {
    h.command(Command::SplitRight);
    h.wait_core("the split", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == n
    });
    h.settle();
}

/// Dispatch `action` as a menu click does (to the focused element, then the app).
fn click(h: &mut Harness, action: &dyn Action) {
    let action = action.boxed_clone();
    h.with_window(|window, cx| window.dispatch_action(action, cx));
    h.run_until_idle();
    h.settle();
}

fn available(h: &mut Harness, action: &dyn Action) -> bool {
    h.with_window(|window, cx| window.is_action_available(action, cx))
}

/// Every item's title and action, separators left out.
fn items() -> Vec<(String, Box<dyn Action>)> {
    menus()
        .into_iter()
        .flat_map(|m| m.items)
        .filter_map(|i| match i {
            MenuItem::Action { name, action, .. } => Some((name.to_string(), action)),
            _ => None,
        })
        .collect()
}

fn context(names: &[&str]) -> Vec<KeyContext> {
    names
        .iter()
        .map(|n| {
            let mut c = KeyContext::new_with_defaults(OperatingSystem::Mac);
            c.add(*n);
            c
        })
        .collect()
}

fn shown(h: &mut Harness, action: &dyn Action) -> Option<Keystroke> {
    h.app(|cx| shown_keystroke(&cx.key_bindings().borrow(), action))
}

/// A chord as (modifiers, key), for comparing parsed and bound keystrokes.
fn chord(ks: &Keystroke) -> (gpui::Modifiers, String) {
    (ks.modifiers, ks.key.clone())
}

fn shown_chord(h: &mut Harness, action: &dyn Action) -> Option<(gpui::Modifiers, String)> {
    shown(h, action).as_ref().map(chord)
}

fn parsed(s: &'static str) -> Option<(gpui::Modifiers, String)> {
    Some(chord(&Keystroke::parse(s).unwrap()))
}

fn launcher_query(h: &mut Harness) -> String {
    h.core(|c| c.launcher.as_ref().expect("open").query().to_owned())
}

fn writes_since(h: &Harness, mark: usize, id: SessionId) -> Vec<u8> {
    h.backend().calls()[mark..]
        .iter()
        .filter_map(|c| match c {
            Call::Write(s, b) if *s == id => Some(b.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn wait_some_written(h: &mut Harness, mark: usize, id: SessionId) -> Vec<u8> {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while writes_since(h, mark, id).is_empty() && std::time::Instant::now() < deadline {
        h.advance_synced(Duration::from_millis(5));
    }
    h.settle();
    writes_since(h, mark, id)
}

type Tree = Vec<(String, Vec<String>)>;

fn names(items: &[OwnedMenuItem]) -> Vec<String> {
    items
        .iter()
        .map(|i| match i {
            OwnedMenuItem::Action { name, action, .. } => format!("{name}={}", action.name()),
            _ => "-".to_owned(),
        })
        .collect()
}

/// The menu bar the platform holds now (titles and actions).
fn installed(h: &mut Harness) -> Tree {
    h.app(|cx| cx.get_menus())
        .unwrap_or_default()
        .iter()
        .map(|m| (m.name.to_string(), names(&m.items)))
        .collect()
}

/// The tree `menu::menus` builds.
fn want_tree() -> Tree {
    menus()
        .into_iter()
        .map(|m| (m.name.to_string(), names(&m.owned().items)))
        .collect()
}

/// The app sets the menu tree of `menu::menus` (`menu::tests::menu_tree_is_pinned` pins it).
#[test]
fn startup_sets_the_menu_bar() {
    let mut h = rig();
    let got = installed(&mut h);
    assert_eq!(got, want_tree());
    assert_eq!(
        got.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(),
        ["22nd", "File", "Edit", "View", "Window", "Help"]
    );
}

/// No menu item carries a chord that the keymap routes to a PTY: every chord shown has ⌘
/// (on macOS a ⌘ chord is never typed into a PTY, `core::terminal::input::is_app_chord`),
/// a terminal or the bare workspace sends it to the item's own action or to nothing, and no
/// fire-once (held-key interceptor) chord is a menu key equivalent.
#[test]
fn no_menu_chord_reaches_a_pty() {
    let mut h = rig();
    let once: Vec<Keystroke> = h.app(|cx| {
        cx.key_bindings()
            .borrow()
            .bindings()
            .filter(|b| command_of(b.action()).is_some_and(fires_once))
            .map(|b| b.keystrokes()[0].inner().clone())
            .collect()
    });
    assert!(!once.is_empty());
    let mut with_chord = 0;
    for (name, action) in items() {
        let Some(ks) = shown(&mut h, action.as_ref()) else {
            continue;
        };
        with_chord += 1;
        assert!(ks.modifiers.platform, "{name}: {ks:?} has no ⌘");
        assert!(
            !once.iter().any(|o| chord(o) == chord(&ks)),
            "{name}: {ks:?} is a fire-once chord"
        );
        for stack in [context(&["Workspace", "Terminal"]), context(&["Workspace"])] {
            let (bound, _) = h.app(|cx| {
                cx.key_bindings()
                    .borrow()
                    .bindings_for_input(std::slice::from_ref(&ks), &stack)
            });
            if let Some(b) = bound.first() {
                assert!(
                    b.action().partial_eq(action.as_ref()),
                    "{name}: {ks:?} runs {} in {stack:?}",
                    b.action().name()
                );
            }
        }
    }
    // Settings, Hide, Hide Others, Quit, New Tab, New Worktree (Rex batch 2), Copy, Paste,
    // Select All, Find, sidebar, text ±, Reset Font Size (G5), Minimize.
    assert_eq!(with_chord, 15);
    for (a, c) in chordless_actions() {
        assert_eq!(shown_chord(&mut h, a.as_ref()), None, "{c:?}");
    }
}

/// The chords shown are today's: the command table's and the view keys'.
#[test]
fn menu_chords_come_from_the_keymap() {
    let mut h = rig();
    let want = [
        ("Settings…", "cmd-,"),
        ("Hide 22nd", "cmd-h"),
        ("Hide Others", "cmd-alt-h"),
        ("Quit 22nd", "cmd-q"),
        ("Copy", "cmd-c"),
        ("Paste", "cmd-v"),
        ("Select All", "cmd-a"),
        ("Find…", "cmd-f"),
        // Rex keys (batch 2): ⌘T New Tab, ⌘N New Worktree, ⌘/ the sidebar.
        ("New Tab", "cmd-t"),
        ("New Worktree", "cmd-n"),
        ("Show or Hide Sidebar", "cmd-/"),
        ("Bigger Terminal Text", "cmd-="),
        ("Smaller Terminal Text", "cmd--"),
        ("Reset Font Size", "cmd-0"),
        ("Minimize", "cmd-m"),
    ];
    for (name, action) in items() {
        let got = shown_chord(&mut h, action.as_ref());
        let expected = want.iter().find(|(n, _)| *n == name).map(|(_, k)| *k);
        assert_eq!(got, expected.and_then(parsed), "{name}");
    }
}

/// Edit → Paste types what ⌘V types; Copy, Paste and Find are live in a terminal, Select All
/// in a text field (the launcher's), as their keys are.
#[test]
fn edit_items_do_what_their_keys_do() {
    let mut h = rig();
    let id = h.core(|c| c.focused_session_now()).expect("a focused pane");
    h.set_clipboard("menu paste");
    let mark = h.backend().calls().len();
    click(&mut h, &Paste);
    let by_menu = wait_some_written(&mut h, mark, id);
    assert!(!by_menu.is_empty(), "the menu's Paste typed");
    let mark = h.backend().calls().len();
    h.keys("cmd-v");
    let by_key = wait_some_written(&mut h, mark, id);
    assert_eq!(by_menu, by_key, "Paste and ⌘V type the same");
    assert!(available(&mut h, &Copy));
    assert!(available(&mut h, &Paste));
    assert!(available(&mut h, &Find));
    assert!(
        !available(&mut h, &SelectAll),
        "no Select All in a terminal"
    );
    h.keys("cmd-shift-p");
    assert!(available(&mut h, &SelectAll), "the launcher's field");
    assert!(available(&mut h, &Copy), "the field takes the menu's Copy");
    assert!(
        available(&mut h, &Paste),
        "the field takes the menu's Paste"
    );
    // Run them: Select All + Copy puts the query on the clipboard, Paste replaces it.
    h.type_text("abc");
    assert_eq!(launcher_query(&mut h), "abc");
    click(&mut h, &SelectAll);
    click(&mut h, &Copy);
    assert_eq!(h.clipboard_text().as_deref(), Some("abc"), "Edit → Copy");
    assert_eq!(launcher_query(&mut h), "abc", "Copy leaves the query");
    h.set_clipboard("xyz");
    click(&mut h, &SelectAll);
    click(&mut h, &Paste);
    assert_eq!(launcher_query(&mut h), "xyz", "Edit → Paste");
    assert_eq!(h.clipboard_text().as_deref(), Some("xyz"));
}

/// File → Close Pane and View → Activity run their commands once, through their menu-only
/// actions; nothing reaches a PTY.
#[test]
fn chordless_items_run_their_commands() {
    let mut h = rig();
    split(&mut h, 2);
    split(&mut h, 3);
    assert_eq!(h.frame().panes.len(), 3);
    let mark = h.backend().calls().len();
    click(&mut h, &MenuClosePane);
    assert_eq!(h.frame().panes.len(), 2, "one pane closed");
    click(&mut h, &MenuToggleActivity);
    assert!(h.core(|c| c.activity_mode()));
    // Rex batch 2: File → Change Worktree… opens the picker; View → Toggle Toolbar Layout
    // swaps the layout.
    h.keys("escape");
    click(&mut h, &MenuChangeWorktree);
    assert!(h.core(|c| c.launcher.as_ref().is_some_and(|l| l.is_picker())));
    h.keys("escape");
    let before = h.core(|c| c.prefs.tab_bar_position);
    click(&mut h, &MenuToggleToolbarLayout);
    assert_ne!(h.core(|c| c.prefs.tab_bar_position), before);
    let typed = h.backend().calls()[mark..]
        .iter()
        .any(|c| matches!(c, Call::Write(..)));
    assert!(!typed, "no PTY bytes");
}

/// F4 + F7: a rebind moves the shown chord (the menu is set again with the new keymap).
#[test]
fn a_rebind_moves_the_menu_chord() {
    let mut h = rig();
    let sidebar = twenty2nd_gpui::keymap::action_for(Command::ToggleSidebar);
    let new_tab = twenty2nd_gpui::keymap::action_for(Command::NewTab);
    assert_eq!(shown_chord(&mut h, sidebar.as_ref()), parsed("cmd-/"));
    assert_eq!(shown_chord(&mut h, new_tab.as_ref()), parsed("cmd-t"));
    std::fs::write(
        h.paths().root.join("keybindings.json"),
        r#"[{ "command": "toggle_sidebar", "keys": "cmd-alt-b" },
            { "command": "new_tab", "keys": "cmd-alt-n" }]"#,
    )
    .unwrap();
    // Clear the menu bar: only setting it again after the rebind brings it back (gpui reads
    // key equivalents when the menu is set, so the Mac then shows ⌥⌘B).
    h.app(|cx| cx.set_menus(Vec::<gpui::Menu>::new()));
    assert_eq!(installed(&mut h), Tree::new());
    h.command(Command::ReloadKeybindings);
    h.settle();
    assert_eq!(installed(&mut h), want_tree(), "the menu was set again");
    assert_eq!(shown_chord(&mut h, sidebar.as_ref()), parsed("cmd-alt-b"));
    assert_eq!(shown_chord(&mut h, new_tab.as_ref()), parsed("cmd-alt-n"));
}

/// Help → 22nd README opens the repository's README.
#[test]
fn help_opens_the_readme() {
    let mut h = rig();
    click(&mut h, &OpenReadme);
    assert_eq!(h.test_cx().opened_url().as_deref(), Some(README_URL));
}

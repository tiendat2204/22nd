//! The macOS menu bar (F7, Rex parity): 22nd, File, Edit, View, Window, Help.
//!
//! Every item dispatches an action the app already handles, so a menu click and a key chord do
//! the same thing. The menu's key equivalents are not written here: gpui reads them from the
//! live key bindings when the menu is set ([`shown_keystroke`] mirrors how), so they follow
//! `keybindings.json` (F4); [`crate::keymap::apply`] sets the menu again after a rebind.
//!
//! Dispatch order (gpui rev ce8287d): the key window goes first. Its view answers
//! `performKeyEquivalent:` with the whole gpui dispatch (interceptors, bindings, key
//! listeners) and returns YES when gpui handled the key; AppKit offers the chord to the menu
//! only after the window returned NO. The menu then dispatches the item's action to the same
//! focused element, and only while that action is available there. So:
//! - An item with a chord dispatches the very action the keymap binds that chord to (Copy,
//!   Paste and Find are the terminal's own actions; Settings, the sidebar and the text size are
//!   the commands), and every chord shown has ⌘: on macOS a ⌘ chord is not typed into a
//!   PTY (`core::terminal::input::is_app_chord`; G1's five text-editing chords are the
//!   exception, and no menu item uses them), so no chord the terminal needs is taken.
//! - The fire-once commands in the menu (`shell::fires_once`: Close Pane, Close Tab, Activity,
//!   and Rex batch 2's Change Worktree…, Command Palette… and Toggle Toolbar Layout)
//!   dispatch their own unbound actions ([`chordless_actions`]), which run the same command but
//!   show no chord. With the window first this is caution, not need (the held-key interceptor
//!   swallows a held ⌘W's repeats, so the menu never sees them): once a Mac run confirms a
//!   held ⌘W closes one pane with the menu present, these items can take the command actions
//!   and show ⌘W, ⇧⌘W and ⌘. as Rex does.
//!
//! The Quit item dispatches the `Quit` action, which goes through the main window's
//! `QuitGuard` (never `-[NSApp terminate:]`, which would skip the confirmation for in-process
//! terminals). Hide, Hide Others, Show All, Minimize, Zoom and Bring All to Front are the
//! platform's calls ([`bind_keys`] gives Hide ⌘H, Hide Others ⌥⌘H and Minimize ⌘M their
//! standard chords; [`register`] their handlers).

use gpui::{
    actions, Action, AnyWindowHandle, App, KeyBinding, KeyContext, Keymap, Keystroke, Menu,
    MenuItem, OperatingSystem, OsAction,
};
use twenty2nd_core::commands::Command;

use crate::keymap::{action_for, Copy, Find, Paste, Quit};
use crate::kit::text_field::SelectAll;
use crate::shell::fires_once;

/// Help → 22nd README.
pub const README_URL: &str = "https://github.com/tiendat2204/22nd#readme";

actions!(
    twentytwo,
    [
        About,
        Hide,
        HideOthers,
        ShowAll,
        MinimizeWindow,
        ZoomWindow,
        BringAllToFront,
        OpenReadme,
        // The fire-once commands' menu items (never bound to a key).
        MenuCloseTab,
        MenuClosePane,
        MenuToggleActivity,
        MenuChangeWorktree,
        MenuOpenLauncher,
        MenuToggleToolbarLayout,
    ]
);

/// The menu-only actions of the fire-once commands, each with the command it runs (the shell
/// handles them as it handles the command's own action).
pub fn chordless_actions() -> Vec<(Box<dyn Action>, Command)> {
    vec![
        (Box::new(MenuCloseTab), Command::CloseTab),
        (Box::new(MenuClosePane), Command::ClosePane),
        (Box::new(MenuToggleActivity), Command::ToggleActivity),
        (Box::new(MenuChangeWorktree), Command::ChangeWorktree),
        (Box::new(MenuOpenLauncher), Command::OpenLauncher),
        (
            Box::new(MenuToggleToolbarLayout),
            Command::ToggleToolbarLayout,
        ),
    ]
}

/// The command a menu-only action runs.
pub fn chordless_command(a: &dyn Action) -> Option<Command> {
    chordless_actions()
        .into_iter()
        .find(|(action, _)| action.partial_eq(a))
        .map(|(_, c)| c)
}

fn item(name: &str, action: Box<dyn Action>, os_action: Option<OsAction>) -> MenuItem {
    MenuItem::Action {
        name: name.to_owned().into(),
        action,
        os_action,
        checked: false,
        disabled: false,
    }
}

/// A command's item: its own action, or its menu-only one when it fires once.
fn command_item(name: &str, c: Command) -> MenuItem {
    let action = if fires_once(c) {
        chordless_actions()
            .into_iter()
            .find(|&(_, of)| of == c)
            .map(|(a, _)| a)
            .unwrap_or_else(|| unreachable!("a fire-once command in the menu: {c:?}"))
    } else {
        action_for(c)
    };
    item(name, action, None)
}

/// The menu bar (pure: no keys here, see the module docs).
pub fn menus() -> Vec<Menu> {
    vec![
        Menu::new("22nd").items([
            MenuItem::action("About 22nd", About),
            MenuItem::separator(),
            command_item("Settings…", Command::OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Hide 22nd", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit 22nd", Quit),
        ]),
        // Rex keys (batch 2): New Tab ⌘T, New Worktree ⌘N (Rex's New Session), Change
        // Worktree… (⌘K) and the Command Palette (⇧⌘P).
        Menu::new("File").items([
            command_item("New Tab", Command::NewTab),
            command_item("New Worktree", Command::NewWorktree),
            MenuItem::separator(),
            command_item("Change Worktree…", Command::ChangeWorktree),
            command_item("Command Palette…", Command::OpenLauncher),
            MenuItem::separator(),
            command_item("Close Pane", Command::ClosePane),
            command_item("Close Tab", Command::CloseTab),
        ]),
        Menu::new("Edit").items([
            // The terminal's clipboard actions (its ⌘C / ⌘V); a text field takes them too.
            // The OS selectors let a system panel (the folder picker) copy and paste.
            item("Copy", Box::new(Copy), Some(OsAction::Copy)),
            item("Paste", Box::new(Paste), Some(OsAction::Paste)),
            item("Select All", Box::new(SelectAll), Some(OsAction::SelectAll)),
            MenuItem::separator(),
            MenuItem::action("Find…", Find),
        ]),
        Menu::new("View").items([
            command_item("Show or Hide Sidebar", Command::ToggleSidebar),
            command_item("Toggle Toolbar Layout", Command::ToggleToolbarLayout),
            command_item("Show or Hide Activity", Command::ToggleActivity),
            MenuItem::separator(),
            command_item("Bigger Terminal Text", Command::TermFontBigger),
            command_item("Smaller Terminal Text", Command::TermFontSmaller),
            command_item("Reset Font Size", Command::ResetFontSize),
            // No full-screen item: macOS adds its own Enter/Exit Full Screen (⌃⌘F) to the menu
            // titled "View". ⌃⌘F and the palette row run Command::ToggleFullScreen (G5).
        ]),
        // gpui makes the menu named "Window" the app's windows menu (AppKit lists the windows).
        Menu::new("Window").items([
            MenuItem::action("Minimize", MinimizeWindow),
            MenuItem::action("Zoom", ZoomWindow),
            MenuItem::separator(),
            MenuItem::action("Bring All to Front", BringAllToFront),
        ]),
        Menu::new("Help").items([MenuItem::action("22nd README", OpenReadme)]),
    ]
}

/// Set the menu bar. Run again after a rebind: gpui reads key equivalents only here.
pub fn install(cx: &mut App) {
    cx.set_menus(menus());
}

/// The standard chords of Hide, Hide Others and Minimize (any context). They are ⌘ chords,
/// which a terminal never types, and no command uses them.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-m", MinimizeWindow, None),
    ]);
}

/// The handlers of the app and window items (once, at startup). The window calls are
/// deferred: a menu action is dispatched while its window is being updated.
pub fn register(cx: &mut App) {
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &OpenReadme, cx| cx.open_url(README_URL));
    cx.on_action(|_: &MinimizeWindow, cx| {
        cx.defer(|cx| {
            if let Some(w) = framed_active_window(cx) {
                w.update(cx, |_, window, _| window.minimize_window()).ok();
            }
        })
    });
    cx.on_action(|_: &ZoomWindow, cx| {
        cx.defer(|cx| {
            if let Some(w) = framed_active_window(cx) {
                w.update(cx, |_, window, _| window.zoom_window()).ok();
            }
        })
    });
    cx.on_action(|_: &BringAllToFront, cx| cx.defer(bring_all_to_front));
}

/// The Quick Terminal's panel (F5): only its toggle shows, hides or places it, so the window
/// items leave it out.
fn is_quick(w: &AnyWindowHandle) -> bool {
    w.downcast::<crate::quick::QuickView>().is_some()
}

/// The active window for Minimize and Zoom, unless it is the Quick Terminal.
fn framed_active_window(cx: &App) -> Option<AnyWindowHandle> {
    cx.active_window().filter(|w| !is_quick(w))
}

/// Every window of the app in front, the active one last (so it stays key). Not the Quick
/// Terminal (F5): a hidden one brought up here would stay up.
fn bring_all_to_front(cx: &mut App) {
    cx.activate(true);
    let active = cx.active_window();
    let mut windows = cx.windows();
    windows.retain(|w| Some(*w) != active && !is_quick(w));
    windows.extend(active);
    for w in windows {
        w.update(cx, |_, window, _| window.activate_window()).ok();
    }
}

/// The chord the macOS menu shows (and answers) for `action`: as gpui_macos's
/// `create_menu_item` (rev ce8287d) picks it, the first binding of the action whose context
/// matches a `Workspace > Pane > Editor` stack, else its first binding; none for a sequence.
pub fn shown_keystroke(keymap: &Keymap, action: &dyn Action) -> Option<Keystroke> {
    let mut workspace = KeyContext::new_with_defaults(OperatingSystem::Mac);
    workspace.add("Workspace");
    let mut pane = KeyContext::new_with_defaults(OperatingSystem::Mac);
    pane.add("Pane");
    let mut editor = KeyContext::new_with_defaults(OperatingSystem::Mac);
    editor.add("Editor");
    pane.extend(&editor);
    workspace.extend(&pane);
    let contexts = [workspace];
    let all: Vec<_> = keymap.bindings_for_action(action).collect();
    let binding = all
        .iter()
        .find(|b| b.predicate().is_none_or(|p| p.eval(&contexts)))
        .or(all.first())?;
    match binding.keystrokes() {
        [one] => Some(one.inner().clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each menu's title and each item's title and action (separators as "-").
    fn tree() -> Vec<(String, Vec<(String, String)>)> {
        menus()
            .into_iter()
            .map(|m| {
                let items = m
                    .items
                    .iter()
                    .map(|i| match i {
                        MenuItem::Action { name, action, .. } => {
                            (name.to_string(), action.name().to_owned())
                        }
                        MenuItem::Separator => ("-".to_owned(), String::new()),
                        _ => ("?".to_owned(), String::new()),
                    })
                    .collect();
                (m.name.to_string(), items)
            })
            .collect()
    }

    /// F7: the menu tree, pinned.
    #[test]
    fn menu_tree_is_pinned() {
        let want: Vec<(&str, Vec<(&str, &str)>)> = vec![
            (
                "22nd",
                vec![
                    ("About 22nd", "twentytwo::About"),
                    ("-", ""),
                    ("Settings…", "twentytwo::OpenSettings"),
                    ("-", ""),
                    ("Hide 22nd", "twentytwo::Hide"),
                    ("Hide Others", "twentytwo::HideOthers"),
                    ("Show All", "twentytwo::ShowAll"),
                    ("-", ""),
                    ("Quit 22nd", "twentytwo::Quit"),
                ],
            ),
            (
                "File",
                vec![
                    ("New Tab", "twentytwo::NewTab"),
                    ("New Worktree", "twentytwo::NewWorktree"),
                    ("-", ""),
                    ("Change Worktree…", "twentytwo::MenuChangeWorktree"),
                    ("Command Palette…", "twentytwo::MenuOpenLauncher"),
                    ("-", ""),
                    ("Close Pane", "twentytwo::MenuClosePane"),
                    ("Close Tab", "twentytwo::MenuCloseTab"),
                ],
            ),
            (
                "Edit",
                vec![
                    ("Copy", "twentytwo::Copy"),
                    ("Paste", "twentytwo::Paste"),
                    ("Select All", "text_field::SelectAll"),
                    ("-", ""),
                    ("Find…", "twentytwo::Find"),
                ],
            ),
            (
                "View",
                vec![
                    ("Show or Hide Sidebar", "twentytwo::ToggleSidebar"),
                    (
                        "Toggle Toolbar Layout",
                        "twentytwo::MenuToggleToolbarLayout",
                    ),
                    ("Show or Hide Activity", "twentytwo::MenuToggleActivity"),
                    ("-", ""),
                    ("Bigger Terminal Text", "twentytwo::TermFontBigger"),
                    ("Smaller Terminal Text", "twentytwo::TermFontSmaller"),
                    ("Reset Font Size", "twentytwo::ResetFontSize"),
                ],
            ),
            (
                "Window",
                vec![
                    ("Minimize", "twentytwo::MinimizeWindow"),
                    ("Zoom", "twentytwo::ZoomWindow"),
                    ("-", ""),
                    ("Bring All to Front", "twentytwo::BringAllToFront"),
                ],
            ),
            ("Help", vec![("22nd README", "twentytwo::OpenReadme")]),
        ];
        let want: Vec<(String, Vec<(String, String)>)> = want
            .into_iter()
            .map(|(m, items)| {
                let items = items
                    .into_iter()
                    .map(|(t, a)| (t.to_owned(), a.to_owned()))
                    .collect();
                (m.to_owned(), items)
            })
            .collect();
        assert_eq!(tree(), want);
    }

    /// F7: no item dispatches a fire-once command's own (bound) action; each menu-only action
    /// maps back to its command.
    #[test]
    fn fire_once_commands_go_through_menu_only_actions() {
        for m in menus() {
            for i in &m.items {
                let MenuItem::Action { name, action, .. } = i else {
                    continue;
                };
                if let Some(c) = crate::keymap::command_of(action.as_ref()) {
                    assert!(!fires_once(c), "{name}: {c:?} fires once");
                }
            }
        }
        for (a, c) in chordless_actions() {
            assert!(fires_once(c), "{c:?}");
            assert_eq!(chordless_command(a.as_ref()), Some(c));
            assert_eq!(crate::keymap::command_of(a.as_ref()), None);
        }
        assert_eq!(chordless_command(&Copy), None);
    }
}

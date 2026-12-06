//! The app menu: About 22nd, Settings… (⌘,), Quit 22nd (⌘Q). The Quit item dispatches the `Quit`
//! action, which goes through the main window's `QuitGuard` (never `-[NSApp terminate:]`, which
//! would skip the confirmation for in-process terminals).

use gpui::{actions, App, Menu, MenuItem};

use crate::keymap::{OpenSettings, Quit};

actions!(twentytwo, [About]);

pub fn install(cx: &mut App) {
    cx.set_menus(vec![Menu::new("22nd").items([
        MenuItem::action("About 22nd", About),
        MenuItem::separator(),
        MenuItem::action("Settings…", OpenSettings),
        MenuItem::separator(),
        MenuItem::action("Quit 22nd", Quit),
    ])]);
}

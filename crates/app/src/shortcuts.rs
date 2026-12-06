//! App keyboard shortcuts: the tables live in `twenty2nd_core::commands`; this module adapts
//! them to egui's `Key` / `Modifiers` and keeps the egui-only `consume_view_key`.

use eframe::egui::{Event, InputState, Key, Modifiers};
use twenty2nd_core::commands as cmds;
pub use twenty2nd_core::commands::*;

use crate::egui_adapt::{ToCore, ToEgui};

/// The app command bound to `key` with modifiers `m` on platform `p`, if any.
pub fn command_for_on(p: Platform, key: Key, m: Modifiers) -> Option<Command> {
    cmds::command_for_on(p, key.to_core(), m.to_core())
}

/// The view-level key bound to `key` with `m` on platform `p`, if any.
pub fn view_key_on(p: Platform, key: Key, m: Modifiers) -> Option<ViewKey> {
    cmds::view_key_on(p, key.to_core(), m.to_core())
}

/// Remove this frame's first press of `vk` on `p` from `input`; true when there was one.
/// macOS keeps egui's `consume_key` matching, which tolerates an extra Shift (callers try the
/// shifted key first). Windows matches exactly through [`view_key_on`].
pub fn consume_view_key(input: &mut InputState, p: Platform, vk: ViewKey) -> bool {
    match p {
        Platform::Mac => {
            let shift = Modifiers::MAC_CMD | Modifiers::SHIFT;
            let (m, key) = match vk {
                ViewKey::Find => (Modifiers::MAC_CMD, Key::F),
                ViewKey::FindNext => (Modifiers::MAC_CMD, Key::G),
                ViewKey::FindPrev => (shift, Key::G),
                ViewKey::CopySelection => (Modifiers::MAC_CMD, Key::C),
                ViewKey::Quit => (Modifiers::MAC_CMD, Key::Q),
            };
            input.consume_key(m, key)
        }
        Platform::Windows => {
            let mut hit = false;
            input.events.retain(|e| match e {
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if !hit && view_key_on(p, *key, *modifiers) == Some(vk) => {
                    hit = true;
                    false
                }
                _ => true,
            });
            hit
        }
    }
}

/// The chord tests press for `c` on `p` (the first binding when there are two). `None` for
/// commands without a shortcut (`NewTab`: the launcher lists it).
#[cfg_attr(not(test), allow(dead_code))] // test helper
pub fn chord_for(p: Platform, c: Command) -> Option<(Key, Modifiers)> {
    cmds::chord_for(p, c).map(|(k, m)| (k.to_egui(), m.to_egui()))
}

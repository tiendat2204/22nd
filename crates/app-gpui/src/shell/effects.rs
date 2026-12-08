//! What a core operation asks of the frontend ([`Effects`]), carried out by the shell. Every
//! field is applied here:
//! - `open_settings` → the Settings window (on that page);
//! - `font_step` → every terminal view gets the new size (the settings already hold it), and
//!   the settings' observers hear of it;
//! - `open_launcher` / `toggle_changes` → `Shell::pending_launcher` / `pending_changes`, which
//!   the launcher (G7) and the CHANGES view (G8) consume (mount slots in `shell/mod.rs`);
//! - `close_popover` / `toggle_popover` → the ⚙ popover (`popover_opened` when it opens);
//! - `settings_touched` → the settings' observers hear of it (a palette setting pick; the
//!   core already refreshed its prefs and scheduled the save);
//! - `focus_window` → the main window comes forward;
//! - `keybindings` → the core's keymap is bound in place of the old one (F4);
//! - `copy_text` → the clipboard, and an Info notice (Copy Debug Info);
//! - `quick` → the Quick Terminal's window shows or hides (F5);
//! - `toggle_fullscreen` → the main window enters or leaves full screen (G5);
//! - `pick_folders` → Add repo's folder picker (`Shell::pick_folders`);
//! - `repaint` → draw again.

use gpui::{Bounds, ClipboardItem, Context, Window};
use twenty2nd_core::workspace::Effects;

use super::Shell;
use crate::settings_store::SettingsStore;

/// Carry out `fx`.
pub fn apply(shell: &mut Shell, fx: Effects, window: &mut Window, cx: &mut Context<Shell>) {
    if let Some(page) = fx.open_settings {
        cx.defer(move |cx| crate::settings_window::open(cx, page));
    }
    if fx.font_step.is_some() {
        let size = shell.core.with_mut(|core| {
            core.refresh_prefs();
            core.prefs.font_size
        });
        for view in shell.views.values() {
            view.update(cx, |v, cx| {
                v.set_font_size(size);
                cx.notify();
            });
        }
    }
    if fx.font_step.is_some() || fx.settings_touched {
        // The core changed the shared settings itself: the Settings window and the theme
        // follow.
        let store = SettingsStore::global(cx);
        store.update(cx, |_, cx| cx.notify());
    }
    if fx.open_launcher {
        shell.pending_launcher = true;
    }
    // G7: the launcher opened (or moved to another group's `+`): its field takes the keys.
    if std::mem::take(&mut shell.pending_launcher) {
        shell.launcher.update(cx, |l, cx| l.open(window, cx));
    }
    if fx.toggle_changes {
        shell.pending_changes = true;
    }
    if fx.close_popover {
        shell.popover.update(cx, |p, _| p.close());
    }
    if fx.toggle_popover {
        let anchor = shell.gear_anchor();
        let opened = shell.popover.update(cx, |p, _| p.toggle(anchor));
        if opened {
            shell.core.with_mut(|c| c.popover_opened());
        }
    }
    if fx.focus_window {
        window.activate_window();
    }
    if fx.keybindings {
        // SharedCore: the keymap is read inside `with`, bound outside it.
        let keymap = shell.core.with(|c| std::sync::Arc::clone(&c.keymap));
        crate::keymap::apply(keymap, cx);
    }
    if let Some(text) = fx.copy_text {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        shell
            .core
            .with_mut(|c| c.set_info("Debug info copied".to_owned()));
    }
    if let Some(toggle) = fx.quick {
        let core = shell.core.clone();
        shell.quick.apply(toggle, &core, cx);
    }
    if fx.toggle_fullscreen {
        window.toggle_fullscreen();
    }
    if fx.pick_folders {
        shell.pick_folders(cx);
    }
    // G7's `pending_launcher` is taken above; G8's `pending_changes` is taken by the
    // shell's render (`sync_changes`), which follows `core.changes_gen`.
    cx.notify();
}

/// A core rect as gpui bounds.
pub fn bounds(r: twenty2nd_core::geom::Rect) -> Bounds<gpui::Pixels> {
    Bounds::new(
        gpui::point(gpui::px(r.min.x), gpui::px(r.min.y)),
        gpui::size(gpui::px(r.width()), gpui::px(r.height())),
    )
}

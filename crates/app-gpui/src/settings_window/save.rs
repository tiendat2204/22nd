//! Saving `settings.json` after a change, as egui's workspace view does: through
//! `Settings::save` (atomic temp-file write), `SAVE_DEBOUNCE` after the last change, never over
//! a file that could not be read at launch (`unreadable`), again `SAVE_RETRY` later when a
//! write fails, and once more on quit if a save is still due.
//!
//! A stand-in until G5a: `WorkspaceCore`'s `settings_changed` debounce takes this over and G5a
//! removes this module (TODO(G5a)).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Global, Subscription, Task};

use crate::settings_store::SettingsStore;

/// Quiet time after a change before the save (egui's `SETTINGS_SAVE_DEBOUNCE`).
pub const SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
/// After a failed write (egui's `SETTINGS_SAVE_RETRY`).
pub const SAVE_RETRY: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Pending {
    task: Option<Task<()>>,
}

struct Saver {
    _subs: Vec<Subscription>,
}

impl Global for Saver {}

/// Save `root/settings.json` whenever the global store changes.
pub fn install(root: PathBuf, cx: &mut App) {
    let store = SettingsStore::global(cx);
    let pending: Rc<RefCell<Pending>> = Rc::default();
    let (p, r) = (Rc::clone(&pending), root.clone());
    let changed = cx.observe(&store, move |_, cx| {
        schedule(&p, r.clone(), SAVE_DEBOUNCE, cx)
    });
    let (p, r) = (Rc::clone(&pending), root);
    let quit = cx.on_app_quit(move |cx| {
        if p.borrow_mut().task.take().is_some() {
            save_now(&r, cx);
        }
        async {}
    });
    cx.set_global(Saver {
        _subs: vec![changed, quit],
    });
}

fn schedule(pending: &Rc<RefCell<Pending>>, root: PathBuf, after: Duration, cx: &mut App) {
    let p = Rc::clone(pending);
    // Replacing the task drops (cancels) the one waiting.
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(after).await;
        cx.update(|cx| {
            p.borrow_mut().task = None;
            if !save_now(&root, cx) {
                schedule(&p, root.clone(), SAVE_RETRY, cx);
            }
        });
    });
    pending.borrow_mut().task = Some(task);
}

/// Write the settings now; false when the write failed (a retry is due).
fn save_now(root: &std::path::Path, cx: &App) -> bool {
    let shared = SettingsStore::global(cx).read(cx).shared();
    let settings = shared.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if settings.unreadable {
        // The owner's file could not be read at launch: these are defaults, and writing them
        // would replace it.
        return true;
    }
    match settings.save(root) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("22nd-gpui: saving settings failed: {e}; trying again shortly");
            false
        }
    }
}

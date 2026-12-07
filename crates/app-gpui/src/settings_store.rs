//! The app-wide settings: one entity every window observes (`cx.observe`), reached through a
//! gpui `Global`. This store only mutates and notifies: the workspace shell hears every change
//! and `WorkspaceCore` saves `settings.json` after its debounce (`settings_changed`).
//!
//! A change made while no shell runs (Settings opened at the daemon gate) is kept as
//! [`SettingsStore::take_unsaved`]: the shell takes it when it starts, and quitting before
//! that saves it here (the core's rules: never over an unreadable file, an atomic write).

use std::path::PathBuf;

use gpui::{App, AppContext as _, Context, Entity, Global, Subscription};

use twenty2nd_core::prefs::settings::{scheme_override, Prefs, Settings, SharedSettings};

pub struct SettingsStore {
    shared: SharedSettings,
    /// Changed since load, and no workspace core has taken the save over yet.
    unsaved: bool,
}

/// The store's entity, as a global (with its quit saver).
pub struct GlobalSettings(
    pub Entity<SettingsStore>,
    #[allow(dead_code, reason = "held for the app's life")] Option<Subscription>,
);

impl Global for GlobalSettings {}

impl SettingsStore {
    pub fn new(shared: SharedSettings) -> SettingsStore {
        SettingsStore {
            shared,
            unsaved: false,
        }
    }

    /// Make the store for `shared` (loaded from `root`) and set it as the global. On quit, a
    /// change no shell took over is saved to `root/settings.json`.
    pub fn install(shared: SharedSettings, root: PathBuf, cx: &mut App) -> Entity<SettingsStore> {
        let store = cx.new(|_| SettingsStore::new(shared));
        let held = store.clone();
        let quit = cx.on_app_quit(move |cx| {
            if held.update(cx, |s, _| s.take_unsaved()) {
                held.read(cx).save_now(&root);
            }
            async {}
        });
        cx.set_global(GlobalSettings(store.clone(), Some(quit)));
        store
    }

    /// A change is pending that nobody has taken over (and clears it): the shell's core then
    /// saves it after its debounce.
    pub fn take_unsaved(&mut self) -> bool {
        std::mem::take(&mut self.unsaved)
    }

    /// Write `root/settings.json` now: never over a file that could not be read at launch
    /// (`unreadable`), through `Settings::save`'s atomic write.
    pub fn save_now(&self, root: &std::path::Path) {
        let settings = self.lock().clone();
        if settings.unreadable {
            return;
        }
        if let Err(e) = settings.save(root) {
            eprintln!("22nd-gpui: saving settings failed: {e}");
        }
    }

    /// The global store.
    pub fn global(cx: &App) -> Entity<SettingsStore> {
        cx.global::<GlobalSettings>().0.clone()
    }

    /// What the views read, with `TWENTY2ND_SCHEME` applied.
    pub fn prefs(&self) -> Prefs {
        self.lock().prefs(scheme_override())
    }

    pub fn shared(&self) -> SharedSettings {
        self.shared.clone()
    }

    /// Change the settings and tell every observer.
    pub fn update(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Settings)) {
        f(&mut self.lock());
        self.unsaved = true;
        cx.notify();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Settings> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }
}

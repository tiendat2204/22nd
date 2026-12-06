//! The app-wide settings: one entity every window observes (`cx.observe`), reached through a
//! gpui `Global`. This store only mutates and notifies: `settings_window/save.rs` saves
//! `settings.json` after the debounce until G5a hands that to `WorkspaceCore`
//! (`settings_changed` / save debounce).

use gpui::{App, AppContext as _, Context, Entity, Global};

use twenty2nd_core::prefs::settings::{scheme_override, Prefs, Settings, SharedSettings};

pub struct SettingsStore {
    shared: SharedSettings,
}

/// The store's entity, as a global.
pub struct GlobalSettings(pub Entity<SettingsStore>);

impl Global for GlobalSettings {}

impl SettingsStore {
    pub fn new(shared: SharedSettings) -> SettingsStore {
        SettingsStore { shared }
    }

    /// Make the store for `shared` and set it as the global.
    pub fn install(shared: SharedSettings, cx: &mut App) -> Entity<SettingsStore> {
        let store = cx.new(|_| SettingsStore::new(shared));
        cx.set_global(GlobalSettings(store.clone()));
        store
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
        cx.notify();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Settings> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }
}

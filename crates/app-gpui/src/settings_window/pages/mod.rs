//! The Settings pages. Each draws its rows with [`super::rows`] into a [`PageCx`] and writes
//! through `SettingsStore::update` (the saver writes `settings.json` after the debounce) or a
//! [`super::SettingsHooks`] hook. Accounts and Themes are placeholders until G9b.

pub mod general;
pub mod interface;
pub mod notifications;
pub mod shortcuts;
pub mod terminal;

use std::path::Path;

use gpui::{App, Context, Entity, SharedString, Window};
use twenty2nd_core::commands::Platform;
use twenty2nd_core::prefs::settings::Settings;

use super::rows::{Apply, Dropdowns, Rows};
use super::{Page, SettingsView};
use crate::kit::dropdown::Dropdown;
use crate::settings_store::SettingsStore;

/// What a page draws with and writes to.
pub struct PageCx<'a> {
    /// The settings as they are this frame.
    pub settings: Settings,
    pub store: Entity<SettingsStore>,
    pub rows: &'a mut Rows,
    pub dropdowns: &'a mut Dropdowns,
    pub platform: Platform,
    /// The data folder (General shows it).
    pub data_root: &'a Path,
}

/// A control callback that writes one setting with `f`.
pub fn set<T: 'static>(
    store: &Entity<SettingsStore>,
    f: fn(&mut Settings, T),
) -> impl Fn(T, &mut Window, &mut App) + Clone + 'static {
    let store = store.clone();
    move |v, _, cx| store.update(cx, |s, cx| s.update(cx, |st| f(st, v)))
}

/// The dropdown of row `label` over `options`, showing `value`; a pick writes it with `f`.
pub fn dropdown<T: Clone + PartialEq + 'static>(
    dropdowns: &mut Dropdowns,
    store: &Entity<SettingsStore>,
    label: &'static str,
    options: Vec<(T, String)>,
    value: &T,
    f: fn(&mut Settings, T),
    cx: &mut Context<SettingsView>,
) -> Entity<Dropdown<usize>> {
    let selected = options.iter().position(|(v, _)| v == value).unwrap_or(0);
    let labels: Vec<SharedString> = options
        .iter()
        .map(|(_, s)| SharedString::from(s.clone()))
        .collect();
    let values: Vec<T> = options.into_iter().map(|(v, _)| v).collect();
    let store = store.clone();
    let apply: Apply = std::rc::Rc::new(move |i, cx| {
        if let Some(v) = values.get(i).cloned() {
            store.update(cx, |s, cx| s.update(cx, |st| f(st, v)));
        }
    });
    dropdowns.get(label, labels, selected, apply, cx)
}

/// `(value, &str)` options as owned labels.
pub fn owned<T: Clone>(options: &[(T, &str)]) -> Vec<(T, String)> {
    options
        .iter()
        .map(|(v, s)| (v.clone(), (*s).to_owned()))
        .collect()
}

/// Draw `page` into `p`.
pub fn show(page: Page, p: &mut PageCx, cx: &mut Context<SettingsView>) {
    match page {
        Page::General => general::show(p, cx),
        Page::Interface => interface::show(p, cx),
        Page::Terminal => terminal::show(p, cx),
        Page::Shortcuts => shortcuts::show(p, cx),
        Page::Notifications => notifications::show(p, cx),
        // G9b fills these in (the Accounts screen and the Themes page).
        Page::Accounts | Page::Themes => {}
    }
}

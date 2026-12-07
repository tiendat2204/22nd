//! The Settings Themes page through the Harness (twins of egui's `settings_window/themes.rs`
//! tests): the built-in cards, a choice per list, the in-use marker, imported themes after the
//! built-ins, and the import through the file prompt or a file dropped on the window.

mod support;

use std::path::PathBuf;

use gpui::Entity;
use support::{sel, Harness};
use twenty2nd_core::prefs::settings::{Scheme, Settings};
use twenty2nd_core::prefs::theme_store::{ImportStatus, ThemeStore};
use twenty2nd_core::settings_nav::{THEMES_IMPORT, THEMES_LABELS};
use twenty2nd_design::theme_import::ImportError;
use twenty2nd_design::themes::find;
use twenty2nd_gpui::settings_store::SettingsStore;
use twenty2nd_gpui::settings_window::pages::themes::ThemesDrawn;
use twenty2nd_gpui::settings_window::{self as sw, Page, SettingsView};

const DARK_NAMES: [&str; 5] = [
    "22nd Dark",
    "High Contrast",
    "Saigon Night",
    "Moss",
    "Amber",
];
const LIGHT_NAMES: [&str; 4] = ["22nd Light", "Paper", "Mint", "Mist"];

fn open_themes(h: &mut Harness) -> Entity<SettingsView> {
    h.open();
    h.app(|cx| sw::open(cx, Some(Page::Themes)));
    let handle = h.app(|cx| sw::handle(cx)).expect("Settings opened");
    h.use_window(handle.into());
    h.app(|cx| handle.entity(cx).expect("the view"))
}

fn drawn(h: &mut Harness, v: &Entity<SettingsView>) -> ThemesDrawn {
    h.read_entity(v, |v| v.themes_drawn().clone())
}

fn settings(h: &mut Harness) -> Settings {
    h.app(|cx| {
        let shared = SettingsStore::global(cx).read(cx).shared();
        let s = shared.lock().unwrap().clone();
        s
    })
}

fn names(list: &[(String, String, bool)]) -> Vec<&str> {
    list.iter().map(|(_, n, _)| n.as_str()).collect()
}

fn chosen(list: &[(String, String, bool)]) -> Vec<&str> {
    list.iter()
        .filter(|(.., on)| *on)
        .map(|(_, n, _)| n.as_str())
        .collect()
}

/// Draw the page again (an import from outside the page).
fn redraw(h: &mut Harness, v: &Entity<SettingsView>) {
    h.update_entity(v, |_, _, cx| cx.notify());
}

#[test]
fn themes_page_lists_all_builtins() {
    let mut h = Harness::new();
    let v = open_themes(&mut h);
    let d = drawn(&mut h, &v);
    assert_eq!(
        &names(&d.dark)[..5],
        DARK_NAMES,
        "Dark list first, in order"
    );
    assert_eq!(&names(&d.light)[..4], LIGHT_NAMES);
    assert!(d
        .dark
        .iter()
        .all(|(id, ..)| find(id).is_some_and(|t| t.dark)));
    assert!(d
        .light
        .iter()
        .all(|(id, ..)| find(id).is_some_and(|t| !t.dark)));
    assert_eq!(chosen(&d.dark), ["22nd Dark"]);
    assert_eq!(chosen(&d.light), ["22nd Light"]);
    let recorded = h.read_entity(&v, |v| v.drawn().recorded.clone());
    assert_eq!(recorded, THEMES_LABELS);
    assert!(h.has_element("theme-card-moss"));
    assert!(h.has_element("import-a-ghostty-or-iterm-theme-btn-0"));
}

#[test]
fn clicking_a_card_selects_it_in_its_list() {
    let mut h = Harness::new();
    let v = open_themes(&mut h);
    h.click_on("theme-card-moss");
    assert_eq!(settings(&mut h).dark_theme, "moss");
    assert_eq!(
        settings(&mut h).light_theme,
        "22nd-light",
        "light unchanged"
    );
    let d = drawn(&mut h, &v);
    assert_eq!(chosen(&d.dark), ["Moss"]);
    // Only the Light list (other tests' imports can lengthen the Dark one).
    h.update_entity(&v, |v, w, cx| v.set_query("light mode", w, cx));
    h.click_on("theme-card-paper");
    assert_eq!(settings(&mut h).light_theme, "paper");
    assert_eq!(settings(&mut h).dark_theme, "moss");
    assert_eq!(chosen(&drawn(&mut h, &v).light), ["Paper"]);
}

#[test]
fn in_use_marker_follows_the_resolved_scheme() {
    let mut h = Harness::new();
    let v = open_themes(&mut h);
    for (scheme, dark) in [(Scheme::Dark, true), (Scheme::Light, false)] {
        h.set_settings(move |s| s.scheme = scheme);
        let d = drawn(&mut h, &v);
        assert_eq!(d.in_use_dark, dark, "{scheme:?}");
        assert!(h.has_element(if dark {
            "section-mark-dark-mode"
        } else {
            "section-mark-light-mode"
        }));
        assert!(!h.has_element(if dark {
            "section-mark-light-mode"
        } else {
            "section-mark-dark-mode"
        }));
        assert_eq!(d.mark_color, d.theme.accent_text);
    }
}

#[test]
fn imported_themes_appear_after_builtins() {
    let mut h = Harness::new();
    let v = open_themes(&mut h);
    let src = twenty2nd_core::test_env::tempdir();
    let store = ThemeStore::new(&h.paths().root);
    let d = src.path().join("Page Listed Dark");
    std::fs::write(&d, "background = #101418\n").unwrap();
    let l = src.path().join("Page Listed Light");
    std::fs::write(&l, "background = #fafaf0\n").unwrap();
    assert!(store.import(&d).unwrap().dark);
    assert!(!store.import(&l).unwrap().dark);
    redraw(&mut h, &v);
    let drawn = drawn(&mut h, &v);
    let dark = names(&drawn.dark);
    let light = names(&drawn.light);
    let at = |list: &[&str], n: &str| list.iter().position(|x| *x == n).unwrap();
    assert!(at(&dark, "Page Listed Dark") > at(&dark, "Amber"));
    assert!(at(&light, "Page Listed Light") > at(&light, "Mist"));
    h.update_entity(&v, |v, w, cx| v.set_query("dark mode", w, cx));
    h.click_on("theme-card-imported-page-listed-dark");
    assert_eq!(settings(&mut h).dark_theme, "imported-page-listed-dark");
}

#[test]
fn import_error_is_shown_in_error_colour() {
    let mut h = Harness::new();
    let v = open_themes(&mut h);
    let src = twenty2nd_core::test_env::tempdir();
    let bad = src.path().join("Page Not A Theme.theme");
    std::fs::write(&bad, "font-size = 13\n").unwrap();
    h.drop_files(400.0, 300.0, vec![bad]);
    let d = drawn(&mut h, &v);
    let (text, kind, color) = d.status.clone().expect("a status");
    assert_eq!(text, ImportError::NotATheme.to_string());
    assert_eq!(kind, ImportStatus::Failed);
    assert_eq!(color, d.theme.error);
    assert!(h.has_element("themes-import-status"));
    assert!(!h.paths().root.join("themes").exists());
}

#[test]
fn dropped_file_is_imported() {
    let mut h = Harness::new();
    let v = open_themes(&mut h);
    let src = twenty2nd_core::test_env::tempdir();
    let path = src.path().join("Page Dropped.theme");
    std::fs::write(&path, "background = #0c0d0e\nforeground = #e0e0e0\n").unwrap();
    h.drop_files(400.0, 300.0, vec![path]);
    let d = drawn(&mut h, &v);
    let (text, kind, color) = d.status.clone().expect("a status");
    assert_eq!(text, "Imported “Page Dropped” into Dark mode.");
    assert_eq!((kind, color), (ImportStatus::Done, d.theme.dim));
    assert!(find("imported-page-dropped").is_some());
    assert!(h.paths().root.join("themes/page-dropped.theme").is_file());
    // The new card is listed in the Dark row; nothing was chosen.
    assert!(names(&d.dark).contains(&"Page Dropped"));
    assert_eq!(settings(&mut h).dark_theme, "22nd-dark");
}

#[test]
fn unsaved_import_is_flagged() {
    let mut h = Harness::new();
    let v = open_themes(&mut h);
    std::fs::write(h.paths().root.join("themes"), "").unwrap();
    let src = twenty2nd_core::test_env::tempdir();
    let path = src.path().join("Page Unsaved");
    std::fs::write(&path, "background = #fafafa\n").unwrap();
    h.drop_files(400.0, 300.0, vec![path]);
    let d = drawn(&mut h, &v);
    let (text, kind, color) = d.status.clone().expect("a status");
    assert_eq!(
        text,
        "Imported “Page Unsaved” into Light mode for this session only: it couldn't be saved."
    );
    assert_eq!((kind, color), (ImportStatus::Unsaved, d.theme.waiting));
}

/// "Import…" asks for one file (no folders) and imports the pick; a cancelled prompt changes
/// nothing.
#[test]
fn import_button_asks_for_one_file() {
    let mut h = Harness::new();
    let v = open_themes(&mut h);
    let src = twenty2nd_core::test_env::tempdir();
    let path = src.path().join("Page Picked");
    std::fs::write(&path, "background = #111111\n").unwrap();
    // Other tests' imports (one registry per process) can push the row below the fold.
    h.update_entity(&v, |v, w, cx| v.set_query("import", w, cx));
    let button = sel(format!("{}-btn-0", sw::rows::slug(THEMES_IMPORT)));
    h.click_on(button);
    let options = h.answer_path_prompt(None).expect("a prompt");
    assert_eq!(
        (options.files, options.directories, options.multiple),
        (true, false, false)
    );
    assert_eq!(drawn(&mut h, &v).status, None, "cancelled: nothing");
    h.click_on(button);
    h.answer_path_prompt(Some(vec![PathBuf::from(&path)]));
    let d = drawn(&mut h, &v);
    assert_eq!(
        d.status.map(|s| s.0).as_deref(),
        Some("Imported “Page Picked” into Dark mode.")
    );
}

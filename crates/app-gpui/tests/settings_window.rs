//! The Settings window through the Harness: one window, its close and quit rules, key
//! isolation, the nav and search, the row kit, and the Interface / Terminal / General pages
//! writing settings (twins of egui's `settings_window/{tests, host, rows, interface,
//! general}.rs`).

mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{point, px, size, AnyWindowHandle, App, Entity, WindowBounds, WindowHandle};
use support::Harness;
use twenty2nd_core::notify::NotifyGlue;
use twenty2nd_core::prefs::app_icon::AppIcon;
use twenty2nd_core::prefs::settings::{
    CursorStyle, LinksOpenApps, Scheme, Settings, TabBarPosition, UiTextSize, Visibility,
};
use twenty2nd_core::prefs::update_check::UpdateChannel;
use twenty2nd_core::settings_nav::{extra_labels, FONT_SIZES, SHORTCUTS_LABELS};
use twenty2nd_core::workspace::commands::SETTINGS_SAVE_DEBOUNCE as SAVE_DEBOUNCE;
use twenty2nd_gpui::keymap::OpenLauncher;
use twenty2nd_gpui::settings_store::SettingsStore;
use twenty2nd_gpui::settings_window::pages::interface::glass_supported;
use twenty2nd_gpui::settings_window::{
    self as sw, DaemonRow, DaemonState, Page, SettingsHooks, SettingsView,
};
use twenty2nd_notify::{NotifyConfig, NullNotifier, NullPower};

fn settings_handle(h: &mut Harness) -> Option<WindowHandle<SettingsView>> {
    h.app(|cx| sw::handle(cx))
}

/// Open Settings (on `page`) and aim the Harness at it.
fn open_on(h: &mut Harness, page: Option<Page>) -> Entity<SettingsView> {
    h.app(|cx| sw::open(cx, page));
    let handle = settings_handle(h).expect("Settings opened");
    h.use_window(handle.into());
    view(h)
}

fn view(h: &mut Harness) -> Entity<SettingsView> {
    let handle = settings_handle(h).expect("Settings open");
    h.app(|cx| handle.entity(cx).expect("the view"))
}

fn page(h: &mut Harness, v: &Entity<SettingsView>) -> Page {
    h.read_entity(v, |v| v.page())
}

fn query(h: &mut Harness, v: &Entity<SettingsView>) -> String {
    h.read_entity(v, |v| v.query())
}

fn set_query(h: &mut Harness, v: &Entity<SettingsView>, q: &str) {
    let q = q.to_owned();
    h.update_entity(v, move |v, window, cx| v.set_query(&q, window, cx));
}

fn settings(h: &mut Harness) -> Settings {
    h.app(|cx| {
        let shared = SettingsStore::global(cx).read(cx).shared();
        let s = shared.lock().unwrap().clone();
        s
    })
}

fn opened(h: &Harness) -> usize {
    h.windows().len()
}

fn hit(h: &mut Harness, v: &Entity<SettingsView>, p: Page) -> bool {
    h.read_entity(v, |v| v.hits())
        .into_iter()
        .find(|(x, _)| *x == p)
        .expect("listed")
        .1
}

#[test]
fn window_options_are_860_by_620_at_least_640_by_420() {
    let mut h = Harness::new();
    h.open();
    let o = h.app(|cx| sw::window_options(cx));
    match o.window_bounds {
        Some(WindowBounds::Windowed(b)) => assert_eq!(b.size, size(px(860.), px(620.))),
        other => panic!("{other:?}"),
    }
    assert_eq!(o.window_min_size, Some(size(px(640.), px(420.))));
    let title = o.titlebar.expect("titlebar");
    assert_eq!(title.title.as_deref(), Some("Settings"));
    assert!(title.appears_transparent);
    assert_eq!(title.traffic_light_position, Some(point(px(14.), px(14.))));
    assert!(!o.is_minimizable);
}

#[test]
fn open_twice_keeps_one_window_and_focuses_it() {
    let mut h = Harness::new();
    h.open();
    let main = h.main_handle().unwrap();
    let v = open_on(&mut h, None);
    assert_eq!(opened(&h), 2, "main and Settings");
    let settings: AnyWindowHandle = settings_handle(&mut h).unwrap().into();
    assert_eq!(h.active_window(), Some(settings));
    // ⌘, from the main window: the same window, brought to the front.
    h.use_window(main);
    assert_eq!(h.active_window(), Some(main));
    h.keys("cmd-,");
    assert_eq!(opened(&h), 2, "still one Settings window");
    assert_eq!(h.active_window(), Some(settings));
    // Twice in a row while it opens: one window.
    h.app(sw::close);
    assert_eq!(opened(&h), 1);
    h.app(|cx| {
        sw::open(cx, None);
        sw::open(cx, None);
    });
    assert_eq!(opened(&h), 2);
    // A page switches the open window.
    h.app(|cx| sw::open(cx, Some(Page::Shortcuts)));
    let v2 = view(&mut h);
    assert_eq!(page(&mut h, &v2), Page::Shortcuts);
    drop(v);
}

#[test]
fn cmd_w_in_settings_closes_settings_only() {
    let mut h = Harness::new();
    h.open();
    let v = open_on(&mut h, Some(Page::Terminal));
    set_query(&mut h, &v, "cursor");
    h.keys("cmd-w");
    assert!(settings_handle(&mut h).is_none(), "Settings closed");
    assert_eq!(opened(&h), 1);
    assert!(h.has_main_window() && !h.quit_requested(), "main stays");
    // Reopened: the page it showed, the search cleared.
    let v = open_on(&mut h, None);
    assert_eq!(page(&mut h, &v), Page::Terminal);
    assert_eq!(query(&mut h, &v), "");
}

#[test]
fn cmd_q_in_settings_asks_the_main_window_to_close() {
    // In-process terminals: the main window's guard asks, Settings stays meanwhile.
    let mut h = Harness::new();
    h.add_session();
    h.open_in_process();
    open_on(&mut h, None);
    h.keys("cmd-q");
    let (msg, _) = h.prompt().expect("the quit guard asks");
    assert_eq!(msg, "Quit 22nd?");
    assert_eq!(h.active_window(), h.main_handle(), "main comes forward");
    assert!(
        settings_handle(&mut h).is_some(),
        "Settings goes when the app goes"
    );
    assert!(!h.quit_requested());
    drop(h);
    // Through the daemon the guard lets it quit at once.
    let mut h = Harness::new();
    h.open();
    open_on(&mut h, None);
    h.keys("cmd-q");
    assert!(h.prompt().is_none());
    assert!(h.quit_requested());
}

#[test]
fn closing_main_closes_settings() {
    let mut h = Harness::new();
    h.open();
    open_on(&mut h, None);
    assert_eq!(opened(&h), 2);
    h.update_root(|_, window, _| window.remove_window());
    assert!(settings_handle(&mut h).is_none());
    assert_eq!(opened(&h), 0);
}

#[test]
fn typing_in_settings_never_reaches_main() {
    let mut h = Harness::new();
    h.open();
    let new_tabs = Rc::new(Cell::new(0));
    let n = Rc::clone(&new_tabs);
    h.app(move |cx| {
        cx.on_action(move |_: &OpenLauncher, _| n.set(n.get() + 1));
    });
    let v = open_on(&mut h, None);
    h.type_text("tab");
    h.keys("cmd-shift-p");
    h.type_text("Xin chào");
    let field = h.read_entity(&v, |v| v.search_field());
    assert_eq!(
        h.read_entity(&field, |f| f.text().to_owned()),
        "tabXin chào"
    );
    assert_eq!(query(&mut h, &v), "tabXin chào");
    assert_eq!(
        new_tabs.get(),
        0,
        "⇧⌘P (the launcher) in Settings is not main's"
    );
    // Positive control: the same chord in main.
    let main = h.main_handle().unwrap();
    h.use_window(main);
    h.keys("cmd-shift-p");
    assert_eq!(new_tabs.get(), 1);
}

#[test]
fn back_and_forward_follow_history() {
    let mut h = Harness::new();
    h.open();
    let v = open_on(&mut h, None);
    assert_eq!(page(&mut h, &v), Page::Accounts, "the first page");
    h.click_on("nav-general");
    h.click_on("nav-terminal");
    assert_eq!(page(&mut h, &v), Page::Terminal);
    h.click_on("settings-back");
    assert_eq!(page(&mut h, &v), Page::General);
    h.click_on("settings-back");
    h.click_on("settings-back");
    assert_eq!(page(&mut h, &v), Page::Accounts, "stops at the start");
    h.click_on("settings-forward");
    h.click_on("settings-forward");
    h.click_on("settings-forward");
    assert_eq!(page(&mut h, &v), Page::Terminal, "stops at the end");
    h.click_on("settings-back");
    h.click_on("nav-shortcuts");
    assert!(!h.read_entity(&v, |v| v.can_forward()));
    h.click_on("settings-forward");
    assert_eq!(
        page(&mut h, &v),
        Page::Shortcuts,
        "a new page drops the forward history"
    );
    // ⌘[ / ⌘] do the same.
    h.keys("cmd-[");
    assert_eq!(page(&mut h, &v), Page::General);
    h.keys("cmd-]");
    assert_eq!(page(&mut h, &v), Page::Shortcuts);
}

#[test]
fn search_filters_rows_and_jumps_to_first_hit() {
    let mut h = Harness::new();
    h.open();
    let v = open_on(&mut h, Some(Page::Accounts));
    // The field has the focus from the start: type into it.
    h.type_text("SPLIT");
    assert_eq!(query(&mut h, &v), "SPLIT");
    assert_eq!(
        page(&mut h, &v),
        Page::Interface,
        "Accounts has no hit: the first page with one opens (G8's Autobalance splits)"
    );
    h.update_entity(&v, |v, w, cx| v.go(Page::Shortcuts, w, cx));
    for shown in [
        "row-split-pane-right",
        "row-split-pane-down",
        "row-split-group-right",
    ] {
        assert!(h.has_element(shown), "{shown}");
    }
    for hidden in ["row-close-tab", "row-find"] {
        assert!(!h.has_element(hidden), "{hidden}");
    }
    // Pages without a hit are drawn faint; the one with hits is not.
    assert!(!hit(&mut h, &v, Page::General));
    assert!(!hit(&mut h, &v, Page::Accounts));
    assert!(hit(&mut h, &v, Page::Shortcuts));
    assert!(!h.has_element("settings-no-results-column"));
    assert!(!h.has_element("settings-no-results-page"));
    // A query the shown page answers keeps it.
    set_query(&mut h, &v, "next");
    assert_eq!(page(&mut h, &v), Page::Shortcuts);
    // Every page with a hit is searched, drawn or not: the first in list order wins.
    for q in ["tab", "worktree", "terminal text"] {
        h.update_entity(&v, |v, w, cx| v.go(Page::General, w, cx));
        set_query(&mut h, &v, q);
        let want = Page::ALL
            .into_iter()
            .find(|p| p.hit(&twenty2nd_core::settings_nav::normalize(q)))
            .expect("a hit");
        assert_eq!(page(&mut h, &v), want, "{q}");
        set_query(&mut h, &v, "");
    }
}

/// "outline" is a row of the Interface page, and nowhere earlier in the list.
#[test]
fn search_outline_opens_interface() {
    let mut h = Harness::new();
    h.open();
    let v = open_on(&mut h, Some(Page::Accounts));
    set_query(&mut h, &v, "outline");
    assert_eq!(page(&mut h, &v), Page::Interface);
    assert!(h.has_element("row-active-pane-outline"));
    assert!(!h.has_element("row-colour-scheme"));
}

#[test]
fn search_without_hits_keeps_page() {
    let mut h = Harness::new();
    h.open();
    let v = open_on(&mut h, Some(Page::Shortcuts));
    for q in ["zzz", "Cỡ chữ", "🙂"] {
        set_query(&mut h, &v, q);
        assert_eq!(page(&mut h, &v), Page::Shortcuts, "{q}");
        assert!(h.has_element("settings-no-results-column"), "{q}");
        assert!(!h.has_element("row-close-tab"), "{q}: rows filtered");
        assert_eq!(h.read_entity(&v, |v| v.drawn().hits), 0, "{q}");
        set_query(&mut h, &v, "");
        assert!(!h.has_element("settings-no-results-column"));
        assert!(
            h.has_element("row-close-tab"),
            "{q}: clearing restores rows"
        );
        assert_eq!(
            h.read_entity(&v, |v| v.drawn().hits),
            SHORTCUTS_LABELS.len()
        );
    }
}

/// A search whose only hits are labels the page does not draw now (Accounts' Keychain row,
/// and the Accounts page is G9b's) says so in the page body.
#[test]
fn search_with_no_drawn_hit_says_no_results_in_the_page() {
    let mut h = Harness::new();
    h.open();
    let v = open_on(&mut h, Some(Page::Accounts));
    set_query(&mut h, &v, "keychain");
    assert_eq!(page(&mut h, &v), Page::Accounts);
    assert_eq!(h.read_entity(&v, |v| v.drawn().hits), 0);
    assert!(h.read_entity(&v, |v| v.drawn().no_results_page));
    assert!(h.has_element("settings-no-results-page"));
    assert!(!h.has_element("settings-no-results-column"));
    set_query(&mut h, &v, "cursor");
    assert!(h.read_entity(&v, |v| v.drawn().hits) > 0);
    assert!(!h.has_element("settings-no-results-page"));
}

#[test]
fn every_drawn_label_is_searchable() {
    let mut h = Harness::new();
    h.open();
    let v = open_on(&mut h, None);
    for p in Page::ALL {
        h.update_entity(&v, move |v, w, cx| v.go(p, w, cx));
        let recorded = h.read_entity(&v, |v| v.drawn().recorded.clone());
        for label in &recorded {
            assert!(
                p.labels().contains(label) || extra_labels(p).contains(label),
                "{p:?} draws {label:?}, not in its labels"
            );
        }
        // G9b draws Accounts and Themes.
        if matches!(p, Page::Accounts | Page::Themes) {
            continue;
        }
        for label in p.labels() {
            if *label == "Interface style" && !glass_supported() {
                continue;
            }
            assert!(recorded.contains(label), "{p:?} never draws {label:?}");
        }
    }
}

#[test]
fn esc_closes_search_then_window() {
    let mut h = Harness::new();
    h.open();
    let v = open_on(&mut h, None);
    h.type_text("tab");
    h.keys("escape");
    assert_eq!(query(&mut h, &v), "", "the first Esc clears the search");
    assert!(settings_handle(&mut h).is_some());
    h.keys("escape");
    assert!(
        settings_handle(&mut h).is_none(),
        "the next closes the window"
    );
    // With the focus on the window rather than the field: the same.
    let v = open_on(&mut h, None);
    set_query(&mut h, &v, "tab");
    h.update_entity(&v, |v, window, cx| {
        let f = gpui::Focusable::focus_handle(v, cx);
        window.focus(&f, cx);
    });
    h.keys("escape");
    assert_eq!(query(&mut h, &v), "");
    assert!(settings_handle(&mut h).is_some());
    h.keys("escape");
    assert!(settings_handle(&mut h).is_none());
}

#[test]
fn esc_on_an_open_dropdown_keeps_settings_open() {
    let mut h = Harness::new();
    h.open();
    open_on(&mut h, Some(Page::Terminal));
    h.click_on("cursor-style-dd-trigger");
    assert!(h.has_element("cursor-style-dd-opt-1"), "the list is open");
    h.keys("escape");
    assert!(
        !h.has_element("cursor-style-dd-opt-1"),
        "Esc closed the list"
    );
    assert!(
        settings_handle(&mut h).is_some(),
        "and left the window open"
    );
    h.keys("escape");
    assert!(
        settings_handle(&mut h).is_none(),
        "the next Esc closes the window"
    );
}

#[test]
fn interface_changes_apply_live_and_persist() {
    let mut h = Harness::new();
    h.open();
    h.update_root(|root, _, cx| root.set_system_dark(true, cx));
    assert!(
        h.read(|root, cx| root.theme(cx).dark),
        "Auto on a dark system"
    );
    open_on(&mut h, Some(Page::Interface));
    h.click_on("colour-scheme-seg-1");
    assert_eq!(settings(&mut h).scheme, Scheme::Light);
    assert!(
        !h.read(|root, cx| root.theme(cx).dark),
        "the main window's theme follows at once"
    );
    // Left is the gpui default (Rex UI G1): pick Above.
    h.click_on("tab-bar-position-seg-0");
    assert_eq!(settings(&mut h).tab_bar_position, TabBarPosition::Above);
    h.click_on("tab-bar-behaviour-dd-trigger");
    h.click_on("tab-bar-behaviour-dd-opt-1");
    assert_eq!(settings(&mut h).tab_bar_behaviour, Visibility::OnHover);
    let file = h.paths().root.join("settings.json");
    assert!(!file.exists(), "saved only after the debounce");
    h.advance_synced(SAVE_DEBOUNCE + Duration::from_millis(50));
    let saved = Settings::load(&h.paths().root);
    assert_eq!(saved.scheme, Scheme::Light);
    assert_eq!(saved.tab_bar_position, TabBarPosition::Above);
    assert!(
        saved.rex_layout,
        "the adoption is recorded with the first save"
    );
    assert_eq!(saved.tab_bar_behaviour, Visibility::OnHover);
    let leftovers: Vec<_> = std::fs::read_dir(&h.paths().root)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "atomic write leaves no temp file");
}

/// A settings.json that could not be read at launch is never saved over.
#[test]
fn unreadable_settings_are_never_saved_over() {
    let mut h = Harness::new();
    h.open();
    h.app(|cx| {
        let store = SettingsStore::global(cx);
        store.update(cx, |s, cx| s.update(cx, |x| x.unreadable = true));
    });
    open_on(&mut h, Some(Page::Interface));
    h.click_on("colour-scheme-seg-2");
    h.advance_synced(SAVE_DEBOUNCE * 4);
    assert!(!h.paths().root.join("settings.json").exists());
}

#[test]
fn toggle_and_segmented_change_their_value() {
    let mut h = Harness::new();
    h.open();
    open_on(&mut h, Some(Page::Interface));
    assert!(settings(&mut h).tint_with_theme, "on by default");
    h.click_on("tint-with-theme-toggle");
    assert!(!settings(&mut h).tint_with_theme);
    h.click_on("tint-with-theme-toggle");
    assert!(settings(&mut h).tint_with_theme);
    h.click_on("ui-text-size-seg-2");
    assert_eq!(settings(&mut h).ui_text_size, UiTextSize::Large);
    h.click_on("status-on-tabs-toggle");
    assert!(!settings(&mut h).status_on_tabs);
}

#[test]
fn dropdown_picks_from_its_list() {
    let mut h = Harness::new();
    h.open();
    open_on(&mut h, Some(Page::Terminal));
    let i18 = FONT_SIZES.iter().position(|&s| s == 18.0).unwrap();
    h.click_on("font-size-dd-trigger");
    let sel: &'static str = Box::leak(format!("font-size-dd-opt-{i18}").into_boxed_str());
    h.click_on(sel);
    assert_eq!(settings(&mut h).font_size, 18.0);
    h.click_on("cursor-style-dd-trigger");
    h.click_on("cursor-style-dd-opt-1");
    assert_eq!(settings(&mut h).cursor_style, CursorStyle::Bar);
    assert!(
        !h.has_element("cursor-style-dd-opt-1"),
        "picking closes the list"
    );
    h.click_on("blink-toggle");
    assert!(settings(&mut h).cursor_blink);
    h.click_on("improve-text-contrast-toggle");
    assert!(!settings(&mut h).improve_contrast);
}

/// Rex's Terminal > Selection: Copy on selection, off until turned on.
#[test]
fn copy_on_selection_toggle_writes_settings() {
    let mut h = Harness::new();
    h.open();
    open_on(&mut h, Some(Page::Terminal));
    assert!(!settings(&mut h).copy_on_select);
    h.click_on("copy-on-selection-toggle");
    assert!(settings(&mut h).copy_on_select);
    h.click_on("copy-on-selection-toggle");
    assert!(!settings(&mut h).copy_on_select);
}

/// G3: Rex's Terminal > Links: "Links that open apps", Ask until changed; Ask is not written.
#[test]
fn links_open_apps_dropdown_writes_settings() {
    let mut h = Harness::new();
    h.open();
    open_on(&mut h, Some(Page::Terminal));
    assert_eq!(settings(&mut h).links_open_apps, LinksOpenApps::Ask);
    let sv = view(&mut h);
    set_query(&mut h, &sv, "links");
    h.click_on("links-that-open-apps-dd-trigger");
    h.click_on("links-that-open-apps-dd-opt-2");
    assert_eq!(settings(&mut h).links_open_apps, LinksOpenApps::Never);
    h.click_on("links-that-open-apps-dd-trigger");
    h.click_on("links-that-open-apps-dd-opt-1");
    assert_eq!(settings(&mut h).links_open_apps, LinksOpenApps::Always);
    h.advance_synced(SAVE_DEBOUNCE + Duration::from_millis(50));
    assert_eq!(
        Settings::load(&h.paths().root).links_open_apps,
        LinksOpenApps::Always
    );
    h.click_on("links-that-open-apps-dd-trigger");
    h.click_on("links-that-open-apps-dd-opt-0");
    h.advance_synced(SAVE_DEBOUNCE + Duration::from_millis(50));
    let text = std::fs::read_to_string(h.paths().root.join("settings.json")).unwrap();
    assert!(
        !text.contains("links_open_apps"),
        "Ask is not written: {text}"
    );
}

/// F1: Resume agents (Rex's Program Resume), on until turned off.
#[test]
fn resume_agents_toggle_writes_settings() {
    let mut h = Harness::new();
    h.open();
    open_on(&mut h, Some(Page::Interface));
    assert!(settings(&mut h).resume_agents);
    let sv = view(&mut h);
    set_query(&mut h, &sv, "resume");
    h.click_on("resume-agents-toggle");
    assert!(!settings(&mut h).resume_agents);
    h.click_on("resume-agents-toggle");
    assert!(settings(&mut h).resume_agents);
}

/// G8: Autobalance splits (Rex's Interface > Splits & Focus), off until turned on.
#[test]
fn autobalance_splits_toggle_writes_settings() {
    let mut h = Harness::new();
    h.open();
    open_on(&mut h, Some(Page::Interface));
    assert!(!settings(&mut h).autobalance_splits);
    let sv = view(&mut h);
    set_query(&mut h, &sv, "autobalance");
    h.click_on("autobalance-splits-toggle");
    assert!(settings(&mut h).autobalance_splits);
    h.click_on("autobalance-splits-toggle");
    assert!(!settings(&mut h).autobalance_splits);
}

/// Hooks that record update checks.
fn record_checks(h: &mut Harness) -> Rc<RefCell<Vec<UpdateChannel>>> {
    let log: Rc<RefCell<Vec<UpdateChannel>>> = Rc::default();
    let l = Rc::clone(&log);
    h.app(move |cx| {
        cx.set_global(SettingsHooks {
            check_updates_now: Rc::new(move |c, _| l.borrow_mut().push(c)),
            ..SettingsHooks::default()
        })
    });
    log
}

#[test]
fn general_auto_check_and_reopen_rows_write_settings() {
    let mut h = Harness::new();
    h.open();
    let checks = record_checks(&mut h);
    open_on(&mut h, Some(Page::General));
    assert!(settings(&mut h).auto_update_check);
    h.click_on("check-for-updates-automatically-toggle");
    assert!(!settings(&mut h).auto_update_check);
    assert!(checks.borrow().is_empty(), "a toggle sends nothing");
    assert!(settings(&mut h).reopen_on_launch);
    h.click_on("reopen-tabs-and-panes-on-launch-toggle");
    assert!(!settings(&mut h).reopen_on_launch);
    h.click_on("updates-btn-0");
    assert_eq!(*checks.borrow(), [UpdateChannel::Stable], "Check now");
    h.click_on("update-channel-seg-1");
    assert_eq!(settings(&mut h).update_channel, UpdateChannel::Preview);
    assert_eq!(
        *checks.borrow(),
        [UpdateChannel::Stable, UpdateChannel::Preview],
        "a channel switch checks it"
    );
}

#[test]
fn keep_awake_row_writes_notify_json() {
    let mut h = Harness::new();
    h.open();
    let root = h.paths().root.clone();
    let glue = Rc::new(RefCell::new(NotifyGlue::new(
        NotifyConfig::default(),
        Some(root.clone()),
        Box::new(NullNotifier),
        Box::new(NullPower),
    )));
    let (g1, g2) = (Rc::clone(&glue), Rc::clone(&glue));
    h.app(move |cx| {
        cx.set_global(SettingsHooks {
            notify_chip: Box::new(move |_| g1.borrow().chip()),
            notify: Rc::new(move |edit, _| g2.borrow_mut().update_config(edit)),
            ..SettingsHooks::default()
        })
    });
    open_on(&mut h, Some(Page::General));
    h.click_on("keep-the-computer-awake-while-agents-run-toggle");
    assert!(!glue.borrow().chip().keep_awake, "applied at once");
    let end = std::time::Instant::now() + Duration::from_secs(10);
    let saved = loop {
        let c = NotifyConfig::load(&root);
        if !c.keep_awake || std::time::Instant::now() > end {
            break c;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(!saved.keep_awake);
    assert!(saved.notifications_enabled && saved.notify_claude && saved.notify_codex);
    h.advance_synced(SAVE_DEBOUNCE * 2);
    assert!(
        !root.join("settings.json").exists(),
        "settings.json untouched"
    );
    // The Notifications page writes through the same hook.
    h.click_on("nav-notifications");
    h.click_on("claude-toggle");
    assert!(!glue.borrow().chip().claude);
}

#[test]
fn general_icon_tile_selects_variant() {
    let mut h = Harness::new();
    h.open();
    open_on(&mut h, Some(Page::General));
    assert_eq!(settings(&mut h).app_icon, AppIcon::Auto);
    for (sel, icon) in [
        ("icon-tile-night", AppIcon::Night),
        ("icon-tile-paper", AppIcon::Paper),
        ("icon-tile-blue-violet", AppIcon::BlueViolet),
        ("icon-tile-terminal", AppIcon::Terminal),
        ("icon-tile-auto", AppIcon::Auto),
    ] {
        h.click_on(sel);
        assert_eq!(settings(&mut h).app_icon, icon, "{sel}");
    }
}

#[test]
fn daemon_row_text() {
    let row = |state, terminals| DaemonRow { state, terminals };
    assert_eq!(row(DaemonState::Running, 3).text(), "Running · 3 terminals");
    assert_eq!(row(DaemonState::Running, 1).text(), "Running · 1 terminal");
    assert_eq!(
        row(DaemonState::InProcess, 3).text(),
        "In-app · 3 terminals"
    );
    assert_eq!(row(DaemonState::Reconnecting, 3).text(), "Reconnecting…");
    // The window reads the shell's row through the hook.
    let mut h = Harness::new();
    h.open();
    let state = Rc::new(Cell::new(DaemonState::InProcess));
    let s = Rc::clone(&state);
    h.app(move |cx| {
        cx.set_global(SettingsHooks {
            daemon_row: Box::new(move |_| DaemonRow {
                state: s.get(),
                terminals: 2,
            }),
            ..SettingsHooks::default()
        })
    });
    open_on(&mut h, None);
    assert!(h.has_element("settings-daemon"));
    let read = |h: &mut Harness| h.app(|cx: &mut App| sw::hooks::daemon_row(cx));
    assert_eq!(read(&mut h).text(), "In-app · 2 terminals");
    state.set(DaemonState::Reconnecting);
    assert_eq!(read(&mut h).text(), "Reconnecting…");
}

/// UX1: the version left the title bar; General shows it.
#[test]
fn general_page_shows_the_version() {
    let mut h = Harness::new();
    h.open();
    let _v = open_on(&mut h, Some(Page::General));
    h.settle();
    assert!(h.has_element("general-version"));
    assert_eq!(
        twenty2nd_gpui::settings_window::pages::general::version_text(),
        format!(
            "22nd v{} (gpui)",
            twenty2nd_core::prefs::update_check::RUNNING
        )
    );
}

// ----- G4: program activity, terminal notifications, Undo Close -----

/// A shell whose notify glue saves `notify.json` under the data root, reached through the
/// shell's own Settings hooks.
fn notify_shell() -> Harness {
    let mut h = Harness::new();
    h.app(|cx| {
        let mut services = twenty2nd_gpui::shell::ShellServices::offline();
        services.notify = Rc::new(|root| {
            NotifyGlue::new(
                NotifyConfig::default(),
                Some(root.to_path_buf()),
                Box::new(NullNotifier),
                Box::new(NullPower),
            )
        });
        cx.set_global(services)
    });
    h.open();
    h
}

/// `notify.json` once `done` holds for it (the writer is its own thread), or as it is after
/// 10 s.
fn saved_notify(root: &std::path::Path, done: impl Fn(&NotifyConfig) -> bool) -> NotifyConfig {
    let end = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let c = NotifyConfig::load(root);
        if done(&c) || std::time::Instant::now() > end {
            return c;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn matrix_grid_writes_notify_json() {
    let mut h = notify_shell();
    let root = h.paths().root.clone();
    open_on(&mut h, Some(Page::Notifications));
    let matrix = |h: &mut Harness| h.core(|c| c.notify.config().matrix);
    let start = matrix(&mut h);
    assert_eq!(start, twenty2nd_notify::config::StateMatrix::default());
    // Every cell has its switch.
    for sel in [
        "working-tab-toggle",
        "working-notify-toggle",
        "working-dock-toggle",
        "working-sound-toggle",
        "blocked-tab-toggle",
        "error-dock-toggle",
        "done-sound-toggle",
        "row-program-activity",
    ] {
        assert!(h.has_element(sel), "{sel}");
    }
    // Blocked: banner off, then sound on. The sound switch stays live with notify off (a
    // sound-only row plays without a banner).
    h.click_on("blocked-notify-toggle");
    assert!(!matrix(&mut h).blocked.notify, "applied at once");
    h.click_on("blocked-sound-toggle");
    h.click_on("working-notify-toggle");
    h.click_on("error-dock-toggle");
    h.click_on("done-tab-toggle");
    let m = matrix(&mut h);
    assert!(!m.blocked.notify && m.blocked.sound && m.blocked.tab && m.blocked.badge);
    assert!(m.working.notify && m.working.tab && !m.working.badge);
    assert!(!m.error.badge && m.error.notify);
    assert!(!m.done.tab && m.done.notify);
    let saved = saved_notify(&root, |c| c.matrix == m);
    assert_eq!(saved.matrix, m, "notify.json");
    // Other keys keep their values.
    assert!(saved.notifications_enabled && saved.keep_awake);
    assert!(
        !root.join("settings.json").exists(),
        "settings.json untouched"
    );
    // Clicking again turns it back.
    h.click_on("blocked-sound-toggle");
    assert!(!matrix(&mut h).blocked.sound);
}

#[test]
fn osc_dropdown_writes_notify_json() {
    use twenty2nd_notify::config::OscNotify;
    let mut h = notify_shell();
    let root = h.paths().root.clone();
    open_on(&mut h, Some(Page::Notifications));
    let osc = |h: &mut Harness| h.core(|c| c.notify.config().osc_notify);
    // The default is All (Rex parity).
    assert_eq!(osc(&mut h), OscNotify::All);
    for (sel, want) in [
        ("terminal-notifications-dd-opt-0", OscNotify::Off),
        ("terminal-notifications-dd-opt-2", OscNotify::All),
        ("terminal-notifications-dd-opt-1", OscNotify::Agents),
        ("terminal-notifications-dd-opt-2", OscNotify::All),
        ("terminal-notifications-dd-opt-1", OscNotify::Agents),
    ] {
        h.click_on("terminal-notifications-dd-trigger");
        h.click_on(sel);
        assert_eq!(osc(&mut h), want, "{sel}");
    }
    // Ends on a value other than the default, so a file that was never written cannot pass.
    assert_eq!(
        saved_notify(&root, |c| c.osc_notify == OscNotify::Agents).osc_notify,
        OscNotify::Agents
    );
}

#[test]
fn undo_close_dropdown_writes_settings() {
    let mut h = Harness::new();
    h.open();
    let v = open_on(&mut h, Some(Page::Interface));
    // The row is the page's last: the search brings it to the top.
    set_query(&mut h, &v, "undo close");
    assert_eq!(settings(&mut h).undo_close_secs, 30);
    assert!(h.core(|c| c.settings_changed_at.is_none()));
    for (sel, want) in [
        ("undo-close-dd-opt-0", 0),
        ("undo-close-dd-opt-1", 10),
        ("undo-close-dd-opt-3", 60),
        ("undo-close-dd-opt-4", 300),
        ("undo-close-dd-opt-2", 30),
        ("undo-close-dd-opt-0", 0),
    ] {
        h.click_on("undo-close-dd-trigger");
        h.click_on(sel);
        assert_eq!(settings(&mut h).undo_close_secs, want, "{sel}");
    }
    assert!(
        h.core(|c| c.settings_changed_at.is_some()),
        "the core saves it after its debounce"
    );
    h.advance_synced(SAVE_DEBOUNCE * 2);
    let end = std::time::Instant::now() + Duration::from_secs(10);
    let root = h.paths().root.clone();
    let saved = loop {
        let s = Settings::load(&root);
        if s.undo_close_secs == 0 || std::time::Instant::now() > end {
            break s;
        }
        std::thread::sleep(Duration::from_millis(10));
        h.advance_synced(Duration::from_millis(1));
    };
    assert_eq!(saved.undo_close_secs, 0, "settings.json");
    // A hand-edited value shows as its own entry, not as "Off".
    h.app(|cx| {
        SettingsStore::global(cx).update(cx, |s, cx| s.update(cx, |st| st.undo_close_secs = 45))
    });
    h.settle();
    h.click_on("undo-close-dd-trigger");
    // Off, 10 s, 30 s, 45 s, 1 min, 5 min.
    assert!(h.has_element("undo-close-dd-opt-5"), "45 s is listed");
    h.click_on("undo-close-dd-opt-2");
    assert_eq!(settings(&mut h).undo_close_secs, 30);
    h.settle();
    h.click_on("undo-close-dd-trigger");
    assert!(
        !h.has_element("undo-close-dd-opt-5"),
        "the hand edit's entry goes with it"
    );
}

#[test]
fn search_finds_program_activity_rows() {
    let mut h = Harness::new();
    h.open();
    let v = open_on(&mut h, Some(Page::Accounts));
    set_query(&mut h, &v, "program activity");
    assert_eq!(page(&mut h, &v), Page::Notifications);
    assert!(hit(&mut h, &v, Page::Notifications));
    assert!(!hit(&mut h, &v, Page::Interface));
    assert!(h.has_element("row-program-activity"));
    assert!(
        h.has_element("blocked-sound-toggle"),
        "the whole grid shows"
    );
    assert!(!h.has_element("row-claude"), "today's card is filtered out");
    assert!(!h.has_element("row-terminal-notifications"));
    assert_eq!(
        h.read_entity(&v, |v| v.drawn().hits),
        5,
        "the header and four state rows"
    );
    // "o" matches the title, three states and two channels: still one hit per row.
    set_query(&mut h, &v, "o");
    h.update_entity(&v, |v, w, cx| v.go(Page::Notifications, w, cx));
    // Today's card ("Notifications", "Codex"), the grid (5), terminal notifications.
    assert_eq!(h.read_entity(&v, |v| v.drawn().hits), 2 + 5 + 1);
    // A state or a channel finds the grid too.
    for q in ["blocked", "sound"] {
        set_query(&mut h, &v, q);
        assert_eq!(page(&mut h, &v), Page::Notifications, "{q}");
        assert!(h.has_element("done-sound-toggle"), "{q}");
    }
    set_query(&mut h, &v, "terminal notif");
    assert!(h.has_element("row-terminal-notifications"));
    assert!(!h.has_element("row-program-activity"));
    set_query(&mut h, &v, "undo");
    assert_eq!(page(&mut h, &v), Page::Interface);
    assert!(h.has_element("row-undo-close"));
    assert!(!h.has_element("row-colour-scheme"));
    // With no search every gpui row is drawn.
    set_query(&mut h, &v, "");
    for p in [Page::Notifications, Page::Interface] {
        h.update_entity(&v, move |v, w, cx| v.go(p, w, cx));
        let recorded = h.read_entity(&v, |v| v.drawn().recorded.clone());
        for label in extra_labels(p) {
            assert!(recorded.contains(label), "{p:?} never draws {label:?}");
        }
    }
}

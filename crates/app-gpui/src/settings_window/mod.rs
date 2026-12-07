//! The Settings window (egui's `settings_window`): one native window, opened with ⌘, or the
//! menu, focused when opened again, closed by ⌘W / its close button / Esc with no search, and
//! closed with the main window. ⌘Q in it goes through the main window's quit guard.
//!
//! Left column ([`nav`]): search, the daemon row, the page list. Right: back / forward, the page
//! title and the page, drawn with [`rows`]. Search filters rows on every page by label (core's
//! `Nav` and each page's labels), and jumps to the first page with a hit.

pub mod hooks;
pub mod nav;
pub mod pages;
pub mod rows;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    actions, div, point, px, size, App, AppContext as _, Bounds, Context, Entity, ExternalPaths,
    FocusHandle, Focusable, Global, InteractiveElement as _, IntoElement, KeyBinding,
    ParentElement as _, Render, ScrollHandle, Styled as _, Subscription, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions,
};
use twenty2nd_core::commands::Platform;
use twenty2nd_design::theme::{resolve_with, set_current, Theme};

use crate::color::hsla;
use crate::fonts::MONO;
use crate::keymap::{OpenSettings, Quit};
use crate::kit::text_field::{FieldEvent, TextField};
use crate::settings_store::SettingsStore;
use crate::stage::appearance_is_dark;

pub use hooks::SettingsHooks;
pub use twenty2nd_core::settings_nav::{DaemonRow, DaemonState, Nav, Page, MIN_SIZE, WINDOW_SIZE};

actions!(
    settings_window,
    [CloseSettings, Dismiss, Back, Forward, FocusSearch]
);

/// The window's key context.
pub const CONTEXT: &str = "SettingsWindow";
/// The window's title.
pub const TITLE: &str = "Settings";
/// The search field's placeholder.
pub const SEARCH_PLACEHOLDER: &str = "Search settings";
/// Shown when the search has no hit (column) or no drawn hit (page).
pub const NO_RESULTS: &str = "No results";

pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("cmd-w", CloseSettings, c),
        KeyBinding::new("escape", Dismiss, c),
        KeyBinding::new("cmd-[", Back, c),
        KeyBinding::new("cmd-]", Forward, c),
        KeyBinding::new("cmd-f", FocusSearch, c),
    ]);
}

/// The open window (if any) and what outlives it: the page history (it reopens on the page
/// it showed; the search is cleared on close) and the data folder.
struct Host {
    handle: Option<WindowHandle<SettingsView>>,
    /// `open_window` is running: a second open waits for it.
    opening: bool,
    nav: Rc<RefCell<Nav>>,
    data_root: PathBuf,
}

impl Global for Host {}

/// The keys, the global `OpenSettings` action and closing with the main window. Saving is
/// the workspace core's (`settings_changed`, its debounce), which the shell drives.
pub fn install(data_root: &Path, cx: &mut App) {
    bind_keys(cx);
    cx.set_global(Host {
        handle: None,
        opening: false,
        // The search also finds the rows only this window draws (`extra_labels`).
        nav: Rc::new(RefCell::new(Nav::with_extra_labels())),
        data_root: data_root.to_owned(),
    });
    if cx.try_global::<SettingsHooks>().is_none() {
        cx.set_global(SettingsHooks::default());
    }
    cx.on_action(|_: &OpenSettings, cx| open(cx, None));
    cx.on_window_closed(|cx, id| {
        let Some(host) = cx.try_global::<Host>() else {
            return;
        };
        let mine = host.handle.filter(|h| h.window_id() == id);
        if mine.is_some() {
            forget(cx);
            return;
        }
        let main = cx
            .try_global::<crate::app::MainWindow>()
            .map(|m| m.0.window_id());
        if main == Some(id) {
            close(cx);
        }
    })
    .detach();
}

/// The window's options: `WINDOW_SIZE` centred, at least `MIN_SIZE`, transparent title bar with
/// the traffic lights at (14, 14) over the left column, no minimise button.
pub fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
            cx,
        ))),
        window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(14.))),
        }),
        is_minimizable: false,
        ..Default::default()
    }
}

/// The open Settings window.
pub fn handle(cx: &App) -> Option<WindowHandle<SettingsView>> {
    let h = cx.try_global::<Host>()?.handle?;
    // A window closed from inside another window's close (the main one) is gone before its
    // own close observer could run.
    cx.windows()
        .iter()
        .any(|w| w.window_id() == h.window_id())
        .then_some(h)
}

/// Open the window, or bring the open one to the front; `Some(page)` shows that page.
pub fn open(cx: &mut App, page: Option<Page>) {
    let Some(host) = cx.try_global::<Host>() else {
        return;
    };
    let (existing, opening, nav, root) = (
        host.handle,
        host.opening,
        Rc::clone(&host.nav),
        host.data_root.clone(),
    );
    if let Some(page) = page {
        nav.borrow_mut().go(page);
    }
    if let Some(h) = existing {
        let shown = h.update(cx, |view, window, cx| {
            view.page_changed(window, cx);
            window.activate_window();
        });
        if shown.is_ok() {
            return;
        }
    }
    if opening {
        return;
    }
    cx.global_mut::<Host>().opening = true;
    let store = SettingsStore::global(cx);
    let task = cx.open_window(window_options(cx), move |window, cx| {
        cx.new(|cx| SettingsView::new(store, nav, root, window, cx))
    });
    cx.spawn(async move |cx| {
        let res = task.await;
        cx.update(|cx| {
            let host = cx.global_mut::<Host>();
            host.opening = false;
            match res {
                Ok(h) => {
                    host.handle = Some(h);
                    h.update(cx, |_, window, _| {
                        window.activate_window();
                        crate::probe::print_window("settings", window);
                    })
                    .ok();
                }
                Err(e) => eprintln!("22nd-gpui: cannot open Settings: {e:#}"),
            }
        });
    })
    .detach();
}

/// Close the window if open.
pub fn close(cx: &mut App) {
    if let Some(h) = handle(cx) {
        h.update(cx, |_, window, _| window.remove_window()).ok();
    }
    forget(cx);
}

/// The window is gone: forget its handle and clear the search (it reopens on its page).
fn forget(cx: &mut App) {
    if cx.has_global::<Host>() {
        let host = cx.global_mut::<Host>();
        host.handle = None;
        host.nav.borrow_mut().set_query("");
        hooks::shown_changed(cx);
    }
}

/// The page the open window shows (`None`: closed).
pub fn shown_page(cx: &App) -> Option<Page> {
    handle(cx)?;
    Some(cx.try_global::<Host>()?.nav.borrow().page())
}

/// Draw the open window again (a hook's state changed: an update check ended).
pub fn refresh(cx: &mut App) {
    if let Some(h) = handle(cx) {
        h.update(cx, |_, _, cx| cx.notify()).ok();
    }
}

/// What the last frame drew (the tests' view of the page).
#[derive(Debug, Default, Clone)]
pub struct Drawn {
    /// Every label the page asked about.
    pub recorded: Vec<&'static str>,
    /// Rows shown.
    pub hits: usize,
    /// "No results" in the left column (no page has a hit).
    pub no_results_column: bool,
    /// "No results" in the page body (the search hit labels the page does not draw now).
    pub no_results_page: bool,
}

pub struct SettingsView {
    store: Entity<SettingsStore>,
    nav: Rc<RefCell<Nav>>,
    search: Entity<TextField>,
    focus: FocusHandle,
    dropdowns: rows::Dropdowns,
    scroll: ScrollHandle,
    data_root: PathBuf,
    system_dark: bool,
    drawn: Drawn,
    /// The page the last frame showed (a change tells the shell: `hooks::shown_changed`).
    shown: Option<Page>,
    /// G9b: the Accounts and Themes pages' state between frames.
    pub(crate) accounts_page: pages::accounts::AccountsPage,
    pub(crate) themes_page: pages::themes::ThemesPage,
    _subs: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(
        store: Entity<SettingsStore>,
        nav: Rc<RefCell<Nav>>,
        data_root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SettingsView {
        let search = cx.new(|cx| TextField::new(cx, SEARCH_PLACEHOLDER));
        search.update(cx, |f, cx| f.set_text(nav.borrow().query(), cx));
        let subs = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |this: &mut Self, window, cx| {
                this.system_dark = appearance_is_dark(window.appearance());
                cx.notify();
            }),
            cx.subscribe_in(
                &search,
                window,
                |this, _, ev: &FieldEvent, window, cx| match ev {
                    FieldEvent::Changed(q) => this.typed(q, window, cx),
                    FieldEvent::Escaped => this.dismiss(&Dismiss, window, cx),
                    _ => {}
                },
            ),
        ];
        // Typing goes to the search field from the start (System Settings does the same).
        let field_focus = search.read(cx).focus_handle();
        window.focus(&field_focus, cx);
        SettingsView {
            store,
            nav,
            search,
            focus: cx.focus_handle(),
            dropdowns: rows::Dropdowns::default(),
            scroll: ScrollHandle::new(),
            data_root,
            system_dark: appearance_is_dark(window.appearance()),
            drawn: Drawn::default(),
            shown: None,
            accounts_page: pages::accounts::AccountsPage::new(cx),
            themes_page: pages::themes::ThemesPage::default(),
            _subs: subs,
        }
    }

    pub fn page(&self) -> Page {
        self.nav.borrow().page()
    }

    /// The search as typed.
    pub fn query(&self) -> String {
        self.nav.borrow().query().to_owned()
    }

    pub fn can_back(&self) -> bool {
        self.nav.borrow().can_back()
    }

    pub fn can_forward(&self) -> bool {
        self.nav.borrow().can_forward()
    }

    /// Each page with whether the search hits it (a page without one is drawn `faint`).
    pub fn hits(&self) -> Vec<(Page, bool)> {
        self.nav.borrow().hits()
    }

    pub fn drawn(&self) -> &Drawn {
        &self.drawn
    }

    pub fn search_field(&self) -> Entity<TextField> {
        self.search.clone()
    }

    /// Search for `q` (what typing in the field does), the field showing it.
    pub fn set_query(&mut self, q: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |f, cx| f.set_text(q, cx));
        self.typed(q, window, cx);
    }

    fn typed(&mut self, q: &str, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.page();
        self.nav.borrow_mut().set_query(q);
        if self.page() != before {
            self.page_changed(window, cx);
        }
        cx.notify();
    }

    /// Show `page` (the list, or `open(Some(page))`).
    pub fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.borrow_mut().go(page);
        self.page_changed(window, cx);
    }

    pub fn back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.borrow_mut().back();
        self.page_changed(window, cx);
    }

    pub fn forward(&mut self, _: &Forward, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.borrow_mut().forward();
        self.page_changed(window, cx);
    }

    /// A new page: open lists close, the page scrolls to its top.
    fn page_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dropdowns.close_all(window, cx);
        self.accounts_page.cancel_confirm();
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn close(&mut self, _: &CloseSettings, window: &mut Window, _: &mut Context<Self>) {
        window.remove_window();
    }

    /// Esc: clear the search, else close the window. An open dropdown list takes its own Esc
    /// first (its `Dropdown` context is deeper).
    pub fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        // An accounts band is the innermost thing (G9b).
        // A band (over the page) first, then the Codex hook question (G9) in the page.
        if self.page() == Page::Accounts
            && (pages::accounts::cancel_band(cx) || self.accounts_page.cancel_confirm())
        {
            cx.notify();
            return;
        }
        if self.nav.borrow().query().is_empty() {
            window.remove_window();
        } else {
            self.set_query("", window, cx);
        }
    }

    fn focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        // An accounts band keeps the keys: the search sits under its scrim.
        if self.page() == Page::Accounts
            && hooks::with_accounts(cx, |p| p.has_dialog()).unwrap_or(false)
        {
            return;
        }
        let f = self.search.read(cx).focus_handle();
        window.focus(&f, cx);
    }

    /// ⌘Q here: through the main window's quit guard, the main window brought forward (its
    /// prompt is drawn there, and would sit hidden behind Settings).
    fn quit(&mut self, _: &Quit, _: &mut Window, cx: &mut Context<Self>) {
        cx.defer(|cx| {
            if let Some(main) = cx.try_global::<crate::app::MainWindow>().map(|m| m.0) {
                main.update(cx, |_, window, _| window.activate_window())
                    .ok();
            }
            crate::app::request_quit(cx);
        });
    }

    /// Point the Accounts page's hook rows at `exe` (none: no hook rows); by default the
    /// `22nd-daemon` beside the app. Tests use a stand-in under their temp dir.
    pub fn set_hook_exe(&mut self, exe: Option<std::path::PathBuf>) {
        self.accounts_page.set_hook_exe(exe);
    }

    /// What the Accounts page drew last (G9b).
    pub fn accounts_drawn(&self) -> &pages::accounts::AccountsDrawn {
        &self.accounts_page.drawn
    }

    /// What the Themes page drew last (G9b).
    pub fn themes_drawn(&self) -> &pages::themes::ThemesDrawn {
        &self.themes_page.drawn
    }

    /// Import the theme file at `path` (the file prompt's pick, or a file dropped on the
    /// window); the Themes page says how it went.
    pub fn import_theme(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.themes_page.import(&self.data_root, path);
        cx.notify();
    }

    /// Ask for one theme file ("Import…"); the pick is imported.
    pub fn pick_theme_file(&mut self, cx: &mut Context<Self>) {
        if self.themes_page.picking {
            return;
        }
        self.themes_page.picking = true;
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let picked = rx.await.ok().and_then(Result::ok).flatten();
            this.update(cx, |v, cx| {
                v.themes_page.picking = false;
                if let Some(path) = picked.as_ref().and_then(|p| p.first()) {
                    v.import_theme(path, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Files dropped on the window: the Themes page imports them.
    fn dropped(&mut self, paths: &ExternalPaths, _: &mut Window, cx: &mut Context<Self>) {
        if self.page() != Page::Themes {
            return;
        }
        for path in paths.paths() {
            self.import_theme(path, cx);
        }
    }

    fn theme(&self, cx: &App) -> &'static Theme {
        let prefs = self.store.read(cx).prefs();
        resolve_with(prefs.scheme, prefs.themes, self.system_dark)
    }
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::probe::count(crate::probe::Site::Settings);
        let page = self.nav.borrow().page();
        if self.shown != Some(page) {
            self.shown = Some(page);
            cx.defer(hooks::shown_changed);
        }
        let theme = self.theme(cx);
        set_current(theme);
        let daemon = hooks::daemon_row(cx);
        let left = self.left_column(theme, daemon, cx);
        let right = self.right_side(theme, window, cx);
        // A closed accounts band hands the keyboard back to the search (G9b).
        if self.accounts_page.focus_left_behind(window, cx) {
            let f = self.search.read(cx).focus_handle();
            window.focus(&f, cx);
        }
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::back))
            .on_action(cx.listener(Self::forward))
            .on_action(cx.listener(Self::focus_search))
            .on_action(cx.listener(Self::quit))
            .on_drop(cx.listener(Self::dropped))
            .size_full()
            .flex()
            .bg(hsla(theme.bg))
            .text_color(hsla(theme.fg))
            .font_family(MONO)
            .child(left)
            .child(right)
    }
}

/// The platform the pages show keys for (app-gpui runs on macOS).
pub fn platform() -> Platform {
    Platform::CURRENT
}

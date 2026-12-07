//! The Settings Accounts page through the Harness (twins of egui's `accounts_screen_tests.rs`):
//! the page over the workspace's `AccountsPanel`, its bands, log in, Use, the quota options.
//! Every test runs on a temp data root, a temp accounts root and a fake `$HOME`, with a fake
//! usage fetcher: no Keychain, no network, no real CLI.

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, WindowHandle};
use support::{sel, Harness};
use twenty2nd_accounts::{AccountId, AccountsHome, Selection, SharedDirs, Tool};
use twenty2nd_core::accounts::panel::AccountsPanel;
use twenty2nd_core::accounts::screen::MCP_NOTE;
use twenty2nd_core::accounts::view::AccountAction;
use twenty2nd_core::fake_backend::Call;
use twenty2nd_gpui::settings_store::SettingsStore;
use twenty2nd_gpui::settings_window::pages::accounts::{selector, AccountsDrawn, BandKind};
use twenty2nd_gpui::settings_window::{self as sw, Page, SettingsView};
use twenty2nd_usage::{
    AccountRef, FetchControl, Fetcher, ServiceConfig, UsageReport, UsageService, UsageTarget,
    Window,
};

/// Claude's system login has a 5h window at 42%; everything else is unknown.
struct FakeFetcher {
    calls: Arc<AtomicUsize>,
}

impl Fetcher for FakeFetcher {
    fn fetch(&self, t: &UsageTarget, _: &FetchControl) -> UsageReport {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if t.tool == Tool::Claude && t.account == AccountRef::System {
            let w = Window {
                label: "5h".into(),
                used_pct: 42,
                resets_at: Some(std::time::SystemTime::now() + Duration::from_secs(7500)),
            };
            UsageReport::ok(t, vec![w])
        } else {
            UsageReport::unknown(t, "network error")
        }
    }
}

fn work() -> AccountId {
    AccountId::parse("work").unwrap()
}

/// The workspace rig with a Claude account `Work` (selected), `~/.claude` present and a fake
/// usage service, the accounts loaded and the first quota report in.
fn rig() -> (
    Harness,
    tempfile::TempDir,
    Arc<AccountsHome>,
    Arc<AtomicUsize>,
) {
    rig_with(&[])
}

/// [`rig`] with more Claude accounts after `Work`.
fn rig_with(
    more: &[&str],
) -> (
    Harness,
    tempfile::TempDir,
    Arc<AccountsHome>,
    Arc<AtomicUsize>,
) {
    let mut h = Harness::new();
    h.open_rig();
    let dir = twenty2nd_core::test_env::tempdir();
    std::fs::create_dir_all(dir.path().join("home/.claude")).unwrap();
    let home = Arc::new(AccountsHome::new(
        dir.path().join("root"),
        SharedDirs::from_home(&dir.path().join("home")),
    ));
    home.install().unwrap();
    home.add(Tool::Claude, "Work", 0).unwrap();
    for label in more {
        home.add(Tool::Claude, label, 0).unwrap();
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let usage = Arc::new(UsageService::start(
        dir.path().join("usage-root"),
        Arc::new(FakeFetcher {
            calls: Arc::clone(&calls),
        }),
        ServiceConfig::default(),
    ));
    let h2 = Arc::clone(&home);
    h.core_mut(move |c| {
        let waker = c.waker.clone();
        let w = waker.clone();
        usage.set_on_update(move || w.wake());
        let mut panel = AccountsPanel::start(waker, h2, Arc::new(|| None));
        panel.set_usage(usage);
        c.set_accounts(panel);
        c.waker.wake();
    });
    h.wait_core("the accounts load and quota comes in", |c| {
        c.accounts
            .states()
            .iter()
            .any(|s| s.installed && !s.accounts.is_empty())
            && c.accounts.busy().is_none()
            && c.accounts.quota_updated().is_some()
    });
    h.settle();
    (h, dir, home, calls)
}

fn settings_handle(h: &mut Harness) -> Option<WindowHandle<SettingsView>> {
    h.app(|cx| sw::handle(cx))
}

fn view(h: &mut Harness) -> Entity<SettingsView> {
    let handle = settings_handle(h).expect("Settings open");
    h.app(|cx| handle.entity(cx).expect("the view"))
}

/// [`rig`] with Settings open on its Accounts page, the Harness aimed at it.
fn screen() -> (
    Harness,
    tempfile::TempDir,
    Arc<AccountsHome>,
    Arc<AtomicUsize>,
    Entity<SettingsView>,
) {
    let (mut h, dir, home, calls) = rig();
    h.app(|cx| sw::open(cx, Some(Page::Accounts)));
    let handle = settings_handle(&mut h).expect("Settings opened");
    h.use_window(handle.into());
    let v = view(&mut h);
    h.settle();
    (h, dir, home, calls, v)
}

fn drawn(h: &mut Harness, v: &Entity<SettingsView>) -> AccountsDrawn {
    h.read_entity(v, |v| v.accounts_drawn().clone())
}

/// Let jobs land and both windows draw until the page shows what `f` wants.
fn wait_drawn(
    h: &mut Harness,
    v: &Entity<SettingsView>,
    what: &str,
    f: impl Fn(&AccountsDrawn) -> bool,
) -> AccountsDrawn {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        h.advance_synced(Duration::from_millis(5));
        let d = drawn(h, v);
        if f(&d) {
            return d;
        }
        assert!(std::time::Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn set_query(h: &mut Harness, v: &Entity<SettingsView>, q: &str) {
    let q = q.to_owned();
    h.update_entity(v, move |v, window, cx| v.set_query(&q, window, cx));
}

fn band(d: &AccountsDrawn) -> Option<BandKind> {
    d.band.as_ref().map(|b| b.kind)
}

/// ⌘, opens Settings on the Accounts page (its first page) beside a workspace that stays
/// drawn; Esc closes it.
#[test]
fn cmd_comma_opens_the_screen_and_esc_returns() {
    let (mut h, _dir, _home, _calls) = rig();
    let main = h.main_handle().unwrap();
    assert!(settings_handle(&mut h).is_none());
    h.keys("cmd-,");
    let handle = settings_handle(&mut h).expect("Settings opened");
    h.use_window(handle.into());
    let v = view(&mut h);
    assert_eq!(h.read_entity(&v, |v| v.page()), Page::Accounts);
    let d = drawn(&mut h, &v);
    assert!(
        d.options.contains(&"Show quota in status bar"),
        "the Accounts page: {d:?}"
    );
    // Settings is its own window: the workspace is still drawn.
    assert!(h.frame().layout.is_some());
    h.keys("escape");
    assert!(settings_handle(&mut h).is_none());
    assert!(h.windows().contains(&main));
}

#[test]
fn manage_in_the_popover_opens_the_screen() {
    let (mut h, _dir, _home, _calls) = rig();
    h.click_on("side-gear");
    let shell = h.shell();
    let popover = h.read_entity(&shell, |s| s.popover().clone());
    assert!(
        h.read_entity(&popover, |p| p.is_open()),
        "the popover opened"
    );
    h.click_on("quota-manage");
    let v = view(&mut h);
    assert_eq!(h.read_entity(&v, |v| v.page()), Page::Accounts);
    assert!(
        !h.read_entity(&popover, |p| p.is_open()),
        "the popover gave way to Settings"
    );
}

#[test]
fn the_screen_lists_installed_tools_and_their_accounts() {
    let (mut h, _dir, _home, _calls, v) = screen();
    let d = drawn(&mut h, &v);
    assert_eq!(d.sections.len(), 1, "codex is not installed: {d:?}");
    let claude = &d.sections[0];
    assert_eq!((claude.tool, claude.title), (Tool::Claude, "Claude"));
    assert_eq!(
        claude.sub.as_deref(),
        Some("quota refreshes every 15 minutes"),
        "today's interval under the Claude title"
    );
    let names: Vec<_> = claude.blocks.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["System (your login)", "Work"]);
    // `Work` was added last, so it is in use; the system login offers Use.
    assert!(!claude.blocks[0].in_use && claude.blocks[1].in_use);
    assert!(claude.blocks[0].actions.contains(&"use"));
    assert!(!claude.blocks[1].actions.contains(&"use"));
    assert!(claude.add, "the Add account row");
    for row in [
        "Show quota in status bar",
        "Quota warning level",
        "Usage quota",
        "Quota",
    ] {
        assert!(d.options.contains(&row), "{row}");
    }
    assert!(h.has_element(sel(selector(Tool::Claude, "work", "remove"))));
    assert!(h.has_element("add-account-btn-0"));
}

#[test]
fn quota_shows_bars_where_known_and_a_dash_where_not() {
    let (mut h, _dir, _home, _calls, v) = screen();
    let d = drawn(&mut h, &v);
    let blocks = &d.sections[0].blocks;
    let system = &blocks[0];
    assert_eq!(system.bars.len(), 1);
    assert_eq!(
        (system.bars[0].label.as_str(), system.bars[0].text.as_str()),
        ("5h", "42%")
    );
    assert!(
        system.bars[0].reset.starts_with("resets in 2h"),
        "{:?}",
        system.bars[0].reset
    );
    assert_eq!(system.reason, None);
    // `Work` is Unknown (network error): a dash, never a number.
    let work = &blocks[1];
    assert!(work.bars.iter().all(|b| b.text == "—" && b.pct.is_none()));
    assert_eq!(work.bars.len(), 2, "5h and week");
    assert!(work
        .reason
        .as_deref()
        .is_some_and(|r| r.contains("network error")));
}

#[test]
fn remove_needs_the_confirm_band() {
    let (mut h, _dir, home, _calls, v) = screen();
    let remove = sel(selector(Tool::Claude, "work", "remove"));
    h.click_on(remove);
    let d = drawn(&mut h, &v);
    let b = d.band.as_ref().expect("the confirm band is up");
    assert_eq!(b.kind, BandKind::Remove);
    assert!(
        b.lines[0].0.starts_with("Removes Work (claude) from 22nd"),
        "{:?}",
        b.lines
    );
    assert!(h.has_element("acct-band"));
    assert_eq!(
        home.accounts(Tool::Claude).unwrap().len(),
        1,
        "not removed yet"
    );
    // Cancel keeps it.
    h.click_on("acct-band-cancel");
    assert_eq!(home.accounts(Tool::Claude).unwrap().len(), 1);
    assert_eq!(band(&drawn(&mut h, &v)), None);
    // Ask again and confirm.
    h.click_on(remove);
    h.click_on("acct-band-confirm");
    h.wait_core("the account is removed", |c| {
        c.accounts.states().iter().all(|s| s.accounts.is_empty())
    });
    assert!(home.accounts(Tool::Claude).unwrap().is_empty());
    assert!(settings_handle(&mut h).is_some(), "Settings stays open");
    wait_drawn(&mut h, &v, "the block goes", |d| {
        d.sections[0].blocks.len() == 1
    });
}

#[test]
fn esc_closes_the_band_before_the_screen() {
    let (mut h, _dir, _home, _calls, v) = screen();
    h.click_on(sel(selector(Tool::Claude, "work", "remove")));
    assert!(h.core(|c| c.accounts.has_dialog()));
    // ⌘F does not reach the search under the band's scrim.
    h.keys("cmd-f");
    h.type_text("x");
    assert_eq!(h.read_entity(&v, |v| v.query()), "");
    h.keys("escape");
    assert!(!h.core(|c| c.accounts.has_dialog()));
    assert_eq!(band(&drawn(&mut h, &v)), None);
    assert!(settings_handle(&mut h).is_some());
    h.keys("escape");
    assert!(settings_handle(&mut h).is_none());
}

/// Leaving the page cancels an open band (`settings_shown`).
#[test]
fn leaving_the_page_cancels_the_band() {
    let (mut h, _dir, _home, _calls, v) = screen();
    h.click_on(sel(selector(Tool::Claude, "work", "remove")));
    assert!(h.core(|c| c.accounts.has_dialog()));
    h.update_entity(&v, |v, w, cx| v.go(Page::General, w, cx));
    h.wait_core("the band is cancelled", |c| !c.accounts.has_dialog());
}

/// The add band: a label typed into its field adds the account (and logs it in).
#[test]
fn add_band_takes_a_label() {
    let (mut h, _dir, home, _calls, v) = screen();
    h.click_on("add-account-btn-0");
    assert_eq!(band(&drawn(&mut h, &v)), Some(BandKind::Add));
    // The field has the keys: an empty label is refused with the reason.
    h.keys("enter");
    let d = drawn(&mut h, &v);
    assert!(d.band.as_ref().unwrap().error.is_some(), "{d:?}");
    h.type_text("Home");
    h.keys("enter");
    h.wait_core("the account is added", |c| {
        c.accounts
            .states()
            .iter()
            .any(|s| s.accounts.iter().any(|a| a.label == "Home"))
    });
    assert_eq!(home.accounts(Tool::Claude).unwrap().len(), 2);
}

#[test]
fn the_switches_call_the_service() {
    let (mut h, _dir, _home, _calls, v) = screen();
    let usage = h.core(|c| Arc::clone(c.accounts.usage_for_test()));
    assert!(usage.settings().enabled && usage.settings().claude_keychain);
    set_query(&mut h, &v, "keychain");
    h.click_on("read-claude-token-from-keychain-toggle");
    assert!(!usage.settings().claude_keychain && usage.settings().enabled);
    set_query(&mut h, &v, "usage quota");
    h.click_on("usage-quota-toggle");
    assert!(!usage.settings().enabled);
}

/// The page's own options live in `settings.json`.
#[test]
fn quota_options_write_the_settings() {
    let (mut h, _dir, _home, _calls, v) = screen();
    let settings = |h: &mut Harness| {
        h.app(|cx| {
            let shared = SettingsStore::global(cx).read(cx).shared();
            let s = shared.lock().unwrap().clone();
            s
        })
    };
    assert!(settings(&mut h).show_quota_in_status_bar);
    set_query(&mut h, &v, "quota");
    h.click_on("show-quota-in-status-bar-toggle");
    assert!(!settings(&mut h).show_quota_in_status_bar);
    assert!(
        h.core(|c| c.settings_changed_at.is_some()),
        "saved after the debounce"
    );
    // The warning level's dropdown: open it, pick 70%.
    h.click_on("quota-warning-level-dd-trigger");
    h.click_on("quota-warning-level-dd-opt-1");
    assert_eq!(settings(&mut h).quota_warning_level, 70);
}

#[test]
fn log_in_on_the_screen_opens_a_login_tab() {
    let (mut h, _dir, _home, _calls, _v) = screen();
    let tabs = |h: &mut Harness| {
        h.core(|c| {
            let sel = c.layout.selected.clone().unwrap();
            let wt = &c.layout.worktrees[&sel];
            (wt.tabs().count(), wt.focused_group().active)
        })
    };
    let (before, _) = tabs(&mut h);
    h.click_on(sel(selector(Tool::Claude, "work", "login")));
    h.wait_core("the login tab", |c| {
        let sel = c.layout.selected.clone().unwrap();
        c.layout.worktrees[&sel].tabs().count() == before + 1
    });
    assert_eq!(
        tabs(&mut h),
        (before + 1, before),
        "the login tab is the active one"
    );
    assert!(settings_handle(&mut h).is_some(), "Settings stays open");
}

/// A login that started brings the main window (its new tab) in front of Settings.
#[test]
fn login_tab_focuses_main_window() {
    let (mut h, _dir, _home, _calls, _v) = screen();
    let settings: gpui::AnyWindowHandle = settings_handle(&mut h).unwrap().into();
    assert_eq!(h.active_window(), Some(settings));
    h.click_on(sel(selector(Tool::Claude, "work", "login")));
    h.wait_core("the login started", |c| c.accounts.problem().is_none());
    h.settle();
    assert_eq!(
        h.active_window(),
        h.main_handle(),
        "the main window is focused"
    );
    assert!(settings_handle(&mut h).is_some());
}

#[test]
fn a_login_that_cannot_start_leaves_the_screen_up_with_the_reason() {
    let (mut h, _dir, _home, _calls, v) = screen();
    // The daemon is not ready.
    h.backend().set_epoch(None);
    h.core_mut(|c| {
        c.epoch_pending = true;
        c.accounts.act(AccountAction::LogIn(Tool::Claude, work()));
        c.waker.wake();
    });
    let d = wait_drawn(&mut h, &v, "the reason", |d| {
        d.notices
            .iter()
            .any(|(l, t)| *l == "Login failed" && t == "waiting for the daemon")
    });
    assert!(settings_handle(&mut h).is_some());
    assert!(d.options.contains(&"Quota"), "the page stays usable");
    h.backend().set_epoch(Some(1));
    // Dismiss clears it.
    h.click_on("login-failed-btn-0");
    assert!(h.core(|c| c.accounts.problem().is_none()));
}

/// The system login is offered with Use; a click makes it the one in use.
#[test]
fn use_button_selects_account() {
    let (mut h, _dir, _home, _calls, v) = screen();
    assert_eq!(
        h.core(|c| c.accounts.selection_of(Tool::Claude)),
        Some(Selection::Account(work()))
    );
    h.click_on(sel(selector(Tool::Claude, "system", "use")));
    h.wait_core("system is selected", |c| {
        c.accounts.selection_of(Tool::Claude) == Some(Selection::System)
    });
    let d = wait_drawn(&mut h, &v, "system in use", |d| {
        d.sections[0].blocks[0].in_use
    });
    assert!(!d.sections[0].blocks[1].in_use);
}

/// Settings is its own window: a band open there leaves the main window's keyboard alone
/// (typing reaches the terminal, ⌘T opens the launcher).
#[test]
fn a_band_in_the_settings_window_leaves_the_main_keyboard_alone() {
    let writes = |h: &Harness| {
        h.backend()
            .calls()
            .into_iter()
            .filter(|c| matches!(c, Call::Write(..)))
            .count()
    };
    let (mut h, _dir, _home, _calls, _v) = screen();
    h.click_on(sel(selector(Tool::Claude, "work", "remove")));
    assert!(h.core(|c| c.accounts.has_dialog()), "the band is open");
    let main = h.main_handle().unwrap();
    h.use_window(main);
    h.settle();
    let before = writes(&h);
    h.type_text("x");
    assert!(writes(&h) > before, "typing reaches the terminal");
    h.keys("cmd-t");
    assert!(h.core(|c| c.launcher.is_some()), "⌘T works");
    assert!(h.core(|c| c.accounts.has_dialog()), "the band stays open");
}

#[test]
fn the_claude_section_carries_the_mcp_note() {
    let (mut h, _dir, _home, _calls, v) = screen();
    let d = drawn(&mut h, &v);
    assert_eq!(d.sections[0].mcp_note, Some(MCP_NOTE));
    assert_eq!(
        MCP_NOTE,
        "MCP servers: add them with the system account; 22nd copies them to every account."
    );
}

/// G11 fix round 1: with four accounts (the panel's statuses are fresh `HashMap`s each turn)
/// an idle Accounts page draws nothing; when the wall clock's minute moves on it draws again
/// and its "resets in …" text has aged.
#[test]
fn an_idle_page_with_several_accounts_draws_only_when_the_minute_moves() {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::SystemTime;
    use twenty2nd_gpui::wall_clock::WallClock;
    let (mut h, _dir, _home, _calls) = rig_with(&["Home", "Side", "Spare"]);
    let base = SystemTime::now();
    let shift = Rc::new(Cell::new(Duration::ZERO));
    let moved = Rc::clone(&shift);
    h.app(move |cx| cx.set_global(WallClock(Rc::new(move || base + moved.get()))));
    h.wait_core("every account has a status", |c| {
        c.accounts
            .states()
            .iter()
            .any(|s| s.tool == Tool::Claude && s.accounts.len() == 4 && s.statuses.len() >= 4)
    });
    h.app(|cx| sw::open(cx, Some(Page::Accounts)));
    let handle = settings_handle(&mut h).expect("Settings opened");
    h.use_window(handle.into());
    let v = view(&mut h);
    h.settle();
    h.settle();
    let reset = |h: &mut Harness| drawn(h, &v).sections[0].blocks[0].bars[0].reset.clone();
    let before = reset(&mut h);
    assert!(before.starts_with("resets in 2h"), "{before:?}");
    let frames = twenty2nd_gpui::probe::renders().settings;
    for _ in 0..100 {
        h.advance_synced(Duration::from_millis(100));
    }
    assert_eq!(
        twenty2nd_gpui::probe::renders().settings,
        frames,
        "an idle page draws nothing, whatever order its maps iterate in"
    );
    // Ten minutes later (the next pump turn sees the new minute).
    shift.set(Duration::from_secs(600));
    for _ in 0..100 {
        h.advance_synced(Duration::from_millis(100));
    }
    assert!(
        twenty2nd_gpui::probe::renders().settings > frames,
        "the minute drew it"
    );
    let after = reset(&mut h);
    assert!(
        after.starts_with("resets in 1h"),
        "{after:?} (was {before:?})"
    );
}

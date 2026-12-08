//! The Settings Accounts page through the Harness (twins of egui's `accounts_screen_tests.rs`):
//! the page over the workspace's `AccountsPanel`, its bands, log in, Use, the quota options.
//! Every test runs on a temp data root, a temp accounts root and a fake `$HOME`, with a fake
//! usage fetcher: no Keychain, no network, no real CLI.

mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, WindowHandle};
use support::{sel, Harness};
use twenty2nd_accounts::hooks::{self, HookStatus};
use twenty2nd_accounts::{AccountId, AccountsHome, Selection, SharedDirs, Tool};
use twenty2nd_core::accounts::panel::AccountsPanel;
use twenty2nd_core::accounts::screen::{ScreenEvent, MCP_NOTE};
use twenty2nd_core::accounts::view::AccountAction;
use twenty2nd_core::fake_backend::Call;
use twenty2nd_gpui::settings_store::SettingsStore;
use twenty2nd_gpui::settings_window::pages::accounts::{
    selector, AccountsDrawn, BandKind, HooksDrawn,
};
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
    rig_tools(more, false)
}

/// [`rig_with`], with `~/.codex` present too when `codex` (Codex is then installed).
fn rig_tools(
    more: &[&str],
    codex: bool,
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
    if codex {
        std::fs::create_dir_all(dir.path().join("home/.codex")).unwrap();
    }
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
    screen_on(rig())
}

/// Settings open on the Accounts page over `rig`.
fn screen_on(
    rig: (
        Harness,
        tempfile::TempDir,
        Arc<AccountsHome>,
        Arc<AtomicUsize>,
    ),
) -> (
    Harness,
    tempfile::TempDir,
    Arc<AccountsHome>,
    Arc<AtomicUsize>,
    Entity<SettingsView>,
) {
    let (mut h, dir, home, calls) = rig;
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
    let shell = h.shell();
    // Owner answer 4: no ⚙ in the sidebar any more; the popover still answers its action.
    assert!(!h.has_element("side-gear"));
    h.update_entity(&shell, |s, window, cx| {
        s.act(
            twenty2nd_gpui::shell::Intent::Sidebar(
                twenty2nd_core::models::sidebar::SidebarAction::OpenSettingsPopover,
            ),
            window,
            cx,
        )
    });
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
    h.keys("cmd-shift-p");
    assert!(h.core(|c| c.launcher.is_some()), "⇧⌘P works");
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

// ----- G9: agent hook status -----

/// `tool`'s "Status hooks" row as last drawn.
fn hooks_of(d: &AccountsDrawn, tool: Tool) -> Option<HooksDrawn> {
    d.sections
        .iter()
        .find(|s| s.tool == tool)
        .and_then(|s| s.hooks.clone())
}

/// A stand-in hook program under the temp dir; the page is told to use it.
fn fake_hook_exe(h: &mut Harness, v: &Entity<SettingsView>, dir: &Path) -> PathBuf {
    let exe = dir.join("app/22nd-daemon");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"daemon").unwrap();
    let e = exe.clone();
    h.update_entity(v, move |v, _, cx| {
        v.set_hook_exe(Some(e));
        cx.notify();
    });
    exe
}

/// Every file under `dir` with its bytes (missing dir: empty).
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push((p.clone(), std::fs::read(&p).unwrap_or_default()));
            }
        }
    }
    out.sort();
    out
}

/// 22nd's hook files written for another hook program show "Outdated" with Repair; Repair
/// rewrites them under the data root (now "Installed") and leaves the fake `$HOME` alone.
#[test]
fn repair_rewrites_outdated_file() {
    let (mut h, dir, home, _calls, v) = screen();
    let fake_home = dir.path().join("home");
    std::fs::write(fake_home.join(".claude/settings.json"), b"{\"mine\":1}").unwrap();
    let before = snapshot(&fake_home);
    hooks::install_hooks(home.layout(), &dir.path().join("old/22nd-daemon")).unwrap();
    let exe = fake_hook_exe(&mut h, &v, dir.path());
    let d = wait_drawn(&mut h, &v, "outdated", |d| {
        hooks_of(d, Tool::Claude).is_some_and(|r| r.status == Some(HookStatus::Outdated))
    });
    let row = hooks_of(&d, Tool::Claude).unwrap();
    assert_eq!((row.text, row.button), ("Outdated", Some("Repair")));
    assert_eq!(row.codex_hook, None, "the opt-in is Codex's");
    assert!(h.has_element("claude-status-hooks-btn-0"));
    h.click_on("claude-status-hooks-btn-0");
    let d = wait_drawn(&mut h, &v, "installed", |d| {
        hooks_of(d, Tool::Claude).is_some_and(|r| r.status == Some(HookStatus::Current))
    });
    let row = hooks_of(&d, Tool::Claude).unwrap();
    assert_eq!((row.text, row.button), ("Installed", None));
    assert_eq!(hooks::hook_status(home.layout(), &exe), HookStatus::Current);
    let text = std::fs::read_to_string(hooks::claude_settings_path(home.layout())).unwrap();
    assert!(text.contains(&*exe.to_string_lossy()), "{text}");
    assert_eq!(
        snapshot(&fake_home),
        before,
        "nothing outside the data root"
    );
    assert!(!fake_home.join(".claude.json").exists());
}

/// Codex's opt-in: switching it on asks first (with the note); Cancel and Esc keep it off,
/// "Turn on" saves `codex_hook`; switching it off needs no confirmation.
#[test]
fn codex_toggle_needs_confirmation() {
    let (mut h, dir, home, _calls, v) = screen_on(rig_tools(&[], true));
    let saved = |h: &mut Harness| h.core(|c| c.settings_changed_at.is_some());
    let codex_hook = |h: &mut Harness| {
        h.app(|cx| {
            let shared = SettingsStore::global(cx).read(cx).shared();
            let on = shared.lock().unwrap().codex_hook;
            on
        })
    };
    fake_hook_exe(&mut h, &v, dir.path());
    let d = wait_drawn(&mut h, &v, "the codex hook row", |d| {
        hooks_of(d, Tool::Codex).is_some()
    });
    let row = hooks_of(&d, Tool::Codex).unwrap();
    assert_eq!((row.text, row.button), ("Missing", Some("Install")));
    assert_eq!(row.codex_hook, Some(false));
    assert!(!row.confirming);
    // Drawing a Missing row only reads: nothing is created under the data root.
    assert!(!home.layout().root.join(hooks::HOOKS_DIR).exists());
    assert!(!saved(&mut h), "nothing saved yet");
    set_query(&mut h, &v, "codex turns");
    h.click_on("send-codex-turns-to-22nd-toggle");
    assert!(!codex_hook(&mut h), "not before the confirmation");
    assert!(!saved(&mut h), "the question saves nothing");
    let d = wait_drawn(&mut h, &v, "asks", |d| {
        hooks_of(d, Tool::Codex).is_some_and(|r| r.confirming)
    });
    assert_eq!(hooks_of(&d, Tool::Codex).unwrap().codex_hook, Some(false));
    assert!(h.has_element("send-codex-turns-to-22nd-btn-0"));
    // Cancel keeps it off.
    h.click_on("send-codex-turns-to-22nd-btn-1");
    assert!(!codex_hook(&mut h));
    assert!(!saved(&mut h), "Cancel saves nothing");
    wait_drawn(&mut h, &v, "asks no more", |d| {
        hooks_of(d, Tool::Codex).is_some_and(|r| !r.confirming)
    });
    // Esc takes the question back before it clears the search or closes Settings.
    h.click_on("send-codex-turns-to-22nd-toggle");
    wait_drawn(&mut h, &v, "asks again", |d| {
        hooks_of(d, Tool::Codex).is_some_and(|r| r.confirming)
    });
    h.keys("escape");
    assert!(!codex_hook(&mut h));
    assert!(!saved(&mut h), "Esc saves nothing");
    assert!(settings_handle(&mut h).is_some());
    assert_eq!(h.read_entity(&v, |v| v.query()), "codex turns");
    wait_drawn(&mut h, &v, "esc took it back", |d| {
        hooks_of(d, Tool::Codex).is_some_and(|r| !r.confirming)
    });
    // Confirm saves it (through the core's settings save).
    h.click_on("send-codex-turns-to-22nd-toggle");
    h.click_on("send-codex-turns-to-22nd-btn-0");
    assert!(codex_hook(&mut h));
    assert!(h.core(|c| c.settings_changed_at.is_some()), "saved");
    let d = wait_drawn(&mut h, &v, "on", |d| {
        hooks_of(d, Tool::Codex).is_some_and(|r| r.codex_hook == Some(true) && !r.confirming)
    });
    assert!(!hooks_of(&d, Tool::Codex).unwrap().confirming);
    // Off at once.
    h.click_on("send-codex-turns-to-22nd-toggle");
    assert!(!codex_hook(&mut h));
}

/// A band opened over the page while the Codex question is up is the innermost thing: Esc
/// closes the band first, then takes the question back; the search and the window stay.
#[test]
fn esc_closes_a_band_before_the_codex_question() {
    let (mut h, dir, home, _calls, v) = screen_on(rig_tools(&[], true));
    fake_hook_exe(&mut h, &v, dir.path());
    wait_drawn(&mut h, &v, "the codex hook row", |d| {
        hooks_of(d, Tool::Codex).is_some()
    });
    set_query(&mut h, &v, "codex turns");
    h.click_on("send-codex-turns-to-22nd-toggle");
    wait_drawn(&mut h, &v, "asks", |d| {
        hooks_of(d, Tool::Codex).is_some_and(|r| r.confirming)
    });
    // The remove band opens over the page (its button is filtered out by the search).
    let work = home.accounts(Tool::Claude).unwrap().remove(0);
    h.core_mut(move |c| {
        c.accounts.screen_event(ScreenEvent::AskRemove(work));
        c.waker.wake();
    });
    assert!(h.core(|c| c.accounts.has_dialog()), "the band is up");
    h.keys("escape");
    assert!(!h.core(|c| c.accounts.has_dialog()), "the band went first");
    let d = wait_drawn(&mut h, &v, "band gone", |d| d.band.is_none());
    assert!(
        hooks_of(&d, Tool::Codex).is_some_and(|r| r.confirming),
        "the question stays"
    );
    h.keys("escape");
    wait_drawn(&mut h, &v, "question gone", |d| {
        hooks_of(d, Tool::Codex).is_some_and(|r| !r.confirming)
    });
    assert!(settings_handle(&mut h).is_some());
    assert_eq!(
        h.read_entity(&v, |v| v.query()),
        "codex turns",
        "the search stays"
    );
}

/// No hook program, Codex opt-in on (saved earlier): the toggle stays so it can be turned
/// off, without a status row; once off, Codex has no hook rows either.
#[test]
fn codex_opt_in_stays_offable_without_a_hook_program() {
    let (mut h, _dir, _home, _calls, v) = screen_on(rig_tools(&[], true));
    h.app(|cx| {
        SettingsStore::global(cx).update(cx, |s, cx| s.update(cx, |st| st.codex_hook = true))
    });
    h.update_entity(&v, |v, _, cx| {
        v.set_hook_exe(None);
        cx.notify();
    });
    let d = wait_drawn(&mut h, &v, "the codex toggle", |d| {
        hooks_of(d, Tool::Codex).is_some()
    });
    let row = hooks_of(&d, Tool::Codex).unwrap();
    assert_eq!((row.status, row.codex_hook), (None, Some(true)));
    assert_eq!(hooks_of(&d, Tool::Claude), None);
    assert!(!h.has_element("codex-status-hooks-btn-0"));
    set_query(&mut h, &v, "codex turns");
    h.click_on("send-codex-turns-to-22nd-toggle");
    let on = h.app(|cx| {
        let shared = SettingsStore::global(cx).read(cx).shared();
        let on = shared.lock().unwrap().codex_hook;
        on
    });
    assert!(!on, "turned off at once");
    wait_drawn(&mut h, &v, "no codex rows", |d| {
        hooks_of(d, Tool::Codex).is_none()
    });
}

/// No hook program (a build without `22nd-daemon` beside it): no hook rows.
#[test]
fn no_hook_program_no_hook_rows() {
    let (mut h, _dir, _home, _calls, v) = screen();
    h.update_entity(&v, |v, _, cx| {
        v.set_hook_exe(None);
        cx.notify();
    });
    h.settle();
    assert_eq!(hooks_of(&drawn(&mut h, &v), Tool::Claude), None);
    assert!(!h.has_element("claude-status-hooks-btn-0"));
}

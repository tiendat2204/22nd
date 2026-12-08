// Included from `workspace_view::tests` (needs its harness). Every test runs on a temp data
// root and a fake `$HOME`, with a fake usage fetcher: no Keychain, no network, no real CLI.
// The Accounts page is the Settings window's (`AccountsPanel::page_ui`), driven through the
// view: headless, egui embeds the Settings viewport in the main pass.

use super::*;
#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(unix)]
use twenty2nd_usage::{
    AccountRef, FetchControl, Fetcher, ServiceConfig, UsageReport, UsageService, UsageTarget,
    Window,
};

/// Claude's system login has a 5h window at `pct` (42 by default); everything else is
/// unknown.
#[cfg(unix)]
struct FakeFetcher {
    calls: Arc<AtomicUsize>,
    pct: u8,
}

#[cfg(unix)]
impl Fetcher for FakeFetcher {
    fn fetch(&self, t: &UsageTarget, _: &FetchControl) -> UsageReport {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if t.tool == Tool::Claude && t.account == AccountRef::System {
            let w = Window {
                label: "5h".into(),
                used_pct: self.pct,
                resets_at: Some(std::time::SystemTime::now() + Duration::from_secs(7500)),
            };
            UsageReport::ok(t, vec![w])
        } else {
            UsageReport::unknown(t, "network error")
        }
    }
}

/// A view with a Claude account `work` (selected), `~/.claude` present and, with `quota`, a
/// fake usage service; the accounts are loaded.
#[cfg(unix)]
fn accounts_harness(
    quota: bool,
) -> (
    Harness,
    tempfile::TempDir,
    Arc<AccountsHome>,
    Arc<AtomicUsize>,
) {
    accounts_harness_with(quota, ServiceConfig::default())
}

/// [`accounts_harness`] with the usage service on `config`.
#[cfg(unix)]
fn accounts_harness_with(
    quota: bool,
    config: ServiceConfig,
) -> (
    Harness,
    tempfile::TempDir,
    Arc<AccountsHome>,
    Arc<AtomicUsize>,
) {
    accounts_harness_at(quota, config, 42)
}

/// [`accounts_harness_with`] where Claude's system login reports `pct`.
#[cfg(unix)]
fn accounts_harness_at(
    quota: bool,
    config: ServiceConfig,
    pct: u8,
) -> (
    Harness,
    tempfile::TempDir,
    Arc<AccountsHome>,
    Arc<AtomicUsize>,
) {
    let (dir, home) = temp_accounts();
    std::fs::create_dir_all(dir.path().join("home/.claude")).unwrap();
    home.install().unwrap();
    home.add(Tool::Claude, "Work", 0).unwrap();
    let mut h = Harness::with_accounts(two_worktrees(), Some(Arc::clone(&home)));
    let calls = Arc::new(AtomicUsize::new(0));
    if quota {
        let usage = Arc::new(UsageService::start(
            dir.path().join("usage-root"),
            Arc::new(FakeFetcher {
                calls: Arc::clone(&calls),
                pct,
            }),
            config,
        ));
        h.view.core.accounts.set_usage(usage);
    }
    h.until(|v| {
        v.core.accounts
            .states()
            .iter()
            .any(|s| s.installed && !s.accounts.is_empty())
    });
    (h, dir, home, calls)
}

/// A view with a Claude account `work`, `~/.claude` present, a fake usage service, Settings
/// open on its Accounts page and frames run until the first quota report is in.
#[cfg(unix)]
fn screen_harness() -> (
    Harness,
    tempfile::TempDir,
    Arc<AccountsHome>,
    Arc<AtomicUsize>,
) {
    let (mut h, dir, home, calls) = accounts_harness(true);
    h.view.settings_window.open(Some(Page::Accounts));
    h.until(|v| v.core.accounts.quota_updated().is_some());
    // The page has drawn once (statuses, the first report).
    h.frame(vec![]);
    (h, dir, home, calls)
}

/// [`screen_harness`] with Settings drawn as the in-window sheet: its panel is the 860×620
/// rect centred in the window, so the page's content rect is known.
#[cfg(unix)]
fn sheet_harness() -> (
    Harness,
    tempfile::TempDir,
    Arc<AccountsHome>,
    Arc<AtomicUsize>,
) {
    let (mut h, dir, home, calls) = accounts_harness(true);
    h.view.settings_window = crate::settings_window::SettingsWindow::with_host(
        crate::settings_window::host::Host::Sheet,
    );
    h.view.settings_window.open(Some(Page::Accounts));
    h.until(|v| v.core.accounts.quota_updated().is_some());
    h.frame(vec![]);
    (h, dir, home, calls)
}

#[cfg(unix)]
/// The sheet's page content (right of the 220 px column, under the 52 px header).
fn sheet_content(h: &Harness) -> Rect {
    let panel = Rect::from_center_size(
        Rect::from_min_size(egui::Pos2::ZERO, h.size).center(),
        egui::vec2(860.0, 620.0),
    );
    Rect::from_min_max(
        egui::pos2(panel.min.x + 220.0, panel.min.y + 52.0),
        panel.max,
    )
}

fn walk_text(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
    match shape {
        egui::Shape::Vec(v) => v.iter().for_each(|s| walk_text(s, out)),
        egui::Shape::Text(t) => {
            let r = t.galley.rect.translate(t.pos.to_vec2());
            out.push((t.galley.job.text.clone(), r));
        }
        _ => {}
    }
}

fn all_text(out: &egui::FullOutput) -> Vec<(String, Rect)> {
    let mut v = Vec::new();
    for c in &out.shapes {
        walk_text(&c.shape, &mut v);
    }
    v
}

/// The last text shape that is `text`, or contains it.
fn find_text(out: &egui::FullOutput, text: &str) -> Option<Rect> {
    all_text(out)
        .into_iter()
        .filter(|(t, _)| t.contains(text))
        .map(|(_, r)| r)
        .next_back()
}

fn has_text(out: &egui::FullOutput, text: &str) -> bool {
    find_text(out, text).is_some()
}

/// A text shape that is exactly `text`.
fn has_exact(out: &egui::FullOutput, text: &str) -> bool {
    all_text(out).iter().any(|(t, _)| t == text)
}

#[cfg(unix)]
/// The text shape exactly `text` (the last one).
fn exact_text(out: &egui::FullOutput, text: &str) -> Option<Rect> {
    all_text(out)
        .into_iter()
        .filter(|(t, _)| t == text)
        .map(|(_, r)| r)
        .next_back()
}

#[cfg(unix)]
fn click_text(h: &mut Harness, text: &str) {
    let out = h.frame(vec![]);
    let r = find_text(&out, text).unwrap_or_else(|| panic!("no text {text:?} on screen"));
    h.click(r.center());
}

#[cfg(unix)]
fn click_exact(h: &mut Harness, text: &str) {
    let out = h.frame(vec![]);
    let r = exact_text(&out, text).unwrap_or_else(|| panic!("no text {text:?} on screen"));
    h.click(r.center());
}

/// Every rect shape, flattened.
fn all_rects(out: &egui::FullOutput) -> Vec<egui::epaint::RectShape> {
    fn walk(s: &egui::Shape, out: &mut Vec<egui::epaint::RectShape>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r) => out.push(r.clone()),
            _ => {}
        }
    }
    let mut v = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, &mut v);
    }
    v
}

#[cfg(unix)]
/// The Settings toggle (34×20) on the row labelled `label`: the first one below its top.
fn toggle_of(out: &egui::FullOutput, label: &str) -> Rect {
    let l = exact_text(out, label).unwrap_or_else(|| panic!("no row {label:?}"));
    let mut toggles: Vec<Rect> = all_rects(out)
        .into_iter()
        .map(|r| r.rect)
        .filter(|r| (r.width() - 34.0).abs() < 0.5 && (r.height() - 20.0).abs() < 0.5)
        .filter(|r| r.center().y > l.min.y)
        .collect();
    toggles.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
    *toggles.first().expect("a toggle on the row")
}

fn esc() -> Event {
    Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

/// ⌘, opens Settings on the Accounts page (its first page) over a workspace that stays
/// drawn; Esc closes it.
#[test]
fn cmd_comma_opens_the_screen_and_esc_returns() {
    let (_dir, home) = temp_accounts();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
    assert!(!h.view.settings_window.is_open());
    h.cmd(egui::Key::Comma, false);
    assert!(h.view.settings_window.is_open());
    assert_eq!(h.view.settings_window.page(), Page::Accounts);
    let out = h.frame(vec![]);
    assert!(
        has_exact(&out, "Show quota in status bar"),
        "the Accounts page"
    );
    // Settings is its own window: the workspace is still drawn.
    assert!(has_text(&out, "WORKTREES"));
    h.frame(vec![esc()]);
    assert!(!h.view.settings_window.is_open());
    assert!(has_text(&h.frame(vec![]), "WORKTREES"));
}

#[test]
fn manage_in_the_popover_opens_the_screen() {
    let (_dir, home) = temp_accounts();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
    open_accounts(&mut h);
    let out = h.frame(vec![]);
    let manage = find_text(&out, "Manage accounts").expect("the manage button");
    h.click(manage.center());
    assert!(h.view.settings_window.is_open());
    assert_eq!(h.view.settings_window.page(), Page::Accounts);
    assert!(
        !h.view.popover.is_open(),
        "the popover gave way to Settings"
    );
}

#[cfg(unix)]
#[test]
fn the_screen_lists_installed_tools_and_their_accounts() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let out = h.frame(vec![]);
    assert!(has_exact(&out, "Claude"), "claude section");
    assert!(
        has_text(&out, "quota refreshes every 15 minutes"),
        "today's interval under the Claude title: {:?}",
        all_text(&out)
    );
    assert!(has_exact(&out, "Work"), "the account block");
    assert!(has_exact(&out, "System (your login)"));
    assert!(has_exact(&out, "Add account"));
    assert!(has_exact(&out, "Add…"), "its button");
    // `~/.codex` does not exist in the fake home and there is no codex account.
    assert!(!has_exact(&out, "Codex"), "codex is not installed");
    for row in [
        "Show quota in status bar",
        "Quota warning level",
        "Usage quota",
        "Quota",
    ] {
        assert!(has_exact(&out, row), "{row}");
    }
    // `work` was added last, so it is in use; the system login offers Use.
    assert!(has_exact(&out, "In use"));
    assert!(has_exact(&out, "Use"));
}

#[cfg(unix)]
#[test]
fn quota_shows_bars_where_known_and_a_dash_where_not() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let out = h.frame(vec![]);
    assert!(has_exact(&out, "5h") && has_exact(&out, "42%"));
    assert!(has_text(&out, "resets in 2h"), "{:?}", all_text(&out));
    // The `work` account is Unknown (network error): a dash, never a number.
    assert!(has_exact(&out, "—"));
    assert!(has_text(&out, "network error"));
}

#[cfg(unix)]
#[test]
fn remove_needs_the_confirm_band() {
    let (mut h, _dir, home, _calls) = screen_harness();
    click_exact(&mut h, "Remove…");
    let out = h.frame(vec![]);
    assert!(
        has_text(&out, "Removes Work (claude) from 22nd"),
        "the confirm band is up"
    );
    assert_eq!(
        home.accounts(Tool::Claude).unwrap().len(),
        1,
        "not removed yet"
    );
    // Cancel keeps it.
    click_text(&mut h, "CANCEL");
    assert_eq!(home.accounts(Tool::Claude).unwrap().len(), 1);
    assert!(!has_text(&h.frame(vec![]), "Removes Work"));
    // Ask again and confirm (the band's REMOVE plate).
    click_exact(&mut h, "Remove…");
    let out = h.frame(vec![]);
    let lowest = all_text(&out)
        .into_iter()
        .filter(|(t, _)| t == "REMOVE")
        .map(|(_, r)| r)
        .max_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .unwrap();
    h.click(lowest.center());
    h.until(|v| v.core.accounts.states().iter().all(|s| s.accounts.is_empty()));
    assert!(home.accounts(Tool::Claude).unwrap().is_empty());
    assert!(h.view.settings_window.is_open(), "Settings stays open");
}

#[cfg(unix)]
#[test]
fn esc_closes_the_band_before_the_screen() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    click_exact(&mut h, "Remove…");
    assert!(h.view.core.accounts.has_dialog());
    h.frame(vec![esc()]);
    assert!(!h.view.core.accounts.has_dialog());
    assert!(h.view.settings_window.is_open());
    h.frame(vec![esc()]);
    assert!(!h.view.settings_window.is_open());
}

/// The bands (add, remove, log out) dock at the bottom of the Settings page, not over the
/// main window's panes.
#[cfg(unix)]
#[test]
fn bands_dock_inside_settings_content() {
    let (mut h, _dir, _home, _calls) = sheet_harness();
    let content = sheet_content(&h);
    click_exact(&mut h, "Remove…");
    let out = h.frame(vec![]);
    let text = find_text(&out, "Removes Work (claude) from 22nd").expect("the band");
    assert!(content.contains_rect(text), "{text:?} in {content:?}");
    let cancel = find_text(&out, "CANCEL").expect("the band's cancel");
    assert!(content.contains_rect(cancel), "{cancel:?} in {content:?}");
    // Docked at the bottom: nearer the content's bottom than its top.
    assert!(cancel.max.y > content.center().y);
    // Leaving the page cancels the band (as closing the screen did).
    h.view.settings_window.close();
    h.frame(vec![]);
    assert!(!h.view.core.accounts.has_dialog());
}

#[cfg(unix)]
#[test]
fn the_switches_call_the_service() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let usage = Arc::clone(h.view.core.accounts.usage_for_test());
    assert!(usage.settings().enabled && usage.settings().claude_keychain);
    // The rows sit below the fold of the 620 pt window: search brings each one up.
    h.view.settings_window.set_query("keychain");
    let out = h.frame(vec![]);
    let keychain = toggle_of(&out, "Read Claude token from Keychain");
    h.click(keychain.center());
    assert!(!usage.settings().claude_keychain && usage.settings().enabled);
    h.view.settings_window.set_query("usage quota");
    let out = h.frame(vec![]);
    let master = toggle_of(&out, "Usage quota");
    h.click(master.center());
    assert!(!usage.settings().enabled);
    h.view.settings_window.set_query("");
    let out = h.frame(vec![]);
    assert!(has_text(&out, "Never stored or sent elsewhere"));
    assert!(has_text(&out, "not Always Allow"));
}

/// The page's own options live in `settings.json`.
#[cfg(unix)]
#[test]
fn quota_options_write_the_settings() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    assert!(lock_settings(&h.view.core.settings).show_quota_in_status_bar);
    let out = h.frame(vec![]);
    let toggle = toggle_of(&out, "Show quota in status bar");
    h.click(toggle.center());
    assert!(!lock_settings(&h.view.core.settings).show_quota_in_status_bar);
    assert!(
        h.view.core.settings_changed_at.is_some(),
        "saved after the debounce"
    );
    // The warning level's dropdown: open it, pick 70%.
    click_exact(&mut h, "80%");
    click_exact(&mut h, "70%");
    assert_eq!(lock_settings(&h.view.core.settings).quota_warning_level, 70);
}

/// Review A6: a stored level the dropdown does not offer (a hand edit: 55, 75) shows as its
/// own entry instead of a blank field; the largest level stored matches the largest offered.
#[test]
fn quota_warning_dropdown_shows_a_stored_level_not_offered() {
    use crate::accounts_screen::{warning_options, WARNING_LEVELS};
    let labels = |v: Vec<(u8, String)>| v.into_iter().map(|(_, s)| s).collect::<Vec<_>>();
    assert_eq!(labels(warning_options(80)), ["60%", "70%", "80%", "90%"]);
    assert_eq!(
        labels(warning_options(55)),
        ["55%", "60%", "70%", "80%", "90%"]
    );
    assert_eq!(
        labels(warning_options(75)),
        ["60%", "70%", "75%", "80%", "90%"]
    );
    let dir = crate::test_env::tempdir();
    std::fs::write(
        crate::settings::Settings::path(dir.path()),
        r#"{"quota_warning_level":300}"#,
    )
    .unwrap();
    let top = crate::settings::Settings::load(dir.path()).quota_warning_level;
    assert_eq!(Some(&top), WARNING_LEVELS.iter().max(), "clamped to the top level offered");
}

#[cfg(unix)]
#[test]
fn quota_refresh_goes_through_the_service() {
    let (mut h, _dir, _home, calls) = screen_harness();
    let before = calls.load(Ordering::SeqCst);
    assert!(before >= 1, "targets were polled");
    // The service spaces fetches (60 s) and ignores an early refresh: no new call.
    click_exact(&mut h, "Refresh");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(calls.load(Ordering::SeqCst), before);
}

#[cfg(unix)]
#[test]
fn log_in_on_the_screen_opens_a_login_tab() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let sel = h.view.core.layout.selected.clone().unwrap();
    let tabs = h.view.core.layout.worktrees[&sel].tabs().count();
    click_exact(&mut h, "Log in");
    h.frame(vec![]);
    let wt = &h.view.core.layout.worktrees[&sel];
    assert_eq!(wt.tabs().count(), tabs + 1);
    assert_eq!(
        wt.focused_group().active,
        tabs,
        "the login tab is the active one"
    );
    // Settings stays open; the main window comes forward (`login_tab_focuses_main_window`).
    assert!(h.view.settings_window.is_open());
    assert!(has_text(&h.frame(vec![]), "WORKTREES"));
}

/// A login that started brings the main window (its new tab) in front of Settings.
#[cfg(unix)]
#[test]
fn login_tab_focuses_main_window() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let out = h.frame(vec![]);
    let at = exact_text(&out, "Log in")
        .expect("the Log in button")
        .center();
    let focus = |out: &egui::FullOutput| {
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::Focus)
    };
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for e in [Event::PointerMoved(at), button(true), button(false)] {
        assert!(!focus(&h.frame(vec![e])), "nothing before the login starts");
    }
    // The next pass starts the login tab.
    assert!(focus(&h.frame(vec![])), "the main window is focused");
    assert!(!focus(&h.frame(vec![])), "once");
    assert!(h.view.settings_window.is_open());
}

#[cfg(unix)]
#[test]
fn a_login_that_cannot_start_leaves_the_screen_up_with_the_reason() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    // Without running a frame (which would clear it): the daemon is not ready.
    h.view.core.epoch_pending = true;
    h.view
        .core
        .accounts
        .act(AccountAction::LogIn(Tool::Claude, account("work")));
    let ctx = h.ctx.clone();
    h.view.poll_accounts(&ctx);
    assert!(h.view.settings_window.is_open());
    h.view.core.epoch_pending = false;
    let out = h.frame(vec![]);
    assert!(has_text(&out, "waiting for the daemon"));
}

/// The system login is offered with Use; a click makes it the one in use.
#[cfg(unix)]
#[test]
fn use_button_selects_account() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    assert_eq!(
        h.view.core.accounts.selection_of(Tool::Claude),
        Some(twenty2nd_accounts::Selection::Account(account("work")))
    );
    click_exact(&mut h, "Use");
    h.until(|v| {
        v.core.accounts.selection_of(Tool::Claude) == Some(twenty2nd_accounts::Selection::System)
    });
    // Now `work` offers Use and the system login is in use.
    let out = h.frame(vec![]);
    assert!(has_exact(&out, "Use") && has_exact(&out, "In use"));
}

/// Spec call 6 on the page: an Unknown report is a grey empty bar and "—"; a window with no
/// `resets_at` has no reset text.
#[test]
fn unknown_report_shows_dash_bar() {
    use crate::accounts_screen::{page, ScreenModel, UsageModel};
    use crate::accounts_view::ToolState;
    use crate::settings_window::rows::Rows;
    use twenty2nd_usage::{AccountRef, UsageEntry, UsageReport, UsageTarget, Window};
    let system = UsageTarget {
        tool: Tool::Claude,
        account: AccountRef::System,
    };
    let work = UsageTarget {
        tool: Tool::Claude,
        account: AccountRef::Account(account("work")),
    };
    let entry = |target: &UsageTarget, report: UsageReport| UsageEntry {
        target: target.clone(),
        latest: Some(report),
        last_ok: None,
    };
    let state = |selection| ToolState {
        tool: Tool::Claude,
        accounts: vec![twenty2nd_accounts::Account {
            id: account("work"),
            tool: Tool::Claude,
            label: "Work".into(),
            created_unix: 0,
        }],
        selection,
        statuses: Default::default(),
        diverged: Default::default(),
        installed: true,
    };
    let draw = |entries: Vec<UsageEntry>| {
        let usage = UsageModel {
            entries,
            enabled: true,
            claude_keychain: true,
        };
        let tools = [state(twenty2nd_accounts::Selection::System)];
        let model = ScreenModel {
            tools: &tools,
            usage: Some(&usage),
            busy: None,
            banner: None,
            problem: None,
            now: std::time::SystemTime::now(),
            options: Default::default(),
        };
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| {
                let mut rows = Rows::new("");
                page(ui, &mut rows, &model);
            },
        );
        out.textures_delta.clear();
        out
    };
    // The system login has a known window without a reset time; `work` failed.
    let known = UsageReport::ok(
        &system,
        vec![Window {
            label: "5h".into(),
            used_pct: 30,
            resets_at: None,
        }],
    );
    let out = draw(vec![
        entry(&system, known),
        entry(&work, UsageReport::unknown(&work, "network error")),
    ]);
    assert!(has_exact(&out, "30%"));
    assert!(
        !has_text(&out, "resets"),
        "no resets_at, no reset text: {:?}",
        all_text(&out)
    );
    assert!(has_exact(&out, "—"), "the unknown report's dash");
    // Bars: radius 3. The known one has a filled part; the unknown ones are only tracks.
    let bars: Vec<_> = all_rects(&out)
        .into_iter()
        .filter(|r| r.corner_radius == egui::CornerRadius::same(crate::quota::BAR_RADIUS))
        .collect();
    let tracks = bars.iter().filter(|r| r.fill == t().surface).count();
    let fills = bars.iter().filter(|r| r.fill != t().surface).count();
    assert_eq!(fills, 1, "only the known window is filled");
    assert!(tracks >= 2, "a grey track for each bar: {tracks}");
}

/// Every label in the Accounts page's search index is drawn in some state (and nothing
/// unlisted is): tools installed or none, each notice, the usage service or none.
#[test]
fn every_accounts_label_is_drawn() {
    use crate::accounts_screen::{page, ScreenModel, UsageModel, LABELS};
    use crate::accounts_view::ToolState;
    use crate::settings_window::rows::Rows;
    let tool = |tool| ToolState {
        tool,
        accounts: Vec::new(),
        selection: twenty2nd_accounts::Selection::System,
        statuses: Default::default(),
        diverged: Default::default(),
        installed: true,
    };
    let usage = UsageModel {
        entries: Vec::new(),
        enabled: true,
        claude_keychain: true,
    };
    let both = [tool(Tool::Claude), tool(Tool::Codex)];
    let mut seen = std::collections::BTreeSet::new();
    let ctx = egui::Context::default();
    for (tools, usage, notices) in [(&both[..], Some(&usage), false), (&[][..], None, true)] {
        let model = ScreenModel {
            tools,
            usage,
            busy: notices.then_some("loading accounts…"),
            banner: None,
            problem: notices.then_some("waiting for the daemon"),
            now: std::time::SystemTime::now(),
            options: Default::default(),
        };
        let banner = ScreenModel {
            banner: Some("accounts unavailable: x"),
            ..model
        };
        for model in [&model, &banner] {
            let mut rows = Rows::new("");
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640.0, 900.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    page(ui, &mut rows, model);
                },
            )
            .textures_delta
            .clear();
            for label in &rows.recorded {
                assert!(LABELS.contains(label), "{label:?} is not in LABELS");
                seen.insert(*label);
            }
        }
    }
    for label in LABELS {
        assert!(seen.contains(label), "{label:?} is never drawn");
    }
}

/// Settings is its own window: a band open there leaves the main window's keyboard alone
/// (typing reaches the terminal, ⌘T opens a tab). The in-window sheet still blocks it.
#[cfg(unix)]
#[test]
fn a_band_in_the_settings_window_leaves_the_main_keyboard_alone() {
    let writes = |h: &Harness| {
        lock(&h.backend.log)
            .iter()
            .filter(|c| matches!(c, Call::Write(..)))
            .count()
    };
    let (mut h, _dir, _home, _calls) = screen_harness();
    h.settle();
    click_exact(&mut h, "Remove…");
    assert!(h.view.core.accounts.has_dialog(), "the band is open");
    let before = writes(&h);
    h.frame(vec![Event::Text("x".into())]);
    assert!(writes(&h) > before, "typing reaches the terminal");
    // ⌘T opens the launcher (and it stays open).
    h.cmd(egui::Key::T, false);
    assert!(h.view.core.launcher.is_some(), "⌘T works");
    assert!(h.view.core.accounts.has_dialog(), "the band stays open");
    // The sheet covers the main window: there the band keeps the keyboard.
    let (mut h, _dir, _home, _calls) = sheet_harness();
    h.settle();
    click_exact(&mut h, "Remove…");
    assert!(h.view.core.accounts.has_dialog());
    let before = writes(&h);
    h.frame(vec![Event::Text("x".into())]);
    assert_eq!(writes(&h), before, "the sheet's band keeps the keys");
}

/// A login failure lights ⚙ until the owner dismisses it on the Accounts page.
#[cfg(unix)]
#[test]
fn a_login_failure_dot_clears_when_dismissed() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    h.view
        .core
        .accounts
        .login_failed("waiting for the daemon".into());
    h.frame(vec![]);
    assert!(h.view.sidebar_model().gear_badge);
    assert!(has_text(&h.frame(vec![]), "waiting for the daemon"));
    click_exact(&mut h, "Dismiss");
    assert!(!h.view.sidebar_model().gear_badge, "the dot clears");
    assert!(!has_text(&h.frame(vec![]), "waiting for the daemon"));
}

/// The ⚙ dot follows the Settings "Quota warning level".
#[cfg(unix)]
#[test]
fn warning_level_moves_the_gear_badge() {
    for (pct, level, dot) in [(79, 80, false), (70, 70, true)] {
        let (mut h, _dir, _home, _calls) = accounts_harness_at(true, ServiceConfig::default(), pct);
        h.view.core.accounts.act(AccountAction::Select(
            Tool::Claude,
            twenty2nd_accounts::Selection::System,
        ));
        h.until(|v| {
            v.core.accounts
                .active_usage()
                .iter()
                .any(|u| u.five_h.as_ref().is_some_and(|b| b.pct == Some(pct)))
        });
        lock_settings(&h.view.core.settings).quota_warning_level = level;
        h.frame(vec![]);
        assert_eq!(h.view.sidebar_model().gear_badge, dot, "{pct}% at {level}%");
    }
}

/// Settings "Show quota in status bar" off: no usage group in the status line.
#[cfg(unix)]
#[test]
fn quota_leaves_the_status_bar_when_the_option_is_off() {
    let (mut h, _dir, _home, _calls) = accounts_harness(true);
    h.view.core.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::System,
    ));
    h.until(|v| {
        v.core.accounts
            .active_usage()
            .iter()
            .any(|u| u.five_h.as_ref().is_some_and(|b| b.pct == Some(42)))
    });
    assert!(
        has_exact(&h.frame(vec![]), "42%"),
        "the status line's group"
    );
    lock_settings(&h.view.core.settings).show_quota_in_status_bar = false;
    h.frame(vec![]);
    assert!(!has_exact(&h.frame(vec![]), "42%"));
}

#[cfg(unix)]
#[test]
fn a_running_pane_keeps_the_account_it_was_launched_with() {
    use crate::session_accounts::Launched;
    let (mut h, _dir, home, _calls) = screen_harness();
    home.add(Tool::Claude, "Other", 0).unwrap();
    h.view.core.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::Account(account("work")),
    ));
    h.until(|v| {
        v.core.accounts.selection_of(Tool::Claude)
            == Some(twenty2nd_accounts::Selection::Account(account("work")))
    });
    let id: SessionId = 42;
    let accounts = &h.view.core.accounts;
    h.view.core.agent_accounts.observe(
        [(id, Some(Tool::Claude))],
        |t| accounts.selection_of(t),
        Instant::now(),
    );
    // The owner now picks the other account in the ⚙ popover.
    let other = home
        .accounts(Tool::Claude)
        .unwrap()
        .into_iter()
        .find(|a| a.label == "Other")
        .unwrap();
    h.view.core.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::Account(other.id.clone()),
    ));
    // No frames here: a sessions poll would not list the fake session 42 and forget it.
    let want = Some(twenty2nd_accounts::Selection::Account(other.id.clone()));
    let deadline = Instant::now() + Duration::from_secs(2);
    while h.view.core.accounts.selection_of(Tool::Claude) != want && Instant::now() < deadline {
        h.view.core.accounts.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(h.view.core.accounts.selection_of(Tool::Claude), want);
    let accounts = &h.view.core.accounts;
    h.view.core.agent_accounts.observe(
        [(id, Some(Tool::Claude))],
        |t| accounts.selection_of(t),
        Instant::now(),
    );
    let (badge, quota_account) = h.view.launched_account(Tool::Claude, id);
    assert_eq!(
        badge,
        Some(Some("Work".to_owned())),
        "still the launch account"
    );
    assert_eq!(quota_account, Some(AccountRef::Account(account("work"))));
    // An agent adopted from before this run: unknown, and no quota for it.
    h.view.core.agent_accounts.adopt([(7, None)]);
    assert_eq!(h.view.core.agent_accounts.get(7), Some(&Launched::Unknown));
    let (badge, quota_account) = h.view.launched_account(Tool::Claude, 7);
    assert_eq!(badge, Some(Some("—".to_owned())));
    assert_eq!(quota_account, None);
}

/// The page draws only the Settings rounded language: card 10, toggle 10, buttons and the
/// dropdown 7, segmented 8 / 6, quota bars 3 (and the chrome's plates 6, search 8, pill 16).
#[cfg(unix)]
#[test]
fn the_screen_passes_the_square_shape_audit() {
    let (mut h, _dir, _home, _calls) = sheet_harness();
    crate::theme::install_fonts(&h.ctx);
    crate::theme::install_style(&h.ctx);
    h.frame(vec![]);
    let out = h.frame(vec![]);
    let content = sheet_content(&h);
    let allowed = [0u8, 3, 6, 7, 8, 10, 16];
    let mut seen = 0;
    for r in all_rects(&out) {
        if !content.contains_rect(r.rect) {
            continue;
        }
        seen += 1;
        let c = r.corner_radius;
        assert!(
            [c.nw, c.ne, c.sw, c.se].iter().all(|v| allowed.contains(v)),
            "radius {c:?} at {:?}",
            r.rect
        );
    }
    assert!(seen > 10, "the page was drawn ({seen} rects)");
}

#[cfg(unix)]
#[test]
fn active_usage_follows_the_pickers_selection() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    // `add` selected the new account; the owner picks the system login again.
    h.view.core.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::System,
    ));
    h.until(|v| {
        v.core.accounts.selection_of(Tool::Claude) == Some(twenty2nd_accounts::Selection::System)
    });
    // Claude's system login (the picker's choice) has a 42% report: that is the bar.
    let usage = h.view.core.accounts.active_usage();
    let claude = usage
        .iter()
        .find(|u| u.tool == Tool::Claude)
        .expect("claude usage");
    assert_eq!(claude.five_h.as_ref().unwrap().pct, Some(42));
}

#[cfg(unix)]
#[test]
fn footer_names_the_active_login_per_provider() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let claude = |v: &WorkspaceView| {
        v.core.accounts
            .footer_accounts()
            .into_iter()
            .find(|(t, _)| *t == Tool::Claude)
            .map(|(_, name)| name)
    };
    // `add` selected the new account: its label is shown.
    let added = claude(&h.view).expect("claude in the footer");
    assert_eq!(added, "Work");
    h.view.core.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::System,
    ));
    h.until(|v| claude(v).as_deref() == Some("system"));
}

#[cfg(unix)]
#[test]
fn the_claude_section_carries_the_mcp_note() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let out = h.frame(vec![]);
    assert!(has_text(
        &out,
        "MCP servers: add them with the system account; 22nd copies them to every account."
    ));
}

// ---- the ⚙ popover ("Accounts & quota") ----

/// The ⚙ button of the sidebar footer in a 1280×800 window.
fn gear_rect() -> Rect {
    gear_rect_in(egui::vec2(1280.0, 800.0))
}

fn gear_rect_in(size: egui::Vec2) -> Rect {
    let window = Rect::from_min_size(egui::Pos2::ZERO, size);
    let side = chrome::frame_layout(window, Platform::Mac, false).sidebar;
    sidebar::footer_buttons(sidebar::side_regions(side).foot).0
}

/// Click ⚙ and check the popover is up.
fn open_accounts(h: &mut Harness) {
    assert!(!h.view.popover.is_open(), "the popover starts closed");
    h.click(gear_rect_in(h.size).center());
    assert!(h.view.popover.is_open(), "⚙ opens the popover");
    // Park the pointer on nothing (no hover, no tooltip).
    h.frame(vec![Event::PointerMoved(egui::pos2(1200.0, 20.0))]);
}

#[test]
fn gear_opens_and_esc_closes_popover() {
    let (_dir, home) = temp_accounts();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
    assert!(!has_text(&h.frame(vec![]), "Accounts & quota"));
    open_accounts(&mut h);
    let out = h.frame(vec![]);
    assert!(has_text(&out, "Accounts & quota"));
    // Phase 3: the Settings window is there, and so is its button.
    assert!(has_text(&out, "Open Settings"));
    let out = h.frame(vec![esc()]);
    assert!(!h.view.popover.is_open());
    assert!(
        !has_text(&h.frame(vec![]), "Accounts & quota"),
        "{:?}",
        out.shapes.len()
    );
}

#[test]
fn outside_click_closes_popover() {
    let (_dir, home) = temp_accounts();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
    // The panel's startup jobs reshape the popover (and can open a band) when they land:
    // let them finish so the title found below is still where the clicks go.
    h.until(|v| v.core.accounts.idle());
    open_accounts(&mut h);
    // A click inside keeps it.
    let out = h.frame(vec![]);
    let title = find_text(&out, "Accounts & quota").expect("the title");
    h.click(title.center());
    assert!(h.view.popover.is_open(), "a click inside keeps the popover");
    // A click on the panes closes it.
    h.click(egui::pos2(800.0, 400.0));
    assert!(!h.view.popover.is_open(), "an outside click closes it");
    // ⚙ again closes it too.
    open_accounts(&mut h);
    h.click(gear_rect().center());
    assert!(!h.view.popover.is_open(), "⚙ toggles it");
}

/// Review focus: with the popover open, a shortcut opens a workspace band. The band takes
/// over (the popover closes) and one Esc closes the band only.
#[test]
fn a_dialog_band_closes_the_popover_and_esc_closes_only_the_band() {
    let (_dir, home) = temp_accounts();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
    open_accounts(&mut h);
    h.command(Command::AddRepo);
    assert!(h.view.core.dialog.is_some(), "the add-repo band is open");
    assert!(!h.view.popover.is_open(), "the band closed the popover");
    assert!(!has_text(&h.frame(vec![]), "Accounts & quota"));
    h.frame(vec![esc()]);
    assert!(h.view.core.dialog.is_none(), "Esc closes the band");
    assert!(!h.view.settings_window.is_open(), "and nothing else");
}

/// Guard for a state normal use rarely reaches (accounts bands open on the Settings Accounts
/// page, and leaving the page cancels them): an accounts band that appears while the popover
/// is open takes over, and Esc closes the band only.
#[cfg(unix)]
#[test]
fn guard_an_accounts_band_closes_the_popover_and_takes_the_esc() {
    let (mut h, _dir, _home, _calls) = accounts_harness(true);
    open_accounts(&mut h);
    h.view.settings_window.open(Some(Page::Accounts));
    h.view.core.accounts.view_mut().start_add(Tool::Claude);
    h.frame(vec![]);
    assert!(h.view.core.accounts.has_dialog());
    assert!(!h.view.popover.is_open(), "the band closed the popover");
    h.frame(vec![esc()]);
    assert!(!h.view.core.accounts.has_dialog(), "Esc closes the band");
    assert!(h.view.settings_window.is_open(), "and nothing else");
}

/// Guard for the same unreachable state: the accounts band still works after it took over
/// from the popover.
#[cfg(unix)]
#[test]
fn guard_an_accounts_band_still_works_after_the_popover() {
    let (mut h, _dir, home, _calls) = accounts_harness(true);
    // The sheet host: headless, an embedded Settings viewport shares the main window's
    // input, and there the terminal (no longer blocked by the band) would take the keys.
    h.view.settings_window = crate::settings_window::SettingsWindow::with_host(
        crate::settings_window::host::Host::Sheet,
    );
    open_accounts(&mut h);
    h.view.settings_window.open(Some(Page::Accounts));
    h.view.core.accounts.view_mut().start_add(Tool::Claude);
    h.frame(vec![]);
    // The band's field has the keyboard.
    h.frame(vec![Event::Text("Side".into())]);
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.until(|v| {
        v.core.accounts
            .states()
            .iter()
            .any(|s| s.accounts.iter().any(|a| a.label == "Side"))
    });
    assert!(home
        .accounts(Tool::Claude)
        .unwrap()
        .iter()
        .any(|a| a.label == "Side"));
}

#[cfg(unix)]
#[test]
fn popover_shows_every_window_of_the_active_account() {
    let (mut h, _dir, _home, _calls) = accounts_harness(true);
    h.view.core.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::System,
    ));
    h.until(|v| {
        v.core.accounts
            .active_usage()
            .iter()
            .any(|u| u.five_h.as_ref().is_some_and(|b| b.pct == Some(42)))
    });
    open_accounts(&mut h);
    let out = h.frame(vec![]);
    assert!(has_text(&out, "Claude"), "the provider section");
    assert!(has_text(&out, "system"), "its active login");
    assert!(
        has_text(&out, "5h") && has_text(&out, "42%"),
        "{:?}",
        all_text(&out)
    );
    assert!(has_text(&out, "resets in 2h"), "{:?}", all_text(&out));
    assert!(has_text(&out, "refreshed"), "the last refresh");
    // Codex is not installed in the fake home: no section.
    assert!(!has_text(&out, "Codex"));
}

#[cfg(unix)]
#[test]
fn popover_shows_a_dash_for_unknown_quota() {
    let (mut h, _dir, _home, _calls) = accounts_harness(true);
    // `Work` is selected; its fetch fails (Unknown): bars with no number.
    h.until(|v| !v.core.accounts.active_usage().is_empty());
    open_accounts(&mut h);
    let out = h.frame(vec![]);
    assert!(has_text(&out, "Work"));
    assert!(has_text(&out, "—"));
    assert!(
        !has_text(&out, "42%"),
        "never a stale number: {:?}",
        all_text(&out)
    );
}

#[cfg(unix)]
#[test]
fn popover_shows_a_grey_dash_when_quota_is_off() {
    // No usage service: no report for the installed provider.
    let (mut h, _dir, _home, _calls) = accounts_harness(false);
    assert!(h.view.core.accounts.active_usage().is_empty());
    open_accounts(&mut h);
    let out = h.frame(vec![]);
    assert!(has_text(&out, "Claude"), "the section is still there");
    assert!(has_text(&out, "—"));
}

#[cfg(unix)]
#[test]
fn popover_picker_switches_the_account() {
    let (mut h, _dir, _home, _calls) = accounts_harness(true);
    open_accounts(&mut h);
    click_text(&mut h, "Work");
    let out = h.frame(vec![]);
    assert!(has_text(&out, "System (your login)"), "the picker opened");
    click_text(&mut h, "System (your login)");
    h.until(|v| {
        v.core.accounts.selection_of(Tool::Claude) == Some(twenty2nd_accounts::Selection::System)
    });
    assert!(h.view.popover.is_open(), "picking keeps the popover open");
}

/// Esc folds an expanded account picker first (the popover stays), the next Esc closes it.
#[cfg(unix)]
#[test]
fn first_esc_folds_the_picker_second_closes_the_popover() {
    let (mut h, _dir, _home, _calls) = accounts_harness(true);
    open_accounts(&mut h);
    click_text(&mut h, "Work");
    assert!(
        h.view.core.accounts.picker_open(Tool::Claude),
        "the picker opened"
    );
    h.frame(vec![esc()]);
    assert!(
        !h.view.core.accounts.picker_open(Tool::Claude),
        "Esc folds the picker"
    );
    assert!(h.view.popover.is_open(), "the popover stays");
    assert!(has_text(&h.frame(vec![]), "Accounts & quota"));
    h.frame(vec![esc()]);
    assert!(!h.view.popover.is_open(), "the next Esc closes the popover");
}

#[cfg(unix)]
#[test]
fn popover_refresh_goes_through_the_service() {
    // No floor between fetches, so the refresh fetches again at once.
    let config = ServiceConfig {
        min_spacing: Duration::ZERO,
        ..ServiceConfig::default()
    };
    let (mut h, _dir, _home, calls) = accounts_harness_with(true, config);
    h.until(|_| calls.load(Ordering::SeqCst) >= 1);
    open_accounts(&mut h);
    let out = h.frame(vec![]);
    let r = find_text(&out, &twenty2nd_ui::icons::Icon::RefreshCw.to_string())
        .expect("the refresh button");
    let before = calls.load(Ordering::SeqCst);
    h.click(r.center());
    assert!(h.view.popover.is_open());
    // The service fetches again.
    h.until(|_| calls.load(Ordering::SeqCst) > before);
}

#[test]
fn popover_keeps_keys_from_the_terminal_and_idles() {
    let (_dir, home) = temp_accounts();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
    h.until(|v| v.core.accounts.idle());
    open_accounts(&mut h);
    let writes = |h: &Harness| {
        lock(&h.backend.log)
            .iter()
            .filter(|c| matches!(c, Call::Write(..)))
            .count()
    };
    let before = writes(&h);
    h.frame(vec![Event::Text("x".into())]);
    assert_eq!(
        writes(&h),
        before,
        "the open popover keeps typing from the terminal"
    );
    // Idle and open: no continuous repaint.
    h.frame(vec![]);
    let out = h.frame(vec![]);
    let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    // (The agent poll still runs once a second; that is the floor.)
    let now = Instant::now();
    assert!(
        delay >= Duration::from_millis(500),
        "repaint after {delay:?} (layout save pending for {:?}, settings save for {:?})",
        h.view.core.changed_at.map(|t| now - t),
        h.view.core.settings_changed_at.map(|t| now - t),
    );
    h.frame(vec![esc()]);
    assert!(!h.view.popover.is_open());
    // Closed: the terminal has the keyboard again.
    h.frame(vec![Event::Text("y".into())]);
    assert!(
        writes(&h) > before,
        "typing reaches the terminal once it is closed"
    );
}

/// A picture of the open popover (picker open, a 42% window and an unknown one) for review.
/// Run with `TWENTY2ND_SCREENS=<dir> cargo test -p twenty2nd popover_screen -- --ignored`.
#[cfg(unix)]
#[test]
#[ignore = "writes a PNG; run by hand"]
fn popover_screen() {
    let Some(dir) = std::env::var_os("TWENTY2ND_SCREENS").map(std::path::PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    let (mut h, _dir, _home, _calls) = accounts_harness(true);
    h.view.core.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::System,
    ));
    h.until(|v| {
        v.core.accounts
            .active_usage()
            .iter()
            .any(|u| u.five_h.as_ref().is_some_and(|b| b.pct == Some(42)))
    });
    open_accounts(&mut h);
    h.view.core.accounts.toggle_picker(Tool::Claude);
    crate::theme::install_fonts(&h.ctx);
    crate::theme::install_style(&h.ctx);
    h.ctx.set_pixels_per_point(2.0);
    let mut tex = crate::raster::Textures::default();
    let mut last = None;
    for _ in 0..4 {
        h.time += 0.1;
        let input = egui::RawInput {
            time: Some(h.time),
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let view = &mut h.view;
        let mut out = h.ctx.run_ui(input, |ui| view.ui(ui));
        tex.apply(&out.textures_delta);
        out.textures_delta.clear();
        last = Some(out);
    }
    let out = last.unwrap();
    let ppp = out.pixels_per_point;
    let size = h.ctx.content_rect().size();
    let prims = h.ctx.tessellate(out.shapes, ppp);
    let px = ((size.x * ppp) as usize, (size.y * ppp) as usize);
    let img = crate::raster::render(&prims, &tex, ppp, px, t().bg);
    crate::raster::save_png(&dir.join("popover.png"), &img, px).unwrap();
}

/// Many accounts in a small window: the popover stays on screen (its sections scroll) and
/// the last account is reachable.
#[cfg(unix)]
#[test]
fn a_long_picker_scrolls_inside_a_capped_popover() {
    let (dir, home) = temp_accounts();
    std::fs::create_dir_all(dir.path().join("home/.claude")).unwrap();
    home.install().unwrap();
    for i in 1..=16 {
        home.add(Tool::Claude, &format!("Team{i:02}"), 0).unwrap();
    }
    let mut h = Harness::with_accounts(two_worktrees(), Some(Arc::clone(&home)));
    h.size = egui::vec2(800.0, 500.0);
    h.until(|v| v.core.accounts.states().iter().any(|s| s.accounts.len() == 16));
    open_accounts(&mut h);
    h.view.core.accounts.toggle_picker(Tool::Claude);
    let out = h.frame(vec![]);
    let pop = h.view.popover.rect().expect("the popover's rect");
    assert!(pop.min.y >= 0.0 && pop.max.y <= 500.0, "on screen: {pop:?}");
    let inside = |out: &egui::FullOutput, text: &str| {
        find_text(out, text).is_some_and(|r| pop.contains_rect(r))
    };
    assert!(inside(&out, "Accounts & quota"), "the header stays visible");
    assert!(inside(&out, "Manage accounts"), "the buttons stay visible");
    assert!(
        !inside(&out, "Team16"),
        "the last row starts below the fold"
    );
    let over = egui::pos2(pop.center().x, pop.center().y);
    h.frame(vec![Event::PointerMoved(over)]);
    for _ in 0..20 {
        h.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }]);
    }
    let mut out = h.frame(vec![]);
    for _ in 0..20 {
        out = h.frame(vec![]);
    }
    let r = find_text(&out, "Team16").expect("the last row");
    assert!(pop.contains_rect(r), "scrolled into view: {r:?} in {pop:?}");
    assert!(inside(&out, "Manage accounts"));
}

/// The approved radii outside the sidebar: the quota bars (status line and popover) and the
/// popover's card and shadow pass the audit; nothing else rounded does.
#[cfg(unix)]
#[test]
fn quota_bars_and_the_open_popover_pass_the_shape_audit() {
    let (mut h, _dir, _home, _calls) = accounts_harness(true);
    h.view.core.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::System,
    ));
    h.until(|v| {
        v.core.accounts
            .active_usage()
            .iter()
            .any(|u| u.five_h.as_ref().is_some_and(|b| b.pct == Some(42)))
    });
    open_accounts(&mut h);
    let size = egui::vec2(1440.0, 900.0);
    for ppp in [1.0, 2.0] {
        let out = super::visual_check::shot(&mut h, size, ppp);
        let popover = h.view.popover.rect().expect("the popover is open");
        let status = crate::chrome::frame_layout(
            Rect::from_min_size(egui::Pos2::ZERO, size),
            h.view.platform,
            false,
        )
        .status;
        let bars = |area: Rect| {
            let mut n = 0;
            let mut walk = |s: &egui::Shape| {
                if let egui::Shape::Rect(r) = s {
                    if r.corner_radius == egui::CornerRadius::same(3) && area.contains_rect(r.rect)
                    {
                        n += 1;
                    }
                }
            };
            fn each(s: &egui::Shape, f: &mut dyn FnMut(&egui::Shape)) {
                if let egui::Shape::Vec(v) = s {
                    v.iter().for_each(|s| each(s, f));
                } else {
                    f(s);
                }
            }
            for c in &out.shapes {
                each(&c.shape, &mut walk);
            }
            n
        };
        assert!(bars(status) > 0, "status-line bars at {ppp}");
        assert!(bars(popover) > 0, "popover bars at {ppp}");
        crate::sidebar::assert_frame_shapes(
            &out.shapes,
            h.view.platform,
            h.view.sidebar_hidden(),
            Some(popover),
        );
    }
}

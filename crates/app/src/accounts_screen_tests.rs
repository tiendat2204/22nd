// Included from `workspace_view::tests` (needs its harness). Every test runs on a temp data
// root and a fake `$HOME`, with a fake usage fetcher: no Keychain, no network, no real CLI.

use super::*;
#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(unix)]
use twenty2nd_usage::{
    AccountRef, FetchControl, Fetcher, ServiceConfig, UsageReport, UsageService, UsageTarget,
    Window,
};

/// Claude's system login has a 5h window at 42%; everything else is unknown.
#[cfg(unix)]
struct FakeFetcher {
    calls: Arc<AtomicUsize>,
}

#[cfg(unix)]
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

/// A view with a Claude account `work` (selected), `~/.claude` present and, with `quota`, a
/// fake usage service; the accounts are loaded.
#[cfg(unix)]
fn accounts_harness(
    quota: bool,
) -> (Harness, tempfile::TempDir, Arc<AccountsHome>, Arc<AtomicUsize>) {
    accounts_harness_with(quota, ServiceConfig::default())
}

/// [`accounts_harness`] with the usage service on `config`.
#[cfg(unix)]
fn accounts_harness_with(
    quota: bool,
    config: ServiceConfig,
) -> (Harness, tempfile::TempDir, Arc<AccountsHome>, Arc<AtomicUsize>) {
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
            }),
            config,
        ));
        h.view.accounts.set_usage(usage);
    }
    h.until(|v| {
        v.accounts
            .states()
            .iter()
            .any(|s| s.installed && !s.accounts.is_empty())
    });
    (h, dir, home, calls)
}

/// A view with a Claude account `work`, `~/.claude` present, a fake usage service, the
/// screen open and frames run until the first quota report is in.
#[cfg(unix)]
fn screen_harness() -> (Harness, tempfile::TempDir, Arc<AccountsHome>, Arc<AtomicUsize>) {
    let (mut h, dir, home, calls) = accounts_harness(true);
    h.view.accounts.open_screen();
    h.until(|v| v.accounts.quota_updated().is_some());
    (h, dir, home, calls)
}

// The tests marked `ignore` below drive the full-window screen, which phase 3 task 3 took
// out of the view; task 7 draws its content on the Settings Accounts page and ports them.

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

#[cfg(unix)]
fn click_text(h: &mut Harness, text: &str) {
    let out = h.frame(vec![]);
    let r = find_text(&out, text).unwrap_or_else(|| panic!("no text {text:?} on screen"));
    h.click(r.center());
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

#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn cmd_comma_opens_the_screen_and_esc_returns() {
    let (_dir, home) = temp_accounts();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
    assert!(!h.view.accounts.screen_open());
    h.cmd(egui::Key::Comma, false);
    assert!(h.view.accounts.screen_open());
    let out = h.frame(vec![]);
    assert!(has_text(&out, "ACCOUNTS"));
    // The workspace is not drawn behind it.
    assert!(!has_text(&out, "WORKTREES"));
    // The very frame that handles Esc already shows the workspace (no blank frame).
    let out = h.frame(vec![esc()]);
    assert!(!h.view.accounts.screen_open());
    assert!(has_text(&out, "WORKTREES"));
}

#[cfg(unix)]
#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn the_back_button_returns() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    click_text(&mut h, "BACK");
    assert!(!h.view.accounts.screen_open());
}

#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn manage_in_the_popover_opens_the_screen() {
    let (_dir, home) = temp_accounts();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
    open_accounts(&mut h);
    let out = h.frame(vec![]);
    let manage = find_text(&out, "Manage accounts").expect("the manage button");
    h.click(manage.center());
    assert!(h.view.accounts.screen_open());
    assert!(!h.view.popover.is_open(), "the popover gave way to the screen");
}

#[cfg(unix)]
#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn the_screen_lists_installed_tools_and_their_accounts() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let out = h.frame(vec![]);
    assert!(has_text(&out, "CLAUDE"), "claude section");
    assert!(has_text(&out, "Work"), "the account row");
    assert!(has_text(&out, "System (your login)"));
    assert!(has_text(&out, "ADD ACCOUNT"));
    // `~/.codex` does not exist in the fake home and there is no codex account.
    assert!(!has_text(&out, "CODEX"), "codex is not installed");
    assert!(has_text(&out, "USAGE QUOTA"));
}

#[cfg(unix)]
#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn quota_shows_bars_where_known_and_a_dash_where_not() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let out = h.frame(vec![]);
    assert!(has_text(&out, "5h") && has_text(&out, "42%"));
    assert!(has_text(&out, "resets in 2h"), "{:?}", all_text(&out));
    // The `work` account is Unknown (network error): a dash, never a number.
    assert!(has_text(&out, "—"));
    assert!(has_text(&out, "network error"));
}

#[cfg(unix)]
#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn remove_needs_the_confirm_band() {
    let (mut h, _dir, home, _calls) = screen_harness();
    click_text(&mut h, "REMOVE");
    let out = h.frame(vec![]);
    assert!(
        has_text(&out, "Removes Work (claude) from 22nd"),
        "the confirm band is up"
    );
    assert_eq!(home.accounts(Tool::Claude).unwrap().len(), 1, "not removed yet");
    // Cancel keeps it.
    click_text(&mut h, "CANCEL");
    assert_eq!(home.accounts(Tool::Claude).unwrap().len(), 1);
    assert!(!has_text(&h.frame(vec![]), "Removes Work"));
    // Ask again and confirm (the band's REMOVE plate is the lowest one on screen).
    click_text(&mut h, "REMOVE");
    let out = h.frame(vec![]);
    let lowest = all_text(&out)
        .into_iter()
        .filter(|(t, _)| t == "REMOVE")
        .map(|(_, r)| r)
        .max_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .unwrap();
    h.click(lowest.center());
    h.until(|v| v.accounts.states().iter().all(|s| s.accounts.is_empty()));
    assert!(home.accounts(Tool::Claude).unwrap().is_empty());
}

#[cfg(unix)]
#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn esc_closes_the_band_before_the_screen() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    click_text(&mut h, "REMOVE");
    assert!(h.view.accounts.has_dialog());
    h.frame(vec![esc()]);
    assert!(!h.view.accounts.has_dialog());
    assert!(h.view.accounts.screen_open());
    h.frame(vec![esc()]);
    assert!(!h.view.accounts.screen_open());
}

#[cfg(unix)]
#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn the_switches_call_the_service() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let usage = Arc::clone(h.view.accounts.usage_for_test());
    assert!(usage.settings().enabled && usage.settings().claude_keychain);
    // Rows: master switch first, then the Keychain switch (both labelled ON).
    let out = h.frame(vec![]);
    let mut ons: Vec<Rect> = all_text(&out)
        .into_iter()
        .filter(|(t, _)| t == "ON")
        .map(|(_, r)| r)
        .collect();
    ons.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
    assert_eq!(ons.len(), 2, "two switches");
    h.click(ons[1].center());
    assert!(!usage.settings().claude_keychain && usage.settings().enabled);
    h.click(ons[0].center());
    assert!(!usage.settings().enabled);
    let out = h.frame(vec![]);
    assert!(has_text(&out, "Never stored or sent elsewhere"));
    assert!(has_text(&out, "not Always Allow"));
}

#[cfg(unix)]
#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn quota_refresh_goes_through_the_service() {
    let (mut h, _dir, _home, calls) = screen_harness();
    let before = calls.load(Ordering::SeqCst);
    assert!(before >= 1, "targets were polled");
    // The service spaces fetches (60 s) and ignores an early refresh: no new call.
    click_text(&mut h, "REFRESH");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(calls.load(Ordering::SeqCst), before);
}

#[cfg(unix)]
#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn log_in_on_the_screen_opens_a_login_tab() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let sel = h.view.layout.selected.clone().unwrap();
    let tabs = h.view.layout.worktrees[&sel].tabs().count();
    click_text(&mut h, "LOG IN");
    h.frame(vec![]);
    let wt = &h.view.layout.worktrees[&sel];
    assert_eq!(wt.tabs().count(), tabs + 1);
    assert_eq!(wt.focused_group().active, tabs, "the login tab is the active one");
    // The screen gave way to the terminal so the login prompts are visible.
    assert!(!h.view.accounts.screen_open());
    assert!(has_text(&h.frame(vec![]), "WORKTREES"));
}

#[cfg(unix)]
#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn a_login_that_cannot_start_leaves_the_screen_up_with_the_reason() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    // Without running a frame (which would clear it): the daemon is not ready.
    h.view.epoch_pending = true;
    h.view
        .accounts
        .act(AccountAction::LogIn(Tool::Claude, account("work")));
    h.view.poll_accounts();
    assert!(h.view.accounts.screen_open());
    h.view.epoch_pending = false;
    let out = h.frame(vec![]);
    assert!(has_text(&out, "waiting for the daemon"));
}

#[cfg(unix)]
#[test]
fn a_running_pane_keeps_the_account_it_was_launched_with() {
    use crate::session_accounts::Launched;
    let (mut h, _dir, home, _calls) = screen_harness();
    home.add(Tool::Claude, "Other", 0).unwrap();
    h.view.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::Account(account("work")),
    ));
    h.until(|v| v.accounts.selection_of(Tool::Claude) == Some(twenty2nd_accounts::Selection::Account(account("work"))));
    let id: SessionId = 42;
    let accounts = &h.view.accounts;
    h.view
        .agent_accounts
        .observe(
            [(id, Some(Tool::Claude))],
            |t| accounts.selection_of(t),
            Instant::now(),
        );
    // The owner now picks the other account in the ⚙ popover.
    let other = home.accounts(Tool::Claude).unwrap().into_iter().find(|a| a.label == "Other").unwrap();
    h.view.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::Account(other.id.clone()),
    ));
    // No frames here: a sessions poll would not list the fake session 42 and forget it.
    let want = Some(twenty2nd_accounts::Selection::Account(other.id.clone()));
    let deadline = Instant::now() + Duration::from_secs(2);
    while h.view.accounts.selection_of(Tool::Claude) != want && Instant::now() < deadline {
        h.view.accounts.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(h.view.accounts.selection_of(Tool::Claude), want);
    let accounts = &h.view.accounts;
    h.view
        .agent_accounts
        .observe(
            [(id, Some(Tool::Claude))],
            |t| accounts.selection_of(t),
            Instant::now(),
        );
    let (badge, quota_account) = h.view.launched_account(Tool::Claude, id);
    assert_eq!(badge, Some(Some("Work".to_owned())), "still the launch account");
    assert_eq!(quota_account, Some(AccountRef::Account(account("work"))));
    // An agent adopted from before this run: unknown, and no quota for it.
    h.view.agent_accounts.adopt([(7, None)]);
    assert_eq!(h.view.agent_accounts.get(7), Some(&Launched::Unknown));
    let (badge, quota_account) = h.view.launched_account(Tool::Claude, 7);
    assert_eq!(badge, Some(Some("—".to_owned())));
    assert_eq!(quota_account, None);
}

#[cfg(unix)]
#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
fn the_screen_passes_the_square_shape_audit() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    crate::theme::install_fonts(&h.ctx);
    crate::theme::install_style(&h.ctx);
    h.frame(vec![]);
    let out = h.frame(vec![]);
    twenty2nd_ui::audit::assert_portfolio_shapes(&out.shapes);
}

#[cfg(unix)]
#[test]
fn active_usage_follows_the_pickers_selection() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    // `add` selected the new account; the owner picks the system login again.
    h.view.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::System,
    ));
    h.until(|v| v.accounts.selection_of(Tool::Claude) == Some(twenty2nd_accounts::Selection::System));
    // Claude's system login (the picker's choice) has a 42% report: that is the bar.
    let usage = h.view.accounts.active_usage();
    let claude = usage.iter().find(|u| u.tool == Tool::Claude).expect("claude usage");
    assert_eq!(claude.five_h.as_ref().unwrap().pct, Some(42));
}

#[cfg(unix)]
#[test]
fn footer_names_the_active_login_per_provider() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let claude = |v: &WorkspaceView| {
        v.accounts
            .footer_accounts()
            .into_iter()
            .find(|(t, _)| *t == Tool::Claude)
            .map(|(_, name)| name)
    };
    // `add` selected the new account: its label is shown.
    let added = claude(&h.view).expect("claude in the footer");
    assert_eq!(added, "Work");
    h.view.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::System,
    ));
    h.until(|v| claude(v).as_deref() == Some("system"));
}

#[cfg(unix)]
#[test]
#[ignore = "the screen left the view; phase 3 task 7 ports this to the Accounts page"]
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
    assert!(!has_text(&h.frame(vec![]), "Accounts & quota"), "{:?}", out.shapes.len());
}

#[test]
fn outside_click_closes_popover() {
    let (_dir, home) = temp_accounts();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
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
    assert!(h.view.dialog.is_some(), "the add-repo band is open");
    assert!(!h.view.popover.is_open(), "the band closed the popover");
    assert!(!has_text(&h.frame(vec![]), "Accounts & quota"));
    h.frame(vec![esc()]);
    assert!(h.view.dialog.is_none(), "Esc closes the band");
    assert!(!h.view.accounts.screen_open(), "and nothing else");
}

/// Guard for a state normal use never reaches (accounts bands only open on the Accounts
/// screen and `close_screen` cancels them): an accounts band that appears while the
/// popover is open takes over, and Esc closes the band only.
#[cfg(unix)]
#[test]
fn guard_an_accounts_band_closes_the_popover_and_takes_the_esc() {
    let (mut h, _dir, _home, _calls) = accounts_harness(true);
    open_accounts(&mut h);
    h.view.accounts.view_mut().start_add(Tool::Claude);
    h.frame(vec![]);
    assert!(h.view.accounts.has_dialog());
    assert!(!h.view.popover.is_open(), "the band closed the popover");
    h.frame(vec![esc()]);
    assert!(!h.view.accounts.has_dialog(), "Esc closes the band");
}

/// Guard for the same unreachable state: the accounts band still works after it took over
/// from the popover.
#[cfg(unix)]
#[test]
fn guard_an_accounts_band_still_works_after_the_popover() {
    let (mut h, _dir, home, _calls) = accounts_harness(true);
    open_accounts(&mut h);
    h.view.accounts.view_mut().start_add(Tool::Claude);
    h.frame(vec![]);
    // The band's field has the keyboard.
    h.frame(vec![Event::Text("Side".into())]);
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.until(|v| {
        v.accounts
            .states()
            .iter()
            .any(|s| s.accounts.iter().any(|a| a.label == "Side"))
    });
    assert!(home.accounts(Tool::Claude).unwrap().iter().any(|a| a.label == "Side"));
}

#[cfg(unix)]
#[test]
fn popover_shows_every_window_of_the_active_account() {
    let (mut h, _dir, _home, _calls) = accounts_harness(true);
    h.view.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::System,
    ));
    h.until(|v| {
        v.accounts
            .active_usage()
            .iter()
            .any(|u| u.five_h.as_ref().is_some_and(|b| b.pct == Some(42)))
    });
    open_accounts(&mut h);
    let out = h.frame(vec![]);
    assert!(has_text(&out, "Claude"), "the provider section");
    assert!(has_text(&out, "system"), "its active login");
    assert!(has_text(&out, "5h") && has_text(&out, "42%"), "{:?}", all_text(&out));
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
    h.until(|v| !v.accounts.active_usage().is_empty());
    open_accounts(&mut h);
    let out = h.frame(vec![]);
    assert!(has_text(&out, "Work"));
    assert!(has_text(&out, "—"));
    assert!(!has_text(&out, "42%"), "never a stale number: {:?}", all_text(&out));
}

#[cfg(unix)]
#[test]
fn popover_shows_a_grey_dash_when_quota_is_off() {
    // No usage service: no report for the installed provider.
    let (mut h, _dir, _home, _calls) = accounts_harness(false);
    assert!(h.view.accounts.active_usage().is_empty());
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
    h.until(|v| v.accounts.selection_of(Tool::Claude) == Some(twenty2nd_accounts::Selection::System));
    assert!(h.view.popover.is_open(), "picking keeps the popover open");
}

/// Esc folds an expanded account picker first (the popover stays), the next Esc closes it.
#[cfg(unix)]
#[test]
fn first_esc_folds_the_picker_second_closes_the_popover() {
    let (mut h, _dir, _home, _calls) = accounts_harness(true);
    open_accounts(&mut h);
    click_text(&mut h, "Work");
    assert!(h.view.accounts.picker_open(Tool::Claude), "the picker opened");
    h.frame(vec![esc()]);
    assert!(!h.view.accounts.picker_open(Tool::Claude), "Esc folds the picker");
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
    h.until(|v| v.accounts.idle());
    open_accounts(&mut h);
    let writes = |h: &Harness| {
        lock(&h.backend.log)
            .iter()
            .filter(|c| matches!(c, Call::Write(..)))
            .count()
    };
    let before = writes(&h);
    h.frame(vec![Event::Text("x".into())]);
    assert_eq!(writes(&h), before, "the open popover keeps typing from the terminal");
    // Idle and open: no continuous repaint.
    h.frame(vec![]);
    let out = h.frame(vec![]);
    let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    // (The agent poll still runs once a second; that is the floor.)
    assert!(delay >= Duration::from_millis(500), "repaint after {delay:?}");
    h.frame(vec![esc()]);
    assert!(!h.view.popover.is_open());
    // Closed: the terminal has the keyboard again.
    h.frame(vec![Event::Text("y".into())]);
    assert!(writes(&h) > before, "typing reaches the terminal once it is closed");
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
    h.view.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::System,
    ));
    h.until(|v| {
        v.accounts
            .active_usage()
            .iter()
            .any(|u| u.five_h.as_ref().is_some_and(|b| b.pct == Some(42)))
    });
    open_accounts(&mut h);
    h.view.accounts.toggle_picker(Tool::Claude);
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
    h.until(|v| v.accounts.states().iter().any(|s| s.accounts.len() == 16));
    open_accounts(&mut h);
    h.view.accounts.toggle_picker(Tool::Claude);
    let out = h.frame(vec![]);
    let pop = h.view.popover.rect().expect("the popover's rect");
    assert!(pop.min.y >= 0.0 && pop.max.y <= 500.0, "on screen: {pop:?}");
    let inside = |out: &egui::FullOutput, text: &str| {
        find_text(out, text).is_some_and(|r| pop.contains_rect(r))
    };
    assert!(inside(&out, "Accounts & quota"), "the header stays visible");
    assert!(inside(&out, "Manage accounts"), "the buttons stay visible");
    assert!(!inside(&out, "Team16"), "the last row starts below the fold");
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
    h.view.accounts.act(AccountAction::Select(
        Tool::Claude,
        twenty2nd_accounts::Selection::System,
    ));
    h.until(|v| {
        v.accounts
            .active_usage()
            .iter()
            .any(|u| u.five_h.as_ref().is_some_and(|b| b.pct == Some(42)))
    });
    open_accounts(&mut h);
    let size = egui::vec2(1440.0, 900.0);
    for ppp in [1.0, 2.0] {
        let out = super::visual_check::shot(&mut h, size, ppp);
        let popover = h.view.popover.rect().expect("the popover is open");
        let status = crate::chrome::frame_layout(Rect::from_min_size(egui::Pos2::ZERO, size), h.view.platform, false).status;
        let bars = |area: Rect| {
            let mut n = 0;
            let mut walk = |s: &egui::Shape| {
                if let egui::Shape::Rect(r) = s {
                    if r.corner_radius == egui::CornerRadius::same(3) && area.contains_rect(r.rect) {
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
        crate::sidebar::assert_frame_shapes(&out.shapes, h.view.platform, h.view.sidebar_hidden(), Some(popover));
    }
}

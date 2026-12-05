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

/// A view with a Claude account `work`, `~/.claude` present, a fake usage service and the
/// screen's frames run until the account shows.
#[cfg(unix)]
fn screen_harness() -> (Harness, tempfile::TempDir, Arc<AccountsHome>, Arc<AtomicUsize>) {
    let (dir, home) = temp_accounts();
    std::fs::create_dir_all(dir.path().join("home/.claude")).unwrap();
    home.install().unwrap();
    home.add(Tool::Claude, "Work", 0).unwrap();
    let mut h = Harness::with_accounts(two_worktrees(), Some(Arc::clone(&home)));
    let calls = Arc::new(AtomicUsize::new(0));
    let usage = Arc::new(UsageService::start(
        dir.path().join("usage-root"),
        Arc::new(FakeFetcher {
            calls: Arc::clone(&calls),
        }),
        ServiceConfig::default(),
    ));
    h.view.accounts.set_usage(usage);
    h.cmd(egui::Key::Comma, false);
    assert!(h.view.accounts.screen_open());
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let out = h.frame(vec![]);
        if find_text(&out, "Work").is_some() && find_text(&out, "42%").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    (h, dir, home, calls)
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
fn the_back_button_returns() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    click_text(&mut h, "BACK");
    assert!(!h.view.accounts.screen_open());
}

#[test]
fn manage_in_the_sidebar_opens_the_screen() {
    let (_dir, home) = temp_accounts();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
    h.view.accounts.act(AccountAction::Manage);
    assert!(h.view.accounts.screen_open());
}

#[cfg(unix)]
#[test]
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
    // The owner now picks the other account in the sidebar.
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
fn the_claude_section_carries_the_mcp_note() {
    let (mut h, _dir, _home, _calls) = screen_harness();
    let out = h.frame(vec![]);
    assert!(has_text(
        &out,
        "MCP servers: add them with the system account; 22nd copies them to every account."
    ));
}

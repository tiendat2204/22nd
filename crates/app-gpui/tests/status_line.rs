//! The status line, the notify chip menu and the ⚙ quota popover through the Harness. The
//! popover runs on a real `AccountsPanel` over a temp accounts root and a fake `$HOME` (no
//! Keychain, no network, no real CLI); quota numbers are handed in as `ProviderUsage`.

mod support;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{
    div, point, px, size, AppContext as _, Bounds, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Window,
};
use support::Harness;
use twenty2nd_accounts::{AccountsHome, Selection, SharedDirs, Tool};
use twenty2nd_core::accounts::panel::AccountsPanel;
use twenty2nd_core::accounts::quota::{Bar, ProviderUsage};
use twenty2nd_core::accounts::view::AccountAction;
use twenty2nd_core::models::status::{
    clock_text, diff_text, prio, uptime, Focus, Notice, NotifyChip, Part, StatusAction, StatusModel,
};
use twenty2nd_core::waker::Waker;
use twenty2nd_design::status::AgentState;
use twenty2nd_design::theme::t;
use twenty2nd_gpui::kit::measure::GpuiMeasure;
use twenty2nd_gpui::popover::quota::{PICK, WHO};
use twenty2nd_gpui::popover::{PopoverEvent, QuotaPopover};
use twenty2nd_gpui::status_line::{plan, status_line};

// ---------------------------------------------------------------------------------------------
// Status line

fn model() -> StatusModel {
    StatusModel {
        location: Some("api-server:feat/rate-limit".into()),
        tabs: vec!["1:claude*".into(), "2:cargo".into(), "3:zsh".into()],
        focus: Focus {
            agent: Some("claude"),
            state: Some(AgentState::Run),
            account: Some(Some("work".into())),
            account_ref: None,
            branch: Some("feat/rate-limit".into()),
            diff: Some(diff_text(48, 0, 3)),
            sync: None,
            pid: Some(48213),
            uptime: Some(uptime(1000, 1761)),
        },
        running: 3,
        waiting: 3,
        done: 6,
        ptys: 14,
        clock: clock_text(9, 44),
        notices: Vec::new(),
        quota: Vec::new(),
        show_quota: true,
        notify: None,
    }
}

fn usage(tool: Tool, pct: u8) -> ProviderUsage {
    let bar = |label: &str, pct| Bar {
        label: label.into(),
        pct: Some(pct),
        resets_at: Some(SystemTime::now() + Duration::from_secs(7500)),
    };
    ProviderUsage {
        tool,
        five_h: Some(bar("5h", pct)),
        week: Some(bar("week", pct / 2)),
        all: vec![bar("5h", pct), bar("week", pct / 2)],
    }
}

/// A status line at the foot of the window; chip menu clicks are logged and applied to the
/// model's chip (as the app's notify state would).
struct Line {
    model: StatusModel,
    actions: Rc<RefCell<Vec<StatusAction>>>,
    /// A "terminal" under the line that logs its keys (it has the focus at the start).
    term: FocusHandle,
    typed: Vec<String>,
    diff_clicks: usize,
}

impl Render for Line {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let log = self.actions.clone();
        let on_action = Rc::new(move |a: StatusAction, _: &mut Window, cx: &mut gpui::App| {
            log.borrow_mut().push(a);
            this.update(cx, |line, cx| {
                if let Some(chip) = &mut line.model.notify {
                    match a {
                        StatusAction::KeepAwake => chip.keep_awake = !chip.keep_awake,
                        StatusAction::Notifications => chip.notifications = !chip.notifications,
                        StatusAction::Claude => chip.claude = !chip.claude,
                        StatusAction::Codex => chip.codex = !chip.codex,
                    }
                }
                cx.notify();
            })
            .ok();
        });
        let diff = cx.entity().downgrade();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .track_focus(&self.term)
                    .flex_1()
                    .on_key_down(cx.listener(|l, e: &gpui::KeyDownEvent, _, _| {
                        l.typed.push(e.keystroke.key.clone());
                    })),
            )
            .child(
                status_line(&self.model, t(), on_action).on_diff(move |_, cx| {
                    diff.update(cx, |l, _| l.diff_clicks += 1).ok();
                }),
            )
    }
}

fn mount_line(h: &mut Harness, m: StatusModel) -> (Entity<Line>, Rc<RefCell<Vec<StatusAction>>>) {
    let actions = Rc::new(RefCell::new(Vec::new()));
    let log = actions.clone();
    let line = h.mount(move |window, cx| {
        cx.new(|cx| {
            let term = cx.focus_handle();
            window.focus(&term, cx);
            Line {
                model: m,
                actions: log,
                term,
                typed: Vec::new(),
                diff_clicks: 0,
            }
        })
    });
    h.activate_window();
    (line, actions)
}

#[test]
fn narrow_drops_lowest_priority_first() {
    let mut h = Harness::with_real_text();
    mount_line(&mut h, model());
    h.resize(1800., 800.);
    for sel in ["status-pid", "status-uptime", "status-clock", "status-tabs"] {
        assert!(h.has_element(sel), "wide: {sel}");
    }
    h.resize(800., 800.);
    assert!(!h.has_element("status-pid"), "the pid goes first");
    assert!(h.has_element("status-clock") && h.has_element("status-counts"));
    // Nothing spills past the window.
    let clock = h.bounds_of("status-clock");
    assert!(clock.right() <= px(800.5), "{clock:?}");

    // The order things go in as the window narrows: lowest priority first.
    let m = model();
    let dropped: Vec<u8> = h.with_window(|window, _| {
        let mut gone = Vec::new();
        let mut w = 1600.0;
        while w > 200.0 {
            let p = plan(&m, &GpuiMeasure(window), t(), w, SystemTime::now());
            for (s, k) in p.segments.iter().zip(&p.keep) {
                if !k && !gone.contains(&s.priority) {
                    gone.push(s.priority);
                }
            }
            w -= 10.0;
        }
        gone
    });
    let mut sorted = dropped.clone();
    sorted.sort();
    assert_eq!(
        dropped, sorted,
        "dropped lowest priority first: {dropped:?}"
    );
    assert_eq!(dropped.first(), Some(&prio::PID));
}

#[test]
fn notice_outranks_everything() {
    let mut h = Harness::with_real_text();
    let mut m = model();
    m.notices = vec![Notice::Lost("x".repeat(80))];
    mount_line(&mut h, m.clone());
    assert!(h.has_element("status-notice"));
    h.with_window(|window, _| {
        let mut w = 1600.0;
        while w > 150.0 {
            let p = plan(&m, &GpuiMeasure(window), t(), w, SystemTime::now());
            if p.keep.iter().any(|k| *k) {
                assert!(
                    p.has(prio::NOTICE),
                    "at {w} something is kept but not the notice"
                );
            }
            w -= 10.0;
        }
        // Narrow enough that the clock goes: the notice stays.
        let p = plan(&m, &GpuiMeasure(window), t(), 360.0, SystemTime::now());
        assert!(p.has(prio::NOTICE) && !p.has(prio::CLOCK), "{:?}", p.keep);
    });
}

/// Owner answer 4: accounts and quota live in Settings only. The drawn status line has no
/// usage group and no account badge, whatever the model holds ("Show quota in status bar"
/// on); `plan` itself still lays out one usage part per provider for a model that has them.
#[test]
fn status_line_shows_no_quota_or_account() {
    let mut h = Harness::with_real_text();
    let mut m = model();
    m.quota = vec![usage(Tool::Claude, 42), usage(Tool::Codex, 85)];
    assert!(m.show_quota && m.focus.account.is_some());
    mount_line(&mut h, m.clone());
    assert!(!h.has_element("status-quota-claude"));
    assert!(!h.has_element("status-quota-codex"));
    assert!(!h.has_element("status-account"));
    assert!(h.has_element("status-clock") && h.has_element("status-counts"));
    let stripped = twenty2nd_gpui::status_line::without_accounts(&m);
    let kept = h.with_window(|window, _| {
        let p = plan(
            &stripped,
            &GpuiMeasure(window),
            t(),
            1800.0,
            SystemTime::now(),
        );
        p.kept().map(|(s, _)| s.priority).collect::<Vec<_>>()
    });
    assert!(
        !kept.contains(&prio::QUOTA) && !kept.contains(&prio::ACCOUNT),
        "{kept:?}"
    );
    let parts = h.with_window(|window, _| {
        let p = plan(&m, &GpuiMeasure(window), t(), 1280.0, SystemTime::now());
        p.kept()
            .flat_map(|(s, _)| s.parts.iter())
            .filter_map(|part| match part {
                Part::Usage(u) => Some(u.tool),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(parts, vec![Tool::Claude, Tool::Codex]);
}

#[test]
fn quota_hidden_from_status_bar_when_off() {
    let mut h = Harness::with_real_text();
    let mut m = model();
    m.quota = vec![usage(Tool::Claude, 42), usage(Tool::Codex, 85)];
    m.show_quota = false;
    mount_line(&mut h, m);
    assert!(!h.has_element("status-quota-claude"));
    assert!(!h.has_element("status-quota-codex"));
    assert!(h.has_element("status-clock"));
}

#[test]
fn chip_menu_toggles_keep_awake_and_notifications() {
    let mut h = Harness::with_real_text();
    let mut m = model();
    m.notify = Some(NotifyChip {
        held: false,
        keep_awake: false,
        notifications: true,
        claude: true,
        codex: true,
    });
    let (line, actions) = mount_line(&mut h, m);
    assert!(!h.has_element("chip-menu"));
    h.click_on("status-chip-button");
    assert!(h.has_element("chip-menu"), "a click opens the menu");
    h.click_on("chip-keep-awake");
    h.click_on("chip-notifications");
    assert_eq!(
        *actions.borrow(),
        vec![StatusAction::KeepAwake, StatusAction::Notifications]
    );
    let chip = h.read_entity(&line, |l| l.model.notify.unwrap());
    assert!(chip.keep_awake && !chip.notifications);
    assert!(h.has_element("chip-menu"), "the menu stays open");
    h.keys("x");
    assert!(
        h.read_entity(&line, |l| l.typed.is_empty()),
        "the open menu keeps typing from the terminal"
    );
    h.keys("escape");
    assert!(!h.has_element("chip-menu"), "Esc closes it");
    h.keys("y");
    assert_eq!(
        h.read_entity(&line, |l| l.typed.clone()),
        vec!["y"],
        "the focus is back on the terminal"
    );
}

#[test]
fn chip_menu_closes_when_the_chip_is_dropped() {
    let mut h = Harness::with_real_text();
    let mut m = model();
    m.notify = Some(NotifyChip::default());
    let (line, _) = mount_line(&mut h, m);
    h.click_on("status-chip-button");
    assert!(h.has_element("chip-menu"));
    // Too narrow for the chip: its menu goes, and the keys go back to the terminal.
    h.resize(420., 800.);
    assert!(!h.has_element("status-chip-button"), "the chip is dropped");
    assert!(!h.has_element("chip-menu"));
    h.keys("z");
    assert_eq!(h.read_entity(&line, |l| l.typed.clone()), vec!["z"]);
}

#[test]
fn diff_click_shows_changes() {
    let mut h = Harness::with_real_text();
    let (line, _) = mount_line(&mut h, model());
    h.resize(1800., 800.);
    h.click_on("status-diff");
    assert_eq!(h.read_entity(&line, |l| l.diff_clicks), 1);
}

// ---------------------------------------------------------------------------------------------
// Quota popover

/// A "terminal" that logs the keys it gets, the ⚙ anchor at the bottom left, and the popover.
struct Host {
    panel: AccountsPanel,
    popover: Entity<QuotaPopover>,
    /// The quota handed to the popover.
    usage: Vec<ProviderUsage>,
    events: Vec<PopoverEvent>,
    /// The account actions the host ran on its panel.
    acted: Vec<AccountAction>,
    renders: u64,
    term: FocusHandle,
    typed: Vec<String>,
    gear: Bounds<gpui::Pixels>,
}

impl Host {
    fn new(panel: AccountsPanel, window: &mut Window, cx: &mut Context<Host>) -> Host {
        let popover = cx.new(QuotaPopover::new);
        // No `observe`: the popover redraws its host itself (the host is drawn `.cached()`).
        cx.subscribe(&popover, |h: &mut Host, _, e: &PopoverEvent, _| {
            h.events.push(e.clone());
            let act = match e {
                PopoverEvent::Act(a) => Some(a.clone()),
                PopoverEvent::Refresh => Some(AccountAction::Refresh),
                _ => None,
            };
            if let Some(a) = act {
                h.acted.push(a.clone());
                h.panel.act(a);
            }
        })
        .detach();
        let term = cx.focus_handle();
        window.focus(&term, cx);
        let h = f32::from(window.viewport_size().height);
        Host {
            panel,
            popover,
            usage: Vec::new(),
            events: Vec::new(),
            acted: Vec::new(),
            renders: 0,
            term,
            typed: Vec::new(),
            gear: Bounds::new(point(px(10.), px(h - 40.)), size(px(30.), px(28.))),
        }
    }

    fn open(&mut self, cx: &mut Context<Host>) {
        let gear = self.gear;
        self.popover.update(cx, |p, _| p.open(gear));
        cx.notify();
    }
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        let pop = self.popover.clone();
        let usage = self.usage.clone();
        let panel = &mut self.panel;
        let popover = pop.update(cx, |p, cx| p.render_with(panel, &usage, None, window, cx));
        div()
            .size_full()
            .child(
                div()
                    .track_focus(&self.term)
                    .size_full()
                    .on_key_down(cx.listener(|h, e: &gpui::KeyDownEvent, _, _| {
                        h.typed.push(e.keystroke.key.clone());
                    })),
            )
            .child(popover)
    }
}

/// A temp accounts root and fake `$HOME` with `~/.claude` and the Claude accounts `labels`
/// (the first selected), loaded into a running panel.
fn panel_with(labels: &[&str]) -> (tempfile::TempDir, AccountsPanel) {
    let dir = twenty2nd_core::test_env::tempdir();
    std::fs::create_dir_all(dir.path().join("home/.claude")).unwrap();
    let home = Arc::new(AccountsHome::new(
        dir.path().join("root"),
        SharedDirs::from_home(&dir.path().join("home")),
    ));
    home.install().unwrap();
    for (i, label) in labels.iter().enumerate() {
        home.add(Tool::Claude, label, i as u64).unwrap();
    }
    let mut panel = AccountsPanel::start(Waker::noop(), home, Arc::new(|| None));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        panel.poll();
        let loaded = panel
            .states()
            .iter()
            .any(|s| s.installed && s.accounts.len() == labels.len());
        if loaded && panel.busy().is_none() {
            break;
        }
        assert!(Instant::now() < deadline, "accounts never loaded");
        std::thread::sleep(Duration::from_millis(5));
    }
    if let Some(first) = labels.first() {
        let id = panel.states()[0]
            .accounts
            .iter()
            .find(|a| a.label == *first)
            .map(|a| a.id.clone())
            .unwrap();
        select(&mut panel, Selection::Account(id));
    }
    (dir, panel)
}

fn select(panel: &mut AccountsPanel, s: Selection) {
    panel.act(twenty2nd_core::accounts::view::AccountAction::Select(
        Tool::Claude,
        s.clone(),
    ));
    let deadline = Instant::now() + Duration::from_secs(10);
    while panel.selection_of(Tool::Claude) != Some(s.clone()) || panel.busy().is_some() {
        panel.poll();
        assert!(Instant::now() < deadline, "the selection never landed");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The window's root: draws the host as a cached view (it redraws only when notified).
struct Cached {
    host: Entity<Host>,
}

impl Render for Cached {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            gpui::AnyView::from(self.host.clone())
                .cached(gpui::StyleRefinement::default().size_full()),
        )
    }
}

fn mount_host(h: &mut Harness, panel: AccountsPanel) -> Entity<Host> {
    let root = h.mount(move |window, cx| {
        let host = cx.new(|cx| Host::new(panel, window, cx));
        cx.new(|_| Cached { host })
    });
    h.activate_window();
    h.read_entity(&root, |r| r.host.clone())
}

fn open(h: &mut Harness, host: &Entity<Host>) {
    h.update_entity(host, |host, _, cx| host.open(cx));
}

fn is_open(h: &mut Harness, host: &Entity<Host>) -> bool {
    let pop = h.read_entity(host, |host| host.popover.clone());
    h.read_entity(&pop, |p| p.is_open())
}

fn last_model(
    h: &mut Harness,
    host: &Entity<Host>,
) -> twenty2nd_gpui::popover::quota::PopoverModel {
    let pop = h.read_entity(host, |host| host.popover.clone());
    h.read_entity(&pop, |p| p.last_model().cloned())
        .expect("the popover is drawn")
}

/// Poll the panel (jobs on real threads) until `f` holds.
fn until(h: &mut Harness, host: &Entity<Host>, what: &str, f: impl Fn(&Host) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        h.update_entity(host, |host, _, cx| {
            host.panel.poll();
            cx.notify();
        });
        if h.read_entity(host, &f) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn popover_shows_every_window_of_the_active_account() {
    let (_dir, mut panel) = panel_with(&["Work"]);
    select(&mut panel, Selection::System);
    let mut h = Harness::with_real_text();
    let host = mount_host(&mut h, panel);
    h.update_entity(&host, |host, _, cx| {
        host.usage = vec![usage(Tool::Claude, 42)];
        cx.notify();
    });
    open(&mut h, &host);
    assert!(h.has_element("quota-popover"));
    let m = last_model(&mut h, &host);
    let claude = m.section(Tool::Claude).expect("the Claude section");
    assert_eq!((claude.name, claude.who.as_str()), ("Claude", "system"));
    let shown: Vec<(&str, &str)> = claude
        .bars
        .iter()
        .map(|b| (b.label.as_str(), b.percent.as_str()))
        .collect();
    assert_eq!(shown, vec![("5h", "42%"), ("week", "21%")]);
    assert!(
        claude.bars[0].reset.starts_with("resets in 2h"),
        "{:?}",
        claude.bars[0]
    );
    assert!(m.refreshed.contains("refreshed"), "{}", m.refreshed);
    assert!(
        m.section(Tool::Codex).is_none(),
        "Codex is not installed here"
    );
}

#[test]
fn popover_shows_a_dash_for_unknown_quota() {
    let (_dir, panel) = panel_with(&["Work"]);
    let mut h = Harness::with_real_text();
    let host = mount_host(&mut h, panel);
    // `Work`'s fetch failed: its windows are known, their numbers are not.
    let unknown = Bar {
        label: "5h".into(),
        pct: None,
        resets_at: None,
    };
    h.update_entity(&host, |host, _, cx| {
        host.usage = vec![ProviderUsage {
            tool: Tool::Claude,
            five_h: Some(unknown.clone()),
            week: None,
            all: vec![unknown],
        }];
        cx.notify();
    });
    open(&mut h, &host);
    let m = last_model(&mut h, &host);
    let claude = m.section(Tool::Claude).unwrap();
    assert_eq!(claude.who, "Work");
    assert_eq!(claude.bars.len(), 1);
    assert_eq!(
        (claude.bars[0].percent.as_str(), claude.bars[0].pct),
        ("—", None)
    );
}

#[test]
fn popover_shows_a_grey_dash_when_quota_is_off() {
    let (_dir, panel) = panel_with(&["Work"]);
    let mut h = Harness::with_real_text();
    let host = mount_host(&mut h, panel);
    open(&mut h, &host);
    let m = last_model(&mut h, &host);
    let claude = m.section(Tool::Claude).expect("the section is still there");
    assert_eq!(claude.bars.len(), 1, "one grey bar");
    let b = &claude.bars[0];
    assert_eq!(
        (b.label.as_str(), b.percent.as_str(), b.pct),
        ("quota", "—", None)
    );
    assert_eq!(b.color, t().faint);
}

#[test]
fn popover_picker_switches_the_account() {
    let (_dir, panel) = panel_with(&["Work"]);
    let mut h = Harness::with_real_text();
    let host = mount_host(&mut h, panel);
    open(&mut h, &host);
    h.click_on(WHO[0]);
    assert!(h.read_entity(&host, |host| host.panel.picker_open(Tool::Claude)));
    let m = last_model(&mut h, &host);
    let rows = m.section(Tool::Claude).unwrap().picker.clone().unwrap();
    assert_eq!(rows[0].name, "System (your login)");
    assert!(rows[1].selected && rows[1].name.contains("Work"));
    h.click_on(PICK[0]);
    assert_eq!(
        h.read_entity(&host, |host| host.acted.clone()),
        vec![AccountAction::Select(Tool::Claude, Selection::System)],
        "the pick runs on the panel at once, not at the next render"
    );
    until(&mut h, &host, "system selected", |host| {
        host.panel.selection_of(Tool::Claude) == Some(Selection::System)
    });
    assert!(is_open(&mut h, &host), "picking keeps the popover open");
}

#[test]
fn first_esc_folds_the_picker_second_closes_the_popover() {
    let (_dir, panel) = panel_with(&["Work"]);
    let mut h = Harness::with_real_text();
    let host = mount_host(&mut h, panel);
    open(&mut h, &host);
    h.click_on(WHO[0]);
    assert!(h.read_entity(&host, |host| host.panel.picker_open(Tool::Claude)));
    h.keys("escape");
    assert!(
        !h.read_entity(&host, |host| host.panel.picker_open(Tool::Claude)),
        "Esc folds the picker"
    );
    assert!(is_open(&mut h, &host), "the popover stays");
    h.keys("escape");
    assert!(!is_open(&mut h, &host), "the next Esc closes the popover");
    assert!(!h.has_element("quota-popover"));
}

#[test]
fn outside_click_closes_popover() {
    let (_dir, panel) = panel_with(&["Work"]);
    let mut h = Harness::with_real_text();
    let host = mount_host(&mut h, panel);
    open(&mut h, &host);
    h.click_on("quota-popover");
    assert!(is_open(&mut h, &host), "a click inside keeps it");
    h.click(1000., 100.);
    assert!(!is_open(&mut h, &host), "a click outside closes it");
    assert!(!h.has_element("quota-popover"));
}

#[test]
fn popover_buttons_emit_and_close() {
    let (_dir, panel) = panel_with(&["Work"]);
    let mut h = Harness::with_real_text();
    let host = mount_host(&mut h, panel);
    open(&mut h, &host);
    h.click_on("quota-refresh");
    assert!(is_open(&mut h, &host), "refresh keeps it open");
    h.click_on("quota-manage");
    assert!(!is_open(&mut h, &host));
    open(&mut h, &host);
    h.click_on("quota-open-settings");
    assert_eq!(
        h.read_entity(&host, |host| host.events.clone()),
        vec![
            PopoverEvent::Refresh,
            PopoverEvent::Manage,
            PopoverEvent::OpenSettings
        ]
    );
    assert_eq!(
        h.read_entity(&host, |host| host.acted.clone()),
        vec![AccountAction::Refresh],
        "the refresh reached the panel"
    );
}

#[test]
fn popover_keeps_keys_from_the_terminal_and_idles() {
    let (_dir, panel) = panel_with(&["Work"]);
    let mut h = Harness::with_real_text();
    let host = mount_host(&mut h, panel);
    h.keys("a");
    assert_eq!(h.read_entity(&host, |host| host.typed.clone()), vec!["a"]);
    open(&mut h, &host);
    h.keys("x");
    assert_eq!(
        h.read_entity(&host, |host| host.typed.clone()),
        vec!["a"],
        "the open popover keeps typing from the terminal"
    );
    // Idle and open: no frames for 2 s.
    let before = h.read_entity(&host, |host| host.renders);
    for _ in 0..20 {
        h.advance(Duration::from_millis(100));
    }
    assert_eq!(h.read_entity(&host, |host| host.renders), before, "idle");
    h.keys("escape");
    assert!(!is_open(&mut h, &host));
    h.keys("y");
    assert_eq!(
        h.read_entity(&host, |host| host.typed.clone()),
        vec!["a", "y"],
        "typing reaches the terminal once it is closed"
    );
}

#[test]
fn a_long_picker_scrolls_inside_a_capped_popover() {
    let labels: Vec<String> = (0..40).map(|i| format!("acct{i:02}")).collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let (_dir, panel) = panel_with(&refs);
    let mut h = Harness::with_real_text();
    let host = mount_host(&mut h, panel);
    h.resize(1280., 600.);
    h.update_entity(&host, |host, window, cx| {
        let hgt = f32::from(window.viewport_size().height);
        host.gear = Bounds::new(point(px(10.), px(hgt - 40.)), size(px(30.), px(28.)));
        cx.notify();
    });
    open(&mut h, &host);
    h.click_on(WHO[0]);
    let m = last_model(&mut h, &host);
    assert_eq!(
        m.section(Tool::Claude)
            .unwrap()
            .picker
            .as_ref()
            .unwrap()
            .len(),
        41
    );
    let b = h.bounds_of("quota-popover");
    assert!(
        b.top() >= px(0.) && b.bottom() <= px(600.),
        "inside the window: {b:?}"
    );
    let pop = h.read_entity(&host, |host| host.popover.clone());
    let max = h.read_entity(&pop, |p| p.scroll_handle().max_offset());
    assert!(max.y > px(0.), "the sections scroll: {max:?}");
}

/// Every popover test draws its host through `.cached()` without `observe`; this one checks
/// the two paths with no input behind them: the minute tick and the focus going back.
#[test]
fn popover_redraws_a_cached_host_without_observe() {
    let (_dir, panel) = panel_with(&["Work"]);
    let mut h = Harness::with_real_text();
    let host = mount_host(&mut h, panel);
    open(&mut h, &host);
    let before = h.read_entity(&host, |host| host.renders);
    h.advance(Duration::from_secs(61));
    assert!(
        h.read_entity(&host, |host| host.renders) > before,
        "the minute tick redraws the cached host"
    );
    // A click (no host notify from the test) folds out the picker and redraws.
    h.click_on(WHO[0]);
    assert!(h.has_element(PICK[0]), "the picker is drawn");
    h.keys("escape");
    assert!(!h.has_element(PICK[0]), "the fold is drawn");
    h.keys("escape");
    assert!(!h.has_element("quota-popover"), "the close is drawn");
    h.keys("q");
    assert_eq!(
        h.read_entity(&host, |host| host.typed.clone()),
        vec!["q"],
        "the focus went back to the terminal"
    );
}

//! G1: program status on the tab capsules, the pane headers and the sidebar's tab rows
//! (Harness, fake backend reports): the blocked message as a Waiting tab's title, the Error
//! mark, the progress pie, and no spinner frames for the pane being watched.

mod support;

use std::time::{Duration, Instant};

use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::t;
use twenty2nd_gpui::kit::spinner::Spinner;
use twenty2nd_gpui::kit::status_mark::{shapes, Shape, ERROR_RING};
use twenty2nd_gpui::shell::tab_bar::TabCell;
use twenty2nd_proto::{ProgramState, ProgramView, SessionId, SessionReport};

fn wait_sessions(h: &mut Harness, n: usize) {
    h.wait_core("the shells", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == n
    });
    h.settle();
}

/// Session `id` reports `state` (with a message and progress), then the core takes it in.
fn report(h: &mut Harness, id: SessionId, state: ProgramState, msg: Option<&str>, pct: Option<u8>) {
    h.backend().set_report(
        id,
        SessionReport {
            program: Some(ProgramView {
                state,
                kind: None,
                progress: pct,
                app: None,
                title: None,
                msg: msg.map(str::to_owned),
            }),
            cwd: None,
        },
    );
    tick(h);
}

fn tick(h: &mut Harness) {
    h.core_mut(|c| {
        c.tick(Instant::now(), true);
    });
}

/// The selected worktree's first group's tab sessions (each tab's focused one).
fn tab_sessions(h: &mut Harness) -> Vec<SessionId> {
    h.core(|c| {
        let wt = c
            .layout
            .selected
            .as_ref()
            .and_then(|s| c.layout.worktrees.get(s))
            .unwrap();
        wt.groups()[0]
            .tabs
            .iter()
            .map(|t| t.focused_session().unwrap())
            .collect()
    })
}

/// Let the periodic session refresh (every 10 s) land, so a short window after it measures
/// only what the marks ask for.
fn drain_refresh(h: &mut Harness) {
    h.settle();
    h.advance_synced(Duration::from_secs(11));
    h.settle();
}

fn cells(h: &mut Harness) -> Vec<TabCell> {
    h.layout().groups[0].bar.clone().expect("a bar").tabs
}

/// Two tabs (the second active); returns their sessions.
fn two_tabs(h: &mut Harness) -> Vec<SessionId> {
    h.open_rig();
    h.command(Command::NewTab);
    wait_sessions(h, 2);
    let s = tab_sessions(h);
    assert_eq!(s.len(), 2);
    s
}

#[test]
fn blocked_tab_shows_message_as_title() {
    let mut h = Harness::with_bars();
    let s = two_tabs(&mut h);
    let before = cells(&mut h);
    let title = before[0].full.clone();
    let msg = "Allow edit to main.rs?";
    report(&mut h, s[0], ProgramState::Blocked, Some(msg), None);
    let c = cells(&mut h);
    assert_eq!(c[0].mark, Some(MarkKind::Waiting));
    assert!(c[0].blocked, "the title is the message");
    assert_eq!(c[0].full, msg);
    assert_eq!(c[0].title, msg, "it fits uncut");
    assert_eq!(
        c[0].label, title,
        "a drag still carries the tab's own title"
    );
    assert_eq!(c[0].text, t().dim, "the message is the subtitle colour");
    assert!(!c[1].blocked);
    assert_eq!(c[1].full, before[1].full, "the other tab keeps its title");

    // A long message is ellipsised; the whole one is the tooltip.
    let long = "Allow the agent to run `cargo test` in a very long directory name ".repeat(6);
    report(&mut h, s[0], ProgramState::Blocked, Some(&long), None);
    let c = cells(&mut h);
    assert_eq!(c[0].full, long);
    assert!(c[0].title.ends_with('…'), "{:?}", c[0].title);
    assert!(c[0].title.chars().count() < long.chars().count());
    let tip = c[0].tip().expect("a cut title has a tooltip");
    assert_eq!(
        tip,
        twenty2nd_gpui::tab_status::tooltip_text(std::slice::from_ref(&long))
    );
    assert_eq!(
        tip.chars().count(),
        twenty2nd_gpui::tab_status::TIP_LINE_MAX
    );

    // The active tab shows its message too, in the subtitle colour.
    report(&mut h, s[1], ProgramState::Blocked, Some("Pick one"), None);
    let c = cells(&mut h);
    assert!(c[1].active && c[1].blocked);
    assert_eq!(c[1].full, "Pick one");
    assert_eq!(c[1].text, t().dim);

    // Blocked without a message keeps the title.
    report(&mut h, s[1], ProgramState::Blocked, None, None);
    let c = cells(&mut h);
    assert_eq!(c[1].mark, Some(MarkKind::Waiting));
    assert!(!c[1].blocked);
    assert_eq!(c[1].full, before[1].full);
    assert_eq!(c[1].text, t().fg);
}

#[test]
fn message_cleared_when_state_changes() {
    let mut h = Harness::with_bars();
    let s = two_tabs(&mut h);
    let title = cells(&mut h)[0].full.clone();
    report(&mut h, s[0], ProgramState::Blocked, Some("Allow?"), None);
    assert!(cells(&mut h)[0].blocked);
    // The program goes back to work: the tab's own title returns.
    report(&mut h, s[0], ProgramState::Working, Some("Allow?"), None);
    let c = cells(&mut h);
    assert_eq!(c[0].mark, Some(MarkKind::Running));
    assert!(!c[0].blocked);
    assert_eq!(c[0].full, title);
    assert_eq!(c[0].text, t().dim, "an inactive tab's own colour");
    // And the sidebar's row forgets it.
    let rows = h.core(|c| twenty2nd_gpui::tab_status::side_rows(c, &c.side_list()));
    assert!(rows.iter().flatten().all(|r| r.msg.is_none()), "{rows:?}");
}

/// The sidebar's rows carry each blocked tab's message (the row's title and tooltip).
#[test]
fn sidebar_rows_carry_blocked_messages() {
    let mut h = Harness::new();
    let s = two_tabs(&mut h);
    report(
        &mut h,
        s[0],
        ProgramState::Blocked,
        Some("Allow edit?"),
        None,
    );
    report(
        &mut h,
        s[1],
        ProgramState::Blocked,
        Some("Run tests?"),
        None,
    );
    let (list, rows) = h.core(|c| {
        let list = c.side_list();
        let rows = twenty2nd_gpui::tab_status::side_rows(c, &list);
        (list, rows)
    });
    let selected = h.core(|c| c.layout.selected.clone().unwrap());
    let i = list
        .sections
        .iter()
        .position(|s| s.path == selected)
        .unwrap();
    let msgs: Vec<String> = rows[i].iter().filter_map(|r| r.msg.clone()).collect();
    assert_eq!(
        msgs,
        vec!["Allow edit?".to_owned(), "Run tests?".to_owned()]
    );
    assert_eq!(
        twenty2nd_gpui::tab_status::tooltip_text(&msgs),
        "Allow edit?\nRun tests?"
    );
    // The unselected blocked row shows its message in place of the title.
    let j = list.sections[i]
        .rows
        .iter()
        .position(|t| !t.selected)
        .unwrap();
    assert!(h.has_element(Box::leak(
        format!("side-tab-label:{i}:{j}").into_boxed_str()
    )));
    assert!(!h.has_element(Box::leak(format!("side-tab-cwd:{i}:{j}").into_boxed_str())));
    assert!(h.has_element(Box::leak(
        format!("side-tab-dot-blue:{i}:{j}").into_boxed_str()
    )));
}

#[test]
fn error_mark_uses_error_colour() {
    let mut h = Harness::with_bars();
    let s = two_tabs(&mut h);
    report(&mut h, s[0], ProgramState::Error, Some("boom"), None);
    let c = cells(&mut h);
    assert_eq!(c[0].mark, Some(MarkKind::Error));
    assert!(!c[0].blocked, "only a blocked program's message is a title");
    // The mark: a dot in `error` inside a 1.5 pt ring of `error`.
    let error = twenty2nd_gpui::color::hsla(t().error);
    let shapes = shapes(MarkKind::Error, t(), None);
    assert!(
        shapes
            .iter()
            .any(|s| matches!(s, Shape::Dot { color, .. } if *color == error)),
        "{shapes:?}"
    );
    assert!(
        shapes.iter().any(
            |s| matches!(s, Shape::Ring { width, color, .. } if *width == ERROR_RING && *color == error)
        ),
        "{shapes:?}"
    );
    assert_eq!(ERROR_RING, 1.5);
}

#[test]
fn progress_draws_pie_not_spinner() {
    let mut h = Harness::with_bars();
    let s = two_tabs(&mut h);
    // The pie is on an unwatched tab, so the sidebar's Running count (which has no pie)
    // rightly spins: hidden here so the pie alone is measured.
    h.command(Command::ToggleSidebar);
    report(&mut h, s[0], ProgramState::Working, None, Some(40));
    let c = cells(&mut h);
    assert_eq!(c[0].mark, Some(MarkKind::Running));
    assert_eq!(c[0].progress, Some(40));
    let running = twenty2nd_gpui::color::hsla(t().running);
    let shapes = shapes(MarkKind::Running, t(), Some(40));
    assert!(
        shapes.iter().any(
            |s| matches!(s, Shape::Pie { fraction, color } if (*fraction - 0.4).abs() < 1e-6 && *color == running)
        ),
        "{shapes:?}"
    );
    assert!(
        !shapes.iter().any(|s| matches!(s, Shape::Arc { .. })),
        "no spinner arc"
    );
    // A static pie asks for no frames.
    drain_refresh(&mut h);
    assert_eq!(h.read_global(|s: &Spinner| s.wants_frame()), None);
    let n = h.shell_renders();
    h.advance(Duration::from_secs(2));
    assert!(h.shell_renders() - n <= 1, "a pie is still");
    // Without progress: the spinner again.
    report(&mut h, s[0], ProgramState::Working, None, None);
    assert_eq!(cells(&mut h)[0].progress, None);
    let n = h.shell_renders();
    h.advance(Duration::from_millis(500));
    assert!(h.shell_renders() - n >= 5, "the spinner turns");
}

#[test]
fn focused_tab_requests_no_spinner_frames() {
    let mut h = Harness::with_bars();
    let s = two_tabs(&mut h);
    // The sidebar shows: its row and Running count stand still too (their only Running
    // session is the watched one).
    // The focused pane (the active tab's) works: its tab and header marks stand still.
    report(&mut h, s[1], ProgramState::Working, None, None);
    let c = cells(&mut h);
    assert_eq!(c[1].mark, Some(MarkKind::Running));
    assert!(c[1].still, "the watched tab's mark is static");
    drain_refresh(&mut h);
    assert_eq!(h.read_global(|s: &Spinner| s.wants_frame()), None);
    // A spinner would ask for a frame every 50 ms (40 in 2 s). The 10 s session refresh is
    // drained first; one redraw is allowed for a pump turn landing in the window.
    let n = h.render_count();
    h.advance(Duration::from_secs(2));
    let quiet = h.render_count() - n;
    assert!(quiet <= 1, "no spinner frames for 2 s: {quiet} renders");
    assert_eq!(h.read_global(|s: &Spinner| s.wants_frame()), None);
    // An unfocused tab that works spins.
    report(&mut h, s[0], ProgramState::Working, None, None);
    let c = cells(&mut h);
    assert!(!c[0].still);
    let n = h.render_count();
    h.advance(Duration::from_millis(500));
    assert!(
        h.render_count() - n >= 5,
        "the unfocused tab's spinner turns: {}",
        h.render_count() - n
    );
}

#[test]
fn progress_only_report_redraws() {
    let mut h = Harness::with_bars();
    let s = two_tabs(&mut h);
    h.command(Command::ToggleSidebar);
    report(&mut h, s[0], ProgramState::Working, None, Some(40));
    drain_refresh(&mut h);
    assert_eq!(cells(&mut h)[0].progress, Some(40));
    let n = h.shell_renders();
    // Only the progress moves: the pump's own turn must see it (no core_mut nudge here).
    h.backend().set_report(
        s[0],
        SessionReport {
            program: Some(ProgramView {
                state: ProgramState::Working,
                kind: None,
                progress: Some(50),
                app: None,
                title: None,
                msg: None,
            }),
            cwd: None,
        },
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    while cells(&mut h)[0].progress != Some(50) {
        assert!(Instant::now() < deadline, "the pie never moved to 50 %");
        h.advance_synced(Duration::from_millis(200));
    }
    assert!(h.shell_renders() > n, "a progress-only report redraws");
}

/// Rex UI G1: Left / Right have no bars now (the sidebar rows carry the status); the side
/// bar this tested is ported to the Below bar.
#[test]
fn below_bar_shows_blocked_message() {
    let mut h = Harness::with_bars();
    let s = two_tabs(&mut h);
    h.set_settings(|st| {
        st.tab_bar_position = twenty2nd_core::prefs::settings::TabBarPosition::Below
    });
    report(
        &mut h,
        s[0],
        ProgramState::Blocked,
        Some("Allow edit?"),
        None,
    );
    let bar = h.layout().groups[0].bar.clone().expect("a bar");
    assert!(!bar.vertical);
    assert!(bar.tabs[0].blocked);
    assert_eq!(bar.tabs[0].full, "Allow edit?");
    assert_eq!(bar.tabs[0].mark, Some(MarkKind::Waiting));
}

/// E2: Mute Tab marks the active tab's capsule (only it), and its status still shows; the
/// palette's second run unmutes it.
#[test]
fn muted_tab_capsule_is_marked_and_keeps_its_status() {
    let mut h = Harness::with_bars();
    let s = two_tabs(&mut h);
    h.command(Command::MuteTab);
    tick(&mut h);
    report(&mut h, s[1], ProgramState::Blocked, Some("Allow?"), None);
    let c = cells(&mut h);
    assert!(c[1].active && c[1].muted);
    assert!(!c[0].muted);
    assert_eq!(c[1].mark, Some(MarkKind::Waiting));
    assert_eq!(c[1].full, "Allow?");
    h.command(Command::MuteTab);
    tick(&mut h);
    assert!(!cells(&mut h)[1].muted);
}

/// F2/G3: the sidebar's tab rows read the capsules' extras (`side_rows`, through the shell's
/// `.tab_status`): the same blocked message, pie, still frame and mute per tab, and the shell
/// draws them (the mute mark on the muted tab's row only, the pie in the progress tab's tile).
#[test]
fn sidebar_tab_rows_share_the_capsules_status() {
    let mut h = Harness::with_bars();
    let s = two_tabs(&mut h);
    h.command(Command::MuteTab);
    tick(&mut h);
    report(
        &mut h,
        s[0],
        ProgramState::Blocked,
        Some("Allow edit?"),
        None,
    );
    report(&mut h, s[1], ProgramState::Working, None, Some(40));
    let c = cells(&mut h);
    let (i, side) = h.core(|core| {
        let list = core.side_list();
        let i = list
            .sections
            .iter()
            .position(|s| Some(&s.path) == core.layout.selected.as_ref())
            .unwrap();
        (
            i,
            twenty2nd_gpui::tab_status::side_rows(core, &list).swap_remove(i),
        )
    });
    assert_eq!(side.len(), 2);
    for (i, (row, cell)) in side.iter().zip(&c).enumerate() {
        assert_eq!(row.msg.is_some(), cell.blocked, "tab {i}");
        if let Some(m) = &row.msg {
            assert_eq!(m, &cell.full, "tab {i}");
        }
        assert_eq!(row.progress, cell.progress, "tab {i}");
        assert_eq!(row.still, cell.still, "tab {i}");
        assert_eq!(row.muted, cell.muted, "tab {i}");
    }
    assert_eq!(side[0].msg.as_deref(), Some("Allow edit?"));
    assert_eq!(side[1].progress, Some(40));
    assert!(side[1].still && side[1].muted, "the watched, muted tab");
    let at = |what: &str, j: usize| -> &'static str {
        Box::leak(format!("{what}:{i}:{j}").into_boxed_str())
    };
    assert!(h.has_element(at("side-tab", 0)) && h.has_element(at("side-tab", 1)));
    assert!(h.has_element(at("side-tab-muted", 1)));
    assert!(!h.has_element(at("side-tab-muted", 0)));
    assert!(
        h.has_element(at("side-tab-pie", 1)),
        "the progress tab's pie"
    );
}

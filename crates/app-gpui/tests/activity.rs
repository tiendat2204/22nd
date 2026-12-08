//! G7: the sidebar's Activity mode through the whole shell. ⌘. swaps the worktree list for
//! the panes that need you (blocked, error, done, working), click or Enter focuses a pane
//! in whatever worktree and stays in the mode, ↑ ↓ move, Esc leaves it (and never reaches a
//! terminal); the sidebar's head and footer stay. Reports come from the fake backend.

mod support;

use std::path::{Path, PathBuf};
use std::time::Duration;

use support::{sel, Harness};
use twenty2nd_core::fake_backend::Call;
use twenty2nd_core::workspace::pane_status::PaneStatus;
use twenty2nd_gpui::activity_view::EMPTY_TEXT;
use twenty2nd_proto::{ProgramState, ProgramView, SessionId, SessionReport};

fn report(state: ProgramState, msg: Option<&str>) -> SessionReport {
    SessionReport {
        program: Some(ProgramView {
            state,
            kind: None,
            progress: None,
            app: None,
            title: None,
            msg: msg.map(str::to_owned),
        }),
        cwd: None,
    }
}

fn rig() -> Harness {
    let mut h = Harness::new();
    h.open_rig();
    h
}

fn mode(h: &mut Harness) -> bool {
    h.core(|c| c.activity_mode())
}

fn focused(h: &mut Harness) -> (PathBuf, SessionId) {
    h.core(|c| {
        (
            c.layout.selected.clone().unwrap(),
            c.focused_pane_session().unwrap(),
        )
    })
}

fn select(h: &mut Harness, path: &str) {
    h.core_mut(|c| c.select(Path::new(path)));
    h.wait_core("the worktree's shell", |c| c.pending_spawns.is_empty());
    h.settle();
}

fn set(h: &mut Harness, id: SessionId, state: ProgramState, msg: Option<&str>) {
    h.backend().set_report(id, report(state, msg));
}

fn wait_status(h: &mut Harness, id: SessionId, want: PaneStatus) {
    h.wait_core("the report lands", move |c| {
        c.pane_statuses.get(&id) == Some(&want)
    });
    h.settle();
}

/// Bytes written to any PTY.
fn writes(h: &Harness) -> Vec<Vec<u8>> {
    h.backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Write(_, b) => Some(b),
            _ => None,
        })
        .collect()
}

fn row(id: SessionId) -> &'static str {
    sel(format!("activity-row:{id}"))
}

/// `/r/app`'s shell `a` blocked, `/r/app-x`'s shell `b` (selected, focused) working.
fn two_worktrees() -> (Harness, SessionId, SessionId) {
    let mut h = rig();
    let (_, a) = focused(&mut h);
    select(&mut h, "/r/app-x");
    let (_, b) = focused(&mut h);
    assert_ne!(a, b);
    set(&mut h, a, ProgramState::Blocked, Some("Allow Bash?"));
    set(&mut h, b, ProgramState::Working, None);
    wait_status(&mut h, a, PaneStatus::Waiting);
    wait_status(&mut h, b, PaneStatus::Running);
    (h, a, b)
}

#[test]
fn cmd_period_toggles_activity() {
    let mut h = rig();
    assert!(h.has_element("side-list"));
    h.keys("cmd-.");
    assert!(mode(&mut h), "⌘. enters");
    assert!(h.has_element("activity"));
    assert!(
        !h.has_element("side-list"),
        "the worktree list is swapped out"
    );
    assert!(h.has_element("side-head"), "the head stays");
    assert!(h.has_element("side-foot"), "the footer stays");
    h.keys("cmd-.");
    assert!(!mode(&mut h), "⌘. again leaves");
    assert!(!h.has_element("activity"));
    assert!(h.has_element("side-list"));
    assert!(writes(&h).is_empty(), "no key reached a terminal");
}

#[test]
fn rows_ordered_by_urgency() {
    let (mut h, a, b) = two_worktrees();
    // A second tab in `/r/app-x` whose shell errors.
    h.command(twenty2nd_core::commands::Command::NewTab);
    h.wait_core("the tab's shell", |c| c.pending_spawns.is_empty());
    h.settle();
    let (_, e) = focused(&mut h);
    set(&mut h, e, ProgramState::Error, Some("boom"));
    wait_status(&mut h, e, PaneStatus::Error);
    // Watch `b` again so `e`'s Error is the only change.
    h.command(twenty2nd_core::commands::Command::SelectTab(0));
    h.keys("cmd-.");
    let y = |h: &mut Harness, id| h.bounds_of(row(id)).origin.y;
    let (ya, ye, yb) = (y(&mut h, a), y(&mut h, e), y(&mut h, b));
    assert!(
        ya < ye && ye < yb,
        "blocked, error, working: {ya:?} {ye:?} {yb:?}"
    );
    let order: Vec<SessionId> = h.core(|c| {
        c.activity_list(0.0)
            .iter()
            .map(|r| r.item.session)
            .collect()
    });
    assert_eq!(order, [a, e, b]);
}

/// Wait (real time, ≤ 15 s) until the PTYs have seen at least one write; all of them.
fn wait_writes(h: &mut Harness) -> Vec<Vec<u8>> {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while writes(h).is_empty() && std::time::Instant::now() < deadline {
        h.advance_synced(Duration::from_millis(5));
    }
    writes(h)
}

/// Writes to `id`'s PTY so far.
fn writes_to(h: &Harness, id: SessionId) -> Vec<u8> {
    h.backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Write(s, b) if s == id => Some(b),
            _ => None,
        })
        .flatten()
        .collect()
}

/// Type `s` and wait until `id`'s PTY has it.
fn type_into(h: &mut Harness, s: &str, id: SessionId) {
    let before = writes_to(h, id).len();
    h.type_text(s);
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while writes_to(h, id).len() < before + s.len() && std::time::Instant::now() < deadline {
        h.advance_synced(Duration::from_millis(5));
    }
    assert!(
        writes_to(h, id).ends_with(s.as_bytes()),
        "{s:?} typed into session {id}"
    );
}

/// Enter (and a click on a row) jumps to the pane in whatever worktree and hands it the
/// keys, so a blocked prompt can be answered at once; the mode stays; ⌘. or a press on the
/// list gives the list the keys back.
#[test]
fn enter_focuses_pane_across_worktrees() {
    let (mut h, a, b) = two_worktrees();
    assert_eq!(focused(&mut h), (PathBuf::from("/r/app-x"), b));
    h.keys("cmd-.");
    assert_eq!(h.core(|c| c.activity_highlight()), Some(a), "top row");
    h.keys("enter");
    assert_eq!(focused(&mut h), (PathBuf::from("/r/app"), a));
    assert!(mode(&mut h), "still in Activity");
    assert!(writes(&h).is_empty(), "Enter itself reached no terminal");
    type_into(&mut h, "y", a);
    // ⌘. in the mode gives the list the keys back (it does not leave).
    h.keys("cmd-.");
    assert!(mode(&mut h));
    h.keys("down");
    assert_eq!(h.core(|c| c.activity_highlight()), Some(b));
    h.keys("enter");
    assert_eq!(focused(&mut h), (PathBuf::from("/r/app-x"), b));
    type_into(&mut h, "x", b);
    // A click on a row does the same as Enter.
    h.click_on(row(a));
    assert_eq!(focused(&mut h), (PathBuf::from("/r/app"), a));
    assert!(mode(&mut h));
    type_into(&mut h, "z", a);
    // A press on the list (not a row) gives it the keys.
    h.click_on("activity-head");
    h.keys("down");
    assert_eq!(h.core(|c| c.activity_highlight()), Some(b));
    assert_eq!(writes_to(&h, a), b"yz");
    assert_eq!(writes_to(&h, b), b"x");
}

#[test]
fn esc_leaves_activity_mode() {
    let (mut h, _a, b) = two_worktrees();
    h.keys("cmd-.");
    assert!(mode(&mut h));
    h.keys("escape");
    assert!(!mode(&mut h), "Esc leaves");
    assert!(h.has_element("side-list"));
    assert!(writes(&h).is_empty(), "that Esc never reached a terminal");
    // The keyboard is back on the focused pane: typing goes to it.
    h.type_text("x");
    let w = wait_writes(&mut h);
    assert_eq!(w.concat(), b"x", "typed into the pane");
    assert_eq!(focused(&mut h).1, b);
    // A second Esc does nothing more to the shell (the mode stays off).
    h.keys("escape");
    assert!(!mode(&mut h));
}

/// In the mode, a click on a terminal gives it the keys: Esc then goes to its program and
/// the mode stays.
#[test]
fn esc_reaches_the_terminal_after_a_terminal_click() {
    let (mut h, _a, b) = two_worktrees();
    h.keys("cmd-.");
    let pane = h
        .frame()
        .panes
        .iter()
        .find(|p| p.session == b)
        .expect("b is drawn")
        .body;
    h.click_rect(pane);
    h.keys("escape");
    let w = wait_writes(&mut h);
    assert_eq!(w.concat(), b"\x1b", "Esc went to the terminal");
    assert!(mode(&mut h), "the mode stays");
}

/// ⌘. while the launcher has the keys: the mode is on but the list waits; once the launcher
/// closes the list has them.
#[test]
fn list_takes_the_keys_once_the_launcher_closes() {
    let (mut h, a, b) = two_worktrees();
    h.keys("cmd-t");
    assert!(h.core(|c| c.launcher.is_some()));
    // The palette's "Show or hide activity" (the chord is held while the launcher is open).
    h.core_mut(|c| c.toggle_activity());
    assert!(mode(&mut h));
    h.keys("escape");
    assert!(h.core(|c| c.launcher.is_none()), "Esc closed the launcher");
    assert_eq!(h.core(|c| c.activity_highlight()), Some(a));
    h.keys("down");
    assert_eq!(
        h.core(|c| c.activity_highlight()),
        Some(b),
        "the list has the keys"
    );
    assert!(writes(&h).is_empty());
}

/// ⌘B hides the sidebar in the mode; ⌘. shows it again instead of leaving. Leaving hides a
/// sidebar the mode showed; the user's ⌘B choice is what the layout keeps.
#[test]
fn cmd_period_unhides_a_sidebar_hidden_in_the_mode() {
    use twenty2nd_core::commands::Command;
    let mut h = rig();
    h.command(Command::ToggleSidebar);
    assert!(h.core(|c| c.sidebar_hidden()));
    h.keys("cmd-.");
    assert!(mode(&mut h));
    assert!(h.has_element("activity"), "shown for the mode");
    assert!(h.core(|c| c.layout.sidebar_hidden), "not saved as shown");
    h.command(Command::ToggleSidebar);
    assert!(!h.has_element("activity"));
    h.keys("cmd-.");
    assert!(mode(&mut h), "⌘. shows it, not leaves");
    assert!(h.has_element("activity"));
    h.keys("escape");
    assert!(!mode(&mut h));
    assert!(h.core(|c| c.sidebar_hidden()), "hidden again");
}

/// ↓ through a list taller than the sidebar keeps the highlight on screen.
#[test]
fn highlight_scrolls_into_view() {
    use twenty2nd_core::commands::Command;
    let mut h = rig();
    h.resize(1280.0, 420.0);
    let mut ids = Vec::new();
    for _ in 0..12 {
        h.command(Command::NewTab);
        h.wait_core("the tab's shell", |c| c.pending_spawns.is_empty());
        h.settle();
        ids.push(focused(&mut h).1);
    }
    for id in &ids {
        set(&mut h, *id, ProgramState::Blocked, Some("Allow?"));
    }
    let last = *ids.last().unwrap();
    wait_status(&mut h, last, PaneStatus::Waiting);
    h.keys("cmd-.");
    for _ in 0..ids.len() {
        h.keys("down");
    }
    let hl = h.core(|c| c.activity_highlight()).unwrap();
    let list = h.bounds_of("activity-list");
    let r = h.bounds_of(row(hl));
    assert!(
        r.origin.y >= list.origin.y
            && r.origin.y + r.size.height <= list.origin.y + list.size.height + gpui::px(0.5),
        "highlighted row {r:?} inside the list {list:?}"
    );
}

#[test]
fn empty_state_text() {
    assert_eq!(EMPTY_TEXT, "Nothing needs you");
    let mut h = rig();
    h.keys("cmd-.");
    assert!(h.has_element("activity-empty"));
    let (_, a) = focused(&mut h);
    assert!(!h.has_element(row(a)), "an idle shell is not listed");
    set(&mut h, a, ProgramState::Blocked, Some("Allow?"));
    wait_status(&mut h, a, PaneStatus::Waiting);
    assert!(h.has_element(row(a)));
    assert!(!h.has_element("activity-empty"));
}

/// In Activity mode with a blocked row (static mark) and nothing changing: no frame.
#[test]
fn activity_idle_renders_flat() {
    let mut h = rig();
    let (_, a) = focused(&mut h);
    select(&mut h, "/r/app-x");
    set(&mut h, a, ProgramState::Blocked, Some("Allow Bash?"));
    wait_status(&mut h, a, PaneStatus::Waiting);
    h.keys("cmd-.");
    assert!(h.has_element(row(a)));
    h.settle();
    h.settle();
    let renders = h.render_count();
    let shell = h.shell_renders();
    for _ in 0..50 {
        h.advance_synced(Duration::from_millis(100));
    }
    assert_eq!(h.render_count(), renders, "no repaint while idle");
    assert_eq!(h.shell_renders(), shell);
}

#[test]
fn activity_pairs_meet_4_5() {
    use twenty2nd_design::theme::{contrast, dark, light};
    for theme in [dark(), light()] {
        let pairs = twenty2nd_gpui::activity_view::contrast_pairs(theme);
        let names: Vec<&str> = pairs.iter().map(|p| p.0).collect();
        assert_eq!(
            names,
            [
                "activity caption",
                "activity esc hint",
                "activity place",
                "activity place hovered",
                "activity place highlighted",
                "activity message",
                "activity message hovered",
                "activity message highlighted",
                "activity age",
                "activity age hovered",
                "activity age highlighted",
                "activity empty",
            ],
            "every Activity text pair is listed"
        );
        for (name, text, bg) in pairs {
            let ratio = contrast(text, bg);
            assert!(ratio >= 4.5, "{} {name}: {ratio:.2}", theme.name);
        }
    }
}

/// In Activity mode the watched pane's Running row (and the Running count) stand still: no
/// spinner frames while it is the only Running pane. Another Running pane's row spins.
#[test]
fn watched_running_row_requests_no_spinner_frames() {
    use twenty2nd_gpui::kit::spinner::Spinner;
    let mut h = rig();
    let (_, a) = focused(&mut h);
    select(&mut h, "/r/app-x");
    let (_, b) = focused(&mut h);
    set(&mut h, b, ProgramState::Working, None);
    wait_status(&mut h, b, PaneStatus::Running);
    h.keys("cmd-.");
    assert!(h.has_element(row(b)));
    // The 10 s session refresh is drained first; one redraw is allowed for a pump turn.
    h.settle();
    h.advance_synced(Duration::from_secs(11));
    h.settle();
    assert_eq!(h.read_global(|s: &Spinner| s.wants_frame()), None);
    let n = h.render_count();
    h.advance(Duration::from_secs(2));
    let quiet = h.render_count() - n;
    assert!(quiet <= 1, "no spinner frames for 2 s: {quiet} renders");
    // A Running pane in the other worktree is not watched: its row spins.
    set(&mut h, a, ProgramState::Working, None);
    wait_status(&mut h, a, PaneStatus::Running);
    let n = h.render_count();
    h.advance(Duration::from_millis(500));
    assert!(
        h.render_count() - n >= 5,
        "the unwatched row's spinner turns: {}",
        h.render_count() - n
    );
}

/// G36: ⌘. in the mode while CHANGES holds the keys leaves the mode (the list cannot take
/// them now); once CHANGES closes, the keys go back to the pane, not to the list.
#[test]
fn cmd_period_leaves_the_mode_while_changes_holds_the_keys() {
    use twenty2nd_core::commands::Command;
    let (mut h, _a, b) = two_worktrees();
    h.keys("cmd-.");
    assert!(mode(&mut h));
    h.command(Command::ToggleChanges);
    assert!(h.core(|c| c.changes.is_some()), "CHANGES is open");
    h.keys("cmd-.");
    assert!(!mode(&mut h), "⌘. leaves the mode under CHANGES");
    assert!(h.has_element("side-list"));
    assert!(h.core(|c| c.changes.is_some()), "CHANGES stays");
    h.keys("escape");
    assert!(h.core(|c| c.changes.is_none()), "Esc closed CHANGES");
    assert!(!mode(&mut h));
    // The keyboard is back on the focused pane: typing goes to it.
    type_into(&mut h, "x", b);
}

/// The Activity list alone, its spinner driven like the root view's.
struct ListHost {
    rows: Vec<twenty2nd_core::models::activity::ActivityRow>,
    focus: gpui::FocusHandle,
}

impl gpui::Render for ListHost {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use twenty2nd_gpui::kit::spinner::{self, Spinner};
        spinner::drive(cx);
        let phase = cx
            .default_global::<Spinner>()
            .phase(std::time::Instant::now());
        let theme = twenty2nd_design::theme::t();
        twenty2nd_gpui::activity_view::render(
            &twenty2nd_core::models::sidebar::SidebarModel::default(),
            &twenty2nd_gpui::sidebar::SidebarState::default(),
            theme,
            std::rc::Rc::new(|_, _, _| {}),
            theme.bg,
            twenty2nd_gpui::activity_view::ActivityList {
                rows: self.rows.clone(),
                highlight: None,
                focus: self.focus.clone(),
                on: std::rc::Rc::new(|_, _, _| {}),
                phase,
                watched: None,
                still: Default::default(),
                scroll: gpui::ScrollHandle::new(),
            },
        )
    }
}

/// G37: a Running row whose program reports progress draws the static pie (no spinner
/// frames), as its tab does; without progress it spins.
#[test]
fn running_row_with_progress_draws_the_pie() {
    use gpui::AppContext as _;
    use twenty2nd_core::models::activity::{ActivityItem, ActivityRow};
    use twenty2nd_core::workspace::panes::PaneId;
    use twenty2nd_gpui::kit::spinner::Spinner;
    let row = |progress| ActivityRow {
        item: ActivityItem {
            worktree: PathBuf::from("/r/app"),
            worktree_label: "main".into(),
            tab_label: "1:zsh".into(),
            pane: PaneId(1),
            session: 7,
            status: PaneStatus::Running,
            msg: None,
            since: None,
            progress,
        },
        age: String::new(),
    };
    let mut h = Harness::new();
    let host = h.mount(move |_, cx| {
        cx.new(|cx| ListHost {
            rows: vec![row(Some(40))],
            focus: cx.focus_handle(),
        })
    });
    h.activate_window();
    assert!(h.has_element(sel("activity-row:7".to_owned())));
    assert_eq!(
        h.read_global(|s: &Spinner| s.wants_frame()),
        None,
        "the pie asks for no frames"
    );
    // Without progress: the spinner.
    h.update_entity(&host, |v, _, cx| {
        v.rows = vec![row(None)];
        cx.notify();
    });
    h.advance(Duration::from_millis(60));
    assert_eq!(
        h.read_global(|s: &Spinner| s.wants_frame()),
        Some(Duration::from_millis(50)),
        "a Running row without progress spins"
    );
}

/// G11: the title row's eye shows the blue dot while some activity is unseen (here `/r/app`
/// blocked while `/r/app-x` is watched) and loses it once that pane is seen.
#[test]
fn title_eye_dot_until_the_activity_is_seen() {
    let (mut h, _a, _b) = two_worktrees();
    let dot = |h: &mut Harness| h.layout().title_tools.unwrap().tools[0].dot;
    assert!(dot(&mut h), "a blocked pane nobody looked at");
    select(&mut h, "/r/app");
    assert!(!dot(&mut h), "seen once focused");
    select(&mut h, "/r/app-x");
    assert!(!dot(&mut h), "stays seen");
}

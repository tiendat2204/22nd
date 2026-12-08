//! The quick-open launcher through the whole shell: it opens from ⇧⌘P (Rex keys, batch 2;
//! before: ⌘T and ⌘K), ⌘K as the worktree picker, and the `+`, hangs
//! under the focused group, filters across worktrees, spawns in the focused group, runs agents
//! with a chosen account and keeps every key out of the terminals. Twins of egui's
//! `launcher_tests.rs` and `fix_tests.rs` (same names). Nothing here starts a real claude or
//! codex: sessions are the fake backend's, accounts live in a temp home.

mod support;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::{lock, Call};
use twenty2nd_core::geom::Rect;
use twenty2nd_core::launcher::{Quick, Row, Section, Target};
use twenty2nd_core::workspace::groups::GroupId;
use twenty2nd_proto::{AgentKind, AgentState, SessionId};

fn open(h: &mut Harness) -> bool {
    h.core(|c| c.launcher.is_some())
}

fn rows(h: &mut Harness) -> Vec<Row> {
    h.core(|c| c.launcher_rows())
}

fn selected_target(h: &mut Harness) -> Target {
    let rows = rows(h);
    let sel = h.core(|c| c.launcher.as_ref().expect("launcher open").selected());
    rows[sel].entry.target.clone()
}

fn query(h: &mut Harness) -> String {
    h.core(|c| {
        c.launcher
            .as_ref()
            .expect("launcher open")
            .query()
            .to_owned()
    })
}

fn spawns(h: &Harness) -> usize {
    h.backend()
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::Spawn(_)))
        .count()
}

fn writes(h: &Harness) -> Vec<(SessionId, Vec<u8>)> {
    h.backend()
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Write(id, b) => Some((id, b)),
            _ => None,
        })
        .collect()
}

fn selected_wt(h: &mut Harness) -> std::path::PathBuf {
    h.core(|c| c.layout.selected.clone().unwrap())
}

fn focused_group(h: &mut Harness) -> GroupId {
    h.core(|c| {
        let sel = c.layout.selected.clone().unwrap();
        c.layout.worktrees[&sel].focused
    })
}

fn tab_count(h: &mut Harness) -> usize {
    h.core(|c| {
        let sel = c.layout.selected.clone().unwrap();
        c.layout.worktrees[&sel].tabs().count()
    })
}

/// The focused group's `+` plate as last drawn.
fn plate(h: &mut Harness) -> Rect {
    let g = focused_group(h);
    h.button(&format!("bar-new-{}", g.0))
}

/// The popup as last drawn.
fn popup(h: &mut Harness) -> Rect {
    let shell = h.shell();
    let l = h.read_entity(&shell, |s| s.launcher().clone());
    h.read_entity(&l, |l| l.rects().0)
}

fn field_focused(h: &mut Harness) -> bool {
    let shell = h.shell();
    let l = h.read_entity(&shell, |s| s.launcher().clone());
    let field = h.read_entity(&l, |l| l.field().clone());
    h.with_window(|window, cx| field.read(cx).focus_handle().is_focused(window))
}

fn rig() -> Harness {
    let mut h = Harness::new();
    h.open_rig();
    h
}

/// The rig in the Above layout: the bars' `+` plates the launcher hangs under (the gpui
/// default, Left, draws no bars; Rex UI G1).
fn bars_rig() -> Harness {
    let mut h = Harness::with_bars();
    h.open_rig();
    h
}

fn split_group(h: &mut Harness) {
    h.command(Command::SplitGroupRight);
    h.wait_core("the new group's shell", |c| c.pending_spawns.is_empty());
    h.settle();
}

fn set_info(h: &mut Harness, id: SessionId, f: impl Fn(&mut twenty2nd_proto::SessionInfo)) {
    if let Some(i) = lock(&h.backend().infos).get_mut(&id) {
        f(i);
    }
    h.core_mut(|c| {
        if let Some(i) = c.infos.get_mut(&id) {
            f(i);
        }
    });
}

fn set_agent(h: &mut Harness, id: SessionId, agent: AgentKind) {
    set_info(h, id, |i| {
        i.status = twenty2nd_proto::AgentStatus {
            agent: Some(agent),
            state: AgentState::Running,
            attention: false,
        }
    });
}

/// The focused session of the selected worktree's focused group.
fn focused_session(h: &mut Harness) -> SessionId {
    h.core(|c| {
        let sel = c.layout.selected.clone().unwrap();
        let wt = &c.layout.worktrees[&sel];
        wt.active_tab().unwrap().focused_session().unwrap()
    })
}

fn select(h: &mut Harness, path: &str) {
    h.core_mut(|c| c.select(Path::new(path)));
    h.wait_core("the worktree's shell", |c| c.pending_spawns.is_empty());
    h.settle();
}

/// Rex keys (batch 2): ⇧⌘P opens the palette (the full launcher), ⌘K the worktree picker;
/// each chord toggles its own closed and closes the other; Esc closes; the `+` opens it hung
/// under its plate. (Ported from ⌘T / ⌘K, which both opened the launcher.)
#[test]
fn cmd_t_cmd_k_and_plus_open_it_and_esc_closes_it() {
    let mut h = bars_rig();
    let picker = |h: &mut Harness| h.core(|c| c.launcher.as_ref().is_some_and(|l| l.is_picker()));
    assert!(!open(&mut h));
    h.keys("cmd-shift-p");
    assert!(open(&mut h), "⇧⌘P");
    assert!(!picker(&mut h), "the palette");
    assert!(field_focused(&mut h), "the field has the keys");
    h.keys("escape");
    assert!(!open(&mut h), "Esc");
    h.keys("cmd-k");
    assert!(open(&mut h), "⌘K");
    assert!(picker(&mut h), "the worktree picker");
    assert!(field_focused(&mut h), "the picker's field has the keys");
    h.keys("escape");
    assert!(!open(&mut h));
    // ⇧⌘P and ⌘K toggle it closed; no new tab came of it.
    h.keys("cmd-shift-p");
    h.keys("cmd-shift-p");
    assert!(!open(&mut h), "⇧⌘P closes it");
    h.keys("cmd-k");
    h.keys("cmd-k");
    assert!(!open(&mut h), "⌘K closes it");
    h.keys("cmd-shift-p");
    h.keys("cmd-k");
    assert!(!open(&mut h), "either closes it");
    // ⌘T while it is open does nothing (the launcher keeps the keys).
    h.keys("cmd-shift-p");
    h.keys("cmd-t");
    assert!(open(&mut h), "⌘T leaves it open");
    h.keys("escape");
    // The `+`: opens it, hung under the plate, and a second click closes it.
    let p = plate(&mut h);
    h.click_rect(p);
    assert!(open(&mut h), "+ click");
    let top = popup(&mut h);
    assert!(top.min.y >= p.max.y, "under the plus: {top:?} vs {p:?}");
    assert!(
        (top.min.x - p.min.x).abs() < 1.0,
        "left-aligned to the plus"
    );
    assert!(h.has_element("launcher"));
    h.click_rect(p);
    assert!(!open(&mut h), "second click closes");
    assert!(!h.has_element("launcher"));
    assert_eq!(tab_count(&mut h), 1);
}

#[test]
fn cmd_t_hangs_under_the_focused_groups_plus() {
    let mut h = bars_rig();
    split_group(&mut h);
    let p = plate(&mut h);
    h.keys("cmd-shift-p");
    let top = popup(&mut h);
    assert!(top.min.y >= p.max.y, "{top:?} vs {p:?}");
    // The right group's plus is near the screen edge: the popup stays on screen.
    assert!(top.max.x <= 1280.0, "{top:?}");
    assert!(
        top.min.x > 400.0,
        "under the right group's plus, not the left's: {top:?}"
    );
}

#[test]
fn an_outside_click_and_a_dialog_close_it() {
    let mut h = rig();
    h.keys("cmd-shift-p");
    assert!(open(&mut h));
    h.click(700.0, 500.0);
    assert!(!open(&mut h), "outside click");
    // A click inside keeps it.
    h.keys("cmd-shift-p");
    let r = popup(&mut h);
    h.click(r.center().x, r.min.y + 4.0);
    assert!(open(&mut h), "a click on the popup keeps it");
    h.keys("escape");
    h.keys("cmd-shift-p");
    h.deactivate_window();
    assert!(!open(&mut h), "window lost focus");
    h.set_window_active(true);
    h.keys("cmd-shift-p");
    assert!(open(&mut h));
    h.core_mut(|c| c.open_add_repo());
    assert!(!open(&mut h), "a dialog took the keyboard");
}

#[test]
fn typing_filters_tabs_worktrees_and_commands_across_worktrees() {
    // Groups: Above (Left keeps one tab list, Rex tabs G20).
    let mut h = bars_rig();
    // A Claude tab in the other worktree.
    select(&mut h, "/r/app-x");
    let session = focused_session(&mut h);
    set_agent(&mut h, session, AgentKind::Claude);
    select(&mut h, "/r/app");
    h.keys("cmd-shift-p");
    assert_eq!(rows(&mut h).len(), 1, "empty query: quick open only");
    h.type_text("cla");
    let r = rows(&mut h);
    let tabs: Vec<_> = r.iter().filter(|r| r.section == Section::Tabs).collect();
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].entry.label, "claude");
    assert_eq!(
        tabs[0].entry.detail, "app:x",
        "the tab lives in the other worktree"
    );
    // The best match is pre-selected: the open tab, not a command.
    assert!(matches!(selected_target(&mut h), Target::Tab { .. }));
    // Worktrees and commands are searched too.
    h.keys("escape");
    h.keys("cmd-shift-p");
    h.type_text("x");
    assert!(rows(&mut h)
        .iter()
        .any(|r| r.section == Section::Worktrees && r.entry.label == "x"));
    h.keys("escape");
    h.keys("cmd-shift-p");
    h.type_text("split group");
    assert!(rows(&mut h)
        .iter()
        .any(|r| r.entry.target == Target::Command(Command::SplitGroupRight)));
    // Enter runs the command: a second group appears.
    h.keys("enter");
    h.settle();
    assert!(!open(&mut h));
    assert_eq!(h.groups().len(), 2);
}

#[test]
fn enter_on_terminal_spawns_one_shell_in_the_focused_group() {
    let mut h = rig();
    split_group(&mut h);
    let focused = focused_group(&mut h);
    let (before_spawns, before_tabs) = (spawns(&h), tab_count(&mut h));
    let before_writes = writes(&h).len();
    h.keys("cmd-shift-p");
    assert!(matches!(
        selected_target(&mut h),
        Target::Quick(Quick::Terminal)
    ));
    h.keys("enter");
    h.wait_core("the shell", |c| c.pending_spawns.is_empty());
    h.settle();
    assert!(!open(&mut h));
    assert_eq!(spawns(&h), before_spawns + 1, "exactly one shell");
    assert_eq!(tab_count(&mut h), before_tabs + 1);
    assert_eq!(focused_group(&mut h), focused);
    let (active, len) = h.core(|c| {
        let sel = c.layout.selected.clone().unwrap();
        let g = c.layout.worktrees[&sel].group(focused).unwrap();
        (g.active, g.tabs.len())
    });
    assert_eq!(active, len - 1, "the new tab is focused in that group");
    assert_eq!(
        writes(&h).len(),
        before_writes,
        "a plain shell types nothing"
    );
}

#[test]
fn enter_in_the_same_frame_as_typing_acts_on_the_new_rows() {
    // Groups: Above (Left keeps one tab list, Rex tabs G20).
    let mut h = bars_rig();
    h.keys("cmd-shift-p");
    // The query and Enter in one go, before anything is drawn: Enter acts on the rows
    // ranked for "split group", not on the empty query's Terminal row.
    h.with_window(|window, cx| {
        for k in ["s", "p", "l", "i", "t", "space", "g", "r", "o", "u", "p"] {
            window.dispatch_keystroke(gpui::Keystroke::parse(k).unwrap(), cx);
        }
        window.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx);
    });
    h.settle();
    assert!(!open(&mut h));
    assert_eq!(h.groups().len(), 2, "the command ran, not a new tab");
    assert_eq!(tab_count(&mut h), 2, "one tab per group");
}

#[test]
fn only_installed_tools_are_offered() {
    let mut h = rig();
    h.keys("cmd-shift-p");
    let labels: Vec<String> = rows(&mut h).iter().map(|r| r.entry.label.clone()).collect();
    assert_eq!(labels, ["Terminal"]);
    // ⌘⌥T with Claude missing says so and starts nothing.
    h.keys("escape");
    let before = spawns(&h);
    h.keys("cmd-alt-t");
    h.settle();
    assert_eq!(spawns(&h), before);
    let message = h.core(|c| c.message.clone());
    assert_eq!(message.as_deref(), Some("claude is not installed"));
}

#[test]
fn picking_a_tab_or_worktree_focuses_it() {
    // Groups: Above (Left keeps one tab list, Rex tabs G20).
    let mut h = bars_rig();
    // /r/app-x: two groups; the right one's tab is called `zeta`.
    select(&mut h, "/r/app-x");
    split_group(&mut h);
    let right = focused_group(&mut h);
    let zeta = focused_session(&mut h);
    set_info(&mut h, zeta, |i| i.title = Some("zeta".into()));
    // Back to the left group, then to the other worktree.
    h.command(Command::FocusPrevGroup);
    assert_ne!(focused_group(&mut h), right);
    select(&mut h, "/r/app");
    h.keys("cmd-shift-p");
    h.type_text("zeta");
    assert!(matches!(selected_target(&mut h), Target::Tab { .. }));
    h.keys("enter");
    assert!(!open(&mut h));
    assert_eq!(selected_wt(&mut h), Path::new("/r/app-x"));
    assert_eq!(focused_group(&mut h), right, "the group switched");
    assert_eq!(focused_session(&mut h), zeta);
    // A worktree row selects the worktree (typed query: its branch).
    h.keys("cmd-shift-p");
    h.type_text("main");
    assert!(matches!(selected_target(&mut h), Target::Worktree(_)));
    h.keys("enter");
    assert_eq!(selected_wt(&mut h), Path::new("/r/app"));
    // A click on a row picks it too.
    h.keys("cmd-shift-p");
    h.type_text("zeta");
    h.click_on("launcher-row-0");
    assert!(!open(&mut h));
    assert_eq!(selected_wt(&mut h), Path::new("/r/app-x"));
}

/// G15 (Rex's ⌘K Change Session…): ⌘K opens the launcher as the worktree picker: its field
/// says "Filter or create…", no section captions, every worktree followed by its tabs, the
/// current worktree marked ✓ and highlighted, New worktree ⌘N last. Typing a tab's name and
/// Enter shows that tab (in the other worktree); typing a worktree's branch and Enter selects
/// it; a click on a row picks it. No key reaches a PTY.
#[test]
fn cmd_k_picker_selects_a_worktree_and_a_tab() {
    use twenty2nd_core::launcher::CURRENT_MARK;
    let mut h = rig();
    select(&mut h, "/r/app-x");
    let zeta = focused_session(&mut h);
    set_info(&mut h, zeta, |i| i.title = Some("zeta".into()));
    select(&mut h, "/r/app");
    let before = writes(&h);
    h.keys("cmd-k");
    assert!(open(&mut h));
    assert!(h.core(|c| c.launcher.as_ref().unwrap().is_picker()));
    assert!(field_focused(&mut h));
    let shell = h.shell();
    let l = h.read_entity(&shell, |s| s.launcher().clone());
    let field = h.read_entity(&l, |l| l.field().clone());
    let placeholder = h.read_entity(&field, |f| f.placeholder().to_owned());
    assert_eq!(placeholder, twenty2nd_gpui::launcher::PICKER_PLACEHOLDER);
    let rs = rows(&mut h);
    for s in [Section::Worktrees, Section::Tabs, Section::Commands] {
        assert!(
            !h.has_element(format!("launcher-head-{}", s.title()).leak()),
            "no {s:?} caption"
        );
    }
    let wts: Vec<_> = rs
        .iter()
        .filter_map(|r| match &r.entry.target {
            Target::Worktree(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(wts, h.core(|c| c.worktree_order()), "sidebar order");
    let cur = rs
        .iter()
        .position(|r| r.entry.target == Target::Worktree("/r/app".into()))
        .unwrap();
    assert_eq!(rs[cur].entry.hint, CURRENT_MARK);
    assert!(
        matches!(rs[cur + 1].entry.target, Target::Tab { ref worktree, .. } if worktree == Path::new("/r/app"))
    );
    assert_eq!(selected_target(&mut h), Target::Worktree("/r/app".into()));
    assert_eq!(
        rs.last().unwrap().entry.target,
        Target::Command(Command::NewWorktree)
    );
    // A tab of the other worktree, by its name.
    h.type_text("zeta");
    assert!(matches!(selected_target(&mut h), Target::Tab { .. }));
    h.keys("enter");
    assert!(!open(&mut h));
    assert_eq!(selected_wt(&mut h), Path::new("/r/app-x"));
    assert_eq!(focused_session(&mut h), zeta);
    // A worktree, by its branch.
    h.keys("cmd-k");
    h.type_text("main");
    assert_eq!(selected_target(&mut h), Target::Worktree("/r/app".into()));
    h.keys("enter");
    assert_eq!(selected_wt(&mut h), Path::new("/r/app"));
    // A click on a row picks it.
    h.keys("cmd-k");
    h.type_text("zeta");
    let i = rows(&mut h)
        .iter()
        .position(|r| matches!(r.entry.target, Target::Tab { .. }))
        .unwrap();
    h.click_on(format!("launcher-row-{i}").leak());
    assert!(!open(&mut h));
    assert_eq!(selected_wt(&mut h), Path::new("/r/app-x"));
    h.settle();
    assert_eq!(writes(&h), before, "no key reached a PTY");
}

#[test]
fn typing_never_reaches_the_pty_and_ime_works() {
    let mut h = rig();
    let mark = h.backend().calls().len();
    h.keys("cmd-shift-p");
    h.type_text("hello");
    // Telex: a composed character arrives as an IME commit.
    h.ime(&["e"], "\u{ea}");
    assert_eq!(query(&mut h), "hello\u{ea}");
    // Keys and shortcuts never leave the launcher either.
    h.keys("a ctrl-c pageup cmd-d");
    assert_eq!(query(&mut h), "hello\u{ea}a");
    assert!(
        !h.backend().calls()[mark..]
            .iter()
            .any(|c| matches!(c, Call::Write(..))),
        "{:?}",
        &h.backend().calls()[mark..]
    );
    // Other app shortcuts do nothing while it is open.
    assert_eq!(tab_count(&mut h), 1);
    let panes = h.frame().panes.len();
    assert_eq!(panes, 1, "⌘D split nothing");
    h.keys("escape");
    // Closed: the terminal has the keyboard again.
    h.type_text("x");
    assert!(h.backend().calls()[mark..]
        .iter()
        .any(|c| matches!(c, Call::Write(_, b) if b == b"x")));
}

#[test]
fn a_composition_open_in_a_pane_ends_where_it_was_typed_when_the_launcher_opens() {
    let mut h = rig();
    let id = focused_session(&mut h);
    h.ime_marks(&["vi", "vie"]);
    h.keys("cmd-shift-p");
    assert!(open(&mut h));
    // The pane's word went out once, where it was typed; the field starts empty.
    let sent: Vec<u8> = writes(&h)
        .into_iter()
        .filter(|(s, _)| *s == id)
        .flat_map(|(_, b)| b)
        .collect();
    assert_eq!(sent, b"vie");
    assert_eq!(query(&mut h), "");
    h.type_text("e");
    assert_eq!(query(&mut h), "e", "a fresh word in the field");
}

#[test]
fn held_launcher_and_agent_keys_fire_once() {
    let mut h = rig();
    // A press, then the key repeating: only the press counts (a repeat would close it).
    h.hold("cmd-shift-p", 1);
    assert!(open(&mut h), "⇧⌘P held opens it once");
    h.keys("escape");
    h.hold("cmd-k", 2);
    assert!(open(&mut h), "⌘K held opens the picker once");
    h.keys("escape");
    // Three panes; ⌘W held closes one.
    h.command(Command::SplitRight);
    h.command(Command::SplitRight);
    h.wait_core("the splits", |c| c.pending_spawns.is_empty());
    h.settle();
    assert_eq!(h.frame().panes.len(), 3);
    h.hold("cmd-w", 3);
    h.settle();
    assert_eq!(h.frame().panes.len(), 2, "one pane closed");
    // Keys that should repeat still do: ⌘] held moves on twice (back where it began).
    let start = h.core(|c| {
        let sel = c.layout.selected.clone().unwrap();
        c.layout.worktrees[&sel]
            .active_tab()
            .unwrap()
            .focused_session()
    });
    h.hold("cmd-]", 1);
    let after = h.core(|c| {
        let sel = c.layout.selected.clone().unwrap();
        c.layout.worktrees[&sel]
            .active_tab()
            .unwrap()
            .focused_session()
    });
    assert_eq!(after, start, "two moves over two panes");
    h.hold("cmd-]", 0);
    let once = h.core(|c| {
        let sel = c.layout.selected.clone().unwrap();
        c.layout.worktrees[&sel]
            .active_tab()
            .unwrap()
            .focused_session()
    });
    assert_ne!(once, start);
    // The agent chords are fire-once too.
    for c in [
        Command::OpenLauncher,
        Command::NewClaudeTab,
        Command::NewCodexTab,
        Command::ClosePane,
        Command::CloseTab,
        Command::UndoClose,
        Command::ToggleActivity,
        Command::CopyMode,
        Command::ToggleFullScreen,
        Command::ChangeWorktree,
        Command::ToggleToolbarLayout,
    ] {
        assert!(twenty2nd_gpui::shell::fires_once(c), "{c:?}");
    }
    assert!(!twenty2nd_gpui::shell::fires_once(Command::FocusNextPane));
}

#[test]
fn no_repaint_loop_while_open() {
    let mut h = rig();
    h.keys("cmd-shift-p");
    h.type_text("spl");
    h.settle();
    h.settle();
    let (root, shell) = (h.render_count(), h.shell_renders());
    for _ in 0..50 {
        h.advance_synced(Duration::from_millis(100));
    }
    assert!(open(&mut h));
    assert_eq!(
        h.render_count(),
        root,
        "an open launcher draws nothing more"
    );
    assert_eq!(h.shell_renders(), shell);
}

#[cfg(unix)]
mod accounts {
    use super::*;
    use twenty2nd_accounts::{AccountId, AccountsHome, Selection, SharedDirs, Tool};
    use twenty2nd_core::accounts::panel::AccountsPanel;
    use twenty2nd_core::accounts::session_accounts::Launched;

    fn account(id: &str) -> AccountId {
        AccountId::parse(id).unwrap()
    }

    /// What the launcher types for `tool` with account `id`: `env` and the shim by path.
    fn line_for(h: &mut Harness, tool: Tool, id: &str) -> Vec<u8> {
        let shim = h.core(|c| {
            c.accounts
                .source()
                .installed_home()
                .expect("accounts installed")
                .layout()
                .shim(tool)
        });
        format!(
            "/usr/bin/env {}='{}' '{}'\r",
            tool.override_env(),
            id,
            shim.display()
        )
        .into_bytes()
    }

    /// The rig with Claude (accounts `work` and `side`, the picker on the last added) and
    /// Codex installed, in a temp home with an empty login `PATH`.
    fn tools_rig() -> (tempfile::TempDir, Harness) {
        let mut h = rig();
        let dir = twenty2nd_core::test_env::tempdir();
        let home = Arc::new(AccountsHome::new(
            dir.path().join("root"),
            SharedDirs::from_home(&dir.path().join("home")),
        ));
        std::fs::create_dir_all(dir.path().join("home/.codex")).unwrap();
        home.install().unwrap();
        home.add(Tool::Claude, "Work", 0).unwrap();
        home.add(Tool::Claude, "Side", 0).unwrap();
        let bin = dir.path().join("empty-bin");
        std::fs::create_dir_all(&bin).unwrap();
        *lock(&h.backend().prompt_on_spawn) = true;
        h.core_mut(move |c| {
            let probe: twenty2nd_core::accounts::panel::PathProbe =
                Arc::new(move || Some(bin.clone().into_os_string()));
            c.set_accounts(AccountsPanel::start(c.waker.clone(), home, probe));
        });
        h.wait_core("the tools load", |c| {
            let s = c.accounts.states();
            s.len() == 2 && s.iter().all(|t| t.installed) && s[0].accounts.len() == 2
        });
        (dir, h)
    }

    fn wait_writes(h: &mut Harness, n: usize) -> Vec<(SessionId, Vec<u8>)> {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let w = writes(h);
            if w.len() >= n || std::time::Instant::now() > deadline {
                return w;
            }
            h.advance_synced(Duration::from_millis(5));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn claude_account_submenu_spawns_with_that_account_and_records_it() {
        let (_dir, mut h) = tools_rig();
        let before = tab_count(&mut h);
        let writes_before = writes(&h).len();
        h.keys("cmd-shift-p");
        let labels: Vec<String> = rows(&mut h).iter().map(|r| r.entry.label.clone()).collect();
        assert_eq!(labels, ["Terminal", "Claude", "Codex"]);
        h.keys("down");
        assert_eq!(
            selected_target(&mut h),
            Target::Quick(Quick::Agent(Tool::Claude))
        );
        h.keys("right");
        let sub = h.core(|c| c.launcher.as_ref().unwrap().submenu_open());
        assert!(sub);
        assert!(h.has_element("launcher-sub"), "the submenu is drawn");
        // system, work, side: the submenu starts on the picker's choice (`side`); one step
        // up is `work`.
        h.keys("up enter");
        assert!(!open(&mut h));
        let w = wait_writes(&mut h, writes_before + 1);
        h.settle();
        let (id, line) = w.last().unwrap().clone();
        assert_eq!(line, line_for(&mut h, Tool::Claude, "work"));
        assert_eq!(tab_count(&mut h), before + 1);
        assert_eq!(focused_session(&mut h), id);
        // The picker still says `side`, yet the agent is attributed to `work`.
        let picker = h.core(|c| c.accounts.selection_of(Tool::Claude));
        assert_eq!(picker, Some(Selection::Account(account("side"))));
        set_agent(&mut h, id, AgentKind::Claude);
        h.wait_core("the agent's account", |c| {
            c.agent_accounts.get(id).is_some()
        });
        let got = h.core(|c| c.agent_accounts.get(id).cloned());
        assert_eq!(got, Some(Launched::Account(account("work"))));
        // ← closes the submenu, Esc the launcher; a click on `system` runs with it.
        h.keys("cmd-shift-p down right");
        h.keys("left");
        let sub = h.core(|c| c.launcher.as_ref().unwrap().submenu_open());
        assert!(!sub && open(&mut h));
        h.keys("right");
        h.click_on("launcher-sub-0");
        assert!(!open(&mut h));
        let w = wait_writes(&mut h, writes_before + 2);
        let (_, line) = w.last().unwrap().clone();
        assert_eq!(line, line_for(&mut h, Tool::Claude, "system"));
    }
}

/// G6: the launcher as a full palette (the gpui app runs with `Features::GPUI`).
mod palette {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use support::sel;
    use twenty2nd_core::prefs::actions::{BoolKey, EnumValue, SettingAction};
    use twenty2nd_core::prefs::settings::{CursorStyle, Scheme, Visibility};
    use twenty2nd_design::theme::{dark, light, t};
    use twenty2nd_gpui::launcher::shown;
    use twenty2nd_gpui::settings_store::SettingsStore;
    use twenty2nd_term::program::{ProgramState, ProgramView, SessionReport};

    fn selected(h: &mut Harness) -> usize {
        h.core(|c| c.launcher.as_ref().expect("launcher open").selected())
    }

    fn settings(h: &mut Harness) -> twenty2nd_core::prefs::settings::Settings {
        h.app(|cx| {
            let shared = SettingsStore::global(cx).read(cx).shared();
            let s = shared.lock().unwrap().clone();
            s
        })
    }

    /// Make `id` a Claude tab blocked on `msg` (a report and the attention bit).
    fn block(h: &mut Harness, id: SessionId, msg: &str) {
        set_info(h, id, |i| {
            i.status = twenty2nd_proto::AgentStatus {
                agent: Some(AgentKind::Claude),
                state: AgentState::Running,
                attention: true,
            }
        });
        h.backend().set_report(
            id,
            SessionReport {
                program: Some(ProgramView {
                    state: ProgramState::Blocked,
                    kind: None,
                    progress: None,
                    app: None,
                    title: None,
                    msg: Some(msg.into()),
                }),
                cwd: None,
            },
        );
        // As the daemon's report would: a pump turn reads it.
        h.core_mut(|c| c.waker.wake());
        h.wait_core("the blocked tab", |c| {
            c.pane_badge(id) == Some(twenty2nd_design::status::AgentState::Wait)
        });
        h.settle();
    }

    #[test]
    fn typing_pane_header_lists_its_values() {
        let mut h = rig();
        h.set_settings(|s| s.pane_header = Visibility::OnHover);
        h.keys("cmd-shift-p");
        h.type_text("pane header");
        let found = rows(&mut h);
        let values: Vec<(String, String)> = found
            .iter()
            .filter(|r| r.section == Section::Settings)
            .map(|r| (r.entry.label.clone(), r.entry.detail.clone()))
            .collect();
        for v in ["Always", "On hover", "Hidden"] {
            let label = format!("Pane header: {v}");
            let detail = if v == "On hover" { "current" } else { "" };
            assert!(
                values.contains(&(label.clone(), detail.to_owned())),
                "{label} ({detail:?}) in {values:?}"
            );
        }
        // Drawn under a SETTINGS caption, each with its detail.
        let at = found
            .iter()
            .position(|r| r.entry.label == "Pane header: On hover")
            .unwrap();
        assert!(h.has_element(sel(format!("launcher-row-{at}"))));
        assert!(h.has_element(sel(format!("launcher-detail-{at}"))));
        assert!(h.has_element("launcher-head-SETTINGS"));
        // A toggle shows its state (unsearched) as its detail.
        h.keys("escape");
        h.keys("cmd-shift-p");
        h.type_text("toggle status on tabs");
        let at = rows(&mut h)
            .iter()
            .position(|r| {
                r.entry.target == Target::Setting(SettingAction::Toggle(BoolKey::StatusOnTabs))
            })
            .expect("the toggle row");
        assert!(h.has_element(sel(format!("launcher-detail-{at}"))));
        let on = settings(&mut h).status_on_tabs;
        let detail = h.core(|c| shown(c, &c.launcher_rows())[at].detail.clone());
        assert_eq!(detail, if on { "on" } else { "off" });
        h.set_settings(|s| s.status_on_tabs = !on);
        let detail = h.core(|c| shown(c, &c.launcher_rows())[at].detail.clone());
        assert_eq!(detail, if on { "off" } else { "on" }, "follows the setting");
    }

    #[test]
    fn enter_on_setting_applies_it() {
        let mut h = rig();
        assert_ne!(settings(&mut h).cursor_style, CursorStyle::Underline);
        // Anything that watches the store (the Settings window, the theme) hears of it.
        let heard = Arc::new(AtomicUsize::new(0));
        let sub = {
            let heard = heard.clone();
            h.app(|cx| {
                let store = SettingsStore::global(cx);
                cx.observe(&store, move |_, _| {
                    heard.fetch_add(1, Ordering::SeqCst);
                })
            })
        };
        h.keys("cmd-shift-p");
        h.type_text("cursor style underline");
        assert_eq!(
            selected_target(&mut h),
            Target::Setting(SettingAction::Set(EnumValue::CursorStyle(
                CursorStyle::Underline
            )))
        );
        h.keys("enter");
        assert!(!open(&mut h), "a pick closes it");
        assert_eq!(settings(&mut h).cursor_style, CursorStyle::Underline);
        assert!(heard.load(Ordering::SeqCst) > 0, "the store was notified");
        drop(sub);
        // The theme follows a scheme picked here (the root re-themes on the store's notify).
        h.set_settings(|s| s.scheme = Scheme::Dark);
        assert_eq!(t().name, dark().name);
        h.keys("cmd-shift-p");
        h.type_text("colour scheme light");
        assert_eq!(
            selected_target(&mut h),
            Target::Setting(SettingAction::Set(EnumValue::Scheme(Scheme::Light)))
        );
        h.keys("enter");
        assert_eq!(t().name, light().name, "re-themed at once");
        // A toggle flips.
        let before = settings(&mut h).status_on_tabs;
        h.keys("cmd-shift-p");
        h.type_text("toggle status on tabs");
        h.keys("enter");
        assert_eq!(settings(&mut h).status_on_tabs, !before);
    }

    /// G7 ("Change Theme…"): a theme row chooses the theme for its list, as a card on the
    /// Themes page does, and the window re-themes at once.
    #[test]
    fn enter_on_theme_row_applies_and_repaints() {
        let mut h = rig();
        h.set_settings(|s| s.scheme = Scheme::Dark);
        assert_eq!(t().name, dark().name);
        h.keys("cmd-shift-p");
        h.type_text("dark theme");
        let current: Vec<String> = rows(&mut h)
            .iter()
            .filter(|r| r.section == Section::Settings && r.entry.detail == "current")
            .map(|r| r.entry.label.clone())
            .collect();
        assert_eq!(current, ["Theme: 22nd Dark (dark)"]);
        h.keys("escape");
        h.keys("cmd-shift-p");
        h.type_text("dark theme moss");
        assert_eq!(
            selected_target(&mut h),
            Target::Setting(SettingAction::Theme {
                dark: true,
                id: "moss".to_owned()
            })
        );
        h.keys("enter");
        assert!(!open(&mut h), "a pick closes it");
        assert_eq!(settings(&mut h).dark_theme, "moss");
        assert_eq!(t().name, "Moss", "re-themed at once");
        h.keys("cmd-shift-p");
        h.type_text("light theme paper");
        assert_eq!(
            selected_target(&mut h),
            Target::Setting(SettingAction::Theme {
                dark: false,
                id: "paper".to_owned()
            })
        );
        h.keys("enter");
        let s = settings(&mut h);
        assert_eq!(
            (s.dark_theme.as_str(), s.light_theme.as_str()),
            ("moss", "paper")
        );
        // Dark is still the scheme in use; Light shows Paper.
        assert_eq!(t().name, "Moss");
        h.set_settings(|s| s.scheme = Scheme::Light);
        assert_eq!(t().name, "Paper");
    }

    #[test]
    fn needs_you_tabs_listed_first_on_open() {
        let mut h = rig();
        // The first tab blocked (in the background), a second plain shell focused.
        let id = focused_session(&mut h);
        h.command(Command::NewTab);
        h.wait_core("the new tab's shell", |c| c.pending_spawns.is_empty());
        h.settle();
        block(&mut h, id, "Allow rm -rf?");
        h.keys("cmd-shift-p");
        let listed = rows(&mut h);
        let first_tab = listed
            .iter()
            .position(|r| r.section != Section::QuickOpen)
            .expect("a row past QUICK OPEN");
        let row = &listed[first_tab];
        assert_eq!(row.section, Section::Tabs, "{listed:?}");
        assert_eq!(
            row.entry.state,
            Some(twenty2nd_design::status::AgentState::Wait)
        );
        assert_eq!(row.entry.detail, "Allow rm -rf?");
        assert_eq!(
            listed.iter().filter(|r| r.section == Section::Tabs).count(),
            1,
            "only the tab that needs you"
        );
        // Drawn with its badge and the message as a second line.
        assert!(h.has_element(sel(format!("launcher-badge-{first_tab}"))));
        assert!(h.has_element(sel(format!("launcher-msg-{first_tab}"))));
        let tall = h.bounds_of(sel(format!("launcher-row-{first_tab}")));
        // A plain TABS row (the focused shell, found by its name) is one line.
        let plain = h.core(|c| {
            c.launcher_input()
                .tabs
                .into_iter()
                .find(|e| e.state.is_none())
                .expect("the plain tab")
        });
        h.keys("escape");
        h.keys("cmd-shift-p");
        h.type_text(&plain.label);
        let at = rows(&mut h)
            .iter()
            .position(|r| r.section == Section::Tabs && r.entry.target == plain.target)
            .expect("the plain tab's row");
        assert!(!h.has_element(sel(format!("launcher-msg-{at}"))));
        let short = h.bounds_of(sel(format!("launcher-row-{at}")));
        assert!(
            tall.size.height > short.size.height,
            "{tall:?} vs {short:?}"
        );
    }

    #[test]
    fn ctrl_j_k_move_highlight() {
        let mut h = rig();
        h.keys("cmd-shift-p");
        h.type_text("split");
        let n = rows(&mut h).len();
        assert!(n >= 3, "{n} rows");
        let before = writes(&h).len();
        assert_eq!(selected(&mut h), 0);
        h.keys("ctrl-j");
        assert_eq!(selected(&mut h), 1, "⌃J down");
        h.keys("ctrl-n");
        assert_eq!(selected(&mut h), 2, "⌃N down");
        h.keys("ctrl-k");
        assert_eq!(selected(&mut h), 1, "⌃K up");
        h.keys("ctrl-p");
        assert_eq!(selected(&mut h), 0, "⌃P up");
        assert_eq!(query(&mut h), "split", "the keys type nothing");
        assert_eq!(writes(&h).len(), before, "nothing reached a terminal");
    }

    #[test]
    fn field_keeps_focus_after_ctrl_j_k() {
        let mut h = rig();
        h.keys("cmd-shift-p");
        assert!(field_focused(&mut h));
        h.keys("ctrl-j ctrl-n ctrl-k ctrl-p");
        assert!(open(&mut h), "the keys never close it");
        assert!(field_focused(&mut h), "the field still has the keys");
        h.type_text("spl");
        assert_eq!(query(&mut h), "spl", "typing still reaches the field");
    }
}

/// F4: a chord rebound in `keybindings.json` (then Reload Keybindings) runs its command, once
/// while held, as the default chord did (the held-key interceptor reads the live bindings);
/// the old chord no longer closes anything, and the palette shows the new chord.
#[test]
fn rebound_close_pane_fires_once_held() {
    use twenty2nd_gpui::keymap::effective_chord;
    let mut h = rig();
    std::fs::write(
        h.paths().root.join("keybindings.json"),
        r#"[{ "command": "close_pane", "keys": "cmd-shift-x" }]"#,
    )
    .unwrap();
    h.command(Command::ReloadKeybindings);
    h.settle();
    let chord = h.app(|cx| effective_chord(cx, Command::ClosePane));
    assert_eq!(
        chord.map(twenty2nd_gpui::keymap::keystroke).as_deref(),
        Some("cmd-shift-x")
    );
    h.command(Command::SplitRight);
    h.command(Command::SplitRight);
    h.wait_core("the splits", |c| c.pending_spawns.is_empty());
    h.settle();
    assert_eq!(h.frame().panes.len(), 3);
    h.hold("cmd-w", 2);
    h.settle();
    assert_eq!(h.frame().panes.len(), 3, "⌘W is unbound now");
    h.hold("cmd-shift-x", 3);
    h.settle();
    assert_eq!(h.frame().panes.len(), 2, "one pane closed");
    h.command(Command::OpenLauncher);
    h.core_mut(|c| c.launcher_set_query("close pane"));
    let hint = rows(&mut h)
        .into_iter()
        .find(|r| r.entry.target == Target::Command(Command::ClosePane))
        .map(|r| r.entry.hint);
    assert_eq!(hint.as_deref(), Some("⇧⌘X"));
}

/// The selected worktree's active tab: its capsule title and its focused pane's header.
fn titles(h: &mut Harness) -> (String, String) {
    h.core(|c| {
        let sel = c.layout.selected.clone().unwrap();
        let tab = c.layout.worktrees[&sel].active_tab().unwrap().clone();
        let header = c.pane_title(tab.focused_session().unwrap());
        (c.tab_info(&tab).title, header)
    })
}

/// G6: ⇧⌘P "rename tab" Enter turns the palette into a prompt (a caption, the field, no rows);
/// a name and Enter label the tab. The next prompt is prefilled and all selected, so typing
/// replaces it; Esc cancels; an empty answer clears. Rename Pane names the header. No key
/// reaches a PTY.
#[test]
fn rename_tab_and_pane_through_the_prompt() {
    let mut h = rig();
    let mark = writes(&h).len();
    let (auto_tab, auto_header) = titles(&mut h);
    let rename = |h: &mut Harness, what: &str, c: Command| {
        h.keys("cmd-shift-p");
        h.type_text(what);
        assert_eq!(selected_target(h), Target::Command(c));
        h.keys("enter");
        assert!(open(h), "the prompt is the launcher, still open");
        assert!(h.core(|c| c.launcher.as_ref().unwrap().prompt().is_some()));
        assert!(rows(h).is_empty(), "a prompt lists no rows");
        h.settle();
        assert!(h.has_element("launcher-field"));
        assert!(field_focused(h));
    };
    rename(&mut h, "rename tab", Command::RenameTab);
    assert!(h.has_element("launcher-hint:Type a new tab name"));
    assert_eq!(query(&mut h), "");
    h.type_text("auth");
    h.keys("enter");
    assert!(!open(&mut h));
    assert_eq!(titles(&mut h).0, "auth");
    // Prefilled and all selected: typing replaces it.
    rename(&mut h, "rename tab", Command::RenameTab);
    assert_eq!(query(&mut h), "auth");
    h.type_text("api");
    assert_eq!(query(&mut h), "api");
    // Esc cancels.
    h.keys("escape");
    assert!(!open(&mut h));
    assert_eq!(titles(&mut h).0, "auth");
    // An empty answer clears it.
    rename(&mut h, "rename tab", Command::RenameTab);
    h.keys("backspace");
    assert_eq!(query(&mut h), "");
    h.keys("enter");
    assert_eq!(titles(&mut h).0, auto_tab);
    // A pane.
    rename(&mut h, "rename pane", Command::RenamePane);
    assert!(h.has_element("launcher-hint:Type a new pane name"));
    h.type_text("server");
    h.keys("enter");
    assert_eq!(titles(&mut h), ("server".to_owned(), "server".to_owned()));
    assert_ne!(auto_header, "server");
    h.settle();
    assert_eq!(writes(&h)[mark..].to_vec(), vec![], "no key reached a PTY");
}

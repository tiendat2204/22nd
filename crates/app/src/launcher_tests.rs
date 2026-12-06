// The quick-open launcher through the whole view: it opens from ⌘T, ⌘K and the `+`, filters
// across worktrees, spawns in the focused group, runs agents with a chosen account and keeps
// every key out of the terminals. Included from `workspace_view::tests` for its harness.
// Nothing here starts a real claude or codex: sessions are the fake backend's.

use super::*;
use crate::launcher::{self, Section, Target};
#[cfg(unix)]
use crate::session_accounts::Launched;

fn modifiers_none() -> egui::Modifiers {
    egui::Modifiers::NONE
}

fn open(h: &Harness) -> bool {
    h.view.core.launcher.is_some()
}

/// The launcher's rows as the view would show them now.
fn rows(h: &Harness) -> Vec<launcher::Row> {
    let l = h.view.core.launcher.as_ref().expect("launcher open");
    launcher::rows(l.query(), &h.view.launcher_input())
}

fn selected_target(h: &Harness) -> Target {
    let l = h.view.core.launcher.as_ref().expect("launcher open");
    rows(h)[l.selected()].entry.target.clone()
}

fn type_text(h: &mut Harness, text: &str) {
    h.frame(vec![Event::Text(text.into())]);
    h.frame(vec![]);
}

fn writes(h: &Harness) -> Vec<(SessionId, Vec<u8>)> {
    login_writes(h)
}

fn spawns(h: &Harness) -> usize {
    h.backend
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::Spawn(_)))
        .count()
}

/// The focused group's `+` plate as last drawn.
fn plate(h: &Harness) -> Rect {
    let sel = h.view.core.layout.selected.clone().unwrap();
    let group = h.view.core.layout.worktrees[&sel].focused;
    tabs::new_plate(
        &h.ctx,
        &tabs::TabBarOptions::new(("22nd-group-bar", group.0)),
    )
    .expect("the bar drew its + plate")
}

fn set_agent(h: &mut Harness, id: SessionId, agent: AgentKind) {
    h.no_refresh_in_flight();
    let status = twenty2nd_proto::AgentStatus {
        agent: Some(agent),
        state: AgentState::Running,
        attention: false,
    };
    if let Some(i) = lock(&h.backend.infos).get_mut(&id) {
        i.status = status;
    }
    if let Some(i) = h.view.core.infos.get_mut(&id) {
        i.status = status;
    }
}

fn set_title(h: &mut Harness, id: SessionId, title: &str) {
    h.no_refresh_in_flight();
    if let Some(i) = lock(&h.backend.infos).get_mut(&id) {
        i.title = Some(title.into());
    }
    if let Some(i) = h.view.core.infos.get_mut(&id) {
        i.title = Some(title.into());
    }
}

pub(super) fn cmd_alt_key(h: &mut Harness, key: egui::Key) {
    h.press(
        key,
        egui::Modifiers {
            mac_cmd: true,
            command: true,
            alt: true,
            ..Default::default()
        },
    );
}

/// A harness with Claude (accounts `work` and `side`, the picker on `system`) and Codex
/// installed, in a temp home: no real `~/.claude`, `~/.codex` or app data is read.
/// What the launcher types for `tool` with account `id`: `env` and the shim by absolute path.
#[cfg(unix)]
pub(super) fn line_for(h: &Harness, tool: Tool, id: &str) -> Vec<u8> {
    let shim = h
        .view
        .core
        .accounts
        .source()
        .installed_home()
        .expect("accounts installed")
        .layout()
        .shim(tool);
    format!(
        "/usr/bin/env {}='{}' '{}'\r",
        tool.override_env(),
        id,
        shim.display()
    )
    .into_bytes()
}

#[cfg(unix)]
pub(super) fn tools_harness_for_fix() -> (tempfile::TempDir, Harness) {
    tools_harness()
}

#[cfg(unix)]
fn tools_harness() -> (tempfile::TempDir, Harness) {
    let (dir, home) = temp_accounts();
    std::fs::create_dir_all(dir.path().join("home/.codex")).unwrap();
    home.install().unwrap();
    home.add(Tool::Claude, "Work", 0).unwrap();
    home.add(Tool::Claude, "Side", 0).unwrap();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
    h.until(|v| {
        let s = v.core.accounts.states();
        s.len() == 2 && s.iter().all(|t| t.installed) && s[0].accounts.len() == 2
    });
    (dir, h)
}

#[test]
fn cmd_t_cmd_k_and_plus_open_it_and_esc_closes_it() {
    let mut h = Harness::new();
    assert!(!open(&h));
    h.cmd(egui::Key::T, false);
    assert!(open(&h), "⌘T");
    h.press(egui::Key::Escape, modifiers_none());
    assert!(!open(&h), "Esc");
    h.cmd(egui::Key::K, false);
    assert!(open(&h), "⌘K");
    h.press(egui::Key::Escape, modifiers_none());
    assert!(!open(&h));
    // ⌘T and ⌘K toggle it closed; no new tab came of it.
    h.cmd(egui::Key::T, false);
    assert!(open(&h));
    h.cmd(egui::Key::T, false);
    assert!(!open(&h), "⌘T closes it");
    h.cmd(egui::Key::K, false);
    assert!(open(&h));
    h.cmd(egui::Key::K, false);
    assert!(!open(&h), "⌘K closes it");
    h.cmd(egui::Key::T, false);
    h.cmd(egui::Key::K, false);
    assert!(!open(&h), "either closes it");
    // The `+`: opens it, hung under the plate, and a second click closes it.
    let p = plate(&h);
    h.click(p.center());
    assert!(open(&h), "+ click");
    h.frame(vec![]);
    let top = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("22nd-launcher")))
        .expect("popup drawn");
    assert!(top.min.y >= p.max.y, "under the plus: {top:?} vs {p:?}");
    assert!((top.min.x - p.min.x).abs() < 1.0, "left-aligned to the plus");
    h.click(p.center());
    assert!(!open(&h), "second click closes");
    // Nothing opened a tab meanwhile.
    let sel = h.view.core.layout.selected.clone().unwrap();
    assert_eq!(h.view.core.layout.worktrees[&sel].tabs().count(), 1);
}

#[test]
fn cmd_t_hangs_under_the_focused_groups_plus() {
    let mut h = Harness::new();
    h.cmd(egui::Key::Backslash, false);
    h.settle();
    let p = plate(&h);
    h.cmd(egui::Key::T, false);
    h.frame(vec![]);
    let top = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("22nd-launcher")))
        .expect("popup drawn");
    assert!(top.min.y >= p.max.y, "{top:?} vs {p:?}");
    // The right group's plus is near the screen edge: the popup stays on screen.
    assert!(top.max.x <= 1280.0, "{top:?}");
    assert!(top.min.x > 400.0, "under the right group's plus, not the left's: {top:?}");
}

#[test]
fn an_outside_click_and_a_dialog_close_it() {
    let mut h = Harness::new();
    h.cmd(egui::Key::T, false);
    assert!(open(&h));
    h.click(egui::pos2(700.0, 500.0));
    assert!(!open(&h), "outside click");
    h.cmd(egui::Key::T, false);
    h.frame(vec![Event::WindowFocused(false)]);
    assert!(!open(&h), "window lost focus");
    h.cmd(egui::Key::T, false);
    h.view.open_add_repo();
    h.frame(vec![]);
    assert!(!open(&h), "a dialog took the keyboard");
}

#[test]
fn typing_filters_tabs_worktrees_and_commands_across_worktrees() {
    let mut h = Harness::new();
    // A Claude tab in the other worktree.
    h.view.select(Path::new("/r/app-x"));
    h.settle();
    let session = h.tab().leaves()[0].1;
    set_agent(&mut h, session, AgentKind::Claude);
    h.view.select(Path::new("/r/app"));
    h.settle();
    h.cmd(egui::Key::T, false);
    let empty = rows(&h);
    assert_eq!(empty.len(), 1, "empty query: quick open only");
    type_text(&mut h, "cla");
    let r = rows(&h);
    let tabs: Vec<_> = r.iter().filter(|r| r.section == Section::Tabs).collect();
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].entry.label, "claude");
    assert_eq!(tabs[0].entry.detail, "app:x", "the tab lives in the other worktree");
    // The best match is pre-selected: the open tab, not a command.
    assert!(matches!(selected_target(&h), Target::Tab { .. }));
    // Worktrees and commands are searched too.
    h.press(egui::Key::Escape, modifiers_none());
    h.cmd(egui::Key::T, false);
    type_text(&mut h, "x");
    assert!(rows(&h)
        .iter()
        .any(|r| r.section == Section::Worktrees && r.entry.label == "x"));
    h.press(egui::Key::Escape, modifiers_none());
    h.cmd(egui::Key::K, false);
    type_text(&mut h, "split group");
    assert!(rows(&h)
        .iter()
        .any(|r| r.entry.target == Target::Command(Command::SplitGroupRight)));
    // Enter runs the command: a second group appears.
    h.press(egui::Key::Enter, modifiers_none());
    h.settle();
    assert!(!open(&h));
    let sel = h.view.core.layout.selected.clone().unwrap();
    assert_eq!(h.view.core.layout.worktrees[&sel].group_count(), 2);
}

#[test]
fn enter_on_terminal_spawns_one_shell_in_the_focused_group() {
    let mut h = Harness::new();
    h.cmd(egui::Key::Backslash, false);
    h.settle();
    let sel = h.view.core.layout.selected.clone().unwrap();
    let focused = h.view.core.layout.worktrees[&sel].focused;
    let (before_spawns, before_tabs) = (spawns(&h), h.view.core.layout.worktrees[&sel].tabs().count());
    h.cmd(egui::Key::T, false);
    assert!(matches!(selected_target(&h), Target::Quick(launcher::Quick::Terminal)));
    h.press(egui::Key::Enter, modifiers_none());
    h.settle();
    assert!(!open(&h));
    assert_eq!(spawns(&h), before_spawns + 1, "exactly one shell");
    let wt = &h.view.core.layout.worktrees[&sel];
    assert_eq!(wt.tabs().count(), before_tabs + 1);
    assert_eq!(wt.focused, focused);
    let g = wt.group(focused).unwrap();
    assert_eq!(g.active, g.tabs.len() - 1, "the new tab is focused in that group");
    assert!(writes(&h).is_empty(), "a plain shell types nothing");
}

#[cfg(unix)]
#[test]
fn claude_account_submenu_spawns_with_that_account_and_records_it() {
    let (_dir, mut h) = tools_harness();
    let sel = h.view.core.layout.selected.clone().unwrap();
    let before = h.view.core.layout.worktrees[&sel].tabs().count();
    h.cmd(egui::Key::T, false);
    let r = rows(&h);
    let labels: Vec<&str> = r.iter().map(|r| r.entry.label.as_str()).collect();
    assert_eq!(labels, ["Terminal", "Claude", "Codex"]);
    h.press(egui::Key::ArrowDown, modifiers_none());
    assert_eq!(
        selected_target(&h),
        Target::Quick(launcher::Quick::Agent(Tool::Claude))
    );
    h.press(egui::Key::ArrowRight, modifiers_none());
    assert!(h.view.core.launcher.as_ref().unwrap().submenu_open());
    // system, work, side: the submenu starts on the picker's choice (the last one added,
    // `side`); one step up is `work`.
    h.press(egui::Key::ArrowUp, modifiers_none());
    h.press(egui::Key::Enter, modifiers_none());
    assert!(!open(&h));
    let w = wait_writes(&mut h, 1);
    h.settle();
    assert_eq!(w.last().unwrap().1, line_for(&h, Tool::Claude, "work"));
    let id = w.last().unwrap().0;
    let wt = &h.view.core.layout.worktrees[&sel];
    assert_eq!(wt.tabs().count(), before + 1);
    assert_eq!(wt.active_tab().unwrap().focused_session(), Some(id));
    // The picker still says `side`, yet the agent is attributed to `work`.
    assert_eq!(
        h.view.core.accounts.selection_of(Tool::Claude),
        Some(Selection::Account(account("side")))
    );
    set_agent(&mut h, id, AgentKind::Claude);
    h.until(|v| v.core.agent_accounts.get(id).is_some());
    assert_eq!(
        h.view.core.agent_accounts.get(id),
        Some(&Launched::Account(account("work")))
    );
}

#[cfg(unix)]
#[test]
fn quick_open_rows_and_shortcuts_use_the_current_account() {
    let (_dir, mut h) = tools_harness();
    // Enter on Claude (no submenu): the account the picker has selected.
    h.cmd(egui::Key::T, false);
    h.press(egui::Key::ArrowDown, modifiers_none());
    h.press(egui::Key::Enter, modifiers_none());
    let w = wait_writes(&mut h, 1);
    assert_eq!(
        w.last().unwrap().1,
        line_for(&h, Tool::Claude, "side")
    );
    let id = w.last().unwrap().0;
    set_agent(&mut h, id, AgentKind::Claude);
    h.until(|v| v.core.agent_accounts.get(id).is_some());
    assert_eq!(
        h.view.core.agent_accounts.get(id),
        Some(&Launched::Account(account("side")))
    );
    // ⌘⌥T and ⌘⌥C run the same without opening the launcher.
    cmd_alt_key(&mut h, egui::Key::C);
    let w = wait_writes(&mut h, 2);
    assert_eq!(
        w.last().unwrap().1,
        line_for(&h, Tool::Codex, "system")
    );
    assert!(!open(&h));
    cmd_alt_key(&mut h, egui::Key::T);
    let w = wait_writes(&mut h, 3);
    assert_eq!(
        w.last().unwrap().1,
        line_for(&h, Tool::Claude, "side")
    );
    // The system login is an explicit choice too.
    h.cmd(egui::Key::T, false);
    h.press(egui::Key::ArrowDown, modifiers_none());
    h.press(egui::Key::ArrowRight, modifiers_none());
    h.press(egui::Key::ArrowUp, modifiers_none());
    h.press(egui::Key::ArrowUp, modifiers_none());
    h.press(egui::Key::Enter, modifiers_none());
    let w = wait_writes(&mut h, 4);
    assert_eq!(w.last().unwrap().1, line_for(&h, Tool::Claude, "system"));
    let id = w.last().unwrap().0;
    set_agent(&mut h, id, AgentKind::Claude);
    h.until(|v| v.core.agent_accounts.get(id).is_some());
    assert_eq!(h.view.core.agent_accounts.get(id), Some(&Launched::System));
    // ← closes the submenu, Esc the launcher.
    h.cmd(egui::Key::T, false);
    h.press(egui::Key::ArrowDown, modifiers_none());
    h.press(egui::Key::ArrowRight, modifiers_none());
    assert!(h.view.core.launcher.as_ref().unwrap().submenu_open());
    h.press(egui::Key::ArrowLeft, modifiers_none());
    assert!(open(&h) && !h.view.core.launcher.as_ref().unwrap().submenu_open());
    h.press(egui::Key::Escape, modifiers_none());
    assert!(!open(&h));
}

#[test]
fn only_installed_tools_are_offered() {
    let mut h = Harness::new();
    h.cmd(egui::Key::T, false);
    let labels: Vec<String> = rows(&h).iter().map(|r| r.entry.label.clone()).collect();
    assert_eq!(labels, ["Terminal"]);
    // ⌘⌥T with Claude missing says so and starts nothing.
    h.press(egui::Key::Escape, modifiers_none());
    let before = spawns(&h);
    cmd_alt_key(&mut h, egui::Key::T);
    h.settle();
    assert_eq!(spawns(&h), before);
    assert_eq!(h.view.core.message.as_deref(), Some("claude is not installed"));
}

#[test]
fn picking_a_tab_or_worktree_focuses_it() {
    let mut h = Harness::new();
    // /r/app-x: two groups; the right one's tab is called `zeta`.
    h.view.select(Path::new("/r/app-x"));
    h.settle();
    h.cmd(egui::Key::Backslash, false);
    h.settle();
    let sel = h.view.core.layout.selected.clone().unwrap();
    let right = h.view.core.layout.worktrees[&sel].focused;
    let zeta = h.tab().leaves()[0].1;
    set_title(&mut h, zeta, "zeta");
    // Back to the left group, then to the other worktree.
    cmd_alt_key(&mut h, egui::Key::ArrowLeft);
    assert_ne!(h.view.core.layout.worktrees[&sel].focused, right);
    h.view.select(Path::new("/r/app"));
    h.settle();
    assert_eq!(h.view.core.layout.selected.as_deref(), Some(Path::new("/r/app")));
    h.cmd(egui::Key::T, false);
    type_text(&mut h, "zeta");
    assert!(matches!(selected_target(&h), Target::Tab { .. }));
    h.press(egui::Key::Enter, modifiers_none());
    assert!(!open(&h));
    assert_eq!(h.view.core.layout.selected.as_deref(), Some(Path::new("/r/app-x")));
    let wt = &h.view.core.layout.worktrees[&sel];
    assert_eq!(wt.focused, right, "the group switched");
    assert_eq!(wt.active_tab().unwrap().focused_session(), Some(zeta));
    // A worktree row selects the worktree (typed query: its branch).
    h.cmd(egui::Key::K, false);
    type_text(&mut h, "main");
    assert!(matches!(selected_target(&h), Target::Worktree(_)));
    h.press(egui::Key::Enter, modifiers_none());
    assert_eq!(h.view.core.layout.selected.as_deref(), Some(Path::new("/r/app")));
}

#[test]
fn typing_never_reaches_the_pty_and_ime_works() {
    let mut h = Harness::new();
    let mark = h.backend.calls().len();
    h.cmd(egui::Key::T, false);
    type_text(&mut h, "hello");
    // Telex: a composed character arrives as an IME commit.
    h.frame(vec![Event::Ime(egui::ImeEvent::Preedit {
        text: "e".into(),
        active_range_chars: None,
    })]);
    h.frame(vec![Event::Ime(egui::ImeEvent::Commit("\u{ea}".into()))]);
    h.frame(vec![]);
    assert_eq!(h.view.core.launcher.as_ref().unwrap().query(), "hello\u{ea}");
    // Letters as key events (no text) and shortcuts never leave the launcher either.
    h.press(egui::Key::A, modifiers_none());
    h.cmd(egui::Key::D, false);
    assert!(
        !h.backend.calls()[mark..]
            .iter()
            .any(|c| matches!(c, Call::Write(..))),
        "{:?}",
        &h.backend.calls()[mark..]
    );
    // Other app shortcuts do nothing while it is open.
    let sel = h.view.core.layout.selected.clone().unwrap();
    assert_eq!(h.view.core.layout.worktrees[&sel].tabs().count(), 1);
    h.press(egui::Key::Escape, modifiers_none());
    // Closed: the terminal has the keyboard again.
    h.frame(vec![Event::Text("x".into())]);
    assert!(h
        .backend
        .calls()[mark..]
        .iter()
        .any(|c| matches!(c, Call::Write(_, b) if b == b"x")));
}

#[test]
fn no_repaint_loop_while_open() {
    let mut h = Harness::new();
    h.cmd(egui::Key::T, false);
    h.frame(vec![]);
    // Only the field's cursor blink (and the view's own slow polls) ask for a repaint: the
    // soonest is not a per-frame loop. A poll that happens to be nearly due can shorten one
    // frame's delay (more often on a loaded machine), but a per-frame loop asks for an
    // immediate repaint on every frame, so some frame must show a delay.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut best = Duration::ZERO;
    while best < Duration::from_millis(100) && Instant::now() < deadline {
        let out = h.frame(vec![]);
        let soonest = out
            .viewport_output
            .values()
            .map(|v| v.repaint_delay)
            .min()
            .unwrap();
        best = best.max(soonest);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        best >= Duration::from_millis(100),
        "repaint asked after at most {best:?}"
    );
}

#[cfg(unix)]
#[test]
fn launcher_passes_the_shape_audit() {
    let (_dir, mut h) = tools_harness();
    let size = egui::vec2(1440.0, 900.0);
    h.cmd(egui::Key::T, false);
    for ppp in [1.0, 1.5, 2.0] {
        super::visual_check::check(
            &super::visual_check::shot(&mut h, size, ppp),
            ppp,
            h.view.platform,
        );
    }
    h.press(egui::Key::ArrowDown, modifiers_none());
    h.press(egui::Key::ArrowRight, modifiers_none());
    assert!(h.view.core.launcher.as_ref().unwrap().submenu_open());
    for ppp in [1.0, 2.0] {
        super::visual_check::check(
            &super::visual_check::shot(&mut h, size, ppp),
            ppp,
            h.view.platform,
        );
    }
    type_text(&mut h, "c");
    super::visual_check::check(
        &super::visual_check::shot(&mut h, size, 1.0),
        1.0,
        h.view.platform,
    );
    // Text that fits: nothing runs past the popup's edge.
    let popup = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::unique("22nd-launcher")))
        .unwrap();
    assert!(popup.width() <= launcher::WIDTH + 0.5);
}

/// One frame of `h` at `size`, its texture updates kept in `tex`.
#[cfg(unix)]
fn tracked_frame(
    h: &mut Harness,
    tex: &mut crate::raster::Textures,
    size: egui::Vec2,
    events: Vec<Event>,
) -> egui::FullOutput {
    h.time += 0.1;
    let input = egui::RawInput {
        time: Some(h.time),
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let view = &mut h.view;
    let mut out = h.ctx.run_ui(input, |ui| view.ui(ui));
    tex.apply(&out.textures_delta);
    out.textures_delta.clear();
    out
}

#[cfg(unix)]
fn save_frame(h: &Harness, tex: &crate::raster::Textures, out: egui::FullOutput, path: &Path) {
    let ppp = out.pixels_per_point;
    let size = h.ctx.content_rect().size();
    let prims = h.ctx.tessellate(out.shapes, ppp);
    let px = ((size.x * ppp) as usize, (size.y * ppp) as usize);
    let img = crate::raster::render(&prims, tex, ppp, px, t().bg);
    crate::raster::save_png(path, &img, px).unwrap();
}

/// Screens for the report: the empty launcher, a search, and the account submenu.
/// Run with `TWENTY2ND_SCREENS=<dir> cargo test -p twenty2nd launcher_screens -- --ignored`.
#[cfg(unix)]
#[test]
#[ignore = "writes PNGs; run by hand"]
fn launcher_screens() {
    let Some(dir) = std::env::var_os("TWENTY2ND_SCREENS").map(std::path::PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    let (_dir, mut h) = tools_harness();
    h.view.select(Path::new("/r/app-x"));
    h.settle();
    let session = h.tab().leaves()[0].1;
    set_agent(&mut h, session, AgentKind::Claude);
    h.view.select(Path::new("/r/app"));
    h.settle();
    crate::theme::install_fonts(&h.ctx);
    crate::theme::install_style(&h.ctx);
    h.ctx.set_pixels_per_point(2.0);
    let size = egui::vec2(1440.0, 900.0);
    let mut tex = crate::raster::Textures::default();
    let mut shot = |h: &mut Harness, name: &str, events: Vec<Event>| {
        let mut out = tracked_frame(h, &mut tex, size, events);
        for _ in 0..3 {
            out = tracked_frame(h, &mut tex, size, Vec::new());
        }
        if name != "x" {
            save_frame(h, &tex, out, &dir.join(name));
        }
    };
    let key = |k: egui::Key| Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let cmd_key = |k: egui::Key| Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            mac_cmd: true,
            command: true,
            ..Default::default()
        },
    };
    // Every frame goes through `tracked_frame`, so the font atlas keeps every glyph.
    shot(&mut h, "1-main.png", Vec::new());
    shot(&mut h, "2-launcher-empty.png", vec![cmd_key(egui::Key::T)]);
    shot(&mut h, "x", vec![key(egui::Key::ArrowDown)]);
    shot(
        &mut h,
        "3-launcher-account-submenu.png",
        vec![key(egui::Key::ArrowRight)],
    );
    shot(&mut h, "x", vec![key(egui::Key::ArrowLeft)]);
    shot(&mut h, "x", vec![key(egui::Key::Escape)]);
    shot(&mut h, "x", vec![cmd_key(egui::Key::K)]);
    shot(
        &mut h,
        "4-launcher-search.png",
        vec![Event::Text("cl".into())],
    );
    std::fs::remove_file(dir.join("x")).ok();
}

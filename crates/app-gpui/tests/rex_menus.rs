//! Rex UI batch 2, Task M (spec §3.2, §4, G6/G7/G8; Codex #1 and #2): the sidebar's tab row
//! and worktree header menus, the pane header menu, the header click, the top-centre rename
//! prompt, a row's hover × and a header's ⊕ and collapse chevron. The first tests drive the
//! sidebar alone over a constructed list (the actions it reports); the rest drive the whole
//! shell over the rig.

mod support;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use gpui::{
    div, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Window,
};
use support::{sel, Harness};
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::lock;
use twenty2nd_core::geom::{vec2, Pos2, Rect};
use twenty2nd_core::models::sidebar::{SideList, SideSection, SideTab, SidebarAction, TabOp};
use twenty2nd_core::workspace::core::SPAWN_SIZE;
use twenty2nd_core::workspace::groups::WorktreeTabs;
use twenty2nd_core::workspace::layout::{self, LayoutFile};
use twenty2nd_core::workspace::panes::{PaneId, Tab};
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_design::theme::t;
use twenty2nd_gpui::launcher::prompt_rect;
use twenty2nd_gpui::sidebar::{self, SidebarState};
use twenty2nd_gpui::tab_status::TabStatus;
use twenty2nd_proto::{SessionId, SessionInfo};

type Log = Rc<RefCell<Vec<SidebarAction>>>;

struct Host {
    list: SideList,
    status: Vec<Vec<TabStatus>>,
    state: SidebarState,
    log: Log,
    term: FocusHandle,
    term_keys: Rc<RefCell<Vec<String>>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let log = Rc::clone(&self.log);
        let keys = Rc::clone(&self.term_keys);
        div()
            .size_full()
            .flex()
            .child(
                sidebar::sidebar(
                    &self.list,
                    &self.state,
                    t(),
                    Rc::new(move |action, _, _| log.borrow_mut().push(action)),
                )
                .tab_status(self.status.clone()),
            )
            .child(
                div()
                    .debug_selector(|| "term".into())
                    .track_focus(&self.term)
                    .flex_1()
                    .h_full()
                    .on_key_down(move |ev, _, _| {
                        keys.borrow_mut().push(ev.keystroke.key.clone());
                    }),
            )
    }
}

fn mount(h: &mut Harness, list: SideList) -> (Entity<Host>, Log) {
    let log: Log = Rc::default();
    let l = Rc::clone(&log);
    let host = h.mount(move |_, cx| {
        cx.new(|cx| Host {
            list,
            status: Vec::new(),
            state: SidebarState::default(),
            log: l,
            term: cx.focus_handle(),
            term_keys: Rc::default(),
        })
    });
    (host, log)
}

fn take(log: &Log) -> Vec<SidebarAction> {
    std::mem::take(&mut *log.borrow_mut())
}

fn tab(pane: u64, title: &str) -> SideTab {
    SideTab {
        pane: PaneId(pane),
        title: title.into(),
        cwd: None,
        agent: false,
        panes: 1,
        mark: None,
        selected: false,
    }
}

fn section(label: &str, rows: Vec<SideTab>) -> SideSection {
    SideSection {
        path: format!("/r/{label}").into(),
        label: label.into(),
        repo: None,
        dirty: false,
        repo_root: Some("/r/22nd".into()),
        can_branch: true,
        deletable: label != "main",
        collapsed: false,
        rows,
    }
}

/// `main` (zsh selected, Claude Code, vim), `feat` (cargo) and `empty` (no tab).
fn list() -> SideList {
    let mut zsh = tab(1, "zsh");
    zsh.selected = true;
    SideList {
        sections: vec![
            section("main", vec![zsh, tab(2, "Claude Code"), tab(4, "vim")]),
            section("feat", vec![tab(3, "cargo")]),
            section("empty", vec![]),
        ],
        reveal_selected: false,
        new_worktree: Some("/r/22nd".into()),
    }
}

fn centre(b: gpui::Bounds<gpui::Pixels>) -> (f32, f32) {
    let c = b.center();
    (f32::from(c.x), f32::from(c.y))
}

fn right_click_on(h: &mut Harness, selector: &'static str) {
    let (x, y) = centre(h.bounds_of(selector));
    h.right_click(x, y);
}

fn hover_on(h: &mut Harness, selector: &'static str) {
    let (x, y) = centre(h.bounds_of(selector));
    h.hover(x, y);
}

fn op(worktree: &str, pane: u64, op: TabOp) -> SidebarAction {
    SidebarAction::Tab {
        worktree: worktree.into(),
        pane: PaneId(pane),
        op,
    }
}

fn menu_labels(h: &mut Harness, host: &Entity<Host>) -> Vec<String> {
    h.read_entity(host, |v| v.state.menu_labels())
}

/// G6: a tab row's menu has Rex's entries in Rex's order (Move to Worktree for Move to
/// Session), each acting on that row's tab; Move Up is greyed on the first row and Move into
/// Current Tab on the current tab; the submenu lists the other worktrees.
#[test]
fn tab_row_menu_has_rexs_entries_and_acts_on_its_tab() {
    let mut h = Harness::new();
    let (host, log) = mount(&mut h, list());
    right_click_on(&mut h, "side-tab:0:1");
    assert_eq!(
        menu_labels(&mut h, &host),
        [
            "Rename Tab…",
            "Mute Tab",
            "Mark as Unread",
            "Move Tab Up",
            "Move Tab Down",
            "Move into Current Tab",
            "Move to Worktree",
            "Close Tab",
        ]
    );
    for (label, want) in [
        ("Rename Tab…", TabOp::Rename),
        ("Mute Tab", TabOp::Mute),
        ("Mark as Unread", TabOp::MarkUnread),
        ("Move Tab Up", TabOp::MoveUp),
        ("Move Tab Down", TabOp::MoveDown),
        ("Move into Current Tab", TabOp::MoveIntoCurrent),
        ("Close Tab", TabOp::Close),
    ] {
        right_click_on(&mut h, "side-tab:0:1");
        h.click_on(sel(format!("side-menu:{label}")));
        assert_eq!(take(&log), vec![op("/r/main", 2, want)], "{label}");
        assert!(
            !h.read_entity(&host, |v| v.state.menu_open()),
            "{label} closes it"
        );
    }
    // Move to Worktree ›: a submenu of the other headers.
    right_click_on(&mut h, "side-tab:0:1");
    h.click_on("side-menu:Move to Worktree");
    assert!(h.has_element("side-menu-submenu"));
    assert!(h.has_element("side-menu:empty"));
    assert!(!h.has_element("side-menu:main"), "not its own worktree");
    h.click_on("side-menu:feat");
    assert_eq!(
        take(&log),
        vec![op("/r/main", 2, TabOp::MoveTo("/r/feat".into()))]
    );
    // The first row cannot move up, the current tab cannot move into itself: greyed, inert.
    right_click_on(&mut h, "side-tab:0:0");
    h.click_on("side-menu:Move Tab Up");
    h.click_on("side-menu:Move into Current Tab");
    assert_eq!(take(&log), vec![], "greyed entries do nothing");
    assert!(h.read_entity(&host, |v| v.state.menu_open()));
    h.keys("escape");
    // The last row cannot move down.
    right_click_on(&mut h, "side-tab:0:2");
    h.click_on("side-menu:Move Tab Down");
    assert_eq!(take(&log), vec![]);
}

/// A muted tab's menu offers Unmute Tab.
#[test]
fn tab_row_menu_says_unmute_on_a_muted_tab() {
    let mut h = Harness::new();
    let (host, _) = mount(&mut h, list());
    h.update_entity(&host, |v, _, cx| {
        v.status = vec![
            vec![
                TabStatus::default(),
                TabStatus {
                    muted: true,
                    ..TabStatus::default()
                },
                TabStatus::default(),
            ],
            vec![TabStatus::default()],
            vec![],
        ];
        cx.notify();
    });
    right_click_on(&mut h, "side-tab:0:1");
    assert!(menu_labels(&mut h, &host).contains(&"Unmute Tab".to_owned()));
}

/// Keys work in the menus: ↓ / ↑ skip separators and greyed entries, Enter runs, → opens the
/// submenu and ← closes it, Esc closes the menu, and no key reaches the terminal, which gets
/// the keyboard back.
#[test]
fn menus_work_from_the_keyboard() {
    let mut h = Harness::new();
    let (host, log) = mount(&mut h, list());
    h.activate_window();
    let term = h.read_entity(&host, |v| v.term.clone());
    h.focus(&term);
    // First row (current, top): Move Tab Up and Move into Current Tab are greyed.
    right_click_on(&mut h, "side-tab:0:0");
    h.keys("down down down down enter");
    assert_eq!(take(&log), vec![op("/r/main", 1, TabOp::MoveDown)]);
    assert!(h.with_window(|w, _| term.is_focused(w)), "focus back");
    // ↑ wraps to the last entry.
    right_click_on(&mut h, "side-tab:0:1");
    h.keys("up enter");
    assert_eq!(take(&log), vec![op("/r/main", 2, TabOp::Close)]);
    // The submenu: → opens it on its first entry, ← closes it, Enter picks in it.
    right_click_on(&mut h, "side-tab:0:1");
    h.keys("up up right");
    assert!(h.has_element("side-menu-submenu"));
    h.keys("left");
    assert!(!h.has_element("side-menu-submenu"));
    h.keys("right down enter");
    assert_eq!(
        take(&log),
        vec![op("/r/main", 2, TabOp::MoveTo("/r/empty".into()))]
    );
    // Esc closes the menu and chooses nothing.
    right_click_on(&mut h, "side-head:feat");
    h.keys("down escape");
    assert!(!h.read_entity(&host, |v| v.state.menu_open()));
    assert_eq!(take(&log), vec![]);
    assert!(h.with_window(|w, _| term.is_focused(w)));
    assert!(
        h.read_entity(&host, |v| v.term_keys.borrow().is_empty()),
        "no key reached the terminal"
    );
}

/// G5 / §11.2: the header menu: New Tab in Worktree ─ Rename Worktree… ─ Collapse, Show
/// Changes, New Worktree… ─ Close All Tabs ─ Remove Repo, Refresh, Delete Worktree… last.
/// Close All Tabs sends `CloseWorktreeTabs` and is greyed on a worktree with no tab.
#[test]
fn header_menu_has_rexs_entries() {
    let mut h = Harness::new();
    let (host, log) = mount(&mut h, list());
    right_click_on(&mut h, "side-head:feat");
    assert_eq!(
        menu_labels(&mut h, &host),
        [
            "New Tab in Worktree",
            "Rename Worktree…",
            "Collapse",
            "Show Changes",
            "New Worktree…",
            "Close All Tabs",
            "Remove Repo from Sidebar",
            "Refresh Repos",
            "Delete Worktree…",
        ]
    );
    let feat = || "/r/feat".into();
    for (label, want) in [
        ("New Tab in Worktree", SidebarAction::NewTabIn(feat())),
        ("Rename Worktree…", SidebarAction::RenameWorktree(feat())),
        ("Collapse", SidebarAction::ToggleWorktreeCollapse(feat())),
        ("Close All Tabs", SidebarAction::CloseWorktreeTabs(feat())),
    ] {
        right_click_on(&mut h, "side-head:feat");
        h.click_on(sel(format!("side-menu:{label}")));
        assert_eq!(take(&log), vec![want], "{label}");
    }
    right_click_on(&mut h, "side-head:empty");
    h.click_on("side-menu:Close All Tabs");
    assert_eq!(take(&log), vec![], "nothing to close");
    h.keys("escape");
    // A collapsed header offers Expand.
    h.update_entity(&host, |v, _, cx| {
        v.list.sections[1].collapsed = true;
        cx.notify();
    });
    right_click_on(&mut h, "side-head:feat");
    assert!(menu_labels(&mut h, &host).contains(&"Expand".to_owned()));
}

/// Codex #2: a click on a header selects its worktree, even one with no tab.
#[test]
fn header_click_selects_even_an_empty_worktree() {
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, list());
    h.click_on("side-head:empty");
    assert_eq!(
        take(&log),
        vec![SidebarAction::SelectWorktree("/r/empty".into())]
    );
}

/// Codex #1: the × shows only on the row under the pointer (over the working dots) and
/// closes that tab, nothing else; a header under the pointer shows ⊕ and the chevron.
#[test]
fn hover_shows_the_rows_close_and_the_headers_tools() {
    let mut h = Harness::new();
    let (host, log) = mount(&mut h, list());
    assert!(!h.has_element("side-tab-close:0:1"));
    hover_on(&mut h, "side-tab:0:1");
    assert!(h.has_element("side-tab-close:0:1"));
    assert!(!h.has_element("side-tab-close:0:0"), "only the hovered row");
    h.click_on("side-tab-close:0:1");
    assert_eq!(
        take(&log),
        vec![op("/r/main", 2, TabOp::Close)],
        "no select"
    );
    // Rex's × sits at the capsule's right end (x≈213 of 232).
    let width = h.read_entity(&host, |v| v.state.width);
    let (x, _) = centre(h.bounds_of("side-tab-close:0:1"));
    assert!((x - (width - 19.0)).abs() <= 1.0, "× at {x}");
    // A header: ⊕ and the chevron, only while hovered.
    assert!(!h.has_element("side-head-add:main"));
    hover_on(&mut h, "side-head:main");
    assert!(h.has_element("side-head-add:main") && h.has_element("side-head-chevron:main"));
    assert!(
        !h.has_element("side-tab-close:0:1"),
        "the row lost the pointer"
    );
    h.click_on("side-head-add:main");
    assert_eq!(take(&log), vec![SidebarAction::NewTabIn("/r/main".into())]);
    h.click_on("side-head-chevron:main");
    assert_eq!(
        take(&log),
        vec![SidebarAction::ToggleWorktreeCollapse("/r/main".into())]
    );
}

/// A collapsed header keeps its place and hides its rows.
#[test]
fn a_collapsed_header_hides_its_rows() {
    let mut h = Harness::new();
    let mut l = list();
    l.sections[0].collapsed = true;
    let (_, _) = mount(&mut h, l);
    assert!(h.has_element("side-head:main"));
    assert!(!h.has_element("side-tab:0:0") && !h.has_element("side-tab:0:2"));
    assert!(h.has_element("side-tab:1:0"));
}

// ---- The whole shell over the rig: `/r/app` (main, one shell) and `/r/app-x` (x, empty). ----

const APP: &str = "/r/app";
const APP_X: &str = "/r/app-x";

fn selected(h: &mut Harness) -> Option<std::path::PathBuf> {
    h.core(|c| c.layout.selected.clone())
}

fn tabs_of(c: &WorkspaceCore, wt: &str) -> usize {
    c.layout
        .worktrees
        .get(Path::new(wt))
        .map_or(0, |w| w.tabs().count())
}

fn section_of(c: &WorkspaceCore, path: &str) -> usize {
    c.side_list()
        .sections
        .iter()
        .position(|s| s.path == Path::new(path))
        .expect("a section")
}

/// Codex #2: a click on an empty worktree's header selects it without opening a shell; the
/// title row's `+` then opens a tab there.
#[test]
fn header_click_on_an_empty_worktree_selects_it_and_plus_opens_a_tab_there() {
    let mut h = Harness::new();
    h.open_rig();
    assert_eq!(selected(&mut h).as_deref(), Some(Path::new(APP)));
    h.click_on("side-head:x");
    h.settle();
    assert_eq!(selected(&mut h).as_deref(), Some(Path::new(APP_X)));
    assert_eq!(h.core(|c| tabs_of(c, APP_X)), 0, "no shell opened");
    assert_eq!(h.core(|c| c.infos.len()), 1);
    let plus = h.button("title-tool-new-tab");
    h.click_rect(plus);
    h.wait_core("the tab in app-x", |c| {
        c.pending_spawns.is_empty() && tabs_of(c, APP_X) == 1 && c.infos.len() == 2
    });
    assert_eq!(selected(&mut h).as_deref(), Some(Path::new(APP_X)));
}

/// "New Tab in Worktree" (the menu and the hover ⊕) opens a tab in that worktree and
/// selects it.
#[test]
fn new_tab_in_worktree_from_the_menu_and_the_plus() {
    let mut h = Harness::new();
    h.open_rig();
    right_click_on(&mut h, "side-head:x");
    h.click_on("side-menu:New Tab in Worktree");
    h.wait_core("app-x's tab", |c| {
        c.pending_spawns.is_empty() && tabs_of(c, APP_X) == 1
    });
    assert_eq!(selected(&mut h).as_deref(), Some(Path::new(APP_X)));
    h.settle();
    hover_on(&mut h, "side-head:main");
    h.click_on("side-head-add:main");
    h.wait_core("app's second tab", |c| {
        c.pending_spawns.is_empty() && tabs_of(c, APP) == 2
    });
    assert_eq!(selected(&mut h).as_deref(), Some(Path::new(APP)));
}

/// G8: Rename Tab… from a row's menu opens the rename prompt at the top centre of the panes
/// (Rex's 330 × 88 panel, its hint under the field) for that row's tab, even one not
/// selected; Rename Worktree… names the header (the branch is untouched; empty restores it).
#[test]
fn rename_from_the_menus_through_the_top_centre_prompt() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::NewTab);
    h.wait_core("the second tab", |c| {
        c.pending_spawns.is_empty() && tabs_of(c, APP) == 2
    });
    h.settle();
    // The second tab is selected; rename the first from its row.
    let i = h.core(|c| section_of(c, APP));
    right_click_on(&mut h, sel(format!("side-tab:{i}:0")));
    h.click_on("side-menu:Rename Tab…");
    h.settle();
    assert!(h.has_element("launcher-hint:Type a new tab name"));
    let area = h.core(|c| c.cache.groups_area);
    let shell = h.shell();
    let launcher = h.read_entity(&shell, |s| s.launcher().clone());
    let (popup, _) = h.read_entity(&launcher, |l| l.rects());
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0));
    assert_eq!(popup, prompt_rect(area, screen));
    assert_eq!(popup.size(), vec2(330.0, 88.0));
    assert!((popup.center().x - area.center().x).abs() < 0.5, "centred");
    assert_eq!(popup.min.y, area.min.y + 69.0);
    h.type_text("api");
    h.keys("enter");
    h.settle();
    let titles = h.core(|c| {
        let s = &c.side_list().sections[section_of(c, APP)];
        s.rows.iter().map(|r| r.title.clone()).collect::<Vec<_>>()
    });
    assert_eq!(titles[0], "api", "the first tab is named");
    assert_ne!(titles[1], "api");
    // The worktree.
    right_click_on(&mut h, "side-head:main");
    h.click_on("side-menu:Rename Worktree…");
    h.settle();
    assert!(h.has_element("launcher-hint:Type a new worktree name"));
    let field = h.read_entity(&launcher, |l| l.field().clone());
    assert_eq!(h.read_entity(&field, |f| f.text().to_owned()), "main");
    h.type_text("core");
    h.keys("enter");
    h.settle();
    assert!(h.has_element("side-head:core"));
    assert_eq!(
        h.core(|c| c.layout.worktree_labels.get(Path::new(APP)).cloned()),
        Some("core".into())
    );
    right_click_on(&mut h, "side-head:core");
    h.click_on("side-menu:Rename Worktree…");
    h.keys("backspace enter");
    h.settle();
    assert!(h.has_element("side-head:main"), "empty restores the branch");
    assert!(h.core(|c| c.layout.worktree_labels.is_empty()));
}

/// Codex #1: the hover × closes the tab through the close flow (parked), ⇧⌘T brings it back
/// with the same session.
#[test]
fn hover_close_closes_the_tab_and_undo_brings_it_back() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::NewTab);
    h.wait_core("the second tab", |c| {
        c.pending_spawns.is_empty() && tabs_of(c, APP) == 2
    });
    h.settle();
    let i = h.core(|c| section_of(c, APP));
    let first: SessionId = h.core(|c| {
        c.layout.worktrees[Path::new(APP)]
            .tabs()
            .next()
            .unwrap()
            .leaves()[0]
            .1
    });
    let row = sel(format!("side-tab:{i}:0"));
    hover_on(&mut h, row);
    h.click_on(sel(format!("side-tab-close:{i}:0")));
    h.wait_core("the tab closed", |c| tabs_of(c, APP) == 1);
    assert_eq!(selected(&mut h).as_deref(), Some(Path::new(APP)));
    h.command(Command::UndoClose);
    h.wait_core("the undo", |c| tabs_of(c, APP) == 2);
    let back = h.core(|c| {
        c.layout.worktrees[Path::new(APP)]
            .tabs()
            .flat_map(|t| t.leaves())
            .any(|(_, s)| s == first)
    });
    assert!(back, "the same session came back");
}

fn shell_info(id: SessionId, tag: &str) -> SessionInfo {
    SessionInfo {
        id,
        tag: tag.into(),
        title: None,
        size: SPAWN_SIZE,
        exit: None,
        status: Default::default(),
    }
}

/// The chevron collapses a worktree (its rows go), saved: a relaunch over the saved layout
/// opens it collapsed.
#[test]
fn collapse_persists_across_a_relaunch() {
    let saved = {
        let mut h = Harness::new();
        h.open_rig();
        let i = h.core(|c| section_of(c, APP));
        assert!(h.has_element(sel(format!("side-tab:{i}:0"))));
        hover_on(&mut h, "side-head:main");
        h.click_on("side-head-chevron:main");
        h.settle();
        assert!(
            !h.has_element(sel(format!("side-tab:{i}:0"))),
            "rows hidden"
        );
        assert!(h.core(|c| c.side_list().sections[i].collapsed));
        let path = h.paths().layout();
        h.core_mut(|c| c.save_now());
        let saved = layout::load(&path);
        assert_eq!(saved.collapsed_worktrees, vec![Path::new(APP).to_owned()]);
        h.shutdown();
        saved
    };
    // Relaunch over that layout.
    let mut h = Harness::new();
    let path = h.paths().layout();
    let backend = h.backend();
    let mut layout = LayoutFile {
        epoch: Some(1),
        selected: Some(APP.into()),
        collapsed_worktrees: saved.collapsed_worktrees.clone(),
        ..LayoutFile::default()
    };
    let p = layout.alloc_pane();
    layout
        .worktrees
        .insert(APP.into(), WorktreeTabs::single(vec![Tab::new(p, 1)], 0));
    layout::save(&path, &layout).unwrap();
    *lock(&backend.next) = 2;
    backend.add_session(shell_info(1, APP));
    h.open_workspace(Harness::memory_ws());
    h.settle();
    let i = h.core(|c| section_of(c, APP));
    assert!(h.core(|c| c.side_list().sections[i].collapsed));
    assert!(h.has_element("side-head:main"));
    assert!(
        !h.has_element(sel(format!("side-tab:{i}:0"))),
        "still collapsed"
    );
    // The chevron expands it again.
    hover_on(&mut h, "side-head:main");
    h.click_on("side-head-chevron:main");
    h.settle();
    assert!(h.has_element(sel(format!("side-tab:{i}:0"))));
}

/// §4: the pane header's menu: Rename Pane…, Reset Terminal ─ Split Right, Split Down ─
/// Float Pane, Zoom Pane ─ Close Pane, run on that pane; Reset and Float greyed (no backing
/// feature), Zoom and Close greyed while the tab has one pane. Keys and Esc work.
#[test]
fn pane_header_menu_runs_on_its_pane() {
    let mut h = Harness::new();
    h.open_rig();
    let pane = h.frame().panes[0].pane;
    let header = sel(format!("hdr-{}", pane.0));
    right_click_on(&mut h, header);
    let shell = h.shell();
    let labels = h.read_entity(&shell, |s| s.pane_menu_labels());
    assert_eq!(
        labels,
        [
            "Rename Pane…",
            "Reset Terminal",
            "Split Right",
            "Split Down",
            "Float Pane",
            "Zoom Pane",
            "Close Pane",
        ]
    );
    // Greyed: nothing happens, the menu stays.
    h.click_on("pane-menu:Close Pane");
    h.click_on("pane-menu:Zoom Pane");
    assert!(h.read_entity(&shell, |s| s.pane_menu_labels().len()) > 0);
    h.click_on("pane-menu:Split Right");
    h.wait_core("the split", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == 2
    });
    h.settle();
    assert_eq!(h.frame().panes.len(), 2);
    // By keyboard on the first pane: ↓ to Split Down (Reset is greyed), Enter.
    right_click_on(&mut h, header);
    h.keys("down down enter");
    h.wait_core("the second split", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == 3
    });
    // Esc closes it; Zoom is enabled beside other panes.
    right_click_on(&mut h, header);
    h.keys("escape");
    assert!(h.read_entity(&shell, |s| s.pane_menu_labels().is_empty()));
    right_click_on(&mut h, header);
    h.click_on("pane-menu:Zoom Pane");
    h.settle();
    assert_eq!(h.frame().panes.len(), 1, "zoomed");
    assert_eq!(h.frame().panes[0].pane, pane);
}

/// Codex: Move to Worktree › with more worktrees than the window holds is capped to the window
/// and scrolls, so its last destinations can still be reached.
#[test]
fn a_long_move_to_worktree_submenu_fits_the_window() {
    let mut h = Harness::new();
    let mut l = list();
    for i in 0..40 {
        l.sections.push(section(&format!("wt{i}"), vec![]));
    }
    let (_host, _log) = mount(&mut h, l);
    h.resize(900.0, 600.0);
    right_click_on(&mut h, "side-tab:0:1");
    h.click_on("side-menu:Move to Worktree");
    assert!(h.has_element("side-menu-submenu"));
    let sub = h.bounds_of("side-menu-submenu");
    assert!(
        f32::from(sub.size.height) <= 600.0 - 16.0 + 0.5,
        "capped to the window: {:?}",
        sub.size.height
    );
    assert!(f32::from(sub.bottom()) <= 600.0, "inside the window");
}

/// Codex: scrolling a long submenu with the pointer resting on a highlighted row is not pulled
/// back to that row on the next frame.
#[test]
fn scrolling_a_long_submenu_is_not_pulled_back_to_the_highlight() {
    let mut h = Harness::new();
    let mut l = list();
    for i in 0..40 {
        l.sections.push(section(&format!("wt{i}"), vec![]));
    }
    let (_host, _log) = mount(&mut h, l);
    h.resize(900.0, 600.0);
    right_click_on(&mut h, "side-tab:0:1");
    h.click_on("side-menu:Move to Worktree");
    hover_on(&mut h, "side-menu:feat");
    let before = h.bounds_of("side-menu:feat");
    let (x, y) = centre(before);
    h.scroll_wheel(x, y, -400.0);
    h.run_until_idle();
    let after = h.bounds_of("side-menu:feat");
    assert!(
        f32::from(after.top()) < f32::from(before.top()) - 100.0,
        "the list scrolled and stayed: {:?} -> {:?}",
        before.top(),
        after.top()
    );
}

//! The Rex-style sidebar view through the Harness: a host view draws `sidebar::sidebar` over a
//! constructed `SideList` and collects the `SidebarAction`s it reports. Tests assert the
//! actions and the element bounds (core's layout functions'), never pixels.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render,
};
use gpui::{Styled as _, Window};
use support::Harness;
use twenty2nd_core::geom::{pos2, Rect};
use twenty2nd_core::models::sidebar::{
    side_cells, side_footer, side_layout, SideList, SideRow, SideSection, SideTab, SidebarAction,
    MIN_W, SIDE_FOOT_H, SIDE_HEAD_H, SIDE_ROW_H,
};
use twenty2nd_core::workspace::panes::PaneId;
use twenty2nd_design::fonts::{set_ui_text_size, UiTextSize};
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::t;
use twenty2nd_gpui::sidebar::{self, SidebarState};
use twenty2nd_gpui::tab_status::TabStatus;

type Log = Rc<RefCell<Vec<SidebarAction>>>;

/// The window's height (the Harness mounts 1280 x 800); the sidebar runs from the top.
const H: f32 = 800.0;

struct Host {
    list: SideList,
    status: Vec<Vec<TabStatus>>,
    state: SidebarState,
    log: Log,
    /// A focusable pane beside the sidebar standing in for a terminal: it logs the keys it
    /// receives.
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

/// A debug selector built at run time.
fn sel(s: impl Into<String>) -> &'static str {
    Box::leak(s.into().into_boxed_str())
}

fn tab(pane: u64, title: &str, cwd: Option<&str>) -> SideTab {
    SideTab {
        pane: PaneId(pane),
        title: title.into(),
        cwd: cwd.map(Into::into),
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

/// `main` (zsh selected, Claude Code) and `feat` (cargo), one repo.
fn small() -> SideList {
    let mut zsh = tab(1, "zsh", Some("~/code/22nd"));
    zsh.selected = true;
    let mut claude = tab(2, "Claude Code", None);
    claude.agent = true;
    SideList {
        sections: vec![
            section("main", vec![zsh, claude]),
            section("feat", vec![tab(3, "cargo", Some("~/code/22nd-feat"))]),
        ],
        reveal_selected: false,
        new_worktree: Some("/r/22nd".into()),
    }
}

fn centre(b: gpui::Bounds<gpui::Pixels>) -> (f32, f32) {
    let c = b.center();
    (f32::from(c.x), f32::from(c.y))
}

fn rect_of(b: gpui::Bounds<gpui::Pixels>) -> Rect {
    Rect::from_min_max(
        pos2(f32::from(b.origin.x), f32::from(b.origin.y)),
        pos2(
            f32::from(b.origin.x + b.size.width),
            f32::from(b.origin.y + b.size.height),
        ),
    )
}

fn assert_near(a: Rect, b: Rect, what: &str) {
    let close = |x: f32, y: f32| (x - y).abs() < 0.51;
    assert!(
        close(a.min.x, b.min.x)
            && close(a.min.y, b.min.y)
            && close(a.max.x, b.max.x)
            && close(a.max.y, b.max.y),
        "{what}: {a:?} vs {b:?}"
    );
}

/// G3: headers and rows only: no "Worktrees" head, counts, captions, Δ column, repo rows,
/// add-repo row, gear, help or accounts.
#[test]
fn structure_is_headers_and_rows_only() {
    let mut h = Harness::new();
    let (_, _) = mount(&mut h, small());
    for gone in [
        "side-head",
        "side-title",
        "side-meta",
        "side-refresh",
        "side-cols",
        "side-counts",
        "count:Running",
        "add-repo-row",
        "add-repo",
        "repo:22nd",
        "wt:main",
        "wt-delta:main",
        "side-gear",
        "side-gear-badge",
        "side-help",
        "account:0",
    ] {
        assert!(!h.has_element(gone), "{gone} is gone");
    }
    for here in [
        "side-head:main",
        "side-head:feat",
        "side-tab:0:0",
        "side-tab:0:1",
        "side-tab:1:0",
        "side-list",
        "side-foot",
    ] {
        assert!(h.has_element(here), "{here}");
    }
    // One repo: the header is the branch alone.
    assert!(h.has_element("side-head-label:main"));
    assert!(!h.has_element("side-head-repo:main"));
}

/// The list runs from the sidebar's top (the title area above belongs to the host), on
/// core's `side_layout`; the footer sits at the bottom.
#[test]
fn layout_follows_side_layout() {
    let mut h = Harness::new();
    let m = small();
    let (_, _) = mount(&mut h, m.clone());
    let side = rect_of(h.bounds_of("sidebar"));
    assert_eq!(side.width(), sidebar::DEFAULT_WIDTH);
    let list = rect_of(h.bounds_of("side-list"));
    let foot = rect_of(h.bounds_of("side-foot"));
    assert_near(
        foot,
        Rect::from_min_max(pos2(0.0, H - SIDE_FOOT_H), pos2(side.width(), H)),
        "footer",
    );
    assert!((list.min.y - 0.0).abs() < 0.51 && (list.max.y - foot.min.y).abs() < 0.51);
    for (row, (top, bottom)) in side_layout(list.min.y, &m) {
        let (name, h_want) = match row {
            SideRow::Head(i) => (format!("side-head:{}", m.sections[i].label), SIDE_HEAD_H),
            SideRow::Tab(i, j) => (format!("side-tab:{i}:{j}"), SIDE_ROW_H),
        };
        let b = rect_of(h.bounds_of(sel(name.clone())));
        assert!(
            (b.min.y - top).abs() < 0.51 && (b.max.y - bottom).abs() < 0.51,
            "{name}: {b:?} vs {top}..{bottom}"
        );
        assert!((b.height() - h_want).abs() < 0.51);
        if let SideRow::Tab(i, j) = row {
            // The tile and the title are core's `side_cells`.
            let cells = side_cells(b);
            assert_near(
                rect_of(h.bounds_of(sel(format!("side-tab-tile:{i}:{j}")))),
                cells.tile,
                "tile",
            );
            let label = rect_of(h.bounds_of(sel(format!("side-tab-label:{i}:{j}"))));
            assert!((label.min.x - cells.title.min.x).abs() < 0.51, "{label:?}");
        }
    }
    // The selected row: a fully round capsule on `side_cells`.
    let row = rect_of(h.bounds_of("side-tab:0:0"));
    let capsule = rect_of(h.bounds_of("side-tab-capsule:0:0"));
    assert_near(capsule, side_cells(row).capsule, "capsule");
    assert!(
        !h.has_element("side-tab-capsule:0:1"),
        "only the selected row"
    );
}

/// A row click selects the worktree and the tab (the shell focuses its pane); the label is
/// the hit area too. A header click selects its worktree (Codex #2, Task M).
#[test]
fn row_click_selects_worktree_and_tab() {
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, small());
    h.click_on("side-tab:1:0");
    assert_eq!(
        take(&log),
        vec![SidebarAction::SelectTab {
            worktree: "/r/feat".into(),
            pane: PaneId(3),
        }]
    );
    h.click_on("side-tab-label:0:1");
    assert_eq!(
        take(&log),
        vec![SidebarAction::SelectTab {
            worktree: "/r/main".into(),
            pane: PaneId(2),
        }]
    );
    h.click_on("side-head:feat");
    assert_eq!(
        take(&log),
        vec![SidebarAction::SelectWorktree("/r/feat".into())],
        "a header selects its worktree"
    );
}

/// `· repo` after the branch only when the list names it (several repos).
#[test]
fn header_names_repo_when_several() {
    let mut m = small();
    m.sections[1].repo = Some("lib".into());
    let mut h = Harness::new();
    let (_, _) = mount(&mut h, m);
    assert!(!h.has_element("side-head-repo:main"));
    assert!(h.has_element("side-head-repo:feat"));
    let label = rect_of(h.bounds_of("side-head-label:feat"));
    let repo = rect_of(h.bounds_of("side-head-repo:feat"));
    assert!(repo.min.x >= label.max.x - 0.51, "after the branch");
}

/// Owner answer 3: a small faint dot after the label while the worktree is dirty.
#[test]
fn dirty_dot_follows_the_header_label() {
    let mut m = small();
    m.sections[1].dirty = true;
    let mut h = Harness::new();
    let (host, _) = mount(&mut h, m);
    assert!(!h.has_element("side-dirty:main"));
    let label = rect_of(h.bounds_of("side-head-label:feat"));
    let dot = rect_of(h.bounds_of("side-dirty:feat"));
    let head = rect_of(h.bounds_of("side-head:feat"));
    assert!(dot.min.x >= label.max.x, "{dot:?} after {label:?}");
    assert!(dot.width() <= 5.0 && dot.height() <= 5.0, "small: {dot:?}");
    assert!(head.contains_rect(dot));
    let c = sidebar::SideColors::of(t());
    assert_eq!(c.dirty, t().faint, "faint");
    h.update_in(&host, |v, cx| {
        v.list.sections[1].dirty = false;
        cx.notify();
    });
    assert!(!h.has_element("side-dirty:feat"));
}

/// G9: the status marks on the tile and the row, from G1's extras.
#[test]
fn status_marks_on_the_tile_and_row() {
    let mut m = small();
    let rows = [
        (MarkKind::Waiting, "blue"),
        (MarkKind::Done, "blue"),
        (MarkKind::Error, "red"),
        (MarkKind::Running, ""),
        (MarkKind::Running, ""),
    ];
    m.sections[1].rows = rows
        .iter()
        .enumerate()
        .map(|(k, (mark, _))| {
            let mut t = tab(10 + k as u64, "zsh", Some("~"));
            t.mark = Some(*mark);
            t
        })
        .collect();
    let mut status = vec![vec![TabStatus::default(); 2], vec![TabStatus::default(); 5]];
    status[1][0].msg = Some("Allow edit of main.rs?".into());
    status[1][4].progress = Some(40);
    let mut h = Harness::new();
    let (host, _) = mount(&mut h, m);
    h.update_in(&host, |v, cx| {
        v.status = status;
        cx.notify();
    });
    for (k, (_, color)) in rows.iter().enumerate() {
        for c in ["blue", "red"] {
            let want = *color == c;
            assert_eq!(
                h.has_element(sel(format!("side-tab-dot-{c}:1:{k}"))),
                want,
                "row {k} {c}"
            );
        }
    }
    // The dot sits on the tile's top-right corner.
    let tile = rect_of(h.bounds_of("side-tab-tile:1:0"));
    let dot = rect_of(h.bounds_of("side-tab-dot-blue:1:0"));
    assert!(
        (dot.center().x - tile.max.x).abs() < 3.0,
        "{dot:?} {tile:?}"
    );
    assert!(
        (dot.center().y - tile.min.y).abs() < 3.0,
        "{dot:?} {tile:?}"
    );
    // The blocked tab's title is its message.
    assert!(!h.has_element("side-tab-cwd:1:0"));
    // Working without progress: the dots at the row's right end; with progress the pie, no
    // dots.
    assert!(h.has_element("side-tab-dots:1:3"));
    let row = rect_of(h.bounds_of("side-tab:1:3"));
    assert_near(
        rect_of(h.bounds_of("side-tab-dots:1:3")),
        side_cells(row).trail,
        "dots",
    );
    assert!(h.has_element("side-tab-pie:1:4"));
    assert!(!h.has_element("side-tab-dots:1:4"));
    assert!(!h.has_element("side-tab-dots:1:0"));
    // Idle rows: nothing.
    for name in [
        "side-tab-dots:0:0",
        "side-tab-dot-blue:0:0",
        "side-tab-pie:0:0",
    ] {
        assert!(!h.has_element(name), "{name}");
    }
    // The blocked message is the label's text: it is drawn, and its tooltip carries it.
    let label = rect_of(h.bounds_of("side-tab-label:1:0"));
    assert!(label.width() > 0.0);
}

/// A tab of several panes stacks tiles behind its own, up to three.
#[test]
fn tile_stacks_per_pane() {
    let mut m = small();
    m.sections[0].rows[0].panes = 2;
    m.sections[0].rows[1].panes = 5;
    let mut h = Harness::new();
    let (_, _) = mount(&mut h, m);
    assert!(h.has_element("side-tab-stack:0:0:1"));
    assert!(!h.has_element("side-tab-stack:0:0:2"));
    assert!(h.has_element("side-tab-stack:0:1:2"));
    assert!(!h.has_element("side-tab-stack:0:1:3"), "three at most");
    assert!(!h.has_element("side-tab-stack:1:0:1"), "one pane, one tile");
    let front = rect_of(h.bounds_of("side-tab-tile:0:0"));
    let back = rect_of(h.bounds_of("side-tab-stack:0:0:1"));
    assert!(back.min.y < front.min.y, "it peeks out above");
}

/// G4: a long title fades at the right edge (no ellipsis) and stops before the trail.
#[test]
fn long_titles_fade_before_the_trail() {
    let long = "a program title far too long for the sidebar's tab row to show whole";
    let mut m = small();
    m.sections[1].rows[0].title = long.into();
    let mut h = Harness::with_real_text();
    let (_, _) = mount(&mut h, m);
    let row = rect_of(h.bounds_of("side-tab:1:0"));
    let cells = side_cells(row);
    let fade = rect_of(h.bounds_of("side-tab-fade:1:0"));
    assert!((fade.max.x - cells.title.max.x).abs() < 0.51, "{fade:?}");
    assert!(
        !h.has_element("side-tab-fade:0:0"),
        "a short title has none"
    );
}

/// The footer: Rex's three icons at their places; New worktree and Add repo report their
/// actions; New worktree is absent without a git repo.
#[test]
fn footer_has_filter_new_worktree_and_add_repo() {
    let mut h = Harness::new();
    let (host, log) = mount(&mut h, small());
    let side = rect_of(h.bounds_of("sidebar"));
    let foot = rect_of(h.bounds_of("side-foot"));
    let (filter, new, add) = side_footer(foot);
    assert_near(rect_of(h.bounds_of("side-filter")), filter, "filter");
    assert_near(
        rect_of(h.bounds_of("side-new-worktree")),
        new,
        "new worktree",
    );
    assert_near(rect_of(h.bounds_of("side-add-repo")), add, "add repo");
    assert!(add.max.x <= side.max.x);
    h.click_on("side-new-worktree");
    h.click_on("side-add-repo");
    assert_eq!(
        take(&log),
        vec![
            SidebarAction::NewWorktree("/r/22nd".into()),
            SidebarAction::AddRepo
        ]
    );
    h.update_in(&host, |v, cx| {
        v.list.new_worktree = None;
        cx.notify();
    });
    assert!(!h.has_element("side-new-worktree"));
}

/// The footer fits the narrowest sidebar: nothing overlaps or runs out.
#[test]
fn footer_fits_at_min_width() {
    let mut h = Harness::new();
    let (host, _) = mount(&mut h, small());
    h.update_in(&host, |v, cx| {
        v.state.width = MIN_W;
        cx.notify();
    });
    let filter = rect_of(h.bounds_of("side-filter"));
    let new = rect_of(h.bounds_of("side-new-worktree"));
    let add = rect_of(h.bounds_of("side-add-repo"));
    assert!(filter.max.x <= new.min.x && new.max.x <= add.min.x);
    assert!(add.max.x <= MIN_W);
}

/// The filter: its glyph opens a capsule field that holds the keys; typing keeps the matching
/// rows (and their headers); Esc closes it, clears it and gives the keys back.
#[test]
fn filter_keeps_matching_rows_and_esc_closes_it() {
    let mut h = Harness::new();
    let (host, log) = mount(&mut h, small());
    h.activate_window();
    let term = h.read_entity(&host, |v| v.term.clone());
    h.focus(&term);
    h.click_on("side-filter");
    assert!(h.has_element("side-filter-field"));
    assert!(h.read_entity(&host, |v| v.state.filter_open()));
    h.type_text("cargo");
    assert!(h.has_element("side-head:feat"));
    assert!(!h.has_element("side-head:main"), "no row of main matches");
    assert!(h.has_element("side-tab:0:0"), "feat's row, now first");
    assert!(!h.has_element("side-tab:1:0"));
    // A click on a filtered row selects that tab.
    h.click_on("side-tab:0:0");
    assert_eq!(
        take(&log),
        vec![SidebarAction::SelectTab {
            worktree: "/r/feat".into(),
            pane: PaneId(3),
        }]
    );
    let keys = |h: &mut Harness| h.read_entity(&host, |v| v.term_keys.borrow().clone());
    h.click_on("side-filter-field");
    h.keys("escape");
    assert!(!h.has_element("side-filter-field"));
    assert!(h.has_element("side-head:main"), "every row is back");
    assert!(
        keys(&mut h).is_empty(),
        "the typing never reached the terminal"
    );
    assert!(
        h.with_window(|window, _| term.is_focused(window)),
        "the keys go back"
    );
    // Reopened: empty.
    h.click_on("side-filter");
    let text = h.app(|cx| h_text(&host, cx));
    assert_eq!(text, "");
}

fn h_text(host: &Entity<Host>, cx: &mut gpui::App) -> String {
    host.read(cx).state.filter_text(cx)
}

/// The header's menu (G5): Show Changes, New Worktree…, Delete Worktree… (not for a main
/// worktree), Remove Repo from Sidebar, Refresh Repos; an outside click closes it.
#[test]
fn header_menu_offers_worktree_actions() {
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, small());
    let (x, y) = centre(h.bounds_of("side-head:feat"));
    h.right_click(x, y);
    for item in [
        "Show Changes",
        "New Worktree…",
        "Delete Worktree…",
        "Refresh Repos",
    ] {
        assert!(h.has_element(sel(format!("side-menu:{item}"))), "{item}");
    }
    h.click_on("side-menu:Delete Worktree…");
    assert_eq!(
        take(&log),
        vec![SidebarAction::DeleteWorktree {
            repo: "/r/22nd".into(),
            worktree: "/r/feat".into(),
        }]
    );
    assert!(!h.has_element("side-menu:Delete Worktree…"));
    h.right_click(x, y);
    h.click_on("side-menu:Show Changes");
    h.right_click(x, y);
    h.click_on("side-menu:New Worktree…");
    h.right_click(x, y);
    h.click_on("side-menu:Remove Repo from Sidebar");
    h.right_click(x, y);
    h.click_on("side-menu:Refresh Repos");
    assert_eq!(
        take(&log),
        vec![
            SidebarAction::OpenChanges("/r/feat".into()),
            SidebarAction::NewWorktree("/r/22nd".into()),
            SidebarAction::RemoveRepo("/r/22nd".into()),
            SidebarAction::Refresh,
        ]
    );
    // A main worktree cannot be deleted from here.
    let (x, y) = centre(h.bounds_of("side-head:main"));
    h.right_click(x, y);
    assert!(h.has_element("side-menu:Show Changes"));
    assert!(!h.has_element("side-menu:Delete Worktree…"));
    // An outside click closes the menu and reports nothing.
    h.click(900.0, 400.0);
    assert!(!h.has_element("side-menu:Show Changes"));
    assert_eq!(take(&log), vec![]);
}

#[test]
fn esc_closes_header_menu_and_sends_nothing() {
    let mut h = Harness::new();
    let (host, log) = mount(&mut h, small());
    h.activate_window();
    let term = h.read_entity(&host, |v| v.term.clone());
    h.focus(&term);
    // The terminal gets keys while it has the focus.
    h.keys("a");
    let keys = |h: &mut Harness| h.read_entity(&host, |v| v.term_keys.borrow().clone());
    assert_eq!(keys(&mut h), vec!["a"]);

    let (x, y) = centre(h.bounds_of("side-head:feat"));
    h.right_click(x, y);
    assert!(h.has_element("side-menu:Delete Worktree…"));
    assert!(h.read_entity(&host, |v| v.state.menu_open()));
    assert!(
        !h.with_window(|window, _| term.is_focused(window)),
        "the menu holds the keys"
    );
    h.keys("escape");
    assert!(
        !h.has_element("side-menu:Delete Worktree…"),
        "Esc closes it"
    );
    assert!(!h.read_entity(&host, |v| v.state.menu_open()));
    assert_eq!(take(&log), vec![], "Esc chooses nothing");
    assert_eq!(
        keys(&mut h),
        vec!["a"],
        "the Esc never reached the terminal"
    );
    assert!(
        h.with_window(|window, _| term.is_focused(window)),
        "focus restored"
    );
    // Choosing an entry gives the focus back too.
    h.right_click(x, y);
    h.click_on("side-menu:Delete Worktree…");
    assert_eq!(take(&log).len(), 1);
    assert!(
        h.with_window(|window, _| term.is_focused(window)),
        "focus restored after a choice"
    );
}

#[test]
fn scroll_reaches_last_row() {
    let rows = (0..40)
        .map(|i| tab(i, &format!("tab-{i:02}"), None))
        .collect();
    let mut m = small();
    m.sections = vec![section("many", rows)];
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, m);
    let list = rect_of(h.bounds_of("side-list"));
    let last = rect_of(h.bounds_of("side-tab:0:39"));
    assert!(last.min.y > list.max.y, "starts below the fold: {last:?}");
    let (x, y) = centre(h.bounds_of("side-list"));
    for _ in 0..10 {
        h.scroll_wheel(x, y, -200.0);
    }
    let last = rect_of(h.bounds_of("side-tab:0:39"));
    assert!(list.contains_rect(last), "{last:?} not within {list:?}");
    assert!(
        (last.max.y - list.max.y).abs() < 0.51,
        "the last row ends the list"
    );
    let (cx, cy) = centre(h.bounds_of("side-tab-label:0:39"));
    h.click(cx, cy);
    assert_eq!(
        take(&log),
        vec![SidebarAction::SelectTab {
            worktree: "/r/many".into(),
            pane: PaneId(39),
        }]
    );
}

#[test]
fn reveal_selected_scrolls_the_selected_row_into_view() {
    let mut rows: Vec<SideTab> = (0..40).map(|i| tab(i, &format!("t{i}"), None)).collect();
    rows[33].selected = true;
    let mut m = small();
    m.sections = vec![section("many", rows)];
    m.reveal_selected = true;
    let mut h = Harness::new();
    let (_, _) = mount(&mut h, m);
    let list = rect_of(h.bounds_of("side-list"));
    let row = rect_of(h.bounds_of("side-tab:0:33"));
    assert!(list.contains_rect(row), "{row:?} not within {list:?}");
}

/// Resets the text size when a test ends, also on a failure.
struct TextSize;

impl Drop for TextSize {
    fn drop(&mut self) {
        set_ui_text_size(UiTextSize::Medium);
    }
}

#[test]
fn large_text_stays_in_its_rows() {
    let _reset = TextSize;
    set_ui_text_size(UiTextSize::Large);
    let mut h = Harness::with_real_text();
    let (_, _) = mount(&mut h, small());
    let head = rect_of(h.bounds_of("side-head:main"));
    let label = rect_of(h.bounds_of("side-head-label:main"));
    assert!(
        label.height() > 0.0 && head.contains_rect(label),
        "{label:?}"
    );
    let row = rect_of(h.bounds_of("side-tab:0:0"));
    let title = rect_of(h.bounds_of("side-tab-label:0:0"));
    assert!(title.height() > 0.0);
    assert!(
        title.min.y >= row.min.y && title.max.y <= row.max.y,
        "{title:?}"
    );
}

/// Colour only where it carries meaning: the tile is the neutral token, never a repo hue;
/// the selected capsule is the Rex token.
#[test]
fn tiles_are_neutral_and_the_capsule_is_the_token() {
    for theme in [
        twenty2nd_design::theme::dark(),
        twenty2nd_design::theme::light(),
    ] {
        let c = sidebar::SideColors::of(theme);
        assert!(!theme.repo_hues.contains(&c.tile));
        assert!(!theme.repo_hues.contains(&c.capsule));
    }
    let dark = sidebar::SideColors::of(twenty2nd_design::theme::dark());
    assert_eq!(dark.capsule, twenty2nd_design::tokens::COLOR_SIDE_CAPSULE);
}

#[test]
fn reading_a_working_row_is_reported() {
    let mut m = small();
    assert!(!sidebar::holds_running(&m));
    m.sections[1].rows[0].mark = Some(MarkKind::Running);
    assert!(sidebar::holds_running(&m));
}

/// No repo yet: the empty state and its Add Repo… button, the footer still there.
#[test]
fn empty_list_shows_the_way_in() {
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, SideList::default());
    assert!(h.has_element("side-empty"));
    assert!(h.has_element("side-foot"));
    h.click_on("side-empty-add");
    assert_eq!(take(&log), vec![SidebarAction::AddRepo]);
}

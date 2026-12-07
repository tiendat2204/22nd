//! The sidebar view through the Harness: a host view draws `sidebar::sidebar` over a constructed
//! `SidebarModel` and collects the `SidebarAction`s it reports. Tests assert the actions and the
//! element bounds (the core layout functions'), never pixels.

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
use twenty2nd_core::models::measure::{Measure, TextStyle};
use twenty2nd_core::models::sidebar::{
    list_layout, side_regions_with, tab_cells, tab_fill, worktree_cells, ListRow, RepoRow,
    SidebarAction, SidebarModel, StatusCounts, TabRow, WorktreeRow, CALM_HEAD_H, COUNTS_H,
};
use twenty2nd_core::workspace::panes::PaneId;
use twenty2nd_design::fonts::{set_ui_text_size, UiTextSize};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::status::MarkKind;
use twenty2nd_design::theme::t;
use twenty2nd_gpui::kit::measure::GpuiMeasure;
use twenty2nd_gpui::sidebar::{self, calm_counts, head_meta, SidebarState};

type Log = Rc<RefCell<Vec<SidebarAction>>>;

/// The window's height (the Harness mounts 1280 x 800); the sidebar runs from the top.
const H: f32 = 800.0;

struct Host {
    model: SidebarModel,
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
            .child(sidebar::sidebar(
                &self.model,
                &self.state,
                t(),
                Rc::new(move |action, _, _| log.borrow_mut().push(action)),
            ))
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

fn mount(h: &mut Harness, model: SidebarModel) -> (Entity<Host>, Log) {
    let log: Log = Rc::default();
    let l = Rc::clone(&log);
    let host = h.mount(move |_, cx| {
        cx.new(|cx| Host {
            model,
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

fn wt(label: &str, dirty: Option<u32>, mark: Option<MarkKind>) -> WorktreeRow {
    WorktreeRow {
        path: format!("/r/{label}").into(),
        label: label.into(),
        dirty,
        mark,
        selected: false,
        unread: false,
        deletable: true,
    }
}

fn repo(name: &str, worktrees: Vec<WorktreeRow>) -> RepoRow {
    RepoRow {
        name: name.into(),
        root: format!("/r/{name}").into(),
        collapsed: false,
        can_branch: true,
        error: None,
        worktrees,
        lang: Some("rust"),
    }
}

fn model(repos: Vec<RepoRow>) -> SidebarModel {
    SidebarModel {
        repos,
        root_label: Some("~/code".into()),
        counts: StatusCounts {
            running: 1,
            waiting: 0,
            done: 2,
        },
        ..SidebarModel::default()
    }
}

/// One repo `22nd` with `main` (clean, running) and `feat` (Δ3, waiting).
fn small() -> SidebarModel {
    model(vec![repo(
        "22nd",
        vec![
            wt("main", Some(0), Some(MarkKind::Running)),
            wt("feat", Some(3), Some(MarkKind::Waiting)),
        ],
    )])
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

#[test]
fn row_click_emits_select() {
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, small());
    h.click_on("wt:feat");
    assert_eq!(take(&log), vec![SidebarAction::Select("/r/feat".into())]);
    // A click on the branch text selects too (the whole row is the hit area).
    h.click_on("wt-label:main");
    assert_eq!(take(&log), vec![SidebarAction::Select("/r/main".into())]);
}

#[test]
fn delta_and_trash_have_separate_hit_areas() {
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, small());
    // The cells are core's `worktree_cells` of the row.
    let row = rect_of(h.bounds_of("wt:feat"));
    let (delta, mark) = worktree_cells(row);
    assert_near(rect_of(h.bounds_of("wt-delta:feat")), delta, "Δ cell");
    assert_near(rect_of(h.bounds_of("wt-mark:feat")), mark, "mark cell");

    let (dx, dy) = centre(h.bounds_of("wt-delta:feat"));
    h.hover(dx, dy);
    h.click(dx, dy);
    assert_eq!(
        take(&log),
        vec![SidebarAction::OpenChanges("/r/feat".into())]
    );
    let (mx, my) = centre(h.bounds_of("wt-mark:feat"));
    h.hover(mx, my);
    assert!(h.has_element("wt-trash:feat"));
    h.click(mx, my);
    assert_eq!(
        take(&log),
        vec![SidebarAction::DeleteWorktree {
            repo: "/r/22nd".into(),
            worktree: "/r/feat".into(),
        }]
    );
    // A clean worktree's Δ is not a button: a click there selects the row.
    let (dx, dy) = centre(h.bounds_of("wt-delta:main"));
    h.click(dx, dy);
    assert_eq!(take(&log), vec![SidebarAction::Select("/r/main".into())]);
}

#[test]
fn undeletable_rows_have_no_trash() {
    let mut m = small();
    m.repos[0].worktrees[0].deletable = false;
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, m);
    assert!(!h.has_element("wt-trash:main"));
    assert!(h.has_element("wt-trash:feat"));
    let (mx, my) = centre(h.bounds_of("wt-mark:main"));
    h.click(mx, my);
    assert_eq!(take(&log), vec![SidebarAction::Select("/r/main".into())]);
}

#[test]
fn gear_click_emits_open_settings_popover() {
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, small());
    h.click_on("side-gear");
    assert_eq!(take(&log), vec![SidebarAction::OpenSettingsPopover]);
    h.click_on("side-help");
    assert_eq!(take(&log), vec![SidebarAction::Help]);
}

#[test]
fn gear_badge_dot_shows_only_when_asked() {
    let mut h = Harness::new();
    let (host, _) = mount(&mut h, small());
    assert!(!h.has_element("side-gear-badge"));
    h.update_in(&host, |v, cx| {
        v.model.gear_badge = true;
        cx.notify();
    });
    assert!(h.has_element("side-gear-badge"));
    let gear = rect_of(h.bounds_of("side-gear"));
    let dot = rect_of(h.bounds_of("side-gear-badge"));
    assert!(gear.contains_rect(dot), "{dot:?} outside {gear:?}");
}

#[test]
fn collapse_toggles_repo() {
    let mut h = Harness::new();
    let (host, log) = mount(&mut h, small());
    h.click_on("repo:22nd");
    assert_eq!(
        take(&log),
        vec![SidebarAction::ToggleCollapse("/r/22nd".into())]
    );
    assert!(h.has_element("wt:main"));
    h.update_in(&host, |v, cx| {
        v.model.repos[0].collapsed = true;
        cx.notify();
    });
    assert!(!h.has_element("wt:main"), "a collapsed repo hides its rows");
    h.click_on("repo:22nd");
    assert_eq!(
        take(&log),
        vec![SidebarAction::ToggleCollapse("/r/22nd".into())]
    );
}

#[test]
fn plus_emits_new_worktree() {
    let mut h = Harness::new();
    let (host, log) = mount(&mut h, small());
    let (x, y) = centre(h.bounds_of("repo:22nd"));
    h.hover(x, y);
    h.click_on("repo-plus:22nd");
    assert_eq!(
        take(&log),
        vec![SidebarAction::NewWorktree("/r/22nd".into())],
        "the plus does not also collapse the repo"
    );
    // Folders cannot branch: no plus.
    h.update_in(&host, |v, cx| {
        v.model.repos[0].can_branch = false;
        cx.notify();
    });
    assert!(!h.has_element("repo-plus:22nd"));
}

#[test]
fn right_click_offers_row_menus() {
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, small());
    let (x, y) = centre(h.bounds_of("repo:22nd"));
    h.right_click(x, y);
    assert!(h.has_element("side-menu:New worktree…"));
    h.click_on("side-menu:Remove repo from sidebar");
    assert_eq!(
        take(&log),
        vec![SidebarAction::RemoveRepo("/r/22nd".into())]
    );
    assert!(!h.has_element("side-menu:Remove repo from sidebar"));

    let (x, y) = centre(h.bounds_of("wt:feat"));
    h.right_click(x, y);
    h.click_on("side-menu:Delete worktree…");
    assert_eq!(
        take(&log),
        vec![SidebarAction::DeleteWorktree {
            repo: "/r/22nd".into(),
            worktree: "/r/feat".into(),
        }]
    );

    // An outside click closes the menu and reports nothing.
    let (x, y) = centre(h.bounds_of("wt:main"));
    h.right_click(x, y);
    assert!(h.has_element("side-menu:New worktree…"));
    h.click(900.0, 400.0);
    assert!(!h.has_element("side-menu:New worktree…"));
    assert_eq!(take(&log), vec![]);
}

#[test]
fn head_refresh_and_add_repo_emit() {
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, small());
    h.click_on("side-refresh");
    h.click_on("add-repo");
    assert_eq!(
        take(&log),
        vec![SidebarAction::Refresh, SidebarAction::AddRepo]
    );
}

#[test]
fn layout_follows_side_regions_and_list_layout() {
    let mut h = Harness::new();
    let mut m = small();
    m.repos[0].error = Some("cannot read worktrees".into());
    m.other = vec![wt("loose", None, None)];
    let (_, _) = mount(&mut h, m.clone());
    let side = rect_of(h.bounds_of("sidebar"));
    assert_eq!(side.width(), sidebar::DEFAULT_WIDTH);
    let g = side_regions_with(
        Rect::from_min_max(pos2(0.0, 0.0), pos2(side.width(), H)),
        CALM_HEAD_H,
    );
    for (name, want) in [
        ("side-head", g.head),
        ("side-cols", g.cols),
        ("side-list", g.list),
        ("side-counts", g.counts),
        ("side-foot", g.foot),
    ] {
        assert_near(rect_of(h.bounds_of(name)), want, name);
    }
    for (row, (top, bottom)) in list_layout(g.list.min.y, &m) {
        let name = match row {
            ListRow::Repo(i) => format!("repo:{}", m.repos[i].name),
            ListRow::RepoError(i) => format!("repo-error:{}", m.repos[i].name),
            ListRow::Worktree(i, j) => format!("wt:{}", m.repos[i].worktrees[j].label),
            ListRow::OtherHead => "other-head".into(),
            ListRow::Other(j) => format!("wt:{}", m.other[j].label),
            ListRow::AddRepo => "add-repo-row".into(),
            ListRow::Tab(k) => format!("side-tab:{k}"),
        };
        let b = rect_of(h.bounds_of(sel(name.clone())));
        assert!(
            (b.min.y - top).abs() < 0.51 && (b.max.y - bottom).abs() < 0.51,
            "{name}: {b:?} vs {top}..{bottom}"
        );
    }
}

#[test]
fn long_names_truncate_before_columns() {
    let long = "feature/a-really-long-branch-name-that-cannot-fit-the-sidebar";
    let mut m = small();
    m.repos[0].worktrees[1].label = long.into();
    m.repos[0].name = "a-repository-with-a-name-far-too-long-for-the-row".into();
    let mut h = Harness::with_real_text();
    let (_, _) = mount(&mut h, m.clone());
    let row = rect_of(h.bounds_of(sel(format!("wt:{long}"))));
    let label = rect_of(h.bounds_of(sel(format!("wt-label:{long}"))));
    let (delta, _) = worktree_cells(row);
    assert!(label.width() > 40.0, "the label is drawn: {label:?}");
    assert!(
        label.max.x <= delta.min.x,
        "{label:?} runs into Δ {delta:?}"
    );
    // The view cuts with core's fit_width, so the text is the cut one.
    let shown =
        h.with_window(|window, _| sidebar::branch_text(&GpuiMeasure(window), long, row.width()));
    assert!(shown.ends_with('…'), "{shown}");
    let w = h.with_window(|window, _| GpuiMeasure(window).width(&shown, TextStyle::Side));
    assert!((label.width() - w).abs() < 1.0, "{} vs {w}", label.width());
    let name = rect_of(h.bounds_of(sel(format!("repo-name:{}", m.repos[0].name))));
    let lang = rect_of(h.bounds_of(sel(format!("repo-lang:{}", m.repos[0].name))));
    assert!(name.max.x <= lang.min.x, "{name:?} runs into {lang:?}");
}

#[test]
fn scroll_reaches_last_worktree() {
    let trees = (0..40)
        .map(|i| wt(&format!("tree-{i:02}"), Some(i), None))
        .collect();
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, model(vec![repo("many", trees)]));
    let list = rect_of(h.bounds_of("side-list"));
    let last = rect_of(h.bounds_of("wt:tree-39"));
    assert!(last.min.y > list.max.y, "starts below the fold: {last:?}");
    let (x, y) = centre(h.bounds_of("side-list"));
    for _ in 0..10 {
        h.scroll_wheel(x, y, -200.0);
    }
    let last = rect_of(h.bounds_of("wt:tree-39"));
    assert!(list.contains_rect(last), "{last:?} not within {list:?}");
    // The add-repo row ends the list at its bottom.
    let add = rect_of(h.bounds_of("add-repo-row"));
    assert!((add.max.y - list.max.y).abs() < 0.51, "{add:?} vs {list:?}");
    let (cx, cy) = centre(h.bounds_of("wt-label:tree-39"));
    h.click(cx, cy);
    assert_eq!(take(&log), vec![SidebarAction::Select("/r/tree-39".into())]);
}

#[test]
fn reveal_selected_scrolls_the_selected_row_into_view() {
    let mut trees: Vec<WorktreeRow> = (0..40)
        .map(|i| wt(&format!("tree-{i:02}"), Some(0), None))
        .collect();
    trees[33].selected = true;
    let mut m = model(vec![repo("many", trees)]);
    m.reveal_selected = true;
    let mut h = Harness::new();
    let (_, _) = mount(&mut h, m);
    let list = rect_of(h.bounds_of("side-list"));
    let row = rect_of(h.bounds_of("wt:tree-33"));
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
fn large_text_keeps_the_sidebar_head() {
    let _reset = TextSize;
    set_ui_text_size(UiTextSize::Large);
    let mut h = Harness::with_real_text();
    let (_, _) = mount(&mut h, small());
    let head = rect_of(h.bounds_of("side-head"));
    for name in ["side-title", "side-meta"] {
        let r = rect_of(h.bounds_of(name));
        assert!(r.height() > 0.0, "{name} drawn");
        assert!(
            head.contains_rect(r),
            "{name} {r:?} outside the head {head:?}"
        );
    }
    let counts = rect_of(h.bounds_of("side-counts"));
    assert!((counts.height() - COUNTS_H).abs() < 0.51, "{counts:?}");
    for name in ["count:Running", "count:Waiting", "count:Done"] {
        let r = rect_of(h.bounds_of(name));
        assert!(r.height() > 0.0, "{name} drawn");
        assert!(counts.contains_rect(r), "{name} {r:?} outside {counts:?}");
    }
}

#[test]
fn repo_plate_is_neutral() {
    let mut h = Harness::new();
    let (_, _) = mount(&mut h, small());
    assert!(h.has_element("repo-plate:22nd"));
    for theme in [
        twenty2nd_design::theme::dark(),
        twenty2nd_design::theme::light(),
    ] {
        let c = sidebar::SideColors::of(theme);
        let p = twenty2nd_gpui::palette::Palette::of(theme);
        assert_eq!(c.plate, p.plate, "{}", theme.name);
        assert_eq!(c.plate_glyph, p.glyph, "{}", theme.name);
        assert!(!theme.repo_hues.contains(&c.plate));
        assert_eq!((c.delta, c.delta_zero), (p.delta, p.delta_zero));
        assert_eq!(c.row_fill_selected, theme.selection);
    }
}

#[test]
fn footer_accounts_fit_at_min_width() {
    use twenty2nd_accounts::Tool;
    let mut m = small();
    m.footer_accounts = vec![
        (Tool::Claude, "someone-with-a-long-account-name".into()),
        (Tool::Codex, "another-long-account-name".into()),
    ];
    let mut h = Harness::with_real_text();
    let (host, _) = mount(&mut h, m);
    h.update_in(&host, |v, cx| {
        v.state.width = twenty2nd_core::models::sidebar::MIN_W;
        cx.notify();
    });
    let help = rect_of(h.bounds_of("side-help"));
    let a = rect_of(h.bounds_of("account:0"));
    let b = rect_of(h.bounds_of("account:1"));
    assert!(a.min.x >= help.max.x, "{a:?} overlaps ? {help:?}");
    assert!(a.max.x <= b.min.x, "{a:?} overlaps {b:?}");
    assert!(b.max.x <= twenty2nd_core::models::sidebar::MIN_W, "{b:?}");
}

#[test]
fn reading_a_running_mark_is_reported() {
    let m = small();
    assert!(sidebar::holds_running(&m));
    let mut calm = model(vec![repo(
        "r",
        vec![wt("a", Some(0), Some(MarkKind::Done))],
    )]);
    calm.counts.running = 0;
    assert!(!sidebar::holds_running(&calm));
}

#[test]
fn esc_closes_row_menu_and_sends_nothing() {
    let mut h = Harness::new();
    let (host, log) = mount(&mut h, small());
    h.activate_window();
    let term = h.read_entity(&host, |v| v.term.clone());
    h.focus(&term);
    // The terminal gets keys while it has the focus.
    h.keys("a");
    let keys = |h: &mut Harness| h.read_entity(&host, |v| v.term_keys.borrow().clone());
    assert_eq!(keys(&mut h), vec!["a"]);

    let (x, y) = centre(h.bounds_of("wt:feat"));
    h.right_click(x, y);
    assert!(h.has_element("side-menu:Delete worktree…"));
    assert!(h.read_entity(&host, |v| v.state.menu_open()));
    assert!(
        !h.with_window(|window, _| term.is_focused(window)),
        "the menu holds the keys"
    );

    h.keys("escape");
    assert!(
        !h.has_element("side-menu:Delete worktree…"),
        "Esc closes the menu"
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
    h.click_on("side-menu:Delete worktree…");
    assert_eq!(take(&log).len(), 1);
    assert!(
        h.with_window(|window, _| term.is_focused(window)),
        "focus restored after a choice"
    );
}

/// UX1 C: a calm head at Rex's scale: a small `Worktrees` label over one small line of the
/// counts and the root, not the 26 pt Doto title over a CAPS line.
#[test]
fn head_is_calm() {
    let mut h = Harness::new();
    let (_, _) = mount(&mut h, small());
    let head = rect_of(h.bounds_of("side-head"));
    assert!((head.height() - CALM_HEAD_H).abs() < 0.51, "{head:?}");
    let title = rect_of(h.bounds_of("side-title"));
    assert!(title.height() <= 18.0, "{title:?}");
    let meta = rect_of(h.bounds_of("side-meta"));
    assert!(
        meta.min.y >= title.max.y,
        "the meta line sits under the label"
    );
    assert!(head.contains_rect(meta) && head.contains_rect(title));
    assert_eq!(calm_counts(3, 1), "3 repos · 1 tree");
}

/// Fix round 1: at the default width the root keeps at least its last path component (Plex
/// Mono 11 advances 6.6 pt).
#[test]
fn head_meta_keeps_the_roots_last_component() {
    let w = |s: &str| s.chars().count() as f32 * 6.6;
    let room = sidebar::DEFAULT_WIDTH - 2.0 * twenty2nd_core::models::sidebar::PAD;
    let counts = calm_counts(3, 3);
    let long = "~/Library/Mobile Documents/com~apple~CloudDocs/work/clients/2026/repos";
    let m = head_meta(&counts, Some(long), room, w);
    assert!(w(&m) <= room + 0.01, "{m}");
    assert!(m.starts_with(&counts) && m.ends_with("/repos"), "{m}");
    let short = "~/code";
    assert_eq!(
        head_meta(&counts, Some(short), room, w),
        format!("{counts} · ~/code")
    );
    // A last component too long to sit beside the counts: the root's tail alone.
    let huge = "~/work/a-very-long-directory-name-that-fills-the-line-alone";
    let m = head_meta(&counts, Some(huge), room, w);
    assert!(w(&m) <= room + 0.01, "{m}");
    assert!(m.ends_with("fills-the-line-alone"), "{m}");
    assert_eq!(head_meta(&counts, None, room, w), counts);
}

/// F2: `small()` with `feat` selected and two tabs under it: `claude` (Waiting, the active
/// tab) and `zsh`.
fn with_tabs() -> SidebarModel {
    let mut m = small();
    m.repos[0].worktrees[1].selected = true;
    m.tabs = vec![
        TabRow {
            pane: PaneId(7),
            label: "claude".into(),
            icon: Icon::Bot,
            mark: Some(MarkKind::Waiting),
            selected: true,
        },
        TabRow {
            pane: PaneId(9),
            label: "zsh".into(),
            icon: Icon::SquareTerminal,
            mark: None,
            selected: false,
        },
    ];
    m
}

#[test]
fn tab_rows_sit_under_the_selected_worktree() {
    let mut h = Harness::new();
    let m = with_tabs();
    let (host, _) = mount(&mut h, m.clone());
    let side = rect_of(h.bounds_of("sidebar"));
    let g = side_regions_with(
        Rect::from_min_max(pos2(0.0, 0.0), pos2(side.width(), H)),
        CALM_HEAD_H,
    );
    let rows = list_layout(g.list.min.y, &m);
    let names: Vec<ListRow> = rows.iter().map(|(r, _)| *r).collect();
    assert_eq!(
        names[..5],
        [
            ListRow::Repo(0),
            ListRow::Worktree(0, 0),
            ListRow::Worktree(0, 1),
            ListRow::Tab(0),
            ListRow::Tab(1),
        ]
    );
    for (k, (_, (top, bottom))) in rows[3..5].iter().enumerate() {
        let row = rect_of(h.bounds_of(sel(format!("side-tab:{k}"))));
        assert!(
            (row.min.y - top).abs() < 0.51 && (row.max.y - bottom).abs() < 0.51,
            "tab {k}: {row:?} vs {top}..{bottom}"
        );
        // The cells are core's `tab_cells`; the fill is `tab_fill`.
        let (_, _, mark) = tab_cells(row);
        assert_near(
            rect_of(h.bounds_of(sel(format!("side-tab-fill:{k}")))),
            tab_fill(row),
            "tab fill",
        );
        if k == 0 {
            assert_near(
                rect_of(h.bounds_of("side-tab-mark:0")),
                mark,
                "the capsule's mark",
            );
        }
    }
    // Only the tab with a status has a mark.
    assert!(!h.has_element("side-tab-mark:1"));
    // The setting off (no tabs in the model): today's rows.
    h.update_in(&host, |v, cx| {
        v.model.tabs.clear();
        cx.notify();
    });
    assert!(!h.has_element("side-tab:0"));
}

#[test]
fn tab_row_click_focuses_the_tab() {
    let mut h = Harness::new();
    let (_, log) = mount(&mut h, with_tabs());
    h.click_on("side-tab:1");
    assert_eq!(
        take(&log),
        vec![SidebarAction::SelectTab {
            worktree: "/r/feat".into(),
            pane: PaneId(9),
        }]
    );
    // The label is the hit area too.
    h.click_on("side-tab-label:0");
    assert_eq!(
        take(&log),
        vec![SidebarAction::SelectTab {
            worktree: "/r/feat".into(),
            pane: PaneId(7),
        }]
    );
}

#[test]
fn long_tab_titles_stop_before_the_mark() {
    let long = "a program title far too long for the sidebar's tab row to show";
    let mut m = with_tabs();
    m.tabs[0].label = long.into();
    let mut h = Harness::with_real_text();
    let (_, _) = mount(&mut h, m);
    let row = rect_of(h.bounds_of("side-tab:0"));
    let label = rect_of(h.bounds_of("side-tab-label:0"));
    let (_, cell, mark) = tab_cells(row);
    assert!(label.width() > 40.0, "the label is drawn: {label:?}");
    assert!(label.max.x <= cell.max.x + 0.51, "{label:?} past {cell:?}");
    assert!(label.max.x <= mark.min.x, "{label:?} runs into the mark");
}

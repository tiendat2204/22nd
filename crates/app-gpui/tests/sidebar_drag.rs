//! Rex UI G7 through the Harness: a sidebar tab row dragged within its worktree reorders the
//! tab (an insertion line marks the slot), dropped on another worktree's header moves the tab
//! there (saved in layout.json), Esc cancels, the list scrolls near its edges, a Finder folder
//! dropped on a row still adds a repo, and in the Above layout both the bars' tab drag and the
//! row drag still work.

mod support;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{Bounds, Pixels};
use support::{sel, Harness};
use twenty2nd_client::Workspace as _;
use twenty2nd_core::commands::Command;
use twenty2nd_core::geom::{pos2, Pos2};
use twenty2nd_core::workspace::layout;
use twenty2nd_core::workspace::panes::PaneId;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_gpui::folder_picker::FakeFolderPicker;
use twenty2nd_gpui::shell::ShellServices;

const APP: &str = "/r/app";
const APP_X: &str = "/r/app-x";

fn wait_sessions(h: &mut Harness, n: usize) {
    h.wait_core("the shells", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == n
    });
    h.settle();
}

/// `/r/app` with `n` tabs.
fn tabs(h: &mut Harness, n: usize) {
    h.open_rig();
    for k in 2..=n {
        h.command(Command::NewTab);
        wait_sessions(h, k);
    }
}

/// The first pane of each tab of `wt`, in sidebar order.
fn panes_of(c: &WorkspaceCore, wt: &str) -> Vec<PaneId> {
    c.layout
        .worktrees
        .get(Path::new(wt))
        .map(|w| w.tabs().map(|t| t.leaves()[0].0).collect())
        .unwrap_or_default()
}

fn section_of(c: &WorkspaceCore, path: &str) -> usize {
    c.side_list()
        .sections
        .iter()
        .position(|s| s.path == Path::new(path))
        .expect("a section")
}

fn rect(b: Bounds<Pixels>) -> (Pos2, Pos2) {
    (
        pos2(f32::from(b.origin.x), f32::from(b.origin.y)),
        pos2(
            f32::from(b.origin.x + b.size.width),
            f32::from(b.origin.y + b.size.height),
        ),
    )
}

/// Row `j` of `wt`'s section: its top-left and bottom-right.
fn row(h: &mut Harness, wt: &str, j: usize) -> (Pos2, Pos2) {
    let i = h.core(|c| section_of(c, wt));
    rect(h.bounds_of(sel(format!("side-tab:{i}:{j}"))))
}

fn mid(r: (Pos2, Pos2)) -> Pos2 {
    pos2((r.0.x + r.1.x) / 2.0, (r.0.y + r.1.y) / 2.0)
}

fn dragging(h: &mut Harness) -> bool {
    h.app(|cx| cx.has_active_drag())
}

fn selected_tab(h: &mut Harness) -> (PathBuf, PaneId) {
    h.core(|c| {
        let sel = c.layout.selected.clone().unwrap();
        let pane = c.layout.worktrees[&sel].active_tab().unwrap().leaves()[0].0;
        (sel, pane)
    })
}

/// Drag row `from` of `/r/app` into row `to`'s lower half and let go there.
fn reorder(h: &mut Harness, from: usize, to: usize) {
    let src = mid(row(h, APP, from));
    let dst = row(h, APP, to);
    let at = pos2(src.x, dst.1.y - 4.0);
    h.drag_hold(src, at);
    assert!(dragging(h), "a row is being dragged");
    assert!(h.has_element("side-drop-line"), "an insertion line");
    let line = rect(h.bounds_of("side-drop-line"));
    assert!(
        (line.0.y - dst.1.y).abs() <= 2.0,
        "the line sits under the target row"
    );
    h.release_at(at);
    h.settle();
}

#[test]
fn dragging_a_row_down_reorders_its_worktree_and_selects_it() {
    let mut h = Harness::new();
    tabs(&mut h, 3);
    let p = h.core(|c| panes_of(c, APP));
    reorder(&mut h, 0, 2);
    assert_eq!(h.core(|c| panes_of(c, APP)), vec![p[1], p[2], p[0]]);
    assert_eq!(selected_tab(&mut h), (APP.into(), p[0]), "the dragged tab");
    assert!(
        !h.has_element("side-drop-line"),
        "the line goes with the drop"
    );
    assert!(!dragging(&mut h));
}

#[test]
fn dropping_a_row_on_another_worktrees_header_moves_it_there_and_saves() {
    let mut h = Harness::new();
    tabs(&mut h, 2);
    let p = h.core(|c| panes_of(c, APP));
    let src = mid(row(&mut h, APP, 1));
    // `/r/app-x`'s header (branch `x`): never opened, no tabs.
    let head = mid(rect(h.bounds_of("side-head:x")));
    h.drag_hold(src, head);
    assert!(h.has_element("side-drop-head"), "the header is marked");
    assert!(!h.has_element("side-drop-line"));
    h.release_at(head);
    h.settle();
    assert_eq!(h.core(|c| panes_of(c, APP)), vec![p[0]]);
    assert_eq!(h.core(|c| panes_of(c, APP_X)), vec![p[1]]);
    assert_eq!(selected_tab(&mut h), (APP_X.into(), p[1]));
    // The moved tab is the sidebar's selected row, under its new header.
    let i = h.core(|c| section_of(c, APP_X));
    assert!(h.has_element(sel(format!("side-tab-capsule:{i}:0"))));
    // And it is in layout.json.
    let path = h.paths().layout();
    h.core_mut(|c| c.save_now());
    let saved = layout::load(&path);
    let firsts = |wt: &str| -> Vec<PaneId> {
        saved.worktrees[Path::new(wt)]
            .tabs()
            .map(|t| t.leaves()[0].0)
            .collect()
    };
    assert_eq!(firsts(APP), vec![p[0]]);
    assert_eq!(firsts(APP_X), vec![p[1]]);
}

#[test]
fn escape_cancels_a_row_drag() {
    let mut h = Harness::new();
    tabs(&mut h, 3);
    let before = h.core(|c| panes_of(c, APP));
    let src = mid(row(&mut h, APP, 0));
    let dst = row(&mut h, APP, 2);
    let at = pos2(src.x, dst.1.y - 4.0);
    h.drag_hold(src, at);
    assert!(h.has_element("side-drop-line"));
    h.keys("escape");
    assert!(!dragging(&mut h), "the drag stopped");
    assert!(!h.has_element("side-drop-line"), "the line is cleared");
    // Still held: moving on starts nothing, and the release moves nothing.
    h.drag_move(pos2(at.x, at.y - 2.0));
    assert!(!dragging(&mut h));
    h.release_at(at);
    h.settle();
    assert_eq!(h.core(|c| panes_of(c, APP)), before);
}

#[test]
fn the_list_scrolls_while_a_row_is_held_at_its_bottom_edge() {
    let mut h = Harness::new();
    tabs(&mut h, 9);
    h.resize(1000.0, 300.0);
    let list = rect(h.bounds_of("side-list"));
    let first = row(&mut h, APP, 0);
    let src = mid(first);
    let edge = pos2(src.x, list.1.y - 3.0);
    h.drag_hold(src, edge);
    for _ in 0..6 {
        h.drag_move(edge);
    }
    let now = row(&mut h, APP, 0);
    assert!(
        now.0.y < first.0.y,
        "the list scrolled up: {} -> {}",
        first.0.y,
        now.0.y
    );
    h.release_outside();
    assert!(!dragging(&mut h));
    assert!(!h.has_element("side-drop-line"));
}

#[test]
fn a_finder_folder_dropped_on_a_row_still_adds_a_repo() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("lib");
    std::fs::create_dir(&folder).unwrap();
    let mut h = Harness::new();
    let picker = Rc::new(FakeFolderPicker::default());
    h.app(move |cx| {
        cx.set_global(ShellServices {
            folders: picker,
            ..ShellServices::offline()
        })
    });
    let ws = Harness::memory_ws();
    h.open_workspace(ws.clone());
    h.wait_core("the first shell", |c| {
        c.pending_spawns.is_empty() && !c.infos.is_empty()
    });
    h.settle();
    let before = h.core(|c| panes_of(c, APP));
    let at = mid(row(&mut h, APP, 0));
    h.drop_files(at.x, at.y, vec![folder.clone()]);
    h.wait_core("the folder is added", |c| {
        c.layout.selected.as_deref() == Some(folder.as_path())
    });
    assert!(ws.repos().iter().any(|r| r.root == folder));
    assert_eq!(h.core(|c| panes_of(c, APP)), before, "no tab moved");
}

/// The Above layout keeps its bars' tab drag (`tests/dnd.rs`) and the sidebar rows drag too.
#[test]
fn in_above_both_the_bar_and_the_rows_drag() {
    let mut h = Harness::with_bars();
    tabs(&mut h, 3);
    let p = h.core(|c| panes_of(c, APP));
    // The bar: tab 0 past the third tab's centre goes to the end.
    let gid = h.groups()[0].0;
    let bar = h
        .layout()
        .groups
        .iter()
        .find(|g| g.id == gid)
        .and_then(|g| g.bar.clone())
        .expect("a bar in Above");
    let from = bar.visible[0].1.center();
    let to = pos2(bar.visible[2].1.center().x + 1.0, from.y);
    h.drag_hold(from, to);
    assert!(h.frame().drop.is_some(), "the bar's insertion mark");
    assert!(!h.has_element("side-drop-line"), "no row target for a tab");
    h.release_at(to);
    h.settle();
    assert_eq!(h.core(|c| panes_of(c, APP)), vec![p[1], p[2], p[0]]);
    // The rows: the last row (p[0]) back to the top.
    let src = mid(row(&mut h, APP, 2));
    let top = row(&mut h, APP, 0);
    let at = pos2(src.x, top.0.y + 4.0);
    h.drag_hold(src, at);
    assert!(h.has_element("side-drop-line"));
    h.release_at(at);
    h.settle();
    assert_eq!(h.core(|c| panes_of(c, APP)), p);
}

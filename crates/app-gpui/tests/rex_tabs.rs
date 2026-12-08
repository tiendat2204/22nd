//! Rex tabs in the shell (Rex UI batch 2: §4 close, G18, G20; Codex #4): the Left layout
//! shows one tab list per worktree, so a saved multi-group layout draws one region, a sidebar
//! row shows only its tab, no command makes a group, and closing the last tab jumps back to
//! the worktree viewed before, which ⇧⌘T undoes.

mod support;

use std::path::{Path, PathBuf};

use support::{sel, Harness};
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::lock;
use twenty2nd_core::geom::{vec2, Pos2, Rect};
use twenty2nd_core::prefs::settings::TabBarPosition;
use twenty2nd_core::workspace::core::SPAWN_SIZE;
use twenty2nd_core::workspace::frame_cache::MIN_GROUP;
use twenty2nd_core::workspace::groups::{Side, WorktreeTabs};
use twenty2nd_core::workspace::layout::{self, LayoutFile};
use twenty2nd_core::workspace::panes::Tab;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_proto::{SessionId, SessionInfo};

const APP: &str = "/r/app";
const APP_X: &str = "/r/app-x";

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

/// A saved layout from before Rex tabs: `/r/app-x` with tabs 1 and 2 in a left group and tab
/// 3 in a right group (focused), all three alive; then the workspace opens.
fn open_with_saved_groups(h: &mut Harness) {
    let path = h.paths().layout();
    let backend = h.backend();
    let mut layout = LayoutFile {
        epoch: Some(1),
        selected: Some(APP_X.into()),
        ..LayoutFile::default()
    };
    let tabs = (1..=3)
        .map(|id| Tab::new(layout.alloc_pane(), id))
        .collect();
    let mut wt = WorktreeTabs::single(tabs, 0);
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0));
    wt.move_tab_to_new_group(wt.focused, 2, wt.focused, Side::Right, area, MIN_GROUP)
        .unwrap();
    assert_eq!(wt.group_count(), 2);
    layout.worktrees.insert(APP_X.into(), wt);
    layout::save(&path, &layout).unwrap();
    *lock(&backend.next) = 4;
    for id in 1..=3 {
        backend.add_session(shell_info(id, APP_X));
    }
    h.open_workspace(Harness::memory_ws());
    h.settle();
}

fn selected(h: &mut Harness) -> PathBuf {
    h.core(|c| c.layout.selected.clone().expect("a selection"))
}

/// The sessions the last frame drew, sorted.
fn drawn(h: &mut Harness) -> Vec<SessionId> {
    let mut s: Vec<SessionId> = h.frame().panes.iter().map(|p| p.session).collect();
    s.sort_unstable();
    s
}

/// The sidebar section index of worktree `path`.
fn section_of(c: &WorkspaceCore, path: &str) -> usize {
    c.side_list()
        .sections
        .iter()
        .position(|s| s.path == Path::new(path))
        .expect("a section")
}

/// G20 / Codex #4: in Left the saved groups become one tab list (order and active tab kept,
/// saved), and the frame draws one region with the active tab only, no group divider.
#[test]
fn left_flattens_saved_groups_into_one_region() {
    let mut h = Harness::new();
    open_with_saved_groups(&mut h);
    assert_eq!(h.core(|c| c.prefs.tab_bar_position), TabBarPosition::Left);
    assert_eq!(h.groups().len(), 1, "one tab list");
    let order: Vec<SessionId> = h.core(|c| {
        c.layout.worktrees[Path::new(APP_X)]
            .tabs()
            .map(|t| t.leaves()[0].1)
            .collect()
    });
    assert_eq!(order, vec![1, 2, 3]);
    let layout = h.layout();
    assert_eq!(layout.groups.len(), 1, "one terminal region");
    assert!(layout.dividers.is_empty(), "no group divider");
    assert_eq!(drawn(&mut h), vec![3], "the focused group's active tab");
    // Written to layout.json.
    let path = h.paths().layout();
    h.core_mut(|c| c.save_now());
    assert_eq!(
        layout::load(&path).worktrees[Path::new(APP_X)].group_count(),
        1
    );
}

/// Codex #4: a tab row in the sidebar shows that tab alone in Left.
#[test]
fn clicking_a_tab_in_left_shows_only_that_tab() {
    let mut h = Harness::new();
    open_with_saved_groups(&mut h);
    let i = h.core(|c| section_of(c, APP_X));
    for (row, session) in [(0, 1), (1, 2), (2, 3)] {
        h.click_on(sel(format!("side-tab:{i}:{row}")));
        h.settle();
        assert_eq!(drawn(&mut h), vec![session], "row {row}");
        assert_eq!(h.layout().groups.len(), 1);
    }
}

/// G20: the split-group commands split the pane in Left; no group appears. Above keeps them.
#[test]
fn left_creates_no_new_group() {
    let mut h = Harness::new();
    h.open_rig();
    for (n, c) in [(2, Command::SplitGroupRight), (3, Command::SplitGroupDown)] {
        h.command(c);
        h.wait_core("the split's shell", |c| {
            c.pending_spawns.is_empty() && c.infos.len() == n
        });
        h.settle();
        assert_eq!(h.groups().len(), 1, "{c:?}");
        assert_eq!(h.frame().panes.len(), n, "{c:?}: a pane split");
    }
    h.set_settings(|s| s.tab_bar_position = TabBarPosition::Above);
    h.command(Command::SplitGroupRight);
    h.wait_core("the group's shell", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == 4
    });
    assert_eq!(h.groups().len(), 2, "Above still splits groups");
}

/// G18: ⌘W on the last pane of the last tab jumps back to the worktree viewed before (the
/// emptied one stays in the sidebar), and ⇧⌘T brings the tab back and selects it.
#[test]
fn closing_the_last_tab_jumps_back_and_undo_returns() {
    let mut h = Harness::new();
    h.open_rig();
    assert_eq!(selected(&mut h), Path::new(APP));
    h.core_mut(|c| c.select(Path::new(APP_X)));
    h.wait_core("app-x's shell", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == 2
    });
    h.settle();
    let x = h.core(|c| c.focused_session_now()).unwrap();
    h.command(Command::ClosePane);
    h.wait_core("the jump back", |c| {
        c.layout.selected.as_deref() == Some(Path::new(APP))
    });
    assert!(h.core(|c| !c.layout.worktrees.contains_key(Path::new(APP_X))));
    let rows = h.core(|c| c.side_list().sections[section_of(c, APP_X)].rows.len());
    assert_eq!(rows, 0, "the worktree keeps its header, with no rows");
    h.command(Command::UndoClose);
    h.wait_core("the undo", |c| {
        c.layout.selected.as_deref() == Some(Path::new(APP_X))
    });
    h.settle();
    assert_eq!(drawn(&mut h), vec![x], "the same session, drawn again");
}

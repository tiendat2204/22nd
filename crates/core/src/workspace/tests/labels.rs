//! G6: Rename Tab and Rename Pane through the palette's prompt mode, the user labels they set
//! (shown before every automatic title) and where those labels survive.

use super::rig::Rig;
use crate::commands::Command;
use crate::features::Features;
use crate::launcher::{Confirm, LauncherKey};
use crate::workspace::layout::{self, LayoutFile};

pub(super) const FULL: Features = Features {
    full_palette: true,
    ..Features::NONE
};

fn rig() -> Rig {
    let mut r = Rig::new();
    r.core.set_features(FULL);
    r
}

impl Rig {
    /// Run `c` (Rename Tab / Rename Pane), type `text` over the prefilled value and press
    /// Enter.
    pub(super) fn rename(&mut self, c: Command, text: &str) {
        let fx = self.run(c);
        assert!(fx.open_launcher, "{c:?} opens the prompt");
        self.core.launcher_set_query(text);
        self.core.launcher_accept();
        assert!(self.core.launcher.is_none(), "Enter closes the prompt");
    }

    fn tab_title(&self) -> String {
        self.core.tab_info(&self.tab()).title
    }

    fn header(&self) -> String {
        let s = self.tab().focused_session().unwrap();
        self.core.pane_title(s)
    }
}

#[test]
fn rename_tab_prompts_prefilled_and_enter_sets_the_label() {
    let mut r = rig();
    let auto = r.tab_title();
    let fx = r.run(Command::RenameTab);
    assert!(fx.open_launcher);
    let l = r.core.launcher.as_ref().expect("the prompt is open");
    let p = l.prompt().expect("prompt mode");
    assert_eq!(p.title, "Rename tab");
    assert_eq!(p.value, "", "no label yet: nothing to prefill");
    assert_eq!(
        p.placeholder, auto,
        "the automatic title shows as the placeholder"
    );
    assert!(matches!(p.confirm, Confirm::RenameTab { .. }));
    assert_eq!(l.query(), "");
    assert!(r.core.launcher_rows().is_empty(), "a prompt lists no rows");
    r.core.launcher_set_query("auth");
    // Arrows and Tab do nothing in a prompt; it stays open.
    for k in [
        LauncherKey::Down,
        LauncherKey::Up,
        LauncherKey::Tab,
        LauncherKey::Right,
    ] {
        r.core.launcher_key(k, true);
        assert!(r.core.launcher.is_some(), "{k:?}");
    }
    let fx = r.core.launcher_accept();
    assert!(fx.repaint);
    assert!(r.core.launcher.is_none());
    assert_eq!(r.tab().label.as_deref(), Some("auth"));
    assert_eq!(r.tab_title(), "auth");
    assert!(r.core.changed_at.is_some(), "the layout is saved");
    // The next prompt is prefilled with the label.
    r.run(Command::RenameTab);
    let l = r.core.launcher.as_ref().unwrap();
    assert_eq!(l.prompt().unwrap().value, "auth");
    assert_eq!(l.query(), "auth");
}

#[test]
fn escape_cancels_and_empty_clears() {
    let mut r = rig();
    r.rename(Command::RenameTab, "auth");
    r.run(Command::RenameTab);
    r.core.launcher_set_query("tests");
    r.core.launcher_key(LauncherKey::Escape, true);
    assert!(r.core.launcher.is_none(), "Esc closes the prompt");
    assert_eq!(
        r.tab().label.as_deref(),
        Some("auth"),
        "Esc changes nothing"
    );
    // Blank text clears the label.
    r.rename(Command::RenameTab, "   ");
    assert_eq!(r.tab().label, None);
    assert_ne!(r.tab_title(), "auth");
    // Same for a pane.
    r.rename(Command::RenamePane, "server");
    assert_eq!(r.header(), "server");
    r.rename(Command::RenamePane, "");
    assert_ne!(r.header(), "server");
}

#[test]
fn labels_are_cleaned_and_capped() {
    let mut r = rig();
    r.rename(Command::RenameTab, "  a\u{1b}[31mb\u{202e}c\nd\u{7}  ");
    assert_eq!(r.tab().label.as_deref(), Some("a [31mbc d"));
    r.rename(Command::RenameTab, &"x".repeat(500));
    let label = r.tab().label.unwrap();
    assert_eq!(label.chars().count(), crate::models::tabs::MAX_LABEL);
    // Nothing but control characters is no label.
    r.rename(Command::RenameTab, "\u{1b}\u{7}\n");
    assert_eq!(r.tab().label, None);
}

#[test]
fn pane_label_names_its_header_and_the_tab_while_focused() {
    let mut r = rig();
    r.command(Command::SplitRight);
    let [a, b] = r.tab_sessions()[..] else {
        panic!("two panes")
    };
    let auto_a = r.core.pane_title(a);
    assert_eq!(r.tab().focused_session(), Some(b));
    r.rename(Command::RenamePane, "server");
    assert_eq!(r.core.pane_title(b), "server");
    assert_eq!(
        r.core.pane_title(a),
        auto_a,
        "the other pane keeps its title"
    );
    assert_eq!(r.tab_title(), "server", "the tab follows its focused pane");
    let pane_b = r.tab().focused;
    assert_eq!(r.tab().pane_label(pane_b), Some("server"));
    // A tab label beats the focused pane's label on the capsule; the header keeps the pane's.
    r.rename(Command::RenameTab, "backend");
    assert_eq!(r.tab_title(), "backend");
    assert_eq!(r.header(), "server");
    // The sidebar's tab rows (F2) and the palette's TABS rows say the tab's label too.
    r.core.set_features(Features {
        sidebar_tabs: true,
        ..FULL
    });
    r.core.prefs.sidebar_tabs = true;
    let rows = r.core.sidebar_tabs();
    assert!(rows.iter().any(|t| t.label == "backend"), "{rows:?}");
    assert!(r
        .core
        .launcher_input()
        .tabs
        .iter()
        .any(|e| e.label == "backend"));
}

#[test]
fn labels_are_ignored_and_commands_inert_without_the_feature() {
    let mut r = rig();
    r.rename(Command::RenameTab, "auth");
    r.rename(Command::RenamePane, "server");
    // egui (`Features::NONE`): the commands do nothing and labels are not shown, but kept.
    r.core.set_features(Features::NONE);
    assert_eq!(r.run(Command::RenameTab), Default::default());
    assert_eq!(r.run(Command::RenamePane), Default::default());
    assert!(r.core.launcher.is_none());
    assert_ne!(r.tab_title(), "auth");
    assert_ne!(r.header(), "server");
    assert_eq!(r.tab().label.as_deref(), Some("auth"), "kept in the layout");
    // An egui save writes them back unchanged.
    let path = r.dir.path().join("layout.json");
    layout::save(&path, &r.core.layout).unwrap();
    let back = layout::load(&path);
    assert_eq!(back.worktrees, r.core.layout.worktrees);
    let tab = back
        .worktrees
        .values()
        .find_map(|w| w.active_tab())
        .unwrap();
    assert_eq!(tab.label.as_deref(), Some("auth"));
    assert_eq!(tab.pane_label(tab.focused), Some("server"));
}

#[test]
fn labels_save_and_load_with_the_layout() {
    let mut r = rig();
    r.command(Command::SplitDown);
    r.rename(Command::RenameTab, "auth");
    r.rename(Command::RenamePane, "logs");
    let path = r.dir.path().join("layout.json");
    layout::save(&path, &r.core.layout).unwrap();
    let back = layout::load(&path);
    assert_eq!(back.worktrees, r.core.layout.worktrees);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"label\": \"auth\""), "{text}");
    assert!(text.contains("\"label\": \"logs\""), "{text}");
    // An unlabeled layout writes no `label` key at all.
    let plain = LayoutFile::default();
    let text = serde_json::to_string(&plain).unwrap();
    assert!(!text.contains("label"));
}

#[test]
fn labels_never_reach_debug_info() {
    let mut r = rig();
    r.rename(Command::RenameTab, "secret-tab-name");
    r.rename(Command::RenamePane, "secret-pane-name");
    let info = r.core.debug_info();
    assert!(!info.contains("secret"), "{info}");
}

#[test]
fn labels_survive_undo_close() {
    let mut r = Rig::new();
    r.core.set_features(Features {
        undo_close: true,
        ..FULL
    });
    // A whole tab: its label and its panes' labels come back with it.
    r.command(Command::NewTab);
    r.command(Command::SplitRight);
    r.rename(Command::RenameTab, "auth");
    r.rename(Command::RenamePane, "server");
    r.core.close_tab(None);
    r.until(|c| !c.undo.busy() && c.closing.is_empty());
    assert_eq!(r.core.undo.len(), 1);
    r.run(Command::UndoClose);
    r.until(|c| !c.undo.busy());
    r.settle();
    assert_eq!(r.tab().label.as_deref(), Some("auth"));
    assert_eq!(r.tab_title(), "auth");
    let labels: Vec<Option<String>> = r
        .tab()
        .leaves()
        .iter()
        .map(|(p, _)| r.tab().pane_label(*p).map(str::to_owned))
        .collect();
    assert_eq!(labels, vec![None, Some("server".to_owned())]);
    // One pane: it comes back beside its neighbour with its label.
    let s = r.tab().focused_session().unwrap();
    r.core.close_pane();
    r.until(|c| !c.undo.busy() && c.closing.is_empty());
    assert!(!r.tab_sessions().contains(&s));
    r.run(Command::UndoClose);
    r.until(|c| !c.undo.busy());
    r.settle();
    assert_eq!(r.tab().focused_session(), Some(s));
    assert_eq!(r.header(), "server");
}

/// Fix round 1 (M1): a renamed tab's palette row shows the label but is still found by its
/// session name, so `claude` jumps to the Claude tab named "auth".
#[test]
fn a_renamed_tab_is_still_found_by_its_name() {
    let mut r = rig();
    let id = r.tab().focused_session().unwrap();
    r.agent(id, twenty2nd_proto::AgentState::Running);
    r.rename(Command::RenameTab, "auth");
    let pane = r.tab().leaves()[0].0;
    r.run(Command::OpenLauncher);
    for q in ["claude", "auth"] {
        r.core.launcher_set_query(q);
        let rows = r.core.launcher_rows();
        let sel = r.core.launcher.as_ref().unwrap().selected();
        let row = &rows[sel];
        assert!(
            matches!(row.entry.target, crate::launcher::Target::Tab { pane: p, .. } if p == pane),
            "{q}: {rows:?}"
        );
        assert_eq!(row.entry.label, "auth", "the label is what shows");
    }
    // An unlabeled tab has no alias.
    let input = r.core.launcher_input();
    r.rename(Command::RenameTab, "");
    let input2 = r.core.launcher_input();
    assert_eq!(input.tabs[0].alias, "claude");
    assert_eq!(input2.tabs[0].alias, "");
    assert_eq!(input2.tabs[0].label, "claude");
}

/// Fix round 1 (M2): Rename Tab names the tab, not its focused pane: that pane closing while
/// the prompt is open does not lose the rename.
#[test]
fn rename_tab_survives_its_focused_pane_closing() {
    let mut r = rig();
    r.command(Command::SplitRight);
    let [a, _] = r.tab_sessions()[..] else {
        panic!("two panes")
    };
    r.run(Command::RenameTab);
    r.core.launcher_set_query("auth");
    // The focused pane closes; the tab lives on with the other.
    r.core.close_pane();
    r.until(|c| c.closing.is_empty());
    r.settle();
    assert_eq!(r.tab_sessions(), vec![a]);
    r.core.launcher_accept();
    assert_eq!(r.tab().label.as_deref(), Some("auth"));
}

/// Fix round 1 (M3): a pane closed while its prompt is open is not renamed, and no other pane
/// is; no prompt opens while the daemon's epoch is unknown.
#[test]
fn a_closed_target_is_left_alone_and_an_unknown_epoch_refuses() {
    let mut r = rig();
    r.command(Command::SplitRight);
    r.run(Command::RenamePane);
    r.core.launcher_set_query("server");
    r.core.close_pane();
    r.until(|c| c.closing.is_empty());
    r.settle();
    r.core.launcher_accept();
    assert!(r.core.launcher.is_none());
    let tab = r.tab();
    assert!(tab
        .leaves()
        .iter()
        .all(|(p, _)| tab.pane_label(*p).is_none()));
    assert_eq!(tab.label, None);
    assert!(!r.header().contains("server"));
    // Rename Tab on a tab that closed entirely: nothing anywhere.
    r.command(Command::NewTab);
    r.run(Command::RenameTab);
    r.core.launcher_set_query("gone");
    r.core.close_tab(None);
    r.until(|c| c.closing.is_empty());
    r.settle();
    r.core.launcher_accept();
    let labels: Vec<_> = r
        .core
        .layout
        .worktrees
        .values()
        .flat_map(|w| w.tabs())
        .filter_map(|t| t.label.clone())
        .collect();
    assert!(labels.is_empty(), "{labels:?}");
    // The epoch is unknown: neither prompt opens.
    r.core.epoch_pending = true;
    for c in [Command::RenameTab, Command::RenamePane] {
        assert!(!r.run(c).open_launcher, "{c:?}");
        assert!(r.core.launcher.is_none(), "{c:?}");
    }
}

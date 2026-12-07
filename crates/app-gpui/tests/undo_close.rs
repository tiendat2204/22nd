//! Rex adopt (G5): Undo Close in the app. ⇧⌘T reaches `Command::UndoClose` from the
//! `Workspace` and `Terminal` key contexts (never as PTY bytes), the close parks and the undo
//! unparks through the FakeBackend, and core's "Closed … — ⇧⌘T to undo" message shows in the
//! status line's notice slot until the undo clears it.

mod support;

use support::Harness;
use twenty2nd_core::commands::Command;
use twenty2nd_core::fake_backend::Call;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_proto::SessionId;

/// The focused tab's sessions in the selected worktree.
fn panes(c: &WorkspaceCore) -> Vec<SessionId> {
    let sel = c.layout.selected.as_ref().unwrap();
    c.layout.worktrees[sel]
        .active_tab()
        .unwrap()
        .leaves()
        .into_iter()
        .map(|(_, s)| s)
        .collect()
}

/// The rig with two shells side by side.
fn two_panes(h: &mut Harness) -> Vec<SessionId> {
    h.open_rig();
    h.command(Command::SplitRight);
    h.wait_core("two panes", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == 2
    });
    h.settle();
    let ids = h.core(panes);
    assert_eq!(ids.len(), 2);
    ids
}

/// Close the focused pane and wait for its park to land on the undo stack.
fn close_and_park(h: &mut Harness) {
    h.command(Command::ClosePane);
    h.wait_core("parked", |c| !c.undo.busy() && c.undo.len() == 1);
    h.settle();
}

/// Whether the window's focused element sits in the `Terminal` key context.
fn in_terminal(h: &mut Harness) -> bool {
    h.with_window(|window, _| {
        window
            .context_stack()
            .iter()
            .any(|k| k.contains(twenty2nd_gpui::keymap::TERMINAL))
    })
}

fn writes_since(h: &Harness, mark: usize) -> Vec<(SessionId, Vec<u8>)> {
    h.backend().calls()[mark..]
        .iter()
        .filter_map(|c| match c {
            Call::Write(id, b) => Some((*id, b.clone())),
            _ => None,
        })
        .collect()
}

/// From the `Workspace` context (the shell itself focused, no terminal): close parks the pane,
/// ⇧⌘T unparks it beside its neighbour; the session is never killed.
#[test]
fn cmd_shift_t_restores_closed_pane() {
    let mut h = Harness::new();
    let before = two_panes(&mut h);
    close_and_park(&mut h);
    assert_eq!(h.core(panes), before[..1]);
    assert!(h
        .backend()
        .calls()
        .iter()
        .any(|c| matches!(c, Call::Park(id, _) if *id == before[1])));

    let shell = h.shell();
    let focus = h.with_window(|_, cx| gpui::Focusable::focus_handle(shell.read(cx), cx));
    h.focus(&focus);
    assert!(
        !in_terminal(&mut h),
        "the shell, not a terminal, has the keyboard"
    );

    h.keys("cmd-shift-t");
    h.wait_core("reopened", |c| !c.undo.busy() && c.undo.is_empty());
    h.settle();
    assert_eq!(h.core(panes), before);
    let calls = h.backend().calls();
    assert!(calls.contains(&Call::Unpark(before[1])));
    assert!(
        !calls.contains(&Call::Kill(before[1])),
        "parked, never killed"
    );
}

/// From the `Terminal` context: ⇧⌘T is a command, not input. Neither with an item to reopen
/// nor with an empty stack ("Nothing to undo") does any byte reach a PTY.
#[test]
fn cmd_shift_t_not_typed() {
    let mut h = Harness::new();
    let before = two_panes(&mut h);
    close_and_park(&mut h);
    assert!(in_terminal(&mut h), "the remaining pane has the keyboard");

    let mark = h.backend().calls().len();
    h.keys("cmd-shift-t");
    h.wait_core("reopened", |c| !c.undo.busy() && c.undo.is_empty());
    h.settle();
    assert_eq!(h.core(panes), before);
    assert_eq!(writes_since(&h, mark), vec![], "⇧⌘T typed nothing");

    // Nothing left to reopen: still a command, it says so, and still types nothing.
    assert!(in_terminal(&mut h));
    let mark = h.backend().calls().len();
    h.keys("cmd-shift-t");
    h.settle();
    assert_eq!(
        h.core(|c| c.message.clone()).as_deref(),
        Some("Nothing to undo")
    );
    assert_eq!(writes_since(&h, mark), vec![], "⇧⌘T typed nothing");
    assert_eq!(h.core(panes), before);
}

/// The close puts "Closed <name> — ⇧⌘T to undo" in the status line's notice slot; the undo
/// takes it away again.
#[test]
fn undo_notice_shown_then_cleared() {
    let mut h = Harness::new();
    two_panes(&mut h);
    assert!(
        !h.has_element("status-notice"),
        "no notice before the close"
    );

    close_and_park(&mut h);
    let message = h.core(|c| c.message.clone()).expect("a close notice");
    assert!(message.starts_with("Closed "), "{message:?}");
    assert!(message.ends_with("⇧⌘T to undo"), "{message:?}");
    assert!(h.has_element("status-notice"), "the notice is drawn");

    h.keys("cmd-shift-t");
    h.wait_core("reopened", |c| !c.undo.busy() && c.undo.is_empty());
    h.settle();
    assert_eq!(h.core(|c| c.message.clone()), None);
    assert!(!h.has_element("status-notice"), "the notice is gone");
}

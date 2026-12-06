// Headless view test for the notification wiring (included into `workspace_view::tests`).

use super::*;
use crate::workspace_view::notify_glue::fakes::{rig, wait_sent};
use twenty2nd_proto::{AgentKind, AgentState as St, AgentStatus, SessionInfo};

fn info(id: SessionId, state: St) -> SessionInfo {
    SessionInfo {
        id,
        tag: "/r/app-x".into(),
        title: None,
        size: twenty2nd_term::Size { cols: 80, rows: 24 },
        exit: None,
        status: AgentStatus {
            agent: Some(AgentKind::Claude),
            state,
            attention: false,
        },
    }
}

/// One frame with the window focus the platform would report.
fn frame_focus(h: &mut Harness, focused: bool) {
    h.time += 0.1;
    let mut vp = egui::ViewportIdMap::default();
    vp.insert(
        egui::ViewportId::ROOT,
        egui::ViewportInfo {
            focused: Some(focused),
            ..Default::default()
        },
    );
    let input = egui::RawInput {
        time: Some(h.time),
        screen_rect: Some(Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        viewports: vp,
        ..Default::default()
    };
    let view = &mut h.view;
    let mut out = h.ctx.run_ui(input, |ui| view.ui(ui));
    out.textures_delta.clear();
}

fn set_state(h: &mut Harness, state: St) {
    let i = info(7, state);
    h.backend.add_session(i.clone());
    h.view.core.infos.insert(7, i);
}

fn unread_rows(h: &Harness) -> Vec<String> {
    let m = h.view.sidebar_model();
    m.repos
        .iter()
        .flat_map(|r| &r.worktrees)
        .filter(|w| w.unread)
        .map(|w| w.label.clone())
        .collect()
}

#[test]
fn run_to_wait_notifies_once_unread_dot_clears_on_select() {
    let mut h = Harness::new();
    let r = rig();
    let (notifier, power) = (r.notifier.clone(), r.power.clone());
    h.view.set_notify(r.glue);
    h.view.select(Path::new("/r/app"));
    frame_focus(&mut h, false);

    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    set_state(&mut h, St::Running);
    h.view.notify_tick(&h.ctx.clone(), at(0));
    assert!(power.load(std::sync::atomic::Ordering::SeqCst));
    assert!(h.view.core.notify.chip().held);

    set_state(&mut h, St::Waiting);
    h.view.notify_tick(&h.ctx.clone(), at(2));
    assert!(!power.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(wait_sent(&notifier, 1), 0, "still inside the hold");
    h.view.notify_tick(&h.ctx.clone(), at(4));
    assert_eq!(wait_sent(&notifier, 1), 1);

    // The dot is on the other worktree's row and survives frames while it is unfocused.
    frame_focus(&mut h, false);
    assert_eq!(unread_rows(&h), vec!["x".to_owned()]);

    h.view.select(Path::new("/r/app-x"));
    frame_focus(&mut h, true);
    assert!(unread_rows(&h).is_empty());
    assert_eq!(notifier.sent.lock().unwrap().len(), 1);
}

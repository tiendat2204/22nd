//! The pane header through the Harness (twins of egui's `header_*` tests): its buttons act on
//! their own pane, a narrow pane drops them in order, every tooltip names its shortcut, the
//! Hidden header gives the terminal the whole pane, and the focus outline follows the setting.

mod support;

use support::Harness;
use twenty2nd_core::commands::{hint, Command, Platform};
use twenty2nd_core::prefs::settings::{Outline, PaneStyle, Visibility};
use twenty2nd_core::workspace::models::{pane_metrics, HeaderButton, HEADER_CHIP_GAP};
use twenty2nd_design::theme::t;

fn wait_sessions(h: &mut Harness, n: usize) {
    h.wait_core("the shells", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == n
    });
    h.settle();
}

#[test]
fn header_buttons_run_commands_on_this_pane() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    let frame = h.frame();
    let first = frame.panes.iter().find(|p| !p.focused).unwrap().clone();
    // Split down the unfocused pane from its own header: it is focused first.
    h.click_on(support::sel(format!("hdr-{}-split-down", first.pane.0)));
    wait_sessions(&mut h, 3);
    let frame = h.frame();
    assert_eq!(frame.panes.len(), 3);
    let top = frame.panes.iter().find(|p| p.pane == first.pane).unwrap();
    assert!(
        top.rect.height() < first.rect.height() - 50.0,
        "it was split down"
    );
    assert_eq!(top.rect.width(), first.rect.width());
    // Close from the header closes that pane.
    let focused = frame.panes.iter().find(|p| p.focused).unwrap().pane;
    assert_ne!(focused, first.pane, "the new pane has the focus");
    h.click_on(support::sel(format!("hdr-{}-close", first.pane.0)));
    h.wait_core("the pane closes", |c| {
        c.infos.len() == 2 && c.closing.is_empty()
    });
    h.settle();
    assert!(h.frame().panes.iter().all(|p| p.pane != first.pane));
}

#[test]
fn narrow_pane_drops_buttons_in_order() {
    let mut h = Harness::new();
    h.open_rig();
    let all = [
        HeaderButton::SplitRight,
        HeaderButton::SplitDown,
        HeaderButton::Zoom,
        HeaderButton::Close,
    ];
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    // Titles long enough that the buttons must make room for them.
    for info in twenty2nd_core::fake_backend::lock(&h.backend().infos).values_mut() {
        info.title = Some(format!("~/work/long-directory-{}", info.id));
    }
    h.wait_core("the titles", |c| {
        c.infos.values().all(|i| i.title.is_some())
    });
    h.settle();
    let mut seen = Vec::new();
    for w in [1400.0, 1000.0, 900.0, 820.0] {
        h.resize(w, 700.0);
        for p in h.frame().panes {
            let fit = p.header.unwrap().fit;
            // What stays is always a tail of the full row (split right goes first).
            let tail = &all[all.len() - fit.buttons.len()..];
            assert_eq!(
                fit.buttons,
                tail,
                "width {}: {:?}",
                p.rect.width(),
                fit.buttons
            );
            seen.push(fit.buttons.len());
        }
    }
    assert!(
        seen.contains(&4),
        "a wide pane keeps every button: {seen:?}"
    );
    assert!(
        seen.iter().any(|n| *n < 4),
        "a narrow pane drops some: {seen:?}"
    );
}

#[test]
fn header_button_tooltips_carry_their_shortcut() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    let p = h.frame().panes[0].pane;
    for (name, cmd) in [
        ("split-right", Command::SplitRight),
        ("split-down", Command::SplitDown),
        ("zoom", Command::ZoomPane),
        ("close", Command::ClosePane),
    ] {
        let tip = h
            .frame()
            .button(&format!("hdr-{}-{name}", p.0))
            .unwrap_or_else(|| panic!("no {name}"))
            .2
            .clone()
            .unwrap();
        let key = hint(Platform::Mac, cmd);
        assert!(!key.is_empty());
        assert!(tip.ends_with(key), "{name}: {tip:?} lacks {key:?}");
    }
}

#[test]
fn hidden_header_gives_the_body_the_whole_pane() {
    let mut h = Harness::new();
    h.open_rig();
    let p = h.frame().panes[0].clone();
    let comfortable = pane_metrics(PaneStyle::Comfortable).header_h;
    assert_eq!(p.body.min.y - p.rect.min.y, comfortable);
    assert!(p.header.is_some());
    h.set_settings(|s| s.pane_header = Visibility::Hidden);
    let p = h.frame().panes[0].clone();
    assert!(p.header.is_none());
    assert_eq!(p.body, p.rect, "the terminal takes the whole pane");
    // On hover: the row stays (the grid never resizes) and the header shows under the pointer.
    h.set_settings(|s| s.pane_header = Visibility::OnHover);
    let p = h.frame().panes[0].clone();
    assert_eq!(p.body.min.y - p.rect.min.y, comfortable);
    h.hover(p.rect.center().x, p.rect.center().y);
    assert!(h.frame().panes[0].header.is_some(), "hovered: shown");
    h.hover(5.0, 400.0);
    assert!(h.frame().panes[0].header.is_none(), "elsewhere: hidden");
    // Compact keeps a smaller row.
    h.set_settings(|s| {
        s.pane_header = Visibility::Always;
        s.pane_style = PaneStyle::Compact;
    });
    let p = h.frame().panes[0].clone();
    assert_eq!(
        p.body.min.y - p.rect.min.y,
        pane_metrics(PaneStyle::Compact).header_h
    );
}

#[test]
fn outline_follows_setting() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    for (o, want) in [
        (Outline::Accent, Some(t().accent)),
        (Outline::White, Some(t().fg)),
        (Outline::Off, None),
    ] {
        h.set_settings(|s| s.active_outline = o);
        let f = h.frame();
        let focused = f.panes.iter().find(|p| p.focused).unwrap();
        assert_eq!(focused.outline, want, "{o:?}");
        assert!(f
            .panes
            .iter()
            .filter(|p| !p.focused)
            .all(|p| p.outline.is_none()));
        // The unfocused pane is dimmed (level < 1), the focused one is not.
        assert_eq!(focused.level, 1.0);
        assert!(f.panes.iter().any(|p| !p.focused && p.level < 1.0));
    }
}

/// G1: an unfocused pane's header reads its program's blocked message in place of
/// "needs you"; the focused one keeps "needs you" (its terminal already shows the prompt).
#[test]
fn unfocused_header_reads_blocked_message() {
    use twenty2nd_proto::{ProgramState, ProgramView, SessionReport};
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    let frame = h.frame();
    let away = frame.panes.iter().find(|p| !p.focused).unwrap().clone();
    let here = frame.panes.iter().find(|p| p.focused).unwrap().clone();
    let blocked = |msg: &str| SessionReport {
        program: Some(ProgramView {
            state: ProgramState::Blocked,
            kind: None,
            progress: None,
            app: None,
            title: None,
            msg: Some(msg.to_owned()),
        }),
        cwd: None,
    };
    h.backend().set_report(away.session, blocked("Allow edit?"));
    h.backend().set_report(here.session, blocked("Run tests?"));
    h.core_mut(|c| {
        c.tick(std::time::Instant::now(), true);
    });
    let frame = h.frame();
    let header = |pane| {
        frame
            .panes
            .iter()
            .find(|p| p.pane == pane)
            .and_then(|p| p.header.clone())
            .unwrap()
    };
    let (text, color, _) = header(away.pane).status.unwrap();
    assert_eq!(text, "Allow edit?");
    assert_eq!(color, t().dim, "the message is the subtitle colour");
    let (text, color, _) = header(here.pane).status.unwrap();
    assert_eq!(text, "needs you");
    assert_eq!(color, t().waiting);
    // The mark of the focused pane stands still; the other's is drawn as usual.
    assert!(header(here.pane).still);
    assert!(!header(away.pane).still);
    // A working program with progress: the header's mark is the pie.
    let mut working = blocked("");
    if let Some(v) = working.program.as_mut() {
        v.state = ProgramState::Working;
        v.msg = None;
        v.progress = Some(70);
    }
    h.backend().set_report(away.session, working);
    h.core_mut(|c| {
        c.tick(std::time::Instant::now(), true);
    });
    let frame = h.frame();
    let p = frame
        .panes
        .iter()
        .find(|p| p.pane == away.pane)
        .and_then(|p| p.header.clone())
        .unwrap();
    assert_eq!(p.progress, Some(70));
    assert_eq!(
        p.mark.map(|m| m.0),
        Some(twenty2nd_design::status::MarkKind::Running)
    );
    assert!(p.status.unwrap().0.starts_with("running"));
}

/// F6: a session listening on ports shows a chip with the first port and how many more; its
/// tooltip names the URL a click opens; without ports, or in a header too narrow to keep the
/// title, there is none. (The click itself calls `cx.open_url`: hand check on the Mac.)
#[test]
fn ports_chip_shows_first_port_and_count() {
    let mut h = Harness::new();
    h.open_rig();
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    // Settled: both sessions' infos are in and a wake draws nothing new, so the wake below
    // has only the ports to see (F6: without them in the pump's `Seen`, no redraw).
    h.wait_core("both infos", |c| c.infos.len() == 2);
    for _ in 0..20 {
        let drawn = h.render_count();
        h.core(|c| c.waker.wake());
        h.settle();
        if h.render_count() == drawn {
            break;
        }
    }
    let frame = h.frame();
    let away = frame.panes.iter().find(|p| !p.focused).unwrap().clone();
    let here = frame.panes.iter().find(|p| p.focused).unwrap().clone();
    assert!(
        away.header.clone().unwrap().ports.is_none(),
        "no ports, no chip"
    );
    h.backend().set_ports(away.session, vec![3000, 5173]);
    h.backend().set_ports(here.session, vec![8080]);
    // The daemon's `Ports` message wakes the pump; nothing else asks for a frame.
    h.core(|c| c.waker.wake());
    h.settle();
    let frame = h.frame();
    let header = |pane| {
        frame
            .panes
            .iter()
            .find(|p| p.pane == pane)
            .and_then(|p| p.header.clone())
            .unwrap()
    };
    let chip = header(away.pane).ports.expect("chip");
    assert_eq!(chip.text, ":3000 +1");
    assert_eq!(chip.url, "http://localhost:3000");
    assert!(chip.tip.contains("3000, 5173"), "{}", chip.tip);
    let tip = frame
        .button(&format!("hdr-{}-ports", away.pane.0))
        .and_then(|b| b.2.clone())
        .unwrap();
    assert_eq!(tip, chip.tip);
    let h_away = header(away.pane);
    assert!(
        chip.rect.max.x <= h_away.buttons[0].rect.min.x,
        "the chip sits left of the buttons"
    );
    assert_eq!(header(here.pane).ports.unwrap().text, ":8080");
    // Narrow panes: long titles make the buttons give way (as in
    // `narrow_pane_drops_buttons_in_order`). The chip goes first: a header that dropped a
    // button had less than the title's minimum plus one button (28 pt) of room, and the chip
    // needs that minimum plus its own width (over 28 pt), so it has no chip. Wide headers keep
    // it.
    for info in twenty2nd_core::fake_backend::lock(&h.backend().infos).values_mut() {
        info.title = Some(format!("~/work/long-directory-{}", info.id));
    }
    h.wait_core("the titles", |c| {
        c.infos.values().all(|i| i.title.is_some())
    });
    h.settle();
    let (mut dropped, mut kept) = (0, 0);
    for w in [1400.0, 1000.0, 900.0, 820.0] {
        h.resize(w, 700.0);
        for p in h.frame().panes {
            let plan = p.header.unwrap();
            // A tab of two panes: split right, split down, maximize, close.
            if plan.fit.buttons.len() < 4 {
                assert!(plan.ports.is_none(), "width {}: {plan:?}", p.rect.width());
                dropped += 1;
            } else if let Some(chip) = &plan.ports {
                assert!(
                    chip.rect.min.x - HEADER_CHIP_GAP >= plan.title_at,
                    "{plan:?}"
                );
                kept += 1;
            }
        }
    }
    assert!(
        dropped > 0,
        "some header was narrow enough to lose its chip"
    );
    assert!(kept > 0, "a wide header keeps its chip");
}

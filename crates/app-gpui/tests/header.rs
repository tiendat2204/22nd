//! The Rex pane header (G13) through the Harness: the name and cwd split, the button set for one
//! pane, several panes and a zoomed pane, the disabled buttons, each button's action on its own
//! pane, the geometry, a narrow pane dropping buttons in order, the tooltips' shortcuts, the
//! Hidden header, the focus outline, the kept blocked message, ports chip and contrast.

mod support;

use support::Harness;
use twenty2nd_core::commands::{hint, Command, Platform};
use twenty2nd_core::prefs::settings::{Outline, PaneStyle, Visibility};
use twenty2nd_core::workspace::models::{pane_metrics, HEADER_CHIP_GAP};
use twenty2nd_design::theme::{contrast, t};
use twenty2nd_gpui::shell::header::{
    fit_buttons, header_ink, ButtonRest, HeaderPlan, PaneButton, HEADER_BTN_PITCH,
    HEADER_BTN_PLATE, HEADER_GLYPH, HEADER_GLYPH_LEFT,
};
use twenty2nd_proto::SessionDetail;

use PaneButton as B;

fn wait_sessions(h: &mut Harness, n: usize) {
    h.wait_core("the shells", |c| {
        c.pending_spawns.is_empty() && c.infos.len() == n
    });
    h.settle();
}

fn header_of(h: &mut Harness, pane: u64) -> HeaderPlan {
    h.frame()
        .panes
        .iter()
        .find(|p| p.pane.0 == pane)
        .and_then(|p| p.header.clone())
        .expect("a header")
}

fn leaves(h: &mut Harness) -> usize {
    h.core(|c| {
        let sel = c.layout.selected.as_ref().unwrap();
        c.layout.worktrees[sel].active_tab().unwrap().leaves().len()
    })
}

fn zoomed(h: &mut Harness) -> bool {
    h.core(|c| {
        let sel = c.layout.selected.as_ref().unwrap();
        c.layout.worktrees[sel]
            .active_tab()
            .unwrap()
            .zoomed
            .is_some()
    })
}

fn enabled(plan: &HeaderPlan) -> Vec<(PaneButton, bool)> {
    plan.buttons.iter().map(|b| (b.button, b.enabled)).collect()
}

/// One pane: all five buttons, Float, Zoom and Close greyed. Two panes: Zoom and Close come
/// on. Zoomed: only Restore and Close. Float never acts (no float panes yet).
#[test]
fn button_set_for_one_pane_several_and_zoomed() {
    let mut h = Harness::new();
    h.open_rig();
    let p = h.frame().panes[0].pane.0;
    let one = header_of(&mut h, p);
    assert_eq!(
        enabled(&one),
        vec![
            (B::SplitRight, true),
            (B::SplitDown, true),
            (B::Float, false),
            (B::Zoom, false),
            (B::Close, false),
        ]
    );
    assert_eq!(one.button(B::Float).unwrap().tip, "Float (coming)");
    assert_eq!(one.button(B::Float).unwrap().command, None);
    assert_eq!(
        one.button(B::Float).unwrap().icon,
        None,
        "drawn, not a font glyph"
    );
    assert_eq!(one.rest, ButtonRest::Faint, "focused: faint at rest");
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    let f = h.frame();
    for pane in &f.panes {
        let plan = pane.header.clone().unwrap();
        assert_eq!(
            enabled(&plan),
            vec![
                (B::SplitRight, true),
                (B::SplitDown, true),
                (B::Float, false),
                (B::Zoom, true),
                (B::Close, true),
            ]
        );
        let rest = if pane.focused {
            ButtonRest::Faint
        } else {
            ButtonRest::Hidden
        };
        assert_eq!(plan.rest, rest, "only under the pointer on other panes");
    }
    h.command(Command::ZoomPane);
    let f = h.frame();
    let z = f.panes.iter().find(|p| p.focused).unwrap();
    let plan = z.header.clone().unwrap();
    assert_eq!(enabled(&plan), vec![(B::Restore, true), (B::Close, true)]);
    let restore = plan.button(B::Restore).unwrap();
    assert_eq!(restore.command, Some(Command::ZoomPane));
    assert_eq!(restore.icon, Some(twenty2nd_design::icons::Icon::Minimize2));
}

/// The buttons act on their own pane: split right, split down, zoom and restore, close.
#[test]
fn header_buttons_run_commands_on_this_pane() {
    let mut h = Harness::new();
    h.open_rig();
    let only = h.frame().panes[0].clone();
    h.click_on(support::sel(format!("hdr-{}-split-right", only.pane.0)));
    wait_sessions(&mut h, 2);
    let frame = h.frame();
    assert_eq!(frame.panes.len(), 2);
    let left = frame.panes.iter().find(|p| p.pane == only.pane).unwrap();
    assert!(left.rect.width() < only.rect.width() - 50.0, "split right");
    assert_eq!(left.rect.height(), only.rect.height());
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
    // Zoom from the header, then Restore.
    h.click_on(support::sel(format!("hdr-{}-zoom", first.pane.0)));
    assert!(zoomed(&mut h));
    assert_eq!(h.frame().panes.len(), 1);
    h.click_on(support::sel(format!("hdr-{}-restore", first.pane.0)));
    assert!(!zoomed(&mut h));
    assert_eq!(h.frame().panes.len(), 3);
    // Close from the header closes that pane.
    let focused = h.frame().panes.iter().find(|p| p.focused).unwrap().pane;
    let other = h
        .frame()
        .panes
        .iter()
        .find(|p| p.pane != focused)
        .unwrap()
        .pane;
    h.click_on(support::sel(format!("hdr-{}-close", other.0)));
    h.wait_core("the pane closes", |c| {
        c.infos.len() == 2 && c.closing.is_empty()
    });
    h.settle();
    assert!(h.frame().panes.iter().all(|p| p.pane != other));
}

/// Disabled buttons are inert: on a one-pane tab Close, Zoom and Float do nothing.
#[test]
fn disabled_buttons_do_nothing() {
    let mut h = Harness::new();
    h.open_rig();
    let p = h.frame().panes[0].pane.0;
    let kills = h.backend().calls().len();
    for name in ["close", "zoom", "float"] {
        h.click_on(support::sel(format!("hdr-{p}-{name}")));
        h.settle();
        assert_eq!(leaves(&mut h), 1, "{name}");
        assert!(!zoomed(&mut h), "{name}");
        assert!(h.core(|c| c.dialog.is_none() && c.closing.is_empty()));
    }
    assert_eq!(h.frame().panes.len(), 1);
    assert_eq!(
        h.backend().calls().len(),
        kills,
        "nothing reached the backend"
    );
}

/// Rex's metrics: a 36 pt header, the glyph 12 pt in, the title 6 pt after it; 22 pt plates
/// on a 24 pt pitch whose last centre sits 20 pt from the pane's right edge.
#[test]
fn header_geometry_follows_rex() {
    let mut h = Harness::new();
    h.open_rig();
    let pane = h.frame().panes[0].clone();
    let plan = pane.header.clone().unwrap();
    assert_eq!(plan.rect.height(), 36.0);
    assert_eq!(plan.rect.min, pane.rect.min);
    assert_eq!(plan.icon.min.x - pane.rect.min.x, HEADER_GLYPH_LEFT);
    assert_eq!(plan.icon.width(), HEADER_GLYPH);
    assert_eq!(plan.title_at - pane.rect.min.x, 30.0);
    assert_eq!(plan.icon.center().y, plan.rect.center().y);
    let xs: Vec<f32> = plan.buttons.iter().map(|b| b.rect.center().x).collect();
    for w in xs.windows(2) {
        assert_eq!(w[1] - w[0], HEADER_BTN_PITCH);
    }
    assert_eq!(pane.rect.max.x - xs[xs.len() - 1], 20.0);
    for b in &plan.buttons {
        assert_eq!(b.rect.width(), HEADER_BTN_PLATE);
        assert_eq!(b.rect.center().y, plan.rect.center().y);
    }
    assert!(plan.title_end <= plan.buttons[0].rect.min.x);
}

/// The title splits into the program name and the cwd: the shell (or the foreground program)
/// and the pane's directory, `~`-shortened; a user label (G6) stands alone.
#[test]
fn name_and_cwd_split() {
    let mut h = Harness::new();
    h.open_rig();
    let pane = h.frame().panes[0].clone();
    let plan = pane.header.clone().unwrap();
    let shell = h.core(|c| c.shell.clone());
    let base = std::path::Path::new(&shell)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(plan.name, base);
    let wt = h.core(|c| c.layout.selected.clone().unwrap());
    let home = h.core(|c| c.home.clone());
    let want = twenty2nd_core::workspace::snapshot::tilde(&wt, home.as_deref());
    assert_eq!(plan.cwd.as_deref(), Some(want.as_str()));
    assert_eq!(plan.title(), format!("{base} {want}"));
    // The foreground program names the pane once known.
    twenty2nd_core::fake_backend::lock(&h.backend().details).insert(
        pane.session,
        SessionDetail {
            fg_pid: 42,
            fg_name: "sleep".to_owned(),
            fg_started_unix: 0,
        },
    );
    h.wait_core("the detail", |c| {
        c.session_detail(pane.session)
            .is_some_and(|d| d.fg_name == "sleep")
    });
    // A detail alone asks for no frame: draw one.
    h.core_mut(|_| ());
    let plan = header_of(&mut h, pane.pane.0);
    assert_eq!(plan.name, "sleep");
    assert_eq!(plan.cwd.as_deref(), Some(want.as_str()));
    // Rename Pane: the label alone.
    h.core_mut(|c| {
        let sel = c.layout.selected.clone().unwrap();
        let wt = c.layout.worktrees.get_mut(&sel).unwrap();
        let tab = wt.active_tab_mut().unwrap();
        assert!(tab.set_pane_label(pane.pane, Some("server".to_owned())));
    });
    let plan = header_of(&mut h, pane.pane.0);
    assert_eq!(plan.name, "server");
    assert_eq!(plan.cwd, None);
    // Focused: the name in `fg`, the cwd a tone dimmer.
    assert_eq!(plan.ink.name, t().fg);
}

/// The pure fit: what stays is always a tail of the set; close needs 120 pt; zoomed keeps
/// Restore and Close.
#[test]
fn fit_drops_from_the_left() {
    let all = PaneButton::set(false);
    let mut seen = Vec::new();
    for w in (100..800).step_by(10) {
        let kept = fit_buttons(w as f32, 300.0, false);
        if w >= 120 {
            assert_eq!(kept, all[all.len() - kept.len()..].to_vec(), "{w}");
            assert!(kept.contains(&B::Close));
        } else {
            assert!(kept.is_empty());
        }
        seen.push(kept.len());
    }
    assert!(seen.contains(&5) && seen.contains(&1), "{seen:?}");
    assert_eq!(fit_buttons(600.0, 50.0, true), vec![B::Restore, B::Close]);
    assert_eq!(fit_buttons(150.0, 300.0, true), vec![B::Close]);
}

#[test]
fn narrow_pane_drops_buttons_in_order() {
    let mut h = Harness::new();
    h.open_rig();
    let all = PaneButton::set(false);
    h.command(Command::SplitRight);
    wait_sessions(&mut h, 2);
    // Programs long enough that the buttons must make room for them.
    let ids: Vec<_> = h.frame().panes.iter().map(|p| p.session).collect();
    for id in ids {
        twenty2nd_core::fake_backend::lock(&h.backend().details).insert(
            id,
            SessionDetail {
                fg_pid: 7,
                fg_name: "a-rather-long-program-name".to_owned(),
                fg_started_unix: 0,
            },
        );
    }
    h.wait_core("the details", |c| c.details.len() == 2);
    h.settle();
    let mut seen = Vec::new();
    for w in [1400.0, 1000.0, 900.0, 820.0, 700.0, 600.0] {
        h.resize(w, 700.0);
        for p in h.frame().panes {
            let kinds = p.header.unwrap().kinds();
            // What stays is always a tail of the full row (split right goes first).
            let tail = &all[all.len() - kinds.len()..];
            assert_eq!(kinds, tail, "width {}: {kinds:?}", p.rect.width());
            seen.push(kinds.len());
        }
    }
    assert!(
        seen.contains(&5),
        "a wide pane keeps every button: {seen:?}"
    );
    assert!(
        seen.iter().any(|n| *n < 5),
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
    let tip = h
        .frame()
        .button(&format!("hdr-{}-float", p.0))
        .and_then(|b| b.2.clone());
    assert_eq!(tip.as_deref(), Some("Float (coming)"));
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

/// G1, kept: an unfocused pane's header reads its program's blocked message (dim); the
/// focused one shows none (its terminal shows the prompt). No status text, no mark: a
/// working program's status lives in the sidebar.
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
    let a = header_of(&mut h, away.pane.0);
    let (text, right) = a.message.clone().unwrap();
    assert_eq!(text, "Allow edit?");
    assert_eq!(a.ink.message, header_ink(t(), false).message);
    assert!(right <= a.buttons[0].rect.min.x, "left of the buttons");
    assert!(a.title_end < right, "the title stops before it");
    assert_eq!(header_of(&mut h, here.pane.0).message, None);
    // A working program with progress: nothing in the header.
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
    assert_eq!(header_of(&mut h, away.pane.0).message, None);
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
    let chip = header_of(&mut h, away.pane.0).ports.expect("chip");
    assert_eq!(chip.text, ":3000 +1");
    assert_eq!(chip.url, "http://localhost:3000");
    assert!(chip.tip.contains("3000, 5173"), "{}", chip.tip);
    let tip = h
        .frame()
        .button(&format!("hdr-{}-ports", away.pane.0))
        .and_then(|b| b.2.clone())
        .unwrap();
    assert_eq!(tip, chip.tip);
    let h_away = header_of(&mut h, away.pane.0);
    assert!(
        chip.rect.max.x <= h_away.buttons[0].rect.min.x,
        "the chip sits left of the buttons"
    );
    assert!(h_away.title_end <= chip.rect.min.x, "the title stops first");
    assert_eq!(header_of(&mut h, here.pane.0).ports.unwrap().text, ":8080");
    // Narrow panes: long names make the buttons give way (as in
    // `narrow_pane_drops_buttons_in_order`). The chip goes first: a header that dropped a
    // button had less than the title's minimum plus one 24 pt slot of room, and the chip
    // needs that minimum plus its own width (over 24 pt), so it has no chip. Wide headers keep
    // it.
    for s in [away.session, here.session] {
        twenty2nd_core::fake_backend::lock(&h.backend().details).insert(
            s,
            SessionDetail {
                fg_pid: 7,
                fg_name: "a-rather-long-program-name".to_owned(),
                fg_started_unix: 0,
            },
        );
    }
    h.wait_core("the details", |c| c.details.len() == 2);
    h.settle();
    let (mut dropped, mut kept) = (0, 0);
    for w in [1400.0, 1000.0, 900.0, 820.0, 700.0, 600.0] {
        h.resize(w, 700.0);
        for p in h.frame().panes {
            let plan = p.header.unwrap();
            // A tab of two panes: split right, split down, float, zoom, close.
            if plan.buttons.len() < 5 {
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

/// Every header text reads at 4.5:1 on its pane fill, focused or not, in every built-in theme
/// (dark and light); the hover glyph on its plate and Restore's accent on its tinted plate too.
/// The cwd is never brighter than the name.
#[test]
fn header_colours_read_in_every_theme() {
    let mut schemes = (false, false);
    for def in twenty2nd_design::themes::builtins() {
        let theme = def.theme;
        if theme.dark {
            schemes.0 = true;
        } else {
            schemes.1 = true;
        }
        for focused in [true, false] {
            let ink = header_ink(theme, focused);
            let want_fill = if focused {
                theme.pane
            } else {
                theme.pane_inactive
            };
            assert_eq!(ink.fill, want_fill);
            for (what, fg, bg) in [
                ("name", ink.name, ink.fill),
                ("cwd", ink.cwd, ink.fill),
                ("message", ink.message, ink.fill),
                ("faint button", ink.button_rest, ink.fill),
                ("hovered button", ink.button_hover, ink.button_plate),
                ("restore", ink.restore, ink.restore_plate),
            ] {
                let r = contrast(fg, bg);
                assert!(
                    r >= 4.5,
                    "{} {what} (focused {focused}): {r:.2}",
                    theme.name
                );
            }
            assert!(
                contrast(ink.name, ink.fill) >= contrast(ink.cwd, ink.fill) - 0.01,
                "{}: the cwd is dimmer",
                theme.name
            );
            assert_ne!(
                ink.disabled, ink.button_rest,
                "{}: disabled is greyed",
                theme.name
            );
        }
    }
    assert_eq!(schemes, (true, true), "dark and light themes checked");
}

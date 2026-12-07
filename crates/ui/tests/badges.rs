//! Badges: the same plates at 18 px. Solid = a live fact, hatch = unknown or absent.

use std::cell::RefCell;
use std::sync::Arc;

use egui::{
    Color32, FontData, FontDefinitions, FontFamily, FullOutput, Pos2, RawInput, Rect, Shape, Ui,
};
use twenty2nd_ui::audit::assert_portfolio_shapes;
use twenty2nd_ui::badge::*;
use twenty2nd_ui::fonts::with_ui_fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::theme::t;
use twenty2nd_ui::tokens::*;

const SCREEN: Rect = Rect {
    min: Pos2::ZERO,
    max: Pos2 {
        x: 1000.0,
        y: 600.0,
    },
};

fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn ctx_at(ppp: f32) -> egui::Context {
    let mut defs = FontDefinitions::empty();
    defs.font_data.insert(
        "plex-mono".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../design/assets/fonts/IBMPlexMono-Regular.ttf"
        ))),
    );
    for family in [FontFamily::Monospace, FontFamily::Proportional] {
        defs.families.insert(family, vec!["plex-mono".to_owned()]);
    }
    let ctx = egui::Context::default();
    ctx.set_fonts(with_ui_fonts(defs));
    twenty2nd_ui::style::apply(&ctx, twenty2nd_ui::theme::t());
    ctx.set_pixels_per_point(ppp);
    ctx
}

fn run(ctx: &egui::Context, ui_fn: impl FnMut(&mut Ui)) -> FullOutput {
    let input = RawInput {
        screen_rect: Some(SCREEN),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, ui_fn);
    out.textures_delta.clear();
    out
}

/// Every badge on sheet-a, row by row.
fn all() -> Vec<BadgeKind<'static>> {
    use AgentState::*;
    use BadgeKind::*;
    // Beats the globs: `AgentState::Error` (unreachable in egui: Features::NONE) shares the name.
    use BadgeKind::Error;
    vec![
        Agent(Run),
        Agent(Wait),
        Agent(Idle),
        Agent(Done),
        Agent(Unknown),
        Dirty(3),
        Dirty(0),
        Ahead(2),
        Behind(1),
        Branch("feat/rate-limit"),
        Branch("main"),
        AccountSelected("work"),
        AgentName("claude"),
        SignedIn,
        SignedOut,
        AccountUnknown,
        System,
        Upgrading,
        Reconnecting,
        Error("error"),
        Error("spawn failed"),
        Session("[22nd]"),
        AgentCount(Run, 3),
        AgentCount(Wait, 3),
        AgentCount(Idle, 6),
        AgentCount(Done, 2),
    ]
}

#[test]
fn colours_by_meaning_match_readme_table() {
    use AgentState::*;
    use BadgeKind::*;
    // Beats the globs: `AgentState::Error` (unreachable in egui: Features::NONE) shares the name.
    use BadgeKind::Error;
    let solid = |c| BadgeFill::Solid(hex(c));
    // Theme colours come from the current theme: 22nd Dark (nothing here changes it).
    let d = twenty2nd_ui::theme::dark();
    let surface = BadgeFill::Solid(d.surface);
    let table: Vec<(BadgeKind, BadgeFill, Color32, Option<Icon>)> = vec![
        (
            Agent(Run),
            BadgeFill::Solid(d.running),
            d.bg,
            Some(Icon::Activity),
        ),
        (
            Agent(Wait),
            BadgeFill::Solid(d.waiting),
            d.bg,
            Some(Icon::BellDot),
        ),
        (Agent(Idle), surface, d.dim, Some(Icon::CircleDashed)),
        (
            Agent(Unknown),
            BadgeFill::Hatch,
            d.faint,
            Some(Icon::CircleHelp),
        ),
        (Dirty(3), surface, d.fg, None),
        (Dirty(0), BadgeFill::None, hex(0x52525b), None),
        (Ahead(2), surface, d.fg, Some(Icon::ArrowUp)),
        (Behind(1), surface, d.fg, Some(Icon::ArrowDown)),
        (
            Branch("main"),
            BadgeFill::Solid(d.rule2),
            d.fg,
            Some(Icon::GitBranch),
        ),
        (
            AccountSelected("work"),
            BadgeFill::Solid(d.fg),
            d.bg,
            Some(Icon::Check),
        ),
        (SignedIn, surface, d.fg, Some(Icon::CircleCheck)),
        (SignedOut, BadgeFill::Hatch, d.faint, Some(Icon::LogOut)),
        (
            AccountUnknown,
            BadgeFill::Hatch,
            d.faint,
            Some(Icon::CircleHelp),
        ),
        (System, surface, d.dim, Some(Icon::Monitor)),
        (Upgrading, BadgeFill::Hatch, d.dim, Some(Icon::LoaderCircle)),
        (
            Reconnecting,
            BadgeFill::Solid(d.waiting),
            d.bg,
            Some(Icon::Unplug),
        ),
        (
            Error("error"),
            solid(0x7f1d1d),
            hex(0xfef2f2),
            Some(Icon::OctagonX),
        ),
        (Session("[22nd]"), BadgeFill::Solid(d.fg), d.bg, None),
        (
            AgentCount(Run, 3),
            BadgeFill::Solid(d.running),
            d.bg,
            Some(Icon::Activity),
        ),
    ];
    for (kind, fill, text, icon) in table {
        let look = badge_look(&kind);
        assert_eq!(look.fill, fill, "{kind:?} fill");
        assert_eq!(look.text, text, "{kind:?} text");
        assert_eq!(look.icon, icon, "{kind:?} icon");
    }
    assert_eq!(badge_look(&SignedIn).dot, Some(d.running));
    assert!(all()
        .iter()
        .filter(|k| **k != SignedIn)
        .all(|k| badge_look(k).dot.is_none()));
}

#[test]
fn texts_and_case() {
    use AgentState::*;
    use BadgeKind::*;
    // Beats the globs: `AgentState::Error` (unreachable in egui: Features::NONE) shares the name.
    use BadgeKind::Error;
    let shown = |k: BadgeKind| badge_text(&k);
    assert_eq!(shown(Agent(Run)), "RUN");
    assert_eq!(shown(Agent(Unknown)), "UNKNOWN");
    assert_eq!(shown(AgentCount(Idle, 6)), "6");
    assert_eq!(shown(Dirty(3)), "Δ3");
    assert_eq!(shown(Dirty(0)), "Δ0");
    assert_eq!(shown(Ahead(2)), "2");
    assert_eq!(shown(Branch("feat/Rate")), "feat/Rate");
    assert_eq!(shown(AccountSelected("work")), "work");
    assert_eq!(shown(AgentName("claude")), "claude");
    assert_eq!(shown(SignedIn), "SIGNED IN");
    assert_eq!(shown(SignedOut), "SIGNED OUT");
    assert_eq!(shown(System), "SYSTEM");
    assert_eq!(shown(Upgrading), "upgrading…");
    assert_eq!(shown(Reconnecting), "reconnecting…");
    assert_eq!(shown(Error("spawn failed")), "SPAWN FAILED");
    assert_eq!(shown(Session("[22nd]")), "[22nd]");
}

/// The case `badge_text` applies (design's `BadgeKind::caps`) is the caps of the badge's type.
#[test]
fn caps_follow_the_badge_font() {
    for kind in all() {
        assert_eq!(kind.caps(), badge_look(&kind).font.caps, "{kind:?}");
    }
}

fn segments_in(out: &FullOutput, rect: Rect) -> usize {
    fn count(shape: &Shape, rect: Rect) -> usize {
        match shape {
            Shape::Vec(v) => v.iter().map(|s| count(s, rect)).sum(),
            Shape::LineSegment { points, .. } => {
                usize::from(rect.contains(points[0]) && rect.contains(points[1]))
            }
            _ => 0,
        }
    }
    out.shapes.iter().map(|c| count(&c.shape, rect)).sum()
}

fn rects_in(out: &FullOutput, rect: Rect) -> Vec<(Rect, Color32)> {
    out.shapes
        .iter()
        .filter_map(|c| match &c.shape {
            Shape::Rect(r) if rect.contains_rect(r.rect) => Some((r.rect, r.fill)),
            _ => None,
        })
        .collect()
}

fn sheet(ui: &mut Ui) -> Vec<(BadgeKind<'static>, Rect)> {
    let mut out = Vec::new();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(BADGE_SPACING, 13.0);
        for kind in all() {
            out.push((kind, badge(ui, kind).rect));
        }
    });
    out
}

#[test]
fn badges_render_square_and_18_tall() {
    for ppp in [1.0, 1.5, 2.0] {
        let ctx = ctx_at(ppp);
        let rects = RefCell::new(Vec::new());
        let out = run(&ctx, |ui| *rects.borrow_mut() = sheet(ui));
        assert_portfolio_shapes(&out.shapes);
        for (kind, rect) in rects.borrow().iter() {
            assert_eq!(rect.height(), BADGE_HEIGHT, "{kind:?}");
        }
    }
}

#[test]
fn unknown_and_absent_are_hatched_live_facts_are_solid() {
    let ctx = ctx_at(1.0);
    let rects = RefCell::new(Vec::new());
    let out = run(&ctx, |ui| *rects.borrow_mut() = sheet(ui));
    for (kind, rect) in rects.borrow().iter().copied() {
        let hatched = segments_in(&out, rect) > 0;
        assert_eq!(
            hatched,
            badge_look(&kind).fill == BadgeFill::Hatch,
            "{kind:?}"
        );
        let plates = rects_in(&out, rect);
        match badge_look(&kind).fill {
            BadgeFill::None => assert!(plates.is_empty(), "{kind:?}"),
            BadgeFill::Solid(c) => assert_eq!(plates[0], (rect, c), "{kind:?}"),
            BadgeFill::Hatch => assert_eq!(plates[0], (rect, t().hatch_base), "{kind:?}"),
        }
    }
}

#[test]
fn signed_in_shows_a_green_square() {
    let ctx = ctx_at(1.0);
    let rect = RefCell::new(Rect::NOTHING);
    let out = run(&ctx, |ui| {
        *rect.borrow_mut() = badge(ui, BadgeKind::SignedIn).rect
    });
    let dots: Vec<_> = rects_in(&out, *rect.borrow())
        .into_iter()
        .filter(|(_, c)| *c == t().running)
        .collect();
    assert_eq!(dots.len(), 1);
    assert_eq!(dots[0].0.size(), egui::vec2(BADGE_DOT, BADGE_DOT));
}

#[test]
fn badge_icons_are_glyphs() {
    let ctx = ctx_at(1.0);
    let out = run(&ctx, |ui| {
        sheet(ui);
    });
    let texts: Vec<String> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    for kind in all() {
        if let Some(icon) = badge_look(&kind).icon {
            assert!(texts.contains(&icon.to_string()), "{kind:?}");
        }
        assert!(texts.contains(&badge_text(&kind)), "{kind:?}");
    }
}

/// Badge text reads (>= 4.5:1) on its own fill, hatch base or the background, in both themes.
/// `Dirty(0)` is the deliberately muted "nothing changed" mark and is exempt.
#[test]
fn badge_text_reads_in_both_themes() {
    use twenty2nd_ui::theme::{contrast, dark, light};
    for theme in [dark(), light()] {
        for kind in all().iter().filter(|k| **k != BadgeKind::Dirty(0)) {
            let look = badge_look_in(theme, kind);
            let behind = match look.fill {
                BadgeFill::Solid(fill) => fill,
                BadgeFill::Hatch => theme.hatch_base,
                BadgeFill::None => theme.bg,
            };
            let ratio = contrast(look.text, behind);
            assert!(ratio >= 4.5, "{} {kind:?}: {ratio:.2}", theme.name);
        }
    }
    // DONE: the running colour (the agent finished while nobody looked), its own icon.
    for theme in [dark(), light()] {
        let done = badge_look_in(theme, &BadgeKind::Agent(AgentState::Done));
        assert_eq!(done.fill, BadgeFill::Solid(theme.running), "{}", theme.name);
        assert_eq!(done.text, theme.ink_on(theme.running), "{}", theme.name);
        assert_eq!(done.icon, Some(Icon::CircleCheck));
        let count = badge_look_in(theme, &BadgeKind::AgentCount(AgentState::Done, 2));
        assert_eq!(count.fill, done.fill);
    }
    assert_eq!(badge_text(&BadgeKind::Agent(AgentState::Done)), "DONE");
    // The RUN badge in 22nd Light: light ink on the dark green fill.
    let run = badge_look_in(light(), &BadgeKind::Agent(AgentState::Run));
    assert_eq!(run.fill, BadgeFill::Solid(light().running));
    assert_eq!(run.text, light().bg);
}

// R5: the whole app's shapes at 1x / 1.5x / 2x and at the 800×500 minimum window.
// Included from `workspace_view::tests` so it can drive the view through its test harness.

use super::*;
use eframe::egui::{Color32, Shape};
use twenty2nd_ui::paint::hair_width;

/// Run a few frames of `h` at `size` and `ppp`; return the last output.
pub(super) fn shot(h: &mut Harness, size: egui::Vec2, ppp: f32) -> egui::FullOutput {
    // As `main` does: the app's fonts, then the design system's style (once per harness).
    let styled = egui::Id::unique("22nd-visual-check-styled");
    if !h.ctx.data(|d| d.get_temp::<bool>(styled).unwrap_or(false)) {
        crate::theme::install_fonts(&h.ctx);
        crate::theme::install_style(&h.ctx);
        h.ctx.data_mut(|d| d.insert_temp(styled, true));
    }
    h.ctx.set_pixels_per_point(ppp);
    let mut last = None;
    for _ in 0..4 {
        h.time += 0.1;
        let input = egui::RawInput {
            time: Some(h.time),
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let view = &mut h.view;
        let mut out = h.ctx.run_ui(input, |ui| view.ui(ui));
        out.textures_delta.clear();
        last = Some(out);
    }
    last.unwrap()
}

fn walk<'a>(shape: &'a Shape, out: &mut Vec<&'a Shape>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
        s => out.push(s),
    }
}

fn flat(out: &egui::FullOutput) -> Vec<&Shape> {
    let mut v = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, &mut v);
    }
    v
}

/// Rules and hatch lines are whole-pixel hairlines at every scale.
fn assert_hairlines(out: &egui::FullOutput, ppp: f32) {
    let want = hair_width(ppp);
    for s in flat(out) {
        if let Shape::LineSegment { stroke, .. } = s {
            if [t().rule, t().rule2, t().hatch].contains(&stroke.color) {
                assert!(
                    (stroke.width - want).abs() < 1e-3,
                    "hairline {} at ppp {ppp}, want {want}",
                    stroke.width
                );
            }
        }
    }
}

/// egui's own default look: fills and the selection blue never show up.
fn assert_no_default_egui_look(out: &egui::FullOutput) {
    let defaults = [
        Color32::from_rgb(0x1b, 0x1b, 0x1b),
        Color32::from_rgb(0x3c, 0x3c, 0x3c),
        Color32::from_rgb(0x5a, 0x5a, 0x5a),
        Color32::from_rgb(0x90, 0xd1, 0xff),
    ];
    for s in flat(out) {
        let colors: Vec<Color32> = match s {
            Shape::Rect(r) => vec![r.fill, r.stroke.color],
            Shape::LineSegment { stroke, .. } => vec![stroke.color],
            Shape::Path(p) => vec![p.fill],
            _ => Vec::new(),
        };
        for c in colors {
            assert!(!defaults.contains(&c), "default egui colour {c:?} in {s:?}");
        }
    }
}

/// The shape, hairline and default-look audits of a frame drawn for `platform` (the
/// harness's pinned one) with the sidebar shown.
pub(super) fn check(out: &egui::FullOutput, ppp: f32, platform: crate::shortcuts::Platform) {
    check_frame(out, ppp, platform, false);
}

/// [`check`] for a frame whose sidebar is shown or `sidebar_hidden`.
fn check_frame(
    out: &egui::FullOutput,
    ppp: f32,
    platform: crate::shortcuts::Platform,
    sidebar_hidden: bool,
) {
    crate::sidebar::assert_frame_shapes(&out.shapes, platform, sidebar_hidden, None);
    assert_hairlines(out, ppp);
    assert_no_default_egui_look(out);
}

/// Main state: a worktree with two stacked panes, an agent in the first.
fn main_state() -> Harness {
    let mut h = Harness::with_shared(memory_ws());
    h.view.select(Path::new("/r/app-x"));
    h.settle();
    h.cmd(egui::Key::D, true);
    h.settle();
    let first = h.tab().leaves()[0].1;
    let running = twenty2nd_proto::AgentStatus {
        agent: Some(AgentKind::Claude),
        state: AgentState::Running,
        attention: false,
    };
    if let Some(i) = lock(&h.backend.infos).get_mut(&first) {
        i.status = running;
    }
    if let Some(i) = h.view.core.infos.get_mut(&first) {
        i.status = running;
    }
    h
}

fn delete_state() -> Harness {
    let mut h = Harness::with_shared(memory_ws());
    h.view.select(Path::new("/r/app-x"));
    h.settle();
    h.view
        .open_delete(Path::new("/r/app"), Path::new("/r/app-x"));
    h.until(|v| delete_dialog(v).is_some_and(|(p, _, idle)| p.is_some() && idle));
    h
}

fn accounts_state() -> (tempfile::TempDir, Harness) {
    let (dir, home) = temp_accounts();
    home.install().unwrap();
    home.add(Tool::Claude, "Work", 0).unwrap();
    let mut h = Harness::with_accounts(two_worktrees(), Some(home));
    h.until(|v| v.core.accounts.states().iter().any(|s| !s.accounts.is_empty()));
    h.view.core.accounts.toggle(Tool::Claude);
    (dir, h)
}

/// Fixed changes for the CHANGES view: three files, a diff with adds, deletes and context.
struct SampleChanges;

impl crate::diff_view::DiffSource for SampleChanges {
    fn files(&self, _: &Path) -> Result<Vec<twenty2nd_git::diff::ChangedFile>, String> {
        use twenty2nd_git::diff::{ChangedFile, FileStatus};
        let f = |path: &str, status, insertions, deletions| ChangedFile {
            path: path.into(),
            status,
            insertions,
            deletions,
            binary: false,
        };
        Ok(vec![
            f("crates/app/src/main.rs", FileStatus::Modified, 2, 1),
            f("docs/new.md", FileStatus::Untracked, 4, 0),
            f("old.rs", FileStatus::Deleted, 0, 9),
        ])
    }

    fn diff(
        &self,
        _: &Path,
        _: &twenty2nd_git::diff::ChangedFile,
    ) -> Result<crate::diff_view::DiffDoc, String> {
        use twenty2nd_git::diff::{FileDiff, Hunk, Line, LineKind};
        let l = |kind, text: &str| Line {
            kind,
            text: text.into(),
        };
        Ok(crate::diff_view::DiffDoc::from_diff(FileDiff {
            hunks: vec![Hunk {
                old_start: 10,
                new_start: 10,
                lines: vec![
                    l(LineKind::Context, "fn main() {"),
                    l(LineKind::Del, "    old();"),
                    l(LineKind::Add, "    new();"),
                    l(LineKind::Add, "    more();"),
                    l(LineKind::Context, "}"),
                ],
            }],
            ..FileDiff::default()
        }))
    }
}

fn changes_state() -> Harness {
    let mut h = main_state();
    h.view.changes = Some(crate::diff_view::DiffView::with_source(
        h.view.core.jobs.sibling(),
        "/r/app-x".into(),
        "feature/x".into(),
        Arc::new(SampleChanges),
    ));
    h.until(|v| {
        v.changes
            .as_ref()
            .is_some_and(|c| c.is_ready_for_test())
    });
    h
}

fn empty_state() -> Harness {
    Harness::with(MemoryWorkspace::new(Vec::new()))
}

#[test]
fn whole_app_audit_at_scales() {
    let size = egui::vec2(1440.0, 900.0);
    let (_dir, accounts) = accounts_state();
    let mut states = [
        main_state(),
        delete_state(),
        accounts,
        empty_state(),
        changes_state(),
    ];
    for h in &mut states {
        for ppp in [1.0, 1.5, 2.0] {
            check(&shot(h, size, ppp), ppp, h.view.platform);
        }
    }
}

#[test]
fn hidden_sidebar_audit_at_scales() {
    let size = egui::vec2(1440.0, 900.0);
    for platform in [crate::shortcuts::Platform::Mac, crate::shortcuts::Platform::Windows] {
        let mut h = main_state();
        h.view.platform = platform;
        h.view.core.layout.sidebar_hidden = true;
        for ppp in [1.0, 1.5, 2.0] {
            check_frame(&shot(&mut h, size, ppp), ppp, platform, true);
        }
    }
}

#[test]
fn narrow_window_layout() {
    let size = egui::vec2(800.0, 500.0);
    let frame = chrome::frame_layout(
        Rect::from_min_size(egui::Pos2::ZERO, size),
        twenty2nd_os::Platform::CURRENT,
        false,
    );
    let parts = [frame.title_cell, frame.tabbar, frame.sidebar, frame.main, frame.status];
    for (i, a) in parts.iter().enumerate() {
        for b in &parts[i + 1..] {
            assert!(!a.intersects(b.shrink(0.5)), "{a:?} overlaps {b:?}");
        }
    }
    for ppp in [1.0, 2.0] {
        let mut h = main_state();
        let out = shot(&mut h, size, ppp);
        check(&out, ppp, h.view.platform);
        for s in flat(&out) {
            if let Shape::Text(t) = s {
                let r = t.visual_bounding_rect();
                if r.max.y <= frame.title_cell.max.y && r.max.x <= frame.title_cell.max.x {
                    assert!(
                        r.min.x >= chrome::traffic_lights_width(twenty2nd_os::Platform::CURRENT),
                        "{:?} under the traffic lights",
                        t.galley.text()
                    );
                }
                assert!(r.max.x <= size.x + 0.5, "{:?} past the window", t.galley.text());
            }
        }
        // The terminal takes the whole pane width: no info column (the facts are in the
        // status line).
        assert!(!flat(&out).iter().any(|s| matches!(s, Shape::Text(t) if t.galley.text() == "agent")));
    }
}

#[test]
fn no_default_egui_look() {
    let size = egui::vec2(1280.0, 800.0);
    assert_no_default_egui_look(&shot(&mut main_state(), size, 1.0));
    assert_no_default_egui_look(&shot(&mut delete_state(), size, 1.0));
    // Context menus too: right-click a worktree row.
    let mut h = main_state();
    crate::theme::install_fonts(&h.ctx);
    crate::theme::install_style(&h.ctx);
    // Second worktree row: head 78, captions 24, repo row 36, first worktree row 30.
    let pos = egui::pos2(60.0, 36.0 + 78.0 + 24.0 + 36.0 + 30.0 + 15.0);
    h.frame(vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        h.frame(vec![Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }]);
    }
    let out = shot(&mut h, size, 1.0);
    assert!(
        flat(&out)
            .iter()
            .any(|s| matches!(s, Shape::Text(t) if t.galley.text().contains("Delete worktree"))),
        "context menu open"
    );
    check(&out, 1.0, h.view.platform);
}

/// The title row's tab bar is capsules (mockup v5 `.capx`): the active one the raised card,
/// its program icon square and the tab's Running spinner inside it, no `1:` tmux prefix.
#[test]
fn title_row_shows_tab_capsules() {
    let size = egui::vec2(1440.0, 900.0);
    let mut h = main_state();
    let out = shot(&mut h, size, 1.0);
    let frame = chrome::frame_layout(
        Rect::from_min_size(egui::Pos2::ZERO, size),
        h.view.platform,
        false,
    );
    let row = frame.tabbar.expand(0.5);
    let shapes = flat(&out);
    let card = shapes
        .iter()
        .find_map(|s| match s {
            Shape::Rect(r)
                if r.corner_radius == egui::CornerRadius::same(tabs::CAP_RADIUS)
                    && r.blur_width == 0.0
                    && r.fill == t().card
                    && row.contains_rect(r.rect) =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("an active capsule in the title row");
    assert!((card.height() - tabs::CAP_H).abs() < 0.01, "{card:?}");
    assert!(shapes.iter().any(|s| matches!(s, Shape::Rect(r)
        if r.corner_radius == egui::CornerRadius::same(tabs::ICON_RADIUS)
            && card.contains_rect(r.rect))));
    let spinner = shapes.iter().any(|s| matches!(s, Shape::Path(p)
        if p.stroke.color == egui::epaint::ColorMode::Solid(t().running)
            && card.contains_rect(p.visual_bounding_rect())));
    assert!(spinner, "the tab's Running mark");
    for s in &shapes {
        if let Shape::Text(x) = s {
            if row.contains_rect(x.visual_bounding_rect()) {
                assert!(!x.galley.text().starts_with("1:"), "{:?}", x.galley.text());
            }
        }
    }
}

/// Glass (Task 9): the sidebar and title row take the translucent tint, while everything in
/// the pane / group region stays fully opaque; the frame audit still passes.
#[test]
fn glass_fills_keep_panes_opaque() {
    let size = egui::vec2(1440.0, 900.0);
    let mut h = main_state();
    h.view.set_glass(true);
    let out = shot(&mut h, size, 1.0);
    let frame = chrome::frame_layout(
        Rect::from_min_size(egui::Pos2::ZERO, size),
        h.view.platform,
        false,
    );
    let tint = Color32::from_rgba_unmultiplied(
        t().bg.r(),
        t().bg.g(),
        t().bg.b(),
        twenty2nd_ui::style::glass_alpha(t().src),
    );
    let shapes = flat(&out);
    let rects: Vec<&egui::epaint::RectShape> = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Rect(r) => Some(r),
            _ => None,
        })
        .collect();
    let sidebar = rects
        .iter()
        .find(|r| r.fill == tint && r.rect.contains_rect(frame.sidebar))
        .expect("the tinted fill behind the sidebar");
    assert!(sidebar.fill.a() >= crate::glass::GLASS_TINT_ALPHA && sidebar.fill.a() < 255);
    // Nothing opaque covers the sidebar or the title row: the chrome's own `bg` gives way.
    for area in [frame.sidebar, frame.title_cell, frame.tabbar] {
        assert!(
            !rects.iter().any(|r| r.fill.a() == 255 && r.rect.contains_rect(area)),
            "an opaque fill over {area:?}"
        );
    }
    assert!(
        rects
            .iter()
            .any(|r| r.fill == tint && r.rect.contains_rect(frame.title_cell.union(frame.tabbar))),
        "the title row is tinted too"
    );
    // The pane region: the opaque window fill under it, and no see-through fill on it.
    let main = frame.main;
    assert!(
        rects
            .iter()
            .any(|r| r.fill == t().window && r.fill.a() == 255 && r.rect.contains_rect(main)),
        "opaque window fill behind the panes"
    );
    let mut fills = 0;
    for s in &shapes {
        let (fill, rect) = match s {
            Shape::Rect(r) => (r.fill, r.rect),
            Shape::Path(p) => (p.fill, p.visual_bounding_rect()),
            _ => continue,
        };
        if fill.a() > 0 && main.contains_rect(rect) {
            fills += 1;
            assert_eq!(fill.a(), 255, "{s:?} in the pane region");
        }
    }
    assert!(fills >= 2, "pane fills seen: {fills}");
    check(&out, 1.0, h.view.platform);
}

/// Classic draws today's frame: no tint anywhere, the window fill over the whole main column
/// (title row's tab bar included), and the existing audit passes unchanged.
#[test]
fn classic_frame_unchanged() {
    let size = egui::vec2(1440.0, 900.0);
    let mut h = main_state();
    let out = shot(&mut h, size, 1.0);
    let frame = chrome::frame_layout(
        Rect::from_min_size(egui::Pos2::ZERO, size),
        h.view.platform,
        false,
    );
    let shapes = flat(&out);
    for s in &shapes {
        if let Shape::Rect(r) = s {
            let a = r.fill.a();
            assert!(
                !(crate::glass::GLASS_TINT_ALPHA..255).contains(&a),
                "a Glass tint in Classic: {s:?}"
            );
        }
    }
    let column = frame.tabbar.union(frame.main);
    assert!(shapes.iter().any(|s| matches!(s, Shape::Rect(r)
        if r.fill == t().window && r.rect.contains_rect(column))));
    for ppp in [1.0, 1.5, 2.0] {
        check(&shot(&mut h, size, ppp), ppp, h.view.platform);
    }
}

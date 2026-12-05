//! Frameless widgets: prompt segments, chips, buttons, fields and the band dialog.

use std::cell::RefCell;
use std::time::Duration;

use egui::{pos2, vec2, Event, FontDefinitions, FullOutput, Id, Pos2, RawInput, Rect, Shape, Ui};
use twenty2nd_ui::audit::{assert_portfolio_shapes, audit};
use twenty2nd_ui::fonts::{body, strong, with_ui_fonts};
use twenty2nd_ui::theme::t;
use twenty2nd_ui::tokens::*;
use twenty2nd_ui::widgets::*;

const SCREEN: Rect = Rect {
    min: Pos2::ZERO,
    max: Pos2 { x: 800.0, y: 600.0 },
};

fn ctx() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(with_ui_fonts(FontDefinitions::default()));
    twenty2nd_ui::style::apply(&ctx, twenty2nd_ui::theme::t());
    ctx
}

fn input(events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(SCREEN),
        focused: true,
        events,
        ..Default::default()
    }
}

fn run(ctx: &egui::Context, events: Vec<Event>, ui_fn: impl FnMut(&mut Ui)) -> FullOutput {
    let mut out = ctx.run_ui(input(events), ui_fn);
    out.textures_delta.clear();
    out
}

fn repaint_delay(out: &FullOutput) -> Duration {
    out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

/// Every widget once, top to bottom; returns each one's rect and id.
fn gallery(ui: &mut Ui, text: &mut String) -> Vec<(Rect, Id)> {
    let prompt = prompt_segs("api-server", Some("feat/rate-limit"), true, "claude");
    let responses = [
        text_button(ui, "new"),
        danger_button(ui, "delete"),
        field(ui, text, "name"),
        chip(ui, "22nd", strong(FONT_STATUS_SIZE)),
        segs(ui, &prompt, body()),
    ];
    responses.iter().map(|r| (r.rect, r.id)).collect()
}

#[test]
fn widgets_pass_audit() {
    let ctx = ctx();
    let text = RefCell::new(String::from("main"));
    let rects = RefCell::new(Vec::new());
    let mut show = |ui: &mut Ui| *rects.borrow_mut() = gallery(ui, &mut text.borrow_mut());

    let idle = run(&ctx, vec![], &mut show);
    assert_portfolio_shapes(&idle.shapes);
    let widgets = rects.borrow().clone();
    assert_eq!(widgets.len(), 5);

    for (rect, id) in widgets {
        let hovered = run(&ctx, vec![Event::PointerMoved(rect.center())], &mut show);
        assert_portfolio_shapes(&hovered.shapes);

        ctx.memory_mut(|m| m.request_focus(id));
        let focused = run(&ctx, vec![], &mut show);
        assert_portfolio_shapes(&focused.shapes);
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
}

#[test]
fn focused_button_shows_plus_marks() {
    let ctx = ctx();
    let id = RefCell::new(None);
    let mut show = |ui: &mut Ui| *id.borrow_mut() = Some(text_button(ui, "new").id);
    let idle = run(&ctx, vec![], &mut show);
    let segments = |out: &FullOutput| {
        out.shapes
            .iter()
            .filter(|c| matches!(c.shape, Shape::LineSegment { .. }))
            .count()
    };
    assert_eq!(segments(&idle), 0);
    ctx.memory_mut(|m| m.request_focus(id.borrow().unwrap()));
    let focused = run(&ctx, vec![], &mut show);
    assert_eq!(segments(&focused), 8, "four + marks of two strokes");
}

#[test]
fn prompt_segs_mockup_line() {
    let segs = prompt_segs("api-server", Some("feat/rate-limit"), true, "claude");
    let texts: Vec<&str> = segs.iter().map(|s| s.text.as_ref()).collect();
    assert_eq!(
        texts,
        [
            "➜",
            " api-server",
            " git:(",
            "feat/rate-limit",
            ")",
            " ✗",
            " claude"
        ]
    );
    let colors: Vec<_> = segs.iter().map(|s| s.color).collect();
    assert_eq!(
        colors,
        [
            t().running,
            t().dim,
            t().faint,
            t().fg,
            t().faint,
            t().waiting,
            t().fg
        ]
    );

    let no_branch: Vec<String> = prompt_segs("api", None, true, "ls")
        .iter()
        .map(|s| s.text.to_string())
        .collect();
    assert_eq!(no_branch, ["➜", " api", " ✗", " ls"]);
    let clean: Vec<String> = prompt_segs("api", Some("main"), false, "ls")
        .iter()
        .map(|s| s.text.to_string())
        .collect();
    assert_eq!(clean, ["➜", " api", " git:(", "main", ")", " ls"]);
}

#[test]
fn segs_truncate_with_ellipsis() {
    let ctx = ctx();
    let segs_line = prompt_segs("api-server", Some("feat/rate-limit"), true, "claude");
    let width = RefCell::new(0.0);
    let out = run(&ctx, vec![], |ui| {
        ui.allocate_ui(vec2(80.0, 40.0), |ui| {
            ui.set_max_width(80.0);
            *width.borrow_mut() = segs(ui, &segs_line, body()).rect.width();
        });
    });
    assert!(*width.borrow() <= 80.0, "{}", width.borrow());
    let galleys: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            Shape::Text(t) => Some(t.galley.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(galleys.len(), 1);
    assert_eq!(galleys[0].rows.len(), 1, "one line, no wrap");
    let shown = galleys[0].rows.last().unwrap().row.text();
    assert!(shown.ends_with('…'), "{shown:?}");
}

#[test]
fn blink_visible_steps() {
    let at = |ms| blink_visible(Duration::from_millis(ms), 500);
    assert!(at(0));
    assert!(at(499));
    assert!(!at(500));
    assert!(!at(999));
    assert!(at(1000));
}

#[test]
fn idle_field_does_not_repaint() {
    let ctx = ctx();
    let mut text = String::from("main");
    // egui repaints its first two passes of any context; after that an idle field is quiet.
    for pass in 0..5 {
        let out = run(&ctx, vec![], |ui| {
            field(ui, &mut text, "name");
        });
        if pass >= 2 {
            assert_eq!(repaint_delay(&out), Duration::MAX, "pass {pass}");
        }
    }
}

fn has_block_cursor(out: &FullOutput) -> bool {
    out.shapes
        .iter()
        .any(|c| matches!(&c.shape, Shape::Rect(r) if r.fill == t().fg))
}

#[test]
fn focused_field_blinks_and_repaints_for_blink_only() {
    let ctx = ctx();
    let mut text = String::from("main");
    let mut id = None;
    let at = |secs: f64, text: &mut String, id: &mut Option<Id>| {
        let mut raw = input(vec![]);
        raw.time = Some(secs);
        let mut out = ctx.run_ui(raw, |ui| *id = Some(field(ui, text, "name").id));
        out.textures_delta.clear();
        out
    };
    at(0.0, &mut text, &mut id);
    at(0.0, &mut text, &mut id);
    ctx.memory_mut(|m| m.request_focus(id.unwrap()));
    let on = at(10.0, &mut text, &mut id); // focus starts here
    assert!(has_block_cursor(&on));
    let on_later = at(10.2, &mut text, &mut id);
    assert!(has_block_cursor(&on_later));
    let delay = repaint_delay(&on_later);
    assert!(
        delay > Duration::from_millis(250) && delay <= Duration::from_millis(300),
        "wakes for the next blink step: {delay:?}"
    );
    let off = at(10.7, &mut text, &mut id);
    assert!(!has_block_cursor(&off));
    assert!(at(11.1, &mut text, &mut id).shapes.len() > off.shapes.len());
}

#[test]
fn block_cursor_is_one_cell() {
    let r = block_cursor_rect(pos2(10.0, 20.0), vec2(7.5, 19.0));
    assert_eq!(r, Rect::from_min_size(pos2(10.0, 20.0), vec2(7.5, 19.0)));
}

#[test]
fn band_layout_values() {
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0));
    let (band, content) = band_layout(screen, 200.0);
    assert_eq!(
        band,
        Rect::from_min_max(pos2(0.0, 326.0), pos2(1440.0, 574.0))
    );
    assert_eq!(
        content,
        Rect::from_min_max(pos2(440.0, 350.0), pos2(1000.0, 550.0))
    );
}

#[test]
fn band_layout_narrow() {
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(500.0, 900.0));
    let (band, content) = band_layout(screen, 200.0);
    assert_eq!(band.width(), 500.0);
    assert_eq!(content.width(), 452.0);
    assert_eq!(content.min.x, 24.0);
}

#[test]
fn band_dialog_passes_audit() {
    let ctx = ctx();
    let mut text = String::from("feat/x");
    for _ in 0..2 {
        let out = run(&ctx, vec![], |ui| {
            text_button(ui, "behind the scrim");
            band_dialog(ui, "new worktree", |ui| {
                field(ui, &mut text, "branch");
                text_button(ui, "create");
            });
        });
        assert!(audit(&out.shapes).is_empty(), "{:?}", audit(&out.shapes));
        let lines = out
            .shapes
            .iter()
            .flat_map(|c| match &c.shape {
                Shape::Vec(v) => v.clone(),
                s => vec![s.clone()],
            })
            .filter(|s| matches!(s, Shape::LineSegment { .. }))
            .count();
        assert!(lines > 50, "hatch scrim and rules: {lines}");
    }
}

fn texts(segs: &[Seg]) -> Vec<String> {
    segs.iter().map(|s| s.text.to_string()).collect()
}

#[test]
fn ps_prompt_basic() {
    let segs = ps_prompt_segs(r"C:\code\repo", Some("main"), true, "pwsh", 40);
    assert_eq!(
        texts(&segs),
        [
            "PS",
            r" C:\code\repo",
            " [",
            "main",
            " ✗",
            "]",
            ">",
            " pwsh"
        ]
    );
    let colors: Vec<_> = segs.iter().map(|s| s.color).collect();
    assert_eq!(
        colors,
        [
            t().running,
            t().dim,
            t().faint,
            t().fg,
            t().waiting,
            t().faint,
            t().faint,
            t().fg
        ]
    );
    let clean = ps_prompt_segs(r"C:\code\repo", Some("main"), false, "pwsh", 40);
    assert_eq!(
        texts(&clean),
        ["PS", r" C:\code\repo", " [", "main", "]", ">", " pwsh"]
    );
    let no_branch = ps_prompt_segs(r"C:\code\repo", None, true, "pwsh", 40);
    assert_eq!(texts(&no_branch), ["PS", r" C:\code\repo", ">", " pwsh"]);
    // OSC 7 style forward slashes read as Windows paths.
    let slashes = ps_prompt_segs("C:/code/repo", None, false, "pwsh", 40);
    assert_eq!(slashes[1].text, r" C:\code\repo");
}

#[test]
fn ps_prompt_shortens_long_paths() {
    let long = r"C:\Users\someone\work\clients\repo";
    let segs = ps_prompt_segs(long, None, false, "pwsh", 20);
    assert_eq!(segs[1].text, r" C:\…\clients\repo");
    // Exactly at the limit stays whole; two components never shorten.
    let at = ps_prompt_segs(r"C:\a\b", None, false, "x", 6);
    assert_eq!(at[1].text, r" C:\a\b");
    let rel = ps_prompt_segs(r"a\bbbbbb\cccccc\dddddd", None, false, "x", 5);
    assert_eq!(rel[1].text, r" …\cccccc\dddddd");
    let two = ps_prompt_segs(r"D:\averyveryverylongname", None, false, "x", 3);
    assert_eq!(two[1].text, r" D:\averyveryverylongname");
}

#[test]
fn ps_prompt_unc_path() {
    let unc = r"\\server\share\team\project\repo";
    let segs = ps_prompt_segs(unc, None, false, "pwsh", 10);
    assert_eq!(segs[1].text, r" \\server\share\…\project\repo");
    let short = ps_prompt_segs(r"\\server\share", None, false, "pwsh", 40);
    assert_eq!(short[1].text, r" \\server\share");
    // Verbatim forms are shown in their plain form, keeping the real server and share.
    let vunc = ps_prompt_segs(
        r"\\?\UNC\buildserver\shared-projects\team\parent\repo",
        None,
        false,
        "pwsh",
        10,
    );
    assert_eq!(
        vunc[1].text,
        r" \\buildserver\shared-projects\…\parent\repo"
    );
    let vdrive = ps_prompt_segs(r"\\?\C:\a\b\c\d", None, false, "x", 3);
    assert_eq!(vdrive[1].text, r" C:\…\c\d");
}

#[test]
fn ps_prompt_vietnamese_path_char_count() {
    // 24 chars but far more bytes: not shortened at max_chars = 24.
    let path = r"C:\Người dùng\Tài liệu\ă";
    assert_eq!(path.chars().count(), 24);
    assert!(path.len() > 24);
    let kept = ps_prompt_segs(path, None, false, "pwsh", 24);
    assert_eq!(kept[1].text, format!(" {path}"));
    // The drive is not counted against the budget: 21 chars remain after `C:`.
    let cut = ps_prompt_segs(path, None, false, "pwsh", 20);
    assert_eq!(cut[1].text, r" C:\…\Tài liệu\ă");
}

#[test]
fn ps_prompt_shapes_pass_audit() {
    let ctx = ctx();
    let segs_line = ps_prompt_segs(r"C:\Users\x\work\repo", Some("main"), true, "pwsh", 12);
    let out = run(&ctx, vec![], |ui| {
        segs(ui, &segs_line, body());
    });
    assert_portfolio_shapes(&out.shapes);
}

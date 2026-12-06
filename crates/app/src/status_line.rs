//! tmux-style status line (`context-a` footer, owner's layout change: the agent info panel
//! lives here now).
//!
//! Left: the `[22nd]` session plate, the selected worktree (`repo:branch`) and the tab list.
//! Right, left to right: one usage-bar group per provider (logo, 5 h and weekly bars), the
//! focused pane's facts (agent, state, account, branch, diff, pid, uptime), the RUN/WAIT/DONE
//! counts, notices, `pty N` and the clock. When the window is narrow, segments are dropped lowest
//! priority first ([`keep_by_priority`]); the tab list on the left goes before any of them.
//! The model (segments, priorities, usage items, clock) is `twenty2nd_core::models::status`;
//! this file measures and paints it.

use std::time::SystemTime;

use eframe::egui::{self, pos2, Align, Color32, Layout, Painter, Rect, Sense, UiBuilder};
use twenty2nd_ui::badge::{badge, badge_width, BadgeKind};
use twenty2nd_ui::color::c32;
use twenty2nd_ui::fonts;
use twenty2nd_ui::paint::hline;
use twenty2nd_ui::tokens::{BADGE_SPACING, COLOR_G3, LAYOUT_STATUS_PAD};

use twenty2nd_core::models::measure::{fit_width, TextStyle};

use crate::egui_adapt::PainterMeasure;
use crate::quota::{self, ProviderUsage};
use crate::theme::t;

pub use twenty2nd_core::models::clock::{local_time, now_unix};
use twenty2nd_core::models::status::{
    choose_usage_detail, keep_by_priority, prio, segments, usage_items, usage_tooltip, Detail,
    Part, Segment, UItem, BAR_H, BAR_W, ICON_W, LOCATION_SHARE, LOGO_PT, NOTICE_SHARE,
};
#[cfg(test)]
pub use twenty2nd_core::models::status::{clock_text, diff_text, uptime, Focus, Notice};
pub use twenty2nd_core::models::status::{NotifyChip, StatusAction, StatusModel};

/// `s` cut with `…` so it is at most `max_w` wide in the status font.
pub fn fit_text(painter: &Painter, s: &str, max_w: f32) -> String {
    fit_width(&PainterMeasure(painter), s, TextStyle::Status, max_w)
}

fn item_width(painter: &Painter, i: &UItem) -> f32 {
    match i {
        UItem::Logo(_) => LOGO_PT,
        UItem::Bar(_) => BAR_W,
        UItem::Text(s, _) => text_width(painter, s),
        UItem::Gap(w) => *w,
    }
}

/// A logo texture for 13 pt: 32 px on a 2x display, 16 px otherwise (the sizes the logo
/// module rasterises), so it is never scaled up.
fn logo_texture(ctx: &egui::Context, logo: twenty2nd_ui::logos::Logo) -> egui::TextureHandle {
    let px = if ctx.pixels_per_point() >= 1.5 {
        32
    } else {
        16
    };
    twenty2nd_ui::logos::texture(ctx, logo, px, t().dark)
}

/// How the parts are drawn right now.
#[derive(Clone, Copy)]
struct Paint {
    detail: Detail,
    now: SystemTime,
}

fn text_width(painter: &Painter, s: &str) -> f32 {
    painter
        .layout_no_wrap(s.to_owned(), fonts::status(), Color32::WHITE)
        .size()
        .x
}

fn part_width(painter: &Painter, p: &Part, paint: Paint) -> f32 {
    match p {
        Part::Usage(u) => usage_items(u, paint.detail, paint.now)
            .iter()
            .map(|i| item_width(painter, i))
            .sum(),
        Part::Badge(kind) => badge_width(painter, kind),
        Part::Text(s, _) | Part::Chip(s, _) => text_width(painter, s),
        Part::Icon(..) => ICON_W,
    }
}

fn segment_width(painter: &Painter, s: &Segment, paint: Paint) -> f32 {
    let n = s.parts.len() as f32;
    s.parts
        .iter()
        .map(|p| part_width(painter, p, paint))
        .sum::<f32>()
        + BADGE_SPACING * (n - 1.0)
}

/// Width of a `│` with its padding.
fn sep_width(painter: &Painter) -> f32 {
    text_width(painter, "│") + 2.0 * LAYOUT_STATUS_PAD
}

/// Text in the status font, vertically centred in the row.
fn text(ui: &mut egui::Ui, s: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(s.to_owned(), fonts::status(), color);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

fn part(ui: &mut egui::Ui, p: &Part, paint: Paint) -> Option<egui::Response> {
    match p {
        Part::Usage(u) => usage_part(ui, u, paint),
        Part::Badge(kind) => {
            badge(ui, *kind);
        }
        Part::Text(s, c) => text(ui, s, c32(*c)),
        Part::Chip(s, c) => {
            let c = c32(*c);
            let galley = ui
                .painter()
                .layout_no_wrap(s.to_string(), fonts::status(), c);
            let (rect, resp) = ui.allocate_exact_size(galley.size(), Sense::click());
            ui.painter().galley(rect.min, galley, c);
            return Some(resp.on_hover_cursor(egui::CursorIcon::PointingHand));
        }
        Part::Icon(icon, c) => {
            let c = c32(*c);
            let galley = ui
                .painter()
                .layout_no_wrap(icon.to_string(), fonts::icon(ICON_W), c);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(ICON_W, galley.size().y), Sense::hover());
            ui.painter().galley(rect.min, galley, c);
        }
    }
    None
}

fn usage_part(ui: &mut egui::Ui, u: &ProviderUsage, paint: Paint) {
    let items = usage_items(u, paint.detail, paint.now);
    let width: f32 = items.iter().map(|i| item_width(ui.painter(), i)).sum();
    let height = fonts::status().size.max(LOGO_PT);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let mut x = rect.min.x;
    for item in &items {
        let w = item_width(&painter, item);
        let cell = Rect::from_min_size(pos2(x, rect.min.y), egui::vec2(w, height));
        match item {
            UItem::Logo(logo) => {
                let tex = logo_texture(ui.ctx(), *logo);
                let r = Rect::from_center_size(cell.center(), egui::vec2(LOGO_PT, LOGO_PT));
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.image(tex.id(), r, uv, Color32::WHITE);
            }
            UItem::Bar(pct) => {
                let r = Rect::from_center_size(cell.center(), egui::vec2(BAR_W, BAR_H));
                quota::draw_bar(&painter, r, Some(*pct));
            }
            UItem::Text(s, c) => {
                let c = c32(*c);
                let g = painter.layout_no_wrap(s.clone(), fonts::status(), c);
                painter.galley(pos2(x, cell.center().y - g.size().y / 2.0), g, c);
            }
            UItem::Gap(_) => {}
        }
        x += w;
    }
    resp.on_hover_text(usage_tooltip(u, paint.now));
}

fn sep(ui: &mut egui::Ui) {
    ui.add_space(LAYOUT_STATUS_PAD - BADGE_SPACING);
    text(ui, "│", c32(COLOR_G3));
    ui.add_space(LAYOUT_STATUS_PAD - BADGE_SPACING);
}

/// Draw the status line into `rect`; true when the diff fact was clicked, and the chip
/// menu's clicks.
pub fn status_line(ui: &mut egui::Ui, rect: Rect, m: &StatusModel) -> (bool, Vec<StatusAction>) {
    let mut actions = Vec::new();
    let mut diff_clicked = false;
    let now = SystemTime::now();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, t().bg);
    hline(&painter, rect.min.y + 0.5, rect.x_range(), t().rule);
    let inner = Rect::from_min_max(pos2(rect.min.x, rect.min.y + 1.0), rect.max);

    // The left part's must-haves: the session plate and the location.
    let session = BadgeKind::Session("[22nd]");
    let mut left_min = badge_width(&painter, &session) + LAYOUT_STATUS_PAD;
    let location = m
        .location
        .as_deref()
        .map(|loc| fit_text(&painter, loc, inner.width() * LOCATION_SHARE));
    if let Some(loc) = &location {
        left_min += text_width(&painter, loc) + LAYOUT_STATUS_PAD;
    }
    let available = (inner.width() - left_min - 2.0 * LAYOUT_STATUS_PAD).max(0.0);
    let mut segs = segments(m);
    for s in segs.iter_mut().filter(|s| s.priority == prio::NOTICE) {
        let fixed: f32 = s
            .parts
            .iter()
            .filter(|p| !matches!(p, Part::Text(..)))
            .map(|p| {
                part_width(
                    &painter,
                    p,
                    Paint {
                        detail: Detail::Full,
                        now,
                    },
                ) + BADGE_SPACING
            })
            .sum();
        let room = (available * NOTICE_SHARE - fixed).max(0.0);
        for p in &mut s.parts {
            if let Part::Text(t, _) = p {
                *t = fit_text(&painter, t, room).into();
            }
        }
    }
    let prios: Vec<u8> = segs.iter().map(|s| s.priority).collect();
    let starts: Vec<bool> = segs.iter().map(|s| s.sep_before).collect();
    // The usage groups give up detail (reset texts, then the weekly bar) before a group
    // would be dropped whole.
    let attempt = |detail| {
        let paint = Paint { detail, now };
        let widths: Vec<f32> = segs
            .iter()
            .map(|s| segment_width(&painter, s, paint))
            .collect();
        let keep = keep_by_priority(
            &widths,
            &prios,
            &starts,
            BADGE_SPACING,
            sep_width(&painter),
            available,
        );
        (paint, keep)
    };
    let usage_kept = |keep: &[bool]| prios.iter().zip(keep).all(|(p, k)| *p != prio::QUOTA || *k);
    // Even one bar per group may not fit: then the usual priority dropping decides.
    let detail = choose_usage_detail(|d| usage_kept(&attempt(d).1)).unwrap_or(Detail::FiveHOnly);
    let (paint, keep) = attempt(detail);

    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(inner.shrink2(egui::vec2(LAYOUT_STATUS_PAD, 0.0)))
            .layout(Layout::right_to_left(Align::Center))
            .id_salt("22nd-status-right"),
    );
    right.spacing_mut().item_spacing.x = BADGE_SPACING;
    let kept: Vec<&Segment> = segs
        .iter()
        .zip(&keep)
        .filter_map(|(s, k)| k.then_some(s))
        .collect();
    for (i, s) in kept.iter().enumerate().rev() {
        let drawn = right.scope(|right| {
            for p in s.parts.iter().rev() {
                if let (Some(resp), Some(n)) = (part(right, p, paint), &m.notify) {
                    chip_menu(&resp, n, &mut actions);
                }
            }
        });
        if s.priority == prio::DIFF {
            let r = right.interact(
                drawn.response.rect,
                right.scope_id().with("diff"),
                Sense::click(),
            );
            diff_clicked = r
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Show changes")
                .clicked();
        }
        if s.sep_before && i > 0 {
            sep(&mut right);
        }
    }
    let right_min = right.min_rect().min.x;

    let left_rect = Rect::from_min_max(
        inner.min,
        pos2(
            (right_min - LAYOUT_STATUS_PAD).max(inner.min.x),
            inner.max.y,
        ),
    );
    let mut left = ui.new_child(
        UiBuilder::new()
            .max_rect(left_rect)
            .layout(Layout::left_to_right(Align::Center))
            .id_salt("22nd-status-left"),
    );
    left.set_clip_rect(left_rect.intersect(ui.clip_rect()));
    left.spacing_mut().item_spacing.x = LAYOUT_STATUS_PAD;
    badge(&mut left, session);
    if let Some(loc) = &location {
        text(&mut left, loc, t().fg);
    }
    if !m.tabs.is_empty() {
        let list = m.tabs.join("  ");
        if text_width(&painter, &list) <= left.available_width() {
            text(&mut left, &list, t().dim);
        }
    }
    (diff_clicked, actions)
}

/// The chip's menu: one checkbox per setting, opened by a click.
fn chip_menu(resp: &egui::Response, n: &NotifyChip, actions: &mut Vec<StatusAction>) {
    egui::Popup::menu(resp).show(|ui| {
        let items = [
            (
                "Keep awake while agents run",
                n.keep_awake,
                StatusAction::KeepAwake,
            ),
            (
                "Notifications",
                n.notifications,
                StatusAction::Notifications,
            ),
            ("Claude", n.claude, StatusAction::Claude),
            ("Codex", n.codex, StatusAction::Codex),
        ];
        for (label, on, action) in items {
            let mut v = on;
            if ui.checkbox(&mut v, label).changed() {
                actions.push(action);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_ui::badge::AgentState;

    fn mockup() -> StatusModel {
        StatusModel {
            location: Some("api-server:feat/rate-limit".into()),
            tabs: vec!["1:claude*".into(), "2:cargo".into(), "3:zsh".into()],
            focus: Focus::default(),
            running: 3,
            waiting: 3,
            done: 6,
            ptys: 14,
            clock: clock_text(9, 44),
            notices: Vec::new(),
            quota: Vec::new(),
            show_quota: true,
            notify: None,
        }
    }

    fn focused() -> Focus {
        Focus {
            agent: Some("claude"),
            state: Some(AgentState::Run),
            account: Some(Some("work".into())),
            account_ref: None,
            branch: Some("feat/rate-limit".into()),
            diff: Some(diff_text(48, 0, 3)),
            sync: None,
            pid: Some(48213),
            uptime: Some(uptime(1000, 1761)),
        }
    }

    fn render(m: &StatusModel, width: f32, ppp: f32) -> egui::FullOutput {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::install_style(&ctx);
        ctx.set_pixels_per_point(ppp);
        let mut last = None;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    egui::vec2(width, 600.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let r = Rect::from_min_size(pos2(0.0, 576.0), egui::vec2(width, 24.0));
                status_line(ui, r, m);
            });
            out.textures_delta.clear();
            last = Some(out);
        }
        last.unwrap()
    }

    fn texts(out: &egui::FullOutput) -> Vec<(String, Rect)> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect()
    }

    /// Text shapes of a render with the colour of their first section.
    fn text_colors(out: &egui::FullOutput) -> Vec<(String, Color32)> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.text().to_owned(),
                    t.galley
                        .job
                        .sections
                        .first()
                        .map_or(t.fallback_color, |sec| sec.format.color),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn status_labels_use_dim() {
        // Status line: the `pid` label and the tab list are labels, so `dim`, never `faint`.
        let mut m = mockup();
        m.focus = focused();
        let cols = text_colors(&render(&m, 1400.0, 1.0));
        let of = |s: &str| {
            cols.iter()
                .find(|(t, _)| t.contains(s))
                .unwrap_or_else(|| panic!("no text containing {s:?}: {cols:?}"))
                .1
        };
        assert_eq!(of("pid"), t().dim);
        assert_eq!(of("1:claude*"), t().dim);
    }

    #[test]
    fn long_notice_and_location_keep_state_visible() {
        let mut m = mockup();
        m.location = Some(format!("api-server:feat/{}", "very-long-branch-".repeat(4)));
        m.focus = focused();
        m.notices = vec![Notice::Lost("x".repeat(60))];
        let out = render(&m, 800.0, 1.0);
        let t = texts(&out);
        assert!(t.iter().all(|(_, r)| r.min.x >= -0.5 && r.max.x <= 800.5));
        assert!(t.iter().any(|(s, _)| s == "DAEMON LOST"), "{t:?}");
        assert!(t.iter().any(|(s, _)| s == "RUN"), "{t:?}");
        let loc = t
            .iter()
            .find(|(s, _)| s.starts_with("api-server:"))
            .unwrap();
        assert!(loc.0.ends_with('…'));
        assert!(loc.1.width() <= 800.0 * LOCATION_SHARE + 0.5);
        for (s, r) in &t {
            if !s.starts_with("api-server:") && !s.contains("[22nd]") {
                assert!(r.min.x >= loc.1.max.x || r.max.x <= loc.1.min.x, "{s}");
            }
        }
    }

    #[test]
    fn status_line_passes_audit_and_never_overlaps() {
        let mut m = mockup();
        m.focus = focused();
        m.notices = vec![Notice::Reconnecting, Notice::Warning("x".into())];
        for (width, ppp) in [(1440.0, 1.0), (1440.0, 2.0), (800.0, 1.5), (500.0, 1.0)] {
            let out = render(&m, width, ppp);
            twenty2nd_ui::audit::assert_portfolio_shapes(&out.shapes);
            let t = texts(&out);
            assert!(t.iter().any(|(s, _)| s == "09:44"), "{width}");
            assert!(t.iter().all(|(_, r)| r.max.x <= width + 0.5), "{width}");
            let loc = t
                .iter()
                .find(|(s, _)| s.starts_with("api-server:"))
                .unwrap()
                .1;
            assert!(t
                .iter()
                .filter(|(s, _)| !s.starts_with("api-server:") && !s.contains("[22nd]"))
                .all(|(_, r)| r.min.x >= loc.max.x || r.max.x <= loc.min.x));
        }
        let wide = texts(&render(&m, 1440.0, 1.0));
        assert!(wide.iter().any(|(s, _)| s == "48213"));
        let narrow = texts(&render(&m, 800.0, 1.0));
        assert!(!narrow.iter().any(|(s, _)| s == "48213"));
    }
}

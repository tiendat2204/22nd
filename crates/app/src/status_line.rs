//! tmux-style status line (`context-a` footer): the `[22nd]` session plate, the selected
//! worktree as a branch badge and the tab list on the left; agent counts, notices, terminal
//! count and the clock on the right.

use std::borrow::Cow;

use eframe::egui::{self, pos2, Align, Color32, Layout, Rect, Sense, UiBuilder};
use twenty2nd_ui::badge::{badge, AgentState, BadgeKind};
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::hline;
use twenty2nd_ui::tokens::{BADGE_SPACING, COLOR_G3, LAYOUT_STATUS_PAD};

use crate::theme::{BG, DIM, FAINT, HAIRLINE, YELLOW};

/// Something the status line must say beside the counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The daemon connection is being re-established (or its epoch is not known yet).
    Reconnecting,
    /// Gave up on the daemon; the reason.
    Lost(String),
    /// A degraded state or the last error worth showing (yellow).
    Warning(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatusModel {
    /// `repo:branch` of the selected worktree.
    pub location: Option<String>,
    pub tabs: Vec<String>,
    pub running: usize,
    pub waiting: usize,
    pub idle: usize,
    pub ptys: usize,
    pub clock: String,
    pub notices: Vec<Notice>,
}

/// One item of the right-hand part, left to right.
#[derive(Debug, Clone, PartialEq)]
pub enum Part<'a> {
    Badge(BadgeKind<'a>),
    /// `│` in g3.
    Sep,
    Text(Cow<'a, str>, Color32),
    Icon(Icon, Color32),
}

/// Longest notice text shown (characters); the rest is cut with `…`.
const NOTICE_MAX: usize = 60;

/// The right-hand part: RUN/WAIT/IDLE count badges, each notice, `pty N`, the clock.
pub fn right_parts(m: &StatusModel) -> Vec<Part<'_>> {
    let count = |s, n: usize| Part::Badge(BadgeKind::AgentCount(s, n as u32));
    let mut out = vec![
        count(AgentState::Run, m.running),
        count(AgentState::Wait, m.waiting),
        count(AgentState::Idle, m.idle),
    ];
    for notice in &m.notices {
        out.push(Part::Sep);
        match notice {
            Notice::Reconnecting => out.push(Part::Badge(BadgeKind::Reconnecting)),
            Notice::Lost(why) => {
                out.push(Part::Badge(BadgeKind::Error("daemon lost")));
                out.push(Part::Text(
                    crate::draw::ellipsize(why, NOTICE_MAX).into(),
                    DIM,
                ));
            }
            Notice::Warning(text) => {
                out.push(Part::Icon(Icon::TriangleAlert, YELLOW));
                out.push(Part::Text(
                    crate::draw::ellipsize(text, NOTICE_MAX).into(),
                    YELLOW,
                ));
            }
        }
    }
    out.push(Part::Sep);
    out.push(Part::Text(format!("pty {}", m.ptys).into(), DIM));
    out.push(Part::Sep);
    out.push(Part::Text(Cow::Borrowed(&m.clock), DIM));
    out
}

/// `HH:MM`, zero-padded.
pub fn clock_text(hour: u32, minute: u32) -> String {
    format!("{hour:02}:{minute:02}")
}

/// Local wall-clock `(hour, minute, second)`.
pub fn local_time() -> (u32, u32, u32) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    local::hms(now)
}

mod local {
    //! `localtime_r` from the system C library (always linked on macOS); std has no time zones.
    use std::os::raw::{c_char, c_int, c_long};

    #[repr(C)]
    struct Tm {
        tm_sec: c_int,
        tm_min: c_int,
        tm_hour: c_int,
        tm_mday: c_int,
        tm_mon: c_int,
        tm_year: c_int,
        tm_wday: c_int,
        tm_yday: c_int,
        tm_isdst: c_int,
        tm_gmtoff: c_long,
        tm_zone: *mut c_char,
    }

    extern "C" {
        fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm;
    }

    pub fn hms(unix: i64) -> (u32, u32, u32) {
        let mut tm = Tm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 0,
            tm_mon: 0,
            tm_year: 0,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            tm_gmtoff: 0,
            tm_zone: std::ptr::null_mut(),
        };
        // SAFETY: both pointers are valid for the call; `Tm` matches Darwin's `struct tm`.
        let ok = unsafe { !localtime_r(&unix, &mut tm).is_null() };
        if !ok {
            let s = unix.rem_euclid(86_400) as u32;
            return (s / 3600, s / 60 % 60, s % 60);
        }
        (tm.tm_hour as u32, tm.tm_min as u32, tm.tm_sec as u32)
    }
}

/// Text in the status font, vertically centred in the row.
fn text(ui: &mut egui::Ui, s: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(s.to_owned(), fonts::status(), color);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

fn part(ui: &mut egui::Ui, p: &Part) {
    match p {
        Part::Badge(kind) => {
            badge(ui, *kind);
        }
        Part::Sep => {
            ui.add_space(LAYOUT_STATUS_PAD - BADGE_SPACING);
            text(ui, "│", COLOR_G3);
            ui.add_space(LAYOUT_STATUS_PAD - BADGE_SPACING);
        }
        Part::Text(s, c) => text(ui, s, *c),
        Part::Icon(icon, c) => {
            let galley = ui
                .painter()
                .layout_no_wrap(icon.to_string(), fonts::icon(13.0), *c);
            let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
            ui.painter().galley(rect.min, galley, *c);
        }
    }
}

/// Draw the status line into `rect`.
pub fn status_line(ui: &mut egui::Ui, rect: Rect, m: &StatusModel) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, BG);
    hline(&painter, rect.min.y + 0.5, rect.x_range(), HAIRLINE);
    let inner = Rect::from_min_max(pos2(rect.min.x, rect.min.y + 1.0), rect.max);

    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(inner.shrink2(egui::vec2(LAYOUT_STATUS_PAD, 0.0)))
            .layout(Layout::right_to_left(Align::Center))
            .id_salt("22nd-status-right"),
    );
    right.spacing_mut().item_spacing.x = BADGE_SPACING;
    for p in right_parts(m).iter().rev() {
        part(&mut right, p);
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
    badge(&mut left, BadgeKind::Session("[22nd]"));
    if let Some(loc) = &m.location {
        badge(&mut left, BadgeKind::Branch(loc));
    }
    if !m.tabs.is_empty() {
        text(&mut left, &m.tabs.join("  "), FAINT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(parts: &[Part]) -> String {
        parts
            .iter()
            .map(|p| match p {
                Part::Badge(k) => format!("[{}]", twenty2nd_ui::badge::badge_text(k)),
                Part::Sep => "│".to_owned(),
                Part::Text(s, _) => s.to_string(),
                Part::Icon(..) => "!".to_owned(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn mockup() -> StatusModel {
        StatusModel {
            location: Some("api-server:feat/rate-limit".into()),
            tabs: vec!["1:claude*".into(), "2:cargo".into(), "3:zsh".into()],
            running: 3,
            waiting: 3,
            idle: 6,
            ptys: 14,
            clock: clock_text(9, 44),
            notices: Vec::new(),
        }
    }

    #[test]
    fn status_right_text_mockup() {
        let m = mockup();
        let parts = right_parts(&m);
        assert_eq!(flat(&parts), "[3] [3] [6] │ pty 14 │ 09:44");
        assert_eq!(
            parts[..3],
            [
                Part::Badge(BadgeKind::AgentCount(AgentState::Run, 3)),
                Part::Badge(BadgeKind::AgentCount(AgentState::Wait, 3)),
                Part::Badge(BadgeKind::AgentCount(AgentState::Idle, 6)),
            ]
        );
    }

    #[test]
    fn notices_sit_between_counts_and_pty() {
        let mut m = mockup();
        m.notices = vec![
            Notice::Reconnecting,
            Notice::Lost("socket closed".into()),
            Notice::Warning("daemon unavailable".into()),
        ];
        assert_eq!(
            flat(&right_parts(&m)),
            "[3] [3] [6] │ [reconnecting…] │ [DAEMON LOST] socket closed │ ! daemon unavailable \
             │ pty 14 │ 09:44"
        );
    }

    #[test]
    fn clock_text_pads() {
        assert_eq!(clock_text(9, 4), "09:04");
        assert_eq!(clock_text(23, 59), "23:59");
        let (h, m, s) = local_time();
        assert!(h < 24 && m < 60 && s < 61);
    }

    #[test]
    fn status_line_passes_audit() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::install_style(&ctx);
        let mut m = mockup();
        m.notices = vec![Notice::Reconnecting, Notice::Warning("x".into())];
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let r = Rect::from_min_size(pos2(0.0, 500.0), egui::vec2(1280.0, 24.0));
                status_line(ui, r, &m);
            });
            out.textures_delta.clear();
            twenty2nd_ui::audit::assert_portfolio_shapes(&out.shapes);
        }
    }
}

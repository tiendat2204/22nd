//! The tmux-style status line at the window's foot (egui's `status_line.rs`), over core's
//! model (`models::status`): left, the `[22nd]` plate, the selected worktree and the tab list;
//! right, one usage group per provider, the focused pane's facts, the RUN / WAIT / DONE counts,
//! notices, `pty N` and the clock. When the window is narrow, [`plan`] drops segments lowest
//! priority first ([`keep_by_priority`] over [`GpuiMeasure`]); usage groups first give up their
//! reset texts, then their weekly bar; the tab list goes before any of them.
//!
//! The notify chip opens [`crate::popover::chip_menu`]; its open state lives with the chip
//! (`Window::use_keyed_state`), so the status line stays a function of the model.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use gpui::{
    canvas, div, img, px, AnyElement, App, Bounds, Div, FocusHandle, Global,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderImage, RenderOnce,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};
use twenty2nd_accounts::Tool;
use twenty2nd_core::accounts::quota::{level_color, BAR_RADIUS};
use twenty2nd_core::models::measure::{fit_width, Measure, TextStyle};
use twenty2nd_core::models::status::{
    choose_usage_detail, keep_by_priority, prio, segments, usage_items, usage_tooltip, Detail,
    Part, Segment, StatusAction, StatusModel, UItem, BAR_H, BAR_W, ICON_W, LOCATION_SHARE, LOGO_PT,
    NOTICE_SHARE,
};
use twenty2nd_design::logos::{self, Logo};
use twenty2nd_design::status::BadgeKind;
use twenty2nd_design::theme::Theme;
use twenty2nd_design::tokens::{BADGE_SPACING, LAYOUT_STATUS_HEIGHT, LAYOUT_STATUS_PAD};

use crate::badge::{badge, badge_width};
use crate::color::hsla;
use crate::kit::button::Tip;
use crate::kit::icon;
use crate::kit::measure::{font_for, GpuiMeasure};

/// What the status line sends its owner.
pub type OnAction = Rc<dyn Fn(StatusAction, &mut Window, &mut App)>;
type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

/// The session plate on the left.
pub const SESSION: BadgeKind<'static> = BadgeKind::Session("[22nd]");
/// The separator glyph whose width a group separator takes (drawn as a hairline).
const SEP_GLYPH: &str = "│";
/// The separator hairline's height.
const SEP_H: f32 = 12.0;

/// What fits at one width: the segments (notice texts already cut), which are kept, at which
/// usage detail, and the left part's texts.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan<'a> {
    pub segments: Vec<Segment<'a>>,
    pub keep: Vec<bool>,
    /// Each segment's width at [`Plan::detail`].
    pub widths: Vec<f32>,
    pub detail: Detail,
    /// `repo:branch`, cut to [`LOCATION_SHARE`] of the width.
    pub location: Option<String>,
    /// The tab list, when it fits left of the kept segments.
    pub tabs: Option<String>,
    /// A group separator's width (the `│` and its padding).
    pub sep: f32,
}

impl Plan<'_> {
    /// The kept segments, left to right, with their widths.
    pub fn kept(&self) -> impl Iterator<Item = (&Segment<'_>, f32)> {
        self.segments
            .iter()
            .zip(&self.widths)
            .zip(&self.keep)
            .filter_map(|((s, w), k)| k.then_some((s, *w)))
    }

    /// The kept segment with `priority`, if any.
    pub fn has(&self, priority: u8) -> bool {
        self.kept().any(|(s, _)| s.priority == priority)
    }
}

fn text_width(m: &dyn Measure, s: &str) -> f32 {
    m.width(s, TextStyle::Status)
}

fn item_width(m: &dyn Measure, i: &UItem) -> f32 {
    match i {
        UItem::Logo(_) => LOGO_PT,
        UItem::Bar(_) => BAR_W,
        UItem::Text(s, _) => text_width(m, s),
        UItem::Gap(w) => *w,
    }
}

fn part_width(m: &dyn Measure, theme: &Theme, p: &Part, detail: Detail, now: SystemTime) -> f32 {
    match p {
        Part::Usage(u) => usage_items(u, detail, now)
            .iter()
            .map(|i| item_width(m, i))
            .sum(),
        Part::Badge(kind) => badge_width(m, theme, kind),
        Part::Text(s, _) | Part::Chip(s, _) => text_width(m, s),
        Part::Icon(..) => ICON_W,
    }
}

fn segment_width(
    m: &dyn Measure,
    theme: &Theme,
    s: &Segment,
    detail: Detail,
    now: SystemTime,
) -> f32 {
    let n = s.parts.len() as f32;
    s.parts
        .iter()
        .map(|p| part_width(m, theme, p, detail, now))
        .sum::<f32>()
        + BADGE_SPACING * (n - 1.0).max(0.0)
}

/// Lay `m` out in `width` points (egui's `status_line` before it paints).
pub fn plan<'a>(
    m: &'a StatusModel,
    measure: &dyn Measure,
    theme: &Theme,
    width: f32,
    now: SystemTime,
) -> Plan<'a> {
    let pad = LAYOUT_STATUS_PAD;
    let session_w = badge_width(measure, theme, &SESSION);
    let location = m
        .location
        .as_deref()
        .map(|loc| fit_width(measure, loc, TextStyle::Status, width * LOCATION_SHARE));
    let mut left_min = session_w + pad;
    if let Some(loc) = &location {
        left_min += text_width(measure, loc) + pad;
    }
    let available = (width - left_min - 2.0 * pad).max(0.0);
    let mut segs = segments(m);
    for s in segs.iter_mut().filter(|s| s.priority == prio::NOTICE) {
        let fixed: f32 = s
            .parts
            .iter()
            .filter(|p| !matches!(p, Part::Text(..)))
            .map(|p| part_width(measure, theme, p, Detail::Full, now) + BADGE_SPACING)
            .sum();
        let room = (available * NOTICE_SHARE - fixed).max(0.0);
        for p in &mut s.parts {
            if let Part::Text(t, _) = p {
                *t = fit_width(measure, t, TextStyle::Status, room).into();
            }
        }
    }
    let prios: Vec<u8> = segs.iter().map(|s| s.priority).collect();
    let starts: Vec<bool> = segs.iter().map(|s| s.sep_before).collect();
    let sep = text_width(measure, SEP_GLYPH) + 2.0 * pad;
    let attempt = |detail| {
        let widths: Vec<f32> = segs
            .iter()
            .map(|s| segment_width(measure, theme, s, detail, now))
            .collect();
        let keep = keep_by_priority(&widths, &prios, &starts, BADGE_SPACING, sep, available);
        (widths, keep)
    };
    let usage_kept = |keep: &[bool]| prios.iter().zip(keep).all(|(p, k)| *p != prio::QUOTA || *k);
    let detail = choose_usage_detail(|d| usage_kept(&attempt(d).1)).unwrap_or(Detail::FiveHOnly);
    let (widths, keep) = attempt(detail);

    // The tab list shows only whole, left of the kept segments.
    let mut right_w = 0.0;
    let mut any = false;
    for (i, (w, k)) in widths.iter().zip(&keep).enumerate() {
        if !k {
            continue;
        }
        if any {
            right_w += if starts[i] { sep } else { BADGE_SPACING };
        }
        right_w += w;
        any = true;
    }
    let left_room = width - pad - right_w - pad;
    let used = left_min;
    let tabs = (!m.tabs.is_empty())
        .then(|| m.tabs.join("  "))
        .filter(|list| text_width(measure, list) <= left_room - used);
    Plan {
        segments: segs,
        keep,
        widths,
        detail,
        location,
        tabs,
        sep,
    }
}

/// The status line for `model`; build it with [`status_line`].
#[derive(IntoElement)]
pub struct StatusLine {
    model: StatusModel,
    theme: Theme,
    on_action: OnAction,
    on_diff: Option<OnClick>,
    width: Option<f32>,
    now: Option<SystemTime>,
}

/// The status line for `model` in `theme`; chip menu clicks go to `on_action`. It spans the
/// window's width unless [`StatusLine::width`] says otherwise.
pub fn status_line(model: &StatusModel, theme: &Theme, on_action: OnAction) -> StatusLine {
    StatusLine {
        model: model.clone(),
        theme: theme.clone(),
        on_action,
        on_diff: None,
        width: None,
        now: None,
    }
}

impl StatusLine {
    /// A click on the diff fact (`+48 −0 · 3 files`) calls `f` ("Show changes").
    pub fn on_diff(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_diff = Some(Rc::new(f));
        self
    }

    /// Lay out for `width` points instead of the window's width.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The time reset texts count from (default: now).
    pub fn now(mut self, now: SystemTime) -> Self {
        self.now = Some(now);
        self
    }
}

/// The debug selector of a segment, by what it shows.
fn selector(s: &Segment) -> &'static str {
    match s.priority {
        prio::NOTICE => "status-notice",
        prio::CLOCK => "status-clock",
        prio::COUNTS => "status-counts",
        prio::STATE => "status-state",
        prio::AGENT => "status-agent",
        prio::PTY => "status-pty",
        prio::BRANCH => "status-branch",
        prio::DIFF => "status-diff",
        prio::QUOTA => match s.parts.first() {
            Some(Part::Usage(u)) if u.tool == Tool::Codex => "status-quota-codex",
            _ => "status-quota-claude",
        },
        prio::NOTIFY => "status-chip",
        prio::ACCOUNT => "status-account",
        prio::UPTIME => "status-uptime",
        prio::SYNC => "status-sync",
        prio::PID => "status-pid",
        _ => "status-segment",
    }
}

impl RenderOnce for StatusLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = &self.theme;
        let width = self
            .width
            .unwrap_or_else(|| f32::from(window.viewport_size().width));
        let now = self.now.unwrap_or_else(SystemTime::now);
        let plan = plan(&self.model, &GpuiMeasure(window), theme, width, now);
        let (font, size) = font_for(TextStyle::Status);
        let session_w = badge_width(&GpuiMeasure(window), theme, &SESSION);

        let mut right = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(BADGE_SPACING))
            .mr(px(LAYOUT_STATUS_PAD));
        let mut first = true;
        for (s, w) in plan.kept() {
            if s.sep_before && !first {
                right = right.child(separator(theme, plan.sep - 2.0 * BADGE_SPACING));
            }
            first = false;
            let mut seg = div()
                .id(selector(s))
                .debug_selector(|| selector(s).to_owned())
                .flex_none()
                .flex()
                .items_center()
                .gap(px(BADGE_SPACING))
                .w(px(w));
            for p in &s.parts {
                seg = seg.child(self.part(p, plan.detail, now, window, cx));
            }
            if s.priority == prio::DIFF {
                if let Some(f) = &self.on_diff {
                    let f = f.clone();
                    seg = seg
                        .cursor_pointer()
                        .tooltip(|_, cx| tip("Show changes", cx))
                        .on_click(move |_, window, cx| f(window, cx));
                }
            }
            right = right.child(seg);
        }

        let mut left = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(LAYOUT_STATUS_PAD))
            .child(badge(&SESSION, theme, session_w));
        if let Some(loc) = plan.location.clone() {
            left = left.child(
                div()
                    .debug_selector(|| "status-location".into())
                    .flex_none()
                    .text_color(hsla(theme.fg))
                    .child(loc),
            );
        }
        if let Some(tabs) = plan.tabs.clone() {
            left = left.child(
                div()
                    .debug_selector(|| "status-tabs".into())
                    .flex_none()
                    .text_color(hsla(theme.dim))
                    .child(tabs),
            );
        }
        div()
            .debug_selector(|| "status-line".into())
            .w(px(width))
            .h(px(LAYOUT_STATUS_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .bg(hsla(theme.bg))
            .border_t_1()
            .border_color(hsla(theme.rule))
            .font_family(font.family)
            .text_size(px(size))
            .whitespace_nowrap()
            .child(left)
            .child(right)
    }
}

impl StatusLine {
    fn part(
        &self,
        p: &Part,
        detail: Detail,
        now: SystemTime,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let theme = &self.theme;
        match p {
            Part::Badge(kind) => {
                let w = badge_width(&GpuiMeasure(window), theme, kind);
                badge(kind, theme, w).into_any_element()
            }
            Part::Text(s, c) => div()
                .flex_none()
                .text_color(hsla(*c))
                .child(SharedString::from(s.to_string()))
                .into_any_element(),
            Part::Icon(glyph, c) => icon(*glyph, ICON_W, hsla(*c)).into_any_element(),
            Part::Chip(label, c) => self.chip(label, *c, window, cx),
            Part::Usage(u) => {
                let items = usage_items(u, detail, now);
                let tooltip: SharedString = usage_tooltip(u, now).into();
                let id = match u.tool {
                    Tool::Codex => "status-usage-codex",
                    _ => "status-usage-claude",
                };
                let mut row = div()
                    .id(id)
                    .flex_none()
                    .flex()
                    .items_center()
                    .tooltip(move |_, cx| tip(tooltip.clone(), cx));
                for item in items {
                    row = row.child(match item {
                        UItem::Logo(l) => logo(l, LOGO_PT, theme, window, cx).into_any_element(),
                        UItem::Bar(pct) => bar(BAR_W, BAR_H, Some(pct), theme).into_any_element(),
                        UItem::Text(s, c) => div()
                            .flex_none()
                            .text_color(hsla(c))
                            .child(s)
                            .into_any_element(),
                        UItem::Gap(w) => div().flex_none().w(px(w)).into_any_element(),
                    });
                }
                row.into_any_element()
            }
        }
    }

    /// The notify chip and, while open, its menu above it.
    fn chip(
        &self,
        label: &str,
        color: twenty2nd_design::Rgba,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let state = window.use_keyed_state("status-chip-menu", cx, |_, cx| ChipMenuState {
            open: false,
            anchor: Rc::new(Cell::new(Bounds::default())),
            focus: cx.focus_handle(),
            restore: None,
        });
        let (open, anchor_cell, focus) = {
            let s = state.read(cx);
            (s.open, s.anchor.clone(), s.focus.clone())
        };
        let toggle = state.clone();
        let mut chip = div()
            .id("status-chip-button")
            .debug_selector(|| "status-chip-button".into())
            .relative()
            .flex_none()
            .cursor_pointer()
            .text_color(hsla(color))
            .child(SharedString::from(label.to_owned()))
            .child({
                let cell = anchor_cell.clone();
                canvas(move |bounds, _, _| cell.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full()
            })
            .on_click(move |_, window, cx| {
                toggle.update(cx, |s, cx| {
                    if s.open {
                        s.close(window, cx);
                    } else {
                        s.open = true;
                        s.restore = window.focused(cx);
                        window.focus(&s.focus, cx);
                    }
                    cx.notify();
                });
            });
        if open {
            let chip_state = self.model.notify.unwrap_or_default();
            let dismiss = state.clone();
            chip = chip.child(
                crate::popover::chip_menu::chip_menu(
                    &chip_state,
                    anchor_cell.get(),
                    &focus,
                    self.on_action.clone(),
                )
                .on_dismiss(move |window, cx| {
                    dismiss.update(cx, |s, cx| {
                        s.close(window, cx);
                        cx.notify();
                    });
                }),
            );
        }
        chip.into_any_element()
    }
}

/// The chip menu's open state, kept with the chip across frames.
pub struct ChipMenuState {
    pub open: bool,
    /// The chip's bounds in the last frame (the menu's anchor).
    anchor: Rc<Cell<Bounds<Pixels>>>,
    focus: FocusHandle,
    /// Where the keyboard focus was before the menu took it.
    restore: Option<FocusHandle>,
}

impl ChipMenuState {
    fn close(&mut self, window: &mut Window, cx: &mut App) {
        self.open = false;
        if let Some(prev) = self.restore.take() {
            window.focus(&prev, cx);
        }
    }
}

fn tip(text: impl Into<SharedString>, cx: &mut App) -> gpui::AnyView {
    use gpui::AppContext as _;
    let text = text.into();
    cx.new(|_| Tip(text)).into()
}

/// A group separator `width` wide: a `rule` hairline (a glyph in egui; a hairline keeps the
/// colour out of the text contrast pairs).
fn separator(theme: &Theme, width: f32) -> Div {
    div()
        .flex_none()
        .w(px(width.max(1.0)))
        .h(px(SEP_H))
        .flex()
        .justify_center()
        .child(div().w(px(1.)).h_full().bg(hsla(theme.rule)))
}

/// A usage bar `w` × `h`: a `surface` track and the level colour's fill, at least a dot wide
/// so a low percent still shows; `None` is an empty (grey) track.
pub fn bar(w: f32, h: f32, pct: Option<u8>, theme: &Theme) -> Div {
    let radius = px(f32::from(BAR_RADIUS));
    let track = div()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded(radius)
        .bg(hsla(theme.surface));
    match pct {
        Some(p) if p > 0 => {
            let fill = (w * f32::from(p.min(100)) / 100.0).max(h);
            track.child(
                div()
                    .w(px(fill))
                    .h_full()
                    .rounded(radius)
                    .bg(hsla(level_color(p))),
            )
        }
        _ => track,
    }
}

/// The rasterised logos, one image per (logo, pixel size, dark): never decoded twice.
#[derive(Default)]
struct LogoImages(HashMap<(Logo, u32, bool), Arc<RenderImage>>);

impl Global for LogoImages {}

/// `logo` at `pt` points, from the build-time raster nearest to its pixel size.
pub fn logo(l: Logo, pt: f32, theme: &Theme, window: &Window, cx: &mut App) -> impl IntoElement {
    let px_size = logos::snap((pt * window.scale_factor()).ceil() as u32);
    let key = (l, px_size, theme.dark);
    let image = cx
        .default_global::<LogoImages>()
        .0
        .entry(key)
        .or_insert_with(|| logo_image(l, px_size, theme.dark))
        .clone();
    img(image).flex_none().size(px(pt))
}

fn logo_image(l: Logo, px_size: u32, dark: bool) -> Arc<RenderImage> {
    // gpui images are BGRA.
    let mut bytes = logos::raster(l, px_size, dark).to_vec();
    for p in bytes.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(px_size, px_size, bytes).expect("square raster");
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_core::accounts::quota::{Bar, ProviderUsage};
    use twenty2nd_core::models::status::{clock_text, diff_text, uptime, Focus};
    use twenty2nd_design::status::AgentState;
    use twenty2nd_design::theme::dark;

    /// Every letter is 7 pt wide.
    struct Fixed;
    impl Measure for Fixed {
        fn width(&self, text: &str, _: TextStyle) -> f32 {
            7.0 * text.chars().count() as f32
        }
    }

    fn model() -> StatusModel {
        StatusModel {
            location: Some("api-server:feat/rate-limit".into()),
            tabs: vec!["1:claude*".into(), "2:cargo".into()],
            focus: Focus {
                agent: Some("claude"),
                state: Some(AgentState::Run),
                account: Some(Some("work".into())),
                account_ref: None,
                branch: Some("feat/rate-limit".into()),
                diff: Some(diff_text(48, 0, 3)),
                sync: None,
                pid: Some(48213),
                uptime: Some(uptime(1000, 1761)),
            },
            running: 3,
            waiting: 1,
            done: 2,
            ptys: 14,
            clock: clock_text(9, 44),
            notices: Vec::new(),
            quota: Vec::new(),
            show_quota: true,
            notify: None,
        }
    }

    #[test]
    fn wide_keeps_everything_and_the_tabs() {
        let m = model();
        let p = plan(&m, &Fixed, dark(), 2400.0, SystemTime::now());
        assert!(p.keep.iter().all(|k| *k));
        assert_eq!(p.tabs.as_deref(), Some("1:claude*  2:cargo"));
        assert_eq!(p.detail, Detail::Full);
    }

    #[test]
    fn plan_drops_in_priority_order() {
        let m = model();
        let order: Vec<u8> = (0..60)
            .rev()
            .map(|i| {
                plan(
                    &m,
                    &Fixed,
                    dark(),
                    400.0 + 30.0 * i as f32,
                    SystemTime::now(),
                )
            })
            .flat_map(|p| {
                p.segments
                    .iter()
                    .zip(&p.keep)
                    .filter(|(_, k)| !**k)
                    .map(|(s, _)| s.priority)
                    .collect::<Vec<_>>()
            })
            .collect();
        // The first dropped is the pid, and the clock is never dropped before the counts.
        assert_eq!(order.first(), Some(&prio::PID));
        let p = plan(&m, &Fixed, dark(), 400.0, SystemTime::now());
        assert!(p.has(prio::CLOCK));
        assert!(!p.has(prio::PID));
    }

    #[test]
    fn usage_gives_up_reset_texts_before_the_group() {
        let mut m = model();
        let bar = |pct| {
            Some(Bar {
                label: "5h".into(),
                pct: Some(pct),
                resets_at: Some(SystemTime::now() + std::time::Duration::from_secs(9000)),
            })
        };
        m.quota = vec![ProviderUsage {
            tool: Tool::Codex,
            five_h: bar(40),
            week: bar(10),
            all: Vec::new(),
        }];
        let wide = plan(&m, &Fixed, dark(), 2400.0, SystemTime::now());
        assert_eq!(wide.detail, Detail::Full);
        let details: Vec<Detail> = (0..80)
            .map(|i| {
                plan(
                    &m,
                    &Fixed,
                    dark(),
                    2400.0 - 25.0 * i as f32,
                    SystemTime::now(),
                )
                .detail
            })
            .collect();
        assert!(details.contains(&Detail::NoReset), "{details:?}");
    }
}

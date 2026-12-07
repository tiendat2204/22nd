//! CHANGES (⌘⇧C, the eye, a Δ): the changed files of a worktree and a read-only unified diff of
//! the selected one, drawn over the main column while the sessions keep running behind it. The
//! state is core's [`DiffState`]: every git call runs on its worker, never on the UI thread.
//! In the shell the worker wakes the pump, which calls [`DiffView::poll`]; standalone the view
//! wakes itself. A poll redraws only when what the view shows changed, so a settled view asks
//! for no frame.
//!
//! Rows are virtualised (`uniform_list`): a 20 000-line diff costs what a short one does. The
//! file list sits left (at most 340 pt, 45 % of a narrow column), the diff right with the old
//! and new line numbers in their own gutters.
//!
//! Keys (`Changes` context): ↑ / ↓ pick a file, `j` / `k` scroll the diff `SCROLL_ROWS` rows,
//! `r` reloads, Esc (and ← BACK) closes ([`DiffEvent::Close`]).
//!
//! Colour carries meaning only (decision 11, controller ruling in G8's fix round): added and
//! deleted lines (their mark and tint), `+N` in `running` and `−N` in `error` (zero counts and
//! `bin` faint), the A / D plate letters (`running` / `error`; M, R fg, ? dim) on the neutral
//! plate fill, and the truncation warning.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    actions, div, point, px, relative, uniform_list, AnyElement, App, Context, Div, EventEmitter,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyBinding,
    ListHorizontalSizingBehavior, MouseButton, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, Window,
};
use twenty2nd_core::jobs::Jobs;
use twenty2nd_core::models::diff::{split_path, DiffDoc, DiffSource, DiffState, Doc, Files, Row};
use twenty2nd_design::fonts::{chrome_size, ui_text_size};
use twenty2nd_design::theme::{lift_contrast, t, Theme};
use twenty2nd_design::tokens::{
    FONT_BODY_SIZE, FONT_SIDE_SIZE, FONT_STATUS_SIZE, FONT_TERM_LINE, FONT_TERM_SIZE,
    FONT_TITLE_SIZE, LAYOUT_PANE_PAD_X, LAYOUT_SIDE_ROW_HEIGHT, LAYOUT_TITLE_HEIGHT,
};
use twenty2nd_design::Rgba;
use twenty2nd_git::diff::{ChangedFile, FileStatus, LineKind};

use crate::color::hsla;
use crate::fonts::{DOTO, MONO};
use crate::palette::Palette;

actions!(
    changes,
    [PrevFile, NextFile, ScrollDown, ScrollUp, Reload, Close]
);

/// The view's key context.
pub const CONTEXT: &str = "Changes";
/// The file list's width (narrower on a narrow column).
pub const LIST_W: f32 = 340.0;
/// A diff row.
pub const ROW_H: f32 = FONT_TERM_LINE;
/// A file row, and the strip over the diff.
pub const FILE_ROW_H: f32 = LAYOUT_SIDE_ROW_HEIGHT;
/// A status plate's side.
const PLATE: f32 = 16.0;
/// Plex Mono's advance is 0.6 em.
const ADVANCE: f32 = 0.6;
/// The tint of an added / deleted row (the line colour at this alpha over `bg`).
const TINT: f32 = 0.14;

pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", PrevFile, c),
        KeyBinding::new("down", NextFile, c),
        KeyBinding::new("j", ScrollDown, c),
        KeyBinding::new("k", ScrollUp, c),
        KeyBinding::new("r", Reload, c),
        KeyBinding::new("escape", Close, c),
    ]);
}

/// What the view asks of its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffEvent {
    /// Esc or ← BACK.
    Close,
}

/// What the view shows, as of a poll: when it changes, the view draws again.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    files: (u8, usize),
    selected: usize,
    doc: (u8, Option<String>),
    generation: u64,
}

impl Seen {
    fn of(s: &DiffState) -> Seen {
        let files = match s.files() {
            Files::Loading(_) => (0, 0),
            Files::Ready(v) => (1, v.len()),
            Files::Failed(_) => (2, 0),
        };
        let doc = match s.doc() {
            Doc::None => 0,
            Doc::Loading { .. } => 1,
            Doc::Ready { .. } => 2,
            Doc::Failed { .. } => 3,
        };
        Seen {
            files,
            selected: s.selected(),
            doc: (doc, s.doc().path().map(str::to_owned)),
            generation: s.generation(),
        }
    }
}

/// The texts the last frame showed (tests read these, never pixels).
#[derive(Debug, Clone, Default)]
pub struct Shown {
    /// The header: ← BACK, CHANGES, the worktree label, the summary.
    pub head: Vec<String>,
    /// A centred message (loading, no changes, binary, …).
    pub message: Option<String>,
    /// The strip over the diff (the selected file).
    pub strip: Vec<String>,
    /// The file rows laid out, by index.
    pub files: BTreeMap<usize, Vec<String>>,
    /// The diff rows laid out, by index (the notice row too).
    pub rows: BTreeMap<usize, Vec<String>>,
}

impl Shown {
    /// Every text, in drawing order.
    pub fn texts(&self) -> Vec<String> {
        let mut out = self.head.clone();
        out.extend(self.message.clone());
        out.extend(self.strip.iter().cloned());
        out.extend(self.files.values().flatten().cloned());
        out.extend(self.rows.values().flatten().cloned());
        out
    }
}

/// The CHANGES view over a [`DiffState`].
pub struct DiffView {
    state: DiffState,
    focus: FocusHandle,
    list: UniformListScrollHandle,
    diff: UniformListScrollHandle,
    seen: Option<Seen>,
    shown: Shown,
    /// The longest row of the shown diff (it sets the horizontal extent): (generation, path,
    /// index).
    longest: Option<(u64, String, usize)>,
    renders: u64,
    closes: u64,
}

impl EventEmitter<DiffEvent> for DiffView {}

impl Focusable for DiffView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DiffView {
    /// The view of `state` (its worker wakes whoever owns the jobs; that owner polls).
    pub fn new(mut state: DiffState, cx: &mut Context<Self>) -> DiffView {
        state.set_metrics(FILE_ROW_H, ROW_H);
        DiffView {
            state,
            focus: cx.focus_handle(),
            list: UniformListScrollHandle::new(),
            diff: UniformListScrollHandle::new(),
            seen: None,
            shown: Shown::default(),
            longest: None,
            renders: 0,
            closes: 0,
        }
    }

    /// A view with its own worker that wakes the view (standalone, tests).
    pub fn standalone(
        wt: PathBuf,
        label: String,
        source: Arc<dyn DiffSource>,
        cx: &mut Context<Self>,
    ) -> DiffView {
        let jobs = Jobs::new(crate::waker::waker_for(cx, |v: &mut DiffView, cx| {
            v.poll(cx)
        }));
        DiffView::new(DiffState::with_source(jobs, wt, label, source), cx)
    }

    pub fn state(&self) -> &DiffState {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut DiffState {
        &mut self.state
    }

    /// What the last frame showed.
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// The view's keyboard focus (its keys work while it holds it).
    pub fn focus(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub fn render_count(&self) -> u64 {
        self.renders
    }

    /// Close requests so far.
    pub fn closes(&self) -> u64 {
        self.closes
    }

    /// Take what the jobs finished (and start the selected file's diff); draw again only when
    /// that changed what shows.
    pub fn poll(&mut self, cx: &mut Context<Self>) {
        self.state.poll();
        if self.mark_seen() {
            cx.notify();
        }
    }

    /// True when what shows changed since last marked.
    fn mark_seen(&mut self) -> bool {
        let now = Seen::of(&self.state);
        let changed = self.seen.as_ref() != Some(&now);
        self.seen = Some(now);
        changed
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.closes += 1;
        cx.emit(DiffEvent::Close);
    }

    /// The list's visible height (the core keeps the selection inside it).
    fn list_height(&self) -> f32 {
        let h = f32::from(self.list.0.borrow().base_handle.bounds().size.height);
        if h > 0.0 {
            h
        } else {
            FILE_ROW_H * 10.0
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        self.state.step(by, self.list_height());
        self.state.poll();
        self.mark_seen();
        cx.notify();
    }

    fn scroll(&mut self, dir: f32, cx: &mut Context<Self>) {
        let at = -f32::from(self.diff.0.borrow().base_handle.offset().y);
        self.state.report_scroll(at.max(0.0));
        self.state.scroll_rows(dir);
        cx.notify();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.state.refresh();
        self.state.poll();
        self.mark_seen();
        cx.notify();
    }

    fn header(&mut self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (mut ins, mut del) = (0u32, 0u32);
        for f in self.state.list() {
            ins += f.insertions;
            del += f.deletions;
        }
        let n = self.state.list().len();
        let summary = match self.state.files() {
            Files::Ready(_) => vec![
                (
                    format!("{n} {}", if n == 1 { "file" } else { "files" }),
                    theme.dim,
                ),
                (format!("+{ins}"), count_color(true, ins, theme)),
                (format!("−{del}"), count_color(false, del, theme)),
            ],
            _ => Vec::new(),
        };
        let label = self.state.label().to_owned();
        self.shown.head = vec!["← BACK".into(), "CHANGES".into(), label.clone()];
        self.shown
            .head
            .extend(summary.iter().map(|(text, _)| text.clone()));
        let status = px(chrome_size(FONT_STATUS_SIZE, ui_text_size()));
        let hover = hsla(theme.fg);
        div()
            .flex_none()
            .h(px(LAYOUT_TITLE_HEIGHT))
            .pl(px(self.state.leading() + LAYOUT_PANE_PAD_X - 8.0))
            .pr(px(LAYOUT_PANE_PAD_X))
            .border_b_1()
            .border_color(hsla(theme.rule))
            .flex()
            .items_center()
            .gap(px(14.))
            .child(
                div()
                    .id("changes-back")
                    .debug_selector(|| "changes-back".to_owned())
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .text_size(status)
                    .text_color(hsla(theme.dim))
                    .cursor_pointer()
                    .hover(move |s| s.text_color(hover))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
                    .child("← BACK"),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(DOTO)
                    .font_weight(gpui::FontWeight::BLACK)
                    .text_size(px(FONT_TITLE_SIZE))
                    .text_color(hsla(theme.fg))
                    .child("CHANGES"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start()
                    .flex()
                    .justify_end()
                    .text_size(status)
                    .text_color(hsla(theme.faint))
                    .child(SharedString::from(label)),
            )
            .when(!summary.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .flex()
                        .gap(px(8.))
                        .text_size(status)
                        .children(summary.into_iter().map(|(text, color)| {
                            div()
                                .text_color(hsla(color))
                                .child(SharedString::from(text))
                        })),
                )
            })
            .into_any_element()
    }

    fn centered(&mut self, text: String, theme: &Theme) -> AnyElement {
        self.shown.message = Some(text.clone());
        div()
            .flex_1()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(chrome_size(FONT_BODY_SIZE, ui_text_size())))
            .text_color(hsla(theme.faint))
            .child(SharedString::from(text))
            .into_any_element()
    }

    fn file_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(o) = self.state.take_list_scroll_request() {
            // Only the vertical offset moves: a horizontal scroll stays.
            let base = self.list.0.borrow().base_handle.clone();
            base.set_offset(point(base.offset().x, px(-o)));
        }
        let at = -f32::from(self.list.0.borrow().base_handle.offset().y);
        self.state.report_list_scroll(at.max(0.0));
        let n = self.state.list().len();
        uniform_list(
            ("changes-files", self.state.generation()),
            n,
            cx.processor(|this: &mut DiffView, range: Range<usize>, _, cx| {
                this.file_rows(range, cx)
            }),
        )
        .track_scroll(&self.list)
        .size_full()
        .into_any_element()
    }

    fn file_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = t();
        let selected = self.state.selected();
        let mut out = Vec::new();
        for i in range {
            let Some(file) = self.state.list().get(i).cloned() else {
                continue;
            };
            let (row, texts) = file_row(&file, i == selected, theme);
            self.shown.files.insert(i, texts);
            let name = format!("changes-file-{i}");
            out.push(
                row.id(SharedString::from(name.clone()))
                    .debug_selector(move || name)
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.state.select(i);
                        this.state.poll();
                        this.mark_seen();
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        out
    }

    fn diff_pane(&mut self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let current = self.state.current().cloned();
        let mut strip = div()
            .flex_none()
            .h(px(FILE_ROW_H))
            .border_b_1()
            .border_color(hsla(theme.rule));
        if let Some(file) = &current {
            let (row, texts) = file_strip(file, theme);
            self.shown.strip = texts;
            strip = strip.child(row);
        }
        // A diff of another file (the selection just moved) is never shown as this one's.
        let stale = self.state.doc().path() != current.as_ref().map(|f| f.path.as_str());
        let paints_rows =
            !stale && matches!(self.state.doc(), Doc::Ready { doc, .. } if !doc.binary);
        let area = if stale {
            self.centered("Loading diff…".into(), theme)
        } else {
            match self.state.doc() {
                Doc::None | Doc::Loading { .. } => self.centered("Loading diff…".into(), theme),
                Doc::Failed { message, .. } => {
                    let text = format!("Could not read the diff: {message}");
                    self.centered(text, theme)
                }
                Doc::Ready { doc, .. } if doc.binary => {
                    self.centered("Binary file: no preview".into(), theme)
                }
                Doc::Ready { .. } => self.rows_list(paints_rows, cx),
            }
        };
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(strip)
            .child(div().flex_1().min_h_0().relative().child(area))
            .into_any_element()
    }

    fn rows_list(&mut self, paints: bool, cx: &mut Context<Self>) -> AnyElement {
        // The request is consumed only by a frame that paints rows.
        let base = self.diff.0.borrow().base_handle.clone();
        if paints {
            if let Some(o) = self.state.take_scroll_request() {
                base.set_offset(point(base.offset().x, px(-o)));
            }
        }
        self.state
            .report_scroll((-f32::from(base.offset().y)).max(0.0));
        let Doc::Ready { doc, path } = self.state.doc() else {
            return div().into_any_element();
        };
        let key = (self.state.generation(), path.clone());
        let longest = match &self.longest {
            Some((g, p, i)) if (g, p) == (&key.0, &key.1) => *i,
            _ => {
                let i = longest_row(doc);
                self.longest = Some((key.0, key.1.clone(), i));
                i
            }
        };
        let total = rows_total(doc);
        uniform_list(
            SharedString::from(format!("changes-diff-{}-{}", key.0, key.1)),
            total,
            cx.processor(|this: &mut DiffView, range: Range<usize>, _, _| this.diff_rows(range)),
        )
        .with_width_from_item(Some(longest))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&self.diff)
        .absolute()
        .size_full()
        .into_any_element()
    }

    fn diff_rows(&mut self, range: Range<usize>) -> Vec<AnyElement> {
        let theme = t();
        let Doc::Ready { doc, .. } = self.state.doc() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut shown = Vec::new();
        for i in range {
            let (el, texts) = diff_row(doc, i, theme);
            shown.push((i, texts));
            out.push(el);
        }
        self.shown.rows.extend(shown);
        out
    }
}

impl Render for DiffView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        self.state.poll();
        self.mark_seen();
        self.shown = Shown::default();
        let theme = t();
        let head = self.header(theme, cx);
        let body: AnyElement = match self.state.files() {
            Files::Loading(_) => self.centered("Loading…".into(), theme),
            Files::Failed(e) => {
                let text = format!("Could not read changes: {e}");
                self.centered(text, theme)
            }
            Files::Ready(list) if list.is_empty() => {
                self.shown.message = Some("No changes".into());
                div()
                    .flex_1()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .px(px(12.))
                            .py(px(6.))
                            .bg(hsla(theme.bg))
                            .text_size(px(chrome_size(FONT_BODY_SIZE, ui_text_size())))
                            .text_color(hsla(theme.dim))
                            .child("No changes"),
                    )
                    .into_any_element()
            }
            Files::Ready(_) => {
                let list = self.file_list(cx);
                let pane = self.diff_pane(theme, cx);
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(
                        div()
                            .flex_none()
                            .w(relative(0.45))
                            .max_w(px(LIST_W))
                            .h_full()
                            .border_r_1()
                            .border_color(hsla(theme.rule))
                            .relative()
                            .child(list),
                    )
                    .child(pane)
                    .into_any_element()
            }
        };
        div()
            .id("changes")
            .debug_selector(|| "changes".to_owned())
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &PrevFile, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &NextFile, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &ScrollDown, _, cx| this.scroll(1.0, cx)))
            .on_action(cx.listener(|this, _: &ScrollUp, _, cx| this.scroll(-1.0, cx)))
            .on_action(cx.listener(|this, _: &Reload, _, cx| this.reload(cx)))
            .on_action(cx.listener(|this, _: &Close, _, cx| this.close(cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(hsla(theme.bg))
            .text_color(hsla(theme.fg))
            .font_family(MONO)
            .child(head)
            .child(body)
    }
}

/// The index of the longest row (its width is the horizontal extent).
fn longest_row(doc: &DiffDoc) -> usize {
    doc.rows
        .iter()
        .enumerate()
        .max_by_key(|(_, r)| match r {
            Row::Hunk(h) => h.chars().count(),
            Row::Line { text, .. } => text.chars().count(),
        })
        .map_or(0, |(i, _)| i)
}

/// Rows plus the notice row (truncated, or no textual change).
fn rows_total(doc: &DiffDoc) -> usize {
    doc.rows.len() + usize::from(doc.truncated) + usize::from(doc.rows.is_empty())
}

/// The status plate's letter (its colour is neutral: the letter says it).
pub fn status_letter(status: &FileStatus) -> &'static str {
    match status {
        FileStatus::Added => "A",
        FileStatus::Modified => "M",
        FileStatus::Deleted => "D",
        FileStatus::Renamed { .. } => "R",
        FileStatus::Untracked => "?",
    }
}

/// `+N −N` (or `bin`).
pub fn counts_text(file: &ChangedFile) -> Vec<String> {
    if file.binary {
        vec!["bin".into()]
    } else {
        vec![
            format!("+{}", file.insertions),
            format!("−{}", file.deletions),
        ]
    }
}

/// The directory and name of `path` fitted in `room` characters: the name stays whole, the
/// directory loses its start (`…/b/`).
pub fn fit_path(path: &str, room: usize) -> (String, String) {
    let (dir, name) = split_path(path);
    let total = dir.chars().count() + name.chars().count();
    let dir = if total > room {
        let keep = room.saturating_sub(name.chars().count() + 1);
        let tail: String = dir
            .chars()
            .skip(dir.chars().count().saturating_sub(keep))
            .collect();
        if keep == 0 {
            String::new()
        } else {
            format!("…{tail}")
        }
    } else {
        dir.to_owned()
    };
    (dir, name.to_owned())
}

/// A count's colour: `+N` running, `−N` error, a zero faint.
pub fn count_color(added: bool, n: u32, theme: &Theme) -> Rgba {
    match (n, added) {
        (0, _) => theme.faint,
        (_, true) => theme.running,
        (_, false) => theme.error,
    }
}

/// A status letter's colour (the plate fill stays neutral): added running, deleted error.
pub fn letter_color(status: &FileStatus, theme: &Theme) -> Rgba {
    match status {
        FileStatus::Added => theme.running,
        FileStatus::Deleted => theme.error,
        FileStatus::Untracked => theme.dim,
        FileStatus::Modified | FileStatus::Renamed { .. } => theme.fg,
    }
}

/// The fills a row can show under its plate: the selection, or `bg` and its hover.
pub fn row_fills(selected: bool, theme: &Theme) -> Vec<Rgba> {
    if selected {
        vec![theme.selection]
    } else {
        vec![theme.bg, theme.surface]
    }
}

/// A status letter on its plate over each of `unders` (the row's fills): lifted to 4.5:1
/// where the meaning colour alone falls short (red on the selection or the hover, in Dark).
pub fn plate_letter(status: &FileStatus, unders: &[Rgba], theme: &Theme) -> Rgba {
    let plate = Palette::of(theme).plate;
    unders.iter().fold(letter_color(status, theme), |c, u| {
        lift_contrast(c, over(plate, *u), 4.5)
    })
}

fn plate(status: &FileStatus, under: &[Rgba], theme: &Theme) -> Div {
    let fill = Palette::of(theme).plate;
    div()
        .flex_none()
        .size(px(PLATE))
        .rounded(px(3.))
        .bg(hsla(fill))
        .flex()
        .items_center()
        .justify_center()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_size(px(11.))
        .text_color(hsla(plate_letter(status, under, theme)))
        .child(status_letter(status))
}

/// The path (dim directory, fg name) and the counts of `file`, laid out in a row.
fn path_and_counts(
    file: &ChangedFile,
    lead: Option<String>,
    under: &[Rgba],
    theme: &Theme,
) -> (Div, Vec<String>) {
    let side = chrome_size(FONT_SIDE_SIZE, ui_text_size());
    // Long paths keep their name: the directory gives way (as egui's fit by cells).
    let (dir, name) = fit_path(&file.path, 60);
    let mut texts = vec![status_letter(&file.status).to_owned()];
    let mut path = div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .flex()
        .text_size(px(side));
    if let Some(from) = lead {
        texts.push(from.clone());
        path = path.child(
            div()
                .pr(px(8.))
                .text_color(hsla(theme.faint))
                .child(SharedString::from(from)),
        );
    }
    if !dir.is_empty() {
        texts.push(dir.clone());
    }
    texts.push(name.clone());
    path = path
        .child(
            div()
                .flex_shrink(1.0)
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis_start()
                .text_color(hsla(theme.dim))
                .child(SharedString::from(dir)),
        )
        .child(
            div()
                .flex_none()
                .text_color(hsla(theme.fg))
                .child(SharedString::from(name)),
        );
    let counts = counts_text(file);
    texts.extend(counts.iter().cloned());
    let mut c = div()
        .flex_none()
        .flex()
        .gap(px(8.))
        .text_size(px(chrome_size(FONT_STATUS_SIZE, ui_text_size())));
    for (i, s) in counts.into_iter().enumerate() {
        let color = if file.binary {
            theme.faint
        } else if i == 0 {
            count_color(true, file.insertions, theme)
        } else {
            count_color(false, file.deletions, theme)
        };
        c = c.child(div().text_color(hsla(color)).child(SharedString::from(s)));
    }
    let row = div()
        .size_full()
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(plate(&file.status, under, theme))
        .child(path)
        .child(c);
    (row, texts)
}

fn file_row(file: &ChangedFile, selected: bool, theme: &Theme) -> (Div, Vec<String>) {
    let under = row_fills(selected, theme);
    let (inner, texts) = path_and_counts(file, None, &under, theme);
    let hover = hsla(theme.surface);
    // The selection bar is its own 2 pt child: the bottom hairline stays `rule2`.
    let row = div()
        .h(px(FILE_ROW_H))
        .w_full()
        .relative()
        .border_b_1()
        .border_color(hsla(theme.rule2))
        .when(selected, |d| {
            d.bg(hsla(theme.selection)).child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .w(px(2.))
                    .h_full()
                    .bg(hsla(theme.fg)),
            )
        })
        .when(!selected, move |d| d.hover(move |s| s.bg(hover)))
        .child(inner);
    (row, texts)
}

fn file_strip(file: &ChangedFile, theme: &Theme) -> (Div, Vec<String>) {
    let lead = match &file.status {
        FileStatus::Renamed { from } => Some(format!("{from} →")),
        _ => None,
    };
    path_and_counts(file, lead, &[theme.bg], theme)
}

/// `top` (premultiplied) over the opaque `base`.
pub fn over(top: Rgba, base: Rgba) -> Rgba {
    let a = top.a() as f32 / 255.0;
    let mix = |t: u8, b: u8| (t as f32 + b as f32 * (1.0 - a)).round().min(255.0) as u8;
    Rgba::from_rgb(
        mix(top.r(), base.r()),
        mix(top.g(), base.g()),
        mix(top.b(), base.b()),
    )
}

/// An added / deleted row's fill, and its mark's colour (decision 11: this is meaning).
pub fn line_colors(kind: LineKind, theme: &Theme) -> (Option<Rgba>, Rgba, Rgba) {
    match kind {
        LineKind::Context => (None, theme.dim, theme.dim),
        LineKind::Add => (
            Some(over(theme.running.gamma_multiply(TINT), theme.bg)),
            theme.running,
            theme.fg,
        ),
        LineKind::Del => (
            Some(over(theme.error.gamma_multiply(TINT), theme.bg)),
            theme.error,
            theme.fg,
        ),
    }
}

/// Row `i` of `doc`: a hunk header, a line with its numbers, or the notice.
fn diff_row(doc: &DiffDoc, i: usize, theme: &Theme) -> (AnyElement, Vec<String>) {
    let cell = FONT_TERM_SIZE * ADVANCE;
    let old_w = doc.old_digits as f32 * cell + 12.0;
    let new_w = doc.new_digits as f32 * cell + 12.0;
    let text_x = old_w + new_w + cell * 3.0;
    let base = div()
        .h(px(ROW_H))
        .min_w_full()
        .flex()
        .items_center()
        .whitespace_nowrap()
        .font_family(MONO)
        .text_size(px(FONT_TERM_SIZE))
        .line_height(px(ROW_H));
    let Some(row) = doc.rows.get(i) else {
        let text = if doc.rows.is_empty() {
            "no textual changes (mode or empty file)"
        } else {
            "diff truncated: the rest is not shown"
        };
        let el = base
            .pl(px(cell))
            .text_color(hsla(theme.waiting))
            .child(text)
            .into_any_element();
        return (el, vec![text.to_owned()]);
    };
    match row {
        Row::Hunk(h) => {
            let el = base
                .bg(hsla(theme.hatch_base))
                .pl(px(text_x - cell))
                .pr(px(24.))
                .text_color(hsla(theme.faint))
                .child(SharedString::from(h.clone()))
                .into_any_element();
            (el, vec![h.clone()])
        }
        Row::Line {
            kind,
            old,
            new,
            text,
        } => {
            let (fill, mark_color, text_color) = line_colors(*kind, theme);
            let num = |n: &Option<u32>, w: f32| {
                div()
                    .flex_none()
                    .w(px(w))
                    .pr(px(6.))
                    .text_right()
                    .text_color(hsla(theme.faint))
                    .child(n.map(|n| n.to_string()).unwrap_or_default())
            };
            let mark = match kind {
                LineKind::Context => " ",
                LineKind::Add => "+",
                LineKind::Del => "-",
            };
            let mut texts = Vec::new();
            texts.extend(old.map(|n| n.to_string()));
            texts.extend(new.map(|n| n.to_string()));
            texts.push(text.clone());
            let el = base
                .when_some(fill, |d, f| d.bg(hsla(f)))
                .pr(px(24.))
                .child(num(old, old_w))
                .child(num(new, new_w))
                .child(
                    div()
                        .flex_none()
                        .w(px(cell * 3.0))
                        .pl(px(cell * 0.5))
                        .text_color(hsla(mark_color))
                        .child(mark),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(hsla(text_color))
                        .child(SharedString::from(text.clone())),
                )
                .into_any_element();
            (el, texts)
        }
    }
}

/// The view's text/background pairs for `palette::contrast_pairs`.
pub fn contrast_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    let palette = Palette::of(theme);
    let plate = over(palette.plate, theme.bg);
    let plate_sel = over(palette.plate, theme.selection);
    let plate_hover = over(palette.plate, theme.surface);
    let (add, _, _) = line_colors(LineKind::Add, theme);
    let (del, _, _) = line_colors(LineKind::Del, theme);
    let (add, del) = (add.unwrap_or(theme.bg), del.unwrap_or(theme.bg));
    vec![
        ("changes title", theme.fg, theme.bg),
        ("changes back", theme.dim, theme.bg),
        ("changes label", theme.faint, theme.bg),
        ("changes summary", theme.dim, theme.bg),
        ("changes message", theme.faint, theme.bg),
        ("changes no changes", theme.dim, theme.bg),
        ("changes status letter", theme.fg, plate),
        (
            "changes status letter selected",
            theme.fg,
            over(palette.plate, theme.selection),
        ),
        ("changes file dir", theme.dim, theme.bg),
        ("changes file name", theme.fg, theme.bg),
        ("changes file dir selected", theme.dim, theme.selection),
        ("changes file name selected", theme.fg, theme.selection),
        ("changes file dir hovered", theme.dim, theme.surface),
        ("changes summary added", theme.running, theme.bg),
        ("changes summary deleted", theme.error, theme.bg),
        ("changes count zero", theme.faint, theme.bg),
        ("changes count zero selected", theme.faint, theme.selection),
        ("changes count zero hovered", theme.faint, theme.surface),
        ("changes count added", theme.running, theme.bg),
        ("changes count deleted", theme.error, theme.bg),
        (
            "changes count added selected",
            theme.running,
            theme.selection,
        ),
        (
            "changes count deleted selected",
            theme.error,
            theme.selection,
        ),
        ("changes count added hovered", theme.running, theme.surface),
        ("changes count deleted hovered", theme.error, theme.surface),
        (
            "changes letter added",
            plate_letter(&FileStatus::Added, &row_fills(false, theme), theme),
            plate,
        ),
        (
            "changes letter deleted",
            plate_letter(&FileStatus::Deleted, &row_fills(false, theme), theme),
            plate,
        ),
        ("changes letter untracked", theme.dim, plate),
        (
            "changes letter added selected",
            plate_letter(&FileStatus::Added, &[theme.selection], theme),
            plate_sel,
        ),
        (
            "changes letter deleted selected",
            plate_letter(&FileStatus::Deleted, &[theme.selection], theme),
            plate_sel,
        ),
        ("changes letter untracked selected", theme.dim, plate_sel),
        (
            "changes letter added hovered",
            plate_letter(&FileStatus::Added, &row_fills(false, theme), theme),
            plate_hover,
        ),
        (
            "changes letter deleted hovered",
            plate_letter(&FileStatus::Deleted, &row_fills(false, theme), theme),
            plate_hover,
        ),
        ("changes renamed from", theme.faint, theme.bg),
        ("changes hunk", theme.faint, theme.hatch_base),
        ("changes context line", theme.dim, theme.bg),
        ("changes line number", theme.faint, theme.bg),
        ("changes added line", theme.fg, add),
        ("changes added mark", theme.running, add),
        ("changes added number", theme.faint, add),
        ("changes deleted line", theme.fg, del),
        ("changes deleted mark", theme.error, del),
        ("changes deleted number", theme.faint, del),
        ("changes notice", theme.waiting, theme.bg),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_paths_keep_their_name() {
        assert_eq!(fit_path("src/a/b.rs", 40), ("src/a/".into(), "b.rs".into()));
        assert_eq!(fit_path("src/abc/b.rs", 8), ("…bc/".into(), "b.rs".into()));
        assert_eq!(fit_path("src/abc/b.rs", 4), ("".into(), "b.rs".into()));
    }

    #[test]
    fn statuses_have_their_letters_and_counts_are_text() {
        assert_eq!(status_letter(&FileStatus::Untracked), "?");
        let f = ChangedFile {
            path: "a".into(),
            status: FileStatus::Modified,
            insertions: 2,
            deletions: 1,
            binary: false,
        };
        assert_eq!(counts_text(&f), ["+2", "−1"]);
        assert_eq!(
            counts_text(&ChangedFile { binary: true, ..f }),
            ["bin".to_owned()]
        );
    }
}

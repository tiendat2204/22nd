//! CHANGES: the changed files of a worktree and a read-only unified diff of the selected one.
//!
//! The view replaces the main column (tab bar and panes) while open; sessions keep running
//! behind it. Every git call runs on the view's own [`Jobs`] worker, never on the UI thread,
//! and the worker, the file list and the diff rows are dropped when the view is. Rows are
//! virtualised (`show_rows`), so a 20 000-line diff costs the same per frame as a short one,
//! and nothing repaints continuously: a finished job wakes the UI once.
//!
//! Keys: Esc closes, ↑/↓ pick a file, j/k scroll the diff, r reloads.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, Key, Layout, Rect, Sense, UiBuilder};
use twenty2nd_git::diff::{changed_files, file_diff, ChangedFile, FileDiff, FileStatus, LineKind};
use twenty2nd_ui::fonts;
use twenty2nd_ui::paint::{hatch_clipped, hline, vline};
use twenty2nd_ui::tokens::{
    FONT_TERM_LINE, LAYOUT_PANE_PAD_X, LAYOUT_SIDE_ROW_HEIGHT, LAYOUT_TITLE_HEIGHT,
};
use twenty2nd_ui::widgets::text_button;

use crate::jobs::{JobHandle, JobPoll, Jobs};
use crate::theme::t;

/// Width of the file list (shrinks on a narrow window).
const LIST_W: f32 = 340.0;
/// Height of a diff row.
const ROW_H: f32 = FONT_TERM_LINE;
/// Height of a file row and of the strip over the diff.
const FILE_ROW_H: f32 = LAYOUT_SIDE_ROW_HEIGHT;
/// Side of a status plate.
const PLATE: f32 = 16.0;
/// Longer lines are cut for display (a minified bundle must not make a megabyte galley).
const MAX_LINE_CHARS: usize = 1000;
/// Rows scrolled by one `j` / `k`.
const SCROLL_ROWS: f32 = 3.0;

/// Where changes come from. The real one is git; tests plug in their own.
pub trait DiffSource: Send + Sync {
    fn files(&self, wt: &Path) -> Result<Vec<ChangedFile>, String>;
    fn diff(&self, wt: &Path, file: &ChangedFile) -> Result<DiffDoc, String>;
}

/// Changes read with git (`twenty2nd_git::diff`).
pub struct GitSource;

impl DiffSource for GitSource {
    fn files(&self, wt: &Path) -> Result<Vec<ChangedFile>, String> {
        changed_files(wt).map_err(|e| e.to_string())
    }

    /// The staged hunks followed by the unstaged ones: the backend reports a file once,
    /// whichever side it changed on, and a file can have both.
    fn diff(&self, wt: &Path, file: &ChangedFile) -> Result<DiffDoc, String> {
        let mut staged = file_diff(wt, &file.path, true).map_err(|e| e.to_string())?;
        let unstaged = file_diff(wt, &file.path, false).map_err(|e| e.to_string())?;
        staged.hunks.extend(unstaged.hunks);
        staged.binary |= unstaged.binary;
        staged.truncated |= unstaged.truncated;
        Ok(DiffDoc::from_diff(staged))
    }
}

/// One display row of a diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// `@@ -1,4 +1,5 @@`
    Hunk(String),
    Line {
        kind: LineKind,
        old: Option<u32>,
        new: Option<u32>,
        text: String,
    },
}

/// A diff flattened to rows with their numbers (built on the worker thread).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffDoc {
    pub rows: Vec<Row>,
    pub binary: bool,
    pub truncated: bool,
    /// Digits of the largest old / new line number, for the gutters.
    pub old_digits: usize,
    pub new_digits: usize,
    /// Characters of the longest row, for the horizontal extent.
    pub max_cols: usize,
}

fn digits(n: u32) -> usize {
    n.max(1).to_string().len()
}

/// `text` with tabs expanded and a very long line cut.
fn display_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(MAX_LINE_CHARS + 8));
    for (n, c) in text.chars().enumerate() {
        if n >= MAX_LINE_CHARS {
            out.push('…');
            break;
        }
        match c {
            '\t' => out.push_str("    "),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

impl DiffDoc {
    pub fn from_diff(diff: FileDiff) -> DiffDoc {
        let mut doc = DiffDoc {
            binary: diff.binary,
            truncated: diff.truncated,
            ..DiffDoc::default()
        };
        let (mut max_old, mut max_new) = (0u32, 0u32);
        for hunk in diff.hunks {
            let old_n = hunk
                .lines
                .iter()
                .filter(|l| l.kind != LineKind::Add)
                .count();
            let new_n = hunk
                .lines
                .iter()
                .filter(|l| l.kind != LineKind::Del)
                .count();
            doc.rows.push(Row::Hunk(format!(
                "@@ -{},{old_n} +{},{new_n} @@",
                hunk.old_start, hunk.new_start
            )));
            let (mut old, mut new) = (hunk.old_start, hunk.new_start);
            for line in hunk.lines {
                let (o, n) = match line.kind {
                    LineKind::Context => {
                        let r = (Some(old), Some(new));
                        old += 1;
                        new += 1;
                        r
                    }
                    LineKind::Add => {
                        new += 1;
                        (None, Some(new - 1))
                    }
                    LineKind::Del => {
                        old += 1;
                        (Some(old - 1), None)
                    }
                };
                max_old = max_old.max(o.unwrap_or(0));
                max_new = max_new.max(n.unwrap_or(0));
                let text = display_text(&line.text);
                doc.max_cols = doc.max_cols.max(text.chars().count());
                doc.rows.push(Row::Line {
                    kind: line.kind,
                    old: o,
                    new: n,
                    text,
                });
            }
        }
        doc.old_digits = digits(max_old);
        doc.new_digits = digits(max_new);
        doc
    }
}

type FilesJob = JobHandle<Result<Vec<ChangedFile>, String>>;
type DocJob = JobHandle<Result<DiffDoc, String>>;

enum Files {
    Loading(FilesJob),
    Ready(Vec<ChangedFile>),
    Failed(String),
}

enum Doc {
    /// No file is selected.
    None,
    Loading {
        path: String,
        job: DocJob,
    },
    Ready {
        path: String,
        doc: DiffDoc,
    },
    Failed {
        path: String,
        message: String,
    },
}

impl Doc {
    fn path(&self) -> Option<&str> {
        match self {
            Doc::None => None,
            Doc::Loading { path, .. } | Doc::Ready { path, .. } | Doc::Failed { path, .. } => {
                Some(path)
            }
        }
    }
}

/// What a frame of the view asks of its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Close,
}

pub struct DiffView {
    wt: PathBuf,
    label: String,
    source: Arc<dyn DiffSource>,
    jobs: Jobs,
    files: Files,
    selected: usize,
    /// The file to select again when the list reloads.
    keep: Option<String>,
    doc: Doc,
    list_offset: f32,
    diff_offset: f32,
    /// Offset to apply to the list / diff on the next frame (keyboard moves).
    set_list_offset: Option<f32>,
    set_diff_offset: Option<f32>,
    /// Id of the newest diff request; older queued requests skip their git call.
    ticket: Arc<AtomicU64>,
    /// Bumped on every reload so scroll states of old diffs are not reused.
    generation: u64,
    /// False once the view is dropped: its queued jobs, on a worker the next view shares,
    /// skip their git calls.
    alive: Arc<std::sync::atomic::AtomicBool>,
    /// Width kept free at the header's left for the caller (the Windows sidebar toggle).
    leading: f32,
}

impl Drop for DiffView {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
    }
}

impl DiffView {
    /// The changes of `wt` (shown as `label`), read with git on `jobs`, a worker the view owns.
    pub fn open(jobs: Jobs, wt: PathBuf, label: String) -> DiffView {
        DiffView::with_source(jobs, wt, label, Arc::new(GitSource))
    }

    pub fn with_source(
        jobs: Jobs,
        wt: PathBuf,
        label: String,
        source: Arc<dyn DiffSource>,
    ) -> DiffView {
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let files = Files::Loading(spawn_files(&jobs, &source, &wt, &alive));
        DiffView {
            wt,
            label,
            source,
            jobs,
            files,
            selected: 0,
            keep: None,
            doc: Doc::None,
            list_offset: 0.0,
            diff_offset: 0.0,
            set_list_offset: None,
            set_diff_offset: None,
            ticket: Arc::new(AtomicU64::new(0)),
            generation: 0,
            alive,
            leading: 0.0,
        }
    }

    /// Keep `w` free at the header's left end: the caller draws there (nothing is painted
    /// over it but the header's background and bottom rule).
    pub fn set_leading(&mut self, w: f32) {
        self.leading = w.max(0.0);
    }

    #[cfg(test)]
    pub fn is_ready_for_test(&self) -> bool {
        matches!(self.doc, Doc::Ready { .. })
    }

    pub fn worktree(&self) -> &Path {
        &self.wt
    }

    /// Reload the list and the open diff.
    pub fn refresh(&mut self) {
        self.keep = self.current().map(|f| f.path.clone());
        self.files = Files::Loading(spawn_files(&self.jobs, &self.source, &self.wt, &self.alive));
        self.doc = Doc::None;
        self.generation += 1;
    }

    fn list(&self) -> &[ChangedFile] {
        match &self.files {
            Files::Ready(v) => v,
            _ => &[],
        }
    }

    fn current(&self) -> Option<&ChangedFile> {
        self.list().get(self.selected)
    }

    /// Collect finished jobs; start the diff of the selected file when it is not loaded.
    fn poll(&mut self) {
        if let Files::Loading(job) = &mut self.files {
            match job.poll() {
                JobPoll::Pending => {}
                JobPoll::Ready(Ok(list)) => {
                    self.selected = self
                        .keep
                        .take()
                        .and_then(|k| list.iter().position(|f| f.path == k))
                        .unwrap_or(0);
                    self.files = Files::Ready(list);
                    self.set_list_offset = Some(self.selected as f32 * FILE_ROW_H);
                }
                JobPoll::Ready(Err(e)) => self.files = Files::Failed(e),
                JobPoll::Gone => self.files = Files::Failed("the git job failed".to_owned()),
            }
        }
        // A new selection starts its diff at once, dropping any pending one; the worker is
        // serial, so a job that is no longer wanted skips itself (see `ticket`).
        let want = self.current().cloned();
        match want {
            Some(file) if self.doc.path() != Some(file.path.as_str()) => {
                let source = Arc::clone(&self.source);
                let wt = self.wt.clone();
                let path = file.path.clone();
                let mine = self.ticket.fetch_add(1, Ordering::SeqCst) + 1;
                let latest = Arc::clone(&self.ticket);
                let alive = Arc::clone(&self.alive);
                let job = self.jobs.spawn(move || {
                    if latest.load(Ordering::SeqCst) != mine || !alive.load(Ordering::SeqCst) {
                        return Err("superseded".to_owned());
                    }
                    source.diff(&wt, &file)
                });
                // The previous diff's rows are dropped here.
                self.doc = Doc::Loading { path, job };
                self.diff_offset = 0.0;
                self.set_diff_offset = Some(0.0);
            }
            None if !matches!(self.doc, Doc::None) => self.doc = Doc::None,
            _ => {}
        }
        if let Doc::Loading { path, job } = &mut self.doc {
            let result = match job.poll() {
                JobPoll::Pending => return,
                JobPoll::Ready(r) => r,
                JobPoll::Gone => Err("the git job failed".to_owned()),
            };
            let path = std::mem::take(path);
            self.doc = match result {
                Ok(doc) => Doc::Ready { path, doc },
                Err(message) => Doc::Failed { path, message },
            };
        }
    }

    fn step(&mut self, by: isize, view_h: f32) {
        let n = self.list().len();
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + by).clamp(0, n as isize - 1) as usize;
        let top = self.selected as f32 * FILE_ROW_H;
        let bottom = top + FILE_ROW_H;
        if top < self.list_offset {
            self.set_list_offset = Some(top);
        } else if bottom > self.list_offset + view_h {
            self.set_list_offset = Some(bottom - view_h);
        }
    }

    /// Draw into `rect`. `keys` is false while something else (a dialog) owns the keyboard.
    pub fn ui(&mut self, ui: &mut egui::Ui, rect: Rect, keys: bool) -> Outcome {
        self.poll();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, t().bg);
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), LAYOUT_TITLE_HEIGHT));
        let body = Rect::from_min_max(pos2(rect.min.x, head.max.y), rect.max);
        let list_w = LIST_W.min(body.width() * 0.45);
        let list = Rect::from_min_size(body.min, vec2(list_w, body.height()));
        let pane = Rect::from_min_max(pos2(list.max.x, body.min.y), body.max);
        let mut outcome = self.header(ui, head);

        if keys {
            let (up, down, j, k, r, esc) = ui.input(|i| {
                let plain = i.modifiers.is_none();
                (
                    plain && i.key_pressed(Key::ArrowUp),
                    plain && i.key_pressed(Key::ArrowDown),
                    plain && i.key_pressed(Key::J),
                    plain && i.key_pressed(Key::K),
                    plain && i.key_pressed(Key::R),
                    i.key_pressed(Key::Escape),
                )
            });
            if esc {
                outcome = Outcome::Close;
            }
            if up {
                self.step(-1, list.height());
            }
            if down {
                self.step(1, list.height());
            }
            let typing = ui.ctx().egui_wants_keyboard_input();
            let (j, k, r) = (j && !typing, k && !typing, r && !typing);
            if j {
                self.set_diff_offset = Some(self.diff_offset + SCROLL_ROWS * ROW_H);
            }
            if k {
                self.set_diff_offset = Some((self.diff_offset - SCROLL_ROWS * ROW_H).max(0.0));
            }
            if r {
                self.refresh();
            }
            // A new selection (or reload) starts its diff in this same frame.
            self.poll();
        }

        match &self.files {
            Files::Loading(_) => {
                centered(&painter, body, "Loading…");
            }
            Files::Failed(e) => {
                centered(&painter, body, &format!("Could not read changes: {e}"));
            }
            Files::Ready(list) if list.is_empty() => {
                painter.rect_filled(body, 0.0, t().bg);
                hatch_clipped(&painter, body);
                centered_plate(&painter, body, "No changes");
            }
            Files::Ready(_) => {
                self.file_list(ui, list);
                vline(&painter, list.max.x - 0.5, body.y_range(), t().rule);
                self.diff_pane(ui, pane);
            }
        }
        hline(&painter, head.max.y - 0.5, head.x_range(), t().rule);
        outcome
    }

    fn header(&mut self, ui: &mut egui::Ui, head: Rect) -> Outcome {
        let painter = ui.painter_at(head);
        let mut outcome = Outcome::Stay;
        let after = Rect::from_min_max(
            pos2((head.min.x + self.leading).min(head.max.x), head.min.y),
            head.max,
        );
        let mut left = ui.new_child(
            UiBuilder::new()
                .max_rect(after.shrink2(vec2(LAYOUT_PANE_PAD_X - 8.0, 0.0)))
                .layout(Layout::left_to_right(Align::Center))
                .id_salt("22nd-changes-head"),
        );
        left.set_clip_rect(head.intersect(ui.clip_rect()));
        if text_button(&mut left, "← BACK").clicked() {
            outcome = Outcome::Close;
        }
        let title = painter.layout_no_wrap("CHANGES".to_owned(), fonts::title(), t().fg);
        let tx = left.min_rect().max.x + 14.0;
        let ty = head.center().y - title.size().y / 2.0;
        let title_w = title.size().x;
        painter.galley(pos2(tx, ty), title, t().fg);

        let (mut ins, mut del) = (0u32, 0u32);
        for f in self.list() {
            ins += f.insertions;
            del += f.deletions;
        }
        let n = self.list().len();
        let summary = match &self.files {
            Files::Ready(_) => format!(
                "{n} {}  +{ins} −{del}",
                if n == 1 { "file" } else { "files" }
            ),
            _ => String::new(),
        };
        let right_x = head.max.x - LAYOUT_PANE_PAD_X;
        let mut x = right_x;
        if !summary.is_empty() {
            let r = painter.text(
                pos2(x, head.center().y),
                Align2::RIGHT_CENTER,
                &summary,
                fonts::status(),
                t().dim,
            );
            x = r.min.x - 14.0;
        }
        let room = x - (tx + title_w + 14.0);
        let label = fit_left(&painter, &self.label, fonts::status(), room);
        painter.text(
            pos2(x, head.center().y),
            Align2::RIGHT_CENTER,
            label,
            fonts::status(),
            t().faint,
        );
        outcome
    }

    fn file_list(&mut self, ui: &mut egui::Ui, area: Rect) {
        let n = self.list().len();
        let mut clicked = None;
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(area)
                .id_salt(("22nd-changes-list", self.generation)),
        );
        child.set_clip_rect(area.intersect(ui.clip_rect()));
        // Rows are contiguous: the scroll pitch is the row height.
        child.spacing_mut().item_spacing.y = 0.0;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("22nd-changes-list-scroll", self.generation))
            .auto_shrink([false, false]);
        if let Some(offset) = self.set_list_offset.take() {
            scroll = scroll.vertical_scroll_offset(offset);
        }
        let selected = self.selected;
        let list = match &self.files {
            Files::Ready(v) => v.as_slice(),
            _ => &[],
        };
        let out = scroll.show_rows(&mut child, FILE_ROW_H, n, |ui, range| {
            for i in range {
                let file = &list[i];
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), FILE_ROW_H), Sense::click());
                paint_file_row(ui, rect, file, i == selected, response.hovered());
                if response.clicked() {
                    clicked = Some(i);
                }
            }
        });
        self.list_offset = out.state.clamped_offset().y;
        if let Some(i) = clicked {
            self.selected = i;
            ui.ctx().request_repaint();
        }
    }

    fn diff_pane(&mut self, ui: &mut egui::Ui, pane: Rect) {
        let painter = ui.painter_at(pane);
        let strip = Rect::from_min_size(pane.min, vec2(pane.width(), FILE_ROW_H));
        let area = Rect::from_min_max(pos2(pane.min.x, strip.max.y), pane.max);
        if let Some(file) = self.current() {
            paint_file_strip(ui, strip, file);
        }
        hline(&painter, strip.max.y - 0.5, strip.x_range(), t().rule);
        // A diff of another file (the selection just moved) is never shown as this one's.
        let stale = self.doc.path() != self.current().map(|f| f.path.as_str());
        match &self.doc {
            _ if stale => {
                centered(&painter, area, "Loading diff…");
            }
            Doc::None | Doc::Loading { .. } => {
                centered(&painter, area, "Loading diff…");
            }
            Doc::Failed { message, .. } => {
                centered(
                    &painter,
                    area,
                    &format!("Could not read the diff: {message}"),
                );
            }
            Doc::Ready { doc, .. } if doc.binary => {
                centered(&painter, area, "Binary file: no preview");
            }
            Doc::Ready { doc, path } => {
                let set = self.set_diff_offset.take();
                self.diff_offset = show_rows(ui, area, doc, (self.generation, path), set);
            }
        }
    }
}

fn spawn_files(
    jobs: &Jobs,
    source: &Arc<dyn DiffSource>,
    wt: &Path,
    alive: &Arc<std::sync::atomic::AtomicBool>,
) -> FilesJob {
    let source = Arc::clone(source);
    let wt = wt.to_owned();
    let alive = Arc::clone(alive);
    jobs.spawn(move || {
        if !alive.load(Ordering::SeqCst) {
            return Err("superseded".to_owned());
        }
        source.files(&wt)
    })
}

/// `text` with its start replaced by `…` until it fits `max_w`.
fn fit_left(painter: &egui::Painter, text: &str, font: egui::FontId, max_w: f32) -> String {
    let width = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    if width(text) <= max_w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for n in 1..chars.len() {
        let s: String = std::iter::once('…')
            .chain(chars[n..].iter().copied())
            .collect();
        if width(&s) <= max_w {
            return s;
        }
    }
    String::new()
}

fn centered(painter: &egui::Painter, area: Rect, text: &str) {
    painter.text(
        area.center(),
        Align2::CENTER_CENTER,
        text,
        fonts::body(),
        t().faint,
    );
}

/// Text over the hatch, on a plate of the background colour so it stays legible.
fn centered_plate(painter: &egui::Painter, area: Rect, text: &str) {
    let galley = painter.layout_no_wrap(text.to_owned(), fonts::body(), t().dim);
    let plate = Rect::from_center_size(area.center(), galley.size() + vec2(24.0, 12.0));
    painter.rect_filled(plate, 0.0, t().bg);
    painter.galley(plate.center() - galley.size() / 2.0, galley, t().dim);
}

/// Letter and colour of a status plate.
fn status_look(status: &FileStatus) -> (&'static str, Color32) {
    match status {
        FileStatus::Added => ("A", t().running),
        FileStatus::Modified => ("M", t().waiting),
        FileStatus::Deleted => ("D", t().error),
        FileStatus::Renamed { .. } => ("R", t().fg),
        FileStatus::Untracked => ("?", t().dim),
    }
}

fn paint_plate(painter: &egui::Painter, at: egui::Pos2, status: &FileStatus) {
    let (letter, color) = status_look(status);
    let rect = Rect::from_min_size(at, vec2(PLATE, PLATE));
    painter.rect_filled(rect, 0.0, color);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        fonts::strong(twenty2nd_ui::tokens::FONT_CAP_SIZE),
        t().ink_on(color),
    );
}

/// `src/a/` and `b.rs` of `src/a/b.rs`.
pub fn split_path(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(i) => path.split_at(i + 1),
        None => ("", path),
    }
}

/// `+N` and `−N` right-aligned at `right`; returns the left edge used.
fn paint_counts(painter: &egui::Painter, right: f32, y: f32, file: &ChangedFile) -> f32 {
    let font = fonts::status();
    if file.binary {
        return painter
            .text(pos2(right, y), Align2::RIGHT_CENTER, "bin", font, t().faint)
            .min
            .x;
    }
    let del = painter.text(
        pos2(right, y),
        Align2::RIGHT_CENTER,
        format!("−{}", file.deletions),
        font.clone(),
        t().error,
    );
    painter
        .text(
            pos2(del.min.x - 8.0, y),
            Align2::RIGHT_CENTER,
            format!("+{}", file.insertions),
            font,
            t().running,
        )
        .min
        .x
}

fn paint_path(painter: &egui::Painter, left: f32, right: f32, y: f32, file: &ChangedFile) {
    let font = fonts::side();
    let cell = painter
        .layout_no_wrap("M".to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let room = ((right - left) / cell).floor().max(1.0) as usize;
    let (dir, name) = split_path(&file.path);
    let total = dir.chars().count() + name.chars().count();
    let dir: String = if total > room {
        // Keep the filename whole; the directory loses its start.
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
    let d = painter.text(
        pos2(left, y),
        Align2::LEFT_CENTER,
        &dir,
        font.clone(),
        t().dim,
    );
    painter.text(pos2(d.max.x, y), Align2::LEFT_CENTER, name, font, t().fg);
}

fn paint_file_row(ui: &egui::Ui, rect: Rect, file: &ChangedFile, selected: bool, hovered: bool) {
    let painter = ui.painter_at(rect);
    if selected {
        painter.rect_filled(rect, 0.0, t().selection);
        painter.rect_filled(
            Rect::from_min_size(rect.min, vec2(2.0, rect.height())),
            0.0,
            t().fg,
        );
    } else if hovered {
        painter.rect_filled(rect, 0.0, t().surface);
    }
    let y = rect.center().y;
    paint_plate(
        &painter,
        pos2(rect.min.x + 12.0, y - PLATE / 2.0),
        &file.status,
    );
    let counts_left = paint_counts(&painter, rect.max.x - 12.0, y, file);
    paint_path(
        &painter,
        rect.min.x + 12.0 + PLATE + 8.0,
        counts_left - 10.0,
        y,
        file,
    );
    hline(&painter, rect.max.y - 0.5, rect.x_range(), t().rule2);
}

fn paint_file_strip(ui: &egui::Ui, strip: Rect, file: &ChangedFile) {
    let painter = ui.painter_at(strip);
    let y = strip.center().y;
    paint_plate(
        &painter,
        pos2(strip.min.x + 12.0, y - PLATE / 2.0),
        &file.status,
    );
    let counts_left = paint_counts(&painter, strip.max.x - 12.0, y, file);
    let mut left = strip.min.x + 12.0 + PLATE + 8.0;
    if let FileStatus::Renamed { from } = &file.status {
        let r = painter.text(
            pos2(left, y),
            Align2::LEFT_CENTER,
            format!("{from} →"),
            fonts::side(),
            t().faint,
        );
        left = r.max.x + 8.0;
    }
    paint_path(&painter, left, counts_left - 10.0, y, file);
}

fn row_tint(kind: LineKind) -> Option<Color32> {
    match kind {
        LineKind::Context => None,
        LineKind::Add => Some(t().running.gamma_multiply(0.14)),
        LineKind::Del => Some(t().error.gamma_multiply(0.14)),
    }
}

/// The virtualised rows of `doc` in `area`; returns the vertical scroll offset.
fn show_rows(
    ui: &mut egui::Ui,
    area: Rect,
    doc: &DiffDoc,
    key: (u64, &str),
    set_offset: Option<f32>,
) -> f32 {
    let font = fonts::term();
    let cell = ui
        .painter()
        .layout_no_wrap("M".to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let old_w = doc.old_digits as f32 * cell + 12.0;
    let new_w = doc.new_digits as f32 * cell + 12.0;
    let text_x = old_w + new_w + cell * 3.0;
    let content_w = (text_x + doc.max_cols as f32 * cell + 24.0).max(area.width());
    let notice = doc.truncated;
    let rows = doc.rows.len();

    let mut child = ui.new_child(UiBuilder::new().max_rect(area).id_salt((
        "22nd-changes-diff",
        key.0,
        key.1,
    )));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.y = 0.0;
    let mut scroll = egui::ScrollArea::both()
        .id_salt(("22nd-changes-diff-scroll", key.0, key.1))
        .auto_shrink([false, false]);
    if let Some(offset) = set_offset {
        scroll = scroll.vertical_scroll_offset(offset);
    }
    let total = rows + usize::from(notice) + usize::from(rows == 0);
    let out = scroll.show_rows(&mut child, ROW_H, total, |ui, range| {
        for i in range {
            let (rect, _) = ui.allocate_exact_size(vec2(content_w, ROW_H), Sense::hover());
            let painter = ui.painter();
            let y = rect.center().y;
            let Some(row) = doc.rows.get(i) else {
                let text = if rows == 0 {
                    "no textual changes (mode or empty file)"
                } else {
                    "diff truncated: the rest is not shown"
                };
                painter.text(
                    pos2(rect.min.x + cell, y),
                    Align2::LEFT_CENTER,
                    text,
                    font.clone(),
                    t().waiting,
                );
                continue;
            };
            match row {
                Row::Hunk(header) => {
                    painter.rect_filled(rect, 0.0, t().hatch_base);
                    painter.text(
                        pos2(rect.min.x + text_x - cell, y),
                        Align2::LEFT_CENTER,
                        header,
                        font.clone(),
                        t().faint,
                    );
                }
                Row::Line {
                    kind,
                    old,
                    new,
                    text,
                } => {
                    if let Some(tint) = row_tint(*kind) {
                        painter.rect_filled(rect, 0.0, tint);
                    }
                    for (n, right) in [(old, old_w - 6.0), (new, old_w + new_w - 6.0)] {
                        if let Some(n) = n {
                            painter.text(
                                pos2(rect.min.x + right, y),
                                Align2::RIGHT_CENTER,
                                n.to_string(),
                                font.clone(),
                                t().faint,
                            );
                        }
                    }
                    let (mark, mark_color, text_color) = match kind {
                        LineKind::Context => (" ", t().dim, t().dim),
                        LineKind::Add => ("+", t().running, t().fg),
                        LineKind::Del => ("-", t().error, t().fg),
                    };
                    painter.text(
                        pos2(rect.min.x + old_w + new_w + cell * 0.5, y),
                        Align2::LEFT_CENTER,
                        mark,
                        font.clone(),
                        mark_color,
                    );
                    painter.text(
                        pos2(rect.min.x + text_x, y),
                        Align2::LEFT_CENTER,
                        text,
                        font.clone(),
                        text_color,
                    );
                }
            }
        }
    });
    out.state.clamped_offset().y
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Shape};
    use std::process::Command;
    use std::sync::mpsc;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use twenty2nd_git::diff::{Hunk, Line};

    fn git(d: &Path, args: &[&str]) {
        crate::test_env::isolate_git();
        let st = Command::new("git")
            .current_dir(d)
            .envs([
                ("GIT_CONFIG_GLOBAL", "/dev/null"),
                ("GIT_CONFIG_NOSYSTEM", "1"),
            ])
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .status()
            .expect("git");
        assert!(st.success(), "git {args:?}");
    }

    fn put(d: &Path, rel: &str, s: &str) {
        std::fs::write(d.join(rel), s).unwrap();
    }

    /// A temp repo with one commit: `mod.txt`, `del.txt`.
    fn repo() -> tempfile::TempDir {
        crate::test_env::isolate_git();
        let d = tempfile::Builder::new()
            .prefix("22nd-diffview-")
            .tempdir()
            .expect("tmp");
        git(d.path(), &["init", "-q", "-b", "main"]);
        put(d.path(), "mod.txt", "one\ntwo\nthree\n");
        put(d.path(), "del.txt", "x\ny\n");
        git(d.path(), &["add", "-A"]);
        git(d.path(), &["commit", "-qm", "init"]);
        d
    }

    struct Harness {
        ctx: egui::Context,
        view: DiffView,
        time: f64,
        size: egui::Vec2,
    }

    impl Harness {
        fn with(wt: &Path, source: Arc<dyn DiffSource>) -> Harness {
            crate::test_env::isolate_git();
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            crate::theme::install_style(&ctx);
            let view = DiffView::with_source(
                Jobs::new(crate::egui_adapt::waker(&ctx)),
                wt.to_owned(),
                "main".to_owned(),
                source,
            );
            Harness {
                ctx,
                view,
                time: 0.0,
                size: egui::vec2(1000.0, 600.0),
            }
        }

        fn git(wt: &Path) -> Harness {
            Harness::with(wt, Arc::new(GitSource))
        }

        fn frame(&mut self, events: Vec<Event>) -> (Outcome, egui::FullOutput) {
            self.time += 0.1;
            let input = egui::RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            };
            let mut outcome = Outcome::Stay;
            let view = &mut self.view;
            let mut out = self.ctx.run_ui(input, |ui| {
                outcome = view.ui(ui, ui.max_rect(), true);
            });
            out.textures_delta.clear();
            (outcome, out)
        }

        fn key(&mut self, key: Key) -> Outcome {
            let ev = |pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            let (o, _) = self.frame(vec![ev(true), ev(false)]);
            o
        }

        /// Frames until some text on screen satisfies `want` (30 s at most: a loaded machine
        /// can take seconds to start a git process; it only matters when the test fails).
        fn until_text(&mut self, want: impl Fn(&[String]) -> bool) -> Vec<String> {
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                let (_, out) = self.frame(vec![]);
                let t = texts(&out);
                if want(&t) {
                    return t;
                }
                assert!(Instant::now() < deadline, "not reached; on screen: {t:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn flat<'a>(s: &'a Shape, out: &mut Vec<&'a Shape>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| flat(s, out)),
            s => out.push(s),
        }
    }

    fn texts(out: &egui::FullOutput) -> Vec<String> {
        let mut shapes = Vec::new();
        for c in &out.shapes {
            flat(&c.shape, &mut shapes);
        }
        shapes
            .into_iter()
            .filter_map(|s| match s {
                Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    fn has(t: &[String], s: &str) -> bool {
        t.iter().any(|x| x == s)
    }

    fn has_sub(t: &[String], s: &str) -> bool {
        t.iter()
            .any(|x| x.to_lowercase().contains(&s.to_lowercase()))
    }

    #[test]
    fn list_shows_statuses_paths_and_counts() {
        let d = repo();
        let p = d.path();
        put(p, "mod.txt", "one\nTWO\nthree\nfour\n");
        std::fs::remove_file(p.join("del.txt")).unwrap();
        put(p, "new.txt", "a\nb\n");
        put(p, "staged.txt", "s\n");
        git(p, &["add", "staged.txt"]);
        let mut h = Harness::git(p);
        let t = h.until_text(|t| has(t, "mod.txt") && has(t, "new.txt"));
        for letter in ["M", "D", "?", "A"] {
            assert!(has(&t, letter), "plate {letter} in {t:?}");
        }
        for name in ["del.txt", "staged.txt"] {
            assert!(has(&t, name), "{name} in {t:?}");
        }
        assert!(has(&t, "+2") && has(&t, "−1"), "counts of mod.txt in {t:?}");
        assert!(has(&t, "CHANGES"), "heading");
        assert!(has_sub(&t, "4 files"), "summary in {t:?}");
    }

    #[test]
    fn selecting_a_file_loads_its_diff() {
        let d = repo();
        let p = d.path();
        put(p, "mod.txt", "one\nTWO\nthree\n");
        put(p, "zzz.txt", "last file\n");
        let mut h = Harness::git(p);
        // Files sort by path: `mod.txt` is first and selected, its diff arrives by job.
        let t = h.until_text(|t| has(t, "TWO"));
        assert!(has(&t, "two"), "deleted line shown: {t:?}");
        assert!(has_sub(&t, "@@ -1,3 +1,3 @@"), "hunk header: {t:?}");
        assert_eq!(h.view.selected, 0);
        h.key(Key::ArrowDown);
        assert_eq!(h.view.selected, 1);
        let t = h.until_text(|t| has(t, "last file"));
        assert!(!has(&t, "TWO"), "old diff replaced");
        h.key(Key::ArrowUp);
        h.until_text(|t| has(t, "TWO"));
    }

    #[test]
    fn binary_file_gets_a_notice() {
        let d = repo();
        let p = d.path();
        std::fs::write(p.join("blob.bin"), [0u8, 159, 146, 150, 0, 1, 2]).unwrap();
        let mut h = Harness::git(p);
        let t = h.until_text(|t| has_sub(t, "binary file"));
        assert!(has(&t, "bin"), "list shows bin instead of counts: {t:?}");
    }

    #[test]
    fn truncated_diff_has_a_notice_and_stays_virtual() {
        let d = repo();
        let p = d.path();
        let big: String = (0..25_000).map(|i| format!("line {i}\n")).collect();
        put(p, "big.txt", &big);
        let mut h = Harness::git(p);
        let t = h.until_text(|t| has_sub(t, "line 5"));
        match &h.view.doc {
            Doc::Ready { doc, .. } => {
                assert!(doc.truncated);
                assert!(doc.rows.len() > 19_000);
            }
            _ => panic!("diff not ready"),
        }
        // Only the visible rows are laid out.
        assert!(t.len() < 200, "{} texts on screen", t.len());
        // End of the diff: the notice row.
        let end = h.view.diff_offset + 1.0e7;
        h.view.set_diff_offset = Some(end);
        let t = h.until_text(|t| has_sub(t, "truncated"));
        assert!(t.len() < 200);
    }

    #[test]
    fn escape_and_back_close_the_view() {
        let d = repo();
        put(d.path(), "mod.txt", "changed\n");
        let mut h = Harness::git(d.path());
        h.until_text(|t| has(t, "mod.txt"));
        assert_eq!(h.key(Key::Escape), Outcome::Close);
        assert_eq!(h.key(Key::ArrowDown), Outcome::Stay);
    }

    #[test]
    fn empty_worktree_says_no_changes() {
        let d = repo();
        let mut h = Harness::git(d.path());
        let t = h.until_text(|t| has_sub(t, "no changes"));
        assert!(has(&t, "CHANGES"));
    }

    #[test]
    fn j_and_k_scroll_the_diff_and_r_reloads() {
        let d = repo();
        let p = d.path();
        let big: String = (0..300).map(|i| format!("row {i}\n")).collect();
        put(p, "big.txt", &big);
        let mut h = Harness::git(p);
        h.until_text(|t| has(t, "row 1"));
        assert!(h.view.diff_offset < 1.0);
        h.key(Key::J);
        h.frame(vec![]);
        assert!((h.view.diff_offset - SCROLL_ROWS * ROW_H).abs() < 1.0);
        h.key(Key::K);
        h.frame(vec![]);
        assert!(h.view.diff_offset < 1.0);
        // r picks up a new file.
        put(p, "zz.txt", "z\n");
        h.key(Key::R);
        h.until_text(|t| has(t, "zz.txt"));
        assert_eq!(h.view.list().len(), 2);
    }

    /// A source whose calls wait for the test to let them go.
    struct Gated {
        files: Mutex<mpsc::Receiver<()>>,
        diff: Mutex<mpsc::Receiver<()>>,
    }

    impl DiffSource for Gated {
        fn files(&self, _: &Path) -> Result<Vec<ChangedFile>, String> {
            self.files.lock().unwrap().recv().unwrap();
            Ok(vec![ChangedFile {
                path: "src/a.rs".into(),
                status: FileStatus::Modified,
                insertions: 1,
                deletions: 0,
                binary: false,
            }])
        }

        fn diff(&self, _: &Path, _: &ChangedFile) -> Result<DiffDoc, String> {
            self.diff.lock().unwrap().recv().unwrap();
            Ok(DiffDoc::from_diff(FileDiff {
                hunks: vec![Hunk {
                    old_start: 1,
                    new_start: 1,
                    lines: vec![Line {
                        kind: LineKind::Add,
                        text: "added".into(),
                    }],
                }],
                ..FileDiff::default()
            }))
        }
    }

    #[test]
    fn git_work_never_runs_on_the_ui_thread() {
        let (files_tx, files_rx) = mpsc::channel();
        let (diff_tx, diff_rx) = mpsc::channel();
        let source = Arc::new(Gated {
            files: Mutex::new(files_rx),
            diff: Mutex::new(diff_rx),
        });
        let mut h = Harness::with(Path::new("/nonexistent"), source);
        // The list job is blocked; frames still return at once and say so.
        let t0 = Instant::now();
        let mut shown = Vec::new();
        for _ in 0..5 {
            shown = texts(&h.frame(vec![]).1);
        }
        // The jobs are gated and the gate stays shut: a frame that waited for one would hang,
        // so the bound only has to separate "returns" from "never returns".
        assert!(t0.elapsed() < Duration::from_secs(10), "frames blocked");
        assert!(has_sub(&shown, "loading"), "{shown:?}");
        files_tx.send(()).unwrap();
        // Now the diff job is blocked: the list is up, the diff pane says loading.
        let t = h.until_text(|t| has(t, "a.rs"));
        assert!(has_sub(&t, "loading diff"), "{t:?}");
        assert!(t0.elapsed() < Duration::from_secs(30));
        diff_tx.send(()).unwrap();
        h.until_text(|t| has(t, "added"));
    }

    #[test]
    fn a_settled_view_asks_for_no_repaint() {
        let d = repo();
        put(d.path(), "mod.txt", "changed\n");
        let mut h = Harness::git(d.path());
        h.until_text(|t| has(t, "changed"));
        // Settled: no job in flight, so the view stops asking for frames. A late job (the
        // status refresh, the list reload) may still wake it once or twice under load, so
        // look for the quiet frame instead of insisting on the very next one.
        let deadline = Instant::now() + Duration::from_secs(30);
        let delay = loop {
            let (_, out) = h.frame(vec![]);
            let delay = out
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.repaint_delay)
                .expect("root viewport");
            if delay >= Duration::from_secs(1) || Instant::now() > deadline {
                break delay;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(delay >= Duration::from_secs(1), "repaint after {delay:?}");
    }

    #[test]
    fn rows_are_numbered_per_side() {
        let doc = DiffDoc::from_diff(FileDiff {
            hunks: vec![Hunk {
                old_start: 8,
                new_start: 10,
                lines: vec![
                    Line {
                        kind: LineKind::Context,
                        text: "a".into(),
                    },
                    Line {
                        kind: LineKind::Del,
                        text: "b".into(),
                    },
                    Line {
                        kind: LineKind::Add,
                        text: "\tB".into(),
                    },
                ],
            }],
            ..FileDiff::default()
        });
        assert_eq!(doc.rows[0], Row::Hunk("@@ -8,2 +10,2 @@".into()));
        let nums: Vec<_> = doc.rows[1..]
            .iter()
            .map(|r| match r {
                Row::Line { old, new, .. } => (*old, *new),
                Row::Hunk(_) => unreachable!(),
            })
            .collect();
        assert_eq!(
            nums,
            [(Some(8), Some(10)), (Some(9), None), (None, Some(11))]
        );
        assert_eq!((doc.old_digits, doc.new_digits), (1, 2));
        assert!(matches!(&doc.rows[3], Row::Line { text, .. } if text == "    B"));
    }

    #[test]
    fn path_split_keeps_the_filename() {
        assert_eq!(split_path("a/b/c.rs"), ("a/b/", "c.rs"));
        assert_eq!(split_path("c.rs"), ("", "c.rs"));
    }

    /// 200 files, instant diffs; the diff of `fNNN.rs` has one line `NNN`.
    struct Many;

    impl DiffSource for Many {
        fn files(&self, _: &Path) -> Result<Vec<ChangedFile>, String> {
            Ok((0..200)
                .map(|i| ChangedFile {
                    path: format!("f{i:03}.rs"),
                    status: FileStatus::Modified,
                    insertions: 1,
                    deletions: 0,
                    binary: false,
                })
                .collect())
        }

        fn diff(&self, _: &Path, file: &ChangedFile) -> Result<DiffDoc, String> {
            Ok(DiffDoc::from_diff(FileDiff {
                hunks: vec![Hunk {
                    old_start: 1,
                    new_start: 1,
                    lines: vec![Line {
                        kind: LineKind::Add,
                        text: format!("body of {}", file.path),
                    }],
                }],
                ..FileDiff::default()
            }))
        }
    }

    #[test]
    fn the_selected_file_stays_in_view_down_to_the_last_of_200() {
        let mut h = Harness::with(Path::new("/x"), Arc::new(Many));
        h.until_text(|t| has(t, "f000.rs"));
        for _ in 0..199 {
            h.key(Key::ArrowDown);
        }
        assert_eq!(h.view.selected, 199);
        h.frame(vec![]);
        let t = h.until_text(|t| has(t, "body of f199.rs"));
        assert!(has(&t, "f199.rs"), "last file visible in the list: {t:?}");
        // Rows are contiguous (no spacing): the end of the list is exactly 200 rows down.
        let view_h = h.size.y - LAYOUT_TITLE_HEIGHT;
        let want = 200.0 * FILE_ROW_H - view_h;
        assert!(
            (h.view.list_offset - want).abs() < 1.0,
            "offset {} want {want}",
            h.view.list_offset
        );
        // And back up: the first is visible again.
        for _ in 0..199 {
            h.key(Key::ArrowUp);
        }
        let t = h.until_text(|t| has(t, "body of f000.rs"));
        assert!(has(&t, "f000.rs"));
    }

    /// Records the files asked for; the first diff call waits for the test.
    struct Recorder {
        calls: Mutex<Vec<String>>,
        gate: Mutex<mpsc::Receiver<()>>,
        first: std::sync::atomic::AtomicBool,
    }

    impl DiffSource for Recorder {
        fn files(&self, wt: &Path) -> Result<Vec<ChangedFile>, String> {
            Many.files(wt)
        }

        fn diff(&self, wt: &Path, file: &ChangedFile) -> Result<DiffDoc, String> {
            self.calls.lock().unwrap().push(file.path.clone());
            if !self.first.swap(true, Ordering::SeqCst) {
                self.gate.lock().unwrap().recv().unwrap();
            }
            Many.diff(wt, file)
        }
    }

    #[test]
    fn the_latest_selection_wins_and_stale_jobs_skip_git() {
        let (tx, rx) = mpsc::channel();
        let rec = Arc::new(Recorder {
            calls: Mutex::new(Vec::new()),
            gate: Mutex::new(rx),
            first: Default::default(),
        });
        let mut h = Harness::with(Path::new("/x"), rec.clone());
        h.until_text(|t| has(t, "f000.rs"));
        // Wait until f000's diff job really is inside git (stuck at the gate): only then does
        // moving on leave a stale job behind.
        let deadline = Instant::now() + Duration::from_secs(30);
        while rec.calls.lock().unwrap().is_empty() {
            assert!(Instant::now() < deadline, "f000's diff never started");
            h.frame(vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
        // f000's diff is stuck in git; the user moves on twice meanwhile.
        h.key(Key::ArrowDown);
        h.key(Key::ArrowDown);
        assert_eq!(h.view.selected, 2);
        let t = h.frame(vec![]).1;
        assert!(has_sub(&texts(&t), "loading diff"));
        tx.send(()).unwrap();
        let t = h.until_text(|t| has(t, "body of f002.rs"));
        assert!(!has(&t, "body of f000.rs") && !has(&t, "body of f001.rs"));
        assert_eq!(*rec.calls.lock().unwrap(), ["f000.rs", "f002.rs"]);
    }
}

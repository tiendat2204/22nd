//! State of the CHANGES view: the changed files of a worktree and the diff of the selected one.
//!
//! Every git call runs on the state's own [`Jobs`] worker, never on the UI thread; the worker,
//! the file list and the diff rows are dropped with the state. The frontend polls once per
//! frame ([`DiffState::poll`]) and paints; a finished job wakes it through the `Waker`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;
use twenty2nd_git::diff::{changed_files, file_diff, ChangedFile, FileDiff, FileStatus, LineKind};

use crate::jobs::{JobHandle, JobPoll, Jobs};

/// Longer lines are cut for display (a minified bundle must not make a megabyte galley).
pub const MAX_LINE_CHARS: usize = 1000;
/// Rows scrolled by one `j` / `k`.
pub const SCROLL_ROWS: f32 = 3.0;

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

pub fn digits(n: u32) -> usize {
    n.max(1).to_string().len()
}

/// `text` with tabs expanded and a very long line cut.
pub fn display_text(text: &str) -> String {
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

pub enum Files {
    Loading(FilesJob),
    Ready(Vec<ChangedFile>),
    Failed(String),
}

pub enum Doc {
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
    pub fn path(&self) -> Option<&str> {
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

/// The status plate's letter.
pub fn status_letter(status: &FileStatus) -> &'static str {
    match status {
        FileStatus::Added => "A",
        FileStatus::Modified => "M",
        FileStatus::Deleted => "D",
        FileStatus::Renamed { .. } => "R",
        FileStatus::Untracked => "?",
    }
}

/// A status plate's fill.
pub fn status_fill(status: &FileStatus, theme: &Theme) -> Rgba {
    match status {
        FileStatus::Added => theme.running,
        FileStatus::Modified => theme.waiting,
        FileStatus::Deleted => theme.error,
        FileStatus::Renamed { .. } => theme.fg,
        FileStatus::Untracked => theme.dim,
    }
}

/// The letter's colour on its plate: the theme's ink on the fill.
pub fn plate_ink(status: &FileStatus, theme: &Theme) -> Rgba {
    theme.ink_on(status_fill(status, theme))
}

/// A file row's counts, left to right, each with its colour: `+N` running then `−N` error
/// (zero too), or a faint `bin`.
pub fn counts(file: &ChangedFile, theme: &Theme) -> Vec<(String, Rgba)> {
    if file.binary {
        vec![("bin".to_owned(), theme.faint)]
    } else {
        vec![
            (format!("+{}", file.insertions), theme.running),
            (format!("−{}", file.deletions), theme.error),
        ]
    }
}

/// `src/a/` and `b.rs` of `src/a/b.rs`.
pub fn split_path(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(i) => path.split_at(i + 1),
        None => ("", path),
    }
}

/// The state of one CHANGES view, without any painting. Scroll offsets are in the frontend's
/// pixels; the frontend measures them and reports them back ([`DiffState::report_scroll`]).
pub struct DiffState {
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
    /// False once the state is dropped: its queued jobs, on a worker the next view shares,
    /// skip their git calls.
    alive: Arc<AtomicBool>,
    /// Width kept free at the header's left for the caller (the Windows sidebar toggle).
    leading: f32,
    /// Pitch of a file row and height of a diff row, set by the frontend.
    file_row_h: f32,
    row_h: f32,
}

impl Drop for DiffState {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
    }
}

impl DiffState {
    /// The changes of `wt` (shown as `label`), read with git on `jobs`, a worker the view owns.
    pub fn open(jobs: Jobs, wt: PathBuf, label: String) -> DiffState {
        DiffState::with_source(jobs, wt, label, Arc::new(GitSource))
    }

    pub fn with_source(
        jobs: Jobs,
        wt: PathBuf,
        label: String,
        source: Arc<dyn DiffSource>,
    ) -> DiffState {
        let alive = Arc::new(AtomicBool::new(true));
        let files = Files::Loading(spawn_files(&jobs, &source, &wt, &alive));
        DiffState {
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
            file_row_h: 0.0,
            row_h: 0.0,
        }
    }

    /// The row pitches of the frontend: a file row of the list and a row of the diff. Scrolling
    /// to the selection and `j` / `k` are computed in them.
    pub fn set_metrics(&mut self, file_row_h: f32, row_h: f32) {
        self.file_row_h = file_row_h;
        self.row_h = row_h;
    }

    /// Keep `w` free at the header's left end: the caller draws there (nothing is painted
    /// over it but the header's background and bottom rule).
    pub fn set_leading(&mut self, w: f32) {
        self.leading = w.max(0.0);
    }

    pub fn leading(&self) -> f32 {
        self.leading
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn is_ready_for_test(&self) -> bool {
        matches!(self.doc, Doc::Ready { .. })
    }

    pub fn worktree(&self) -> &Path {
        &self.wt
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    /// Reload the list and the open diff.
    pub fn refresh(&mut self) {
        self.keep = self.current().map(|f| f.path.clone());
        self.files = Files::Loading(spawn_files(&self.jobs, &self.source, &self.wt, &self.alive));
        self.doc = Doc::None;
        self.generation += 1;
    }

    pub fn files(&self) -> &Files {
        &self.files
    }

    pub fn doc(&self) -> &Doc {
        &self.doc
    }

    pub fn list(&self) -> &[ChangedFile] {
        match &self.files {
            Files::Ready(v) => v,
            _ => &[],
        }
    }

    pub fn current(&self) -> Option<&ChangedFile> {
        self.list().get(self.selected)
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Select file `i` (a click on its row).
    pub fn select(&mut self, i: usize) {
        self.selected = i;
    }

    /// Bumped on every reload: part of the scroll areas' ids.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The diff's scroll offset as last reported.
    pub fn scroll(&self) -> f32 {
        self.diff_offset
    }

    /// Ask for the diff to scroll to `offset` on the next frame ([`take_scroll_request`]).
    ///
    /// [`take_scroll_request`]: DiffState::take_scroll_request
    pub fn set_scroll(&mut self, offset: f32) {
        self.set_diff_offset = Some(offset);
    }

    pub fn take_scroll_request(&mut self) -> Option<f32> {
        self.set_diff_offset.take()
    }

    /// The frontend's measured diff offset.
    pub fn report_scroll(&mut self, offset: f32) {
        self.diff_offset = offset;
    }

    /// `j` (`dir` = 1.0) or `k` (-1.0): ask to scroll [`SCROLL_ROWS`] rows.
    pub fn scroll_rows(&mut self, dir: f32) {
        self.set_diff_offset = Some((self.diff_offset + dir * SCROLL_ROWS * self.row_h).max(0.0));
    }

    /// The file list's scroll offset as last reported.
    pub fn list_scroll(&self) -> f32 {
        self.list_offset
    }

    pub fn take_list_scroll_request(&mut self) -> Option<f32> {
        self.set_list_offset.take()
    }

    pub fn report_list_scroll(&mut self, offset: f32) {
        self.list_offset = offset;
    }

    /// Collect finished jobs; start the diff of the selected file when it is not loaded.
    pub fn poll(&mut self) {
        self.poll_files();
        self.poll_doc();
    }

    fn poll_files(&mut self) {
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
                    self.set_list_offset = Some(self.selected as f32 * self.file_row_h);
                }
                JobPoll::Ready(Err(e)) => self.files = Files::Failed(e),
                JobPoll::Gone => self.files = Files::Failed("the git job failed".to_owned()),
            }
        }
    }

    /// Start the selected file's diff when it is not loaded; collect a finished one. Not the
    /// list: a caller that already drew a frame's header can call this alone.
    pub fn poll_doc(&mut self) {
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

    pub fn step(&mut self, by: isize, view_h: f32) {
        let n = self.list().len();
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + by).clamp(0, n as isize - 1) as usize;
        let top = self.selected as f32 * self.file_row_h;
        let bottom = top + self.file_row_h;
        if top < self.list_offset {
            self.set_list_offset = Some(top);
        } else if bottom > self.list_offset + view_h {
            self.set_list_offset = Some(bottom - view_h);
        }
    }
}

fn spawn_files(
    jobs: &Jobs,
    source: &Arc<dyn DiffSource>,
    wt: &Path,
    alive: &Arc<AtomicBool>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waker::Waker;
    use std::process::Command;
    use std::sync::mpsc;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use twenty2nd_git::diff::{Hunk, Line};

    #[test]
    fn plates_and_counts_keep_the_egui_colours_in_both_themes() {
        use twenty2nd_design::theme::{dark, light};
        for theme in [dark(), light()] {
            let old = [
                (FileStatus::Added, "A", theme.running),
                (FileStatus::Modified, "M", theme.waiting),
                (FileStatus::Deleted, "D", theme.error),
                (FileStatus::Renamed { from: "a".into() }, "R", theme.fg),
                (FileStatus::Untracked, "?", theme.dim),
            ];
            for (status, letter, fill) in old {
                assert_eq!(status_letter(&status), letter);
                assert_eq!(status_fill(&status, theme), fill, "{status:?}");
                assert_eq!(plate_ink(&status, theme), theme.ink_on(fill), "{status:?}");
            }
            let f = ChangedFile {
                path: "a".into(),
                status: FileStatus::Modified,
                insertions: 2,
                deletions: 0,
                binary: false,
            };
            assert_eq!(
                counts(&f, theme),
                [
                    ("+2".to_owned(), theme.running),
                    ("−0".to_owned(), theme.error)
                ]
            );
            let bin = ChangedFile { binary: true, ..f };
            assert_eq!(counts(&bin, theme), [("bin".to_owned(), theme.faint)]);
        }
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

    const FILE_H: f32 = 20.0;
    const ROW_H: f32 = 10.0;

    fn state(source: Arc<dyn DiffSource>) -> DiffState {
        crate::test_env::isolate_git();
        let mut s = DiffState::with_source(
            Jobs::new(Waker::noop()),
            PathBuf::from("/x"),
            "main".to_owned(),
            source,
        );
        s.set_metrics(FILE_H, ROW_H);
        s
    }

    /// Polls until `done` holds (30 s at most: a loaded machine can take seconds to start a
    /// job; it only matters when the test fails).
    fn until(s: &mut DiffState, done: impl Fn(&DiffState) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            s.poll();
            if done(s) {
                return;
            }
            assert!(Instant::now() < deadline, "not reached");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn add_doc(text: String) -> DiffDoc {
        DiffDoc::from_diff(FileDiff {
            hunks: vec![Hunk {
                old_start: 1,
                new_start: 1,
                lines: vec![Line {
                    kind: LineKind::Add,
                    text,
                }],
            }],
            ..FileDiff::default()
        })
    }

    fn modified(path: String) -> ChangedFile {
        ChangedFile {
            path,
            status: FileStatus::Modified,
            insertions: 1,
            deletions: 0,
            binary: false,
        }
    }

    fn doc_rows(s: &DiffState) -> Option<&DiffDoc> {
        match s.doc() {
            Doc::Ready { doc, .. } => Some(doc),
            _ => None,
        }
    }

    /// 200 files, instant diffs; the diff of `fNNN.rs` has one line `body of fNNN.rs`.
    struct Many;

    impl DiffSource for Many {
        fn files(&self, _: &Path) -> Result<Vec<ChangedFile>, String> {
            Ok((0..200).map(|i| modified(format!("f{i:03}.rs"))).collect())
        }

        fn diff(&self, _: &Path, file: &ChangedFile) -> Result<DiffDoc, String> {
            Ok(add_doc(format!("body of {}", file.path)))
        }
    }

    #[test]
    fn selecting_a_file_loads_its_diff() {
        let mut s = state(Arc::new(Many));
        assert!(matches!(s.files(), Files::Loading(_)));
        until(&mut s, |s| doc_rows(s).is_some());
        assert_eq!(s.selected(), 0);
        assert_eq!(s.list().len(), 200);
        assert!(matches!(&doc_rows(&s).unwrap().rows[1],
            Row::Line { text, .. } if text == "body of f000.rs"));
        s.step(1, 100.0);
        assert_eq!(s.selected(), 1);
        // The old diff stays until the poll swaps it for the new file's.
        assert_eq!(s.doc().path(), Some("f000.rs"));
        until(&mut s, |s| {
            s.doc().path() == Some("f001.rs") && doc_rows(s).is_some()
        });
        s.select(5);
        until(&mut s, |s| {
            s.doc().path() == Some("f005.rs") && doc_rows(s).is_some()
        });
        assert_eq!(s.scroll(), 0.0, "a new diff starts at the top");
    }

    #[test]
    fn the_selection_stays_in_view_down_to_the_last_of_200() {
        let mut s = state(Arc::new(Many));
        until(&mut s, |s| !s.list().is_empty());
        let view_h = 100.0;
        let mut offset = s.take_list_scroll_request().expect("initial offset");
        assert_eq!(offset, 0.0);
        for _ in 0..199 {
            s.step(1, view_h);
            if let Some(o) = s.take_list_scroll_request() {
                offset = o;
                s.report_list_scroll(o);
            }
        }
        assert_eq!(s.selected(), 199);
        // Rows are contiguous: the end of the list is exactly 200 rows down.
        assert_eq!(offset, 200.0 * FILE_H - view_h);
        for _ in 0..199 {
            s.step(-1, view_h);
            if let Some(o) = s.take_list_scroll_request() {
                s.report_list_scroll(o);
            }
        }
        assert_eq!((s.selected(), s.list_scroll()), (0, 0.0));
        // Clamped at both ends.
        s.step(-1, view_h);
        assert_eq!(s.selected(), 0);
    }

    #[test]
    fn j_and_k_scroll_by_rows_and_never_above_the_top() {
        let mut s = state(Arc::new(Many));
        s.scroll_rows(1.0);
        assert_eq!(s.take_scroll_request(), Some(SCROLL_ROWS * ROW_H));
        assert_eq!(s.take_scroll_request(), None, "taken once");
        s.report_scroll(SCROLL_ROWS * ROW_H);
        s.scroll_rows(-1.0);
        assert_eq!(s.take_scroll_request(), Some(0.0));
        s.report_scroll(0.0);
        s.scroll_rows(-1.0);
        assert_eq!(s.take_scroll_request(), Some(0.0));
        s.set_scroll(42.0);
        assert_eq!(
            s.scroll(),
            0.0,
            "an unmeasured request is not an offset yet"
        );
        assert_eq!(s.take_scroll_request(), Some(42.0));
    }

    #[test]
    fn refresh_reloads_and_keeps_the_selected_file() {
        let mut s = state(Arc::new(Many));
        until(&mut s, |s| doc_rows(s).is_some());
        s.select(7);
        until(&mut s, |s| {
            s.doc().path() == Some("f007.rs") && doc_rows(s).is_some()
        });
        let generation = s.generation();
        s.refresh();
        assert_eq!(s.generation(), generation + 1);
        assert!(matches!(s.files(), Files::Loading(_)) && matches!(s.doc(), Doc::None));
        until(&mut s, |s| doc_rows(s).is_some());
        assert_eq!(s.selected(), 7);
        assert_eq!(s.current().map(|f| f.path.as_str()), Some("f007.rs"));
    }

    /// A source whose calls wait for the test to let them go.
    struct Gated {
        files: Mutex<mpsc::Receiver<()>>,
        diff: Mutex<mpsc::Receiver<()>>,
    }

    impl DiffSource for Gated {
        fn files(&self, _: &Path) -> Result<Vec<ChangedFile>, String> {
            self.files.lock().unwrap().recv().unwrap();
            Ok(vec![modified("src/a.rs".into())])
        }

        fn diff(&self, _: &Path, _: &ChangedFile) -> Result<DiffDoc, String> {
            self.diff.lock().unwrap().recv().unwrap();
            Ok(add_doc("added".into()))
        }
    }

    #[test]
    fn git_work_never_runs_on_the_polling_thread() {
        let (files_tx, files_rx) = mpsc::channel();
        let (diff_tx, diff_rx) = mpsc::channel();
        let mut s = state(Arc::new(Gated {
            files: Mutex::new(files_rx),
            diff: Mutex::new(diff_rx),
        }));
        // The list job is blocked; polls still return at once and say so.
        let t0 = Instant::now();
        for _ in 0..5 {
            s.poll();
        }
        assert!(t0.elapsed() < Duration::from_secs(10), "polls blocked");
        assert!(matches!(s.files(), Files::Loading(_)));
        files_tx.send(()).unwrap();
        // Now the diff job is blocked: the list is up, the diff is loading.
        until(&mut s, |s| matches!(s.doc(), Doc::Loading { .. }));
        assert_eq!(s.list().len(), 1);
        diff_tx.send(()).unwrap();
        until(&mut s, |s| doc_rows(s).is_some());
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
        let mut s = state(rec.clone());
        // Wait until f000's diff job really is inside git (stuck at the gate): only then does
        // moving on leave a stale job behind.
        let deadline = Instant::now() + Duration::from_secs(30);
        while rec.calls.lock().unwrap().is_empty() {
            assert!(Instant::now() < deadline, "f000's diff never started");
            s.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        // f000's diff is stuck in git; the user moves on twice meanwhile.
        s.step(1, 100.0);
        s.poll();
        s.step(1, 100.0);
        s.poll();
        assert_eq!(s.selected(), 2);
        tx.send(()).unwrap();
        until(&mut s, |s| doc_rows(s).is_some());
        assert_eq!(s.doc().path(), Some("f002.rs"));
        assert_eq!(*rec.calls.lock().unwrap(), ["f000.rs", "f002.rs"]);
    }

    #[test]
    fn git_source_reads_staged_and_unstaged_hunks() {
        crate::test_env::isolate_git();
        let d = crate::test_env::tempdir();
        let p = d.path();
        let git = |args: &[&str]| {
            let st = Command::new("git")
                .current_dir(p)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .status()
                .expect("git");
            assert!(st.success(), "git {args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(p.join("a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", "init"]);
        std::fs::write(p.join("a.txt"), "ONE\n2\n3\n4\n5\n6\n7\n8\n9\n10\n").unwrap();
        git(&["add", "a.txt"]);
        std::fs::write(p.join("a.txt"), "ONE\n2\n3\n4\n5\n6\n7\n8\n9\nTEN\n").unwrap();
        let files = GitSource.files(p).expect("files");
        assert_eq!(files.len(), 1);
        let doc = GitSource.diff(p, &files[0]).expect("diff");
        let hunks = doc
            .rows
            .iter()
            .filter(|r| matches!(r, Row::Hunk(_)))
            .count();
        assert_eq!(hunks, 2, "one staged and one unstaged hunk: {:?}", doc.rows);
    }
}

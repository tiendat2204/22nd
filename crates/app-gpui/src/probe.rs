//! Owner probes for `scripts/shots.sh` and `scripts/idle.sh` (G11). Both are off unless their
//! variable is set, and neither changes what the app does:
//! - `TWENTY2ND_GPUI_PRINT_WINDOW=1`: one stdout line `window <name> <number>` when the main
//!   window or the Settings window opens. The number is AppKit's `windowNumber`, the
//!   CGWindowID that `screencapture -l` takes.
//! - `TWENTY2ND_GPUI_STATS=1`: one stderr line every 10 s with the render counters and the
//!   shell's render time over the last 10 s (`stats …`, see [`stats_line`]). While idle the
//!   counters stay flat.
//!
//! The render counters always count (one relaxed atomic add per render); only the timing and
//! the report need the variable.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use gpui::{App, Window};

/// Where a frame was rendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    /// The main window's root view (every frame of the main window).
    Root,
    /// The workspace shell (sidebar, bars, panes, status line).
    Shell,
    /// One terminal view.
    Terminal,
    /// The Settings window.
    Settings,
}

static ROOT: AtomicU64 = AtomicU64::new(0);
static SHELL: AtomicU64 = AtomicU64::new(0);
static TERMINAL: AtomicU64 = AtomicU64::new(0);
static SETTINGS: AtomicU64 = AtomicU64::new(0);
/// The shell's render times (µs) since the last report.
static SHELL_TIMES: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn counter(site: Site) -> &'static AtomicU64 {
    match site {
        Site::Root => &ROOT,
        Site::Shell => &SHELL,
        Site::Terminal => &TERMINAL,
        Site::Settings => &SETTINGS,
    }
}

/// One render at `site`.
pub fn count(site: Site) {
    counter(site).fetch_add(1, Ordering::Relaxed);
}

/// Renders so far, process-wide.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Renders {
    pub root: u64,
    pub shell: u64,
    pub terminal: u64,
    pub settings: u64,
}

pub fn renders() -> Renders {
    Renders {
        root: ROOT.load(Ordering::Relaxed),
        shell: SHELL.load(Ordering::Relaxed),
        terminal: TERMINAL.load(Ordering::Relaxed),
        settings: SETTINGS.load(Ordering::Relaxed),
    }
}

fn flag(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| v == "1")
}

/// `TWENTY2ND_GPUI_STATS=1`.
pub fn stats_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| flag("TWENTY2ND_GPUI_STATS"))
}

/// The start of a timed shell render (`None` while stats are off).
pub fn start() -> Option<Instant> {
    stats_on().then(Instant::now)
}

/// A shell render that began at `started` ended.
pub fn shell_rendered(started: Option<Instant>) {
    if let Some(t) = started {
        let us = u32::try_from(t.elapsed().as_micros()).unwrap_or(u32::MAX);
        let mut times = SHELL_TIMES.lock().unwrap_or_else(|e| e.into_inner());
        // Bounded: a 10 s window at 120 fps is 1200.
        if times.len() < 100_000 {
            times.push(us);
        }
    }
}

/// The `p`th percentile (0..=100) of sorted `v`.
fn percentile(v: &[u32], p: usize) -> u32 {
    if v.is_empty() {
        return 0;
    }
    v[((v.len() - 1) * p).div_ceil(100)]
}

/// The report line: `stats t=<s>s root=<n> shell=<n> terminal=<n> settings=<n>
/// shell_frames=<n> shell_us_p50=<n> shell_us_p95=<n> shell_us_max=<n>`; the counters are
/// totals, the shell figures cover the frames since the last line.
pub fn stats_line(since_start: Duration, r: Renders, mut times: Vec<u32>) -> String {
    times.sort_unstable();
    format!(
        "stats t={}s root={} shell={} terminal={} settings={} shell_frames={} shell_us_p50={} shell_us_p95={} shell_us_max={}",
        since_start.as_secs(),
        r.root,
        r.shell,
        r.terminal,
        r.settings,
        times.len(),
        percentile(&times, 50),
        percentile(&times, 95),
        times.last().copied().unwrap_or(0),
    )
}

/// Start the 10 s report when `TWENTY2ND_GPUI_STATS=1`.
pub fn install(cx: &mut App) {
    if !stats_on() {
        return;
    }
    let t0 = Instant::now();
    cx.spawn(async move |cx| loop {
        cx.background_executor()
            .timer(Duration::from_secs(10))
            .await;
        let times = std::mem::take(&mut *SHELL_TIMES.lock().unwrap_or_else(|e| e.into_inner()));
        eprintln!("{}", stats_line(t0.elapsed(), renders(), times));
    })
    .detach();
}

/// Print `window <name> <number>` when `TWENTY2ND_GPUI_PRINT_WINDOW=1`.
pub fn print_window(name: &str, window: &Window) {
    if !flag("TWENTY2ND_GPUI_PRINT_WINDOW") {
        return;
    }
    if let Some(n) = window_number(window) {
        use std::io::Write as _;
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "window {name} {n}");
        let _ = out.flush();
    }
}

/// AppKit's `windowNumber` of `window` (the CGWindowID).
#[cfg(target_os = "macos")]
pub fn window_number(window: &Window) -> Option<i64> {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(h) = handle.as_raw() else {
        return None;
    };
    let view = h.ns_view.as_ptr().cast::<AnyObject>();
    // SAFETY: `view` is gpui's live NSView for this window; called on the main thread.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        if ns_window.is_null() {
            return None;
        }
        let n: isize = msg_send![ns_window, windowNumber];
        Some(n as i64)
    }
}

#[cfg(not(target_os = "macos"))]
pub fn window_number(_: &Window) -> Option<i64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_line_reports_totals_and_percentiles() {
        let r = Renders {
            root: 7,
            shell: 6,
            terminal: 18,
            settings: 0,
        };
        let line = stats_line(Duration::from_secs(20), r, (1..=100).rev().collect());
        assert_eq!(
            line,
            "stats t=20s root=7 shell=6 terminal=18 settings=0 shell_frames=100 shell_us_p50=51 shell_us_p95=96 shell_us_max=100"
        );
        let idle = stats_line(Duration::from_secs(10), r, Vec::new());
        assert!(idle.ends_with("shell_frames=0 shell_us_p50=0 shell_us_p95=0 shell_us_max=0"));
    }

    #[test]
    fn counts_add_up() {
        let before = renders();
        count(Site::Settings);
        count(Site::Terminal);
        let after = renders();
        assert!(after.settings > before.settings);
        assert!(after.terminal > before.terminal);
    }
}

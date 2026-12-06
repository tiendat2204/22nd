//! Throwaway spike (W1 S0.1): one egui window, PowerShell over ConPTY (portable-pty), the
//! alacritty grid, a raw OSC 7 / 133 / 9;9 log, and key / IME event tracing. Not production code.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alacritty_terminal::event::{Event as TermEvent, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::{Color, Processor, StdSyncHandler};
use eframe::egui;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

const PLEX_MONO: &[u8] =
    include_bytes!("../../../crates/design/assets/fonts/IBMPlexMono-Regular.ttf");
const FONT_SIZE: f32 = 15.0;
const MAX_OSC_LOG: usize = 300;
const MAX_KEY_LOG: usize = 10;

/// Inline copy of the T2 integration script (PowerShell 5.1 and 7). It never loads `$PROFILE`
/// (PowerShell does that itself before `-EncodedCommand`), writes no files and binds no keys.
const PS_SCRIPT: &str = r#"[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$global:__22nd_first = $true
$global:__22nd_prompt = $function:prompt
function global:prompt {
    $ok = $?
    $code = $global:LASTEXITCODE
    $esc = [char]27
    $bel = [char]7
    $out = ''
    if (-not $global:__22nd_first) {
        $exit = 0
        if (-not $ok) {
            if ($code -is [int] -and $code -ne 0) { $exit = $code } else { $exit = 1 }
        }
        $out += "${esc}]133;D;${exit}${bel}"
    }
    $global:__22nd_first = $false
    $loc = $executionContext.SessionState.Path.CurrentLocation
    if ($loc.Provider.Name -eq 'FileSystem') {
        $segs = $loc.ProviderPath.Replace('\', '/') -split '/'
        $enc = ($segs | ForEach-Object {
            if ($_ -match '^[A-Za-z]:$') { $_ } else { [Uri]::EscapeDataString($_) }
        }) -join '/'
        if (-not $enc.StartsWith('/')) { $enc = '/' + $enc }
        $out += "${esc}]7;file://${env:COMPUTERNAME}${enc}${bel}"
    }
    $out += "${esc}]133;A${bel}"
    $text = $null
    if ($global:__22nd_prompt) { $text = & $global:__22nd_prompt }
    if (-not $text) { $text = 'PS ' + $loc.Path + '> ' }
    $out += $text
    $out += "${esc}]133;B${bel}"
    $global:LASTEXITCODE = $code
    $out
}
"#;

/// Base64 of the UTF-16LE bytes, what `-EncodedCommand` expects.
fn encode_command(script: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// `pwsh.exe` from rooted PATH entries (zero-byte Store alias stubs skipped), else System32 Windows PowerShell.
fn choose_shell() -> String {
    let name = if cfg!(windows) { "pwsh.exe" } else { "pwsh" };
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            // Rooted entries only: a relative or empty PATH entry would resolve against the cwd.
            if !dir.is_absolute() {
                continue;
            }
            let cand = dir.join(name);
            if std::fs::metadata(&cand).is_ok_and(|m| m.is_file() && m.len() > 0) {
                return cand.to_string_lossy().into_owned();
            }
        }
    }
    let root = std::env::var("SystemRoot")
        .ok()
        .filter(|r| std::path::Path::new(r).is_absolute())
        .unwrap_or_else(|| r"C:\Windows".to_owned());
    format!(r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe")
}

/// Incremental scanner for OSC 7 / 133 / 9;9 over the raw byte stream (BEL or ST terminated).
#[derive(Default)]
struct OscScanner {
    state: ScanState,
    buf: Vec<u8>,
}

#[derive(Default, PartialEq)]
enum ScanState {
    #[default]
    Ground,
    Esc,
    Osc,
    OscEsc,
}

impl OscScanner {
    fn feed(&mut self, data: &[u8], found: &mut Vec<String>) {
        for &b in data {
            match self.state {
                ScanState::Ground => {
                    if b == 0x1b {
                        self.state = ScanState::Esc;
                    }
                }
                ScanState::Esc => {
                    if b == b']' {
                        self.buf.clear();
                        self.state = ScanState::Osc;
                    } else {
                        self.state = if b == 0x1b {
                            ScanState::Esc
                        } else {
                            ScanState::Ground
                        };
                    }
                }
                ScanState::Osc => match b {
                    0x07 => self.finish(found),
                    0x1b => self.state = ScanState::OscEsc,
                    _ => {
                        if self.buf.len() < 4096 {
                            self.buf.push(b);
                        }
                    }
                },
                ScanState::OscEsc => {
                    if b == b'\\' {
                        self.finish(found);
                    } else {
                        self.state = ScanState::Ground;
                    }
                }
            }
        }
    }

    fn finish(&mut self, found: &mut Vec<String>) {
        self.state = ScanState::Ground;
        let s = String::from_utf8_lossy(&self.buf).into_owned();
        if s.starts_with("7;") || s.starts_with("133;") || s.starts_with("9;9;") {
            found.push(s.chars().flat_map(char::escape_default).collect());
        }
    }
}

type SharedWriter = Arc<Mutex<Option<Box<dyn Write + Send>>>>;

fn lock(w: &SharedWriter) -> std::sync::MutexGuard<'_, Option<Box<dyn Write + Send>>> {
    w.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Answers the emulator's own replies (cursor-position report `ESC[6n` from ConPTY, DA, ...)
/// by writing them back to the PTY.
struct PtyListener(SharedWriter);

impl EventListener for PtyListener {
    fn send_event(&self, event: TermEvent) {
        if let TermEvent::PtyWrite(text) = event {
            if let Some(w) = lock(&self.0).as_mut() {
                let _ = w.write_all(text.as_bytes());
                let _ = w.flush();
            }
        }
    }
}

struct Dims {
    cols: usize,
    rows: usize,
}

impl Dimensions for Dims {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

const ANSI: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (205, 49, 49),
    (13, 188, 121),
    (229, 229, 16),
    (36, 114, 200),
    (188, 63, 188),
    (17, 168, 205),
    (229, 229, 229),
    (102, 102, 102),
    (241, 76, 76),
    (35, 209, 139),
    (245, 245, 67),
    (59, 142, 234),
    (214, 112, 214),
    (41, 184, 219),
    (255, 255, 255),
];
const DEFAULT_FG: egui::Color32 = egui::Color32::from_rgb(220, 220, 220);
const DEFAULT_BG: egui::Color32 = egui::Color32::from_rgb(24, 24, 27);

fn indexed(i: usize) -> egui::Color32 {
    match i {
        0..=15 => {
            let (r, g, b) = ANSI[i];
            egui::Color32::from_rgb(r, g, b)
        }
        16..=231 => {
            let n = i - 16;
            let lv = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
            egui::Color32::from_rgb(lv(n / 36), lv(n / 6 % 6), lv(n % 6))
        }
        _ => {
            let v = (8 + (i.min(255) - 232) * 10) as u8;
            egui::Color32::from_rgb(v, v, v)
        }
    }
}

fn resolve(c: Color, fg: bool) -> egui::Color32 {
    match c {
        Color::Spec(rgb) => egui::Color32::from_rgb(rgb.r, rgb.g, rgb.b),
        Color::Indexed(i) => indexed(usize::from(i)),
        Color::Named(n) => match n as usize {
            i @ 0..=15 => indexed(i),
            i @ 259..=266 => indexed(i - 259).gamma_multiply(0.66),
            257 => DEFAULT_BG,
            _ if fg => DEFAULT_FG,
            _ => DEFAULT_BG,
        },
    }
}

struct Spike {
    term: Term<PtyListener>,
    parser: Processor<StdSyncHandler>,
    scanner: OscScanner,
    rx: Receiver<Vec<u8>>,
    writer: SharedWriter,
    master: Option<Box<dyn MasterPty + Send>>,
    child: Option<Box<dyn Child + Send + Sync>>,
    cols: u16,
    rows: u16,
    osc_log: VecDeque<String>,
    osc_count: u64,
    key_log: VecDeque<String>,
    preedit: String,
    shell: String,
    error: Option<String>,
}

impl Spike {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("plex".into(), egui::FontData::from_static(PLEX_MONO).into());
        for fam in [egui::FontFamily::Monospace, egui::FontFamily::Proportional] {
            fonts
                .families
                .entry(fam)
                .or_default()
                .insert(0, "plex".into());
        }
        cc.egui_ctx.set_fonts(fonts);

        let (cols, rows) = (100u16, 30u16);
        let writer: SharedWriter = Arc::new(Mutex::new(None));
        let shell = choose_shell();
        let (tx, rx) = channel::<Vec<u8>>();
        let mut me = Spike {
            term: Term::new(
                Config::default(),
                &Dims {
                    cols: cols.into(),
                    rows: rows.into(),
                },
                PtyListener(writer.clone()),
            ),
            parser: Processor::new(),
            scanner: OscScanner::default(),
            rx,
            writer,
            master: None,
            child: None,
            cols,
            rows,
            osc_log: VecDeque::new(),
            osc_count: 0,
            key_log: VecDeque::new(),
            preedit: String::new(),
            shell: shell.clone(),
            error: None,
        };
        match spawn(&shell, cols, rows) {
            Ok((master, child, mut reader, w)) => {
                let ctx = cc.egui_ctx.clone();
                std::thread::spawn(move || {
                    let mut buf = [0u8; 8192];
                    while let Ok(n) = reader.read(&mut buf) {
                        if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                });
                me.master = Some(master);
                me.child = Some(child);
                *lock(&me.writer) = Some(w);
            }
            Err(e) => me.error = Some(format!("spawn {shell}: {e}")),
        }
        me
    }

    fn send(&mut self, bytes: &[u8]) {
        if let Some(w) = lock(&self.writer).as_mut() {
            let _ = w.write_all(bytes);
            let _ = w.flush();
        }
    }

    fn log_key(&mut self, line: String) {
        self.key_log.push_front(line);
        self.key_log.truncate(MAX_KEY_LOG);
    }

    fn pump(&mut self) {
        let mut found = Vec::new();
        while let Ok(chunk) = self.rx.try_recv() {
            self.scanner.feed(&chunk, &mut found);
            self.parser.advance(&mut self.term, &chunk);
        }
        for f in found {
            self.osc_count += 1;
            self.osc_log
                .push_front(format!("#{} ESC]{f}", self.osc_count));
        }
        self.osc_log.truncate(MAX_OSC_LOG);
    }

    // Enabled/Disabled are deprecated in egui 0.38 (never emitted) but logged in case they are.
    #[allow(deprecated)]
    fn handle_events(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Text(t) => {
                    self.log_key(format!("Text {t:?}"));
                    self.send(t.as_bytes());
                }
                egui::Event::Copy => {
                    // egui-winit turns Ctrl+C into Copy and emits no Key event.
                    self.log_key("Copy (Ctrl+C) -> 0x03".to_owned());
                    self.send(&[0x03]);
                }
                egui::Event::Cut => {
                    self.log_key("Cut (Ctrl+X) -> 0x18".to_owned());
                    self.send(&[0x18]);
                }
                egui::Event::Paste(t) => {
                    self.log_key(format!("Paste {} chars", t.chars().count()));
                    self.send(t.as_bytes());
                }
                egui::Event::Ime(egui::ImeEvent::Enabled) => self.log_key("IME enabled".to_owned()),
                egui::Event::Ime(egui::ImeEvent::Disabled) => {
                    self.log_key("IME disabled".to_owned());
                }
                egui::Event::Ime(egui::ImeEvent::Commit(t)) => {
                    self.log_key(format!("IME commit {t:?}"));
                    self.preedit.clear();
                    self.send(t.as_bytes());
                }
                egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                    self.log_key(format!("IME preedit {text:?}"));
                    self.preedit = text;
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    repeat,
                    ..
                } => {
                    self.log_key(format!(
                        "Key {key:?} ctrl={} alt={} shift={} cmd={} repeat={repeat}",
                        modifiers.ctrl, modifiers.alt, modifiers.shift, modifiers.command
                    ));
                    if let Some(bytes) = key_bytes(key, modifiers) {
                        self.send(&bytes);
                    }
                }
                _ => {}
            }
        }
    }

    fn resize_if_needed(&mut self, cols: u16, rows: u16) {
        if (cols, rows) == (self.cols, self.rows) || cols < 2 || rows < 1 {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.term.resize(Dims {
            cols: cols.into(),
            rows: rows.into(),
        });
        if let Some(m) = &self.master {
            let _ = m.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }

    fn draw_grid(&self, ui: &egui::Ui, rect: egui::Rect, cell: egui::Vec2) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, DEFAULT_BG);
        let font = egui::FontId::monospace(FONT_SIZE);
        let content = self.term.renderable_content();
        let cursor = content.cursor.point;
        for item in content.display_iter {
            let cell_ref = item.cell;
            if cell_ref.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let Point {
                line: Line(row),
                column: Column(col),
            } = item.point;
            let Ok(row) = usize::try_from(row) else {
                continue;
            };
            let pos = rect.min + egui::vec2(col as f32 * cell.x, row as f32 * cell.y);
            let (mut fg, mut bg) = (resolve(cell_ref.fg, true), resolve(cell_ref.bg, false));
            if cell_ref.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            let width = if cell_ref.flags.contains(Flags::WIDE_CHAR) {
                2.0
            } else {
                1.0
            };
            let r = egui::Rect::from_min_size(pos, egui::vec2(cell.x * width, cell.y));
            if bg != DEFAULT_BG {
                painter.rect_filled(r, 0.0, bg);
            }
            if item.point.line == cursor.line && item.point.column == cursor.column {
                painter.rect_stroke(
                    r,
                    0.0,
                    egui::Stroke::new(1.0, egui::Color32::WHITE),
                    egui::StrokeKind::Inside,
                );
            }
            let ch = cell_ref.c;
            if ch != ' ' && !cell_ref.flags.contains(Flags::HIDDEN) {
                // Base char plus combining marks (decomposed Vietnamese, e + U+0323).
                let mut text = String::from(ch);
                if let Some(marks) = cell_ref.zerowidth() {
                    text.extend(marks);
                }
                painter.text(pos, egui::Align2::LEFT_TOP, text, font.clone(), fg);
                if cell_ref.flags.contains(Flags::UNDERLINE) {
                    painter.hline(r.x_range(), r.bottom() - 1.0, egui::Stroke::new(1.0, fg));
                }
            }
        }
        // Preedit (IME composition) is shown locally at the cursor, never sent to the PTY.
        if !self.preedit.is_empty() {
            let col = cursor.column.0;
            let row = usize::try_from(cursor.line.0).unwrap_or(0);
            let pos = rect.min + egui::vec2(col as f32 * cell.x, row as f32 * cell.y);
            let galley = painter.layout_no_wrap(self.preedit.clone(), font, egui::Color32::YELLOW);
            let bg = egui::Rect::from_min_size(pos, galley.size());
            painter.rect_filled(bg, 0.0, egui::Color32::from_rgb(60, 60, 20));
            painter.hline(
                bg.x_range(),
                bg.bottom() - 1.0,
                egui::Stroke::new(1.0, egui::Color32::YELLOW),
            );
            painter.galley(pos, galley, egui::Color32::YELLOW);
        }
    }
}

type Spawned = (
    Box<dyn MasterPty + Send>,
    Box<dyn Child + Send + Sync>,
    Box<dyn Read + Send>,
    Box<dyn Write + Send>,
);

fn fmt_err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

fn spawn(shell: &str, cols: u16, rows: u16) -> Result<Spawned, String> {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(fmt_err)?;
    let mut cmd = CommandBuilder::new(shell);
    cmd.args([
        "-NoLogo",
        "-NoExit",
        "-EncodedCommand",
        &encode_command(PS_SCRIPT),
    ]);
    cmd.env("TERM_PROGRAM", "22nd");
    cmd.env("COLORTERM", "truecolor");
    let child = pair.slave.spawn_command(cmd).map_err(fmt_err)?;
    drop(pair.slave);
    let reader = pair.master.try_clone_reader().map_err(fmt_err)?;
    let writer = pair.master.take_writer().map_err(fmt_err)?;
    Ok((pair.master, child, reader, writer))
}

fn key_bytes(key: egui::Key, m: egui::Modifiers) -> Option<Vec<u8>> {
    use egui::Key;
    let seq: &[u8] = match key {
        Key::Enter => b"\r",
        Key::Backspace => &[0x7f],
        Key::Tab => b"\t",
        Key::Escape => &[0x1b],
        Key::ArrowUp => b"\x1b[A",
        Key::ArrowDown => b"\x1b[B",
        Key::ArrowRight => b"\x1b[C",
        Key::ArrowLeft => b"\x1b[D",
        Key::Home => b"\x1b[H",
        Key::End => b"\x1b[F",
        Key::Delete => b"\x1b[3~",
        _ => {
            // Ctrl+letter -> control byte. Ctrl+V is left to egui's Paste event.
            if m.ctrl && !m.alt && key != Key::V {
                let name = key.name();
                let mut chars = name.chars();
                if let (Some(c), None) = (chars.next(), chars.next()) {
                    if c.is_ascii_alphabetic() {
                        return Some(vec![c.to_ascii_uppercase() as u8 - b'A' + 1]);
                    }
                }
            }
            return None;
        }
    };
    Some(seq.to_vec())
}

impl eframe::App for Spike {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.pump();
        ctx.request_repaint_after(Duration::from_millis(250));

        egui::Panel::right("debug")
            .default_size(380.0)
            .show(ui, |ui| {
                ui.heading("Debug");
                ui.monospace(format!("shell: {}", self.shell));
                ui.monospace(format!(
                    "ConPTY size: {} cols x {} rows",
                    self.cols, self.rows
                ));
                if let Some(e) = &self.error {
                    ui.colored_label(egui::Color32::LIGHT_RED, e);
                }
                if let Some(child) = &mut self.child {
                    if let Ok(Some(status)) = child.try_wait() {
                        ui.colored_label(
                            egui::Color32::YELLOW,
                            format!("shell exited: {status:?}"),
                        );
                    }
                }
                ui.separator();
                ui.label("Last key / IME events (newest first)");
                for l in &self.key_log {
                    ui.monospace(l);
                }
                ui.separator();
                ui.label(format!(
                    "OSC 7 / 133 / 9;9 seen: {} (newest first)",
                    self.osc_count
                ));
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for l in &self.osc_log {
                        ui.add(egui::Label::new(egui::RichText::new(l).monospace()).wrap());
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let rect = ui.available_rect_before_wrap();
                let id = ui.make_persistent_id("term");
                let resp = ui.interact(rect, id, egui::Sense::click());
                ctx.memory_mut(|m| {
                    m.request_focus(id);
                    m.set_focus_lock_filter(
                        id,
                        egui::EventFilter {
                            tab: true,
                            horizontal_arrows: true,
                            vertical_arrows: true,
                            escape: true,
                        },
                    );
                });
                let _ = resp;

                let probe = ui.painter().layout_no_wrap(
                    "M".into(),
                    egui::FontId::monospace(FONT_SIZE),
                    DEFAULT_FG,
                );
                let cell = probe.size();
                let cols = (rect.width() / cell.x).floor().max(2.0) as u16;
                let rows = (rect.height() / cell.y).floor().max(1.0) as u16;
                self.resize_if_needed(cols, rows);
                self.handle_events(&ctx);
                self.draw_grid(ui, rect, cell);

                let cursor = self.term.renderable_content().cursor.point;
                let cpos = rect.min
                    + egui::vec2(
                        cursor.column.0 as f32 * cell.x,
                        usize::try_from(cursor.line.0).unwrap_or(0) as f32 * cell.y,
                    );
                let cursor_rect = egui::Rect::from_min_size(cpos, egui::vec2(1.0, cell.y));
                ctx.output_mut(|o| {
                    o.ime = Some(egui::output::IMEOutput {
                        purpose: egui::IMEPurpose::Terminal,
                        rect,
                        cursor_rect,
                        should_interrupt_composition: false,
                    });
                });
            });
    }

    fn on_exit(&mut self) {
        if let Some(c) = &mut self.child {
            let _ = c.kill();
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("22nd win-conpty spike")
            .with_inner_size([1200.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native(
        "22nd win-conpty spike",
        options,
        Box::new(|cc| Ok(Box::new(Spike::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn encode_known_vector() {
        assert_eq!(super::encode_command("dir"), "ZABpAHIA");
    }
}

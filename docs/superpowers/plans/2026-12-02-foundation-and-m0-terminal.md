# 22nd: Foundation + M0 Terminal Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A public repo `tiendat2204/22nd` with a Rust workspace and one egui window that runs a real login shell (and `claude` inside it) well enough to decide go/no-go on approach A.

**Architecture:** Workspace with two crates. `twenty2nd-term` (library) owns a PTY plus an `alacritty_terminal::Term` and exposes a plain `Screen` snapshot and an input encoder, with no egui dependency so it is unit-testable and reusable by the future daemon (M1). `twenty2nd` (binary named `22nd`) is the eframe app that draws a `Screen` and forwards input. No daemon yet; M1 splits the PTY side out.

**Tech Stack:** Rust stable (rustup), eframe/egui 0.38, alacritty_terminal 0.26, portable-pty 0.9, anyhow 1. Font: IBM Plex Mono (SIL OFL), bundled.

**Spec:** `docs/superpowers/specs/2026-12-02-22nd-design.md`

## Global Constraints

- macOS arm64 only. No webview/Chromium in any form.
- Package names cannot start with a digit: packages are `twenty2nd` and `twenty2nd-term`; the binary is `22nd` via `[[bin]] name = "22nd"`. Task 1 verifies this.
- License MIT. README states "Inspired by Orca (stablyai/orca, MIT)". No code, logo, icon or name copied from Orca.
- Colours (dark): background `#09090b`, text `#fafafa`, dim `#a1a1aa`, faint `#71717a`, surface `#27272a`. No rounded corners anywhere.
- Never log, print or commit agent credentials or tokens.
- Do not install anything system-wide besides rustup without asking the owner.

## Review Focus

1. Vietnamese typing through macOS IME (Telex/VNI): composed text must arrive once, in order, with no stray preedit characters. Test in Task 3 (`ime_commit_emits_text_once`) plus manual check in Task 5.
2. Full-screen TUIs (`claude`, `vim`) use the alternate screen and application-cursor mode: arrows must send `ESC O A` in that mode, and leaving the TUI restores the prior screen. Tests in Task 2 (`alt_screen_round_trip`) and Task 3 (`arrows_respect_app_cursor_mode`).
3. Wide characters (CJK, emoji) occupy two cells; the next glyph must not overlap. Test in Task 2 (`wide_char_takes_two_cells`).
4. Shell exits (`exit`, Ctrl+D): no panic, window shows an "exited" state. Test in Task 2 (`exit_is_reported`).
5. Output floods (`yes | head -200000`, big `cat`): UI stays responsive; the reader never blocks the UI thread. Test in Task 2 (`flood_does_not_block`) plus manual check in Task 5.

---

### Task 1: Toolchain, workspace, public repo

**Files:**
- Create: `Cargo.toml` (workspace), `crates/term/Cargo.toml`, `crates/term/src/lib.rs`, `crates/app/Cargo.toml`, `crates/app/src/main.rs`, `LICENSE`, `README.md`, `.gitignore`, `rust-toolchain.toml`, `.github/workflows/ci.yml`

**Interfaces:**
- Produces: package `twenty2nd-term` (lib name `twenty2nd_term`), package `twenty2nd` with binary `22nd`.

- [ ] **Step 1: Install rustup stable** (owner already approved "làm đi")
  Run: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal -c clippy,rustfmt` then `source ~/.cargo/env && cargo --version`
  Expected: prints `cargo 1.x`.
- [ ] **Step 2: Verify the naming constraint**
  Run in a temp dir: `cargo new 22nd` → expect an error about a leading digit. Then confirm a package `twenty2nd` with `[[bin]] name = "22nd"` builds and produces `target/debug/22nd`. If `cargo new 22nd` succeeds, keep the plan's names anyway (consistency) and note it in the README.
- [ ] **Step 3: Create the workspace** with `resolver = "2"`, `rust-toolchain.toml` pinning `stable`, the two crates above, deps pinned to the versions in Tech Stack. `main.rs` opens an empty eframe window titled `22nd` with background `#09090b`.
- [ ] **Step 4: Build and run**
  Run: `cargo build && cargo test`
  Expected: build succeeds, 0 tests, window opens with `cargo run -p twenty2nd` (close it by hand).
- [ ] **Step 5: README, LICENSE (MIT, holder "Tien Dat", year 2026), .gitignore (`/target`), CI** running `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` on `macos-14`. README: one-paragraph description, "Inspired by Orca (stablyai/orca, MIT)", status "M0: terminal spike", build steps.
- [ ] **Step 6: Commit and publish**
  ```bash
  git init -b main && git add -A && git commit -m "chore: bootstrap 22nd workspace"
  gh repo create tiendat2204/22nd --public --source . --push --description "Lightweight native workspace for coding agents. Rust + egui. Inspired by Orca."
  ```
  Expected: repo URL printed; CI run starts and passes.

### Task 2: PTY session and screen snapshot (`twenty2nd-term`)

**Files:**
- Create: `crates/term/src/session.rs`, `crates/term/src/screen.rs`, `crates/term/tests/session.rs`
- Modify: `crates/term/src/lib.rs` (re-exports)

**Interfaces:**
- Produces:
  - `pub struct Size { pub cols: u16, pub rows: u16 }`
  - `pub struct Cell { pub ch: char, pub fg: Rgb, pub bg: Rgb, pub bold: bool, pub italic: bool, pub underline: bool, pub inverse: bool, pub wide: bool, pub wide_spacer: bool }`, `pub struct Rgb(pub u8, pub u8, pub u8)`
  - `pub struct Screen { pub size: Size, pub cells: Vec<Cell> /* row-major */, pub cursor: (u16, u16), pub cursor_visible: bool, pub app_cursor: bool, pub alt_screen: bool, pub display_offset: usize }`
  - `pub struct Session` with `Session::spawn(cmd: CommandSpec, size: Size) -> anyhow::Result<Session>`, `fn write(&self, bytes: &[u8]) -> anyhow::Result<()>`, `fn resize(&self, size: Size) -> anyhow::Result<()>`, `fn screen(&self) -> Screen`, `fn scroll(&self, lines: i32)`, `fn exited(&self) -> Option<i32>`, `fn set_wakeup(&self, f: Box<dyn Fn() + Send + Sync>)`
  - `pub struct CommandSpec { pub program: String, pub args: Vec<String>, pub cwd: Option<PathBuf>, pub env: Vec<(String, String)> }` with `CommandSpec::login_shell()` (uses `$SHELL`, falls back to `/bin/zsh`, arg `-l`)
  - Palette: default fg `#fafafa`, default bg `#09090b`; ANSI 16 colours are the implementer's choice but must be readable on `#09090b`.

Approach: a reader thread reads the PTY master and feeds `alacritty_terminal::vte::ansi::Processor` into `Term<EventProxy>` behind `Arc<Mutex<_>>`; after each read it calls the wakeup callback. PTY writes requested by the terminal (e.g. device-attribute replies) go back through the writer. `TERM=xterm-256color`, `COLORTERM=truecolor`, `LANG` inherited (fallback `en_US.UTF-8`).

- [ ] **Step 1: Write failing tests** in `crates/term/tests/session.rs` (helper `wait_for(&s, |scr| ..., 3s)` polls `screen()`):
  - `echo_appears`: spawn `/bin/sh -c "printf hello"` at 80x24 → row 0 text starts with `hello`.
  - `sgr_red_foreground`: `printf '\033[31mR'` → cell `R` has `fg != default fg` and equals palette red.
  - `vietnamese_utf8`: `printf 'Tiếng Việt'` → row 0 text starts with `Tiếng Việt`.
  - `wide_char_takes_two_cells`: `printf '中a'` → cell 0 `wide == true`, cell 1 `wide_spacer == true`, cell 2 `ch == 'a'`.
  - `alt_screen_round_trip`: spawn `/bin/sh -c "printf 'base\033[?1049hALT'; sleep 1; printf '\033[?1049l'; sleep 5"` → first wait for `alt_screen == true` and row 0 starting `ALT`; then wait for `alt_screen == false` and row 0 starting `base`.
  - `app_cursor_flag`: `printf '\033[?1h'` → `screen().app_cursor == true`.
  - `resize_changes_size`: spawn login shell at 80x24, `resize(Size{cols:100, rows:30})` → `screen().size` is 100x30 and `stty size` output contains `30 100`.
  - `exit_is_reported`: spawn `/bin/sh -c "exit 3"` → `exited() == Some(3)` within 3s, no panic.
  - `flood_does_not_block`: spawn `/bin/sh -c "yes | head -200000"`; while it runs, 50 calls to `screen()` each return in < 50 ms.
- [ ] **Step 2: Run, expect compile failure**
  Run: `cargo test -p twenty2nd-term`
  Expected: FAIL, `Session` not found.
- [ ] **Step 3: Implement** `session.rs` and `screen.rs` per Interfaces.
- [ ] **Step 4: Run tests**
  Run: `cargo test -p twenty2nd-term`
  Expected: 9 passed.
- [ ] **Step 5: Commit** `feat(term): PTY session with alacritty_terminal screen snapshot`

### Task 3: Input encoding (`twenty2nd-term`)

**Files:**
- Create: `crates/term/src/input.rs`, tests inline in `#[cfg(test)] mod tests`
- Modify: `crates/term/src/lib.rs`

**Interfaces:**
- Produces: `pub enum Key { Char(char), Enter, Backspace, Tab, Escape, Up, Down, Left, Right, Home, End, PageUp, PageDown, Delete }`, `pub struct Mods { pub ctrl: bool, pub alt: bool, pub shift: bool }`, `pub fn encode_key(key: Key, mods: Mods, app_cursor: bool) -> Vec<u8>`, `pub fn encode_text(text: &str) -> Vec<u8>`, `pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8>`.
- egui-free: the app maps egui events to `Key`/`Mods`.

- [ ] **Step 1: Write failing tests:**
  - `enter_is_cr`: `encode_key(Enter, none, false) == b"\r"`.
  - `backspace_is_del`: `== b"\x7f"`.
  - `ctrl_c`: `encode_key(Char('c'), ctrl, false) == b"\x03"`.
  - `alt_is_esc_prefix`: `encode_key(Char('b'), alt, false) == b"\x1bb"`.
  - `arrows_respect_app_cursor_mode`: `Up` with `app_cursor=false` → `b"\x1b[A"`; with `true` → `b"\x1bOA"`.
  - `shift_tab`: `encode_key(Tab, shift, false) == b"\x1b[Z"`.
  - `ime_commit_emits_text_once`: `encode_text("ệ") == "ệ".as_bytes()`.
  - `bracketed_paste`: `encode_paste("a\nb", true) == b"\x1b[200~a\nb\x1b[201~"`; with `false` → `b"a\rb"`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd-term input`
- [ ] **Step 3: Implement** `input.rs`. Also add `pub bracketed_paste: bool` to `Screen` (from the term mode) so the app can pick the paste encoding; update Task 2's snapshot code.
- [ ] **Step 4: Run, expect 8 new tests PASS** and Task 2's tests still pass.
- [ ] **Step 5: Commit** `feat(term): key, text and paste encoding`

### Task 4: Terminal widget in egui (`twenty2nd`)

**Files:**
- Create: `crates/app/src/terminal_view.rs`, `crates/app/src/theme.rs`, `crates/app/assets/fonts/IBMPlexMono-Regular.ttf`, `crates/app/assets/fonts/IBMPlexMono-Bold.ttf`, `crates/app/assets/fonts/OFL.txt`
- Modify: `crates/app/src/main.rs`

**Interfaces:**
- Consumes: `Session`, `Screen`, `Size`, `Cell` from Task 2; `encode_*`, `Key`, `Mods` from Task 3.
- Produces: `pub fn grid_size(available: egui::Vec2, cell: egui::Vec2) -> Size` (floor, min 2x1); `pub struct TerminalView { session: Session, last_size: Size }` with `fn ui(&mut self, ui: &mut egui::Ui)`; `theme.rs` constants `BG`, `FG`, `DIM`, `FAINT`, `SURFACE` with the Global Constraints values; `pub fn install_fonts(ctx: &egui::Context)` registering Plex Mono as the monospace family.

- [ ] **Step 1: Write failing tests** for `grid_size` in `terminal_view.rs`: `(800,480)` with cell `(8,16)` → `Size{cols:100, rows:30}`; `(803,479)` → `100x29`; `(5,5)` → `2x1`.
- [ ] **Step 2: Run, expect FAIL.** `cargo test -p twenty2nd`
- [ ] **Step 3: Implement.** Download IBM Plex Mono Regular/Bold TTF and OFL.txt from the IBM/plex GitHub release. Measure cell size from the font. Each frame: compute `grid_size`, call `session.resize` only when it changed; paint background runs per row, then glyphs, then a block cursor (filled `FG` rect, glyph under it drawn in `BG`); honour `inverse`, `bold`, `wide`. Map egui `Event::Key` → `encode_key`, `Event::Text` and `Event::Ime(ImeEvent::Commit)` → `encode_text`, `Event::Paste` → `encode_paste`, Cmd+C/Cmd+V left to egui defaults. Mouse wheel → `session.scroll`. `session.set_wakeup` calls `ctx.request_repaint()`. Request IME with `ctx.output_mut(|o| o.ime = ...)` at the cursor rect so the macOS candidate window sits at the cursor.
- [ ] **Step 4: Run tests, expect PASS;** `cargo clippy -- -D warnings` clean.
- [ ] **Step 5: Commit** `feat(app): egui terminal view with Plex Mono and portfolio palette`

### Task 5: M0 go/no-go run and report

**Files:**
- Create: `docs/m0-report.md`
- Modify: `crates/app/src/main.rs` (window starts `CommandSpec::login_shell()` in `$HOME`, shows "process exited (code N)" in `DIM` when `exited()` is `Some`), `README.md` (status line)

- [ ] **Step 1: Build release:** `cargo build --release -p twenty2nd`. Expected: `target/release/22nd` exists.
- [ ] **Step 2: Manual checklist** (owner runs, or implementer runs and owner confirms), record pass/fail per line in `docs/m0-report.md`:
  1. zsh prompt renders with correct colours.
  2. `claude` starts, its UI is intact, arrow keys move in its menus, Ctrl+C works.
  3. Typing Vietnamese with macOS Telex: `Tiếng Việt có dấu` appears exactly once, correct.
  4. `vim`: open, edit, `:q` restores previous screen.
  5. Resize window: shell reflows, `tput cols` matches.
  6. `yes | head -200000`: window stays responsive.
  7. Scroll back with the wheel after a long output.
  8. Paste multi-line text into `cat`.
  9. `exit`: "process exited" shown, no crash.
- [ ] **Step 3: Measure RAM:** with the app idle at a zsh prompt, `ps -o rss= -p $(pgrep -x 22nd)` → record MB. Target guide from spec: ≤ 150 MB total later with daemon and 3 terminals.
- [ ] **Step 4: Write verdict** in `docs/m0-report.md`: GO if items 1-3 and 6 pass; otherwise NO-GO with what failed.
- [ ] **Step 5: Commit and push** `docs: M0 terminal spike report` then `git push`. Expected: CI green.

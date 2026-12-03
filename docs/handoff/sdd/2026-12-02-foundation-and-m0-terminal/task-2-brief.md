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


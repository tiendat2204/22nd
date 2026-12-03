# Task 4 report: Terminal widget in egui

Status: DONE. Commit `cf6d040 feat(app): egui terminal view with Plex Mono and portfolio palette` on `m0-terminal` (not pushed).

## What was implemented

- `crates/app/src/theme.rs`: `BG #09090b`, `FG #fafafa`, `DIM #a1a1aa`, `FAINT #71717a`, `SURFACE #27272a` as `Color32`. `install_fonts(ctx)` registers IBM Plex Mono Regular as the first `FontFamily::Monospace` font and Plex Mono Bold as `FontFamily::Name("plex-mono-bold")`. Both fall back to egui's default monospace fonts. Fonts are embedded with `include_bytes!`. DIM, FAINT and SURFACE are unused for now and carry `#[allow(dead_code, reason = ...)]`. Task 5 will use DIM.
- `crates/app/assets/fonts/`: `IBMPlexMono-Regular.ttf`, `IBMPlexMono-Bold.ttf` and `OFL.txt` (the release's LICENSE.txt, SIL OFL 1.1). They come from the IBM/plex GitHub release `@ibm/plex-mono@2.5.0` (`ibm-plex-mono.zip`, `fonts/complete/ttf`).
- `crates/app/src/terminal_view.rs`:
  - `pub fn grid_size(available, cell) -> Size`: floors, with a minimum of 2x1. A non-positive cell size or a non-finite area returns the minimum.
  - `TerminalView { session, last_size, preedit, scroll_acc }`. `TerminalView::spawn(ctx, CommandSpec)` starts the session at 80x24 and sets the wakeup to `ctx.request_repaint()`. `ui(&mut self, ui)` does the per-frame work.
  - Each frame:
    - Fills the whole `ui.max_rect()`, insets it by 8 pt and snaps the origin to whole physical pixels.
    - Measures the cell as Plex `glyph_width('M')` x `row_height` at 14 pt.
    - Calls `session.resize` only when `grid_size` changes.
    - Takes a screen snapshot, handles input (and takes a new snapshot if the view scrolled), then sets the IME output.
    - Paints in this order: background runs, cursor, glyphs, IME preedit.
  - Background: per row, adjacent cells with the same non-default background (after `inverse`) become one rect.
  - Glyphs:
    - Printable ASCII cells in the same style (fg, bold) form one string per run, drawn with one `painter.text` at the run's start cell. Spaces never split a run. Leading and trailing spaces are dropped.
    - Any other cell (non-ASCII, combining marks, wide) is drawn alone at its own cell x, so a fallback font's advance cannot shift the rest of the row.
    - Combining marks: `ch` plus `zerowidth` are NFC-composed (new dependency `unicode-normalization`). So NFD `e\u{302}\u{301}` is drawn with Plex's precomposed "ế". Clusters that do not compose are drawn as one string. Plex combining marks have zero advance and a negative left side bearing, so they sit on the base glyph.
    - Wide glyphs are centred over two cells. `wide_spacer` cells are skipped.
    - `bold` uses Plex Bold. `underline` draws a 1 px line in the fg colour. `italic` is ignored (no italic font bundled).
  - Cursor:
    - When the window is focused, a filled `FG` block, with the glyph under it drawn in `BG`.
    - When the window is unfocused, a hollow 1 px `FG` outline.
    - Two cells wide on a wide character.
    - Hidden while an IME preedit is shown or when `cursor_visible` is false.
  - IME:
    - Every frame: `ctx.output_mut(|o| o.ime = Some(IMEOutput { purpose: Terminal, rect: grid rect, cursor_rect: cursor cell, .. }))`. egui-winit only calls `set_ime_cursor_area` when this rect changes.
    - Preedit text is drawn underlined at the cursor over a `BG` rect and is never sent to the PTY.
  - Focus: the terminal rect is an interactive `Sense::click()` area. It calls `request_focus()` every frame and sets a focus-lock `EventFilter` with tab, arrows and escape all true, so egui does not use Tab, arrows or Escape for focus navigation.
  - Wheel: `Event::MouseWheel` while hovered. Points are divided by the cell height; lines are used as is; pages are multiplied by rows. Fractions build up in `scroll_acc`, and the whole-line part goes to `session.scroll` (positive means back into history). Any bytes sent to the PTY while scrolled back first jump to the live output.
  - Input is translated by a pure function, `translate(&[Event], &Screen, hovered, cell_h) -> Input { bytes, preedit, wheel_lines, quit }`, so it is unit-tested without a PTY.
- `crates/app/src/main.rs`: `install_fonts`, then `TerminalView::spawn(&cc.egui_ctx, CommandSpec::login_shell())?`. A spawn error is returned from the app creator. `clear_color` is `theme::BG`. The window title is "22nd", 1100x700. The working directory (`$HOME`) and the "process exited" line are left to Task 5.

## Key mapping, IME dedupe and Cmd handling

Checked against the egui 0.38 / egui-winit 0.38 source:

- egui-winit pushes `Event::Key` for every key and `Event::Text` only for printable text. It skips `Event::Text` when Ctrl, Cmd or command is held. So:
  - `Event::Text` goes to `encode_text`. This includes Option-composed characters such as "∫"; Option is not treated as Meta.
  - `Event::Key` is mapped only for named keys: Enter, Backspace, Tab (Shift+Tab gives `ESC [ Z`), Escape, the arrows, Home, End, PageUp, PageDown and Delete, with Ctrl/Alt/Shift passed through as `Mods`.
  - Letters and symbols map only when Ctrl is held: a-z, Space, `[`, `\`, `]`, `2` → `@`, `6` → `^`, `-` and `/` → `_`.
  - So a plain "a" is sent once (through Text). Ctrl+C sends 0x03.
- IME:
  - On macOS, winit emits `Ime::Commit` only when marked text exists, and then suppresses the `KeyboardInput` for that keystroke. So normally only the `Commit` arrives.
  - In case another integration also delivers the same string as `Event::Text` in the same frame, `translate` first collects the non-empty commits of the frame. It then drops one matching `Event::Text` per commit, whichever comes first.
  - A commit is always sent once through `encode_text` and clears the preedit. Preedit events only update the drawn preedit.
  - Unit test `ime_commit_is_sent_once_even_with_matching_text` covers commit alone, commit then text, and text then commit.
- Cmd:
  - egui-winit turns Cmd+V into `Event::Paste(clipboard)`, which goes to `encode_paste(text, screen.bracketed_paste)`.
  - Cmd+C becomes `Event::Copy`, which is ignored (there is no selection yet).
  - Any `Event::Key` with `mac_cmd` is never sent to the PTY.
  - Cmd+Q sets `quit`, which sends `ViewportCommand::Close`. winit's default macOS app menu also handles Cmd+Q itself.
  - Physical Ctrl stays `ctrl` (on macOS egui's `command` is Cmd), so Ctrl+V still sends 0x16.

## TDD evidence (grid_size)

RED: the stub returned `Size { cols: 0, rows: 0 }`.
```
---- terminal_view::tests::grid_size_has_minimum stdout ----
assertion `left == right` failed
  left: Size { cols: 0, rows: 0 }
 right: Size { cols: 2, rows: 1 }
---- terminal_view::tests::grid_size_floors stdout ----
  left: Size { cols: 0, rows: 0 }
 right: Size { cols: 100, rows: 29 }
failures: grid_size_exact_fit, grid_size_floors, grid_size_has_minimum
test result: FAILED. 0 passed; 3 failed
```
GREEN:
```
test terminal_view::tests::grid_size_exact_fit ... ok
test terminal_view::tests::grid_size_floors ... ok
test terminal_view::tests::grid_size_has_minimum ... ok
```
Extra tests added after the refactor to `translate`:
- IME dedupe
- preedit not sent
- plain letter sent once
- Ctrl+C → 0x03
- Cmd+K dropped and Cmd+Q quits
- bracketed paste
- wheel points → lines only when hovered
- NFD cluster composes to "ế"

## Verification

- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean. The Task 1 unused-dependency warning is gone.
- `cargo test --workspace`: app 11 passed; term unit 11 passed; term session 15 passed; 0 failed.
- `cargo build --release -p twenty2nd`: OK.
- Launch check: ran `target/release/22nd` in the background for about 5 s, then killed it with SIGTERM (exit 143, expected).
  - stderr was empty: no panic and no output.
  - `pgrep -P` showed a `zsh` child, so the PTY shell spawned.
- Idle RSS (`ps -o rss=`):
  - ~3 s after launch: 96,608 KB (about 94 MB).
  - ~9 s after launch: 107,824 KB.
- Idle repaint: process CPU time stayed at 0:00.16 between 4 s and 9 s after launch, and `%cpu` was 0.0. There is no continuous repaint loop.
- Visual check was not possible. `screencapture -l <window>` returned a blank image, most likely because this session has no Screen Recording permission. Nothing on screen has been seen yet; Task 5's manual checklist covers it.

## Files changed

- `crates/app/src/terminal_view.rs` (new)
- `crates/app/src/theme.rs` (new)
- `crates/app/src/main.rs`
- `crates/app/Cargo.toml` (+ `unicode-normalization = "0.1"`)
- `Cargo.lock` (+ unicode-normalization 0.1.26, tinyvec)
- `crates/app/assets/fonts/IBMPlexMono-Regular.ttf`, `IBMPlexMono-Bold.ttf`, `OFL.txt` (new)

## Self-review

- Allocations per frame:
  - One clone of the frame's `events` Vec (a few elements).
  - One `String` per style run (from `painter.text`'s `ToString`).
  - One `String` per non-ASCII cell.
  - The screen snapshot, which comes from Task 2's API.
  - egui's galley cache avoids re-layout for unchanged text. Acceptable for M0.
- Run alignment relies on every printable ASCII glyph in Plex Regular and Bold having the 600-unit advance; checked with fontTools. Cell width is the unrounded `glyph_width('M')`, so run glyph positions and grid positions use the same pitch.
- The `Session::resize` error is printed to stderr. The message contains no user data.
- Only plain `Rect` fills and strokes with corner radius 0 are drawn. No egui widgets are shown.

## Concerns

1. New dependency `unicode-normalization` (small, widely used), for correct NFD Vietnamese. Without it, stacked marks such as `e` + U+0302 + U+0301 would overlap, because Plex gives both marks zero advance at the same anchor.
2. No CJK glyphs. Neither Plex nor egui's default fonts cover CJK, so wide characters show as tofu, centred over two cells. Several symbols that Claude Code uses (U+23FA ⏺, U+273B ✻, U+276F ❯) are not in Plex either. They fall back to egui's default fonts (Hack, Ubuntu, Noto Emoji), or show as tofu if those lack them too. Loading a system fallback font (e.g. Menlo or PingFang) may be needed after Task 5.
3. Wheel on the alt screen scrolls the (empty) history and does nothing. Apps like vim and less get no wheel-to-arrow translation. There is no mouse reporting in M0.
4. Option is not Meta: Option+letter sends the macOS-composed character, while Option+Backspace and Option+arrows do send the Alt-modified sequences. Claude Code users may want Option-as-Meta later.
5. The IME behaviour (no double commit with Telex, candidate window placement) is inferred from the winit and egui-winit source and covered by unit tests on synthetic events. It has not been seen running. Task 5 item 3 is the real check.
6. A focus lock on Escape means egui never surrenders focus on Esc. That is intended for a terminal, but would need revisiting once other focusable widgets exist.

## Fix round 1: F1, IME dedupe dropped non-adjacent Text

Bug: `translate` dropped every `Event::Text` in a frame whose string equalled any non-empty `Ime::Commit` in that frame. So `[Commit("a"), Text("b"), Text("a")]` sent "ab" instead of "aba".

Fix:
- New `ime_duplicate_texts(events) -> Vec<bool>` marks a `Text` as a duplicate only when it sits right next to a non-empty `Commit` with the same string.
- It checks the event immediately after the Commit first, then the one immediately before.
- Each Commit cancels at most one Text, and a Text is never cancelled twice.
- `translate` skips only the marked indices and forwards every other event in order.

Covering tests (in `terminal_view::tests`):
- `ime_dedupe_only_adjacent`: `[Commit("a"), Text("b"), Text("a")]` → `b"aba"`.
- `ime_commit_is_sent_once_even_with_matching_text` (still passes): Commit alone, `[Commit, Text]` and `[Text, Commit]` each send "ệ" once.

RED (new test added, before the fix):
```
test terminal_view::tests::ime_dedupe_only_adjacent ... FAILED
assertion `left == right` failed
  left: [97, 98]
 right: [97, 98, 97]
test result: FAILED. 11 passed; 1 failed
```
GREEN (after the fix):
```
test terminal_view::tests::ime_dedupe_only_adjacent ... ok
test terminal_view::tests::ime_commit_is_sent_once_even_with_matching_text ... ok
app: test result: ok. 12 passed; 0 failed
term unit: 11 passed; term session: 15 passed
```

Commands:
- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: all pass.

Commit: `fix(app): dedupe IME text only when adjacent to its commit`.

# Final whole-branch review: fix report

Branch `m0-terminal`, base 090068b. Not pushed.

## Commits

| Commit | Scope |
|---|---|
| dfb7052 | I1 fonts, plus trivials: `DIM` dead_code allow removed, `OFL.txt` mode 644 |
| 489403a | I4 Shift+Enter |
| ef99847 | I2 SGR dim and conceal |
| 76a0e77 | I3 drag selection and Cmd+C copy (`SURFACE` allow removed, now used) |
| a70ea45 | Child env identity (`TERM_PROGRAM=22nd`, `env_remove`), PTY write and CPR tests |
| 89c0006 | docs/m0-report.md |

Each commit ends with the Co-Authored-By line.

## I1 Missing glyphs

**Font fallback check.** eframe 0.38's default features include `system_fonts`. That feature adds `egui_system_font_provider::SystemFontProvider`, which asks fontique/CoreText for a font when a character is missing and memory-maps that font (`NativeOptions::system_font_fallback`, default true). I tested it with egui's `Fonts::has_glyph`, using a dev-dependency on `egui_system_font_provider` to copy what eframe sets up:

```
system=false mono missing: ['⎿', '✢', '✶', '✻', '✽', '✗', '⠋', '⧉', '中']
system=false bold missing: ['⎿', '✢', '✶', '✻', '✽', '✗', '⠋', '⧉', '中']
system=true  mono missing: ['✢', '✻']
system=true  bold missing: ['✢', '✻']
discovered: STIX Two Math, System Font, Apple Braille, Heiti SC
```

The system lookup covers most characters, but it misses ✢ and ✻, and it takes the others from unrelated faces (STIX math, the system font). A fontTools cmap check found Menlo Regular/Bold have ✢ ✶ ✻ ✽ ✗ ●, and Apple Symbols has ⎿ ⠋ ⧉ ●.

**Change** (`crates/app/src/theme.rs`). At startup, Menlo.ttc and Apple Symbols.ttf are read from `/System/Library/Fonts`. The Monospace chain is Plex, then Menlo face 0, then Apple Symbols, then egui's defaults. The bold chain is Plex Bold, then Menlo face 1, then Apple Symbols, then the defaults. The two Menlo faces share one `Arc<Vec<u8>>` via `FontData::from_blob`, so the file is in memory once; this was used instead of `from_owned`, which would copy it twice. If a file is missing, it is skipped. CJK still goes through eframe's on-demand lookup, which memory-maps Heiti SC; no large .ttc is loaded.

**Tests**
- `theme::tests::tui_glyphs_render_without_system_lookup`: with only `install_fonts`, the only character missing is 中. RED: `left: ['⎿','✢','✶','✻','✽','✗','⠋','⧉','中'] right: ['中']`. GREEN after the change.
- `theme::tests::system_provider_covers_cjk`: with the system provider added, as eframe does, nothing is missing. It was RED before the change because ✢ and ✻ were missing.

CJK is covered by the macOS fallback, not a bundled font. The report lists this as a known gap with an owner look (item 13).

**RSS (release, idle zsh, `ps -o rss=`, 6 alternating runs per binary; baseline built from 090068b in a temporary worktree)**

| | ~3 s | ~10 s |
|---|---|---|
| before (090068b) | 92-109 MB (mean ~102) | 74-109 MB (median ~107) |
| after | 98-112 MB (mean ~108) | 77-110 MB (median ~95) |

The run-to-run spread (~35 MB) is larger than the difference. The expected cost is ~3 MB, the size of the two font files.

## I2 SGR dim / hidden

`Cell` gains `dim` (from `Flags::DIM`) and `hidden` (from `Flags::HIDDEN`) (`crates/term/src/screen.rs`). In the renderer, `cell_colors` applies inverse first. Then hidden sets fg = bg, and dim sets fg = (2·fg + bg + 1)/3 per channel.

- `dim_flag` and `hidden_flag` (crates/term/tests/session.rs). RED: `no field dim/hidden on Cell` (compile). GREEN.
- `dim_blends_foreground_toward_background` (FA→AA on BG), `dim_applies_to_inverse_foreground`, and `hidden_draws_foreground_as_background` (app). RED: `left: (#FA_FA_FA, #09_09_0B) right: (#AA_AA_AA, ...)`, and similar for the other two. GREEN.

## I3 Copy

- New `crates/app/src/selection.rs` with `Selection { anchor, head }`, `row_span`, and `selection_text(screen, start, end)`. Endpoints are put in reading order. Wide spacers are skipped; a start on a spacer takes the wide character. Zero-width marks are composed with NFC through the renderer's `cluster` (now `pub(crate)`). Trailing spaces are trimmed per row, and rows are joined with `\n`.
- In `terminal_view.rs`, the sense is now `click_and_drag`. `drag_started` sets the anchor from `press_origin`, and `dragged` moves the head. A plain click, typed bytes, or a resize clears the selection. `Event::Copy` sets `Input.copy`, which runs `ctx.copy_text` when the selection is non-empty. The highlight is a square `SURFACE` fill drawn after the cell backgrounds and before the glyphs. `cell_at` maps a point to a cell, clamped to the grid.
- Tests: single_row, single_row_trims_trailing_spaces, multi_row, reversed_endpoints, wide_char_once, combining_mark_composed, empty_rows_kept_as_blank_lines, row_span_covers_middle_rows_fully, copy_event_requests_copy_and_types_nothing, cell_at_clamps_to_grid. RED with `selection_text` stubbed to return an empty string: 7 of 8 selection tests failed; `row_span` passed. The app tests failed to compile (`no field copy`, `cannot find function cell_at`). GREEN after the change.

## I4 Shift+Enter

`encode_key(Enter)` with shift gives `\x1b\r`.

- `input::tests::shift_enter_is_esc_cr`. RED: `left: [13] right: [27, 13]`. GREEN.
- App `terminal_view::tests::shift_enter_is_esc_cr` covers the egui → bytes path.

## Trivials

- `chmod 644` on OFL.txt. Removed the stale `#[allow(dead_code)]` on `DIM` and `SURFACE`; `FAINT` keeps it because it is still unused.
- `CommandSpec.env_remove: Vec<String>` is applied before TERM/COLORTERM/LANG/TERM_PROGRAM and `cmd.env`. `login_shell()` fills it with TERM_PROGRAM_VERSION, LC_TERMINAL, LC_TERMINAL_VERSION, ITERM_SESSION_ID, ITERM_PROFILE, TERM_SESSION_ID, CLAUDECODE, CLAUDE_CODE_ENTRYPOINT. `TERM_PROGRAM=22nd` is always set.
  - `term_program_is_22nd`. RED, with the line removed: the screen showed `[iTerm.app]`. GREEN.
  - `env_remove_unsets_inherited_vars`, with HOME removed: shows `[unset]`.
  - `login_shell_drops_other_terminals_identity`. RED (compile) before the field existed.
- `write_reaches_child`: `stty -echo; printf 'READY\n'; cat`, then write `abc\r`, then expect `abc` on row 1.
- `cursor_position_reply`: `stty raw -echo`, then `\033[6n`, then `dd bs=1 count=6`, with ESC shown as `E`; row 1 is `[E[1;1R]`. It is deterministic (nothing is printed before the query) and passed 8 of 8 runs. Not ignored.
- docs/m0-report.md: the test locations now include the app crate. The Orca line reads "~983 MB, one-off measurement (spec marks it not rigorously measured)". Added an RSS line, checklist rows 10-13, and owner how-tos (codex; ⎿ and spinner; dim placeholder; Shift+Enter; drag-select + Cmd+C as go/no-go; CJK `printf '中文\n'` as a known gap). The verdict stays PENDING OWNER CHECK (items 1-3, 6 and copy item 12).

## Verification

- `cargo fmt --check`: clean. `cargo clippy --workspace --all-targets -- -D warnings`: no issues.
- `cargo test --workspace` ×3: app 30, term unit 12, term session 22, all passing each time. Term crate 5 more runs: 22/22 each time. No flakes.
- Release build launch checks: 12 launches, each about 10 s, and each pid I started was killed by me. stderr had no panics. The only lines were macOS `getApplicationProperty: called with invalid property` and `error messaging the mach port for IMKCFRunLoopWakeUpReliable`. These are AppKit/IME log noise and also show up with the 090068b baseline binary.

## Concerns

1. **The owner's `22nd` window (pid 53136) is no longer running.** It was present at the start (15:55). I never signalled it: every kill targeted `$!` of a process I had launched. I found no crash report or kernel log entry. Possible causes: the owner closed it, or macOS killed it when `cargo build --release` replaced `target/release/22nd` in place (code-signature invalidation of a running binary). The owner should relaunch it.
2. One baseline-binary run (pid 9457) exited on its own between 3 s and 10 s. It left no crash report and could not be reproduced in 5 more baseline runs or 6 runs of the new binary. It was noted while measuring RSS.
3. Selection is in viewport coordinates. Wheel-scrolling or new output while text is selected leaves the highlight in place over changed text. Cmd+C copies what is under the highlight at that moment. This is acceptable for M0.
4. CJK depends on macOS fallback (Heiti SC by default; locale decides). Glyph widths are centred over 2 cells. The look is unverified.
5. Font tests read real files under /System/Library/Fonts. CI runs on macos-latest, so this holds there.
6. An uncommitted change to docs/superpowers/specs/2026-12-02-22nd-design.md (M1-M2 decisions) appeared in the working tree during this session. It is not mine and I left it unstaged.

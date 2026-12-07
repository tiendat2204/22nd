# Branch review: term (crates/term, crates/ghostty-vt-sys, scripts/ghostty)

Scope: `git diff main...gpui-port` for the three paths. `cargo test -p twenty2nd-term` on Windows
(target `22nd-targets/review-term`): 192 lib + 6 windows_session pass, 0 fail. Ghostty code read
only (macOS, `--features ghostty`).

No Critical or Important findings. Checked and found sound: alacritty engine vs main (snapshot,
colour replies, title/bell, import/export bytes; the Windows port is alacritty-only), the state v2
envelope (budget covers the header, v1 payloads still import, `legacy_v1`/`is_blank`/`engine_of`
agree), the FFI against `bindings.rs` (argument order, out-param types, free order, tracked refs
freed after the terminal as `grid_ref_tracked` allows, `catch_unwind` in callbacks, `Send` only),
the hold callback contract (resize and RIS end a hold; a repeated `?2026h` does nothing), the OSC
scanner and 7501/9/777/9;4 parsing (bounded, no panics on untrusted bytes), X1a/X1b, lock order
(engine before tracked everywhere), and the build/bindgen scripts.

## Minor

### M1. Ghostty: `rows_scrolled` is the held count during a hold, but rows, history and cursor are live
`crates/term/src/engine/ghostty/history.rs:406-412` (consumers: `search.rs:227,255,268`,
`search.rs:347-359` `viewport`, `session/mod.rs:669-676` `OscTracking::apply`,
`session/unix.rs` `scroll_to_since`, `jump_prompt`).

While a DEC 2026 hold is active, `rows_scrolled()` returns the count at the hold's start, but
`row()`, `wraps()`, `history_size()`, `cursor_line()` and `display_offset()` read the live
terminal. The library parses held output immediately. So the trait's own rule ("a line seen at
`L` when the count was `c` is at `L - (c' - c)`") does not hold during a hold. The test at
`ghostty/tests.rs:461-464` shows it: count 21, history 36.

Scenario (`TWENTY2ND_ENGINE=ghostty`): Claude Code streams in the primary screen with one
BSU/ESU per frame. A frame larger than one PTY read leaves a hold open between chunks. A search
that runs then pairs held `base` with live lines. A chunked search that crosses the hold's end
sees `now` jump by N rows already read, so `shift`/`delta` move its matches N rows off and skip N
rows. A prompt mark (OSC 133;A) applied inside a hold is stored at `held + live cursor`, N rows
too high, for good. `jump_prompt` during a hold mixes held `scrolled` with live `history`.

Ghostty is opt-in and macOS-only today, so this is Minor now. It becomes Important when GE11
makes Ghostty the default.

Fix: keep `rows_scrolled` live. Give `screen_counted` its own `shown_rows_scrolled()` (trait
default `rows_scrolled()`; on Ghostty the held count) to pair with the kept screen.

### M2. Prompt marks inside a hold land on the wrong row (both engines)
`crates/term/src/session/mod.rs:669-676`.

`OscTracking::apply` records the mark from the engine's state at the event's byte offset. On
alacritty, held bytes sit unparsed in the vte buffer, so the cursor and count are from before the
hold. On Ghostty, see M1. Scenario: a shell redraws its prompt inside `?2026h…l` and sends a
newline before `133;A` with the cursor on the bottom row. The mark is stored one row above the
prompt, and `jump_prompt` puts the line above the prompt at the top.

Fix: queue `PromptStart` marks that arrive while `sync_deadline().is_some()`. Record them from
the cursor at the end of the hold, or at least on the chunk where the hold ends.

### M3. The rows-scrolled count can now go down, and chunked search assumes it never does
`crates/term/src/search.rs:255,268` together with `engine/alacritty.rs:478` (`resize_counted`),
`alacritty.rs` `ScrollCount::left_alt`, and `ghostty/history.rs:322` (`count_resize`).

On main the count only grew. This branch subtracts the rows a taller resize pulls back out of
history, on Windows/egui too. `search_chunked_probe` computes
`pushed = now.wrapping_sub(prev).min(i32::MAX/2)`. If a resize lands between two chunks of one
search, `pushed` becomes about 1e9 and `e` goes far below history. `copy_chunk` then returns
nothing and the search ends early. Older matches are silently missing; there is no panic.

Fix: use signed differences, `(now as i64 - prev as i64).clamp(i32::MIN as i64 / 2, i32::MAX as i64 / 2) as i32`,
and the same for `delta`.

### M4. Alacritty adopt on the alternate screen starts the count at 0 (already on main)
`crates/term/src/state.rs:552`.

`import_alacritty` seeds the count from `term.grid().history_size()`. That is the active grid,
which is the alternate one when vim was up at the handover, so the seed is 0. Ghostty's import
reads the primary history from the decoder in this case (GE7 fix); alacritty does not. After
leaving vim, `rows_scrolled() < history_size()`, so `Viewport::oldest()` saturates to 0. Nothing
breaks today: marks start empty after an adopt and positions are relative. The two engines just
disagree.

Fix: return the payload's primary history size from `import_v1` (it is decoded there) and seed
with it.

## Verdict

Ready to merge. Only Minor findings. M1 should be fixed before GE11 makes Ghostty the default.

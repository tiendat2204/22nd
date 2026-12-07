### Task GE2: `TermEngine` trait and `AlacrittyEngine` (M)

**Files:**
- Create: `crates/term/src/engine/{mod.rs, alacritty.rs, conformance.rs}`
- Modify: `crates/term/src/lib.rs` (`mod engine;` only), `crates/term/src/session/mod.rs` (**only** the `EventProxy` methods `bell`/`set_title`/`pty_write`, with the `EventListener` impl calling them; nothing else, to stay clear of Rex P3)

**Interfaces:**
- Produces: everything in "Shared names" except `state::*` and `engine_for_new_sessions`. `AlacrittyEngine::new(size: Size, sink: EventProxy) -> AlacrittyEngine` and `AlacrittyEngine::from_term(term: Term<EventProxy>, history_rows: u64) -> AlacrittyEngine` (used by GE7's import). It owns `Term<EventProxy>`, `Processor<StdSyncHandler>` and the scrolled counter (D3). `write` feeds pieces of `scrollback_lines().clamp(64, 4096)` through the moved `advance_counted` logic.
- The moved helpers (`advance_counted`, `count_scrolled`, `top_row`, `rows_scrolled`, `scroll_term_to`, `screen::snapshot`, `copy_chunk`'s per-row loop) are **called from** `engine/alacritty.rs` here. They are moved out of `search.rs` and `screen.rs` in GE4, so this task does not edit files P3 touches. Mark the engine with `#[allow(dead_code)]` until GE4 wires it.
- `engine_conformance!($name:ident, $make:expr)`, where `$make: fn(Size) -> Box<dyn TermEngine>`, expands to a `mod $name` of tests. Every engine runs all of them:
  - `write_then_snapshot_text_and_cursor`
  - `wide_cjk_has_spacer`
  - `sgr_colours_resolve` (indexed 1, 208, rgb `#0ac81e`)
  - `alt_screen_toggles_and_restores_primary`
  - `bracketed_paste_and_app_cursor_modes`
  - `rows_scrolled_counts_lines` (write `"line {i}\r\n"` for i in 0..100 on 10 rows → `rows_scrolled() == 91`)
  - `alt_screen_rows_not_counted`
  - `scroll_display_and_offset`
  - `scroll_to_centres_off_screen_line`
  - `wraps_and_row_skip_spacers`
  - `resize_reflows_and_keeps_cursor_on_text`
  - `title_bell_and_replies_reach_sink` (OSC 2, BEL, `CSI 6n` → `"\x1b[1;1R"`-style reply in the `ReplyQueue`)
  - `sync_hold_sets_deadline_and_end_sync_releases`

- [ ] **Step 1:** Write `conformance.rs` and instantiate `engine_conformance!(alacritty, |s| Box::new(AlacrittyEngine::new(s, test_sink())))`.
- [ ] **Step 2:** `cargo test -p twenty2nd-term engine::` → FAIL (no engine).
- [ ] **Step 3:** Implement `engine/mod.rs` and `engine/alacritty.rs` against "Shared names".
- [ ] **Step 4:** `cargo test -p twenty2nd-term engine::` → PASS. All other term tests stay green.
- [ ] **Step 5:** Main Gate, then commit `term: TermEngine trait and alacritty backend (not yet wired)`.


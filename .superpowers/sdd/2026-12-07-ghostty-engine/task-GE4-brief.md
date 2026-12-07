### Task GE4: Sessions, search and port over `Box<dyn TermEngine>` (L)

**Starts after Rex-adopt P3 is merged into gpui-port** (both edit `session/{mod.rs,unix.rs}` and `search.rs`).

**Files:**
- Modify: `crates/term/src/session/mod.rs` (`Parts.term: Arc<Mutex<Box<dyn TermEngine>>>`; the `Parts::new` closure returns `(Box<dyn TermEngine>, Option<String>)`; `parse_loop_with(chunks, term, wakeup, scan)` without `scrolled`; `Scan::apply(&mut self, event, engine: &dyn TermEngine)`; while `sync_deadline().is_some()` after a chunk, the wakeup is skipped and runs after `end_sync`)
- Modify: `crates/term/src/session/unix.rs`, `crates/term/src/port.rs` (drop `scrolled: Arc<AtomicU64>`; `scrolled_rows()`, `screen_counted()`, `scroll_to(line, base)` and `history_size()` read the engine under the lock; `engine()` accessor; spawn uses `new_engine(EngineKind::Alacritty, …)`, which GE9 changes)
- Modify: `crates/term/src/search.rs` (`copy_chunk` over `wraps`/`row`; `search_term_until(&Mutex<Box<dyn TermEngine>>, query, opts, cancelled)` with the base from `rows_scrolled()`; the alacritty-only helpers move to `engine/alacritty.rs`)
- Modify: `crates/term/src/screen.rs` (`snapshot` moves to `engine/alacritty.rs`; `palette`, `default_color` and the types stay)
- Modify: `crates/term/src/state.rs` (`export_*` and `import` keep their v1 bodies but take or return the alacritty engine; GE7 adds the envelope)
- Modify: the P3 code that reads the cursor line or the scrolled count now uses `engine.cursor_line()` / `engine.rows_scrolled()`.

**Interfaces:**
- Consumes: GE2.
- Produces: the session-level API is unchanged, plus `Session::engine()` and `PortSession::engine()`. Internally there are no `alacritty_terminal` imports outside `engine/alacritty.rs` and `state.rs` (grep check in Step 4).

- [ ] **Step 1: Write the failing test** `parse_loop_counts_scrolled_through_engine` (session/mod.rs tests: `run_loop` with `"l{i}\r\n"` for i in 0..200 on 24 rows; `rows_scrolled()` on the parts' engine == 177). Keep all existing tests and change only their construction lines.
- [ ] **Step 2:** `cargo test -p twenty2nd-term` → FAIL (does not compile until the refactor is done; that is the red).
- [ ] **Step 3:** Refactor.
- [ ] **Step 4:** `cargo test -p twenty2nd-term` → PASS with the same test count as before plus 1. `grep -rn alacritty_terminal crates/term/src | grep -v 'engine/alacritty.rs\|state.rs'` → empty, except comments.
- [ ] **Step 5:** Main Gate (including the Windows clippy line, because `port.rs` changed), app-gpui gate (term's public API grew), then commit `term: sessions, search and port run on TermEngine; rows-scrolled count owned by the engine`.



**Controller amendment:** Rex P3 has merged (00d9e89 + 0a fix). `search::ScrollCount` (with alt-screen accounting, `lost` counter) replaced the plain AtomicU64; `search::resize_counted` counts resizes; `PromptMarks` live in session/mod.rs with `Session::jump_prompt(dir) -> bool`; `AltSwitchSplit` cuts pieces at ?47/?1047/?1049. AlacrittyEngine already uses ScrollCount + resize_counted (controller fix). Moving sessions onto TermEngine must keep all P3 + P4 tests green; prompt marks must use `alt_screen()` and `rows_scrolled()` from the trait. `conformance.rs` `test_sink()` uses `Parts::new` — it is in your file list now.

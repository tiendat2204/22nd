### Task S6: term session wiring on Unix: records, cwd, query reply, notices, lifetime (M)

**Files:** Modify `crates/term/src/session/{mod.rs, unix.rs}`; `crates/term/src/port.rs` only if `parse_loop_with`'s callback signature changes.

**Interfaces:**
- Consumes: S1, S2 (`feed_events`).
- Produces: the Unix parse loop (`unix.rs:590`) runs `parse_loop_with` with an `OscScanner`; per chunk it feeds the `Term` up to each event's offset, then applies the event: `Shell` → `ShellState` (so `Session::shell_state` / `cwd` are real on macOS; update the doc at `unix.rs:806`), `PromptStart` → `Records::on_prompt`, `Program(Query)` → write `QUERY_REPLY` through the writer channel, `Program(r)` → `Records::apply`, `Progress` → `apply_progress94`, `Notice` → a queue capped at 8 (drop-oldest), `Reset` → `Records::reset`; child exit → `on_exit`. `report_gen` bumps on any change of `view()` or `cwd`. `drop_live_records` = `on_exit` semantics (for S7's foreground rule). Frozen / restored sessions start with empty records.
- [ ] **Step 1: Tests** (real PTY, `printf` children): `unix_shell_state_tracks_osc7_and_133`, `program_report_reaches_view`, `only_the_feature_reply_is_written_back` (child sends the query and a 7501 report with `msg` containing `\e[6n`; the child reads back exactly `QUERY_REPLY` and nothing else), `prompt_start_drops_working_keeps_done`, `exit_drops_blocked`, `notice_queue_caps_at_8`, `marks_split_across_chunks_apply_in_order`, `report_gen_bumps_only_on_change`.
- [ ] **Step 2–5:** `cargo test -p twenty2nd-term session`, Main Gate (Windows clippy), commit `term: Unix sessions scan OSC 7, 133, 7501, 9, 777`.


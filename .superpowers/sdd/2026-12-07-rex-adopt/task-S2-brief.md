### Task S2: scanner events: OSC 9 / 777 / 9;4, 7501 dispatch, RIS (S)

**Files:** Modify `crates/term/src/osc.rs` (`parse_payload`, line 153, and the state machine for `ESC c`).

**Interfaces:**
- Consumes: A1 `ScanEvent`, S1 `parse_report` (until S1 merges, A1's stub returns `Err`; the dispatch test for 7501 is the last step, run after S1 merges).
- Produces: `feed_events` emitting: `7501;…` → `Program(report)` (rejects dropped silently); `9;4;st[;pr]` → `Progress` (st 0–4, pr clamped 0–100); `9;9;…` → `Shell(Cwd)` as today; `9;<n>` / `9;<n>;…` with a numeric first field → nothing (ConEmu codes); other `9;text` → `Notice { title: None, body }`; `777;notify;title;body` → `Notice`; `ESC c` in ground → `Reset`. Notice text passes `program::sanitize` and is cut to 80 chars.

- [ ] **Step 1: Write the failing tests:** `osc9_text_is_notice`, `osc9_numeric_codes_are_ignored`, `osc9_4_states_and_clamp`, `osc777_notify_title_body`, `ris_emits_reset_only_in_ground`, `notice_text_sanitized_and_cut`, `fuzz_events_never_panic_and_stay_bounded` (as `fuzz_never_panics_and_finds_valid_sequences`, `osc.rs:421`, over `feed_events`, buffer never above `MAX_PAYLOAD`), and after S1: `osc7501_dispatches_to_parser`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-term osc`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests (PASS) and the Main Gate.
- [ ] **Step 5: Commit** `term: scanner events for OSC 9, 777, 9;4 and RIS`.


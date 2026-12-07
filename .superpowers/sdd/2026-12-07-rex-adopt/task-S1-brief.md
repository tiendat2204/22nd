### Task S1: OSC 7501 parser and record store (M)

**Files:** Modify `crates/term/src/program.rs` (logic + in-file tests).

**Interfaces:**
- Consumes: A1 types.
- Produces: `parse_report(body: &str) -> Result<Report, Reject>` (body after `7501;`; `?` → `Query`); `sanitize(text: &str) -> Option<String>`; `Records::{default, apply(&mut self, r: Report, seq: u64), on_prompt(&mut self), on_exit(&mut self), reset(&mut self), apply_progress94(&mut self, p: Progress94, seq: u64), view(&self) -> Option<ProgramView>, len(&self) -> usize}`; `MAX_RECORDS = 256`.
- Rules: pairs split on `:`, keys `[a-z]+` ≤ 16 B, values `[A-Za-z0-9_.,+/=-]*`, malformed pairs skipped, unknown keys ignored, last repeat wins; `state` required, unknown `state` or malformed `id` drops the report; `kind` only with `blocked`, `progress` 0–100 only with `working` / `blocked`; `app` inherited from the nearest ancestor; each report replaces its record whole; `clear` removes the id and its subtree (no id: all); `on_prompt` / `on_exit` drop `working` and `blocked` (and `idle`), keep `done` / `error`; `reset` (RIS) drops all and re-arms 9;4. `apply_progress94` maps to the root record (`Set`/`Indeterminate`/`Paused` → working with progress, `Error` → error, `Remove` → clear root) only until any 7501 report was applied. `view` folds: the root record when present, else the most urgent record (Blocked > Error > Working > Done > Idle), newest `seq` on a tie.

- [ ] **Step 1: Write the failing tests:** `parses_spec_examples` (`state=working:progress=40`, `state=blocked:kind=permission:msg=<b64 "Allow pnpm db:migrate?">`, `state=done:id=build/web:app=vite`, `state=clear`), `query_is_query`, `unknown_state_drops_report`, `bad_id_drops_report` (`a//b`, 33-char segment, 9 levels), `bad_base64_drops_report`, `rejects_control_chars_after_decode` (`"a\u{7}b"`, `"\u{9b}"`), `strips_bidi_and_invisible`, `msg_and_title_limits` (2048 / 192 decoded ok, +1 dropped), `last_repeat_wins_and_unknown_keys_ignored`, `kind_ignored_unless_blocked`, `progress_ignored_unless_working_or_blocked`, `report_replaces_record_whole`, `clear_removes_subtree`, `app_is_inherited`, `prompt_and_exit_drop_live_records_only`, `record_cap_evicts_least_recently_updated` (257 ids → 256, the oldest gone), `progress94_maps_until_first_7501`, `view_prefers_root_then_urgency`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-term program`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests (PASS) and the Main Gate.
- [ ] **Step 5: Commit** `term: OSC 7501 program status parser and records`.


### Task GE10: Replies and OSC conformance on Ghostty (S)

**Files:** Create `crates/term/src/engine/replies_tests.rs` (cfg ghostty, test-only). Modify `engine/ghostty/mod.rs` only to set reply options.

**Interfaces:**
- Consumes: GE4 `parse_loop_with` with `OscTracking`, GE9.
- Produces: none (tests, plus option values). Replies to DA1, DA2, DSR 5/6, DECRQM `?2026`/`?2004`, XTVERSION, and OSC 10/11/4 colour queries on Ghostty equal alacritty's for the same input. Where alacritty sends nothing (e.g. XTVERSION), Ghostty must send nothing too or `"\x1bP>|22nd\x1b\\"`: decide by what alacritty does, set `OPT_XTVERSION`/`OPT_DEVICE_ATTRIBUTES` to match, and list each remaining difference with a reason in the test.
- [ ] **Step 1: Failing tests:**
  - `osc7501_query_gets_one_reply_on_ghostty` (exactly one `QUERY_REPLY` in the writer queue)
  - `osc_events_identical_across_engines` (`program.rs` and `osc.rs` corpus through both engines' parse loops: the same `Tracked` state and the same records)
  - `query_replies_match_alacritty`
- [ ] **Step 2–4:** red, implement, green (Ghostty Gate).
- [ ] **Step 5:** Commit `term: ghostty replies and OSC handling match alacritty; our scanner stays the only OSC reader`.


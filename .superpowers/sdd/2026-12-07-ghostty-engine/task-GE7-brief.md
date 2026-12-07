### Task GE7: State v2: engine-tagged envelope, Ghostty snapshot export and import (M)

**Files:** Modify `crates/term/src/state.rs`, `crates/term/src/session/unix.rs` (`adopt_with`: blank fallback on the tagged engine when available, else alacritty), `crates/term/tests/handoff.rs`. Fill `crates/term/src/engine/ghostty/state.rs`.

**Interfaces:**
- Consumes: GE3–GE6.
- Produces: `STATE_VERSION = 2`. `export_*` wrap the engine's inner bytes as `Envelope { version: 2, engine: kind.tag().to_owned(), bytes }`. Budgets apply to the envelope size: MAX_STATE_BYTES and MAX_ROLLBACK_STATE_BYTES are unchanged. Also `import`, `legacy_v1` and `engine_of` (Shared names).
- `import` reads the first `u32`. `1` means a v1 alacritty payload (today's checks). `2` means the envelope: a tag equal to an *available* engine's `tag()` dispatches to it, and any other tag fails with `"terminal state from {tag}, this build runs {available tags}"`.
- Ghostty inner bytes: `ghostty_snapshot_encode*` plus title. The budget trims history oldest first: re-encode with fewer history rows if the API allows it, otherwise restore into a scratch terminal with a smaller `SCROLLBACK_MAX_LINES` and encode that (choose by reading `snapshot.h`, and say which in the report). The import path validates sizes against `MAX_COLS`/`MAX_CELLS` before allocating.
- [ ] **Step 1: Failing tests.**
  - `envelope_round_trip_alacritty` (bytes inside == v1 payload)
  - `v1_bytes_still_import`
  - `legacy_v1_unwraps_alacritty_and_blanks_ghostty`
  - `ghostty_state_without_ghostty_starts_blank` (Review Focus 2; default features, forged ghostty envelope → `Err` naming the tag; and in `tests/handoff.rs` `Session::adopt` keeps the child with `state_restore_error()` set)
  - ghostty-cfg only: `ghostty_alt_screen_round_trip` (Review Focus 4), `ghostty_state_fits_budget`, `ghostty_version_mismatch_rejected` (tag `"libghostty-vt 1.0.1 snapshot v1"`), `adopted_session_keeps_engine`
  - Update `header_names_the_alacritty_version_in_cargo_lock` to the new layout offset.
- [ ] **Step 2:** Main Gate and Ghostty Gate → FAIL. **Step 3:** Implement. **Step 4:** both → PASS.
- [ ] **Step 5:** Commit `term: state v2 envelope tagged by engine; ghostty snapshot handoff`.


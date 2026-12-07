### Task P3: prompt marks and jump in the terminal (M)

**Files:** Modify `crates/term/src/session/{mod.rs, unix.rs}`, `crates/term/src/search.rs` (absolute line helpers if needed).

**Interfaces:**
- Consumes: S6's event-at-offset loop.
- Produces: on `PromptStart` the session records the cursor's absolute line (`scrolled_rows` + cursor line) in a ring of `MAX_PROMPTS = 1000`; marks that left the scrollback are dropped; `jump_prompt(dir)` scrolls the viewport so the previous / next mark above / below the viewport's top sits at the top (`-1` from the live screen goes to the latest prompt above the cursor); returns false when there is none.
- [ ] **Step 1: Tests:** `prompt_marks_survive_scrolling`, `jump_prev_then_next`, `marks_trimmed_with_scrollback` (scrollback 64 via `TWENTY2ND_SCROLLBACK_LINES` in a child process test), `no_marks_returns_false`.
- [ ] **Step 2–5:** `cargo test -p twenty2nd-term prompt`, Main Gate, commit `term: OSC 133 prompt marks and jumps`.


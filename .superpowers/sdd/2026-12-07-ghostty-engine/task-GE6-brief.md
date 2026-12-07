### Task GE6: Ghostty history, rows-scrolled pin, search rows (M)

**Files:** Fill `crates/term/src/engine/ghostty/history.rs`.

**Interfaces:**
- Consumes: GE3, GE4 (`row`/`wraps` contract as search uses it).
- Produces: `history_size` (`DATA_SCROLLBACK_ROWS`), `display_offset`, `scroll_display` (`ghostty_terminal_scroll_viewport` delta), `scroll_to` (same centring rule as alacritty's), `rows_scrolled` (D3: tracked pin per write piece, plus the fallback), `wraps`, `row`. `GhosttyEngine::write` from GE3 is changed here to go through `history::write_counted(&mut self, bytes)`.
- [ ] **Step 1:** Un-ignore GE6's conformance tests. Add:
  - `rows_scrolled_counts_past_full_history` (scrollback 64, 10,000 lines: count == the exact line arithmetic even though history holds about 64 rows rounded to pages)
  - `rows_scrolled_with_zero_scrollback` (Review Focus 3; `TWENTY2ND_SCROLLBACK_LINES=0` in a child-process test, as P3 does)
  - `rows_scrolled_ignores_reverse_index_and_csi_3j`
  - `search_finds_text_after_cluster` (Review Focus 5)
  - Run `search.rs`'s existing tests on Ghostty too: give them an engine parameter, or wrap them in a second conformance-style macro `search_conformance!`. `caps_results_and_is_fast_on_big_history` must pass on both.
- [ ] **Step 2:** Ghostty Gate → FAIL. **Step 3:** Implement. **Step 4:** Ghostty Gate → PASS, Main Gate → PASS.
- [ ] **Step 5:** Commit `term: ghostty history and rows-scrolled count via a tracked grid ref`.



**Controller amendment (GE4 review):** `TermEngine::scroll_epoch()` is a required method (P3's `lost` counter). GhosttyEngine must bump it whenever the pinned-row count stops being exact (pin lost on trim → fallback count), as well as on RIS / scrollback clear.

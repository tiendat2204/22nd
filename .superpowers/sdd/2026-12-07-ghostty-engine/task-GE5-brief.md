### Task GE5: Ghostty `snapshot()` via render state (M)

**Files:** Fill `crates/term/src/engine/ghostty/render.rs`. Modify `crates/ghostty-vt-sys/src/extra.rs` if needed.

**Interfaces:**
- Consumes: GE3 `GhosttyEngine::raw()`.
- Produces: `pub(super) fn snapshot(t: &GhosttyEngine) -> Screen`. It uses one render-state update plus the row and cell iterators, never one FFI call per cell through grid refs. The mapping (spike section 2):
  - blank cell → `' '`
  - grapheme tail → `zerowidth`
  - `CELL_DATA_WIDE` `WIDE`/`SPACER_TAIL`/`SPACER_HEAD` → `wide`/`wide_spacer`/`wide_spacer`
  - `ROW_DATA_WRAP` → `wrapped`
  - style colour tag `NONE`/`PALETTE`/`RGB` → resolved through `DATA_COLOR_*` so OSC 4/10/11 overrides apply
  - `FAINT` → `dim`, `INVISIBLE` → `hidden`, any underline style → `underline`
  - cursor from `DATA_CURSOR_*`, hidden when scrolled out (as alacritty)
  - `app_cursor`, `alt_screen`, `bracketed_paste` from `DATA_MODE`/`DATA_ACTIVE_SCREEN`
  - `display_offset` from `DATA_SCROLLBAR`
- [ ] **Step 1:** Un-ignore GE5's conformance tests. Add `snapshot_matches_alacritty_on_corpus`: the spike demo inputs (CJK, ZWJ with 2027 off, SGR, alt screen on and off, OSC 8 link, combining marks, 120x40 log lines) fed to both engines, with `Screen` equal field by field. Add `mode_2027_cluster_is_one_wide_cell` (Review Focus 5) and `snapshot_120x80_is_fast` (debug build: under 20 ms per snapshot; record the release number in the report).
- [ ] **Step 2:** Ghostty Gate → FAIL. **Step 3:** Implement. **Step 4:** Ghostty Gate → PASS.
- [ ] **Step 5:** Commit `term: ghostty snapshot through render state, matching alacritty on the corpus`.



**Controller amendment (GE3 review):** (a) Kitty graphics: set `OPT_KITTY_IMAGE_STORAGE_LIMIT = 0` at engine setup (terminal.h:2180) so `a=q` gets no positive reply and no image memory is held — Screen drops images, alacritty never answers; add a test that a kitty `a=q` query produces no reply. (b) Held screen: `Session::screen()`/`screen_counted()` are called on demand (scroll, attach, jump); during a ghostty hold they would return a half-drawn frame. Cache the last released `Screen` while a hold is active and return it, so the trait promise 'clients never see a held screen' holds for on-demand reads too; test it. (c) Fix the `CELL_PX` comment (no size reports are sent: OPT_SIZE callback unset).

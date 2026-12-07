### Task GE3: `GhosttyEngine` core (M)

**Files:**
- Create: `crates/term/src/engine/ghostty/mod.rs` (with stub `render.rs`, `history.rs` and `state.rs` that `todo!()` behind `#[cfg(...)]`, so GE5, GE6 and GE7 fill bodies only)
- Modify: `crates/term/Cargo.toml`: `[features] ghostty = ["dep:twenty2nd-ghostty-vt-sys", "twenty2nd-ghostty-vt-sys/link"]` and `[target.'cfg(target_os = "macos")'.dependencies] twenty2nd-ghostty-vt-sys = { path = "../ghostty-vt-sys", optional = true }`. Also `engine/mod.rs` (the `Ghostty` arm of `new_engine`; `available()`), `.github/workflows/ci.yml` (the `ghostty` job runs Ghostty Gate lines 1–2), `crates/ghostty-vt-sys/src/extra.rs` (appends).

**Interfaces:**
- Consumes: GE1 sys crate; GE2 trait, `EventProxy` methods, `engine_conformance!`.
- Produces: `GhosttyEngine::new(size: Size, sink: EventProxy) -> anyhow::Result<GhosttyEngine>`, `GhosttyEngine::raw(&self) -> GhosttyTerminal` (for the submodules), and `impl TermEngine` with `write`, `sync_deadline`, `end_sync`, `resize`, `size`, `cursor_line`, `kind` implemented here. The rest delegate to the submodule stubs.
- Options at creation: those in Global Constraints. Callbacks: `OPT_BELL` → `sink.bell()`, `OPT_TITLE_CHANGED` + `DATA_TITLE` → `sink.set_title`, `OPT_WRITE_PTY` → `sink.pty_write`, `OPT_RENDER_HOLD` → records the hold start. Deadline = start + 150 ms (alacritty's `SYNC_UPDATE_TIMEOUT`), and `end_sync` turns DEC mode 2026 off through the mode-set API. The OSC callbacks in D2 stay unset.
- Resize: `ghostty_terminal_resize(cols, rows, 0, 0)`; the cell pixel size is unknown to the daemon, and 0 is documented as unknown. If the header says otherwise, use 1 and note it in the report.

- [ ] **Step 1:** Instantiate `engine_conformance!(ghostty, …)` under the cfg. Add `#[ignore = "GE5"]` / `"GE6"` to the conformance tests that need snapshot or history (listed in the report), and add `callbacks_never_reenter` (a bell inside a long write queues and does not deadlock) and `drop_frees_after_callbacks` (create and drop 1000 terminals with callbacks; no leak per `ghostty_terminal_*` alloc counters if exposed, otherwise none of the 1000 drops crashes).
- [ ] **Step 2:** Ghostty Gate line 2 → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Ghostty Gate lines 1–2 → PASS. Main Gate → PASS, which shows the feature-off build is unchanged.
- [ ] **Step 5:** Commit `term: libghostty-vt engine core behind the ghostty feature (macOS)`.



**Controller amendment (after GE2 review):** the trait now also has `fn alt_screen(&self) -> bool` (GE2 fix round 1). Implement it in `GhosttyEngine` from `DATA_ACTIVE_SCREEN`; no `todo!()`. The held-output check is alacritty-only; the conformance contract only says clients never see a held screen (GE4 skips the wakeup).

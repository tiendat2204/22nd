### Task 4: Readable type sizes and brighter labels

**Files:**
- Modify: `crates/ui/assets/design.tokens` (`font.body_size = 13`, `font.side_size = 13`, `font.side_line = 20`, `font.cap_size = 11`, `font.state_size = 11`, `font.term_size = 14`, `font.term_line = 22`), `crates/app/src/sidebar.rs`, `crates/app/src/status_line.rs`, `crates/app/src/terminal_view.rs` (caps labels and header text use `dim`, not `faint`)
- Test: existing layout/visual tests; `crates/ui/tests/` token tests

- [ ] **Step 1: Write the failing test** `caps_labels_use_dim` in `sidebar.rs` tests: the column header and counts labels in `sidebar::show`'s painted output use `t().dim` (assert through the existing shape audit or by checking the colour of the text shapes the test harness collects).
- [ ] **Step 2: Run** `cargo test -p twenty2nd sidebar` — FAIL.
- [ ] **Step 3: Implement** the token values and label colours. Row heights that derive from line heights grow with them; fixed pixel constants that no longer fit (e.g. `FOOT_ROW_H`, `AGENT_W`) are raised to fit 13 px text.
- [ ] **Step 4: Run** `cargo test --workspace` — PASS; update layout snapshots whose sizes changed on purpose (listed in the commit body).
- [ ] **Step 5: Commit** `ui: 13 px UI text, 14 px terminal, labels in dim`.


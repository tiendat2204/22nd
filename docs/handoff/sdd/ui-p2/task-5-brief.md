### Task 5: Rex pane header

**Files:**
- Modify: `crates/app/src/workspace_view.rs` (`pane_header`, `pane_header_right`, related helpers and tests)
- Test: `crates/app/src/workspace_view.rs` tests, `group_tests.rs`

**Interfaces:**
- Consumes: Task 1 `display_title`, Task 2 `Command::ZoomPane`, Task 3 `Program`/icon helper, Task 4 header height/padding, `controls::agent_badge` / `PaneStatus`.
- Look (mockup v5 `.ph`): on the pane background, no bottom rule; left: program icon (16 px logo or `Icon::Terminal` in `faint`), title (`display_title`, 14 px Inter-like → use the UI font at 14 px semibold, `fg`; unfocused panes `dim`); right: status text in mono 11 px (`running · 4m` using the session's run start if available else `running`; `needs you`; `done`; nothing for Idle/None) coloured by status (`running` / `waiting` / `running` / —), the status mark, then four icon buttons 26×26 radius 6 with hover `surface`: split right (`Icon::Columns2` → `Command::SplitRight`), split down (`Icon::Rows2` → `SplitDown`), maximize/restore (`Icon::Maximize2`/`Minimize2` → `ZoomPane`), close (`Icon::X` → `ClosePane`, which keeps today's running-agent confirmation). Buttons act on *this* pane (focus it first).
- Ruling (plan): the prompt-style segments (`➜ repo git:(branch) ✗ name` / `PS C:\…>`), the Δ/ahead badges, `[id]` and the stop plate leave the header — the sidebar row and status line already carry branch/Δ/ahead, and close replaces stop. Keep `header_segs` only if still used elsewhere; otherwise delete it with its tests.
- Narrow panes (Review Focus 5): drop buttons left-to-right (split right, split down, maximize) before cutting the title; close stays while the pane is ≥ 120 px.

- [ ] **Step 1: Write the failing tests** `header_shows_icon_title_status_and_buttons`, `header_buttons_run_commands_on_this_pane` (click split right on an unfocused pane → that pane is split), `maximize_button_toggles_zoom`, `long_title_is_cut_before_buttons` (Review Focus 1), `narrow_pane_drops_buttons_in_order` (Review Focus 5), `close_button_confirms_running_agent`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `panes: Rex header with title, status and split / maximize / close`.


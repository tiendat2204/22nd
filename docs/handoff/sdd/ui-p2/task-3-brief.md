### Task 3: Tab capsules

**Files:**
- Modify: `crates/app/src/tabs.rs` (`show`, `Plan`, `MIN_TAB_W`, drawing), `crates/app/src/workspace_view.rs` (what each `TabInfo` carries), `crates/app/src/sidebar.rs` (audit whitelist)
- Test: `crates/app/src/tabs.rs` tests, `crates/app/src/visual_check.rs`

**Interfaces:**
- Consumes: Task 1 `display_title`; phase-1 `PaneStatus`, `status_mark`, `logos::texture`, `Icon::Terminal`.
- Produces: `TabInfo` gains `title: String` (from `display_title` of the tab's focused session), `program: Program` (`pub enum Program { Claude, Codex, Shell }`), `status: PaneStatus` (most urgent of the tab's sessions, `pane_status::most_urgent`).
- Look (mockup v5 `.capx`): capsule 30 px tall, radius 15, 6 px gap between capsules, `surface`-ish fill `t().surface` for inactive and `t().card` + 1 px top highlight + soft shadow for active (active label `fg`, inactive `dim`); left: 22×22 rounded (7 px) square tinted with the program colour at ~20 % (`claude` for Claude, `codex_ink`-based neutral for Codex, `running` for Shell) holding the logo (14 px) or `Icon::Terminal`; then the title (13 px), then the status mark (Task-6-phase-1 `status_mark`) when the status is Running/Waiting/Done; close `X` appears on hover in place of the mark area (or right of it if the mark is shown). Tab number/`★` dirty marker from today stays only if needed for keyboard hints (`⌘1…`): keep the active tab marker as the active style, drop the textual `N:` prefix.
- `MIN_TAB_W` raised so a capsule shows icon + 6 chars + `…` at 13 px (parked from phase 1); `fit_widths` keeps its behaviour.
- Keep drag-to-reorder, drop slots, group bars, tool buttons on the right.

- [ ] **Step 1: Write the failing tests** `capsule_shows_program_icon_title_and_status`, `long_title_is_ellipsized_inside_capsule` (Review Focus 1), `many_tabs_shrink_to_min_without_overlap` (Review Focus 2: 20 tabs at 800 px), `close_appears_on_hover_and_closes`, `drag_reorder_still_works`, and extend the frame audit to accept radius 15 / 7 only inside tab bars.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` — PASS.
- [ ] **Step 5: Commit** `tabs: Rex capsules with program icon, title and status`.


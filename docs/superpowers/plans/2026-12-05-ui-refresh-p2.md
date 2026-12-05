# UI refresh, phase 2: Rex tab capsules, pane chrome, pane headers, sidebar toggle

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give 22nd the Rex look the owner approved: rounded tab capsules with program icon, task title and status; rounded gapped panes with an active outline and dimmed inactive panes; a Rex pane header with title, status and split / maximize / close buttons; a sidebar show/hide toggle.

**Architecture:** 22nd has tab *groups* (`group_view.rs`), each with its own tab bar row (`tabs.rs::show`) and a split tree of panes per tab (`panes.rs`). Phase 2 restyles those in place: each group bar's tabs become capsules (the first bar sits in the title row as today), panes get gaps/rounding/outline, and the pane header (`workspace_view.rs::pane_header`) is rebuilt. Two new commands back the new buttons: `ZoomPane` (maximize/restore a pane inside its tab) and `ToggleSidebar`.

**Tech Stack:** Rust, egui/eframe 0.38; existing crates only.

**Spec:** `docs/superpowers/specs/2026-12-04-ui-refresh-design.md` — sections 4 (tab bar), 5 (panes), the Constraints (rounded language approved) and "Calls made after the builder check" (items 3, 8). Mockups: `docs/design/ui-refresh/mockup-v5.html` (main window, Settings closed). Phase-1 handoff: `docs/handoff/sdd/ui-p1/progress.md` (rulings R1–R9 bind; R7 = PaneStatus semantics).

## Global Constraints

- Never write to `~/.claude`, `~/.codex`, `~/.claude.json`; never log, print or store credentials or tokens.
- Tests never touch the real data root (`TWENTY2ND_HOME` temp dirs, `test_env`); app tests pin `Scheme::Dark` and `Platform::Mac` as the Harness does.
- Both platforms: `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy --workspace -- -D warnings`, `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo test --workspace` and `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` all clean.
- Idle RAM ≤ 150 MB app + daemon; idle CPU not measurably higher; nothing repaints continuously while idle (the Running spinner repaints only while visible and the window is focused).
- Colours only from `twenty2nd_ui::theme::t()`; every text colour ≥ 4.5:1 on its background in both themes (ruling R6); solid fills carry `t().ink_on(fill)` text.
- Rounded language (owner-approved): capsule tabs fully rounded (30 px tall → radius 15), pane radius 11, rows/buttons 6 px, small plates 4 px. Extend the phase-1 shape audit (`sidebar::assert_frame_shapes`) to whitelist exactly the radii this phase introduces, in the regions that use them.
- Status semantics are ruling R7 via `crate::pane_status::{PaneStatus, StatusTracker}` and `controls::agent_badge`; never re-derive status from `AgentState` directly.
- Existing behaviour stays: tab groups, drag to reorder / move tabs between groups, group-close merge, split / close / focus commands, find bar, selection, scrollback.

## Review Focus

1. A program sets a very long title (200 chars, or with emoji/CJK): the capsule and the pane header cut it with `…`, never overlap the status mark or buttons. Tests in Tasks 3 and 5.
2. Narrow window with many tabs: capsules shrink to their minimum and the existing overflow behaviour (scroll/arrows) still works; no capsule overlaps another. Test in Task 3.
3. The zoomed pane's session exits or the pane is closed, or the user splits while zoomed: zoom clears and the other panes come back; no blank tab. Test in Task 2.
4. Dragging a divider in the new 8 px gap still resizes; clicking in the gap does not focus or select anything. Test in Task 4.
5. A pane too narrow for all header buttons: buttons drop from left to right (split right, split down, maximize) before the title; close stays as long as the pane is ≥ 120 px wide. Test in Task 5.

---

### Task 1: Display titles

**Files:**
- Modify: `crates/app/src/tabs.rs` (next to `session_name`)
- Test: `crates/app/src/tabs.rs` tests

**Interfaces:**
- Produces: `pub fn display_title(info: Option<&SessionInfo>, shell: &str) -> String` and `pub fn strip_status_glyphs(title: &str) -> &str`.
  - Agent sessions (`info.status.agent.is_some()`) with a non-empty OSC title: the title with leading spinner/status glyphs stripped (Braille `U+2800..=U+28FF`, `✢ ✳ ✶ ✻ ✽ ✱ * · ● ○`, followed by whitespace) and outer whitespace trimmed.
  - Everything else: today's `session_name(info, shell)` (shell titles keep the last-path-component rule).
  - Empty after stripping → `session_name(info, shell)`.

- [ ] **Step 1: Write the failing tests** `strips_spinner_and_status_glyphs` (table: `"⠋ Fix quota bars"`→`"Fix quota bars"`, `"✳ Claude Code"`→`"Claude Code"`, `"✻  Editing  "`→`"Editing"`, `"plain"`→`"plain"`, `"⠋"`→`""`), `agent_uses_trimmed_osc_title`, `shell_keeps_last_path_component` (`"user@host:~/src/22nd"`→`"22nd"`), `empty_agent_title_falls_back_to_session_name`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd tabs::` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** — PASS.
- [ ] **Step 5: Commit** `tabs: display titles from the program's title, status glyphs stripped`.

### Task 2: ZoomPane and ToggleSidebar commands

**Files:**
- Modify: `crates/app/src/shortcuts.rs`, `crates/app/src/panes.rs`, `crates/app/src/workspace_view.rs`, `crates/app/src/chrome.rs`
- Test: those files' tests, `crates/app/src/fix_tests.rs` or `group_tests.rs`

**Interfaces:**
- Produces:
  - `Command::ZoomPane` — chord Mac `⌘⇧↩`, Windows `Ctrl+Shift+Enter`; `Command::ToggleSidebar` — Mac `⌘B`, Windows `Ctrl+Shift+B`. Add both to the platform shortcut tables and the launcher's command list like the other commands; check for chord collisions with the existing table (fail the table test if any).
  - `Tab.zoomed: Option<PaneId>` (`#[serde(skip)]`, not persisted); `Tab::toggle_zoom(&mut self)` zooms the focused pane or restores; `Tab::layout(rect)` (or the existing rect function) returns only the zoomed pane at the full rect while zoomed. Zoom clears on: split, close of any pane, focus change by command to another pane, the zoomed session exiting/disappearing.
  - `WorkspaceView.sidebar_hidden: bool` (persisted in `layout.json` with `#[serde(default)]`); `chrome::frame_layout(window, platform, sidebar_hidden: bool)` gives the sidebar width 0 when hidden (Mac title cell keeps room for the traffic lights + the toggle: `TRAFFIC_LIGHTS_WIDTH + 36`).

- [ ] **Step 1: Write the failing tests** `zoom_shows_only_the_focused_pane`, `toggle_zoom_restores`, `split_or_close_clears_zoom`, `exited_zoomed_session_clears_zoom` (Review Focus 3), `zoom_is_not_persisted`, `sidebar_hidden_frame_has_no_sidebar` (Mac and Windows), `sidebar_hidden_round_trips_in_layout_json`, `new_chords_do_not_collide`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `commands: zoom a pane, toggle the sidebar`.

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

### Task 4: Pane chrome

**Files:**
- Modify: `crates/app/src/workspace_view.rs` (pane layout ~2491, divider hit-testing ~3649), `crates/app/src/panes.rs` (`split_rect` gap), `crates/app/src/terminal_view.rs` (padding, dimming), `crates/ui/assets/design.tokens` (new layout tokens), `crates/app/src/sidebar.rs` (audit)
- Test: those files' tests

**Interfaces:**
- Produces: tokens `layout.pane_gap = 8`, `layout.pane_radius = 11`, `layout.pane_pad = 16`, `layout.pane_header_height = 36`; `panes::DIVIDER` becomes the gap (8) for layout while `DIVIDER_HIT` stays ≥ the gap; window background `t().window` behind panes and groups; each pane drawn as a rounded rect `t().pane` (inactive: `t().pane_inactive`); active pane outline 1.5 px `t().accent` (inside stroke, radius 11); inactive pane terminal *body* drawn dimmed: `pub fn dim_toward(c: Color32, bg: Color32, level: f32) -> Color32` in `twenty2nd_ui::theme`, level 0.55, applied to cell fg (not to selection fill, cursor, find marks, header); per-frame cache keyed by `(Color32, level)` or reuse the phase-1 per-frame cell colour pass.
- Single-pane tab: still rounded with the gap around it; no outline when the tab has one pane? → keep the outline on the focused pane always (ruling: outline = keyboard focus indicator).

- [ ] **Step 1: Write the failing tests** `panes_are_separated_by_the_gap`, `divider_drag_in_gap_resizes` and `click_in_gap_selects_nothing` (Review Focus 4), `inactive_body_is_dimmed_not_cursor_or_selection`, `dim_toward_endpoints` (`level 1.0` = identity, `0.0` = bg), `active_outline_uses_accent`; audit whitelist radius 11 inside the main area.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.** Terminal grids shrink with the new padding (resize is already sent on size change).
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `panes: rounded gapped panes, accent outline, dimmed inactive bodies`.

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

### Task 6: Sidebar toggle in the chrome

**Files:**
- Modify: `crates/app/src/chrome.rs` (`title_cell`), `crates/app/src/workspace_view.rs`, `crates/app/src/tabs.rs` (Windows: first group bar)
- Test: `crates/app/src/chrome.rs` tests, `visual_check.rs`

**Interfaces:**
- Consumes: Task 2 `Command::ToggleSidebar`, `sidebar_hidden`, `frame_layout(.., sidebar_hidden)`.
- Look: a 28×28 icon button (`Icon::PanelLeft`, `faint`, hover `surface`, radius 6) — Mac: in the title cell right after the traffic lights' room, before the Doto `22nd` (when the sidebar is hidden the title cell is only traffic lights + toggle, the Doto title and version are hidden); Windows: at the left end of the first group's tab bar. Tooltip "Hide sidebar ⌘B" / "Show sidebar ⌘B" (Ctrl+Shift+B on Windows).
- Drag regions stay where nothing is clickable.

- [ ] **Step 1: Write the failing tests** `toggle_button_hides_and_shows_sidebar` (Mac and Windows), `hidden_sidebar_keeps_traffic_lights_room`, `drag_region_excludes_toggle`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `chrome: sidebar show/hide toggle`.

### Task 7: Phase-2 check

- [ ] **Step 1:** all Global-Constraints commands clean.
- [ ] **Step 2:** `scripts/measure-rss.sh --idle 10` — ≤ 150 MB, idle CPU within 0.5 pp of phase 1 (0.30 %); busy-terminal CPU (a loop printing every 50 ms) in Dark and Light, focused/unfocused, compared with phase 1's 8.1/8.3/8.0/8.4 %.
- [ ] **Step 3:** screenshots on the 22nd repo, Dark and Light (`TWENTY2ND_SCHEME`), with two panes split and two tabs (one agent-like long title), compared with mockup v5; list differences for the owner.
- [ ] **Step 4:** commit fixes only; push only on the owner's go-ahead.

## Parallel batches (for the controller)

- Batch A (independent): Tasks 1, 2, 4 — separate worktrees; Tasks 2 and 4 both touch `workspace_view.rs` in different regions (commands/zoom vs pane drawing); merge 1 → 2 → 4.
- Batch B: Tasks 3 and 6 in parallel after Batch A (3: `tabs.rs`; 6: `chrome.rs` + Windows bar slot — coordinate the first-bar left slot: Task 6 owns it, Task 3 leaves a `leading: f32` reserved width parameter in `show`).
- Then Task 5 (needs 1, 2, 3, 4), then Task 7.

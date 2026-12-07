### Task G1: status surfaces on tabs, pane headers and the sidebar (M)

**Files:** Modify `crates/app-gpui/src/{tab_status.rs, kit/status_mark.rs}`, `crates/app-gpui/src/shell/{tab_bar.rs, header.rs}`, `crates/app-gpui/src/sidebar.rs` (row tooltip).

**Interfaces:**
- Consumes: S8 `attention`, A0 `MarkKind::Error`.
- Produces: `kit::status_mark(kind, theme, phase, progress: Option<u8>)`: a static pie (`running`, 11 pt) when `progress` is `Some`, else today's spinner; `MarkKind::Error` = a dot in `theme.error` with a 1.5 pt ring; the tab capsule title becomes the blocked `msg` (ellipsised, `dim` weight swap to `fg`) while Waiting with a message; the pane header status text reads the `msg` when unfocused; the sidebar row tooltip lists the blocked messages of its worktree. Spinner frames only on unfocused tabs (the focused pane's tab shows a static mark).
- Contrast (A0b): `tab_status::contrast_pairs` also carries A0's two new text pairs: the pane header's "error" text in `theme.error` on the header background (`pane_header_right`), and the ERR badge (`ink_on(error)` on `theme.error`).
- [ ] **Step 1: Tests** (Harness, constructed core): `blocked_tab_shows_message_as_title`, `message_cleared_when_state_changes`, `error_mark_uses_error_colour`, `progress_draws_pie_not_spinner`, `focused_tab_requests_no_spinner_frames` (`render_count` flat 2 s), `tab_status_pairs_meet_4_5`.
- [ ] **Step 2–5:** `scripts/cargo.sh test tab_status header`, GPUI Gate, commit `app-gpui: program status on tabs and headers`.


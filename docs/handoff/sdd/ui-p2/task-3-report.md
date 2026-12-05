# Task 3 report: Tab capsules

Status: DONE_WITH_CONCERNS (minor, see Concerns)
Worktree: /Users/admin/WebstormProjects/22nd-p2-t3, branch ui-p2-t3
Commit: cf998bd `tabs: Rex capsules with program icon, title and status` (on 8638684)

## What was implemented
- `TabInfo` gains `title` (display_title of the focused session), `program: Program`
  (`pub enum Program { Claude, Codex, Shell }`, `Program::of(Option<AgentKind>)`), `status: PaneStatus`
  (`pane_status::most_urgent` over the tab's sessions). `agent: bool` removed; `name` kept (launcher label).
- Capsules (mockup v5 `.capx`): 30 px tall, radius 15, 6 px gap before each; inactive `t().surface` / `dim`
  label (hover: `fg`); active `t().card` / `fg`, plus 1 px top highlight (dark) and soft shadow when the bar is
  Only/Focused (Unfocused group: flat card). Left: 22×22 radius-7 tinted square (claude 20 %, codex_ink 14 %,
  running 20 %) with the 14 px logo or `Icon::Terminal` (13 px, `running`); title 13 px (`fonts::body()`), cut
  with `…` and clipped to its own rect; status mark (`status_mark`) for Running/Waiting/Done only
  (`PaneStatus::shows_mark`); close `X` only on hover, right of the mark (or at the mark's place when none).
  No `N:` prefix. Capsule max width 260 (mockup).
- `MIN_TAB_W` 112 → 150 (icon + ≥6 chars + `…` with mark and close); `fit_widths` unchanged.
- `pub(crate) fn paint_program_icon(painter, rect, program, size)` for Task 5 (picks the smallest logo raster
  ≥ physical size).
- `TabBarOptions.leading: f32` (default 0.0): `show` and `Plan::new` lay the bar out right of it, and `show`
  now paints/senses nothing in that slot (bar fill, bottom rule and focus accent included).
- Shape audit: `tabs::square_capsules` / `assert_tab_bar_shapes` accept radius-15 capsules (height 30, plus the
  active shadow), the radius-7 22×22 icon squares and status-mark circles only inside them, and only in clips of
  tab-bar height (CAP_H..=BAR_H). `sidebar::assert_shapes_with_sidebar` uses it for the non-sidebar part; Task 4's
  `main`/`outline`/`pane` whitelisting in `assert_frame_shapes` untouched.
- Drag-to-reorder, drop slots, group bars, tool plates, `…` overflow, scrolling unchanged.

## Kept / changed from the WIP
Kept: nearly all of tabs.rs (layout, painting, tests), pane_status `shows_mark`, sidebar hook, tab_info.
Changed:
- Test bug: `capsule_shows_program_icon_title_and_status` counted logo images as `Rect` with a brush; egui 0.38
  `Painter::image` emits a textured `Mesh`. Fixed the assertion (this was the one failing test).
- `leading`: WIP still painted the bar fill / bottom rule (and accent) across the leading slot; now strictly
  free. Test tightened (focus = Focused, nothing at x < leading).
- Extracted the icon drawing into reusable `pub(crate) paint_program_icon` (Task 5).
- Audit: tab-bar clip test tightened to heights CAP_H..=BAR_H; audit test adds a short-clip case.
- `tab_info`: program now follows the focused session only (WIP fell back to any agent in the tab), so icon and
  title always describe the same session; status stays most-urgent of all. Test extended: split off a shell,
  focus it → Shell program, shell title, still Running status. Cleaned the odd single-element loop.
- `BarFocus` docs updated (no more "inverted"). Added visual_check test `title_row_shows_tab_capsules`.

## Tests (tabs.rs unless noted)
capsule_shows_program_icon_title_and_status, long_title_is_ellipsized_inside_capsule (200 x / emoji / CJK,
hovered each in turn: title ends with `…`, inside its rect, clear of mark and close), many_tabs_shrink_to_min_without_overlap
(20 tabs at 800 px: all at MIN_TAB_W, scrolls, gaps ≥ 6, parts ordered, drawn inside bar, audit, active 0/19 revealed),
close_appears_on_hover_and_closes, drag_reorder_still_works, capsule_audit_accepts_rounding_only_inside_tab_bars,
min_width_shows_icon_six_chars_and_ellipsis, capsule_text_meets_contrast_in_both_themes, leading_keeps_room_free_at_the_left;
workspace_view: tab_info_carries_title_program_and_status; visual_check: title_row_shows_tab_capsules.

## TDD evidence
The named tests and implementation were already in the WIP, so a clean RED for them against HEAD is a compile
failure (new types/consts). RED observed in this session:
- `cargo test -p twenty2nd` on the WIP → `capsule_shows_program_icon_title_and_status` FAILED
  (`assertion left == right failed, left: 0, right: 2` at tabs.rs:1269) — 564 passed, 1 failed.
- Tightened leading test against WIP `show` (temporarily restored): `cargo test -p twenty2nd tabs::tests::leading`
  → panicked: `Rect(RectShape { rect: [[0.0 0.0] - [800.0 36.0]] ... fill: #0B_0B_0E_FF ...}) in the leading slot`,
  0 passed 1 failed.
GREEN: `cargo test -p twenty2nd tabs::` → 24 passed (dark and light); new workspace_view and visual_check tests pass.

## Verification (final)
- `cargo fmt --all -- --check`: clean
- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo clippy --workspace -- -D warnings`: clean
- `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: clean (target installed)
- `cargo test --workspace`: all ok (app 566 passed, 3 ignored; all other suites ok)
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 566 passed, 3 ignored

## Files changed
crates/app/src/tabs.rs, crates/app/src/workspace_view.rs, crates/app/src/pane_status.rs,
crates/app/src/sidebar.rs, crates/app/src/visual_check.rs

## Self-review
- Close plate area is always reserved at the capsule's right (shown only on hover) so titles do not reflow on
  hover; costs ~28 px of title room per capsule.
- Spinner repaint: `status_mark` already limits repaint to visible + focused; the capsule passes the strip painter
  (clipped to the viewport), so scrolled-out capsules do not keep the UI awake.
- Hover uses `rect_contains_pointer(vis)` so the capsule stays "hovered" while the pointer is on its close plate;
  suppressed while any drag payload exists.
- `tab_label` (`N:name*`) remains only for the launcher's tab list (workspace_view), not the bar.

## Concerns
- Program now follows the focused session only (WIP/older behaviour: bot icon if any pane ran an agent). The
  launcher's `tab_icon` follows suit. Flip back if the controller prefers "any agent in the tab".
- Title font is the app's monospace body (13 px), not the mockup's Inter; consistent with the chrome's existing
  fonts.
- Codex tint uses 14 % of `codex_ink` (WIP choice, "neutral") rather than 20 %; not visually verified in a running
  app (no screenshot run).
- The audit identifies tab bars by clip height (30..=36 px), not by position; a capsule-shaped rect elsewhere in a
  clip of that height would also pass.

# Phase-2 final fix wave — report

Branch `ui-refresh-p2`, base `06c9372`. Four commits:

| SHA | Subject |
|---|---|
| `b66600f` | panes: run age from the process start; Light inactive dim meets 4.5:1 |
| `3439801` | panes: header fixes (exited zoom, one-pane maximize, deferred commands, tooltips) |
| `f214ac3` | tabs: plain row, eye and ⌘ buttons, solid program plates |
| `2c30412` | chrome: one Windows toggle slot, toggle over CHANGES, audit follows the sidebar state |

`launcher_tests.rs` and the Harness's poll/settle logic are untouched.

## Section A — review findings

**A1 Run age from the real run start** (`b66600f`). New `WorkspaceView::run_age(session, now, now_unix)`:
`now_unix − SessionDetail.fg_started_unix` when the detail is cached, else first-seen `run_since`, else `None`
(plain `running`). `pane_header` uses it with `status_line::now_unix()`.
Test `group_tests::run_age_comes_from_the_process_start`: a detail started 2 h 5 s ago shows `running · 2h 0m`
in the first frame after it is set; without a detail `run_since` 240 s ago shows `running · 4m`; with neither, `None`.
RED (stub that kept the old `run_since`-only age): panicked at the `running · 2h 0m` assert. GREEN after the change.

**A2 Light inactive dim ≥ 4.5:1** (`b66600f`). `INACTIVE_TEXT` became `inactive_text(theme)`: Dark 0.55, Light 0.62.
Test `group_tests::inactive_pane_text_meets_contrast_in_both_themes`: `dim_toward(term_fg, pane_inactive, level)`
≥ 4.5:1 against `pane_inactive` in both themes (pure, no global theme switch). RED with 0.55 for both (Light failed);
GREEN with the per-theme level.

**A3 Exited zoom** (`3439801`). `clear_exited_zooms` keeps `zoomed_alive` (zoomed sessions seen alive last frame) and
clears a zoom only when such a session is now exited. An already-exited pane can be zoomed and stays zoomed.
Tests: existing `exited_zoomed_session_clears_zoom` (alive → exited clears) still passes; new
`an_exited_pane_can_be_zoomed_to_read_it`. RED: zoom was cleared at once (assert "an exited pane stays zoomed"). GREEN.

**A4 One-pane tabs: no Maximize** (`3439801`). `header_fit(.., zoom)` leaves `Zoom` out when the tab has one leaf
(`pane_header` gets `(zoomed, zoomable)`). Test `one_pane_tab_has_no_maximize` (view: no Maximize2 glyph, the other
three present; fit: `[SplitRight, SplitDown, Close]`, narrow → `[Close]`). RED: Maximize glyph present. GREEN.

**A5 Deferred header commands** (`3439801`). `panes()` returns `PaneClicks { header, focus }`; `groups_ui` collects
them and runs them after every group is drawn, before the bar actions. A `#[cfg(test)]` assert in `groups_ui`
compares the selected worktree's group shape (groups, tabs, leaves, focus, zoom — not ratios) before/after each group
is drawn. RED: with the header command re-inlined, `header_buttons_run_commands_on_this_pane` panicked
"group GroupId(1) changed mid-frame". GREEN with the deferral (all header/group tests pass).

**A6 One logo painter** (`f214ac3`). `tabs::paint_logo(painter, rect, program, size, ink: Option<Color32>)` is used by
the pane header (`ink = None`: coloured 16 px logo, `faint` terminal glyph; no plate) and the capsule (adds the solid
plate, `ink = Some(ink_on(fill))`). `paint_program_icon` (with its false "shared with the header" comment),
`program_tint` and the header's own `paint_header_icon` are gone. Covered by `header_shows_icon_title_status_and_buttons`
(unchanged, passes) and `program_plate_is_solid_with_contrasting_glyph`.

**A7 Stable header fit** (`3439801`). `reserved_status(text)`: a running text no longer than `running · 59m`
measures as that template; the title also keeps clear of the reserved width, so it isn't re-cut as the age ticks.
Test `header_fit_holds_while_the_age_ticks` (fits identical for ages 0 s … 59 m at every width 100–700).
RED: fits differed (stub returned the text). GREEN.

**A8 Windows toggle over CHANGES** (`2c30412`). `DiffView::set_leading(w)` keeps the header's left slot free;
`changes_ui` on Windows sets `TOGGLE_LEADING` and draws `chrome::sidebar_toggle` in `bar_toggle_slot(head)`.
Test `windows_toggle_stays_reachable_over_changes` (Platform::Windows, sidebar shown and hidden): toggle glyph at
the slot, `← BACK` starts right of it, hover frame passes `assert_frame_shapes`, the click toggles the sidebar and
CHANGES stays open. RED: "no toggle at [318.0 18.0]". GREEN.

**A9 Tooltips with shortcuts** (`3439801`). `HeaderButton::spec(zoomed, platform)` → `"Split right ⌘D"`,
`"Split down ⌘⇧D"`, `"Maximize ⌘⇧↩"`, `"Restore ⌘⇧↩"`, `"Close pane ⌘W"` via `shortcuts::hint`.
Test `header_button_tooltips_carry_their_shortcut` (Mac strings + a Windows hint). RED: plain labels. GREEN.

**A10 Frame audit follows the sidebar state** (`2c30412`). `sidebar::assert_frame_shapes(shapes, platform,
sidebar_hidden, popover)` uses `frame_layout(.., sidebar_hidden)` for the sidebar partition, the main area and the
toggle area, then `assert_shapes_with_sidebar(&shapes, frame.sidebar)`. All callers pass `h.view.sidebar_hidden()`
(or `false` for fixed frames). `visual_check` gained a private `check_frame(.., sidebar_hidden)`; the public
`check(out, ppp, platform)` keeps its signature (launcher_tests calls it) and audits a shown sidebar;
`hidden_sidebar_audit_at_scales` uses `check_frame(.., true)`.
Test `sidebar::tests::frame_audit_follows_the_sidebar_state`: a sidebar-radius row in the sidebar area passes when
shown, fails when hidden. RED (implementation forced to the shown layout): "sidebar rules applied to a
hidden-sidebar frame". GREEN.

**A11 Cheap deferred** (`2c30412`). `chrome::bar_toggle_slot(bar)` (non-test) replaces the hand-built Windows slots in
`toggle_slot` (cfg(test)), `group_bar` and `group_tests::toggle_center` (now just `toggle_slot(&frame, platform)`).
`hidden_sidebar_keeps_traffic_lights_room` uses `LAYOUT_TITLE_HEIGHT` instead of `36.0` and asserts the title cell is
`HIDDEN_TITLE_WIDTH`. Covered by the toggle tests (all pass).

## Section B — owner's Rex changes

**B1 Plain tab row** (`f214ac3`). The hatching is gone; the empty strip is the bar's `bg`; the title-row strip still
drags (`drag_window`), other bars don't. Test `tabs::tests::tab_row_is_plain` (no `hatch` segments, one `bg` fill of
the bar, StartDrag only with `drag_window`). RED: "hatched tab row". GREEN.

**B2 Eye + ⌘** (`f214ac3`). `TabBarOptions` lost `split_plates`, gained `title_buttons: Option<TitleButtons
{ changes_dot }>` and `platform`; `TabAction` lost `SplitRight/SplitDown`, gained `Changes`/`Launcher`. Buttons are
28×28 `chrome::icon_button`s (radius 6, `faint` 15 pt glyph, `surface` hover plate, tooltip `Changes ⌘⇧C` /
`Open launcher ⌘T` from `shortcuts::hint`), row right-aligned (gap 4, pad 6). The eye has a 6 px `accent` dot at its
top-right when the selected worktree has dirty files. A bar of several groups keeps an icon-only close-group `X`.
Narrow bars fold the buttons (and `+` when needed) into the existing `…` menu. `controls::Action::{SplitRight,
SplitDown, CloseGroup}` were removed (unused). `tabs::square_capsules` (used by `assert_frame_shapes` through
`assert_tab_bar_shapes`) accepts the 28×28 r6 plates and the accent r3 dot only in the bar's right-end button row
(`TOOLS_MAX_W`); the same plate elsewhere in a bar is still flagged.
Tests: `tabs::tests::bar_buttons_are_icon_only_at_the_right_end` (order, no split glyphs or chord text, dot on/off,
hover plate, audit, clicks → Changes / Launcher / CloseGroup, stray plate flagged);
`tabs::tests::narrow_bars_keep_close_group_and_the_title_buttons_at_120_190_and_250` (menu items);
`tabs::tests::bar_buttons_degrade_to_a_menu_but_never_vanish` (replaces the split-plate mode test);
view-level `group_tests::title_bar_shows_eye_and_command_buttons` (only the top-right bar, X on both bars, ⌘ opens
the launcher, eye opens CHANGES, dot after the worktree reports 2 dirty files, frame audit with hover);
`closing_a_group_moves_its_tabs_and_stops_nothing` updated to click the X glyph.
RED: these use the new API, so their RED was a compile failure; `closing_a_group…` failed behaviourally (the old
plate position now hits ⌘). GREEN after the change.

**B3 Idle shows nothing** (`3439801`). The header's mark is filtered by `PaneStatus::shows_mark` (Running, Waiting,
Done only); `pane_header_right` already gave no text for Idle/None. Test `idle_pane_header_shows_no_mark`
(run then quiet on the focused pane → Idle: no circle/path and no status text in the header). RED: the idle dot was
drawn. GREEN.

**B4 Solid program plates** (`f214ac3`). `tabs::program_plate(theme, program) -> (fill, ink)`: Claude `claude`,
Shell `running`, Codex `dim` (the theme's pale neutral); ink `theme.ink_on(fill)`. Logos are drawn from new
`twenty2nd_ui::logos::mask_texture` (white mark with the logo's alpha, derived from the build-time raster) tinted with
the ink; the shell glyph is text in the ink.
Tests: `tabs::tests::program_plate_is_solid_with_contrasting_glyph` (pure: both themes, opaque fill, ink ≥ 3:1;
drawn in the current theme: each 22 px plate has its program fill and its glyph — mesh vertices or text — is the
ink); `twenty2nd-ui` `tests/logos.rs::mask_is_white_with_the_logo_alpha`. RED: compile failure (new API) for both.
GREEN.

## Final checks (all on `2c30412`)

| Command | Result |
|---|---|
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo clippy --workspace -- -D warnings` | clean |
| `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings` | clean |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo test --workspace` | 73 suites, 1321 passed, 0 failed, 8 ignored (no launcher flake hit) |
| `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` | 587 passed, 0 failed, 3 ignored |

## Calls made

1. **Which bar gets eye + ⌘:** the title-row bar touching the column's right edge (the window's top-right), so with
   groups side by side only the rightmost top bar has them.
2. **Button order:** close-group `X`, then eye, then ⌘, so eye and ⌘ sit in the corner.
3. **Overflow menu:** holds Close group, Changes, Open launcher (and New tab when `+` merges). The split-group
   entries left with the plates; splits stay in the launcher and on ⌘\ / ⌘⇧\.
4. **Codex plate colour:** `t().dim` (pale neutral in Dark, dark neutral in Light). "Same plate in Dark and Light" is
   read as the same treatment: every colour comes from `t()`, so the plate colours follow the theme.
5. **`paint_logo` signature:** has an extra `ink: Option<Color32>`, because the capsule's glyph must be one colour and
   the header's must not.
6. **A5 scope:** focus clicks on another pane are deferred too, not just header commands: they are the same kind of
   mid-frame group change, and the test-only invariant covers both.
7. **A7 template:** `running · 59m`. Past an hour the text can grow, so the fit can change once (at 1 h, 10 h);
   reserving `23h 59m` would take 4 more characters on every running header.
8. **⌘ while the launcher is open:** does nothing; it doesn't close it. Esc or ⌘T closes it, as before.
9. **visual_check:** the public `check` keeps its 3-argument signature, so `launcher_tests.rs` stays untouched.

## Concerns

- The view-level `title_bar_shows_eye_and_command_buttons` and the B4 render test were written right after their
  implementation, or against a new API, so their RED was a compile error rather than an observed behavioural
  failure. The pure and unit tests for the same items did show behaviour.
- The plate whitelist is positional: a 28×28 r6 plate or 3 pt accent dot in the right-end `TOOLS_MAX_W` of any
  bar-height clip passes. That is tighter than "anywhere" but doesn't check which bar.
- Not checked on a real window. Worth a look: the eye/⌘ spacing (pad 6, gap 4) against the mockup, and the Light
  Codex plate (dark grey).

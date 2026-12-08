# Task L report: Rex layout without a tab bar (G1, G2, G14)

## Covered
- **G1:** Left and Right are the sidebar layout. No group draws a bar (capsule or vertical), and
  no tab rects are recorded. Above and Below keep their bars. Left is the gpui default through a
  one-time core migration, `Settings::adopt_rex_layout` (marker `rex_layout`, written only when
  true). On adoption, Above becomes Left, the Accent outline becomes Off and the theme dimming
  becomes 70 %; values the owner chose are kept. egui never calls it and `Settings::default()` is
  unchanged. `app::start` adopts after the load and does not save. Until a setting changes,
  adopting again gives the same values, and the first save records the marker, so a later choice
  of Above stays.
- **G2 (Mac):** no title strip in Left/Right. `main` starts at the window top. The title cell
  (lights, toggle, eye/⌘/+) is only the sidebar's top, with no bottom rule. With the sidebar
  hidden, the cell floats unfilled over the top-left card, and that card's header is planned from
  the cell's right edge (Rex §2). Windows keeps its 36 pt strip in Left, because the toggle lives
  there.
- **Drag regions:** the title cell keeps its drag areas, and the margin over the cards at the
  window top now drags the window (`GroupPlan::drag_top`, clipped after a floating cell). It
  works for the empty state too.
- **G14:** cards with a 7 pt margin (14 pt at the left with the sidebar hidden) and 7 pt gaps.
  Core's splits stay 8 pt (`DIVIDER`, shared with egui), so `card_rect` grows each card 0.5 pt
  into inner dividers. Card radius is 12 (new `radius.pane` token in the scale), with no focus
  ring by default and inactive panes at 0.7.

## Files
- core: `prefs/settings.rs` (field, migration, test), `prefs/actions.rs`, `diagnostics.rs`
- design: `assets/design.tokens`, `src/tokens_schema.rs` (`layout.card_margin/gap/gutter`, `radius.pane`)
- gpui src: `shell/groups.rs`, `shell/pane.rs`, `shell/empty.rs`, `shell/mod.rs` (title_cell
  only), `kit/radius.rs`, `app.rs` (one call)
- gpui tests: `support/mod.rs` (`Harness::with_bars`), `groups.rs`, `dnd.rs`, `flows.rs`,
  `launcher.rs`, `tab_status.rs`, `shell.rs`, `settings_window.rs`, `radii.rs`

## Tests
- New in groups.rs: Left is the default and draws no bars or tab rects (Left and Right), the
  cards keep the Rex margins, gaps, radius, no ring and 70 %, the hidden-sidebar cell shares the
  top-left header, and the window drags from the title area and the top margin. New in core:
  `adopt_rex_layout_migrates_above_to_left_once`.
- Ported, not deleted:
  - These files now run on `Harness::with_bars()` (Above, as before): dnd.rs, flows.rs,
    tab_status.rs, and groups.rs's existing tests.
  - The two bar-`+` tests in launcher.rs also run on Above.
  - `left_and_right_stack_capsules_vertically` became `left_and_right_draw_no_capsule_column`.
  - `dragging_a_tab_down_the_left_column_reorders_it` became
    `the_left_layout_has_no_bar_to_drag_tabs_from`.
  - `vertical_bar_shows_blocked_message` became `below_bar_shows_blocked_message`.
  - `bar_loses_eye…` and `hidden_sidebar_restores_bar_buttons` now use Below for the strip and
    assert that Left has no bars or tools.
  - The gate and settings-window tests pick Below or Above, because Left is no longer a change.

## Left for others / follow-ups
- The traffic lights stay centred on the 36 pt cell (y 18), while Rex's title row and the card
  header centre on y 25. Moving them is a window-option change (task T or a follow-up).
- `min_group(Left)` in core still reserves room for a side column, because egui shares it.
  Groups in Left can therefore be narrower than this allows only after a follow-up gated change.
- `tab_bar.rs` vertical-bar code is now unreachable from gpui (layout gated only, not removed).

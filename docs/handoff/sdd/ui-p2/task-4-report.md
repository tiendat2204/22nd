# Task 4 report: Pane chrome

Status: DONE. Commit `c1bb626` on `ui-p2-t4`: "panes: rounded gapped panes, accent outline, dimmed inactive bodies"

## What changed
- **Tokens** (`design.tokens` + `tokens_schema.rs`): added `layout.pane_gap = 8`, `layout.pane_radius = 11`, `layout.pane_pad = 16`. Changed `layout.pane_header_height` from 30 to 36. Kept `pane_pad_x/y`, because the header and empty state still use them.
- **panes.rs** (gap only, per R10): `DIVIDER = LAYOUT_PANE_GAP` (8) and `DIVIDER_HIT = DIVIDER + 2` (10). `split_rect` itself is unchanged; it picks up the 8 pt gap through `DIVIDER`.
- **theme.rs**: added `pub fn dim_toward(c, bg, level)`. Level 1.0 returns `c`, 0.0 returns `bg`, values outside that range are clamped, and the result is opaque.
- **workspace_view.rs**:
  - `groups_ui` paints `t().window` over the whole column first.
  - New `pane_area(body, column)` insets each group body by the gap: always at the top (under the bar), and on the other sides only where the body meets the column's edge. Where two groups meet, the 8 pt group divider is the gap, so the space between panes in different groups is 8, the same as inside a group.
  - New `pane_areas` field. `focused_body` (used for split checks) now reads from it.
  - Each pane is a rounded rect (radius 11): `t().pane` when focused, `t().pane_inactive` otherwise.
  - The focused pane gets a 1.5 pt `t().accent` outline (`StrokeKind::Inside`, radius 11), painted after its terminal. It is there even when the tab has only one pane, and on a provisional pane that has focus.
  - The pane header keeps its contents. Only its square `t().bg` fill was removed; it now sits on the pane's own fill. The rule hairline under it stays.
  - The provisional pane's square `bg` fill was also removed.
  - Neither pane dividers nor group dividers paint a rule any more; the window background shows through the gap.
  - `divider_drag`:
    - The hit strip is `(DIVIDER_HIT - DIVIDER)/2` wider than the gap on each side.
    - The ratio is now `(pos - min - DIVIDER/2) / (extent - DIVIDER)`, so grabbing the middle of the gap doesn't make the divider jump.
    - It now senses `click_and_drag`.
  - The outer gap strips get click-only `interact`s, so a click in any gap focuses no pane. Without them, egui's interact radius gave the click to the nearest terminal, about 4 pt away; that is what made the first GREEN attempt fail.
  - Group divider clamping now subtracts `DIVIDER` from the extent before `min_extent_ratio`, so a group can't get narrower than 140 pt.
- **terminal_view.rs**:
  - Padding is now `LAYOUT_PANE_PAD` (16) on both axes. The grid shrinks, and the resize already goes out when the size changes.
  - New `set_pane(surface, level)`. When it has been called, the view no longer paints its square `term_bg` surface, so the caller's rounded fill shows under default-background cells.
  - Dimming extends the existing pass. `screen_colors(theme, cells, dim: Option<Dim>)` dims the foreground once per style run, inside the existing prev-key cache, toward the cell's background, or toward `surface` for default-background cells.
  - The selection fill, cursor fill or plate, find marks and header use `t()` directly, so they are never dimmed. `readable_on` still keeps selected text at ≥ 4.5:1 on the selection fill.
  - The focused pane passes level 1.0, so `dim = None` and Dark keeps its fast path.
- **sidebar.rs `assert_frame_shapes`**: in `frame.main` only, two new shapes are whitelisted:
  - radius-11 fills with no stroke;
  - the radius-11 outline with no fill, `Stroke(1.5, t().accent)` and `Inside`. The audit drops it as approved.

  The full-frame audits that used to call `assert_sidebar_shapes` now call `assert_frame_shapes(.., None)`: `visual_check::check`, three in `group_tests`, and `delete_band_focuses_cancel`.

## Tests (RED, then GREEN)
New tests:
- `theme::dim_toward_endpoints`
- `panes::panes_are_separated_by_the_gap`
- `workspace_view::rounded_panes_sit_in_the_gap_on_the_window_background`: the view-level gap check. It covers the 8 pt gaps between and around panes, the active and inactive fills, and the window background behind them.
- `divider_drag_in_gap_resizes`
- `click_in_gap_selects_nothing`: clicks between the panes and in the outer gap change nothing, and a click inside a pane still focuses it.
- `active_outline_uses_accent`: checks both the single-pane and the split case.
- `terminal_view::on_backend::inactive_body_is_dimmed_not_cursor_or_selection`
- `sidebar::frame_audit_allows_pane_radius_and_outline_in_the_main_area_only`

RED, run against stubs (`dim_toward` returned `c`, `pane_areas` was the bodies):
- `dim_toward_endpoints` failed with left `#FAFAFA` vs right `#13151A`.
- 7 of the 8 app tests failed: panes ×2, sidebar audit, terminal dim, outline, rounded panes, click in gap.
- `divider_drag_in_gap_resizes` passed even at RED, since dragging already worked. It is kept as a regression guard.

GREEN:
- `cargo test -p twenty2nd`: 536 passed, 0 failed.
- `cargo test --workspace`: all passed. One run had one failure in a 23-test binary; a `--no-fail-fast` rerun passed. That fits the known flaky set (it was under load).
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 536 passed.
- Clippy with `-D warnings` is clean for `--workspace --all-targets`, `--workspace`, and `--all-targets --target x86_64-pc-windows-msvc`. `cargo fmt --check` is clean.
- The `group_screens` PNG, checked by eye, matches the mockup: rounded cards on the window background, an accent ring on the focused pane, and dimmed inactive panes.

## Layout numbers changed on purpose
- `panes::rects_partition_area_with_divider`: in 800 pt, each half went from 399.5 to 396, and the divider from 1 to 8.
- `groups::split_group_adds_a_focused_group_beside`: the left group went from 499.5 to 496.
- Pane header height: 30 to 36. Terminal padding: (16, 10) to (16, 16). Panes sit 8 pt inside group bodies.

## Contrast
Header text on `pane` / `pane_inactive` is ≥ 4.5:1 in both themes. The lowest is faint, at 5.7 in Dark and 5.85 in Light. Dimmed inactive terminal text is exempt, as the spec allows.

## Concerns / notes
- Group dividers are now an 8 pt gap with nothing drawn, including in the tab-bar row, where bars of side-by-side groups are separated by window background instead of a hairline. Task 1/3 (tab capsules) may want a different look there.
- `MIN_GROUP` / `MIN_PANE` don't include the 16 pt of gap inside a group body, so a group at the minimum height gives its pane about 16 pt less than `MIN_PANE`. I left them unchanged to avoid changing the "too small to split" behaviour.
- Possible merge overlap: Task 2 also edits panes.rs (zoom) and `frame_layout`. My panes.rs change is confined to the two constants at the top plus tests. `assert_frame_shapes` uses `frame_layout(screen, platform).main` and will need Task 2's `sidebar_hidden` argument when the branches merge.
- Default-background cells now show the pane fill. In Dark that is #16181d (inactive #13151a) instead of term_bg #09090b, which means slightly lower contrast for programs that draw ANSI black on the default background.

## Fix round 1 (commit below)

1. **Empty states**: "reconnecting…", "⌘O add a repo" and "⌘T new tab" are now drawn by `empty_state(painter, card, hint)` inside the same `pane_area` as panes. Each is a rounded (`pane_radius`) `t().pane` card on the `t().window` background, which `groups_ui` already paints.
   - **Hatch dropped** (my call). Square-clipped diagonals would cut through the rounded corners, and the plain card matches the pane cards.
   - Without the hatch, the prompt line no longer needs its `bg` plate.
   - The hint (`faint`) is 5.7:1 on `pane` in Dark and 6.3:1 in Light.
2. **Tab-drag dead zone**: `group_view::drop_target` now falls back to `gap_target` when the pointer is in no bar or body. It picks the nearest group within `LAYOUT_PANE_GAP`.
   - In that group's bar row it returns `Insert` at the nearest slot.
   - Anywhere else it returns `Split` on the edge facing the pointer.
   - It only applies inside the area the groups share, so a pointer in the sidebar or status line still returns None.
3. **Group minimums**: `MIN_GROUP` is now `(MIN_PANE.x + 2*GAP, BAR_H + MIN_PANE.y + 2*GAP)`, so a group at the minimum size still gives its pane `MIN_PANE`. `MIN_GROUP_W` (the 140 pt drag clamp) is unchanged.

Tests (RED first):
- `workspace_view::empty_state_is_a_rounded_card_in_the_pane_area`: RED failed on the fill count (no radius-11 card).
- `group_view::a_drop_in_the_gap_between_groups_targets_the_nearer_group`: RED returned None in the gap. It checks Split Right / Left on either side of the gap, a bar-row Insert, and None beyond the gap.
- `workspace_view::a_minimum_group_still_holds_a_minimum_pane`: compile-time const asserts; RED was a const-eval panic.

GREEN:
- `cargo test -p twenty2nd`: 539 passed. Light run: 539 passed.
- `cargo test --workspace`: all passed.
- All 3 clippy commands with `-D warnings` and `fmt --check` are clean.

Not adapted to Task 2's `frame_layout(.., sidebar_hidden)` change, as instructed.

# Task UX1 report — owner UX polish (gpui)

Worktree `/Users/admin/WebstormProjects/22nd-gp-ux1`, branch `gp-ux1` (base 03a1155, which
contains 827b00c). Not pushed, not merged.

## Commits

| # | Commit | What |
|---|--------|------|
| 1 | `1a569c0` | CHANGES plates and counts coloured as egui |
| 2 | `449f21d` | One corner-radius scale for the gpui app |
| 3 | `4798583` | Title cell as Rex: no wordmark / version; lights centred and clear of the toggle (bug A) |
| 4 | `593de50` | Short tab titles no longer cut (bug B) |
| 5 | `0b3cc46` | C: calm sidebar head and calm status-line agent counts |

Bug A's fix sits in commit 3, not with B: item 3 already asked for the toggle to share the
lights' centre, and the same change (placed lights + wider room) fixes the overlap. Commit 4 is
B only.

## 1. CHANGES colours as egui

Which screenshot: n/a. egui reference `crates/app/src/diff_view.rs` (`status_look`,
`paint_plate`, `paint_counts`, header).

- Plate fill = status colour: A `running`, M `waiting`, D `error`, R `fg`, ? `dim`; letter =
  `theme.ink_on(fill)` (egui's `ink_on`).
- Per-file `+N` `running`, `−N` `error` (zero counts too, as egui); `bin` `faint`.
- Header summary `n files +N −N`: one `dim` run (egui draws it dim, not coloured).
- Plate shape: radius `RADIUS_XS` (4) from the scale; egui's plate is square. Colours are
  identical.
- Contrast: every letter on its plate and every count on bg / selection / hover meets 4.5:1 in
  22nd Dark and Light (`palette::contrast_pairs_meet_4_5`). No egui colour failed, nothing was
  lifted. The old `lift_contrast` on letters is gone.
- Test: `diff_view::tests::colours_follow_egui` (fill, ink, counts incl. zero, summary per
  status and theme).

## 2. Radius scale

New tokens in `crates/design/assets/design.tokens` (`radius.*` → `RADIUS_*`). egui reads none
of them; `layout.pane_radius` (11) and core's `CAP_RADIUS`, `ICON_RADIUS`, `HEADER_BTN_RADIUS`,
`TOGGLE_RADIUS`, `BAR_RADIUS`, sidebar `RADIUS` are unchanged for egui. gpui no longer uses
them.

| Token | Value | Where (gpui) |
|-------|-------|--------------|
| `RADIUS_XS` | 4 | CHANGES status plates, status-line badges (and the badge hatch), theme-card `~/` swatch pill |
| `RADIUS_SM` | 6 | kit buttons and icon buttons, tooltips, sidebar toggle, tab-bar tool buttons, bar `…` menu rows, pane header buttons, dropdown trigger and options, segmented segment, Settings buttons (were 7), search field (was 8), nav page plate, sidebar repo square and menu rows, quota popover buttons / refresh / who chip, band buttons and new-worktree toggles, Accounts band field, gate buttons, CHANGES ← BACK |
| `RADIUS_MD` | 10 | pane cards and their outline / body (were 11), empty-state card, popovers, dropdown menu (was 8), Settings cards, Settings nav row (was 7), launcher and its submenu (were square), find bar's left corners (was square), gate panel (was 8), theme-card preview (was 8) |
| `RADIUS_LG` | 14 | App-icon tile outline |
| pill (`rounded_full`) | — | tab capsule, its program plate and close plate, dragged-tab ghost, sidebar worktree row fill (hover and selected, as Rex), add-repo row, trash plate, gear badge, toggles, status / Accounts quota bars, Settings back / forward, accent pill, palette dots, painted status dots (`radius: pill` marker) |
| concentric (`around`) | — | segmented track `SM + 2` = 8, band focus ring `SM + 2` = 8, theme-card outline `MD + 3` = 13 |

Concentric nests (`kit::radius::NESTS`, checked `outer − pad = inner`): popover / menu (MD,
pad 4) → rows SM; dropdown menu (MD, 4) → options SM; segmented track (8, 2) → segment SM;
Settings nav row (MD, 4) → plate SM; band ring (8, 2) → button SM; theme outline (13, 3) →
preview MD; pane card → body (same edge, MD). Tab capsule (pill, inset 4) → program plate pill.

Not drawn by the app: the window's own corners (AppKit). No token pretends to set them.

Tests: `kit::radius::tests` (scale and nests), `tests/radii.rs` (scans `src`: every
`rounded*(`/`corner_radii` names a `RADIUS_*`, `around(..)`, or a constant defined from them;
pills are `rounded_full`).

## 3. Title cell

Which app was the owner's screenshot: **gpui**. Measured from the PNG: `22nd` advances 12 px a
letter (Doto at gpui's 20 px; egui uses 18), and `V0.1.0` advances 6.6 px (no tracking; egui
tracks caps by 1.2). The pixels also showed the problem: lights centred ~5 px lower than the
toggle glyph, and the toggle glyph touching the green light.

- gpui title cell: no wordmark, no version; only the lights' room and the sidebar toggle
  (`shell::title_cell`). `ShellFrame::title` records title-cell texts (empty).
- Version: a quiet `22nd v0.1.0 (gpui)` line at the foot of Settings → General
  (`general-version`, not a search row, hidden while searching). The update card still shows
  `v0.1.0` in its states as before.
- Lights: gpui places them at `core::models::frame::PLACED_LIGHTS_ORIGIN` = (14, 11): centred on
  the 36 pt row, the toggle's centre (was y 16 → centre 23). Room before the toggle
  `PLACED_LIGHTS_ROOM` = 76 (macOS 26 spaces the buttons ~23.5 pt apart, so they end near
  x 75; egui's 62 assumed the old spacing). Hidden-sidebar cell = 112. Core gains
  `frame_layout_room`, `toggle_slot_room`, `hidden_title_width`, `placed_lights_rect`;
  `frame_layout_with` / `toggle_slot` keep egui's values.
- egui: **unchanged** (the screenshot is gpui; egui's title cell has its own tests and its
  lights are AppKit-placed). Say if egui should follow.
- eye / ⌘ / `+`: **not moved**. They stay in the title-row tab bar (P23). Rex puts them at the
  sidebar column's right edge; that is a layout change across tab bars and core, deferred
  (KNOWN-GAPS).
- Tests: `title_cell_has_only_the_lights_and_the_toggle` (no texts, only the toggle button,
  toggle centre = lights centre, toggle clear of `placed_lights_rect`, sidebar shown and
  hidden), `hidden_sidebar_keeps_traffic_lights_room` (updated), `main_window_options`
  (lights origin), `general_page_shows_the_version`, core
  `placed_lights_share_the_toggles_centre_and_clear_it`.

## Coordinator A, B, C

- **A** (toggle over the green light): see 3. Test: toggle rect never intersects
  `placed_lights_rect()` (core and gpui).
- **B** (`zsh` → `z…`): the capsule's title room is `right − left` in window points; for some
  x positions `364.4 − 341.0` = 23.399994 < the measured 23.4, so `fit_width_by` cut it. Fixed
  in core: `fit_width_by` / `fit_left_by` allow `FIT_SLACK` = 0.01 pt (shared with egui; only
  exact-fit texts change, from cut to whole). Tests: `short_titles_in_a_wide_bar_are_whole`
  (gpui, red before: tab 0 `z…`), `a_room_rounded_under_its_text_still_fits` (core).
- **C1** sidebar head: one 34 pt row (`CALM_HEAD_H`, `side_regions_with`): `Worktrees` (Plex
  SemiBold 12, `dim`) then `3 repos · 3 trees · …root` (12, `faint`, fitted), refresh at the
  right. Was the 26 pt Doto WORKTREES over the CAPS `03 REPOS · 03 TREES` line in 78 pt. egui
  unchanged. Test `head_is_one_calm_row`; `large_text_keeps_the_sidebar_head` still passes.
- **C2** status-line counts: `badge::look_of` gives `AgentCount` no block, the state glyph in its
  colour (run / done `running`, wait `waiting`, idle `faint`) and the number `dim` (`faint` at
  0), plain 11 pt. Every other badge keeps egui's table. egui unchanged. Test
  `agent_counts_are_a_coloured_glyph_and_a_neutral_number`; contrast pairs added.
- Each C change is in the parity doc's corrections as an owner-visible deviation, with hand
  check H-UX1-C.

## Screenshots

- Before: `/Users/admin/WebstormProjects/22nd-gp/.superpowers/sdd/gpui/shots/p2-dark-workspace.png`
  (base e3754bf; Doto `22nd` + `V0.1.0`, toggle on the green light, `z…` tabs, Doto
  WORKTREES head, filled green / amber / green count blocks) and the owner's
  `owner-titlebar.png`.
- After (debug build of `0b3cc46`, 3 seeded repos, temp HOME, window-only `screencapture -l`):
  `task-UX1-after-dark-workspace.png` (window inactive: grey lights) and
  `task-UX1-after-light-workspace.png` (active) in this directory. They show: no wordmark or
  version, lights level with the toggle (both centred ~y 17) and ~14 pt clear of it, `zsh` tabs
  whole, the one-row `Worktrees 3 repos · 3 trees · …` head, the pill selected row, calm
  glyph + number counts. No keystrokes were sent; the app was started and stopped per shot.
- Not captured: CHANGES, popovers, Settings (needs keystrokes into the live session; skipped
  because the owner was using the screen). Those are in the owner hand checks.

## Gates

All green on `0b3cc46` (no flakes, no reruns):
main — `cargo fmt --all --check`; clippy `--workspace --all-targets`, `--workspace`,
`--workspace --target x86_64-pc-windows-msvc --all-targets` (`-D warnings`);
`cargo test --workspace --no-fail-fast`; `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`;
`scripts/check-standalone.sh`. app-gpui — fmt check, clippy `--all-targets -D warnings`,
`cargo test` (all suites; lib 101 tests).
Note: commits 3 and 4 left a two-line rustfmt diff in `tests/groups.rs` that commit 5 formats;
only the tip was gated.

## Docs updated

`docs/handoff/gpui-parity.md` (P1 and P20 test lists, P34 result, corrections: P34, UX1 title
cell, UX1 C, UX1 radii; hand checks H-P1 step 4, H-P30 step 4, H-UX1-C, H-UX1-R),
`crates/app-gpui/KNOWN-GAPS.md` (CHANGES colours, Corner radii, Title cell, Sidebar head and
status counts, fit slack).

## Owner hand checks

1. CHANGES next to egui's: same plate colours, dark letters, green / red counts, dim header.
2. Radii: panes, popovers, menus, Settings cards, launcher and find bar look alike (10);
   buttons and fields small (6); capsules, the selected sidebar row and toggles are pills;
   menu rows look concentric with their menu. Judge the round program plate in tab capsules
   and the round trash plate.
3. Title cell: no `22nd`, no version; the toggle sits level with the traffic lights and clear
   of the green one, sidebar shown and hidden (⌘B); dragging empty title space still moves
   the window. Settings → General ends with the version.
4. Tabs: three `zsh` tabs show `zsh` whole.
5. Sidebar head and status counts read calm (C); with large text the head row still fits.

## Concerns

- macOS 26 button spacing is measured from one screenshot; on older macOS the lights end
  sooner and the gap to the toggle is larger (harmless).
- egui still has the overlap risk on macOS 26 (AppKit default lights vs its 62 pt room) and
  keeps its wordmark; not touched per the brief.
- `FIT_SLACK` is shared core behaviour (egui too); exact-fit strings now stay whole.
- G11 may touch `shell/mod.rs`, `shell/groups.rs`, `sidebar.rs`, `status_line.rs` and
  `tests/groups.rs`; my edits there are small but will need a merge.

## Fix round 1

Step 0: `git merge gpui-port` was a fast-forward (gpui-port already sat on top of the UX1
commits, with G11's 32e97f6 and 483cc4f); the gates were re-run on the merged tree.

| Commit | What |
|--------|------|
| `341f5ec` | Important 1: the sidebar head is `Worktrees` (12) over one 11 pt line of counts and root (`CALM_HEAD_H` 50). `head_meta` cuts the root from the left but always keeps `…/` + its last component (the counts give way first); the full root is the line's tooltip. Tests `head_meta_keeps_the_roots_last_component` (default 300 pt width, long root ends in `/repos`; a huge last component alone), `head_is_calm`. |
| `0c59ede` | Important 2: the launcher's account submenu has the popover padding and `RADIUS_SM` rows (selection fill, no edge bar inside the rounded panel); in `NESTS`. |
| `6abe06a` | Minors 3–8: NESTS gains a border column (`outer − pad − border = inner`): popover / dropdown / submenu pad = `RADIUS_MD − RADIUS_SM − 1` = 3, band ring = SM + 2 + 1 = 9, theme outline gap 1 + border 2; the Settings nav plate sits 4 pt in on every side (`PLATE_INSET`). `tests/radii.rs` rewritten: balanced argument parsing, `rounded_tl/tr/bl/br`, `corner_radii =` / `:`, `quad()`'s 2nd argument, preset `rounded_sm/md/lg/xl()`, whole-word local constants, comments stripped, square `px(0.)` accepted; `the_scan_tells_scale_from_literals` tests the scanner. CHANGES plates square as egui (the scale's one exception, in KNOWN-GAPS and the parity doc). Measure oracle uses `FIT_SLACK`, plus edge cases at room − slack (whole) and room − 2·slack (cut). Contrast pair `general version` (faint on the page `bg`). KNOWN-GAPS: the lights' 61 pt span is macOS 26's; hand check on macOS 15 and 26. |

Every new commit passes `cargo fmt --check` in both workspaces.

Radius table update: CHANGES status plates → square (radius 0, deliberate, as egui);
popover / menu padding 3 + 1 pt border; launcher submenu rows `RADIUS_SM`; band ring 9.

Gates on `6abe06a`: main fmt, clippy ×3, `cargo test --workspace --no-fail-fast`, light,
check-standalone; app-gpui fmt, clippy, `cargo test` — all green, no reruns.

Screenshots (window-only capture, no keystrokes): `task-UX1-fix1-dark-workspace.png`,
`task-UX1-fix1-light-workspace.png` — the head now reads `Worktrees` / `3 repos · 3 trees ·
/tmp/ux1.Pa9i/repos`. The launcher with its submenu was **not** captured: opening it needs
keystrokes (⌘T, →) and the owner's session was in use; the app has no env hook to open it.

# Task G1b report: widget kit, own text field, `Measure` over gpui text

**Status:** DONE. One commit on `gp-g1b` (worktree `/Users/admin/WebstormProjects/22nd-gp-g1b`), base `1cad061`:

- `a0ee51f app-gpui: widget kit, text field, gpui Measure`

Not pushed or merged.

## What was built (`crates/app-gpui/src/kit/`)

| File | What it holds |
|---|---|
| `mod.rs` | Module list and re-exports (`icon`, `icon_button`, `icon_button_toggled`, `status_mark`, `segmented`, `toggle`). `kit::bind_keys(cx)` binds the `TextField`, `Dropdown` and `Popover` contexts. `keymap::install` now calls it. |
| `icon.rs` | `icon(Icon, size, Hsla) -> Div`: one Lucide glyph from `design::icons::Icon`. |
| `button.rs` | `icon_button(id, icon, tooltip, on_click) -> Stateful<Div>`: 28 pt square, radius 6, glyph 14. The glyph is `dim`; on hover it gets a `surface` plate and turns `fg`; pressed (`.active`) shows the plate at 60 % alpha. Mouse-down stops propagation; the click also stops propagation. The optional tooltip is a small `Tip` view (`fg` on `card`). `icon_button_toggled(..., on, ...)` adds a persistent "on" state. |
| `status_mark.rs` | `status_mark(MarkKind, &Theme, phase)`, a canvas with egui's geometry: spinner 11 pt (arc radius 4.5), 0.75-turn sweep, 25 points, 2 pt stroke; dot radius 4; waiting halo 3 pt at `waiting` × 0.25; idle dot `faint` × 0.55; box 14 pt. In an inactive window the spinner is drawn still (phase 0), as in egui. |
| `spinner.rs` | `Spinner` (`Global`) with `register_visible(window_active)`, `phase(now)` (`TURN_SECS = 0.9`), `wants_frame()` (`Some(50 ms)` only after an active Running mark in the frame just drawn) and `begin_frame()`. `drive(cx)` is the frame boundary; `Root::render` calls it. `painted(window, cx)` is called from the Running mark's paint: it registers the mark and, in an active window only, refreshes that window after 50 ms. Only one timer runs at a time, and a timer whose window is gone heals itself once overdue. |
| `text_buffer.rs` | Spike 5's `TextBuffer`, behaviour unchanged, plus `with_text`, `caret_at_start` and `caret_at_end`. |
| `text_field.rs` | `TextField` entity (details below). |
| `dropdown.rs` | `Dropdown<T: Clone + PartialEq>` entity (details below). |
| `segmented.rs` | `segmented(id, &[(T, label)], &selected, on_select)`, egui's `segmented_row` look: a `surface` track with radius 8; the selected segment is `card` with `fg` SemiBold (radius 6); the others are `dim`. Text size 12.5, height 26. |
| `toggle.rs` | `toggle(id, on, on_toggle)`, egui's `paint_toggle`: 34 × 20, `accent` when on and `surface` when off, knob in `theme.ink_on(fill)`. |
| `popover.rs` | `popover(anchor, content).on_dismiss(f)` (details below). |
| `measure.rs` | `GpuiMeasure<'a>(pub &'a Window)` implementing `Measure`, plus `font_for(TextStyle)` (mapping below). |

### Text field

- API:
  - `TextField::new(cx, placeholder)`, `text()`, `set_text(s, cx)` (no `Changed`; caret at the end), `focus_handle()`, `end_composition(cx)`, `caret_at_end()`, `marked_range()` (UTF-8).
  - It also implements `Focusable`.
- Events (`FieldEvent`):
  - `Changed(String)` fires only when the text really changed.
  - `Submitted { shift }`: Enter / Shift-Enter.
  - `Escaped`.
  - `Nav(NavKey)` with `NavKey { Up, Down, Left, Right, Tab }`. Left and Right fire only when the caret is at the start / end with no selection, and then the caret does not move.
- `EntityInputHandler`: the nine methods (text_for_range, selected_text_range, set_selected_text_range, text_length_utf16, marked_text_range, unmark_text, replace_text_in_range, replace_and_mark_text_in_range, bounds_for_range, character_index_for_point). `replace_text_in_range` and paste turn newlines into spaces.
- Key context `TextField`. Bindings: the spike's editing keys plus enter, shift-enter, escape, up, down and tab. Esc is consumed, so it never reaches the window's own Esc.
- Review Focus 5: on its first render the field subscribes `cx.on_blur`. Losing focus calls `end_composition`, which commits the marked text where it was typed. gpui fires its focus events on draw, and also when the window turns inactive, so a window switch commits as well.
- While focused, the field registers itself with `ime_probe` from paint. This only has an effect with `test-support`.
- Font: Plex Mono at `chrome_size(FONT_BODY_SIZE)`, line height `FONT_BODY_LINE`.
- Colours:
  - Text `fg`, placeholder `dim`, selection `selection`.
  - The caret is `fg`, 1.5 pt wide, and does not blink, so the field never repaints while idle.
- The element follows gpui's Apache `examples/input.rs` shape, as in the spike. No Zed editor code was used.

### Dropdown

- API: `Dropdown::new(id, Vec<(T, SharedString)>, value, cx)`, `value()`, `set_value()` (no event), `is_open()`, `open()` / `close()`. A pick emits `Selected<T>`, and only when the value changed.
- The popup is `deferred(anchored().anchor(TopRight).snap_to_window_with_margin(px(8.)))` with priority 1.
- When open, the popup takes the focus and the `Dropdown` key context:
  - Esc → close the popup only.
  - ↑ ↓ move the highlight.
  - Enter or Space picks.
  - Focus then goes back to whoever held it before the popup opened.
- Debug selectors: `{id}-trigger` and `{id}-opt-{i}`.
- Fix beyond the spike: a mouse-down on the trigger while the popup is open used to count as an outside click. The popup closed, then the click reopened it. The trigger's bounds are now recorded and skipped by the outside handler. The test fails without this fix (checked).

### Popover

- `popover(anchor, content)` uses `anchored().attach(anchor, BottomLeft)` with a 4 pt offset (it flips above when it does not fit) and `snap_to_window_with_margin(8)`, priority 2.
- The panel is `card` with a `rule` border, radius 10 and `shadow_lg`, key context `Popover`, and it occludes what is under it.
- `on_dismiss` runs on a mouse-down outside, and on Esc while focus is inside.
- A mouse-down on the anchor itself is left to the anchor's own toggle, for the same reason as the dropdown trigger.
- The brief's signature has no callback parameter, so `on_dismiss` is a builder method.

### GpuiMeasure: style mapping (same family and size as egui's `PainterMeasure`)

| Style | Font | Size |
|---|---|---|
| Body / Side / Status / Cap | Plex Mono | `chrome_size(token, ui_text_size())` |
| SideHead | Doto Black (weight 900) | `FONT_SIDE_TITLE_SIZE` (26), not stepped, like egui's `side_title()` |
| `Strong(sz)` | Plex Mono SemiBold | `chrome_size(sz)` |
| `Mono(sz)` | Plex Mono | exactly `sz` |

- The width is `window.text_system().shape_line(..).width`. Empty text is 0.
- **Owner check:** `Strong(sz)` is *stepped* by the text size, because egui's `PainterMeasure` calls `fonts::strong(size)`, which steps it, and `TextStyle::Strong`'s doc says "stepped by the text-size setting". The brief's shorthand "SemiBold at `sz`" reads as unstepped. I followed egui so the two frontends cut text identically. This only matters at the Small / Large text sizes.

## Other edits

- `src/stage.rs`: `Root::render` calls `kit::spinner::drive(cx)` (one line).
- `src/keymap.rs`: `install` also calls `kit::bind_keys` (one line). `bindings()` is unchanged, so `every_binding_parses_back_to_core` is unaffected.
- `src/palette.rs` `contrast_pairs`: 13 kit pairs appended (append only), all ≥ 4.5:1 in Dark and Light:
  - field text and placeholder on `bg` and `card`;
  - dropdown value on `bg`, `card` and `surface`;
  - dropdown entry on `card` and `selection`;
  - segments;
  - tooltip;
  - popover text.
- `Cargo.toml`: `unicode-segmentation = "1"` (already in the lock through gpui). `Cargo.lock` also picked up `twenty2nd-core`'s newer `unicode-normalization` / `windows-sys` deps. The lock was stale since the C9a/C10 merges; cargo updated it on its own.
- `tests/support/mod.rs` (Harness, additive only):
  - `with_real_text()`: CoreText text system plus the bundled fonts, for measuring.
  - `ime_marks()`: marked steps only, no commit.
  - Clipboard and focus: `clipboard_text()`, `set_clipboard()`, `focus()`.
  - Window activation: `deactivate_window()`, `activate_window()`.
  - Window and entity access: `with_window()`, `update_entity()`, `read_global()`.
  - The existing `new()` behaves as before.
  - **Merge note:** G2 may also extend the Harness. Keep both sides.

## Tests

The brief asks for 25 spike `TextBuffer` tests, but spike 5's `text_field.rs` holds only 7: the spike's "25 pass" counted the whole spike crate. I moved the 7, including `telex_composition_viet`, `telex_in_the_middle_and_utf16` and `replacement_range_after_multibyte`, and added 19 more buffer tests, for 26 in total.

Kit unit tests: 26 buffer, 2 spinner, `geometry_is_egui_s`, `styles_map_to_egui_s_fonts`, `pasted_newlines_become_spaces`.

Harness tests (`tests/kit.rs`, 10):
- the brief's seven:
  - `field_types_selects_copies_pastes`
  - `blur_ends_composition_in_field`
  - `escape_emits_escaped_not_window_close`
  - `dropdown_esc_closes_popup_only` (also checks ↓ ↓ Enter, a trigger re-click closing, a click pick and focus return)
  - `popover_outside_click_dismisses`
  - `spinner_wants_frames_only_while_active_and_visible` (also checks that render counts stay flat while idle, inactive or with no Running mark)
  - `gpui_measure_agrees_with_fit_width` (over real CoreText)
- three extra:
  - `field_emits_submit_and_nav`
  - `set_text_puts_the_caret_at_the_end`
  - `end_composition_commits_in_place`

Step 2 failed as expected: kit missing, the compile error `could not find text_field in kit`.

**Harness finding:** windows opened by `Harness::mount` are *not active* on gpui's test platform. gpui then reports no focus changes (the focus event's previous path is empty while the window is inactive), and the spinner rightly never animates. The kit tests use a local `mount_active` that calls `activate_window()` after `mount`. I did not change `mount` itself, so G2 and later tests keep G1's behaviour. Later view tests that rely on blur or the spinner should activate the window.

## Gates (all run before the commit)

app-gpui, with `GPUI_TARGET_DIR=/Users/admin/WebstormProjects/22nd-gpui-target`:
- `fmt --all -- --check`: clean.
- `clippy --all-targets -- -D warnings`: clean.
- `test`: 61 passed, 0 failed (lib 40, harness 1, kit 10, smoke 10). The baseline was 20.
- Gate items 5 and 6, the `cargo tree` greps (egui/eframe/winit/epaint; a single gpui), print nothing.
- Gate item 4 (`build --release`) was **not run**: the controller's rules say no release builds (disk).

Main workspace: this task does not touch it (`git diff --stat HEAD -- . ':!crates/app-gpui'` is empty). The full Main Gate was still run, with `CARGO_TARGET_DIR=/Users/admin/WebstormProjects/22nd/target`:
- `cargo fmt --all -- --check`: clean.
- clippy, all three ways (`--workspace --all-targets`, `--workspace`, `--target x86_64-pc-windows-msvc --all-targets`): no issues.
- `cargo test --workspace --no-fail-fast`: 1658 passed, 0 failed.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 477 passed.
- `scripts/check-standalone.sh`: ok.
- No flakes seen.

## Concerns / owner checks by hand

1. **Live Telex across a focus change (Review Focus 5, platform side).**
   - The model side is covered: on blur the field commits "viê" and drops its marked range, and the next field gets nothing.
   - But AppKit keeps its own composition state in the one `NSView`'s `NSTextInputContext`. gpui at this rev has no public `discardMarkedText` (only its native-view code calls it). An input method could therefore carry its composition on into the next field after a focus change inside the window.
   - To check: with Simple Telex, type `vie` (composing) in a field, click another field (or press ⌘T once views exist), then type `e`. Expected: the first field keeps "vie" / "viê", and the second gets a fresh composition, not "viêe" or a doubled character.
   - If it leaks, the fix is a small documented gpui gap (vendor + `[patch]`) to call `discardMarkedText` on focus change. G3 has the same question for terminals.
2. **Spinner and cached views.** The spinner animates by refreshing the window and relies on the Running mark's paint running each frame. If G4 or G5 wrap the sidebar or tab bars in `.cached()` views, a refresh would replay the cached frame without running the mark's paint: no rotation, and the spinner would stop asking for frames. Views that hold Running marks must not be cached, or must be notified per tick.
3. **`Strong(sz)` stepping** follows egui (see the GpuiMeasure section).
4. **Live look** of the kit (hover plates, dropdown popup, popover shadow, the caret) was not checked by eye. No view uses the kit yet; G4, G6 and G9a will be the first. The spike screenshots showed the same styling.
5. **Release build** (GPUI Gate item 4) was not run, per the controller's disk rule. Run it at merge time if wanted.

## Fix round 1

Commit `3df14df app-gpui: kit review fixes (composition ends before key actions, egui icon button)` on `gp-g1b`.

### Fixes

1. **(Important) Editing keys acted on the composition.**
   - Every key action in the text field now calls `end_ime()` (unmark) first: caret moves, selection, backspace / delete / ⌥⌫ / ⌘⌫, paste, cut, and submit / escape / nav.
   - The edit then applies to the selection or caret, and the composed text stays as typed. `end_composition`'s doc ("before a shortcut acts") is now true.
   - New test `editing_keys_end_composition_and_act_on_the_selection`, each step with a mark open:
     - backspace deletes one grapheme, not the composition;
     - ⌘V inserts at the caret;
     - ⌘X cuts the selection ("abc") and keeps the composed word;
     - a click ends the composition;
     - `set_text` drops it.
2. **Mouse-down ends the composition** before moving the caret. Covered in the same test.
4. **⌘⌫ follows the macOS convention:** it deletes the selection if there is one, else back to the start, and does nothing at offset 0. Test: `cmd_backspace_deletes_selection_else_to_start`.
5. **Clicks snap to grapheme boundaries.** `TextBuffer::snap_to_grapheme` moves an offset to the nearer boundary (ties go left). It is applied to the `closest_index_for_x` results in `index_for_mouse` (click and drag) and in `character_index_for_point` (IME). Test: `snap_to_grapheme_in_decomposed_vietnamese` (NFD "việt").
7. **Spinner phase keeps its precision after long uptime.** It is now computed as `(secs_f64 % 0.9) / 0.9`, with an f64 constant, because `f64::from(0.9_f32)` drifts. The test checks phase 0.5 at 30 days + 0.45 s.
9. **Icon button matches egui `chrome::icon_button`:**
   - 28 pt square, radius 6, 15 pt glyph in `faint`, never recoloured, `surface` plate on hover.
   - Documented gpui additions: a pressed plate at 60 % alpha, and `icon_button_toggled` keeping the plate while on.
10. **Segmented:** the selected label is regular mono 12.5 `fg` on `card`. SemiBold and `shadow_sm` were dropped, as in egui.
11. **Tooltip `Tip`:** now sets `.font_family(MONO)`.
12. **`set_text`** ends the composition first.
13. **Popover doc:** Esc dismisses only while focus is inside the panel, which needs focusable content there. A `TextField` child emits `Escaped` for the owner to route.

### Not fixed (as instructed)

The platform-side composition leak on a focus change (Concern 1 above) is left as it is. It stays an owner hand check, and it blocks G7, not G1b.

### Gates

app-gpui:
- fmt and clippy (`--all-targets -D warnings`): clean.
- `test`: 64 passed (lib 41, harness 1, kit 12, smoke 10).
- The `cargo tree` greps print nothing.

Main workspace (untouched since the base; the diff outside `crates/app-gpui` is empty):
- fmt and clippy three ways: clean.
- `cargo test --workspace --no-fail-fast`: 1631 passed, 8 ignored, 0 failed, across 85 binaries ("running" lines sum to 1639).
- Light scheme: 477 passed.
- `check-standalone`: ok.

The 1658 I reported for the first round summed some extra `test result` lines from the shared log. The workspace's own count has not gone down; nothing outside app-gpui changed.

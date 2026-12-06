# Task 9 report: Interface and Terminal pages

Commit: `settings: Interface and Terminal pages` (branch ui-p3-t9).

## Files
- interface.rs, terminal.rs: pages, LABELS, tests (inline; interface::tests exports the `Fx` page harness that terminal tests reuse).
- rows.rs (allowed fix only): dropdown popup_style (frame radius 8, item plates 6; the app's square style left both 0, found with a themed ctx) and list height sized to the entries (11 font sizes no longer sit behind a scroll bar).
- tests.rs: `search_outline_opens_interface` (deferred Task 3 assertion).

## Choices
- Dimming row: "Default", then only levels whose inactive text (term_fg dimmed over pane_inactive) reads 4.5:1 in the current theme, then "Off". Dark offers 50-90 %, Light 60-90 %. A stored level not offered (other theme, hand edit) shows as its own entry rather than being clamped. Brief listed 30-90; 30/40 (and 50 in Light) were dropped for R6.
- Outline "White" is labelled "Text colour" (t().fg, dark in Light).
- Tab rows are in their own "Tab bar" card (rename-safe for Task 5).
- Glass row: no row exists; `glass_supported()` is false (dead-code allowed outside tests).
- Cursor preview: its own card row labelled "Cursor preview" (searchable), static; the cursor row after it has no rule above (rows.rs card_rows is private).
- Font size entry not in list (e.g. 17.5) inserted sorted.

## TDD
RED (show bodies stubbed out): 10 failed (interface_rows_write_settings, dimming_default_and_off..., every_label_*, terminal_rows_write_settings, font_size_outside_list_is_shown, windows_font_hint_says_ctrl, preview_follows_cursor_style, open_dropdown_is_rounded, tests::every_drawn_label_is_searchable). GREEN: settings_window 40 passed.

## Checks
Three clippy runs, fmt: clean. `cargo test --workspace`: app 669 passed; light run: all pass. crates/daemon/tests/client.rs: 11 fail with "spawn daemon: NotFound" even after `cargo build -p twenty2nd-daemon` and rerun (also with sandbox off); the daemon crates are untouched by this task (environment/build-dir issue, not diagnosed).

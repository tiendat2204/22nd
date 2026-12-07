# Task U1 report
Status: DONE. Branch rx-u1 (base 6063dcc), commit "core: title-cell tools geometry".

Did: `frame::title_tools_rects(cell, lights_room) -> Option<[Rect;3]>` (3 TOGGLE_SIZE plates, 4 pt apart, last plate max x = cell max x - 1 - 8, vertically centred; None unless the first plate clears the toggle plate by >= 4 pt, so hidden sidebar and narrow sidebar give None). `controls::title_cell_tools(changes_dot, p) -> [Tool;3]` (Eye/Changes with dot, Command/Launcher, Plus/New). `bar_tools` unchanged.

Tests: frame: tools_sit_at_the_right_edge, tools_never_cover_the_toggle (sweeps widths for lights 62 and 76, plus narrow case), hidden_sidebar_gives_none (lights 62 and 76); controls: tool_tips_name_shortcuts. Gate: fmt, 3 clippy runs, workspace tests (core 618 pass), light-scheme twenty2nd (423 pass), check-standalone ok. First workspace run had a ui doctest path artefact; passed after touch rerun. app-gpui gate not run (core API only added, gpui untouched).

Deviation: `Command::NewTab` has no shortcut hint, so the + tooltip takes its hint from `OpenLauncher` (the same ⌘T), per the brief's "New tab ⌘T".
Concerns: none; egui untouched. Hand check: none until gpui wires it (later task).

## Fix round 1
- `+` tooltip is now `NEW_TAB_TIP` (launcher, not `NewTab`); assertion updated.
- `title_tools_rects` returns None when `cell.height() < TOGGLE_SIZE`; new test `windows_title_cell_has_no_tools`.
- Tests: is_some at 300 pt for rooms 62/76; transition pinned at 199 / 213 (some at w, none at w-1); clearance asserted >= GAP. Doc notes TOGGLE_RADIUS for the plates; INSET commented (1 pt rule + 8 pt), TITLE_GAP not reused (it is the Doto gap, a different meaning).
- Gate green. One workspace run showed 2 app-crate failures (accounts popover, zoomed-session) under load; both passed on rerun (423 pass, default and light scheme).

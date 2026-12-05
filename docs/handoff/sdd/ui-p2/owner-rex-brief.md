# Owner changes after Task 7 screenshots (2026-12-05) — "fix all four, Rex style"

Reference: Rex (superlogical.com/rex) and mockup v5 (`docs/design/ui-refresh/mockup-v5.html`).
Rex facts used: program icons are SOLID colour plates with a light glyph (Claude orange-red, shell green,
Codex pale teal/neutral); the window's top-right carries an eye icon (with a small blue dot) and a ⌘ icon,
no shortcut text; tabs show status only for working / waiting / done.

1. **Plain tab row.** The empty part of every tab bar is plain (`t().bg`, as the mockup), no diagonal
   hatching. Keep the behaviour: the empty title-row strip still drags the window; non-title bars do not.
2. **Top-right controls = eye + ⌘, icon-only, no chord text.** In the title-row (first) bar, the right end
   shows two 28×28 icon buttons (radius 6, `faint` icon, hover plate `surface`, tooltip with the shortcut
   hint via `shortcuts::hint`):
   - ⌘ (`Icon::Command` or the closest existing icon) → `Command::OpenLauncher`.
   - eye (`Icon::Eye` or closest) → `Command::ToggleChanges` (the selected worktree's changed files / diff);
     a 6 px `t().accent` dot at its top-right when the selected worktree has uncommitted changes (Δ > 0).
   The group split-right / split-down plates and their chord text leave the bars (still in the launcher and on
   their shortcuts). A group bar that is not the only group keeps a close-group icon button (`Icon::X`, same
   28×28 style, no text) so groups stay closable with the mouse; the narrow-width overflow menu keeps working.
   Whitelist the new radius-6 28×28 plates in `sidebar::assert_frame_shapes` only where they are drawn.
3. **Idle shows nothing, in tab and header alike.** The pane header shows no status mark and no text for
   Idle / None (only Running, Waiting, Done — same rule as the capsule's `shows_mark`).
4. **Solid program plates.** The capsule's 22×22 icon plate (radius 7) is a solid fill of the program colour
   (Claude `t().claude`, Shell `t().running` or the theme's green, Codex a theme neutral/teal from `t()`),
   with the glyph/logo drawn in `t().ink_on(fill)` (monochrome; a coloured logo on a same-colour plate is not
   allowed). Same plate in Dark and Light; the logo/glyph must meet 3:1 against the plate in both themes
   (add a test). The pane header's 16 px icon stays as it is (no plate).

Tests: update/replace the affected tests (hatching, tool plates, header idle mark, tint alpha) and add:
`tab_row_is_plain`, `title_bar_shows_eye_and_command_buttons` (click → OpenLauncher / ToggleChanges, dot when
Δ > 0), `idle_pane_header_shows_no_mark`, `program_plate_is_solid_with_contrasting_glyph` (both themes).

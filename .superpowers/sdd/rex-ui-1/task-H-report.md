# Task H report: Rex pane header (G13)

Spec rows covered: **G13** (and §4 "Header"). G1 blocked message, F6 ports chip, F3 COPY mark and G6 rename label kept.

## What changed
- `crates/app-gpui/src/shell/header.rs`: rewritten as the Rex header.
  - System UI font (`.SystemUIFont`): program name semibold 13 pt (spec §4 says semibold; the brief said bold), cwd regular 13 pt a tone dimmer. A user label (G6) shows alone.
  - Name = 7501 title / agent title, else the foreground program (`session_detail().fg_name`), else the shell basename. Cwd = `layout.pane_cwd`, else the worktree path, `~`-shortened.
  - No status text or status mark in the header (status lives in the sidebar tile).
  - Geometry from the shots: 36 pt row (unchanged `PANE_HEAD_H`), glyph 12 pt at 12 pt from the left, title at +30; buttons 12 pt glyphs on a 24 pt pitch, 22 pt hover plate, last centre 20 pt from the right edge.
  - Buttons: Split Right, Split Down, Float, Zoom, Close; zoomed: Restore (accent glyph on an accent-tinted round plate) + Close. One pane: Float/Zoom/Close disabled (greyed, inert, click swallowed).
  - **Float has no backing feature**: kept, always disabled, tooltip "Float (coming)", for visual parity.
  - Faint on the focused pane, full on header hover (gpui group hover); hidden at rest on other panes, shown on hover.
  - Narrow panes still drop buttons from the left; Close stays from 120 pt. The blocked message, ports chip and COPY sit left of the buttons, each only while the title keeps its minimum.
  - `header_ink()` holds every colour, each lifted to 4.5:1 on its fill.
- **Float glyph:** the Lucide subset has no `copy`. Adding one changes `Icon`, which breaks egui's exhaustive `icon_use` match in `crates/ui/examples/gallery/sheet.rs`, and egui must stay unchanged. So `float_glyph()` draws Lucide `copy`'s geometry (two 14/24-em rounded squares offset 6/24 em, 2/24-em stroke) from two outlined divs. Nothing is copied from Rex. To switch to a font glyph later, add `copy` (U+E09E) to the subset together with one line in the egui gallery.
- `crates/app-gpui/tests/header.rs`: tests ported and added. They cover the set for one, two and zoomed panes; disabled buttons do nothing; split right, split down, zoom, restore and close clicks; geometry; the name/cwd split, fg program and label; the pure fit; narrow drop order; tooltips (Float "Float (coming)"); the hidden header; the outline; the blocked message (status text and mark gone); the ports chip (5-button set); contrast in every builtin, dark and light.
- `crates/app-gpui/tests/groups.rs`: `one_pane_tab_has_no_maximize` became `one_pane_tab_disables_zoom` (Zoom is now present but disabled).

## Notes
- Core is unchanged: egui keeps `HeaderButton`/`header_fit`. The Rex set lives in gpui (`PaneButton`, `fit_buttons`).
- The fit measures the UI-font title with Plex Mono SemiBold (wider), so it errs safe. The view cuts the real text at `title_end` with an ellipsis.
- A detail change alone (a new foreground program) does not request a frame; the next redraw (terminal output) picks it up.
- Not done (batch 2 per spec): header context menu, header as drag handle.

## Gates
- main: fmt, clippy (mac and `x86_64-pc-windows-msvc`), `cargo test -p twenty2nd-core` (1139), and `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` (424) all pass.
- gpui: fmt, clippy and every test binary pass.
  - `cargo.sh test` itself kept failing with "never executed": a concurrent worktree build removes binaries from the shared target. So the binaries were built with `--no-run`, copied aside and run from the crate dir.

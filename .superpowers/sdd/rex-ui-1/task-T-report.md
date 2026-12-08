# Task T report: title-row buttons (Rex UI batch 1)

Spec rows: **G11** (eye = Activity with unseen dot, ⌘ = palette, + = New Tab), **G16** (⌘/ toggles
the sidebar, ⌘B kept), the ⌘T half of **G15** for the `+` (new tab inherits the focused pane's
cwd), §15 answer 1 (icon).

## Behaviour

- Title row, left to right after the lights: sidebar toggle (PanelLeft), eye (Activity, ⌘.),
  ⌘ (command palette = full launcher, `Intent::Launcher`), `+` (`Command::NewTab`).
- Eye dot = core `WorkspaceCore::activity_dot()`: some unmuted pane is Blocked / Error / Done in a
  status not yet seen. Seen = that pane focused (CHANGES not covering it) or the Activity list
  showing (Rex's screenshot shows no dot over its own list). A new status is unseen again.
  `Features::activity` only.
- New Tab: with `Features::program_status` it starts in the focused pane's `layout.pane_cwd`
  (absolute and still a dir), else the worktree. egui: unchanged (feature off). Appended at the
  end of the focused group, selected.
- ⌘/: a default alternative chord of ToggleSidebar in core's `Keymap` (gpui only; egui never
  loads a Keymap). ⌘B stays the primary chord and hint.
- Changes (eye) is gone from the title row; ⌘⇧C and the palette still reach it. The bars' eye/⌘
  with the sidebar hidden are untouched (Task L's area).

## Look (measured on rex-shots, 1 px = 1 pt)

- Rest: glyph `#aeb3b8` on `#2a2c2f`, no plate → `theme.dim` glyph, no plate.
- Activity on: round 28 pt plate `#393c3e`, glyph `#e7edf3` → `surface` round plate, `fg` glyph.
- Hover (not captured by Rex shots): the same round `surface` plate.
- Ink sizes: eye 17×11, ⌘ 12×12, + 10×10, panel 15×12. Lucide glyph sizes chosen so the ink
  matches: eye 19, ⌘ 14, + 15, panel 16 (`controls::TITLE_*_GLYPH`, tested). Lucide `eye` (outline)
  is the closest MIT glyph; Lucide has no filled eye, so the on state is the plate + `fg`.
- Not changed (frame is Task L's): plate rects/pitch (`title_tools_rects`: 28 + 4 gap vs Rex's
  ~30.5 pitch), toggle position.

## Files

- crates/app-gpui/src/title_tools.rs: rewritten (TitleTool row, toggle button, round plates, dot,
  contrast pairs).
- crates/app-gpui/src/shell/mod.rs: the toggle now drawn by `title_tools::toggle` (small edit).
- crates/app-gpui/src/shell/groups.rs: `title_tools::plan` call (activity + unseen), 2 lines.
- crates/core/src/models/controls.rs: `TitleTool`, `title_cell_tools(activity, unseen, p)`,
  glyph sizes (gpui only; egui's `Tool` / `bar_tools` untouched).
- crates/core/src/workspace/program.rs: `activity_dot`, `ProgramTrack::attention_seen`.
- crates/core/src/workspace/spawn.rs: `new_tab` inherits the focused pane's cwd (gated).
- crates/core/src/keybindings.rs: ⌘/ alternative for ToggleSidebar.

## Tests

- Ported (crates/app-gpui/tests/groups.rs): button names `title-tool-{activity,palette,new-tab}`,
  tips ("Activity ⌘.", "Command Palette …", "New Tab"); `plus_opens_new_tab_in_focused_group` now
  asserts a new shell tab at the end of the focused group and no launcher (it used to assert the
  launcher opened).
- New gpui: `command_button_opens_the_palette`, `eye_toggles_activity`,
  `cmd_slash_toggles_the_sidebar` (groups.rs), `title_eye_dot_until_the_activity_is_seen`
  (activity.rs); title_tools unit tests (names/intents, contrast ≥ 4.5 for
  glyph on bg / surface / on-plate in dark and light, dot ≥ 3:1 as a non-text mark).
- New core: `activity_dot_*` (3), `new_tab_inherits_the_focused_pane_cwd`,
  `title_glyphs_match_rex_ink`; `tool_tips_name_shortcuts` ported.

## Note on the shared target

Workspace-relative hashing makes the four worktrees share artifacts in the shared targets; a
crate can show "Fresh" with another worktree's sources. I touched my changed files (and
crates/design, crates/ui) before each gate run.

## Gates

All green: main fmt, clippy (mac + x86_64-pc-windows-msvc), `cargo test -p twenty2nd-core`
(1144), `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` (424); gpui fmt, clippy, test (every
target; `flows::dock_badge_follows_a_matrix_change_at_once` failed once, then passed: timing,
unrelated).

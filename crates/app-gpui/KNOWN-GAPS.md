# app-gpui known gaps

Rex-adopt and Ghostty gaps after X1, and the owner's pending hand checks: `docs/handoff/KNOWN-GAPS.md`.

Accepted gaps of the gpui frontend at the pinned gpui rev
(`ce8287d2db6a529656c58b26161187b499652caf`). None is patched; each says what a fix would be.
Started in G3, completed in G12 from the phase-2 ledger and the G1–G10 task reports. The
parity record with the owner's hand checks is `docs/handoff/gpui-parity.md`.

## Platform gaps (plan, Global Constraints)

### VoiceOver / accessibility (AX)

gpui at this rev exposes no controls to the macOS accessibility tree: VoiceOver reads nothing
useful in the window, and Accessibility-based tools (and UI-scripting) cannot find buttons,
fields or terminal text. The egui app has the same limit in practice. A fix needs AX support
in gpui itself (an `NSAccessibility` tree per element); nothing in app-gpui can add it.

### Option-as-Meta while an input method is composing (G3)

Today Option types text on macOS (`mac_option_text_is_plain`), as in the egui app, so nothing
is needed. Only a future "Option as Meta" setting would hit this.

**What happens.** With an IME input source active and marked text present, `gpui_macos`
sends the key to the input context *before* the key-down callback
(`crates/gpui_macos/src/window.rs`, `handle_key_event`, the `is_composing` branch). Telex then
commits the word and inserts the Option-composed character (`three` + Option+b → `three∫`);
the terminal's key handler never runs. After a committed word Option+b reaches the handler.

**Patch recipe (spike 1, not applied).** Vendor `gpui_macos` under `vendor/` with a `[patch]`
entry in `crates/app-gpui/Cargo.toml`, then in `gpui_macos/src/window.rs`, `handle_key_event`:

1. Add an opt-in to gpui's `InputHandler` trait (`crates/gpui/src/platform.rs`), e.g.
   `fn alt_keys_skip_ime(&mut self) -> bool { false }`, and its `PlatformInputHandler`
   forwarder; `TermInputHandler` returns `true` when the setting is on.
2. Before the `if is_composing || is_ime_printable_key || …` branch, when
   `key_down_event.keystroke.modifiers.alt` is set and the handler opts in, skip that branch:
   run `run_callback(PlatformInput::KeyDown(…))` first, as for an uncomposed key, and only
   hand the event to the input context if the callback did not handle it.
3. The terminal then ends its composition (commit) before sending ESC + key, as it does for
   any key that types.

Re-run the live Telex hand check after applying it, and on every gpui bump.

### Windows

gpui is built for macOS only in this phase. Windows keeps the egui `22nd.exe` until phase 3
(decision 8), so the egui `app` / `ui` crates stay. Windows-only pieces the gpui views skip:
CHANGES' leading slot (`DiffState::leading`, the sidebar toggle drawn over CHANGES on Windows)
is honoured in the model but not drawn. Carried from the G1 review for the egui side: a second
egui launch on Windows that finds the instance lock busy exits without a visible message (the
stderr line has no console there).

## The input method's composition across a focus change (G1b, G3, G5a, G7)

gpui has no public `discardMarkedText`. When a terminal (or text field) loses focus mid-word,
the view commits its own model's composition where it was typed (commit, not drop: the
G1b / G3 rule), but AppKit's input context may still hold the marked text and continue it in
the newly focused input. Composing and then pressing ⌃C commits first (`viê` then `^C`), as
Apple's Telex does itself. Owner hand check: Simple Telex, type `vie` in one pane, click
another pane (and separately ⌘-Tab away, ⌘T, ⌃C, a click in the same pane), type `e`. A fix
would be the same kind of vendored `gpui_macos` patch calling
`[[self inputContext] discardMarkedText]` on focus change.

## Mechanisms that rely on gpui internals (re-check on every gpui bump)

- **Held keys fire once (G7, P19).** egui ignores auto-repeat for the launcher, agent and close
  shortcuts; gpui dispatches every repeated keydown as an action. The shell's key interceptor
  notes the typed chord and the bindings check `is_held`. It relies on two invariants of
  `Window::dispatch_key_event` at this rev: interceptors run before binding matching, and a
  propagating action lets the key event reach the key listeners, the root's capture listener
  first. Covered by `held_launcher_and_agent_keys_fire_once` and
  `held_cmd_w_with_changes_open_only_dismisses_changes`; a gpui bump could break either
  invariant. ⌘W / ⌘T typed while the Settings window has the keyboard do not take this path.
  The fire-once chords are read from the live bindings at each key (F4), so a chord rebound in
  `keybindings.json` fires once too (`rebound_close_pane_fires_once_held`).
- **Hover-only tab bars during a drag (G5b).** gpui reports no hover while a drag is live, so
  an OnHover bar would hide its tabs mid-drag. The shell shows every OnHover bar while
  `cx.has_active_drag()` is true (as egui does under a `TabDrag` payload). That check is
  untyped: any drag shows them, a Finder file drag (E4) included. Covered by
  `hover_only_bar_stays_shown_while_a_tab_is_dragged`.
- **File drops on a pane (E4).** Four things hold at this rev:
  (a) `FileDropEvent::Entered` sets `active_drag` to `ExternalPaths` and sends a mouse-move;
  `Submit` arrives as a left mouse-up, which the pane's Bubble-phase `on_drop::<ExternalPaths>`
  takes on the hovered hitbox (TypeId match, so a `DraggedTab` never reaches it and files
  never reach the shell's `on_drop::<DraggedTab>`).
  (b) `cx.emit(TerminalEvent::Pressed)` is delivered after the listener returns, so the pane
  is not yet `focused` when it types: the drop writes through `send_with`, which skips
  `feed`'s focus check. A synchronous `emit` would be harmless; a drop sent as some other
  event would stop typing.
  (c) `cx.has_active_drag()` is untyped: during a file drag the OnHover bars show (above) and
  Esc (`Shell::drag_key`) ends gpui's side of the drag, so the drop then types nothing.
  (d) A drop has no mouse-down, so no `on_mouse_down_out` runs: the pane emits
  `TerminalEvent::Dropped` and `Shell::files_dropped` closes the launcher, the ⚙ popover and
  the `…` / sidebar menus as an outside press would.
  Covered by `dropped_files_type_their_escaped_paths_as_one_paste`,
  `a_drop_beside_the_pane_or_of_refused_names_types_nothing`,
  `files_dropped_on_an_unfocused_pane_go_there_and_focus_it` (terminal_input) and
  `files_dropped_on_a_body_type_paths_and_move_no_tab`,
  `a_tab_dropped_on_a_body_moves_it_and_types_nothing`,
  `a_drop_closes_the_launcher_as_an_outside_press`,
  `a_refused_name_leaves_a_warning_and_types_nothing` (dnd).
- **Drag-select outside the pane (G3).** A div's `on_mouse_move` fires only while hovered, so a
  held left press registers a window-wide mouse-move listener from paint. If the mouse-up is
  lost outside the window the press can stay set until the next move without a button.
- **Test-only hooks.** `ime_probe` (IME in tests), `Root::set_system_dark` (appearance flip)
  and the inert `Desktop` under `test-support` stand in for crate-private gpui test APIs. The
  window close button → quit guard path cannot be driven from tests.
- **Spinner and cached views (G1b, G4).** The spinner animates by refreshing the window from
  the Running mark's paint. A view drawn through `.cached()` replays its frame without that
  paint, so views that hold a Running mark (sidebar, tab bars) are never cached.

## Accepted differences from egui

### Corner radii (UX1)

- gpui draws every rounded corner from one scale (`design.tokens` `radius.*`: XS 4, SM 6,
  MD 10, LG 14, plus the pill `rounded_full`), concentric where corners nest
  (`kit::radius::NESTS`, `tests/radii.rs`). egui keeps its own radii, so the frontends now
  differ: gpui panes are 10 (egui `layout.pane_radius` 11); Settings buttons, the dropdown
  trigger and the search field 6 (were 7 / 8); popovers and dropdown menus 10; the tab
  capsule's program plate and close plate, the sidebar's worktree rows (hover and selected),
  add-repo row and trash plate are pills; badges and swatch pills 4; launcher (its account
  submenu padded, rows 6) and find bar 10 (egui square); quota bars and Settings back / forward
  are pills. The one deliberate exception: CHANGES status plates are square, as egui's.
  Nests count the outer's 1 pt border (`NESTS`: popover / menu padding 3 + border 1).
- The window's own corners are AppKit's (not drawn by the app), so no token sets them.

### Title cell (UX1)

- No Doto `22nd` and no version in the title cell (as Rex); egui keeps both. The version is a
  quiet line at the foot of Settings → General (`general-version`), hidden while searching.
- The traffic lights are placed at (14, 11), centred on the 36 pt title row with the sidebar
  toggle; the room before the toggle is 76 pt (egui: AppKit's own placement and 62 pt).
- The lights' span (`PLACED_LIGHTS_SPAN` 61 pt, ~9.5 pt between buttons) was measured on
  macOS 26 only. Owner hand check on macOS 15 and 26: the lights sit level with the toggle and
  clear of it, sidebar shown and hidden.
- As Rex (G8): with the sidebar shown, the eye / ⌘ / `+` sit at the right edge of the title
  cell (core's `frame::title_tools_rects`, the `+` 8 pt inside the cell's right rule); the
  title-row tab bar and the title strip then lose their eye and ⌘ (each bar keeps its own `+`
  and close-group). With the sidebar hidden, or a cell too narrow to clear the toggle, they
  go back to the top-right bar (P23). The title cell's `+` opens the launcher in the focused
  group (as a bar's `+`). egui keeps today's placement.

### Sidebar head and status counts (UX1 C)

- The sidebar head is a calm 50 pt block (`core::models::sidebar::CALM_HEAD_H`, regions from
  `side_regions_with`): `Worktrees` (12) over one 11 pt line `n repos · n trees · root` in
  plain words; the root is cut from the left but keeps `…/` and its last component (the counts
  give way first), the full root in the line's tooltip. egui draws the Doto WORKTREES and the
  CAPS meta line in a 78 pt head.
- The status line's agent counts are a coloured glyph and a neutral number without a block
  (`badge::look_of`); egui fills them green / amber. Every other badge keeps egui's table.

### Terminal (G2, G3)

- **Unfocused cursor is hollow** (`faint` outline, P9); egui draws a flat `surface` plate.
- Italic is not modelled (core's `RunStyle` is colour + bold); wide cells are drawn without bold.
- **CJK candidate window offset is approximate:** it counts one cell per grapheme of the
  preedit (no unicode-width dependency). Exact for Vietnamese and other one-cell scripts.
- A one-cell mouse selection (a drag that never leaves its press cell) selects nothing:
  egui's click-clears rule, kept.
- The p95 frame time was not measured (G2); idle CPU and RSS are G11's.

### Sidebar (G4) — decision 11, owner sign-off pending

- Calmer colours than egui: the repo plate is neutral (not a hue), Δ counts are grey (`dim`,
  `faint` at 0; egui uses `waiting` for a dirty Δ), account logos are monochrome (egui draws
  brand colours), zero counts in the counts block are grey. Colour stays for status marks,
  non-zero counts, the selection, the unread / badge dots, a repo read error and the trash
  under the pointer.
- No letter-spacing in gpui: captions and the title are drawn without egui's tracking.
- The width reserved for a repo row's hover `+` (new worktree) differs from egui (G4 review
  minor, cosmetic).
- The plan's P30 listed "ahead / behind" on sidebar rows. Neither egui nor core draws it
  there: ahead / behind is a focused-pane fact in the status line (`models::status`,
  `sync_badges`). Corrected in the parity record.

### Status line and quota popover (G6)

- Group separators are a `rule` hairline instead of egui's `COLOR_G3` "│" glyph (G3 on bg is
  below 4.5:1); they keep the glyph's width.
- The usage hatch uses gpui's `pattern_slash`, which is not window-anchored like egui's.
- **The notify chip menu stays open after a click** (P31): kit switches, where egui's checkbox
  menu closes. Owner call.
- The busy row shows a static LoaderCircle glyph, as egui (no spinner).

### Workspace shell (G5a, G5b)

- The empty-state hint is `dim`, not egui's `faint`, for contrast.
- Zoom is not saved across a restart, as in egui.
- The dragged tab's capsule is not dimmed during a drag (egui does not dim it either; spike 4
  did), and capsule hover styling under a moving drag is gpui's.
- No physical-mouse drag was run by the implementer; the AppKit release-outside-window path is
  an owner hand check (P29).
- The whole shell re-renders on every terminal frame (measured in G11).

### Launcher and find (G7)

- Find's `user_input` counts typing in the query, as egui did.

### Dialog band and CHANGES (G8)

- **CHANGES colours follow egui (owner ruling UX1, replaces decision 11 here):** each status
  plate is filled with its status colour (A `running`, M `waiting`, D `error`, R `fg`,
  ? `dim`) and the letter is `ink_on` that fill; per-file `+N` is `running`, `−N` `error`
  (zero counts too), `bin` `faint`; the header's summary is `dim`. Every pair meets 4.5:1 in
  22nd Dark and Light (`contrast_pairs`). The plate is square, as egui's (the radius
  scale's one exception).
- Simplified against egui: "No changes" is a plain dim message without the hatch; the focus
  mark is a 1 pt `fg` ring, not egui's `+` corner marks; the plate key hint has no key rule;
  the CHANGES label is cut with gpui's `text_ellipsis_start`; file paths are fitted at a fixed
  60 characters (directory start first) rather than to the measured cells.
- `Changes` is an extra key context beside the plan's list.

### Settings window (G9a, G9b)

- Page plates are neutral (`dim` glyph on `card`); only the selected page's plate is `accent`.
- The primary button's hover ink is `ink_on(accent)` over `primary_hover`; egui computes it on
  the hover fill.
- **No Tab in the Accounts bands:** the band takes the focus and is driven by mouse and Esc;
  egui lets Tab reach Remove. (The main window's G8 bands do have a Tab ring; one shared band
  widget is a later step.)
- **The Accounts band's scrim covers the page header** (back / forward and title), not the nav
  column. Cosmetic.
- The pump redraws the Settings window while the Accounts page shows only when what the page
  reads changed (G11 `AccountsSeen`: the panel's state and the minute), never every turn.
- P38's "footer" is read as the Options card's last row (Quota · updated hh:mm + Refresh).
- Theme previews ("Aa", `~/`) use each theme's own colours and are not contrast-checked, as egui.

### Glass, Dock icon (G10)

- The Dock icon is set at launch from `startup_variant`, before the daemon gate (FW3). The
  `StartupIcon` global holds the same variant but nothing reads it, and the shell's `IconSync`
  starts unseeded, so it sets the same icon once more. Carry: seed `IconSync` from
  `StartupIcon`, or drop the global.
- Glass and the effect view are released when a Glass window closes (FW3).
- **No contrast pair for the program plate's glyph over the Glass backdrop** (G10 review
  minor): `glass::contrast_pairs` checks the text, not the plate glyph.
- The app-icon tile previews (256 px PNGs as gpui images) stay in memory once the General page
  has drawn them; a small RSS cost (G11 measures).
- Glass and the Dock icon are tested through fakes; the AppKit side relies on the Glass spike and the
  owner's hand check (P40, P41).
- A binary built with the `test-support` feature has no Glass and no Dock icon (the shipping
  build does not enable it).

### Status line, quota popover (G6, carried minors)

- The quota popover's `Act` / `Refresh` events do nothing unless the owner subscribes to them
  (documented on the module); the picker fold / unfold still mutates the panel during render.

### Text fitting (FW3)

- UX1 bug B: `fit_width_by` / `fit_left_by` allow `FIT_SLACK` (0.01 pt). A room computed as
  `right − left` in window points came out a few ulps under the text it was sized for, so
  some tab capsules cut `zsh` to `z…` with room to spare (`short_titles_in_a_wide_bar_are_whole`,
  `a_room_rounded_under_its_text_still_fits`). egui fits through the same functions.
- `core::models::measure::fit_width_by` is now the one fitting rule for both frontends
  (egui's linear fit): when the last character is wider than "…" the result keeps one extra
  character, and when not even "…" fits the result is empty. Carry: the comment in the test
  `fit_width_tiny_rooms` (`crates/core/src/models/measure.rs`, around line 171) describes the
  `…` case on the wrong assertion.

### Text field and kit (G1b)

- `Strong(sz)` text is stepped by the text-size setting, as egui's `PainterMeasure` does.
- The field's caret does not blink (so the field never repaints while idle).

### App start and scripts (G1)

- A reader of the instance lock file that races its holder can see an empty holder (the
  "already running" message then names no app). Cosmetic.
- `crates/app-gpui/scripts/run.sh` stops its daemon with `pkill -f "^$run_dir/22nd-daemon"`,
  which relies on the daemon's argv path; `--real-home` leaves its `run_dir` (the two binaries)
  in `$TMPDIR`, since the daemon outlives the app.
- The legacy-process check (a running egui build that predates the instance lock) runs only
  on the default data root, and a symlinked data root counts as non-default.

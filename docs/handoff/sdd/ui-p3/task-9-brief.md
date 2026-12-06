### Task 9: Interface and Terminal pages

**Files:**
- Modify: `crates/app/src/settings_window/interface.rs`, `crates/app/src/settings_window/terminal.rs`
- Test: those files' tests

**Interfaces:**
- Consumes: Task 3 `PageCx`, `rows::*`; Task 2 `Settings` fields.
- Produces:
  - `pub fn glass_supported() -> bool { false }` in `interface.rs`; the "Interface style" row is drawn only when it returns true (phase 4).
  - Interface page (mockup `#p-interface`, English): card 1 — `segmented_row("Colour scheme", [Auto, Light, Dark])`, `segmented_row("UI text size", sub "Sidebar, tabs and status bar", [Small, Medium, Large])`; section "Tab bar" — `segmented_row("Tab bar position", [Above, Left, Right, Below])`, `dropdown_row("Tab bar behaviour", [Always show, Show on hover, Hidden])`, `toggle_row("Status on tabs", sub "Spinner while working, dot when waiting or done")`, `dropdown_row("Coloured tab icons", [Always, Active tab only, Never])`; section "Panes" — `segmented_row("Pane style", [Comfortable, Compact])`, `dropdown_row("Pane header", [Always show, Show on hover, Hidden])`, `segmented_row("Active pane outline", [Accent, White, Off])`, `dropdown_row("Inactive pane dimming", sub "How strongly other panes' text shows", [Default, 30 %, 40 %, 50 %, 60 %, 70 %, 80 %, 90 %, Off])` (`Default` = `None`, `Off` = `Some(100)`).
  - Terminal page (mockup `#p-terminal`): section "Text" — `dropdown_row("Font size", sub "⌘+ / ⌘− change it" or "Ctrl+= / Ctrl+− change it" on Windows, [11, 12, 13, 13.5, 14, 15, 16, 18, 20, 22, 24])` (a value from ⌘+/⌘− not in the list shows as its own entry), `toggle_row("Improve text contrast", sub "Lifts text that is hard to read on its background")`, `info_row("Font", "IBM Plex Mono")`; section "Cursor" — a preview row (`~/22nd $ ` in Plex Mono with the chosen cursor shape, static), `dropdown_row("Cursor style", [Block, Bar, Underline])`, `toggle_row("Blink")`.
  - Changing any row writes `cx.settings` and returns changed (the window then calls `settings_changed`).
  - `LABELS` for both pages.

- [ ] **Step 1: Write the failing tests** `interface_rows_write_settings` (click each control once → the field changes), `dimming_default_and_off_map_to_none_and_100`, `glass_row_absent`, `terminal_rows_write_settings`, `font_size_outside_list_is_shown`, `windows_font_hint_says_ctrl`.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace`, light run — PASS.
- [ ] **Step 5: Commit** `settings: Interface and Terminal pages`.

